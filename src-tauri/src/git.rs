pub mod message;
use super::error;
use serde::Serialize;
use std::{
    collections::HashMap,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Serialize)]
pub(crate) struct Change {
    file: String,
    index: String,
    work: String,
    // Added and removed lines. None for binary, untracked or unchanged files.
    staged: Option<(u64, u64)>,
    unstaged: Option<(u64, u64)>,
    // New files only, to flag large additions before a commit.
    size: Option<u64>,
}
#[derive(Serialize)]
struct Commit {
    hash: String,
    author: String,
    when: String,
    subject: String,
}
#[derive(Serialize)]
struct Tree {
    path: String,
    branch: String,
}
#[derive(Serialize)]
pub struct Repo {
    root: String,
    branch: String,
    tracking: String,
    files: Vec<Change>,
    branches: Vec<String>,
    trees: Vec<Tree>,
    commits: Vec<Commit>,
}

fn command(dir: &Path) -> Command {
    let mut c = Command::new("git");
    c.current_dir(dir)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .args([
            "--no-optional-locks",
            "--literal-pathspecs",
            "-c",
            "core.fsmonitor=false",
        ]);
    c
}
pub(crate) fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = command(dir).args(args).output().map_err(error)?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    String::from_utf8(out.stdout).map_err(error)
}
fn root(path: &Path) -> Result<PathBuf, String> {
    let text = git(path, &["rev-parse", "--show-toplevel"])?;
    Ok(PathBuf::from(text.trim_end_matches('\n')))
}
fn status(root: &Path) -> Result<Vec<Change>, String> {
    let output = git(
        root,
        &["status", "--porcelain=v1", "--no-renames", "-z", "-uall"],
    )?;
    Ok(output
        .split_terminator('\0')
        .filter(|s| s.len() > 3)
        .map(|s| Change {
            index: s[..1].to_string(),
            work: s[1..2].to_string(),
            file: s[3..].to_string(),
            staged: None,
            unstaged: None,
            size: None,
        })
        .collect())
}
pub(crate) fn mission_changes(dir: &Path) -> Result<Vec<Change>, String> {
    if root(dir)? != dir {
        return Err("Unexpected worktree root".into());
    }
    status(dir)
}

pub(crate) fn recoverable_files(dir: &Path) -> Result<Vec<String>, String> {
    Ok(mission_changes(dir)?
        .into_iter()
        .filter_map(|change| {
            let path = dir.join(&change.file);
            if !path.symlink_metadata().is_ok_and(|m| m.is_file())
                || path.canonicalize().ok().as_ref() != Some(&path)
            {
                return None;
            }
            Some(change.file)
        })
        .collect())
}

fn conflicted(c: &Change) -> bool {
    c.index == "U" || c.work == "U" || matches!((&*c.index, &*c.work), ("A", "A") | ("D", "D"))
}
fn line_counts(root: &Path, staged: bool) -> HashMap<String, (u64, u64)> {
    let mut args = vec!["diff", "--numstat", "--no-renames", "--no-ext-diff", "-z"];
    if staged {
        args.push("--cached");
    }
    // Counts are decoration. A failure must not hide the file list.
    git(root, &args)
        .unwrap_or_default()
        .split_terminator('\0')
        .filter_map(|row| {
            let mut parts = row.splitn(3, '\t');
            let added = parts.next()?.parse().ok()?;
            let removed = parts.next()?.parse().ok()?;
            Some((parts.next()?.to_string(), (added, removed)))
        })
        .collect()
}
fn recent(root: &Path) -> Vec<Commit> {
    // Fails on a repository without commits.
    git(
        root,
        &["log", "-30", "-z", "--format=%h%x1f%an%x1f%cr%x1f%s"],
    )
    .unwrap_or_default()
    .split_terminator('\0')
    .filter_map(|row| {
        let mut parts = row.splitn(4, '\x1f').map(String::from);
        Some(Commit {
            hash: parts.next()?,
            author: parts.next()?,
            when: parts.next()?,
            subject: parts.next()?,
        })
    })
    .collect()
}
fn branch_name(dir: &Path) -> Result<String, String> {
    git(dir, &["symbolic-ref", "--short", "-q", "HEAD"]).or_else(|_| {
        git(dir, &["rev-parse", "--short", "HEAD"]).map(|v| format!("Detached · {v}"))
    })
}

