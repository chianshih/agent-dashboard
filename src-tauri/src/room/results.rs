// What happens to a Git mission's worktree: warnings about what it lacks,
// applying its changes to the project, and deleting it.
use super::runner::{git, output, time_limited, Changes};
use super::*;
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    io::{BufRead, BufReader},
    os::unix::ffi::OsStrExt,
    os::unix::fs::{symlink, DirBuilderExt, MetadataExt, PermissionsExt},
};

const SIZE_ENTRIES: usize = 100_000;
const NESTED_ENTRIES: usize = 2_000;
const NAMES: usize = 20;
const NAME_BYTES: usize = 200;
const CATEGORY_BYTES: usize = 600;
const TOKENS: usize = 20;
const IGNORED: usize = 1_000;
const STATUS_LIMIT: &str = "4s";

pub(super) fn expand_warnings(job: &mut Value) {
    if let Some(text) = job["warnings"].as_str() {
        job["warnings"] = json!(serde_json::from_str::<Vec<String>>(text).unwrap_or_default());
    }
}

// Bytes allocated under `root`, without following symlinks. Stops after `budget` entries.
fn disk_usage(root: &Path, budget: &mut usize) -> (u64, bool) {
    let mut total = 0;
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(dir) else { continue };
        for entry in entries.flatten() {
            if *budget == 0 {
                return (total, true);
            }
            *budget -= 1;
            let Ok(meta) = entry.path().symlink_metadata() else { continue };
            total += meta.blocks() * 512;
            if meta.is_dir() {
                pending.push(entry.path());
            }
        }
    }
    (total, false)
}

fn common_dir(dir: &Path) -> Option<PathBuf> {
    let out = output(git(dir).args(["rev-parse", "--path-format=absolute", "--git-common-dir"])).ok()?;
    Some(PathBuf::from(OsStr::from_bytes(out.strip_suffix(b"\n")?)))
}

// Deletes one directory that is strictly inside the room's `parent`, and only its
// own registration: never `git worktree prune`, which drops the user's others.
fn remove_worktree(repo: Option<&Path>, parent: &Path, dir: &Path) -> Result<()> {
    let real = |path: &Path| {
        if !path.symlink_metadata().map_err(error)?.is_dir() {
            return Err("The workspace is not a real directory".to_string());
        }
        path.canonicalize().map_err(error)
    };
    if real(dir)?.parent() != Some(real(parent)?.as_path()) {
        return Err("The workspace is outside the project room".into());
    }
    // The repository that made it, which may no longer be the configured one.
    let owner = dir
        .join(".git")
        .is_file()
        .then(|| common_dir(dir))
        .flatten()
        .or_else(|| repo.and_then(common_dir));
    let unregister = |owner: &Path| {
        git(parent)
            .arg("--git-dir")
            .arg(owner)
            .args(["worktree", "remove", "--force"])
            .arg(dir)
            .output()
            .map_err(error)
    };
    let mut failed = false;
    if let Some(owner) = &owner {
        let out = unregister(owner)?;
        failed = !out.status.success();
        if String::from_utf8_lossy(&out.stderr).contains("locked working tree") {
            return Err("Git could not remove the workspace: it is locked".into());
        }
    }
    if dir.symlink_metadata().is_ok() {
        fs::remove_dir_all(dir).map_err(error)?;
        // With the directory gone Git drops a registration it could not validate.
        if let Some(owner) = owner.filter(|_| failed) {
            unregister(&owner)?;
        }
    }
    Ok(())
}

