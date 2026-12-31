mod activity;
pub(crate) mod memory;
mod authorization;
pub mod chat;
mod db;
pub mod progress;
mod results;
mod rpc;
mod runner;
pub(crate) mod workspace;
use workspace::FOLDER;

use crate::{
    agents::Profile,
    error,
    management::{self, Store},
};
use authorization::{normalized, Authorization};
use db::{Db, Result};
use serde_json::{json, Value};
pub use results::remove_worktrees;
use std::{
    fs::{self, File},
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use uuid::Uuid;

const ACTIVE: &str = "('queued','running','review_queued','reviewing')";
const INBOX: &str = "('approval','decision')";
const MAX_ACTIVE: usize = 3;
const MAX_DEPTH: u64 = 2;
const MAX_PENDING: usize = 12;

#[derive(Clone)]
pub(super) struct Registered {
    pub notes: bool,
    pub path: PathBuf,
    pub profile: Profile,
    pub memory_source: Option<u64>,
}

struct Room {
    id: u64,
    root: PathBuf,
    data: PathBuf,
    path: PathBuf,
    worker_profile: Profile,
    db: Db,
    // Lets tests point the runner at mock CLIs and short limits.
    #[cfg(test)]
    test_bin: Option<PathBuf>,
    #[cfg(test)]
    test_limits: Option<(std::time::Duration, std::time::Duration)>,
    #[cfg(test)]
    test_grace: Option<std::time::Duration>,
    #[cfg(test)]
    test_chats: Vec<String>,
}

fn value(v: &Value, key: &str, max: usize) -> Result<String> {
    v[key]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= max && !s.contains('\0'))
        .map(str::to_owned)
        .ok_or_else(|| format!("Enter {key} (1–{max} bytes)"))
}

fn optional(v: &Value, key: &str, max: usize) -> Result<String> {
    if v[key].is_null() || v[key] == "" {
        Ok(String::new())
    } else {
        value(v, key, max)
    }
}

fn uuid(text: &str) -> Result<&str> {
    let id = Uuid::parse_str(text).map_err(error)?;
    if id.to_string() != text {
        return Err("Invalid ID".into());
    }
    Ok(text)
}

fn field<'a>(v: &'a Value, field: &str) -> &'a str {
    v[field].as_str().unwrap_or_default()
}

impl Room {
    fn open(root: &Path, id: u64, create: Option<&Profile>) -> Result<Self> {
        Self::open_mode(root, id, create, false)
    }