fn inspect(path: &Path) -> Result<Option<Repo>, String> {
    let dir = match root(path) {
        Err(e) if e.contains("not a git repository") => return Ok(None),
        other => other?,
    };
    let branch = branch_name(&dir)?;
    let tracking = git(
        &dir,
        &[
            "for-each-ref",
            "--points-at=HEAD",
            "--format=%(HEAD) %(upstream:short) %(upstream:track)",
            "refs/heads",
        ],
    )
    .unwrap_or_default()
    .lines()
    .find_map(|s| s.strip_prefix("* "))
    .unwrap_or("")
    .trim()
    .to_string();
    let branches = git(
        &dir,
        &["for-each-ref", "--format=%(refname:lstrip=2)", "refs/heads"],
    )?
    .lines()
    .map(String::from)
    .collect();
    let raw = git(&dir, &["worktree", "list", "--porcelain", "-z"])?;
    let trees = raw
        .split("\0\0")
        .filter_map(|block| {
            let path = block.split('\0').next()?.strip_prefix("worktree ")?;
            let branch = block
                .split('\0')
                .find_map(|s| s.strip_prefix("branch refs/heads/"))
                .unwrap_or("Detached");
            Some(Tree {
                path: path.into(),
                branch: branch.into(),
            })
        })
        .collect();
    let mut files = status(&dir)?;
    if !files.is_empty() {
        let mut staged = line_counts(&dir, true);
        let mut unstaged = line_counts(&dir, false);
        for f in &mut files {
            f.staged = staged.remove(&f.file);
            f.unstaged = unstaged.remove(&f.file);
            if f.work == "?" || f.index == "A" {
                f.size = dir.join(&f.file).symlink_metadata().ok().map(|m| m.len());
            }
        }
    }
    Ok(Some(Repo {
        commits: recent(&dir),
        root: dir.to_string_lossy().into_owned(),
        branch: branch.trim().into(),
        tracking,
        branches,
        trees,
        files,
    }))
}
#[derive(Serialize)]
pub struct Summary {
    branch: String,
    tracking: String,
    changed: usize,
    commit: String,
}
pub fn summary(path: &Path) -> Option<Summary> {
    let text = git(path, &["status", "--porcelain=v1", "--branch", "-z"]).ok()?;
    let mut rows = text.split_terminator('\0');
    let head = rows.next()?.strip_prefix("## ")?;
    let head = head.strip_prefix("No commits yet on ").unwrap_or(head);
    let (head, tracking) = match head.split_once(" [") {
        Some((h, t)) => (h, t.trim_end_matches(']')),
        None => (head, ""),
    };
    // A rename adds a second path without a status prefix.
    let mut changed = 0;
    while let Some(row) = rows.next() {
        changed += 1;
        if row.starts_with('R') || row.starts_with('C') {
            rows.next();
        }
    }
    Some(Summary {
        branch: head.split("...").next().unwrap_or(head).into(),
        tracking: tracking.into(),
        changed,
        commit: git(path, &["log", "-1", "--format=%s · %cr"])
            .unwrap_or_default()
            .trim()
            .into(),
    })
}