// Ignored files in a worktree, counted up to one past the cap.
fn ignored_files(dir: &Path) -> usize {
    let Ok(mut child) = git(dir)
        .args(["ls-files", "--others", "--ignored", "--exclude-standard", "-z"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return 0;
    };
    let count = child.stdout.take().map_or(0, |out| {
        BufReader::new(out).split(0).map_while(std::result::Result::ok).take(IGNORED + 1).count()
    });
    let _ = child.kill();
    let _ = child.wait();
    count
}

#[derive(PartialEq)]
enum Before {
    Absent,
    File(u32),
    Link(PathBuf),
    Dir(u32),
}

// What is at `relative` under `root`, without ever following a symlink.
fn before(root: &Path, relative: &Path) -> Result<Before> {
    let mut at = root.to_path_buf();
    let parts: Vec<_> = relative.components().collect();
    for (index, part) in parts.iter().enumerate() {
        at.push(part);
        let meta = match at.symlink_metadata() {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Before::Absent),
            Err(e) => return Err(error(e)),
        };
        let mode = meta.permissions().mode() & 0o7777;
        if index + 1 < parts.len() {
            if !meta.is_dir() {
                return Ok(Before::Absent);
            }
        } else if meta.is_dir() {
            return Ok(Before::Dir(mode));
        } else if meta.is_file() {
            return Ok(Before::File(mode));
        } else if meta.is_symlink() {
            return Ok(Before::Link(fs::read_link(&at).map_err(error)?));
        } else {
            return Err(format!("Cannot back up {}", relative.display()));
        }
    }
    Ok(Before::Absent)
}

// The project files a patch is about to touch, kept until the apply is settled.
struct Backup {
    dir: PathBuf,
    dest: PathBuf,
    // Sorted, so a directory comes before what it holds.
    entries: BTreeMap<PathBuf, Before>,
}

impl Backup {
    fn take(dir: PathBuf, dest: &Path, paths: &[PathBuf]) -> Result<Self> {
        let mut entries = BTreeMap::new();
        for path in paths {
            for part in path.ancestors().filter(|p| !p.as_os_str().is_empty()) {
                entries.insert(part.to_path_buf(), before(dest, part)?);
            }
        }
        fs::DirBuilder::new().mode(0o700).create(&dir).map_err(error)?;
        let backup = Self { dir, dest: dest.into(), entries };
        if let Err(e) = backup.copy() {
            let _ = fs::remove_dir_all(&backup.dir);
            return Err(format!("Not applied: could not back up the project files: {e}"));
        }
        Ok(backup)
    }

    fn copy(&self) -> Result<()> {
        let files = self.dir.join("files");
        fs::create_dir(&files).map_err(error)?;
        let mut absent = Vec::new();
        for (path, state) in &self.entries {
            let copy = files.join(path);
            match state {
                Before::Absent => {
                    absent.extend_from_slice(path.as_os_str().as_bytes());
                    absent.push(b'\n');
                }
                Before::Dir(_) => fs::create_dir(copy).map_err(error)?,
                Before::File(_) => drop(fs::copy(self.dest.join(path), copy).map_err(error)?),
                Before::Link(target) => symlink(target, copy).map_err(error)?,
            }
        }
        fs::write(self.dir.join("absent"), absent).map_err(error)
    }

    fn unchanged(&self, path: &Path, state: &Before) -> bool {
        before(&self.dest, path).is_ok_and(|now| now == *state)
            && (!matches!(state, Before::File(_))
                || fs::read(self.dest.join(path)).ok().is_some_and(|now| {
                    fs::read(self.dir.join("files").join(path)).ok() == Some(now)
                }))
    }

    // Puts everything back and checks that it is. Untouched files are left alone.
    fn restore(&self, created: &[PathBuf]) -> Result<()> {
        for path in created.iter().rev() {
            let _ = fs::remove_file(path).or_else(|_| fs::remove_dir(path));
        }
        let permit = |path: &Path, mode: u32| fs::set_permissions(path, fs::Permissions::from_mode(mode));
        // Deepest first: clear whatever is in the way.
        for (path, state) in self.entries.iter().rev() {
            if self.unchanged(path, state) {
                continue;
            }
            let now = before(&self.dest, path);
            let keep = matches!(now, Ok(Before::Absent))
                || matches!((state, &now), (Before::Dir(_), Ok(Before::Dir(_))));
            if !keep {
                let target = self.dest.join(path);
                let _ = fs::remove_file(&target).or_else(|_| fs::remove_dir(&target));
            }
        }
        for (path, state) in &self.entries {
            if self.unchanged(path, state) {
                continue;
            }
            let target = self.dest.join(path);
            match state {
                Before::Absent => {}
                Before::Dir(mode) => {
                    let _ = fs::create_dir(&target);
                    let _ = permit(&target, *mode);
                }
                Before::File(mode) => {
                    let _ = fs::OpenOptions::new().write(true).create_new(true).open(&target).and_then(|mut to| {
                        std::io::copy(&mut File::open(self.dir.join("files").join(path))?, &mut to)?;
                        permit(&target, *mode)
                    });
                }
                Before::Link(to) => drop(symlink(to, &target)),
            }
        }
        let restored = self.entries.iter().all(|(path, state)| self.unchanged(path, state))
            && created.iter().all(|path| {
                path.symlink_metadata().is_err()
                    || path.strip_prefix(&self.dest).is_ok_and(|relative| {
                        self.entries.get(relative).is_some_and(|state| *state != Before::Absent)
                    })
            });
        match restored {
            true => Ok(()),
            false => Err("Some project files could not be restored".into()),
        }
    }
}