    fn open_mode(root:&Path,id:u64,create:Option<&Profile>, memory_only:bool)->Result<Self>{
        let Registered {
            path,
            profile,
            memory_source,
            ..
        } = Store(root.into()).room_project(id)?;
        let data = root.join("rooms").join(id.to_string());
        if create.is_some() || memory_only {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&data)
                .map_err(error)?;
        } else if !data.join("project.sqlite3").is_file() {
            return Err("Main has not been set up".into());
        }
        let db = Db::open(&data.join("project.sqlite3"))?;
        if create.is_some() || memory_only {
            if let Some(main) = create { main.flags(true)?; }
            db.exec("PRAGMA journal_mode=WAL")?;
            db.exec(include_str!("schema.sql"))?;
            db.transaction(|| {
                memory::restore(&db, root, memory_source)?;
                if let Some(main)=create {
                    let inserted=db.change(
                        "INSERT OR IGNORE INTO room(id,session,mcp_token,main_profile) VALUES(1,?,?,?)",
                        &[&Uuid::new_v4().to_string(), &Uuid::new_v4().to_string(), &serde_json::to_string(main).map_err(error)?],
                    )?;
                    if inserted==1 {
                        db.exec("INSERT OR IGNORE INTO room_automation(id,mode) VALUES(1,'chat')")?;
                    }
                }
                Ok(())
            })?;
        }
        if db.one("PRAGMA user_version", &[])?["user_version"] == 0 {
            db.transaction(|| {
                db.exec(include_str!("schema.sql"))?;
                // A concurrent room feed can see the database file before setup inserts its room.
                if !memory_only { db.one("SELECT id FROM room WHERE id=1", &[])?; }
                db.exec(
                    "INSERT OR IGNORE INTO room_automation(id,mode)
                    SELECT 1, CASE
                        WHEN allowance>0 AND goal<>'' THEN 'limited'
                        WHEN goal<>'' OR EXISTS(SELECT 1 FROM work) THEN 'off'
                        ELSE 'chat' END FROM room WHERE id=1",
                )?;
                db.exec("PRAGMA user_version=1")
            })?;
        }
        if db.one("PRAGMA user_version", &[])?["user_version"] == 1 {
            db.transaction(|| {
                db.exec(include_str!("schema.sql"))?;
                db.exec("PRAGMA user_version=2")
            })?;
        }
        if db.one("PRAGMA user_version", &[])?["user_version"] == 2 {
            db.transaction(|| {
                db.exec(include_str!("schema.sql"))?;
                // Detect once. Losing .git must never silently enable direct writes.
                let missing = matches!(path.join(".git").symlink_metadata(),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound);
                let (mode, repo) = if !missing || !path.is_dir() {
                    ("git", path.to_str().ok_or("Invalid project path")?)
                } else {
                    (FOLDER, "")
                };
                db.change("INSERT OR IGNORE INTO room_workspace(id,mode,git_dir) VALUES(1,?,?)",
                          &[mode, repo])?;
                db.exec("PRAGMA user_version=3")
            })?;
        }
        if db.one("PRAGMA user_version", &[])?["user_version"] == 3 {
            db.transaction(|| {
                db.exec(include_str!("schema.sql"))?;
                // schema.sql already has the column when it created the table just now.
                if db.query("SELECT 1 FROM pragma_table_info('work') WHERE name='resume'", &[])?.is_empty() {
                    db.exec("ALTER TABLE work ADD COLUMN resume INTEGER NOT NULL DEFAULT 0")?;
                }
                db.exec("PRAGMA user_version=4")
            })?;
        }
        if db.one("PRAGMA user_version", &[])?["user_version"] == 4 {
            db.transaction(|| {
                db.exec(include_str!("schema.sql"))?;
                if db.query("SELECT 1 FROM pragma_table_info('work') WHERE name='warnings'", &[])?.is_empty() {
                    db.exec("ALTER TABLE work ADD COLUMN warnings TEXT NOT NULL DEFAULT ''")?;
                }
                db.exec("PRAGMA user_version=5")
            })?;
        }
        if db.one("PRAGMA user_version",&[])?["user_version"]==5 {
            db.transaction(||memory::migrate(&db))?;
        }
        if db.one("PRAGMA user_version",&[])?["user_version"]==6 {
            db.transaction(|| {
                db.exec(include_str!("schema.sql"))?;
                db.exec("PRAGMA user_version=7")
            })?;
        }
        if db.one("PRAGMA user_version",&[])?["user_version"]==7 {
            db.transaction(|| {
                db.exec(include_str!("schema.sql"))?;
                db.exec("PRAGMA user_version=8")
            })?;
        }
        let room=Self {
            id,
            root: root.into(),
            data,
            path,
            worker_profile: profile,
            db,
            #[cfg(test)]
            test_bin: None,
            #[cfg(test)]
            test_limits: None,
            #[cfg(test)]
            test_grace: None,
            #[cfg(test)]
            test_chats: Vec::new(),
        };
        if create.is_some() || memory_only { room.sync_memory(); }
        Ok(room)
    }

    fn settings(&self) -> Result<Value> {
        self.db.one(
            "SELECT r.session,r.main_profile,r.allowance,r.goal,a.mode,a.chain_limit,a.worker_override
             FROM room r JOIN room_automation a ON a.id=r.id WHERE r.id=1",
            &[],
        )
    }

    fn work(&self, id: &str) -> Result<Value> {
        let mut value = self.db.one("SELECT * FROM work WHERE id=?", &[uuid(id)?])?;
        value.as_object_mut().unwrap().remove("mcp_token");
        results::expand_warnings(&mut value);
        Ok(value)
    }

    fn transition(&self, id: &str, before: &str, state: &str) -> Result<()> {
        if self.db.change(
            "UPDATE work SET state=?,updated=unixepoch() WHERE id=? AND state=?",
            &[state, id, before],
        )? != 1
        {
            return Err(format!("Work is no longer {before}"));
        }
        self.event(id, state)
    }

    fn event(&self, work: &str, kind: &str) -> Result<()> {
        self.db
            .change("INSERT INTO events(work,kind) VALUES(?,?)", &[work, kind])?;
        Ok(())
    }

    fn count(&self, states: &str) -> Result<usize> {
        Ok(self.db.one(
            &format!("SELECT count(*) AS total FROM work WHERE state IN {states}"),
            &[],
        )?["total"]
            .as_u64()
            .unwrap_or_default() as usize)
    }

    fn ready(&self, except: &str) -> Result<()> {
        if self.db.one(
            "SELECT count(*) AS total FROM work WHERE state='decision' AND id<>?",
            &[except],
        )?["total"]
            != 0
        {
            return Err("Resolve open project decisions first".into());
        }
        if self.count(ACTIVE)? >= MAX_ACTIVE {
            return Err("Project has three active missions".into());
        }
        Ok(())
    }

    fn approved_base(&self, source: &str) -> Result<String> {
        if fs::canonicalize(&self.path).map_err(error)? != self.path {
            return Err("Managed path changed".into());
        }
        let direct = self.workspace()?["mode"] == FOLDER;
        if direct && (self.path.parent().is_none()
            || std::env::var_os("HOME").map(PathBuf::from).as_ref() == Some(&self.path))
        {
            return Err("Choose a project folder other than the filesystem root or home directory".into());
        }
        if !source.is_empty() {
            let src = self.work(source)?;
            if src["role"] != "coding"
                || src["outcome"] != "completed"
                || !matches!(
                    field(&src, "state"),
                    "review_queued" | "reviewing" | "completed" | "decision" | "answered"
                )
                || direct != (src["base"] == FOLDER)
                || !self.job_dir(&src).is_dir()
            {
                return Err("Choose a completed coding mission in this workspace".into());
            }
            if !direct {
                let common = |dir: &Path| crate::git::git(dir, &["rev-parse", "--path-format=absolute", "--git-common-dir"]);
                if common(&self.git_base_dir()?)? != common(&self.worktree(source))? {
                    return Err("The coding mission belongs to another repository".into());
                }
            }
            return Ok(field(&src, "base").into());
        }
        if direct {
            return Ok(FOLDER.into());
        }
        crate::git::git(&self.git_base_dir()?, &["rev-parse", "--verify", "HEAD^{commit}"])
            .map(|s| s.trim().to_owned())
            .map_err(|_| "Workers need a Git repository with a commit".into())
    }

    fn excluded_changes(&self, source: &str) -> Result<&'static str> {
        if !source.is_empty() {
            return Ok("0");
        }
        let dirty = crate::git::git(
            &self.git_base_dir()?,
            &["status", "--porcelain=v1", "--untracked-files=normal"],
        )?;
        Ok(if dirty.is_empty() { "0" } else { "1" })
    }

    fn worktree(&self, id: &str) -> PathBuf {
        self.data.join("worktrees").join(id)
    }

    // Only the current local hook can attest to the submitted text.
    // Other entry points can only create reviewed work or inherit a saved authorization.
    fn delegate(&self, input: &Value) -> Result<Value> {
        let warnings = self.draft_warnings(input);
        self.db.transaction(|| {
            if self.matches_prompt(input)? {
                let auth = self.authorization(input)?;
                self.insert_work(input, "", 0, Some(&auth), &warnings)
            } else {
                let mut job = self.insert_work(input, "", 0, None, &warnings)?;
                self.event(field(&job, "id"), "unverified_authorization")?;
                job["unverified"] = json!(1);
                Ok(job)
            }
        })
    }

    fn insert(&self, input: &Value, parent: &str, depth: u64) -> Result<Value> {
        let warnings = self.draft_warnings(input);
        self.db
            .transaction(|| self.insert_work(input, parent, depth, None, &warnings))
    }

    fn insert_work(
        &self,
        input: &Value,
        parent: &str,
        depth: u64,
        authorization: Option<&Authorization>,
        warnings: &str,
    ) -> Result<Value> {
        let role = value(input, "role", 12)?;
        if !matches!(role.as_str(), "report" | "research" | "simple" | "coding" | "review" | "qa") {
            return Err("Choose role report, research, simple, coding, review or qa".into());
        }
        let risk = value(input, "risk", 16)?;
        if !matches!(risk.as_str(), "routine" | "human") {
            return Err("Choose risk routine or human".into());
        }
        let task = value(input, "task", 4096)?;
        let acceptance = value(input, "acceptance", 1024)?;
        let source = optional(input, "source", 36)?;
        if !matches!(role.as_str(), "review" | "qa") && !source.is_empty() {
            return Err(
                "Only review and QA can use a coding mission as their source."
                    .into(),
            );
        }
        let assignment = normalized(&[&role, &task, &source]);
        if let Some(auth) = authorization {
            if let Some(previous) = self
                .db
                .query(
                    "SELECT work FROM authorized_work WHERE authorization=? AND assignment=?",
                    &[&auth.id, &assignment],
                )?
                .first()
            {
                let mut existing = self.work(field(previous, "work"))?;
                existing["reused"] = json!(true);
                return Ok(existing);
            }
            if auth.remaining() == 0 {
                return Err(
                    "The handoff limit for this user authorization has been reached".into(),
                );
            }
        }
        if !source.is_empty() {
            self.approved_base(&source)?;
        }
        if self.count(INBOX)? >= MAX_PENDING {
            return Err("Resolve outstanding requests before adding more".into());
        }
        let settings = self.settings()?;
        let limited = settings["mode"] == "limited"
            && settings["allowance"].as_u64().unwrap_or_default() > 0
            && !field(&settings, "goal").is_empty()
            && input["goal"] == settings["goal"];
        let automatic =
            authorization.is_some() && risk == "routine" && (settings["mode"] == "chat" || limited);
        let (state, base, excludes_changes) = if automatic {
            self.ready(parent)?;
            let (base, excludes_changes) = self.prepare_workspace(&role, &source)?;
            self.debit(authorization.unwrap())?;
            if limited {
                self.db
                    .change("UPDATE room SET allowance=allowance-1 WHERE id=1", &[])?;
            }
            ("queued", base, excludes_changes)
        } else {
            ("approval", String::new(), "0")
        };
        let id = Uuid::new_v4().to_string();
        let profile = self.worker_profile()?.for_mission(&role);
        profile.flags(false)?;
        let profile = serde_json::to_string(&profile).map_err(error)?;
        self.db.change(
            "INSERT INTO work(id,mcp_token,role,task,acceptance,risk,state,profile,base,excludes_changes,source,parent,depth,warnings) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            &[&id,&Uuid::new_v4().to_string(),&role,&task,&acceptance,&risk,state,&profile,&base,excludes_changes,&source,parent,&depth.to_string(),warnings],
        )?;
        if let Some(auth) = authorization {
            self.db.change(
                "INSERT INTO authorized_work(work,authorization,assignment,legacy_goal) VALUES(?,?,?,?)",
                &[&id, &auth.id, &assignment, if automatic && limited { field(&settings,"goal") } else { "" }],
            )?;
        }
        self.event(&id, state)?;
        self.work(&id)
    }

    fn approve(&self, id: &str) -> Result<Value> {
        let warnings = self.draft_warnings(&self.work(id)?);
        self.db.transaction(|| self.approve_work(id, &warnings))
    }

    fn approve_work(&self, id: &str, warnings: &str) -> Result<Value> {
        let job = self.work(id)?;
        if job["state"] != "approval" {
            return Err("This mission is no longer waiting for approval".into());
        }
        self.ready(id)?;
        if let Some(auth) = self.work_authorization(id)? {
            self.debit(&auth)?;
        }
        let (base, excludes_changes) = self.prepare_workspace(field(&job,"role"), field(&job,"source"))?;
        self.db.change(
            "UPDATE work SET base=?,excludes_changes=?,warnings=? WHERE id=?",
            &[&base, excludes_changes, warnings, id],
        )?;
        self.transition(id, "approval", "queued")?;
        self.work(id)
    }

    // A run that stopped before returning a result can continue its native session.
    fn resumable(&self, job: &Value) -> Result<()> {
        if !matches!(field(job, "state"), "failed" | "interrupted")
            || job["role"] == "decision"
            || !field(job, "outcome").is_empty()
            || field(job, "base").is_empty()
        {
            return Err("Only a mission that stopped before returning a result can be resumed".into());
        }
        self.session_dir(job)?;
        let profile: Profile = serde_json::from_str(field(job, "profile")).map_err(error)?;
        let session = self
            .chat_id(field(job, "id"), profile.provider)
            .ok_or("No saved native worker session was found")?;
        if profile.provider == crate::Provider::Claude && !self.has_transcript(&session) {
            return Err("The Claude worker transcript is unavailable.".into());
        }
        Ok(())
    }

    fn has_transcript(&self, session: &str) -> bool {
        #[cfg(test)]
        if let Some(dir) = &self.test_bin {
            return dir.join(format!("{session}.transcript")).is_file();
        }
        crate::history::has_transcript(session)
    }

    // Fails closed: an unreadable tmux server must not allow a second writer.
    fn chat_open(&self, id: &str) -> Result<bool> {
        #[cfg(test)]
        let sessions = self.test_chats.clone();
        #[cfg(not(test))]
        let sessions = crate::running()?;
        Ok(sessions.iter().any(|key| key == id))
    }

    // The CLI wrapper can outlive a killed runner until its kill-after grace ends.
    fn shutting_down(&self, id: &str) -> Result<()> {
        let pid = fs::read_to_string(self.data.join(format!("{id}.pid")))
            .ok()
            .and_then(|text| text.trim().parse::<u32>().ok());
        // The name check guards against a reused pid; a zombie has no command line.
        let live = pid
            .and_then(|pid| fs::read(format!("/proc/{pid}/cmdline")).ok())
            .is_some_and(|line| line.split(|byte| *byte == 0).next() == Some(&b"timeout"[..]));
        if live {
            return Err("The previous run is still shutting down. Try again in a few seconds.".into());
        }
        Ok(())
    }

    fn resume(&self, id: &str) -> Result<()> {
        // Keeps the workspace from being discarded between the check and the queueing.
        let _workspace = self.workspace_lock()?;
        self.db.transaction(|| {
            let job = self.work(id)?;
            self.resumable(&job)?;
            self.shutting_down(id)?;
            if self.chat_open(id)? {
                return Err("End this mission's chat session first. Hiding its tab keeps it running.".into());
            }
            self.ready(id)?;
            if job["base"] == FOLDER {
                self.one_folder_writer(field(&job, "role"))?;
            }
            // An archived run would be invisible, and a decision from it would block the project.
            self.db.change("UPDATE work SET resume=1,summary='',archived=0 WHERE id=?", &[id])?;
            self.event(id, "resumed")?;
            self.transition(id, field(&job, "state"), "queued")
        })
    }

    // Returns the mission to start: the same one for a review, otherwise a fresh copy.
    fn retry(&self, id: &str) -> Result<String> {
        let old = self.work(id)?;
        let review_only = old["state"] == "review_failed" || (old["state"] == "interrupted" && !field(&old, "outcome").is_empty());
        let warnings = if review_only { String::new() } else { self.draft_warnings(&old) };
        self.db.transaction(|| {
            let job = self.work(id)?;
            let state = field(&job, "state");
            // A saved worker result only needs Main's review again.
            if state == "review_failed" || (state == "interrupted" && !field(&job, "outcome").is_empty()) {
                self.ready(id)?;
                let mut summary = field(&job, "summary");
                for note in [runner::REVIEW_ERROR, runner::RUNNER_STOPPED] {
                    summary = summary.split(&format!("\n{note}")).next().unwrap_or_default();
                }
                self.db.change("UPDATE work SET summary=?,archived=0 WHERE id=?", &[summary, id])?;
                self.event(id, "retried")?;
                self.transition(id, state, "review_queued")?;
                return Ok(id.into());
            }
            if !matches!(state, "failed" | "interrupted" | "blocked") || job["role"] == "decision" {
                return Err("Only stopped missions can be retried".into());
            }
            // Folder copies write the same files an orphaned run may still be using.
            if job["base"] == FOLDER {
                self.shutting_down(id)?;
            }
            // Deliberately not linked to the chat authorization: this click authorizes the
            // copy, (authorization, assignment) is unique and stays with the old job, so
            // the copy's follow-ups wait for approval.
            let draft = json!({"role":job["role"],"risk":job["risk"],"task":job["task"],
                "acceptance":job["acceptance"],"source":job["source"]});
            let copy = self.insert_work(&draft, "", 0, None, &warnings)?;
            let copy = field(&copy, "id");
            self.event(copy, "created_in_dashboard")?;
            self.approve_work(copy, &warnings)?;
            self.event(id, "retried")?;
            Ok(copy.into())
        })
    }

    fn decision(&self, input: &Value) -> Result<Value> {
        let question = value(input, "question", 1024)?;
        let options = value(input, "options", 2048)?;
        let recommendation = optional(input, "recommendation", 1024)?;
        let id = Uuid::new_v4().to_string();
        self.db.transaction(|| {
            if self.count(INBOX)? >= MAX_PENDING {
                return Err("Resolve outstanding requests before adding more".into());
            }
            self.db.change("INSERT INTO work(id,role,task,acceptance,risk,state,profile,summary) VALUES(?,'decision',?,?,'human','decision','{}',?)", &[&id,&question,&options,&recommendation])?;
            self.event(&id, "decision")?;
            self.work(&id)
        })
    }

    fn status(&self) -> Result<Value> {
        let settings = self.settings()?;
        let work = self.db.query("SELECT id,role,state,outcome,base,source,substr(task,1,180) AS title,updated FROM work WHERE archived=0 ORDER BY rowid DESC LIMIT 12",&[])?;
        Ok(json!({
            "project":self.id,"path":self.path,"workspace":self.workspace()?,"automation":{
                "mode":settings["mode"], "max_handoffs_per_authorization":settings["chain_limit"],
                "legacy_remaining":settings["allowance"],"legacy_goal":settings["goal"]
            },
            "recent":work,"startup":{"main_instructions_bytes":rpc::MAIN_GUIDE.len()}
        }))
    }

    fn recorded_model(&self, id: &str) -> Option<String> {
        use std::io::{BufRead, BufReader, Read};
        let file = File::open(self.data.join(format!("{id}.log"))).ok()?;
        for line in BufReader::new(file.take(96 * 1024)).lines().map_while(std::result::Result::ok) {
            if line == "Main received a project result." { break; }
            if !line.contains("\"model\"") { continue; }
            let Ok(event) = serde_json::from_str::<Value>(&line) else { continue };
            if event["type"] == "system" && event["subtype"] == "init" {
                return event["model"].as_str().map(str::to_owned);
            }
        }
        None
    }

    fn tail(&self, id: &str) -> Result<String> {
        use std::io::{Read, Seek, SeekFrom};
        let mut file = match File::open(self.data.join(format!("{}.log", uuid(id)?))) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(String::new()),
            Err(e) => return Err(error(e)),
        };
        let len = file.metadata().map_err(error)?.len();
        file.seek(SeekFrom::Start(len.saturating_sub(24_576)))
            .map_err(error)?;
        let mut bytes = Vec::new();
        file.take(24_576).read_to_end(&mut bytes).map_err(error)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    fn wake(&self, id: &str) -> Result<()> {
        uuid(id)?;
        let path = self
            .data
            .parent()
            .and_then(Path::parent)
            .ok_or("Missing data path")?;
        use std::os::unix::process::CommandExt;
        let mut child = Command::new(crate::dashboard_executable()?)
            .arg("--room-run")
            .arg(path)
            .args([&self.id.to_string(), id])
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(error)?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }

    fn refresh(&self) -> Result<Value> {
        let mut jobs = self.db.query(
            "SELECT *, EXISTS(SELECT 1 FROM events e WHERE e.work=work.id AND e.kind='unverified_authorization') AS unverified FROM work WHERE archived=0 ORDER BY rowid DESC",
            &[],
        )?;
        for job in &mut jobs {
            job.as_object_mut().unwrap().remove("mcp_token");
            results::expand_warnings(job);
            if job["role"] != "decision" && job["state"] != "approval" {
                job["worktree"] = json!(self.job_dir(job));
            }
        }
        Ok(
            json!({ "project":self.id,"path":self.path,"settings":self.settings()?,"workspace":self.workspace()?,
            "worker_profile":self.worker_profile()?,
            "jobs":jobs,"archived":self.db.one("SELECT count(*) AS total FROM work WHERE archived=1",&[])?["total"],
            "memory":self.db.query("SELECT id,kind,title,status,author,run,created FROM memory ORDER BY id DESC LIMIT 12",&[])? }),
        )
    }

    fn ui(&self, action: &str, input: &Value) -> Result<Value> {
        match action {
            "view" => return self.refresh(),
            "reliability" => return Ok(json!(self.db.query(include_str!("reliability.sql"), &[])?)),
            "workspace" => self.save_workspace(input)?,
            "progress" => return self.progress(),
            "history" => {
                return Ok(json!(self.db.query(
                "SELECT id,role,task,state FROM work WHERE archived=1 ORDER BY rowid DESC LIMIT 40",
                &[]
            )?))
            }
            "changes" => {
                let id = uuid(field(input, "id"))?;
                if self.work(id)?["base"] == FOLDER { return Ok(json!([])); }
                let dir = self.worktree(id);
                if dir.canonicalize().ok().as_ref() != Some(&dir) {
                    return Err("Worktree unavailable".into());
                }
                return Ok(json!(crate::git::mission_changes(&dir)?));
            }
            "job" => {
                let id = value(input, "id", 36)?;
                let mut job = self.inspect_work(&id)?;
                job["log"] = json!(self.tail(&id)?);
                job["events"] = json!(self.db.query(
                    "SELECT kind,created FROM events WHERE work=? ORDER BY id", &[&id],
                )?);
                job["charges"] = self.db.one("SELECT sum(micros) micros, count(*)-count(micros) unpriced FROM mission_calls WHERE work=?", &[&id])?;
                job["native_model"] = json!(self.recorded_model(&id));
                job["can_resume"] = json!(self.resumable(&job).is_ok());
                if job["role"] != "decision" && !field(&job, "base").is_empty() {
                    job["worktree"] = json!(self.job_dir(&job));
                    if !matches!(field(&job,"state"), "queued" | "running" | "reviewing" | "review_queued") {
                        if let Err(message) = self.chat(&id, &job) {
                            job["chat_error"] = json!(message);
                        }
                    }
                }
                self.workspace_facts(&mut job)?;
                return Ok(job);
            }
            "apply" => {
                if let Some(note) = self.apply(&value(input, "id", 36)?)? {
                    let mut view = self.refresh()?;
                    view["note"] = json!(note);
                    return Ok(view);
                }
            }
            "discard_workspace" => {
                let id = value(input, "id", 36)?;
                self.discard_workspace(&id, input["confirm_unapplied"] == true)?;
            }
            "workspace_size" => return Ok(self.workspace_size()),
            "automation" => self.ui_automation(input)?,
            "grant" => {
                let count = input["count"]
                    .as_u64()
                    .filter(|n| *n <= 12)
                    .ok_or("Choose 0–12 missions")?;
                let goal = if count == 0 {
                    String::new()
                } else {
                    value(input, "goal", 1024)?
                };
                self.db.transaction(|| {
                    self.db.change(
                        "UPDATE room SET allowance=?,goal=? WHERE id=1",
                        &[&count.to_string(), &goal],
                    )?;
                    self.db.change(
                        "UPDATE room_automation SET mode=? WHERE id=1",
                        &[if count == 0 { "off" } else { "limited" }],
                    )?;
                    Ok(())
                })?;
            }
            "create_mission" => {
                // Dashboard drafts always wait for explicit approval, even in chat mode.
                let draft = json!({
                    "role":input["role"], "risk":"human", "task":input["task"],
                    "acceptance":input["acceptance"], "source":input["source"]
                });
                let warnings = self.draft_warnings(&draft);
                self.db.transaction(|| {
                    let job = self.insert_work(&draft, "", 0, None, &warnings)?;
                    self.event(field(&job, "id"), "created_in_dashboard")
                })?;
            }
            "edit_mission" => {
                let id = value(input, "id", 36)?;
                let task = value(input, "task", 4096)?;
                let acceptance = value(input, "acceptance", 1024)?;
                self.db.transaction(|| {
                    let job = self.work(&id)?;
                    if job["state"] != "approval" {
                        return Err("Only missions awaiting approval can be edited. Make a copy instead.".into());
                    }
                    if job["task"] != input["original_task"] || job["acceptance"] != input["original_acceptance"] {
                        return Err("The assignment changed. Reopen the editor to see the latest version.".into());
                    }
                    let assignment = normalized(&[field(&job, "role"), &task, field(&job, "source")]);
                    self.db.change("UPDATE authorized_work SET assignment=? WHERE work=?", &[&assignment, &id])?;
                    self.db.change(
                        "UPDATE work SET task=?,acceptance=?,updated=unixepoch() WHERE id=? AND state='approval'",
                        &[&task, &acceptance, &id],
                    )?;
                    self.event(&id, "edited")
                })?;
            }
            "approve" => {
                let id = value(input, "id", 36)?;
                self.approve(&id)?;
                self.wake(&id)?;
            }
            "resume" => {
                let id = value(input, "id", 36)?;
                self.resume(&id)?;
                self.wake(&id)?;
            }
            "retry" => {
                let id = value(input, "id", 36)?;
                let next = self.retry(&id)?;
                self.wake(&next)?;
            }
            "reject" => {
                let id = value(input, "id", 36)?;
                self.db.transaction(|| {
                    let job = self.work(&id)?;
                    if !matches!(field(&job, "state"), "approval" | "decision") {
                        return Err("This request was already handled".into());
                    }
                    self.transition(&id, field(&job, "state"), "rejected")
                })?;
            }
            "answer" => {
                let id = value(input, "id", 36)?;
                let answer = value(input, "answer", 2048)?;
                self.db.transaction(|| {
                    self.transition(&id,"decision","answered")?;
                    self.db.change("UPDATE work SET answer=? WHERE id=?", &[&answer,&id])?;
                    let job = self.work(&id)?;
                    let title = field(&job,"task").chars().take(120).collect::<String>();
                    if !memory::secret(&title) && !memory::secret(&answer) {
                        self.db.change("INSERT INTO memory(kind,title,body,evidence,status,author,run,updated,verified_by) VALUES('decision',?,?,?,'verified','human',?,unixepoch(),'human')", &[&title,&answer,"Recorded in Dashboard",&id])?;
                    }
                    Ok(())
                })?;
                self.sync_memory();
            }
            "archive" | "restore" => {
                let id = value(input, "id", 36)?;
                let flag = if action == "archive" { "1" } else { "0" };
                if self.db.change(&format!("UPDATE work SET archived=? WHERE id=? AND state NOT IN {ACTIVE} AND state NOT IN {INBOX}"),&[flag,&id])? != 1 {
                    return Err("Only finished missions can be archived".into());
                }
            }
            "verify" | "reject_memory" | "retire" => {
                self.review_memory(action,input)?;
                if !exists(&self.root,self.id){return Ok(json!({}));}
            }
            "memory" => return self.memory_query(input),
            _ => return Err("Unknown project room action".into()),
        }
        self.refresh()
    }
}