fn preview(dir: &Path, file: &str, staged: bool) -> Result<String, String> {
    let dir = root(dir)?;
    let change = status(&dir)?
        .into_iter()
        .find(|c| c.file == file)
        .ok_or("File changed. Refresh Git status.")?;
    let untracked = change.work == "?";
    let mut cmd = command(&dir);
    cmd.args([
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--no-renames",
    ]);
    if untracked {
        let metadata = dir.join(file).symlink_metadata().map_err(error)?;
        if !metadata.is_file() {
            return Err("Preview unavailable for this file type.".into());
        }
        cmd.args(["--no-index", "--", "/dev/null", file]);
    } else {
        if staged {
            cmd.arg("--cached");
        }
        cmd.args(["--", file]);
    }
    capture(cmd, untracked)
}
// Reads a patch up to a fixed size. --no-index exits with 1 when files differ.
fn capture(mut cmd: Command, differs: bool) -> Result<String, String> {
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(error)?;
    let mut buf = Vec::new();
    const LIMIT: usize = 200_000;
    child
        .stdout
        .take()
        .unwrap()
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(error)?;
    let result = child.wait().map_err(error)?;
    if buf.len() > LIMIT {
        buf.truncate(LIMIT);
        buf.extend_from_slice(b"\n[Preview truncated at 200 KB]");
    } else if !(result.success() || differs && result.code() == Some(1)) {
        return Err("Git could not read the diff. Refresh and try again.".into());
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn show(dir: &Path, hash: &str) -> Result<String, String> {
    if hash.len() < 4 || hash.len() > 64 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Invalid commit".into());
    }
    let mut cmd = command(&root(dir)?);
    cmd.args([
        "-c",
        "core.quotePath=false",
        "show",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--stat",
        "--patch",
        "--format=%H%n%an · %cd%n%n%B",
        hash,
        "--",
    ]);
    capture(cmd, false)
}

fn stage(dir: &Path, files: &[String], add: bool) -> Result<(), String> {
    let root = root(dir)?;
    let current = status(&root)?;
    let known: HashMap<_, _> = current.iter().map(|c| (&c.file, c)).collect();
    for file in files {
        let change = known
            .get(file)
            .ok_or("Files changed. Review the refreshed list.")?;
        if conflicted(change) {
            return Err(format!("Resolve the conflict in {file} from a terminal."));
        }
        if file.ends_with('/') {
            return Err(format!("{file} is a separate Git repository."));
        }
    }
    if add {
        // Exact paths on stdin. Pathspec matching is quadratic on large lists.
        return feed(
            &root,
            &[
                "update-index",
                "--add",
                "--remove",
                "--replace",
                "-z",
                "--stdin",
            ],
            files,
        );
    }
    let staged = current
        .iter()
        .filter(|c| c.index != " " && c.index != "?")
        .count();
    if files.len() == staged {
        // Path mode keeps a merge in progress, unlike a plain reset.
        git(&root, &["reset", "-q", "--", "."])?;
        return Ok(());
    }
    for batch in files.chunks(100) {
        let mut args = vec!["reset", "-q", "--"];
        args.extend(batch.iter().map(String::as_str));
        git(&root, &args)?;
    }
    Ok(())
}
fn feed(root: &Path, args: &[&str], files: &[String]) -> Result<(), String> {
    let mut child = command(root)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(error)?;
    let mut list = files.join("\0");
    list.push('\0');
    let written = child.stdin.take().unwrap().write_all(list.as_bytes());
    let out = child.wait_with_output().map_err(error)?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    written.map_err(error)
}

// Agents can stage files while the panel is open. Only commit the reviewed list.
fn commit(dir: &Path, message: &str, expected: &[String]) -> Result<String, String> {
    let root = root(dir)?;
    if message.trim().is_empty() || message.contains('\0') {
        return Err("Enter a commit message.".into());
    }
    check_staged(&root, expected)?;
    commit_checked(&root, message)
}

fn check_staged(root: &Path, expected: &[String]) -> Result<(), String> {
    let current = status(root)?;
    if current.iter().any(conflicted) {
        return Err("Resolve conflicts before committing.".into());
    }
    let mut staged: Vec<_> = current
        .iter()
        .filter(|c| c.index != " " && c.index != "?")
        .map(|c| c.file.as_str())
        .collect();
    let mut expected: Vec<_> = expected.iter().map(String::as_str).collect();
    staged.sort_unstable();
    expected.sort_unstable();
    if staged.is_empty() {
        return Err("Stage at least one file first.".into());
    }
    if staged != expected {
        return Err("Staged files changed. Review the refreshed list.".into());
    }
    Ok(())
}

fn commit_checked(root: &Path, message: &str) -> Result<String, String> {
    // Commit hooks inherit Git options, so use the user's plain configuration.
    let out = Command::new("git")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .current_dir(root)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .args(["commit", "-m", message])
        .output()
        .map_err(error)?;
    if !out.status.success() {
        let text = [out.stderr, out.stdout].concat();
        let text = String::from_utf8_lossy(&text);
        return Err(text.trim().chars().take(2000).collect());
    }
    Ok(git(root, &["rev-parse", "--short", "HEAD"])?.trim().into())
}

fn change_branch(dir: &Path, branch: &str, create: bool) -> Result<String, String> {
    let repo = inspect(dir)?.ok_or("No Git repository")?;
    let root = Path::new(&repo.root);
    if branch.starts_with('-') || branch.is_empty() {
        return Err("Enter a valid branch name.".into());
    }
    git(root, &["check-ref-format", &format!("refs/heads/{branch}")])?;
    if create {
        let name = root
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("Missing project name")?;
        let dest = root.with_file_name(format!("{}-{}", name, branch.replace('/', "-")));
        if dest.try_exists().map_err(error)? {
            return Err("The destination already exists.".into());
        }
        let path = dest.to_str().ok_or("Invalid destination")?;
        git(root, &["worktree", "add", "-b", branch, "--", path, "HEAD"])?;
        Ok(path.to_string())
    } else {
        if !repo.branches.iter().any(|b| b == branch) {
            return Err("Unknown local branch".into());
        }
        if !repo.files.is_empty() {
            return Err("Commit or stash changes before switching branches.".into());
        }
        git(
            root,
            &[
                "switch",
                "--no-guess",
                "--no-overwrite-ignore",
                "--",
                branch,
            ],
        )?;
        Ok(repo.root)
    }
}

#[tauri::command]
pub async fn git_status(path: PathBuf) -> Result<Option<Repo>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        match crate::room::workspace::panel_dir(&path)? {
            Some(dir) => inspect(&dir),
            None => Ok(None),
        }
    })
    .await
    .map_err(error)?
}
// Panel actions carry the exact repository displayed at the last refresh.
// Refuse to operate on a parent if a nested repository has disappeared.
fn require_root(dir: &Path) -> Result<(), String> {
    if root(dir)? != dir || dir.canonicalize().map_err(error)? != dir {
        return Err("Repository changed. Refresh Git status.".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn git_diff(path: PathBuf, file: String, staged: bool) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        require_root(&path)?;
        preview(&path, &file, staged)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
pub async fn git_branch(path: PathBuf, branch: String, create: bool) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        require_root(&path)?;
        change_branch(&path, &branch, create)
    })
    .await
    .map_err(error)?
}