// Called after a project is forgotten. Failures are reported, never fatal.
pub fn remove_worktrees(root: &Path, project: u64, chats: impl FnOnce() -> Result<Vec<String>>) {
    let data = root.join("rooms").join(project.to_string());
    let parent = data.join("worktrees");
    let Ok(entries) = fs::read_dir(&parent) else { return };
    let entries: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
    if entries.is_empty() {
        return;
    }
    let clean = || -> Result<()> {
        // A chat left running in a worktree keeps it; an unreadable tmux keeps them all.
        let chats = chats()?;
        let db = Db::open(&data.join("project.sqlite3"))?;
        let repo = db.one("SELECT git_dir FROM room_workspace WHERE id=1", &[])?;
        let repo = Some(PathBuf::from(field(&repo, "git_dir")))
            .filter(|path| path.is_absolute() && path.join(".git").exists());
        let _lock = lock_file(&data)?;
        for dir in entries {
            let name = dir.file_name().unwrap_or_default().to_string_lossy();
            if chats.iter().any(|key| *key == name) {
                eprintln!("Kept workspace with an open chat: {}", dir.display());
            } else if let Err(e) = remove_worktree(repo.as_deref(), &parent, &dir) {
                eprintln!("Could not remove workspace {}: {e}", dir.display());
            }
        }
        Ok(())
    };
    if let Err(e) = clean() {
        eprintln!("Could not clean project workspaces: {e}");
    }
}

fn lock_file(data: &Path) -> Result<File> {
    let file = File::create(data.join("worktrees.lock")).map_err(error)?;
    file.lock().map_err(error)?;
    Ok(file)
}

fn printable(name: &str) -> String {
    let mut text = String::new();
    for c in name.chars().filter(|c| !c.is_control()) {
        if text.len() + c.len_utf8() > NAME_BYTES {
            text.push('…');
            break;
        }
        text.push(c);
    }
    text
}

fn category(label: &str, names: &[String]) -> Option<String> {
    if names.is_empty() {
        return None;
    }
    let mut list = String::new();
    let mut shown = 0;
    for name in names.iter().take(NAMES) {
        let name = printable(name);
        if shown > 0 && list.len() + name.len() > CATEGORY_BYTES {
            break;
        }
        if shown > 0 {
            list.push_str(", ");
        }
        list.push_str(&name);
        shown += 1;
    }
    if names.len() > shown {
        list.push_str(&format!(" (+{} more)", names.len() - shown));
    }
    Some(format!("{label}: {list}"))
}

// Directories with their own Git metadata, at most two levels down.
fn nested_repos(repo: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut budget = NESTED_ENTRIES;
    let mut pending = vec![(repo.to_path_buf(), 1)];
    while let Some((dir, depth)) = pending.pop() {
        let Ok(entries) = fs::read_dir(dir) else { continue };
        for entry in entries.flatten() {
            if budget == 0 {
                break;
            }
            budget -= 1;
            let path = entry.path();
            if entry.file_name() == ".git" || !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            if path.join(".git").symlink_metadata().is_ok() {
                if let Ok(relative) = path.strip_prefix(repo) {
                    found.push(format!("{}/", relative.display()));
                }
            } else if depth < 2 {
                pending.push((path, depth + 1));
            }
        }
    }
    found.sort();
    found
}