pub fn main_arguments(
    project: u64,
    path: &Path,
    session: &str,
    provider: crate::Provider,
    resuming: bool,
) -> Result<Vec<String>> {
    let root = management::storage()?;
    let room = Room::open(&root, project, None)?;
    let settings = room.settings()?;
    let main: Profile = serde_json::from_str(field(&settings, "main_profile")).map_err(error)?;
    if settings["session"] != session
        || room.path != fs::canonicalize(path).map_err(error)?
        || main.provider != provider
    {
        return Err("Project Main launch does not match the registered session".into());
    }
    room.db.exec("DELETE FROM main_prompt")?;
    let mut args = main.for_mission("main").flags(true)?;
    args.extend(authorization::main_restrictions(provider, resuming));
    let auth = room.db.one("SELECT mcp_token FROM room WHERE id=1", &[])?;
    args.extend(rpc::arguments(
        &root,
        project,
        field(&auth, "mcp_token"),
        provider,
        Some(rpc::MAIN_GUIDE),
    )?);
    Ok(args)
}

#[tauri::command]
pub async fn project_room(project: u64, action: String, args: Value) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        let root = management::storage()?;
        if action == "setup" {
            let main = serde_json::from_value::<Profile>(args["main"].clone())
                .map_err(error)?.for_mission("main");
            if main.model.is_empty() {
                return Err("Choose a Main model in Agent settings".into());
            }
            let room = Room::open(&root, project, Some(&main))?;
            return room.refresh();
        }
        if matches!(action.as_str(),"memory"|"progress"|"verify"|"reject_memory"|"retire"|"memory_list"|"memory_sync") {
            let room=if has_db(&root,project){Room::open(&root,project,None)?}else{Room::open_mode(&root,project,None,true)?};
            if action=="memory_list"{return room.memory_list(&args)}
            if action=="memory_sync"{room.sync_memory();return Ok(json!({}))}
            return room.ui(&action,&args)
        }
        if !exists(&root,project){return Err("Main has not been set up".into());}
        Room::open(&root, project, None)?.ui(&action, &args)
    })
    .await
    .map_err(error)?
}

