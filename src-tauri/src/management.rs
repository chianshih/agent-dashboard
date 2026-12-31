mod schedule;
use crate::{
    agents::{prepare_memory, Profile, MEMORY},
    error,
};
pub use schedule::start;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

type Result<T> = std::result::Result<T, String>;

#[derive(Default, Serialize, Deserialize)]
struct Board {
    next: u64,
    #[serde(default)]
    memory_sources: std::collections::BTreeMap<PathBuf, u64>,
    projects: Vec<Project>,
    jobs: Vec<Job>,
    interval: u64,
    checked: u64,
}
#[derive(Clone, Serialize, Deserialize)]
struct Project {
    id: u64,
    path: PathBuf,
    profile: Profile,
    memory: bool,
    auto: bool,
    routine: bool,
    report: String,
    #[serde(default)]
    schedule: Option<schedule::Schedule>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Job {
    id: u64,
    project: u64,
    task: String,
    profile: Profile,
    state: String,
    result: String,
    #[serde(default)]
    answer: String,
    #[serde(default)]
    scheduled: bool,
    updated: u64,
}

impl Job {
    fn active(&self) -> bool {
        matches!(
            self.state.as_str(),
            "review" | "decision" | "running" | "proposal"
        )
    }
}
impl Board {
    fn insert_job(
        &mut self,
        project: u64,
        task: String,
        profile: Profile,
        state: &str,
        scheduled: bool,
    ) -> Job {
        self.next += 1;
        let job = Job {
            id: self.next,
            project,
            task,
            profile,
            state: state.into(),
            result: String::new(),
            answer: String::new(),
            scheduled,
            updated: now(),
        };
        if self.jobs.len() >= 100 {
            if let Some(i) = self.jobs.iter().position(|j| !j.active()) {
                self.jobs.remove(i);
            }
        }
        self.jobs.push(job.clone());
        job
    }
}
impl Project {
    fn routing(&self, model: Option<&str>, effort: Option<&str>) -> Result<Profile> {
        let mut profile = self.profile.clone();
        if self.auto {
            if profile.model.is_empty() {
                profile.model = model.unwrap_or_default().into();
            }
            if profile.effort.is_empty() {
                profile.effort = effort.unwrap_or_default().into();
            }
        }
        profile.flags(false)?;
        Ok(profile)
    }
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn number(v: &Value, key: &str) -> Result<u64> {
    v[key].as_u64().ok_or_else(|| format!("Missing {key}"))
}
fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 16384 && !s.contains('\0'))
        .ok_or_else(|| format!("Invalid {key}"))
}

pub fn storage() -> Result<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share")))
        .ok_or("Missing data directory")?;
    let dir = base.join("agent-dashboard");
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .map_err(error)?;
    Ok(dir)
}

pub struct Store(pub PathBuf);
impl Store {
    pub fn project_at(&self, path: &Path) -> Result<Option<u64>> {
        let path = fs::canonicalize(path).map_err(error)?;
        self.edit(|board| Ok(board.projects.iter()
            .filter(|p| path.starts_with(&p.path))
            .max_by_key(|p| p.path.components().count())
            .map(|p| p.id)))
    }

    pub fn room_project(&self, id: u64) -> Result<crate::room::Registered> {
        self.edit(|board| {
            let project = board
                .projects
                .iter()
                .find(|p| p.id == id)
                .ok_or("Unknown project")?;
            Ok(crate::room::Registered {
                notes: project.memory,
                path: project.path.clone(),
                memory_source: board.memory_sources.get(&project.path).copied(),
                profile: project.profile.clone(),
            })
        })
    }