// Words in the assignment that look like relative paths.
fn path_tokens(text: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    for word in text.split(|c: char| !(c.is_ascii_alphanumeric() || "._/@+-~".contains(c))) {
        let word = word.trim_end_matches('.');
        let word = word.strip_prefix("./").unwrap_or(word);
        let dotted = word.trim_start_matches('.').contains('.');
        if (word.contains('/') || dotted)
            && !word.starts_with(['/', '~'])
            && !word.split('/').any(|part| matches!(part, ".." | ".git" | ".agent-dashboard"))
            && !tokens.contains(&word)
        {
            tokens.push(word);
            if tokens.len() == TOKENS {
                break;
            }
        }
    }
    tokens
}

impl Room {
    pub(super) fn workspace_lock(&self) -> Result<File> {
        lock_file(&self.data)
    }

    // For a mission or a draft of one. Never call this inside a transaction.
    pub(super) fn draft_warnings(&self, draft: &Value) -> String {
        let text = format!("{}\n{}", field(draft, "task"), field(draft, "acceptance"));
        self.warnings(field(draft, "source"), &text)
    }

    // A JSON array for `work.warnings`. A heuristic: it never stops a dispatch.
    pub(super) fn warnings(&self, source: &str, text: &str) -> String {
        match self.missing_from_worktree(source, text) {
            Ok(list) if !list.is_empty() => json!(list).to_string(),
            _ => String::new(),
        }
    }

    fn missing_from_worktree(&self, source: &str, text: &str) -> Result<Vec<String>> {
        let base = self.approved_base(source)?;
        if base == FOLDER {
            return Ok(Vec::new());
        }
        let repo = self.git_base_dir()?;
        let commit = format!("{base}^{{commit}}");
        output(git(&repo).args(["rev-parse", "--verify", &commit]))?;
        let mut status = git(&repo);
        status.args([
            "status",
            "--porcelain=v1",
            "--ignored",
            "--untracked-files=normal",
            "--no-renames",
            "-z",
        ]);
        let status = output(&mut time_limited(&status, STATUS_LIMIT))?;
        let (mut changed, mut untracked, mut ignored) = (Vec::new(), Vec::new(), Vec::new());
        for row in status.split(|b| *b == 0).filter(|row| row.len() > 3) {
            let name = String::from_utf8_lossy(&row[3..]).into_owned();
            // Dashboard's own notes folder is not something a mission is missing.
            if name.split('/').next() == Some(".agent-dashboard") {
                continue;
            }
            match &row[..2] {
                b"??" => untracked.push(name),
                b"!!" => ignored.push(name),
                // A source mission starts from the coding worktree, not these edits.
                _ if source.is_empty() => changed.push(name),
                _ => {}
            }
        }
        let carried = (!source.is_empty()).then(|| self.worktree(source));
        let mut mentioned = Vec::new();
        for token in path_tokens(text) {
            // Workers start at the repository root; the user may name paths from the project.
            let inside = |root: &Path| {
                let path = root.join(token);
                path.symlink_metadata().is_ok()
                    && path
                        .parent()
                        .and_then(|parent| parent.canonicalize().ok())
                        .is_some_and(|parent| parent.starts_with(&self.path))
            };
            let found = [repo.as_path(), self.path.as_path()]
                .into_iter()
                .find(|root| inside(root));
            let Some(root) = found else { continue };
            let path = root.join(token);
            let absent = match path.strip_prefix(&repo) {
                Ok(relative) => {
                    let relative = relative.as_os_str().as_bytes();
                    let relative = relative.strip_suffix(b"/").unwrap_or(relative);
                    let mut object = format!("{base}:").into_bytes();
                    object.extend_from_slice(relative);
                    !relative.is_empty()
                        && !git(&repo)
                            .args(["cat-file", "-e"])
                            .arg(OsStr::from_bytes(&object))
                            .stderr(Stdio::null())
                            .status()
                            .map_err(error)?
                            .success()
                        && !carried.as_ref().is_some_and(|dir| dir.join(OsStr::from_bytes(relative)).exists())
                }
                Err(_) => true,
            };
            if absent {
                mentioned.push(token.to_owned());
            }
        }
        Ok([
            category("Mentioned but not in the base commit", &mentioned),
            category("Uncommitted changes", &changed),
            category("Untracked", &untracked),
            category("Ignored", &ignored),
            category("Nested repositories", &nested_repos(&repo)),
        ]
        .into_iter()
        .flatten()
        .collect())
    }