#[tauri::command]
pub fn room_worker_default(profile: Profile, initialize: bool) -> Result<()> {
    authorization::set_worker_default(&management::storage()?, &profile, initialize)
}
pub use rpc::serve;
pub use runner::{recover, run};

pub fn file_root(project: u64, id: &str, write: bool) -> Result<PathBuf> {
    let room = Room::open(&management::storage()?, project, None)?;
    let job = room.work(id)?;
    if field(&job, "base").is_empty() || job["role"] == "decision" {
        return Err("No mission workspace".into());
    }
    if write && matches!(field(&job, "state"), "queued" | "running" | "review_queued" | "reviewing") {
        return Err("Wait for Main review before editing".into());
    }
    room.session_dir(&job)
}

#[tauri::command]
pub async fn project_workers() -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        let root = management::storage()?;
        let mut result = Vec::new();
        let entries = match fs::read_dir(root.join("rooms")) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(json!([])),
            Err(e) => return Err(error(e)),
        };
        for entry in entries.flatten() {
            let Ok(id) = entry.file_name().to_string_lossy().parse::<u64>() else { continue };
            let Ok(room) = Room::open(&root,id,None) else { continue };
            let jobs = room.db.query(
                "SELECT id,role,state,created,updated,parent,substr(task,1,240) AS task,profile,substr(trim(summary,char(10)),1,160) AS preview FROM work WHERE role<>'decision' AND base<>'' AND archived=0 ORDER BY rowid DESC LIMIT 40",
                &[],
            )?;
            for mut job in jobs {
                job["project"] = json!(id);
                job["path"] = json!(room.path);
                if job["state"] == "running" {
                    if let Some(activity) = room.activity(field(&job, "id")) {
                        job["latest"] = json!(activity["steps"].as_array().and_then(|steps| steps.last()));
                        job["step_count"] = activity["count"].clone();
                    }
                }
                result.push(job);
            }
        }
        Ok(json!(result))
    }).await.map_err(error)?
}

