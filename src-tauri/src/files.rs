// Resolve the root from an existing PTY or a registered mission, never from a
// path supplied by the webview. Hold each directory open while descending.
use crate::{error, room, Sessions};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::{
        fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
        io::AsRawFd,
    },
    path::{Component, Path, PathBuf},
};
use tauri::State;
type Result<T> = std::result::Result<T, String>;
const TEXT: usize = 1024 * 1024;
const MEDIA: usize = 16 * TEXT;
// Linux open(2) flags. O_NONBLOCK avoids waiting on a FIFO substituted for a file.
const NOFOLLOW: i32 = 0o400000;
const NONBLOCK: i32 = 0o4000;
const DIRECTORY: i32 = 0o200000;

#[derive(Deserialize)]
#[serde(untagged)]
pub enum Source {
    Session { session: u32 },
    Mission { project: u64, mission: String },
}
impl Source {
    fn root(self, sessions: &Sessions, write: bool) -> Result<PathBuf> {
        match self {
            Self::Session { session } => sessions
                .lock()
                .map_err(error)?
                .get(&session)
                .map(|s| s.cwd.clone())
                .ok_or("Session ended".into()),
            Self::Mission { project, mission } => room::file_root(project, &mission, write),
        }
    }
}
fn fd(dir: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", dir.as_raw_fd()))
}
fn directory(root: &Path, path: &Path) -> Result<File> {
    let open = |p: &Path| {
        OpenOptions::new()
            .read(true)
            .custom_flags(NOFOLLOW | DIRECTORY)
            .open(p)
            .map_err(error)
    };
    let mut dir = open(root)?;
    for part in path.components() {
        let Component::Normal(name) = part else {
            return Err("Invalid relative path".into());
        };
        if name == ".git" {
            return Err("Git metadata is unavailable".into());
        }
        dir = open(&fd(&dir).join(name))?;
    }
    Ok(dir)
}
#[derive(Serialize)]
pub struct Entry {
    name: String,
    dir: bool,
}
fn list(root: &Path, path: &Path) -> Result<Vec<Entry>> {
    let dir = directory(root, path)?;
    let mut entries = Vec::new();
    for item in fs::read_dir(fd(&dir)).map_err(error)? {
        let item = item.map_err(error)?;
        let Ok(name) = item.file_name().into_string() else {
            continue;
        };
        let kind = item.file_type().map_err(error)?;
        if name == ".git" || !(kind.is_file() || kind.is_dir()) {
            continue;
        }
        entries.push(Entry {
            name,
            dir: kind.is_dir(),
        });
        if entries.len() > 10000 {
            return Err("Folder exceeds 10,000 entries".into());
        }
    }
    entries.sort_by_cached_key(|e| (!e.dir, e.name.to_lowercase()));
    Ok(entries)
}
fn target(root: &Path, path: &Path) -> Result<(File, PathBuf)> {
    let parent = directory(root, path.parent().ok_or("Missing parent")?)?;
    let name = path.file_name().ok_or("Invalid file name")?;
    if name == ".git" {
        return Err("Git metadata is unavailable".into());
    }
    let file = fd(&parent).join(name);
    Ok((parent, file))
}
fn read(path: &Path, limit: usize) -> Result<(Vec<u8>, fs::Metadata)> {
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(NOFOLLOW | NONBLOCK)
        .open(path)
        .map_err(error)?;
    let info = f.metadata().map_err(error)?;
    if !info.is_file() {
        return Err("Only regular files can be previewed".into());
    }
    let mut data = Vec::new();
    f.take(limit as u64 + 1)
        .read_to_end(&mut data)
        .map_err(error)?;
    if data.len() > limit {
        return Err(format!("Preview limit is {} MiB", limit / TEXT));
    }
    Ok((data, info))
}
fn save(root: &Path, path: &Path, original: &str, text: &str) -> Result<()> {
    if text.len() > TEXT || text.contains('\0') || original.contains('\0') {
        return Err("Only UTF-8 text up to 1 MiB can be saved".into());
    }
    let (parent, file) = target(root, path)?;
    let (before, info) = read(&file, TEXT)?;
    if before != original.as_bytes() {
        return Err("File changed on disk. Copy your edits before reloading.".into());
    }
    if info.permissions().readonly() || info.nlink() != 1 {
        return Err("Read-only or linked file".into());
    }
    let temp = fd(&parent).join(format!(".dashboard-{}", uuid::Uuid::new_v4()));
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)
        .map_err(error)?;
    let result = (|| {
        out.write_all(text.as_bytes()).map_err(error)?;
        out.set_permissions(fs::Permissions::from_mode(info.mode() & 0o777))
            .map_err(error)?;
        out.sync_all().map_err(error)?;
        let (now, current) = read(&file, TEXT)?;
        if current.ino() != info.ino() || now != before {
            return Err("File changed while saving".into());
        }
        fs::rename(&temp, &file).map_err(error)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

#[tauri::command]
pub async fn files_list(
    source: Source,
    path: PathBuf,
    sessions: State<'_, Sessions>,
) -> Result<Vec<Entry>> {
    let sessions = sessions.inner().clone();
    tauri::async_runtime::spawn_blocking(move || list(&source.root(&sessions, false)?, &path))
        .await
        .map_err(error)?
}
#[tauri::command]
pub async fn files_read(
    source: Source,
    path: PathBuf,
    sessions: State<'_, Sessions>,
) -> Result<tauri::ipc::Response> {
    let sessions = sessions.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (_parent, file) = target(&source.root(&sessions, false)?, &path)?;
        let media = matches!(
            path.extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "pdf" | "avif"
        );
        Ok(tauri::ipc::Response::new(
            read(&file, if media { MEDIA } else { TEXT })?.0,
        ))
    })
    .await
    .map_err(error)?
}
#[tauri::command]
pub async fn files_save(
    source: Source,
    path: PathBuf,
    original: String,
    text: String,
    sessions: State<'_, Sessions>,
) -> Result<()> {
    let sessions = sessions.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        save(&source.root(&sessions, true)?, &path, &original, &text)
    })
    .await
    .map_err(error)?
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scoped_editor() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::create_dir(root.join(".git")).unwrap();
        std::os::unix::fs::symlink("/tmp", root.join("out")).unwrap();
        std::os::unix::fs::symlink("/etc/hosts", root.join("link")).unwrap();
        let path = Path::new("sub/file");
        fs::write(root.join(path), "old").unwrap();
        assert_eq!(list(&root, Path::new("")).unwrap().len(), 1);
        for bad in [
            "../target",
            "/etc/passwd",
            "out/test",
            ".git/config",
            "link",
        ] {
            assert!(save(&root, Path::new(bad), "", "oops").is_err());
        }
        save(&root, path, "old", "新").unwrap();
        assert!(save(&root, path, "old", "oops").is_err());
        assert_eq!(fs::read_to_string(root.join(path)).unwrap(), "新");
        assert_eq!(list(&root, Path::new("sub")).unwrap().len(), 1);
        fs::remove_dir_all(root).unwrap();
    }
}