    // The isolated worktree of a mission, if it has a usable one.
    fn mission_worktree(&self, job: &Value) -> Result<PathBuf> {
        if job["base"] == FOLDER {
            return Err("Folder mode missions already work on the project files".into());
        }
        if job["role"] == "decision" || field(job, "base").is_empty() {
            return Err("This mission has no separate workspace".into());
        }
        let dir = self.worktree(uuid(field(job, "id"))?);
        if dir.canonicalize().ok().as_ref() != Some(&dir) || !dir.join(".git").is_file() {
            return Err("This mission's workspace is unavailable or was deleted".into());
        }
        Ok(dir)
    }

    fn settled(job: &Value) -> Result<()> {
        if matches!(
            field(job, "state"),
            "queued" | "running" | "review_queued" | "reviewing" | "approval"
        ) {
            return Err("Wait for the mission to finish first".into());
        }
        Ok(())
    }

    fn apply_dirs(&self, job: &Value) -> Result<(PathBuf, PathBuf)> {
        Self::settled(job)?;
        let src = self.mission_worktree(job)?;
        if fs::canonicalize(&self.path).map_err(error)? != self.path {
            return Err("Managed path changed".into());
        }
        if self.workspace()?["mode"] == FOLDER {
            return Err("Switch the project back to Git worktree mode to apply this mission".into());
        }
        let dest = self.git_base_dir()?;
        if common_dir(&dest).is_none() || common_dir(&dest) != common_dir(&src) {
            return Err("This mission belongs to another repository".into());
        }
        Ok((src, dest))
    }

    // Leaves the changes uncommitted and the project's index, HEAD and branches alone.
    // All or nothing. A note means it applied but something could not be recorded.
    pub(super) fn apply(&self, id: &str) -> Result<Option<String>> {
        let _workspace = self.workspace_lock()?;
        let job = self.work(id)?;
        let (src, dest) = self.apply_dirs(&job)?;
        if self.chat_open(id)? {
            return Err("End this mission's chat session first. Hiding its tab keeps it running.".into());
        }
        let kept = self.data.join(format!("{id}.apply-backup"));
        if kept.symlink_metadata().is_ok() {
            return Err(format!(
                "An earlier apply did not finish. Check the project against the originals in {}, then delete that directory.",
                kept.display()
            ));
        }
        let changes = Changes::read(&src, field(&job, "base")).map_err(|e| format!("Not applied: {e}"))?;
        if changes.is_empty() {
            return Err("This mission has no changes to apply".into());
        }
        changes.check(&dest)?;
        let backup = Backup::take(kept.clone(), &dest, &changes.tracked)?;
        let mut created = Vec::new();
        let written = changes.write(&dest, &mut created).and_then(|()| {
            // Git only warns, and succeeds, when it cannot delete a file.
            let left = changes.tracked.iter().find(|path| {
                matches!(before(&src, path), Ok(Before::Absent))
                    && matches!(before(&dest, path), Ok(Before::File(_) | Before::Link(_)))
            });
            match left {
                Some(path) => Err(format!("Could not delete {}", path.display())),
                None => Ok(()),
            }
        });
        if let Err(reason) = written {
            return Err(match backup.restore(&created) {
                Ok(()) => {
                    let _ = fs::remove_dir_all(&kept);
                    format!("Not applied: {reason}. The project files were restored.")
                }
                Err(e) => format!("Apply failed: {reason}. {e}; the originals are in {}", kept.display()),
            });
        }
        let recorded = fs::write(self.data.join(format!("{id}.applied")), &changes.fingerprint)
            .map_err(error)
            .and_then(|()| self.event(id, "applied"));
        let removed = fs::remove_dir_all(&kept);
        let mut notes = Vec::new();
        if let Err(e) = recorded {
            eprintln!("Applied mission {id} but could not record it: {e}");
            notes.push(format!("The changes were applied, but Dashboard could not record it: {e}"));
        }
        if let Err(e) = removed {
            eprintln!("Could not delete {}: {e}", kept.display());
            notes.push(format!("Delete the leftover backup {} before applying again.", kept.display()));
        }
        Ok((!notes.is_empty()).then(|| notes.join(" ")))
    }

