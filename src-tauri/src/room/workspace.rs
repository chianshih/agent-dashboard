use super::*;

// Git bases are commit hashes. Keep an explicit, durable marker for in-place
// runs so switching modes cannot redirect a past mission or resumed chat.
pub(super) const FOLDER: &str = "folder";

fn checked_repo(project: &Path, selected: &str) -> Result<PathBuf> {
    let path = project.join(selected);
    let canonical = path.canonicalize().map_err(error)?;
    if !canonical.starts_with(project) || canonical != path || !path.is_dir() {
        return Err("Choose a repository inside this project, without symlinks".into());
    }
    let root = crate::git::git(&path, &["rev-parse", "--show-toplevel"])
        .map_err(|_| "Choose an existing Git repository or turn Git off".to_string())?;
    if Path::new(root.trim_end_matches('\n')) != canonical {
        return Err(
            "That folder belongs to a parent repository. Choose a folder with its own .git".into(),
        );
    }
    Ok(canonical)
}

impl Room {
    pub(super) fn workspace(&self) -> Result<Value> {
        self.db
            .one("SELECT mode,git_dir FROM room_workspace WHERE id=1", &[])
    }

    pub(super) fn save_workspace(&self, input: &Value) -> Result<()> {
        let mode = field(input, "mode");
        let selected = input["git_dir"].as_str().ok_or("Missing Git folder")?;
        if !matches!(mode, "git" | "folder") || (mode == "git" && selected.is_empty()) {
            return Err("Git worktrees require a repository".into());
        }
        let dir = if selected.is_empty() {
            String::new()
        } else {
            checked_repo(&self.path, selected)?
                .to_str()
                .ok_or("Invalid repository path")?
                .to_owned()
        };
        self.db.transaction(|| {
            if self.count(ACTIVE)? != 0 {
                return Err(
                    "Wait for active missions and reviews to finish before switching workspaces"
                        .into(),
                );
            }
            self.db.change(
                "UPDATE room_workspace SET mode=?,git_dir=? WHERE id=1",
                &[mode, &dir],
            )?;
            Ok(())
        })
    }

    pub(super) fn repo_dir(&self) -> Result<Option<PathBuf>> {
        let workspace = self.workspace()?;
        match field(&workspace, "git_dir") {
            "" => Ok(None),
            path => checked_repo(&self.path, path).map(Some),
        }
    }

    pub(super) fn git_base_dir(&self) -> Result<PathBuf> {
        self.repo_dir()?
            .ok_or_else(|| "No Git repository selected".into())
    }

    pub(super) fn job_dir(&self, job: &Value) -> PathBuf {
        if job["base"] == FOLDER {
            self.path.clone()
        } else {
            self.worktree(field(job, "id"))
        }
    }

    pub(super) fn prepare_workspace(
        &self,
        role: &str,
        source: &str,
    ) -> Result<(String, &'static str)> {
        let base = self.approved_base(source)?;
        if base == FOLDER {
            self.one_folder_writer(role)?;
            return Ok((base, "0"));
        }
        let dirty = self.excluded_changes(source)?;
        Ok((base, dirty))
    }

    pub(super) fn one_folder_writer(&self, role: &str) -> Result<()> {
        if !read_only(role) && self.db.one(
            "SELECT count(*) AS n FROM work WHERE base='folder' AND state IN ('queued','running')
             AND role NOT IN ('research','review','simple')", &[])?["n"] != 0 {
            return Err("A mission is already writing in this folder. Wait for it to finish".into());
        }
        Ok(())
    }
}

pub(super) fn read_only(role: &str) -> bool {
    matches!(role, "review" | "research" | "simple")
}

// A managed project's Git panel and overview use the same directory as reports.
// Never fall back to a parent repository when a configured directory disappears.
pub(crate) fn panel_dir(path: &Path) -> Result<Option<PathBuf>> {
    let root = management::storage()?;
    let Some(id) = Store(root.clone()).project_at(path)? else {
        return Ok(Some(path.into()));
    };
    report_dir(&root, id, path)
}

pub(crate) fn report_dir(root: &Path, id: u64, path: &Path) -> Result<Option<PathBuf>> {
    if exists(root, id) {
        Room::open(root, id, None)?.repo_dir()
    } else {
        Ok(Some(path.into()))
    }
}