pub fn exists(root:&Path,project:u64)->bool{
    has_db(root, project) && Db::open(&root.join(format!("rooms/{project}/project.sqlite3")))
        .and_then(|db|db.one("SELECT id FROM room WHERE id=1",&[])).is_ok()
}
pub fn record_prompt(project:u64, session:&str, event:&Value)->Result<String>{
    let room=Room::open(&management::storage()?, project, None)?;
    room.record_prompt(session,event)
}

pub fn enable_memory(root:&Path,project:u64)->Result<()>{
    Room::open_mode(root,project,None,true).map(|_|())
}
pub fn has_db(root: &Path, project: u64) -> bool {
    root.join("rooms")
        .join(project.to_string())
        .join("project.sqlite3")
        .is_file()
}

pub fn inactive_main(root: &Path, project: u64) -> Result<Option<String>> {
    if !has_db(root, project) {
        return Ok(None);
    }
    let db = Db::open(
        &root
            .join("rooms")
            .join(project.to_string())
            .join("project.sqlite3"),
    )?;
    let value = db.one(
        &format!("SELECT EXISTS(SELECT 1 FROM work WHERE state IN {ACTIVE}) AS busy"),
        &[],
    )?;
    if value["busy"] == 1 {
        return Err("Wait for this task to finish".into());
    }
    Ok(db
        .query("SELECT session FROM room WHERE id=1", &[])?
        .first()
        .map(|row| field(row, "session").to_owned()))
}