    // Whether deleting the workspace would lose changes the project does not hold.
    fn unapplied(&self, job: &Value, changes: &Result<Changes>) -> bool {
        let Ok(changes) = changes else { return true };
        if changes.is_empty() {
            return false;
        }
        // A read-only follow-up holds its source's changes, which may be applied already.
        let recorded = ["id", "source"].iter().any(|key| {
            fs::read_to_string(self.data.join(format!("{}.applied", field(job, key))))
                .is_ok_and(|saved| saved == changes.fingerprint)
        });
        // The record alone is not enough: the user may have undone the changes since.
        !(recorded
            && self.git_base_dir().is_ok_and(|dest| {
                common_dir(&dest) == common_dir(&changes.src) && changes.held_by(&dest)
            }))
    }

    pub(super) fn discard_workspace(&self, id: &str, confirmed: bool) -> Result<()> {
        let _workspace = self.workspace_lock()?;
        let job = self.work(id)?;
        if job["role"] == "decision" || field(&job, "base").is_empty() || job["base"] == FOLDER {
            return Err("This mission has no separate workspace".into());
        }
        Self::settled(&job)?;
        let dir = self.worktree(id);
        if dir.symlink_metadata().is_err() {
            return Err("This mission's workspace is already deleted".into());
        }
        if self.chat_open(id)? {
            return Err("End this mission's chat session first. Hiding its tab keeps it running.".into());
        }
        self.shutting_down(id)?;
        if self.db.one(
            &format!("SELECT count(*) AS n FROM work WHERE source=? AND (state IN {ACTIVE} OR state='approval')"),
            &[id],
        )?["n"] != 0
        {
            return Err("A pending review or QA mission still uses this workspace".into());
        }
        if !confirmed && self.unapplied(&job, &Changes::read(&dir, field(&job, "base"))) {
            return Err("This workspace has changes that were not applied to the project. Confirm to delete them.".into());
        }
        let repo = self.repo_dir().ok().flatten();
        remove_worktree(repo.as_deref(), &self.data.join("worktrees"), &dir)?;
        self.event(id, "workspace_discarded")
    }

    // Extra facts for the mission pane.
    pub(super) fn workspace_facts(&self, job: &mut Value) -> Result<()> {
        let id = field(job, "id").to_owned();
        let recorded = |kind: &str| -> Result<bool> {
            Ok(!self
                .db
                .query("SELECT 1 FROM events WHERE work=? AND kind=? LIMIT 1", &[&id, kind])?
                .is_empty())
        };
        job["applied"] = json!(recorded("applied")?);
        // Project files may be missing or half-written, and the backup the only copy.
        let kept = self.data.join(format!("{id}.apply-backup"));
        let unfinished = kept.symlink_metadata().is_ok();
        if unfinished {
            job["unfinished_apply"] = json!(true);
            job["can_apply"] = json!(false);
            job["apply_error"] = json!(format!(
                "An earlier apply did not finish. The original files are under files/ in {}, and its absent file lists paths that did not exist before. Restore from it, or delete it after checking the project, before applying again.",
                kept.display()
            ));
        }
        if job["role"] == "decision" || field(job, "base").is_empty() || job["base"] == FOLDER {
            return Ok(());
        }
        let dir = self.worktree(&id);
        if dir.symlink_metadata().is_err() {
            if recorded("workspace_discarded")? {
                job["discarded"] = json!(true);
                job["chat_error"] = json!("This mission's workspace was deleted.");
                job.as_object_mut().unwrap().remove("worktree");
            }
            return Ok(());
        }
        if Self::settled(job).is_err() {
            return Ok(());
        }
        let changes = Changes::read(&dir, field(job, "base"));
        job["unapplied"] = json!(self.unapplied(job, &changes));
        // Say why Apply is missing rather than only hiding it.
        match &changes {
            Ok(changes) => {
                job["changed_files"] = json!(changes.files);
                if !changes.is_empty() && !unfinished {
                    let ready = self.apply_dirs(job).and_then(|_| match changes.submodules()? {
                        true => Err(format!(
                            "This mission changed a submodule; apply those changes manually from {}",
                            dir.display()
                        )),
                        false => Ok(()),
                    });
                    job["can_apply"] = json!(ready.is_ok());
                    if let Err(reason) = ready {
                        job["apply_error"] = json!(reason);
                    }
                }
            }
            Err(reason) if !unfinished => job["apply_error"] = json!(format!("Cannot apply: {reason}")),
            Err(_) => {}
        }
        job["ignored_files"] = json!(ignored_files(&dir));
        let (bytes, capped) = disk_usage(&dir, &mut { SIZE_ENTRIES });
        job["workspace_bytes"] = json!(bytes);
        job["workspace_capped"] = json!(capped);
        Ok(())
    }