    // The UI and native MCP hosts are independent processes. Never hold the
    // board lock while a CLI is running.
    fn edit<T>(&self, f: impl FnOnce(&mut Board) -> Result<T>) -> Result<T> {
        let guard = File::create(self.0.join("board.lock")).map_err(error)?;
        guard.lock().map_err(error)?;
        let path = self.0.join("board.json");
        let mut b = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice::<Board>(&bytes).map_err(error)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Board::default(),
            Err(e) => return Err(error(e)),
        };
        let before = serde_json::to_vec(&b).map_err(error)?;
        for job in b.jobs.iter_mut().filter(|j| j.state == "running") {
            if self.claim(job.project).is_ok() {
                if let Some(s) = b
                    .projects
                    .iter_mut()
                    .find(|p| p.id == job.project)
                    .and_then(|p| p.schedule.as_mut())
                {
                    s.pause();
                }
                job.state = "interrupted".into();
                job.result = "Runner stopped. Inspect any changes before retrying.".into();
            }
        }
        let result = f(&mut b)?;
        let data = serde_json::to_vec(&b).map_err(error)?;
        if before != data {
            let tmp = self.0.join("board.tmp");
            fs::write(&tmp, data).map_err(error)?;
            fs::rename(tmp, path).map_err(error)?;
        }
        Ok(result)
    }
    fn claim(&self, id: u64) -> Result<File> {
        let f = File::create(self.0.join(format!("{id}.lock"))).map_err(error)?;
        f.try_lock().map_err(|_| "Project already running")?;
        Ok(f)
    }

    fn snapshot(&self, force: bool) -> Result<Value> {
        let (projects, due) = self.edit(|b| {
            Ok((
                b.projects.clone(),
                force || (b.interval != 0 && now().saturating_sub(b.checked) >= b.interval * 60),
            ))
        })?;
        if due && !projects.is_empty() {
            let reports = projects
                .iter()
                .map(|p| (p.id, report(&self.0, p, !crate::room::exists(&self.0, p.id))))
                .collect::<Vec<_>>();
            self.edit(|b| {
                for (id, summary) in reports {
                    if let Some(p) = b.projects.iter_mut().find(|p| p.id == id) {
                        p.report = summary;
                    }
                }
                b.checked = now();
                Ok(())
            })?;
        }
        let mut result = self.edit(|b| Ok(json!(b)))?;
        result.as_object_mut().unwrap().remove("memory_sources");
        let ids: Vec<_> = result["projects"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|p| p["id"].as_u64())
            .collect();
        result["room_inbox"] = json!(crate::room::inbox(&self.0, &ids)?);
        Ok(result)
    }

    pub(super) fn forget(&self, id: u64, end: impl FnOnce(String) -> Result<()>) -> Result<()> {
        self.edit(|b| {
            let p = b
                .projects
                .iter()
                .find(|p| p.id == id)
                .ok_or("Unknown project")?;
            if b.jobs
                .iter()
                .any(|j| j.project == id && j.state == "running")
            {
                return Err("Wait for this task to finish".into());
            }
            // A folder re-added but never opened still needs its earlier memory source.
            if let Some(session) = crate::room::inactive_main(&self.0, id)? {
                end(session)?;
                b.memory_sources.insert(p.path.clone(), id);
            }
            b.projects.retain(|p| p.id != id);
            b.jobs.retain(|j| j.project != id);
            Ok(())
        })?;
        // Outside the board lock. The project database stays for memory import.
        #[cfg(not(test))]
        let chats = crate::running;
        #[cfg(test)]
        let chats = || Ok(Vec::new());
        crate::room::remove_worktrees(&self.0, id, chats);
        Ok(())
    }

    // Only Tauri exposes these actions. The MCP tool table has no authority
    // to add directories, enable automation or resolve a human decision.
    pub(super) fn ui(&self, action: &str, v: &Value) -> Result<Value> {
        match action {
            "schedule" | "pause" | "check_now" => self.schedule_action(action, v)?,
            "poll" | "refresh" => return self.snapshot(action == "refresh"),
            "approve" => return self.execute(number(v, "id")?, "review"),
            "add" => {
                let path = PathBuf::from(text(v, "path")?);
                if !path.is_absolute() || !path.is_dir() {
                    return Err("Select an existing project folder".into());
                }
                let path = fs::canonicalize(path).map_err(error)?;
                let profile: Profile =
                    serde_json::from_value(v["profile"].clone()).map_err(error)?;
                profile.flags(false)?;
                self.edit(|b| {
                    if b.projects.iter().any(|p| p.path == path) {
                        return Err("Already managed".into());
                    }
                    b.next += 1;
                    b.projects.push(Project {
                        id: b.next,
                        path,
                        profile,
                        memory: v["memory"] == true,
                        auto: v["auto"] == true,
                        routine: false,
                        report: String::new(),
                        schedule: None,
                    });
                    Ok(())
                })?;
                return self.snapshot(true);
            }
            "apply" => {
                let id = number(v, "project")?;
                let profile: Profile =
                    serde_json::from_value(v["profile"].clone()).map_err(error)?;
                profile.flags(false)?;
                self.edit(|b| {
                    if b.jobs.iter().any(|j| j.project == id && j.active()) {
                        return Err(
                            "Finish outstanding work before changing the project profile".into(),
                        );
                    }
                    let p = b
                        .projects
                        .iter_mut()
                        .find(|p| p.id == id)
                        .ok_or("Unknown project")?;
                    p.profile = profile;
                    p.auto = v["auto"] == true;
                    p.memory = v["memory"] == true;
                    p.routine = false;
                    if let Some(s) = &mut p.schedule {
                        s.pause();
                    }
                    p.report.clear();
                    Ok(())
                })?;
                return self.snapshot(true);
            }
            "interval" => self.edit(|b| {
                let minutes = number(v, "minutes")?;
                if !matches!(minutes, 0 | 15 | 60 | 240) {
                    return Err("Invalid interval".into());
                }
                b.interval = minutes;
                Ok(())
            })?,
            "remove" => self.forget(number(v, "project")?, crate::end_session)?,
            "routine" => self.edit(|b| {
                let id = number(v, "project")?;
                let p = b
                    .projects
                    .iter_mut()
                    .find(|p| p.id == id)
                    .ok_or("Unknown project")?;
                p.routine = v["enabled"] == true;
                Ok(())
            })?,
            "resolve" | "reject" => self.edit(|b| {
                let id = number(v, "id")?;
                let j = b
                    .jobs
                    .iter_mut()
                    .find(|j| j.id == id)
                    .ok_or("Unknown task")?;
                if action == "resolve" && j.state == "decision" {
                    j.answer = text(v, "answer")?.into();
                    j.state = "answered".into();
                } else if action == "reject"
                    && matches!(j.state.as_str(), "review" | "decision" | "proposal")
                {
                    if let Some(s) = b
                        .projects
                        .iter_mut()
                        .find(|p| p.id == j.project)
                        .and_then(|p| p.schedule.as_mut())
                    {
                        s.pause();
                    }
                    j.state = "rejected".into();
                } else {
                    return Err("Decision already handled".into());
                }
                j.updated = now();
                Ok(())
            })?,
            _ => return Err("Unknown dashboard action".into()),
        }
        self.snapshot(false)
    }

    #[cfg(test)]
    pub fn tool(&self, name: &str, v: &Value) -> Result<Value> {
        if name == "project_status" {
            let mut snapshot = self.snapshot(true)?;
            let jobs = snapshot["jobs"].as_array_mut().unwrap();
            let filter = v["project"].as_u64();
            jobs.retain(|j| filter.is_none_or(|id| j["project"] == id));
            jobs.reverse();
            let mut recent = 0;
            jobs.retain(|j| {
                if matches!(
                    j["state"].as_str(),
                    Some("decision" | "review" | "running" | "proposal")
                ) {
                    return true;
                }
                recent += 1;
                recent <= 12
            });
            for job in jobs {
                for field in ["task", "result", "answer"] {
                    if let Some(s) = job[field].as_str() {
                        job[field] = json!(s.chars().take(2000).collect::<String>());
                    }
                }
            }
            if let Some(id) = filter {
                snapshot["projects"]
                    .as_array_mut()
                    .unwrap()
                    .retain(|p| p["id"] == id);
            }
            return Ok(snapshot);
        }
        if !matches!(name, "delegate" | "request_decision" | "propose_goal") {
            return Err("Unknown tool".into());
        }
        let project = number(v, "project")?;
        let task = text(v, "task")?;
        let job = self.edit(|b| {
            let p = b
                .projects
                .iter()
                .find(|p| p.id == project)
                .ok_or("Unknown project")?;
            if b.jobs.iter().any(|j| j.project == project && j.active()) {
                return Err("Project has an outstanding request. Check project_status.".into());
            }
            let routine = p.routine;
            let profile = p.routing(v["model"].as_str(), v["effort"].as_str())?;
            let state = match name {
                "request_decision" => "decision",
                "propose_goal" => "proposal",
                _ => "review",
            };
            Ok((
                b.insert_job(project, task.into(), profile, state, false),
                routine,
            ))
        })?;
        if job.1 && name == "delegate" {
            self.execute(job.0.id, "routine")
        } else {
            Ok(json!(job.0))
        }
    }

    fn execute(&self, id: u64, mode: &str) -> Result<Value> {
        let (job, p, _claim) = self.edit(|b| {
            let j = b
                .jobs
                .iter_mut()
                .find(|j| j.id == id && j.state == "review")
                .ok_or("Task already handled")?;
            let p = b
                .projects
                .iter()
                .find(|p| p.id == j.project)
                .ok_or("Missing project")?;
            if mode == "routine" && !p.routine {
                return Err("Approval required".into());
            }
            let claim = self.claim(p.id)?;
            j.state = "running".into();
            j.updated = now();
            Ok((j.clone(), p.clone(), claim))
        })?;
        let legacy_notes = p.memory && !crate::room::exists(&self.0, p.id);
        let before = legacy_notes
            .then(|| crate::notes::status_time(&p.path))
            .flatten();
        let output = (|| {
            check_path(&p)?;
            let notes = if legacy_notes {
                prepare_memory(&p.path)?;
                MEMORY
            } else {
                ""
            };
            job.profile.run_in(&format!("You are Project Agent. Work only on the bounded task below, using native permissions. Never bypass approval or expand scope. For major, destructive or ambiguous decisions stop before acting and begin your reply with DECISION_REQUIRED: followed by the question and options. Report evidence, changes and any blockers. {notes}\nTask:\n{}",job.task),false,&p.path)
        })();
        if legacy_notes {
            let text = output.as_ref().unwrap_or_else(|e| e);
            crate::notes::record(&p.path, before, job.profile.provider, &job.task, text);
        }
        self.edit(|b| {
            let j = b
                .jobs
                .iter_mut()
                .find(|j| j.id == id)
                .ok_or("Missing task")?;
            let (state, result) = match output {
                Ok(r) if r.trim_start().starts_with("DECISION_REQUIRED:") => ("decision", r),
                Ok(r) => ("reported", r),
                Err(e) => ("failed", e),
            };
            j.updated = now();
            if state == "failed" {
                if let Some(s) = b
                    .projects
                    .iter_mut()
                    .find(|p| p.id == j.project)
                    .and_then(|p| p.schedule.as_mut())
                {
                    s.pause();
                }
            }
            j.state = state.into();
            j.result = result;
            Ok(json!(j))
        })
    }
}