pub fn scheduled_handoff(root: &Path, project: u64, task: &str, goal: &str) -> Result<Value> {
    let room = Room::open(root, project, None)?;
    room.insert(&json!({
        "role":"coding","risk":"human","task":task,
        "acceptance":"Stay within the approved scheduled goal. Report the checks you ran and any blockers.",
        "goal":goal
    }),"",0)
}

#[cfg(test)]
mod tests;

pub fn inbox(root: &Path, projects: &[u64]) -> Result<Vec<Value>> {
    let mut items = Vec::new();
    for &project in projects {
        if !has_db(root, project) {
            continue;
        }
        let db = Db::open(
            &root
                .join("rooms")
                .join(project.to_string())
                .join("project.sqlite3"),
        )?;
        let waiting=db.one("SELECT count(*) AS n FROM memory WHERE status='proposed'",&[])?["n"].as_u64().unwrap_or(0);
        if waiting>0 {items.push(json!({"id":format!("memory-{project}"),"project":project,"state":"memory","task":format!("{waiting} memories awaiting review")}));}
        for mut row in db.query("SELECT id,role,state,substr(task,1,200) AS task FROM work WHERE state IN ('approval','decision') ORDER BY rowid DESC",&[])? {
            row["project"] = json!(project);
            items.push(row);
        }
    }
    Ok(items)
}