    pub(super) fn workspace_size(&self) -> Value {
        let (bytes, capped) = disk_usage(&self.data.join("worktrees"), &mut { SIZE_ENTRIES });
        json!({"bytes":bytes,"capped":capped})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_git_call_is_cut_off() {
        let mut slow = git(Path::new("/"));
        slow.args(["-c", "alias.wait=!sleep 30", "wait"]);
        let started = std::time::Instant::now();
        assert!(output(&mut time_limited(&slow, "0.2s")).is_err());
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
    }

    #[test]
    fn restore_recreates_what_was_there_and_reports_what_it_cannot() {
        let root = std::env::temp_dir().join(format!("dashboard-backup-test-{}", Uuid::new_v4()));
        let dest = root.join("project");
        fs::create_dir_all(dest.join("d")).unwrap();
        fs::write(dest.join("d/a"), "a\r\nb\n").unwrap();
        fs::set_permissions(dest.join("d/a"), fs::Permissions::from_mode(0o750)).unwrap();
        symlink("/nowhere", dest.join("link")).unwrap();
        let paths: Vec<PathBuf> = ["d/a", "link", "new/file"].map(Into::into).into();
        let backup = Backup::take(root.join("backup"), &dest, &paths).unwrap();
        fs::remove_file(dest.join("d/a")).unwrap();
        fs::remove_dir(dest.join("d")).unwrap();
        fs::write(dest.join("d"), "now a file").unwrap();
        fs::remove_file(dest.join("link")).unwrap();
        fs::create_dir(dest.join("new")).unwrap();
        fs::write(dest.join("new/file"), "x").unwrap();
        backup.restore(&[]).unwrap();
        assert_eq!(fs::read_to_string(dest.join("d/a")).unwrap(), "a\r\nb\n");
        assert_eq!(dest.join("d/a").metadata().unwrap().permissions().mode() & 0o7777, 0o750);
        assert_eq!(fs::read_link(dest.join("link")).unwrap(), Path::new("/nowhere"));
        assert!(!dest.join("new").exists());

        // A read-only directory that lost a file cannot take it back.
        fs::remove_file(dest.join("d/a")).unwrap();
        fs::set_permissions(dest.join("d"), fs::Permissions::from_mode(0o555)).unwrap();
        let locked = Backup { entries: BTreeMap::from([("d/a".into(), Before::File(0o750))]), ..backup };
        assert!(locked.restore(&[]).is_err());
        assert!(locked.dir.join("files/d/a").is_file());
        fs::set_permissions(dest.join("d"), fs::Permissions::from_mode(0o755)).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn warning_names_and_path_tokens_are_bounded() {
        assert_eq!(
            path_tokens("請修改 AITeam/foo.py。See docs/plan.md, ./a.txt and ../x.y /etc/passwd https://example.com/a.b v2"),
            ["AITeam/foo.py", "docs/plan.md", "a.txt"]
        );
        let many = "a.b ".repeat(5) + &(0..40).map(|i| format!("f{i}.rs ")).collect::<String>();
        assert_eq!(path_tokens(&many).len(), TOKENS);
        let names = vec!["x\n".repeat(400); 30];
        let line = category("Ignored", &names).unwrap();
        assert!(line.len() < 1000 && !line.contains('\n') && line.ends_with("more)"), "{line}");
    }
}