// A session shares the notes of its managed folder. Other folders follow the
// saved preference. The home folder is too broad to hold project notes.
pub fn notes_root(path: &Path, preference: bool) -> Result<Option<PathBuf>> {
    let path = fs::canonicalize(path).map_err(error)?;
    let projects = Store(storage()?).edit(|b| Ok(b.projects.clone()))?;
    if let Some(p) = projects
        .iter()
        .filter(|p| path.starts_with(&p.path))
        .max_by_key(|p| p.path.components().count())
    {
        return Ok(p.memory.then(|| p.path.clone()));
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    Ok((preference && home.as_deref() != Some(&path)).then_some(path))
}

fn check_path(p: &Project) -> Result<()> {
    if fs::canonicalize(&p.path).map_err(error)? != p.path {
        return Err("Project path changed".into());
    }
    Ok(())
}
fn report(root: &Path, p: &Project, legacy_notes: bool) -> String {
    if let Err(e) = check_path(p) {
        return e;
    }
    let dir = match crate::room::workspace::report_dir(root, p.id, &p.path) {
        Ok(Some(dir)) => dir,
        Ok(None) => return "Folder mode · Git disabled".into(),
        Err(reason) => return format!("Git unavailable · {reason}"),
    };
    let mut result = match crate::git::git(
        &dir,
        &[
            "status",
            "--short",
            "--branch",
            "--untracked-files=normal",
            "--",
            ".",
        ],
    ) {
        Ok(s) => s
            .lines()
            .take(15)
            .collect::<Vec<_>>()
            .join("\n")
            .chars()
            .take(1200)
            .collect(),
        Err(_) => String::from("No Git status available"),
    };
    if let Ok(commit) = crate::git::git(&dir, &["log", "-1", "--format=%h %cI", "--", "."]) {
        if !commit.trim().is_empty() {
            result.push_str(&format!("\nLatest commit · {}", commit.trim()));
        }
    }
    if p.memory && legacy_notes {
        let dir = p.path.join(".agent-dashboard");
        if dir.symlink_metadata().is_ok_and(|s| s.is_dir()) {
            if let Some(status) = crate::notes::tail(&dir.join("STATUS.md"), 2048) {
                result.push_str(&format!("\n{status}"));
            }
        }
    }
    result
}

#[tauri::command]
pub async fn manage_projects(action: String, args: Value) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || Store(storage()?).ui(&action, &args))
        .await
        .map_err(error)?
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(name: &str) -> Store {
        let path =
            std::env::temp_dir().join(format!("agent-dashboard-{name}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let store = Store(path);
        for id in 1..=2 {
            let path = store.0.join(format!("project {id}"));
            fs::create_dir(&path).unwrap();
            prepare_memory(&path).unwrap();
            fs::write(
                path.join(".agent-dashboard/STATUS.md"),
                format!("marker-{id}"),
            )
            .unwrap();
            store.ui("add",&json!({"path":path,"profile":{"provider":"claude","model":"sonnet","effort":""},"memory":id==1,"auto":true})).unwrap();
        }
        store
    }
    #[test]
    fn review_and_decisions_survive_restart() {
        let s = fixture("review");
        let payload =
            json!({"project":1,"task":"Prepare a plan","model":"override","effort":"high"});
        assert!(s.tool("approve", &payload).is_err());
        assert!(s
            .tool("delegate", &json!({"project":99,"task":"not registered"}))
            .is_err());
        let j = s.tool("delegate", &payload).unwrap();
        assert_eq!(j["state"], "review");
        assert_eq!(j["profile"]["model"], "sonnet");
        assert_eq!(j["profile"]["effort"], "high");
        let s = Store(s.0);
        assert!(s.tool("delegate", &payload).is_err());
        assert!(s.execute(j["id"].as_u64().unwrap(), "routine").is_err());
        s.ui("reject", &j).unwrap();
        assert!(s.ui("approve", &j).is_err());
        let q = s.tool("request_decision", &payload).unwrap();
        assert!(s.tool("delegate", &payload).is_err());
        assert!(s.tool("resolve", &q).is_err());
        let j2 = s
            .tool(
                "delegate",
                &json!({"project":2,"task":"Work independently"}),
            )
            .unwrap();
        assert_eq!(j2["state"], "review");
        s.ui(
            "resolve",
            &json!({"id":q["id"],"answer":"Keep current scope"}),
        )
        .unwrap();
        let result = s.tool("project_status", &json!({"project":1})).unwrap();
        assert_eq!(result["jobs"][0]["answer"], "Keep current scope");
        assert_eq!(result["jobs"][0]["state"], "answered");
        assert_eq!(result["projects"].as_array().unwrap().len(), 1);
        fs::remove_dir_all(s.0).unwrap();
    }
    #[test]
    fn scheduled_reports_respect_memory_and_scope() {
        let s = fixture("reports");
        assert!(s.ui("interval", &json!({"minutes":1})).is_err());
        let board = s.ui("interval", &json!({"minutes":15})).unwrap();
        assert!(board["projects"][0]["report"]
            .as_str()
            .unwrap()
            .contains("marker-1"));
        assert!(!board.to_string().contains("marker-2"));
        fs::write(
            s.0.join("project 1/.agent-dashboard/STATUS.md"),
            "new-marker",
        )
        .unwrap();
        assert!(!s
            .snapshot(false)
            .unwrap()
            .to_string()
            .contains("new-marker"));
        s.edit(|b| {
            b.checked = now() - 901;
            Ok(())
        })
        .unwrap();
        assert!(s
            .snapshot(false)
            .unwrap()
            .to_string()
            .contains("new-marker"));
        s.ui("remove", &json!({"project":1})).unwrap();
        assert!(!s.snapshot(true).unwrap().to_string().contains("new-marker"));
        assert!(s.0.join("project 1").exists());
        fs::remove_dir_all(s.0).unwrap();
    }
    #[test]
    fn orphan_recovery_never_replays_a_task() {
        let s = fixture("interrupt");
        s.tool("delegate", &json!({"project":1,"task":"One run only"}))
            .unwrap();
        let claim = s.claim(1).unwrap();
        s.edit(|b| {
            b.jobs[0].state = "running".into();
            Ok(())
        })
        .unwrap();
        assert_eq!(s.snapshot(false).unwrap()["jobs"][0]["state"], "running");
        drop(claim);
        assert_eq!(
            s.snapshot(false).unwrap()["jobs"][0]["state"],
            "interrupted"
        );
        fs::remove_dir_all(s.0).unwrap();
    }

    fn goal(s: &Store, work: bool, count: u64) {
        s.ui("schedule",&json!({"project":1,"main":{"provider":"codex","model":"gpt-6.3-astra","effort":"low"},"goal":"Review the status marker. If the report contains marker-1, include that marker in the summary and finish. No changes.","work":work,"minutes":15,"remaining":count})).unwrap();
    }
    #[test]
    fn schedule_only_starts_after_user_approval() {
        let s = fixture("proposal");
        let draft = s
            .tool("propose_goal", &json!({"project":1,"task":"Review status"}))
            .unwrap();
        assert!(s.tool("schedule", &draft).is_err());
        assert!(s.ui("approve", &draft).is_err());
        s.tick(|_, _, _| panic!("Unapproved project")).unwrap();
        let args = json!({"project":1,"main":{"provider":"claude","model":"test","effort":""},"goal":"Review status","minutes":60,"remaining":2,"proposal":draft["id"]});
        s.ui("schedule", &args).unwrap();
        assert!(s.ui("schedule", &args).is_err());
        s.tick(|_, _, _| {
            Ok(r#"{"action":"decision","summary":"Blocked","task":"Proceed?"}"#.into())
        })
        .unwrap();
        assert!(s.ui("check_now", &json!({"project":1})).is_err());
        let job = s.snapshot(false).unwrap()["jobs"][1]["id"].clone();
        s.ui("resolve", &json!({"id":job,"answer":"Stop here"}))
            .unwrap();
        s.ui("check_now", &json!({"project":1})).unwrap();
        s.tick(|_, prompt, _| {
            assert!(prompt.contains("Stop here"));
            Ok(r#"{"action":"done","summary":"Finished"}"#.into())
        })
        .unwrap();
        assert_eq!(
            s.snapshot(false).unwrap()["projects"][0]["schedule"]["remaining"],
            0
        );
        assert!(s.ui("check_now", &json!({"project":1})).is_err());
        fs::remove_dir_all(s.0).unwrap();
    }

    #[test]
    fn schedule_fails_closed_and_does_not_repeat() {
        let s = fixture("limits");
        let delegation = r#"{"action":"delegate","summary":"Needs tests","task":"Run tests","model":"override","effort":"medium"}"#;
        goal(&s, false, 3);
        s.tick(|_, _, _| Ok(delegation.into())).unwrap();
        assert_eq!(s.snapshot(false).unwrap()["jobs"][0]["state"], "failed");
        assert_eq!(
            s.snapshot(false).unwrap()["projects"][0]["schedule"]["next"],
            0
        );
        goal(&s, true, 3);
        s.tick(|_, _, _| Ok("malformed".into())).unwrap();
        assert_eq!(s.snapshot(false).unwrap()["jobs"][1]["state"], "failed");
        s.ui("check_now", &json!({"project":1})).unwrap();
        s.tick(|_, _, _| {
            s.tick(|_, _, _| panic!("concurrent execution")).unwrap();
            s.ui("pause", &json!({"project":1})).unwrap();
            Ok(delegation.into())
        })
        .unwrap();
        assert_eq!(s.snapshot(false).unwrap()["jobs"][2]["state"], "reported");
        s.ui("check_now", &json!({"project":1})).unwrap();
        s.tick(|_, _, _| Ok(delegation.into())).unwrap();
        let b = s.snapshot(false).unwrap();
        assert_eq!(b["jobs"][3]["state"], "review");
        assert_eq!(b["jobs"][3]["profile"]["model"], "sonnet");
        assert_eq!(b["jobs"][3]["profile"]["effort"], "medium");
        assert_eq!(b["projects"][0]["schedule"]["remaining"], 0);
        s.tick(|_, _, _| panic!("exceeded limit")).unwrap();
        fs::remove_dir_all(s.0).unwrap();
    }

    #[test]
    #[ignore = "One billable read-only Codex check in a disposable project"]
    fn live_scheduled_report() {
        let s = fixture("live-report");
        let dir = s.0.join("project 1");
        assert!(std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&dir)
            .status()
            .unwrap()
            .success());
        goal(&s, false, 1);
        s.tick(|main, prompt, path| main.run_in(prompt, true, path))
            .unwrap();
        let result = s.snapshot(false).unwrap();
        let job = &result["jobs"][0];
        assert!(
            matches!(job["state"].as_str(), Some("done" | "reported")),
            "{job}"
        );
        assert!(job["result"].as_str().unwrap().contains("marker-1"));
        assert_eq!(result["projects"][0]["schedule"]["remaining"], 0);
        fs::remove_dir_all(s.0).unwrap();
    }

    #[test]
    #[ignore = "Two Codex and one Claude call in a disposable project"]
    fn live_scheduled_delegation() {
        let s = fixture("live-delegation");
        let dir = s.0.join("project 1");
        assert!(std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&dir)
            .status()
            .unwrap()
            .success());
        let marker = format!("VALIDATION_{}_VALUE", std::process::id());
        fs::write(
            dir.join(".agent-dashboard/MEMORY.md"),
            format!("Test marker: {marker}"),
        )
        .unwrap();
        s.ui("routine", &json!({"project":1,"enabled":true}))
            .unwrap();
        s.ui("schedule",&json!({"project":1,"main":{"provider":"codex","model":"gpt-6.3-astra","effort":"low"},"goal":"Delegate a read-only request to Project to read .agent-dashboard/MEMORY.md and return the test marker there exactly. No file changes. Once Project has reported the marker, include it in your summary and mark done. Do not repeat the request.","work":true,"minutes":60,"remaining":2})).unwrap();
        let run = |profile: &Profile, prompt: &str, dir: &std::path::Path| {
            profile.run_in(prompt, true, dir)
        };
        s.tick(run).unwrap();
        let job = s.snapshot(false).unwrap()["jobs"][0].clone();
        assert_eq!(job["state"], "reported", "{job}");
        assert_eq!(job["profile"]["provider"], "claude", "{job}");
        assert!(job["result"].as_str().unwrap().contains(&marker), "{job}");
        s.ui("routine", &json!({"project":1,"enabled":false}))
            .unwrap();
        s.ui("check_now", &json!({"project":1})).unwrap();
        s.tick(run).unwrap();
        let b = s.snapshot(false).unwrap();
        let job = &b["jobs"][1];
        assert_eq!(job["state"], "done", "{job}");
        assert!(job["result"].as_str().unwrap().contains(&marker), "{job}");
        assert_eq!(b["projects"][0]["schedule"]["remaining"], 0);
        fs::remove_dir_all(s.0).unwrap();
    }
}