#[tauri::command]
pub async fn git_show(path: PathBuf, hash: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        require_root(&path)?;
        show(&path, &hash)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
pub async fn git_stage(path: PathBuf, files: Vec<String>, add: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        require_root(&path)?;
        stage(&path, &files, add)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
pub async fn git_commit(
    path: PathBuf,
    message: String,
    expected: Vec<String>,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        require_root(&path)?;
        commit(&path, &message, &expected)
    })
    .await
    .map_err(error)?
}

#[test]
fn large_lists_stage_quickly_and_keep_a_merge() {
    use std::fs;
    let dir = std::env::temp_dir().join(format!("dashboard-many-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    git(&dir, &["init", "-b", "main"]).unwrap();
    let files: Vec<_> = (0..4000)
        .map(|i| format!("folder {}/f{i}", i % 40))
        .collect();
    for i in 0..40 {
        fs::create_dir(dir.join(format!("folder {i}"))).unwrap();
    }
    for f in &files {
        fs::write(dir.join(f), f).unwrap();
    }
    assert_eq!(status(&dir).unwrap().len(), 4000);
    let time = std::time::Instant::now();
    stage(&dir, &files, true).unwrap();
    let count = || {
        let s = status(&dir).unwrap();
        s.iter().filter(|c| c.index == "A").count()
    };
    assert_eq!(count(), 4000);
    stage(&dir, &files[..3], false).unwrap();
    assert_eq!(count(), 3997);
    assert_eq!(summary(&dir).unwrap().branch, "main");
    fs::write(dir.join(".git/MERGE_HEAD"), "0".repeat(40)).unwrap();
    stage(&dir, &files[3..], false).unwrap();
    assert_eq!(count(), 0);
    assert!(dir.join(".git/MERGE_HEAD").exists());
    assert!(time.elapsed().as_secs() < 20, "{:?}", time.elapsed());
    // Deleted and retyped files use the same path.
    stage(&dir, &files[..1], true).unwrap();
    fs::remove_file(dir.join(&files[0])).unwrap();
    stage(&dir, &files[..1], true).unwrap();
    assert_eq!(count(), 0);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn stage_commit_and_history() {
    use std::fs;
    let dir = std::env::temp_dir().join(format!("dashboard-commit-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    git(&dir, &["init", "-b", "main"]).unwrap();
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
    ] {
        git(&dir, &["config", key, value]).unwrap();
    }
    let names = |s: &[&str]| s.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    fs::write(dir.join("a *.txt"), "one\n").unwrap();
    fs::write(dir.join("b.txt"), "two\n").unwrap();
    // Unstaging must work before the first commit.
    stage(&dir, &names(&["a *.txt", "b.txt"]), true).unwrap();
    stage(&dir, &names(&["b.txt"]), false).unwrap();
    assert!(stage(&dir, &names(&["../x"]), true).is_err());
    assert!(commit(&dir, " ", &names(&["a *.txt"])).is_err());
    assert!(commit(&dir, "First", &names(&["a *.txt", "b.txt"])).is_err());
    let hash = commit(&dir, "First", &names(&["a *.txt"])).unwrap();
    let repo = inspect(&dir).unwrap().unwrap();
    assert_eq!(repo.commits.len(), 1);
    assert_eq!(repo.commits[0].subject, "First");
    assert_eq!(repo.commits[0].hash, hash);
    assert_eq!(repo.files.len(), 1);
    assert!(show(&dir, &hash).unwrap().contains("+one"));
    assert!(show(&dir, "--output=x").is_err());
    assert!(commit(&dir, "Empty", &[]).is_err());
    fs::write(dir.join("a *.txt"), "one\nmore\n").unwrap();
    let repo = inspect(&dir).unwrap().unwrap();
    let change = repo.files.iter().find(|f| f.file == "a *.txt").unwrap();
    assert_eq!(change.unstaged, Some((1, 0)));
    assert_eq!(change.staged, None);
    // A rejected commit reports the hook output and keeps the index.
    use std::os::unix::fs::PermissionsExt;
    let hook = dir.join(".git/hooks/pre-commit");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, "#!/bin/sh\necho lint failed\nexit 1\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    git(&dir, &["config", "core.hooksPath", ".git/hooks"]).unwrap();
    stage(&dir, &names(&["a *.txt"]), true).unwrap();
    let failure = commit(&dir, "Second", &names(&["a *.txt"])).unwrap_err();
    assert!(failure.contains("lint failed"), "{failure}");
    assert_eq!(inspect(&dir).unwrap().unwrap().commits.len(), 1);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn isolated_git_flow() {
    use std::fs;
    let base = std::env::temp_dir().join(format!("dashboard-git-{}", std::process::id()));
    fs::create_dir(&base).unwrap();
    let dir = base.join("demo repo");
    fs::create_dir(&dir).unwrap();
    git(&dir, &["init", "-b", "main"]).unwrap();
    let file = dir.join("test file");
    fs::write(&file, "original\n").unwrap();
    assert!(preview(&dir, "test file", false)
        .unwrap()
        .contains("+original"));
    git(&dir, &["add", "."]).unwrap();
    git(
        &dir,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--no-gpg-sign",
            "-m",
            "Initial",
        ],
    )
    .unwrap();
    git(&dir, &["branch", "feature"]).unwrap();
    change_branch(&dir, "feature", false).unwrap();
    fs::write(&file, "staged\n").unwrap();
    git(&dir, &["add", "."]).unwrap();
    fs::write(&file, "working\n").unwrap();
    assert!(preview(&dir, "test file", true)
        .unwrap()
        .contains("+staged"));
    assert!(preview(&dir, "test file", false)
        .unwrap()
        .contains("+working"));
    assert!(preview(&dir, "../outside", false).is_err());
    assert!(change_branch(&dir, "main", false).is_err());
    let other = change_branch(&dir, "task/one", true).unwrap();
    assert_eq!(inspect(&dir).unwrap().unwrap().trees.len(), 2);
    assert_eq!(
        fs::read_to_string(Path::new(&other).join("test file")).unwrap(),
        "original\n"
    );
    assert!(change_branch(&dir, "task/one", true).is_err());
    // Ignored local artifacts must survive a switch to a branch tracking that path.
    let protected = dir.join("local-only");
    git(&dir, &["add", "."]).unwrap();
    fs::write(dir.join(".gitignore"), "local-only\n").unwrap();
    git(&dir, &["add", ".gitignore"]).unwrap();
    let commit = [
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.invalid",
        "commit",
        "--no-gpg-sign",
        "-m",
        "Test",
    ];
    git(&dir, &commit).unwrap();
    git(&dir, &["switch", "-c", "tracks-local"]).unwrap();
    fs::write(&protected, "tracked").unwrap();
    git(&dir, &["add", "-f", "local-only"]).unwrap();
    git(&dir, &commit).unwrap();
    change_branch(&dir, "feature", false).unwrap();
    fs::write(&protected, "keep").unwrap();
    assert!(change_branch(&dir, "tracks-local", false).is_err());
    assert_eq!(fs::read_to_string(protected).unwrap(), "keep");
    fs::remove_dir_all(base).unwrap();
}
