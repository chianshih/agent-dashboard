use super::*;
use crate::Provider;

fn git(path: &Path, args: &[&str]) -> String {
    crate::git::git(path, args).unwrap()
}

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("dashboard-room-test-{}", Uuid::new_v4()));
        fs::create_dir(&root).unwrap();
        for name in ["alpha", "beta"] {
            let path = root.join(name);
            fs::create_dir(&path).unwrap();
            git(&path, &["init", "-q", "-b", "main"]);
            fs::write(path.join("tracked"), "base\n").unwrap();
            git(&path, &["add", "tracked"]);
            git(
                &path,
                &[
                    "-c",
                    "user.name=Fixture",
                    "-c",
                    "user.email=test@example.invalid",
                    "-c",
                    "commit.gpgsign=false",
                    "commit",
                    "-qm",
                    "Initial",
                ],
            );
            Store(root.clone())
                .ui(
                    "add",
                    &json!({"path":path,"profile":profile(),"memory":true}),
                )
                .unwrap();
        }
        Self(root)
    }
    fn room(&self, id: u64) -> Room {
        Room::open(&self.0, id, Some(&profile())).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
fn profile() -> Profile {
    Profile {
        provider: Provider::Codex,
        model: "fixture".into(),
        effort: "low".into(),
    }
}
fn args(role: &str, risk: &str) -> Value {
    json!({"role":role,"risk":risk,"task":"Handle a single bounded check",
        "acceptance":"Return the observed result","goal":"Prove the fixture"})
}

fn confirmed_args(room:&Room, role: &str, risk: &str, turn: &str) -> Value {
    room.db.change("INSERT OR REPLACE INTO main_prompt SELECT 1,session,?,'開始做' FROM room", &[turn]).unwrap();
    let mut input = args(role, risk);
    input["user_authorization"] = json!({"turn":turn,"quote":"開始做","scope":"Prove the fixture"});
    input
}

#[test]
fn forget_preserves_only_memory_for_the_same_folder() {
    let f = Fixture::new();
    let store = Store(f.0.clone());
    let old = f.room(1);
    let identity = |room: &Room| {
        room.db
            .one("SELECT session,mcp_token FROM room", &[])
            .unwrap()
    };
    let before = identity(&old);
    let token = field(&before, "mcp_token");
    let record = rpc::call(
        &old,
        token,
        "memory_write",
        &json!({
            "kind":"finding","title":"Keep me","body":"Saved context","evidence":"Fixture"
        }),
        false,
    )
    .unwrap();
    old.ui("verify", &record).unwrap();
    old.db
        .exec("UPDATE room SET allowance=3,goal='Old goal'")
        .unwrap();
    let records = |room: &Room| room.db.query("SELECT * FROM memory", &[]).unwrap();
    let expected = records(&old);
    assert_eq!(expected[0]["status"], "verified");
    let add = || {
        let board = store
            .ui(
                "add",
                &json!({"path":old.path.join("."),"profile":profile()}),
            )
            .unwrap();
        board["projects"].as_array().unwrap().last().unwrap()["id"]
            .as_u64()
            .unwrap()
    };
    assert!(store.forget(1, |_| Err("Cannot stop Main".into())).is_err());
    assert_eq!(identity(&f.room(1)), before);
    store
        .forget(1, |session| {
            assert_eq!(session, before["session"]);
            Ok(())
        })
        .unwrap();
    assert!(rpc::call(&old, token, "project_status", &json!({}), false).is_err());
    assert!(records(&f.room(2)).is_empty());
    let unopened = add();
    store.ui("remove", &json!({"project":unopened})).unwrap();
    let id = add();
    let new = f.room(id);
    let after = identity(&new);
    assert_ne!(before["session"], after["session"]);
    assert_ne!(before["mcp_token"], after["mcp_token"]);
    assert_eq!(new.settings().unwrap()["allowance"], 0);
    assert_eq!(records(&new), expected);
    new.db.exec("UPDATE memory SET title='Changed'").unwrap();
    assert_eq!(records(&f.room(id))[0]["title"], "Changed");
    store.forget(id, |_| Ok(())).unwrap();
    assert_eq!(records(&f.room(add()))[0]["title"], "Changed");
}

#[test]
fn mcp_scope_memory_and_handoffs() {
    let f = Fixture::new();
    let alpha = f.room(1);
    let beta = f.room(2);
    let token = |room: &Room| {
        field(
            &room.db.one("SELECT mcp_token FROM room", &[]).unwrap(),
            "mcp_token",
        )
        .to_owned()
    };
    let a = token(&alpha);
    let b = token(&beta);
    assert_ne!(a, b);
    let call = |room: &Room, t: &str, n: &str, v: &Value| rpc::call(room, t, n, v, false);
    for (room, key, other) in [(&alpha, &a, 2), (&beta, &b, 1)] {
        let result = call(room, key, "project_status", &json!({})).unwrap();
        assert_eq!(result["project"], room.id);
        assert!(!result.to_string().contains("mcp_token"));
        assert!(call(room, key, "project_status", &json!({"project":other})).is_err());
        let mut input = args("coding", "routine");
        input["project"] = json!(other);
        assert!(call(room, key, "delegate", &input).is_err());
    }
    assert!(call(&alpha, &b, "project_status", &json!({})).is_err());
    assert!(call(&beta, &a, "project_status", &json!({})).is_err());
    let record = call(&alpha,&a,"memory_write",&json!({"kind":"finding","title":"Alpha sentinel",
        "body":"Selective evidence", "evidence":"Fixture probe","status":"verified","author":"human"})).unwrap();
    assert_eq!(record["status"], "proposed");
    assert_eq!(record["author"], "main:codex");
    assert_ne!(record["run"], a);
    assert!(
        call(&beta, &b, "memory_query", &json!({"query":"sentinel"}))
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(call(&beta, &b, "memory_query", &json!({"id":record["id"]})).is_err());
    alpha.ui("verify", &record).unwrap();
    assert_eq!(
        call(&alpha, &a, "memory_query", &json!({"id":record["id"]})).unwrap()["status"],
        "verified"
    );
    assert_eq!(call(&alpha, &a, "delegate", &args("coding", "routine")).unwrap()["state"], "approval");
    let job = call(
        &alpha,
        &a,
        "delegate",
        &confirmed_args(&alpha, "coding", "routine", "fixture-go-ahead"),
    )
    .unwrap();
    assert_eq!(job["state"], "queued");
    assert!(call(&beta, &b, "handoff_get", &job).is_err());
    assert!(job.get("mcp_token").is_none());
    assert_eq!(
        f.room(1).settings().unwrap()["session"],
        alpha.settings().unwrap()["session"]
    );
    assert!(rpc::MAIN_GUIDE.len() < 1500);
}

#[test]
fn automation_is_bounded_and_recovers_persistent_state() {
    let f = Fixture::new();
    let room = f.room(1);
    fs::write(room.path.join("dirty"), "excluded").unwrap();
    room.ui("grant", &json!({"goal":"Prove the fixture","count":3}))
        .unwrap();
    let human = room.insert(&args("coding", "human"), "", 0).unwrap();
    assert_eq!(human["state"], "approval");
    let a = room
        .delegate(&confirmed_args(&room, "qa", "routine", "legacy-approved"))
        .unwrap();
    let b = room
        .delegate(&confirmed_args(&room, "coding", "routine", "legacy-approved"))
        .unwrap();
    let c = room
        .delegate(&confirmed_args(&room, "review", "routine", "legacy-approved"))
        .unwrap();
    for job in [&a, &b, &c] {
        assert_eq!(job["state"], "queued");
        assert_eq!(job["excludes_changes"], 1);
        assert_eq!(job["base"], git(&room.path, &["rev-parse", "HEAD"]).trim());
    }
    assert_eq!(room.settings().unwrap()["allowance"], 0);
    assert!(room.approve(field(&human, "id")).is_err());
    let decision = room
        .decision(&json!({"question":"Change the product?","options":"Yes or no"}))
        .unwrap();
    let id = field(&a, "id");
    room.db
        .transaction(|| room.transition(id, "queued", "running"))
        .unwrap();
    drop(room);
    let reopened = f.room(1);
    let wake = std::cell::RefCell::new(Vec::new());
    runner::recover_jobs(&reopened, |id| {
        wake.borrow_mut().push(id.to_owned());
        Ok(())
    })
    .unwrap();
    assert_eq!(reopened.work(id).unwrap()["state"], "interrupted");
    assert_eq!(wake.borrow().len(), 2);
    assert_eq!(reopened.settings().unwrap()["allowance"], 0);
    assert!(reopened.approve(field(&human, "id")).is_err());
    reopened
        .ui(
            "answer",
            &json!({"id":decision["id"],"answer":"Keep the product as is"}),
        )
        .unwrap();
    assert_eq!(
        reopened.approve(field(&human, "id")).unwrap()["state"],
        "queued"
    );
    assert_eq!(
        reopened.work(field(&decision, "id")).unwrap()["state"],
        "answered"
    );
}

#[test]
fn chat_resumes_only_the_finished_workers_thread_in_its_own_worktree() {
    let f = Fixture::new();
    let room = f.room(1);
    let job = room.delegate(&confirmed_args(&room, "research", "routine", "chat")).unwrap();
    let id = field(&job, "id");
    let cwd = room.worktree_for(&job).unwrap();
    let thread = Uuid::new_v4().to_string();
    fs::write(room.data.join(format!("{id}.session")), &thread).unwrap();
    assert!(room.chat(id, &job).is_err());
    room.transition(id, "queued", "running").unwrap();
    assert!(room.chat(id, &room.work(id).unwrap()).is_err());
    room.transition(id, "running", "failed").unwrap();
    let finished = room.work(id).unwrap();
    let (path, args) = room.chat(id, &finished).unwrap();
    assert_eq!(path, cwd);
    assert_eq!(&args[..3], &["codex", "resume", "--include-non-interactive"]);
    assert_eq!(args[3], thread);
    assert_eq!(args[5], "read-only");
    assert!(!args.iter().any(|arg| arg.contains("dashboard-room-mcp")));
    assert!(f.room(2).work(id).is_err());
    fs::remove_file(room.data.join(format!("{id}.session"))).unwrap();
    assert!(room.chat(id, &finished).is_err());
}

#[test]
fn isolated_qa_includes_coding_worktree_and_blocked_result_stays_blocked() {
    let f = Fixture::new();
    let room = f.room(1);
    let pending = room.insert(&args("coding", "routine"), "", 0).unwrap();
    let id = field(&pending, "id");
    let coding = room.approve(id).unwrap();
    let worktree = room.worktree_for(&coding).unwrap();
    fs::write(worktree.join("tracked"), "implementation\n").unwrap();
    fs::write(worktree.join("new-file"), "created in the coding worktree").unwrap();
    assert_eq!(
        fs::read_to_string(room.path.join("tracked")).unwrap(),
        "base\n"
    );
    room.db
        .transaction(|| room.transition(id, "queued", "running"))
        .unwrap();
    room.finish_worker(
        id,
        runner::WorkerResult {
            outcome: "completed".into(),
            summary: "Implementation ready".into(),
            evidence: "Fixture files changed".into(),
            question: String::new(),
        },
    )
    .unwrap();
    assert_eq!(room.work(id).unwrap()["state"], "review_queued");
    let mut input = args("qa", "routine");
    input["source"] = json!(id);
    let qa = room.insert(&input, id, 1).unwrap();
    let qa = room.approve(field(&qa, "id")).unwrap();
    let checktree = room.worktree_for(&qa).unwrap();
    assert_ne!(checktree, worktree);
    assert_eq!(
        fs::read_to_string(checktree.join("tracked")).unwrap(),
        "implementation\n"
    );
    assert!(checktree.join("new-file").is_file());
    assert!(!room.path.join("new-file").exists());

    let pending = room.insert(&args("coding", "routine"), "", 0).unwrap();
    let blocked_id = field(&pending, "id");
    room.approve(blocked_id).unwrap();
    room.db
        .transaction(|| room.transition(blocked_id, "queued", "running"))
        .unwrap();
    room.finish_worker(
        blocked_id,
        runner::WorkerResult {
            outcome: "blocked".into(),
            summary: "Missing dependency".into(),
            evidence: "Command unavailable".into(),
            question: String::new(),
        },
    )
    .unwrap();
    room.db
        .transaction(|| room.transition(blocked_id, "review_queued", "reviewing"))
        .unwrap();
    room.finish_review(
        &room.work(blocked_id).unwrap(),
        runner::MainResult {
            action: "follow_up".into(),
            summary: "Implementation needs another check".into(),
            options: String::new(),
            follow_up: args("qa", "routine"),
        },
    )
    .unwrap();
    let blocked = room.work(blocked_id).unwrap();
    assert_eq!(blocked["state"], "blocked");
    assert!(field(&blocked, "summary").contains("no approved result"));
    assert!(room
        .db
        .query("SELECT id FROM work WHERE parent=?", &[blocked_id])
        .unwrap()
        .is_empty());
    assert_eq!(room.work(id).unwrap()["state"], "review_queued");
}

#[test]
fn review_depth_survives_restart_and_room_schedule_excludes_markdown() {
    let f = Fixture::new();
    let room = f.room(1);
    room.ui("grant", &json!({"goal":"Prove the fixture","count":2}))
        .unwrap();
    let pending = room
        .insert(&args("coding", "human"), "", MAX_DEPTH)
        .unwrap();
    let id = field(&pending, "id");
    room.approve(id).unwrap();
    room.db
        .transaction(|| room.transition(id, "queued", "running"))
        .unwrap();
    room.finish_worker(
        id,
        runner::WorkerResult {
            outcome: "completed".into(),
            summary: "Coding completed".into(),
            evidence: "Fixture change".into(),
            question: String::new(),
        },
    )
    .unwrap();
    room.db
        .transaction(|| room.transition(id, "review_queued", "reviewing"))
        .unwrap();
    drop(room);
    let room = f.room(1);
    room.finish_review(
        &room.work(id).unwrap(),
        runner::MainResult {
            action: "follow_up".into(),
            summary: "Main requests one more check".into(),
            options: String::new(),
            follow_up: args("qa", "routine"),
        },
    )
    .unwrap();
    let complete = room.work(id).unwrap();
    assert!(field(&complete, "summary").contains("follow-up limit reached"));
    assert!(room
        .db
        .query("SELECT id FROM work WHERE parent=?", &[id])
        .unwrap()
        .is_empty());
    assert_eq!(room.settings().unwrap()["allowance"], 2);

    fs::create_dir_all(room.path.join(".agent-dashboard")).unwrap();
    for name in ["STATUS", "MEMORY", "DECISIONS"] {
        let _=fs::remove_file(room.path.join(format!(".agent-dashboard/{name}.md")));
        fs::write(
            room.path.join(format!(".agent-dashboard/{name}.md")),
            "LEGACY_NOTES_FIXTURE",
        )
        .unwrap();
    }
    let store = Store(f.0.clone());
    store
        .ui(
            "schedule",
            &json!({"project":1,"main":profile(),"goal":"Run a scheduled check",
        "minutes":60,"remaining":3,"work":true}),
        )
        .unwrap();
    store.tick(|_,prompt,_| {
        assert!(!prompt.contains("LEGACY_NOTES_FIXTURE"));
        assert!(!prompt.contains("recent_activity_newest_first"));
        Ok(json!({"action":"delegate","summary":"Scheduled result","task":"Propose a fixture check"}).to_string())
    }).unwrap();
    let view = room.refresh().unwrap();
    assert!(view["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|job| job["task"] == "Propose a fixture check" && job["state"] == "approval"));
}

#[test]
fn chat_chain_blocks_replay_but_accepts_a_fresh_go_ahead_after_completion() {
    let f = Fixture::new();
    let room = f.room(1);
    assert_eq!(room.settings().unwrap()["mode"], "chat");
    room.ui(
        "automation",
        &json!({"mode":"chat","chain_limit":1,"worker_override":null}),
    )
    .unwrap();
    let initial = confirmed_args(&room, "qa", "routine", "first-go-ahead");
    let first = room.delegate(&initial).unwrap();
    let id = field(&first, "id");
    assert_eq!(first["state"], "queued");
    let duplicate = room.delegate(&initial).unwrap();
    assert_eq!(duplicate["id"], id);
    assert_eq!(duplicate["reused"], true);
    let concurrent = room
        .delegate(&confirmed_args(&room, "qa", "routine", "another-in-flight"))
        .unwrap();
    assert_eq!(concurrent["id"], id);
    assert_eq!(concurrent["reused"], true);
    assert_eq!(room.delegate(&initial).unwrap()["state"],"approval");
    let mut new_scope = confirmed_args(&room,"qa","routine","another-in-flight");
    new_scope["user_authorization"]["scope"] = json!("Different scope");
    assert!(room.delegate(&new_scope).is_err());
    assert!(room
        .delegate(&confirmed_args(&room, "review", "routine", "first-go-ahead"))
        .is_err());

    room.db
        .transaction(|| room.transition(id, "queued", "completed"))
        .unwrap();
    drop(room);
    let reopened = f.room(1);
    assert_eq!(reopened.delegate(&initial).unwrap()["id"], id);
    let later = reopened
        .delegate(&confirmed_args(&reopened, "qa", "routine", "later-go-ahead"))
        .unwrap();
    assert_ne!(later["id"], id);
    assert_eq!(later["state"], "queued");

    reopened
        .ui(
            "automation",
            &json!({"mode":"off","chain_limit":2,"worker_override":null}),
        )
        .unwrap();
    let mut needs_review = confirmed_args(&reopened, "coding", "routine", "human-review");
    needs_review["user_authorization"]["scope"] = json!("A different implementation task");
    let pending = reopened.delegate(&needs_review).unwrap();
    assert_eq!(pending["state"], "approval");
    drop(reopened);
    assert_eq!(f.room(1).settings().unwrap()["mode"], "off");
}

#[test]
fn legacy_rooms_migrate_conservatively_and_worker_overrides_are_local() {
    let f = Fixture::new();
    let alpha = f.room(1);
    let beta = f.room(2);
    alpha.insert(&args("qa", "routine"), "", 0).unwrap();
    for room in [&alpha, &beta] {
        room.db
            .exec("DELETE FROM room_automation; PRAGMA user_version=0")
            .unwrap();
    }
    beta.db
        .change("UPDATE room SET allowance=2,goal='Prove the fixture'", &[])
        .unwrap();
    drop((alpha, beta));

    let alpha = f.room(1);
    let beta = f.room(2);
    assert_eq!(alpha.settings().unwrap()["mode"], "off");
    assert_eq!(beta.settings().unwrap()["mode"], "limited");
    assert_eq!(beta.settings().unwrap()["allowance"], 2);
    assert_eq!(beta.delegate(&args("qa", "routine")).unwrap()["state"], "approval");
    assert_eq!(beta.settings().unwrap()["allowance"], 2);

    let global = Profile {
        provider: Provider::Claude,
        model: "fixture-global".into(),
        effort: String::new(),
    };
    authorization::set_worker_default(&f.0, &global, true).unwrap();
    authorization::set_worker_default(&f.0, &profile(), true).unwrap();
    assert_eq!(alpha.worker_profile().unwrap().model, "fixture-global");
    assert_eq!(beta.worker_profile().unwrap().model, "fixture-global");
    alpha
        .ui(
            "automation",
            &json!({"mode":"off","chain_limit":4,"worker_override":profile()}),
        )
        .unwrap();
    assert_eq!(alpha.worker_profile().unwrap().model, "fixture");
    let delegated = beta
        .delegate(&confirmed_args(&beta, "qa", "routine", "legacy-go-ahead"))
        .unwrap();
    assert_eq!(delegated["state"], "queued");
    assert_eq!(
        serde_json::from_str::<Value>(field(&delegated, "profile")).unwrap()["model"],
        "fixture-global"
    );
    assert_eq!(beta.settings().unwrap()["allowance"], 1);
}

#[test]
fn claude_mission_defaults_follow_roles_across_projects() {
    let f = Fixture::new();
    let claude = Profile { provider: Provider::Claude, model: String::new(), effort: "high".into() };
    authorization::set_worker_default(&f.0, &claude, false).unwrap();
    for (project, role, expected) in [
        (1, "research", "haiku"), (2, "coding", "sonnet"), (1, "report", "sonnet"),
        (2, "review", "opus"), (1, "qa", "opus"),
    ] {
        let job = f.room(project).insert(&args(role, "routine"), "", 0).unwrap();
        let assigned: Profile = serde_json::from_str(field(&job, "profile")).unwrap();
        assert_eq!(assigned.model, expected);
        assert_eq!(assigned.effort, if role == "research" { "" } else { "high" });
        assert_eq!(&assigned.flags(false).unwrap()[..2], &["--model", expected]);
    }
    let pinned = Profile { model: "custom".into(), ..claude };
    assert_eq!(pinned.clone().for_mission("coding").model, "custom");
    assert_eq!(pinned.for_review().model, "opus");
    assert_eq!(profile().for_review().model, "fixture");
    assert_eq!(profile().for_mission("research").model, "fixture");
}

#[test]
fn codex_roles_apply_across_projects_and_respect_pins() {
    let f = Fixture::new();
    let codex = Profile { provider: Provider::Codex, model: String::new(), effort: "low".into() };
    assert_eq!(codex.clone().for_mission("main").model, "gpt-6.3-astra");
    assert_eq!(codex.clone().for_review().model, "gpt-6.3-astra");
    authorization::set_worker_default(&f.0, &codex, false).unwrap();
    for (project, role, model) in [
        (1, "coding", "gpt-6.2-sol"),
        (2, "research", "gpt-6.1-terra"),
        (1, "simple", "gpt-6-luna"),
        (2, "report", "gpt-6-luna"),
        (1, "review", "gpt-6.3-astra"),
        (2, "qa", "gpt-6.3-astra"),
    ] {
        let job = f.room(project).insert(&args(role, "routine"), "", 0).unwrap();
        let assigned: Profile = serde_json::from_str(field(&job, "profile")).unwrap();
        assert_eq!(&assigned.flags(false).unwrap()[..2], &["--model", model]);
        assert_eq!(assigned.effort, "low");
    }
    assert_eq!(profile().for_mission("simple").model, "fixture");
}

#[test]
fn shared_progress_is_bounded_and_scoped_to_one_project() {
    let f = Fixture::new();
    let room = f.room(1);
    let other = f.room(2);
    let claude = room.peer_token(Provider::Claude).unwrap();
    let codex = room.peer_token(Provider::Codex).unwrap();
    assert_ne!(claude, codex);
    let call = |token: &str, name: &str, data: Value| rpc::call(&room, token, name, &data, false);
    let record = call(&claude,"memory_write",json!({
        "kind":"progress","title":"Build","body":"完成測試","evidence":"private detailed evidence"
    })).unwrap();
    assert_eq!(record["author"], "tab:claude");
    let current = || call(&codex, "project_progress", json!({})).unwrap();
    assert_eq!(current()["memory"][0]["excerpt"], "完成測試");
    assert_eq!(current()["memory"][0]["status"], "proposed");
    assert!(other.progress().unwrap()["memory"].as_array().unwrap().is_empty());
    assert!(rpc::call(&other,&codex,"project_progress",&json!({}),false).is_err());
    for tool in ["delegate","project_status","handoff_get","request_decision"] {
        assert!(call(&codex,tool,json!({})).is_err());
    }
    assert!(call(&codex,"project_progress",json!({"project":2})).is_err());
    let notes = room.path.join(".agent-dashboard");
    fs::create_dir_all(&notes).unwrap();
    fs::remove_file(notes.join("STATUS.md")).unwrap();
    fs::write(notes.join("STATUS.md"), "older tab update").unwrap();
    assert!(current()["unverified_status_note"].is_null());
    fs::write(notes.join("STATUS.md"), "latest tab update").unwrap();
    assert!(current()["unverified_status_note"].is_null());
    let startup = room.startup("guide");
    assert!(startup.contains("完成測試"));
    assert!(!startup.contains("private detailed evidence"));
    assert!(!startup.contains("latest tab update"));
    room.ui("reject_memory", &record).unwrap();
    assert!(!current().to_string().contains("完成測試"));
    assert_eq!(call(&codex,"memory_query",json!({"query":"完成測試"})).unwrap(),json!([]));
    assert!(!room.startup("guide").contains("完成測試"));
    for i in 0..20 {
        call(&codex,"memory_write",json!({"kind":"progress","title":format!("Run {i}"),
            "body":"測".repeat(600),"evidence":"fixture"})).unwrap();
    }
    assert_eq!(current()["memory"].as_array().unwrap().len(),3);
    assert!(room.startup(rpc::MAIN_GUIDE).len() < 3550);
    let nested = room.path.join("nested");
    fs::create_dir(&nested).unwrap();
    assert_eq!(Store(f.0.clone()).project_at(&nested).unwrap(),Some(1));
    assert_eq!(Store(f.0.clone()).project_at(&f.0).unwrap(),None);
}

#[test]
fn folder_missions_use_live_files_and_serialize_writers() {
    let f = Fixture::new();
    let dir = f.0.join("alpha");
    fs::rename(dir.join(".git"), f.0.join("unused-git")).unwrap();
    let room = f.room(1);
    assert_eq!(room.workspace().unwrap(), json!({"mode":"folder","git_dir":""}));
    let coding = room.delegate(&confirmed_args(&room, "coding","routine","code")).unwrap();
    let id = field(&coding,"id");
    assert_eq!(coding["base"], "folder");
    assert_eq!(coding["excludes_changes"], 0);
    assert_eq!(room.worktree_for(&coding).unwrap(), dir);
    assert!(room.delegate(&confirmed_args(&room, "report","routine","conflict")).is_err());
    let research = room.delegate(&confirmed_args(&room, "research","routine","read")).unwrap();
    assert_eq!(room.worktree_for(&research).unwrap(), dir);
    assert!(room.save_workspace(&json!({"mode":"folder","git_dir":""})).is_err());
    room.transition(id,"queued","running").unwrap();
    fs::write(dir.join("tracked"), "live edit").unwrap();
    room.finish_worker(id,runner::WorkerResult {
        outcome:"completed".into(),summary:"Changed".into(),evidence:"tracked".into(),question:String::new()
    }).unwrap();
    room.transition(id,"review_queued","reviewing").unwrap();
    room.transition(id,"reviewing","completed").unwrap();
    let mut args = confirmed_args(&room, "qa","routine","qa");
    args["source"] = json!(id);
    let qa = room.delegate(&args).unwrap();
    let path = room.worktree_for(&qa).unwrap();
    assert_eq!(fs::read_to_string(path.join("tracked")).unwrap(), "live edit");
    fs::write(room.data.join(format!("{id}.session")),Uuid::new_v4().to_string()).unwrap();
    assert_eq!(room.chat(id,&room.work(id).unwrap()).unwrap().0,dir);
    assert!(!dir.join(".git").exists());
    assert!(!room.worktree(id).exists());
}

#[test]
fn nested_repo_is_explicit_and_never_falls_back_to_parent() {
    let f = Fixture::new();
    let room = f.room(1);
    let child = room.path.join("code folder");
    fs::create_dir(&child).unwrap();
    let select = |mode: &str, path: &Path| room.ui("workspace",&json!({"mode":mode,"git_dir":path}));
    assert!(select("folder",&child).is_err());
    assert!(select("folder",&f.0.join("beta")).is_err());
    git(&child,&["init","-q","-b","main"]);
    fs::write(child.join("only-child"),"child").unwrap();
    git(&child,&["add","only-child"]);
    git(&child,&["-c","user.name=Fixture","-c","user.email=test@example.invalid","commit","--no-gpg-sign","-qm","nested"]);
    fs::write(room.path.join("ignore-me"),"parent").unwrap();
    fs::write(child.join("new-code"),"new").unwrap();
    select("folder",Path::new("code folder")).unwrap();
    let selected = workspace::report_dir(&f.0,1,&room.path).unwrap().unwrap();
    assert_eq!(selected,child);
    assert_eq!(room.approved_base("").unwrap(),"folder");
    let report = Store(f.0.clone()).ui("refresh",&json!({})).unwrap();
    let text = field(&report["projects"][0],"report");
    assert!(text.contains("new-code") && !text.contains("ignore-me"),"{text}");
    select("git",&child).unwrap();
    let job = room.delegate(&confirmed_args(&room, "coding","routine","nested")).unwrap();
    let dest = room.worktree_for(&job).unwrap();
    assert!(dest.join("only-child").exists());
    assert!(!dest.join("tracked").exists());
    assert!(!dest.join("new-code").exists());
    fs::rename(child.join(".git"), f.0.join("moved-repo")).unwrap();
    assert!(room.repo_dir().is_err());
    assert!(room.approved_base("").is_err());
    assert_eq!(room.workspace().unwrap()["mode"],"git");
}

#[test]
fn manual_mission_edits_require_pending_approval_and_preserve_run_history() {
    let f = Fixture::new();
    let room = f.room(1);
    let draft = json!({"role":"coding","task":"First task","acceptance":"Build passes"});
    let view = room.ui("create_mission", &draft).unwrap();
    let first = &view["jobs"][0];
    assert_eq!(first["state"], "approval");
    let id = field(first,"id");
    let mut edit = json!({"id":id, "task":"Updated task","acceptance":"Tests pass",
        "original_task":"First task","original_acceptance":"Build passes"});
    assert!(f.room(2).ui("edit_mission", &edit).is_err());
    let updated = room.ui("edit_mission", &edit).unwrap();
    assert_eq!(updated["jobs"][0]["task"], "Updated task");
    assert_eq!(updated["jobs"][0]["state"], "approval");
    assert!(room.ui("edit_mission", &edit).is_err());
    room.approve(id).unwrap();
    edit["original_task"] = json!("Updated task");
    edit["original_acceptance"] = json!("Tests pass");
    edit["task"] = json!("Rewrite a running task");
    assert!(room.ui("edit_mission", &edit).is_err());
    assert_eq!(room.work(id).unwrap()["task"], "Updated task");
    assert_eq!(room.ui("create_mission", &draft).unwrap()["jobs"][0]["state"], "approval");
}

const THREAD: &str = "2a98d081-1234-41b9-8f54-3d5a85041042";

// A mock `codex` or `claude`: `body` sees $prompt and $out, and every call's argv is logged.
fn mock_cli(f: &Fixture, room: &mut Room, body: &str) -> PathBuf {
    mock_named(f, room, "codex", body)
}

fn mock_named(f: &Fixture, room: &mut Room, name: &str, body: &str) -> PathBuf {
    let dir = f.0.join(format!("mock-{}", Uuid::new_v4()));
    fs::create_dir(&dir).unwrap();
    let script = format!(
        r#"#!/bin/sh
dir=$(dirname "$0")
prompt=$(cat)
echo "$*" | head -n 1 >> "$dir/calls"
out=; prev=
for a in "$@"; do [ "$prev" = --output-last-message ] && out=$a; prev=$a; done
thread() {{ echo '{{"type":"thread.started","thread_id":"{THREAD}"}}'; }}
reply() {{ printf '%s' "$1" > "$out"; }}
done_reply='{{"outcome":"completed","summary":"Mock done","evidence":"mock","question":""}}'
close_reply='{{"action":"close","summary":"Mock reviewed","options":"","follow_up":null}}'
{body}
"#
    );
    fs::write(dir.join("source"), script).unwrap();
    // Copied by a child process so this process never holds the script open for writing.
    let installed = Command::new("install")
        .args(["-m", "700"])
        .args([dir.join("source"), dir.join(name)])
        .status()
        .unwrap();
    assert!(installed.success());
    room.test_bin = Some(dir.clone());
    dir
}

fn calls(mock: &Path) -> Vec<String> {
    let text = fs::read_to_string(mock.join("calls")).unwrap_or_default();
    text.lines().map(str::to_owned).collect()
}

fn queued(room: &Room, role: &str) -> String {
    let pending = room.insert(&args(role, "routine"), "", 0).unwrap();
    let id = field(&pending, "id").to_owned();
    room.approve(&id).unwrap();
    id
}

#[test]
fn resume_continues_the_saved_session_in_the_same_worktree() {
    let f = Fixture::new();
    let mut room = f.room(1);
    let mock = mock_cli(
        &f,
        &mut room,
        r#"case "$prompt" in
*"handling one completed worker event"*) reply "$close_reply" ;;
*"previous run was stopped"*) [ -f partial ] || exit 3; thread; reply "$done_reply" ;;
*) thread; echo half > partial; exit 1 ;;
esac"#,
    );
    let id = queued(&room, "coding");
    assert!(room.resume(&id).is_err(), "queued");
    room.execute(&id).unwrap();
    let failed = room.work(&id).unwrap();
    assert_eq!(failed["state"], "failed");
    assert!(room.resumable(&failed).is_ok());

    let session = room.data.join(format!("{id}.session"));
    let log = room.data.join(format!("{id}.log"));
    let saved_log = fs::read(&log).unwrap();
    fs::remove_file(&session).unwrap();
    fs::remove_file(&log).unwrap();
    assert!(room.resume(&id).is_err(), "no native session");
    fs::write(&session, THREAD).unwrap();
    fs::write(&log, saved_log).unwrap();

    room.resume(&id).unwrap();
    let resumed = room.work(&id).unwrap();
    assert_eq!(resumed["state"], "queued");
    assert_eq!(resumed["resume"], 1);
    assert_eq!(resumed["base"], failed["base"]);
    assert_eq!(resumed["summary"], "");
    room.execute(&id).unwrap();
    let complete = room.work(&id).unwrap();
    assert_eq!(complete["state"], "completed", "{complete}");
    assert_eq!(complete["resume"], 0);
    assert!(room.resume(&id).is_err(), "completed");
    assert_eq!(
        room.db
            .query("SELECT id FROM events WHERE work=? AND kind='resumed'", &[&id])
            .unwrap()
            .len(),
        1
    );
    let calls = calls(&mock);
    assert!(calls[0].starts_with("exec --sandbox workspace-write --no-subagents "));
    assert!(calls[1].starts_with(&format!("exec --sandbox workspace-write resume {THREAD} ")));
    assert!(!calls[1].contains("--no-subagents"));
    assert!(calls.iter().all(|line| line.contains("--output-schema")));
}

#[test]
fn invalid_worker_reply_gets_one_repair_in_the_same_session() {
    let f = Fixture::new();
    let mut room = f.room(1);
    let mock = mock_cli(
        &f,
        &mut room,
        r#"case "$prompt" in
*"handling one completed worker event"*)
  if [ -f "$dir/reviewed" ]; then reply "$close_reply"; else touch "$dir/reviewed"; reply "not json"; fi ;;
*"previous reply was not a valid result"*) thread; reply "$done_reply" ;;
*) thread; reply "I finished everything." ;;
esac"#,
    );
    let id = queued(&room, "research");
    room.execute(&id).unwrap();
    let complete = room.work(&id).unwrap();
    assert_eq!(complete["state"], "completed", "{complete}");
    // Worker, its repair, then a review and its single rerun.
    assert_eq!(calls(&mock).len(), 4);
    assert!(calls(&mock)[1].contains(&format!("resume {THREAD}")));
    assert!(room.tail(&id).unwrap().contains("Invalid worker reply"));

    // Without a session there is nothing to repair; a failed repair keeps the first reply.
    for (body, expected) in [(r#"reply "prose only""#, 1), (r#"thread; reply "prose only""#, 2)] {
        let mock = mock_cli(&f, &mut room, body);
        let id = queued(&room, "research");
        room.execute(&id).unwrap();
        let failed = room.work(&id).unwrap();
        assert_eq!(failed["state"], "failed");
        assert!(field(&failed, "summary").contains("invalid structured output"));
        assert_eq!(calls(&mock).len(), expected);
        let kept = room.data.join(format!("{id}.invalid-response"));
        assert_eq!(fs::read_to_string(kept).unwrap(), "prose only");
    }
}

#[test]
fn retry_copies_a_stopped_mission_and_queues_it() {
    let f = Fixture::new();
    let mut room = f.room(1);
    mock_cli(&f, &mut room, "exit 1");
    let id = queued(&room, "coding");
    assert!(room.retry(&id).is_err(), "queued");
    room.execute(&id).unwrap();
    assert!(room.resume(&id).is_err(), "no session was reported");
    let copy = room.retry(&id).unwrap();
    assert_ne!(copy, id);
    let (old, new) = (room.work(&id).unwrap(), room.work(&copy).unwrap());
    assert_eq!(old["state"], "failed");
    assert_eq!(new["state"], "queued");
    assert_eq!(new["parent"], "");
    for key in ["role", "task", "acceptance", "source"] {
        assert_eq!(new[key], old[key]);
    }
    assert!(room
        .db
        .one("SELECT id FROM events WHERE work=? AND kind='retried'", &[&id])
        .is_ok());
    // The usual capacity gate applies, and a refused retry leaves nothing behind.
    queued(&room, "qa");
    queued(&room, "review");
    let total = room.db.one("SELECT count(*) AS n FROM work", &[]).unwrap();
    assert!(room.retry(&id).is_err());
    assert_eq!(room.db.one("SELECT count(*) AS n FROM work", &[]).unwrap(), total);
}

#[test]
fn retry_review_reruns_only_the_review() {
    let f = Fixture::new();
    let mut room = f.room(1);
    let mock = mock_cli(
        &f,
        &mut room,
        r#"case "$prompt" in
*"handling one completed worker event"*) reply "bad review" ;;
*) reply "$done_reply" ;;
esac"#,
    );
    let id = queued(&room, "research");
    room.execute(&id).unwrap();
    let failed = room.work(&id).unwrap();
    assert_eq!(failed["state"], "review_failed");
    assert!(room.resume(&id).is_err());
    assert_eq!(calls(&mock).len(), 3);

    let mock = mock_cli(
        &f,
        &mut room,
        r#"case "$prompt" in
*"Review error"*) exit 1 ;;
*"handling one completed worker event"*) reply "$close_reply" ;;
*) exit 1 ;;
esac"#,
    );
    assert_eq!(room.retry(&id).unwrap(), id);
    assert_eq!(room.work(&id).unwrap()["state"], "review_queued");
    assert_eq!(room.work(&id).unwrap()["summary"], "Mock done");
    room.execute(&id).unwrap();
    assert_eq!(room.work(&id).unwrap()["state"], "completed");
    assert_eq!(calls(&mock).len(), 1);
}

#[test]
fn stalled_or_overlong_cli_is_stopped_with_its_children() {
    let f = Fixture::new();
    let mut room = f.room(1);
    let secs = std::time::Duration::from_secs;
    for (limits, body, expected) in [
        ((secs(1), secs(30)), "sleep 30 & echo $! > \"$dir/pid\"; wait", "No CLI output"),
        (
            (secs(30), secs(1)),
            "sleep 30 & echo $! > \"$dir/pid\"; while :; do thread; sleep 0.2; done",
            "-minute limit",
        ),
        // A CLI that ignores SIGTERM is killed after the grace period.
        ((secs(1), secs(30)), "trap '' TERM; sleep 30 & echo $! > \"$dir/pid\"; wait", "No CLI output"),
        (
            (secs(1), secs(30)),
            "sleep 30 & echo $! > \"$dir/pid\"; while :; do echo '{\"type\":\"error\"}'; sleep 0.2; done",
            "No CLI output",
        ),
    ] {
        let mock = mock_cli(&f, &mut room, body);
        room.test_limits = Some(limits);
        room.test_grace = Some(secs(1));
        let id = queued(&room, "research");
        let started = std::time::Instant::now();
        room.execute(&id).unwrap();
        assert!(started.elapsed() < secs(9), "{:?}", started.elapsed());
        let failed = room.work(&id).unwrap();
        assert_eq!(failed["state"], "failed");
        assert!(field(&failed, "summary").contains(expected), "{failed}");
        assert!(field(&failed, "summary").contains("can be resumed"));
        let pid = fs::read_to_string(mock.join("pid")).unwrap();
        let status = fs::read_to_string(format!("/proc/{}/stat", pid.trim()));
        assert!(status.map_or(true, |stat| stat.contains(") Z ")), "child still running");
    }
}

#[test]
fn version_3_rooms_gain_the_resume_column() {
    let f = Fixture::new();
    let room = f.room(1);
    let job = room.insert(&args("qa", "routine"), "", 0).unwrap();
    room.db
        .exec("ALTER TABLE work DROP COLUMN resume; PRAGMA user_version=3")
        .unwrap();
    drop(room);
    for _ in 0..2 {
        let room = f.room(1);
        assert_eq!(room.db.one("PRAGMA user_version", &[]).unwrap()["user_version"], 8);
        assert_eq!(room.work(field(&job, "id")).unwrap()["resume"], 0);
        // A half-applied upgrade, column present but still version 3, is harmless.
        room.db.exec("PRAGMA user_version=3").unwrap();
    }
}

// A live `timeout` process, standing in for the wrapper of a killed runner.
fn orphan_wrapper() -> std::process::Child {
    let orphan = Command::new("timeout").args(["30", "sleep", "30"]).spawn().unwrap();
    // Wait for exec, so /proc shows the wrapper's own command line.
    let cmdline = format!("/proc/{}/cmdline", orphan.id());
    while !fs::read(&cmdline).unwrap().starts_with(b"timeout\0") {
        std::thread::yield_now();
    }
    orphan
}

fn stop_wrapper(mut orphan: std::process::Child) {
    assert!(Command::new("kill").arg(orphan.id().to_string()).status().unwrap().success());
    orphan.wait().unwrap();
}

// A failed run that reported its session, ready to resume.
fn failed_with_session(f: &Fixture, room: &mut Room, id: &str) {
    mock_cli(f, room, "thread; exit 1");
    room.execute(id).unwrap();
    assert!(room.resumable(&room.work(id).unwrap()).is_ok());
}

#[test]
fn resume_waits_for_the_previous_wrapper_and_an_open_chat() {
    let f = Fixture::new();
    let mut room = f.room(1);
    let id = queued(&room, "coding");
    let pid_file = room.data.join(format!("{id}.pid"));
    failed_with_session(&f, &mut room, &id);
    assert!(!pid_file.exists(), "removed after a run");

    let orphan = orphan_wrapper();
    fs::write(&pid_file, orphan.id().to_string()).unwrap();
    let refused = room.resume(&id).unwrap_err();
    assert!(refused.contains("still shutting down"), "{refused}");
    stop_wrapper(orphan);

    room.test_chats = vec![id.clone()];
    assert!(room.resume(&id).unwrap_err().contains("End this mission's chat session first"));
    room.test_chats.clear();
    // A stale pid file, or a pid now used by another program, does not block.
    assert!(pid_file.exists());
    fs::write(&pid_file, std::process::id().to_string()).unwrap();
    room.resume(&id).unwrap();
}

#[test]
fn resume_obeys_capacity_and_keeps_read_only_roles_read_only() {
    let f = Fixture::new();
    let mut room = f.room(1);
    let id = queued(&room, "research");
    failed_with_session(&f, &mut room, &id);
    let others: Vec<String> = ["qa", "review", "coding"].map(|role| queued(&room, role)).into();
    assert!(room.resume(&id).unwrap_err().contains("three active"));
    room.transition(&others[0], "queued", "rejected").unwrap();
    let mock = mock_cli(
        &f,
        &mut room,
        r#"case "$prompt" in *"handling one"*) reply "$close_reply" ;; *) thread; reply "$done_reply" ;; esac"#,
    );
    room.resume(&id).unwrap();
    room.execute(&id).unwrap();
    assert_eq!(room.work(&id).unwrap()["state"], "completed");
    assert!(calls(&mock)[0].starts_with(&format!("exec --sandbox read-only resume {THREAD} ")));
}

#[test]
fn folder_resume_keeps_a_single_writer() {
    let f = Fixture::new();
    fs::rename(f.0.join("alpha/.git"), f.0.join("unused-git")).unwrap();
    let mut room = f.room(1);
    let id = queued(&room, "coding");
    failed_with_session(&f, &mut room, &id);
    let writer = queued(&room, "report");
    assert!(room.resume(&id).unwrap_err().contains("already writing"));
    room.transition(&writer, "queued", "rejected").unwrap();
    // A retried copy would write the same files as a wrapper that is still running.
    let orphan = orphan_wrapper();
    fs::write(room.data.join(format!("{id}.pid")), orphan.id().to_string()).unwrap();
    assert!(room.retry(&id).unwrap_err().contains("still shutting down"));
    stop_wrapper(orphan);
    room.resume(&id).unwrap();
}

#[test]
fn resume_and_retry_review_bring_archived_missions_back() {
    let f = Fixture::new();
    let mut room = f.room(1);
    let stopped = queued(&room, "coding");
    failed_with_session(&f, &mut room, &stopped);
    let unreviewed = queued(&room, "research");
    mock_cli(
        &f,
        &mut room,
        r#"case "$prompt" in *"handling one"*) exit 1 ;; *) reply "$done_reply" ;; esac"#,
    );
    room.execute(&unreviewed).unwrap();
    for id in [&stopped, &unreviewed] {
        room.ui("archive", &json!({"id":id})).unwrap();
        assert_eq!(room.work(id).unwrap()["archived"], 1);
    }
    room.resume(&stopped).unwrap();
    room.retry(&unreviewed).unwrap();
    for id in [&stopped, &unreviewed] {
        assert_eq!(room.work(id).unwrap()["archived"], 0);
    }
}

#[test]
fn resume_starts_a_fresh_log_and_keeps_the_old_one() {
    let f = Fixture::new();
    let mut room = f.room(1);
    let id = queued(&room, "research");
    failed_with_session(&f, &mut room, &id);
    let log = room.data.join(format!("{id}.log"));
    let session = room.data.join(format!("{id}.session"));
    // A full log, holding the only copy of the session ID.
    let started = json!({"type":"thread.started","thread_id":THREAD});
    fs::write(&log, format!("{started}\n{}", "x".repeat(96 * 1024))).unwrap();
    fs::remove_file(&session).unwrap();
    mock_cli(
        &f,
        &mut room,
        r#"echo resumed-output; case "$prompt" in *"handling one"*) reply "$close_reply" ;; *) reply "$done_reply" ;; esac"#,
    );
    room.resume(&id).unwrap();
    room.execute(&id).unwrap();
    assert_eq!(room.work(&id).unwrap()["state"], "completed");
    assert!(room.tail(&id).unwrap().contains("resumed-output"));
    assert_eq!(fs::read_to_string(&session).unwrap(), THREAD);
    let previous = fs::read_to_string(room.data.join(format!("{id}.log.prev"))).unwrap();
    assert!(previous.starts_with(&started.to_string()));
}

#[test]
fn leftover_background_processes_do_not_hold_the_run_open() {
    let f = Fixture::new();
    let mut room = f.room(1);
    let mock = mock_cli(
        &f,
        &mut room,
        r#"case "$prompt" in
*"handling one"*) reply "$close_reply" ;;
*) reply "$done_reply"; sleep 30 & echo $! > "$dir/pid" ;;
esac"#,
    );
    let id = queued(&room, "research");
    let started = std::time::Instant::now();
    room.execute(&id).unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(9));
    assert_eq!(room.work(&id).unwrap()["state"], "completed");
    let pid = fs::read_to_string(mock.join("pid")).unwrap();
    let status = fs::read_to_string(format!("/proc/{}/stat", pid.trim()));
    assert!(status.map_or(true, |stat| stat.contains(") Z ")), "sleeper still running");
}

#[test]
fn claude_arguments_for_fresh_resumed_and_repair_runs() {
    let f = Fixture::new();
    let claude = Profile { provider: Provider::Claude, model: String::new(), effort: String::new() };
    authorization::set_worker_default(&f.0, &claude, false).unwrap();
    let mut room = f.room(1);
    room.db
        .change("UPDATE room SET main_profile=?", &[&serde_json::to_string(&claude).unwrap()])
        .unwrap();
    let body = format!(
        r#"init() {{ echo '{{"type":"system","subtype":"init","session_id":"{THREAD}"}}'; }}
result() {{ printf '{{"type":"result","result":"%s","structured_output":%s}}\n' "$1" "$2"; }}
case "$prompt" in
*"handling one"*) result prose "$close_reply" ;;
*"previous run was stopped"*) init; result "not the reply" null ;;
*"previous reply was not a valid result"*) init; result prose "$done_reply" ;;
*) init; exit 1 ;;
esac"#
    );
    let mock = mock_named(&f, &mut room, "claude", &body);
    let id = queued(&room, "research");
    room.execute(&id).unwrap();
    let failed = room.work(&id).unwrap();
    assert_eq!(failed["state"], "failed");
    // Without a transcript Claude cannot resume, so the reason is kept.
    assert!(room.resume(&id).unwrap_err().contains("transcript"));
    assert_eq!(room.work(&id).unwrap()["summary"], failed["summary"]);
    fs::write(mock.join(format!("{THREAD}.transcript")), "").unwrap();
    room.resume(&id).unwrap();
    room.execute(&id).unwrap();
    let complete = room.work(&id).unwrap();
    assert_eq!(complete["state"], "completed", "{complete}");
    assert!(field(&complete, "summary").starts_with("Mock done"));
    assert!(field(&complete, "summary").contains("Mock reviewed"));

    let calls = calls(&mock);
    assert_eq!(calls.len(), 4, "{calls:?}");
    assert!(calls.iter().all(|line| line.contains("--json-schema {")));
    let resume = format!("--resume {THREAD}");
    assert!(!calls[0].contains("--resume"));
    for line in &calls[1..3] {
        assert!(line.contains(&resume), "{line}");
    }
    for line in &calls[..3] {
        assert!(line.contains("--permission-mode plan"), "{line}");
    }
    assert!(!calls[3].contains("--resume"));
}

// Runs a mission in a second copy of this test binary, then kills that runner.
#[test]
fn the_cli_records_its_wrapper_and_dies_with_its_runner() {
    const RUNNER: &str = "DASHBOARD_TEST_RUNNER";
    if let Ok(spec) = std::env::var(RUNNER) {
        let mut spec = spec.lines();
        let mut room = Room::open(Path::new(spec.next().unwrap()), 1, None).unwrap();
        let id = spec.next().unwrap();
        room.test_bin = Some(spec.next().unwrap().into());
        let secs = std::time::Duration::from_secs;
        room.test_limits = Some((secs(20), secs(20)));
        room.execute(id).unwrap();
        return;
    }
    let f = Fixture::new();
    let mut room = f.room(1);
    let id = queued(&room, "research");
    let pid_file = room.data.join(format!("{id}.pid"));
    // While running, the CLI checks that the pid file names its parent wrapper.
    let body = format!(
        r#"trap 'echo > "$dir/stopped"; exit 0' TERM
for i in $(seq 100); do [ -s '{pid}' ] && break; sleep 0.05; done
[ "$(cat '{pid}')" = "$PPID" ] && [ "$(tr '\0' '\n' < /proc/$PPID/cmdline | head -n 1)" = timeout ] && echo > "$dir/recorded"
echo $PPID > "$dir/ready.tmp"; mv "$dir/ready.tmp" "$dir/ready"
sleep 30 & wait"#,
        pid = pid_file.display()
    );
    let mock = mock_cli(&f, &mut room, &body);
    let mut runner = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "room::tests::the_cli_records_its_wrapper_and_dies_with_its_runner"])
        .env(RUNNER, format!("{}\n{id}\n{}", f.0.display(), mock.display()))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let appears = |name: &str| {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while !mock.join(name).exists() && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        mock.join(name).exists()
    };
    let ready = appears("ready");
    runner.kill().unwrap();
    runner.wait().unwrap();
    let stopped = ready && appears("stopped");
    // Clean up first, so a failure does not leave the CLI running.
    if let Ok(wrapper) = fs::read_to_string(mock.join("ready")) {
        if !stopped {
            let group = format!("-{}", wrapper.trim());
            let _ = Command::new("kill").args(["-TERM", "--", &group]).status();
        }
    }
    assert!(ready, "the mock CLI never started");
    assert!(mock.join("recorded").exists(), "no pid file naming the wrapper");
    assert!(stopped, "the CLI outlived its runner");
}

fn commit(dir: &Path) {
    git(dir, &["add", "-A"]);
    git(dir, &["-c","user.name=Fixture","-c","user.email=test@example.invalid","commit","--no-gpg-sign","-qm","more"]);
}

// Every file outside .git, plus the index, to show a refusal changed nothing.
fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in fs::read_dir(next).unwrap() {
            let path = entry.unwrap().path();
            if path.ends_with(".git") {
                continue;
            }
            let mode = std::os::unix::fs::PermissionsExt::mode(&path.symlink_metadata().unwrap().permissions());
            if path.is_dir() {
                files.push((path.clone(), mode.to_le_bytes().to_vec()));
                pending.push(path);
            } else {
                let mut content = fs::read(&path).unwrap();
                content.extend(mode.to_le_bytes());
                files.push((path.clone(), content));
            }
        }
    }
    files.push(("index".into(), fs::read(dir.join(".git/index")).unwrap()));
    files.sort();
    files
}

// A completed coding mission that changed, deleted and added files in its worktree.
fn coded(room: &Room) -> (String, PathBuf) {
    fs::write(room.path.join("gone"), "old\n").unwrap();
    commit(&room.path);
    let id = queued(room, "coding");
    let dir = room.worktree_for(&room.work(&id).unwrap()).unwrap();
    fs::write(dir.join("tracked"), "changed\n").unwrap();
    fs::remove_file(dir.join("gone")).unwrap();
    fs::write(dir.join("added"), [0u8, 1, 2]).unwrap();
    git(&dir, &["add", "added"]);
    fs::create_dir(dir.join("notes")).unwrap();
    fs::write(dir.join("notes/new.txt"), "new\n").unwrap();
    finish(room, &id);
    (id, dir)
}

fn finish(room: &Room, id: &str) {
    room.transition(id, "queued", "running").unwrap();
    room.finish_worker(id, runner::WorkerResult {
        outcome: "completed".into(), summary: "Done".into(), evidence: "e".into(), question: String::new(),
    }).unwrap();
    room.transition(id, "review_queued", "reviewing").unwrap();
    room.transition(id, "reviewing", "completed").unwrap();
}

fn events(room: &Room, id: &str, kind: &str) -> usize {
    room.db.query("SELECT id FROM events WHERE work=? AND kind=?", &[id, kind]).unwrap().len()
}

#[test]
fn apply_leaves_the_changes_uncommitted_and_runs_once() {
    let f = Fixture::new();
    let room = f.room(1);
    let (id, _) = coded(&room);
    fs::write(room.path.join("staged"), "mine\n").unwrap();
    git(&room.path, &["add", "staged"]);
    let state = || (
        git(&room.path, &["diff", "--cached"]),
        git(&room.path, &["rev-parse", "HEAD"]),
        fs::read(room.path.join(".git/index")).unwrap(),
    );
    let before = state();
    let job = room.ui("job", &json!({"id":id})).unwrap();
    assert_eq!((&job["can_apply"], &job["changed_files"], &job["applied"]), (&json!(true), &json!(4), &json!(false)));
    assert_eq!(job["unapplied"], true);
    assert!(job["workspace_bytes"].as_u64().unwrap() > 0);
    assert!(room.ui("workspace_size", &json!({})).unwrap()["bytes"].as_u64().unwrap() > 0);

    room.ui("apply", &json!({"id":id})).unwrap();
    assert_eq!(state(), before);
    assert_eq!(fs::read_to_string(room.path.join("tracked")).unwrap(), "changed\n");
    assert_eq!(fs::read(room.path.join("added")).unwrap(), [0u8, 1, 2]);
    assert_eq!(fs::read_to_string(room.path.join("notes/new.txt")).unwrap(), "new\n");
    assert!(!room.path.join("gone").exists());
    let job = room.ui("job", &json!({"id":id})).unwrap();
    assert_eq!((&job["applied"], &job["unapplied"]), (&json!(true), &json!(false)));

    let applied = snapshot(&room.path);
    let refusal = room.apply(&id).unwrap_err();
    assert!(refusal.contains("already applied or conflicts") && refusal.contains("tracked"), "{refusal}");
    assert_eq!(snapshot(&room.path), applied);
    assert_eq!(events(&room, &id, "applied"), 1);
}

#[test]
fn refused_apply_changes_nothing() {
    let f = Fixture::new();
    let room = f.room(1);
    let (id, dir) = coded(&room);
    let refused = |expected: &str| {
        let before = snapshot(&room.path);
        let refusal = room.apply(&id).unwrap_err();
        assert!(refusal.contains(expected), "{refusal}");
        assert_eq!(snapshot(&room.path), before);
        assert_eq!(events(&room, &id, "applied"), 0);
    };
    fs::write(room.path.join("tracked"), "my edit\n").unwrap();
    refused("Conflicting: tracked");
    fs::write(room.path.join("tracked"), "base\n").unwrap();

    fs::create_dir(room.path.join("notes")).unwrap();
    fs::write(room.path.join("notes/new.txt"), "mine\n").unwrap();
    refused("Already exists: notes/new.txt");
    fs::remove_dir_all(room.path.join("notes")).unwrap();
    // A file, or a symlink, where a parent directory is needed.
    fs::write(room.path.join("notes"), "file").unwrap();
    refused("Already exists: notes/new.txt");
    fs::remove_file(room.path.join("notes")).unwrap();
    std::os::unix::fs::symlink(f.0.join("beta"), room.path.join("notes")).unwrap();
    let before = fs::read_dir(f.0.join("beta")).unwrap().count();
    assert!(room.apply(&id).is_err());
    assert_eq!(fs::read_dir(f.0.join("beta")).unwrap().count(), before);
    fs::remove_file(room.path.join("notes")).unwrap();

    std::os::unix::fs::symlink("tracked", dir.join("link")).unwrap();
    refused("regular untracked files");
}

#[test]
fn apply_needs_a_finished_mission_with_its_own_worktree() {
    let f = Fixture::new();
    let room = f.room(1);
    let pending = room.insert(&args("coding", "routine"), "", 0).unwrap();
    assert!(room.apply(field(&pending, "id")).unwrap_err().contains("finish"));
    let id = queued(&room, "coding");
    assert!(room.apply(&id).unwrap_err().contains("finish"));
    let dir = room.worktree_for(&room.work(&id).unwrap()).unwrap();
    finish(&room, &id);
    assert!(room.apply(&id).unwrap_err().contains("no changes"));
    assert_eq!(events(&room, &id, "applied"), 0);
    fs::write(dir.join("tracked"), "changed\n").unwrap();
    room.save_workspace(&json!({"mode":"folder","git_dir":""})).unwrap();
    assert!(room.apply(&id).is_err(), "project left Git mode");
    room.save_workspace(&json!({"mode":"git","git_dir":room.path})).unwrap();
    fs::rename(&dir, f.0.join("moved")).unwrap();
    assert!(room.apply(&id).unwrap_err().contains("unavailable"));
    assert_eq!(fs::read_to_string(room.path.join("tracked")).unwrap(), "base\n");

    let other = f.room(2);
    other.save_workspace(&json!({"mode":"folder","git_dir":""})).unwrap();
    let id = queued(&other, "coding");
    finish(&other, &id);
    assert!(other.apply(&id).unwrap_err().contains("Folder mode"));
    assert!(other.discard_workspace(&id, true).unwrap_err().contains("no separate workspace"));
}

#[test]
fn discard_is_guarded_and_leaves_a_readable_mission() {
    let f = Fixture::new();
    let mut room = f.room(1);
    let (id, dir) = coded(&room);
    let listed = || git(&room.path, &["worktree", "list", "--porcelain"]).contains(&id);
    let running = queued(&room, "coding");
    room.worktree_for(&room.work(&running).unwrap()).unwrap();
    assert!(room.discard_workspace(&running, true).unwrap_err().contains("finish"));

    let mut input = args("qa", "routine");
    input["source"] = json!(id);
    let qa = field(&room.insert(&input, "", 0).unwrap(), "id").to_owned();
    assert!(room.discard_workspace(&id, true).unwrap_err().contains("still uses"));
    room.ui("reject", &json!({"id":qa})).unwrap();

    assert!(room.ui("discard_workspace", &json!({"id":id})).unwrap_err().contains("not applied"));
    assert!(dir.is_dir() && listed());
    room.test_chats = vec![id.clone()];
    assert!(room.discard_workspace(&id, true).unwrap_err().contains("chat"));
    room.test_chats.clear();
    let listed = || git(&room.path, &["worktree", "list", "--porcelain"]).contains(&id);
    let orphan = orphan_wrapper();
    fs::write(room.data.join(format!("{id}.pid")), orphan.id().to_string()).unwrap();
    assert!(room.discard_workspace(&id, true).unwrap_err().contains("shutting down"));
    stop_wrapper(orphan);
    fs::write(room.data.join(format!("{id}.log")), "evidence").unwrap();

    room.ui("discard_workspace", &json!({"id":id,"confirm_unapplied":true})).unwrap();
    assert!(!dir.exists() && !listed());
    assert_eq!(events(&room, &id, "workspace_discarded"), 1);
    let job = room.ui("job", &json!({"id":id})).unwrap();
    assert_eq!((&job["discarded"], &job["can_resume"]), (&json!(true), &json!(false)));
    assert!(job["worktree"].is_null() && field(&job, "chat_error").contains("deleted"));
    assert_eq!(job["log"], "evidence");
    assert!(room.ui("changes", &json!({"id":id})).is_err());
    assert!(room.apply(&id).is_err());
    assert!(room.resume(&id).is_err());
    assert!(room.chat(&id, &room.work(&id).unwrap()).is_err());
    assert!(room.discard_workspace(&id, true).unwrap_err().contains("already deleted"));
    assert!(room.approved_base(&id).is_err());
}

#[test]
fn discard_after_apply_needs_no_confirmation_and_stays_inside_the_room() {
    let f = Fixture::new();
    let room = f.room(1);
    let (id, dir) = coded(&room);
    room.apply(&id).unwrap();
    // Work added after applying must not be dropped silently.
    fs::write(dir.join("later"), "chat edit").unwrap();
    assert!(room.discard_workspace(&id, false).is_err());
    fs::remove_file(dir.join("later")).unwrap();
    // A worktree Git no longer knows is still removed.
    let admin = PathBuf::from(fs::read_to_string(dir.join(".git")).unwrap().trim().trim_start_matches("gitdir: "));
    let saved = fs::read(dir.join(".git")).unwrap();
    assert!(admin.is_dir());
    assert_eq!(room.ui("job", &json!({"id":id})).unwrap()["unapplied"], false);
    fs::remove_dir_all(&admin).unwrap();
    fs::write(dir.join(".git"), saved).unwrap();
    room.discard_workspace(&id, true).unwrap();
    assert!(!dir.exists());

    let id = queued(&room, "coding");
    let dir = room.worktree_for(&room.work(&id).unwrap()).unwrap();
    finish(&room, &id);
    fs::remove_dir_all(&dir).unwrap();
    std::os::unix::fs::symlink(&room.path, &dir).unwrap();
    assert!(room.discard_workspace(&id, true).is_err());
    assert!(room.path.join("tracked").is_file());
}

#[test]
fn warnings_name_what_the_worktree_will_lack() {
    let f = Fixture::new();
    let room = f.room(1);
    fs::write(room.path.join(".gitignore"), "build/\n").unwrap();
    commit(&room.path);
    for name in ["build", "drafts", "AITeam", "deps/lib", ".agent-dashboard"] {
        fs::create_dir_all(room.path.join(name)).unwrap();
        fs::write(room.path.join(name).join("file.md"), "x").unwrap();
    }
    git(&room.path.join("deps/lib"), &["init", "-q"]);
    git(&room.path.join("AITeam"), &["init", "-q"]);
    fs::write(room.path.join("tracked"), "dirty\n").unwrap();
    let mut input = args("coding", "routine");
    input["task"] = json!("Fix AITeam/ using drafts/file.md, tracked and missing/none.txt");
    let pending = room.insert(&input, "", 0).unwrap();
    let list: Vec<String> = serde_json::from_value(pending["warnings"].clone()).unwrap();
    let line = |prefix: &str| list.iter().find(|l| l.starts_with(prefix)).cloned().unwrap_or_default();
    assert_eq!(line("Mentioned"), "Mentioned but not in the base commit: AITeam/, drafts/file.md");
    assert_eq!(line("Uncommitted"), "Uncommitted changes: tracked");
    assert_eq!(line("Untracked"), "Untracked: AITeam/, deps/, drafts/");
    assert_eq!(line("Ignored"), "Ignored: build/");
    assert_eq!(line("Nested"), "Nested repositories: AITeam/, deps/lib/");
    assert!(!pending.to_string().contains("agent-dashboard"));

    // Refreshed at approval, and visible to Main.
    fs::write(room.path.join("late"), "x").unwrap();
    let id = field(&pending, "id");
    let approved = room.approve(id).unwrap();
    assert!(approved["warnings"].to_string().contains("late"));
    assert_eq!(room.inspect_work(id).unwrap()["warnings"], approved["warnings"]);
    let view = room.refresh().unwrap();
    assert_eq!(view["jobs"][0]["warnings"], approved["warnings"]);

    assert_eq!(room.warnings(&Uuid::new_v4().to_string(), "AITeam/"), "");
    fs::rename(room.path.join(".git"), f.0.join("moved-git")).unwrap();
    assert_eq!(room.warnings("", "AITeam/"), "");
    let pending = room.insert(&args("coding", "routine"), "", 0).unwrap();
    assert_eq!(pending["warnings"], json!([]));
}

#[test]
fn version_4_rooms_gain_the_warnings_column() {
    let f = Fixture::new();
    let room = f.room(1);
    let job = room.insert(&args("qa", "routine"), "", 0).unwrap();
    room.db
        .exec("ALTER TABLE work DROP COLUMN warnings; PRAGMA user_version=4")
        .unwrap();
    drop(room);
    for _ in 0..2 {
        let room = f.room(1);
        assert_eq!(room.db.one("PRAGMA user_version", &[]).unwrap()["user_version"], 8);
        assert_eq!(room.work(field(&job, "id")).unwrap()["warnings"], json!([]));
        room.db.exec("PRAGMA user_version=4").unwrap();
    }
}

#[test]
fn forgetting_a_project_removes_its_worktrees_but_not_its_database() {
    let f = Fixture::new();
    let room = f.room(1);
    let (id, dir) = coded(&room);
    let chat = queued(&room, "coding");
    let open = room.worktree_for(&room.work(&chat).unwrap()).unwrap();
    finish(&room, &chat);

    remove_worktrees(&f.0, 1, || Err("tmux unavailable".into()));
    assert!(dir.is_dir() && open.is_dir());
    let kept = chat.clone();
    remove_worktrees(&f.0, 1, move || Ok(vec![kept]));
    assert!(!dir.exists() && open.is_dir());

    Store(f.0.clone()).forget(1, |_| Ok(())).unwrap();
    assert!(!open.exists());
    let listed = git(&room.path, &["worktree", "list", "--porcelain"]);
    assert!(!listed.contains(&id) && !listed.contains(&chat));
    assert!(room.data.join("project.sqlite3").is_file());
}

fn chmod(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn numbered(first: &str, last: &str) -> String {
    let middle: String = (0..20).map(|i| format!("{i}\n")).collect();
    format!("{first}\n{middle}{last}\n")
}

// Runs a coding mission whose worktree is edited by `change`.
fn mission(room: &Room, change: impl FnOnce(&Path)) -> (String, PathBuf) {
    let id = queued(room, "coding");
    let dir = room.worktree_for(&room.work(&id).unwrap()).unwrap();
    change(&dir);
    finish(room, &id);
    (id, dir)
}

fn backup(room: &Room, id: &str) -> PathBuf {
    room.data.join(format!("{id}.apply-backup"))
}

#[test]
fn a_half_written_apply_is_restored_byte_for_byte() {
    let f = Fixture::new();
    let room = f.room(1);
    fs::create_dir(room.path.join("ro")).unwrap();
    let names = ["a.txt", "ro/b.txt", "z.txt"];
    for name in names {
        fs::write(room.path.join(name), numbered("top", "end")).unwrap();
    }
    commit(&room.path);
    let (id, _) = mission(&room, |dir| {
        for name in names {
            fs::write(dir.join(name), numbered("mission", "end")).unwrap();
        }
    });
    fs::write(room.path.join("z.txt"), numbered("top", "USER EDIT")).unwrap();
    chmod(&room.path.join("z.txt"), 0o600);
    chmod(&room.path.join("ro"), 0o555);
    let before = snapshot(&room.path);
    let result = room.apply(&id);
    let after = snapshot(&room.path);
    chmod(&room.path.join("ro"), 0o755);
    let refusal = result.unwrap_err();
    assert!(refusal.contains("The project files were restored"), "{refusal}");
    assert_eq!(after, before);
    assert!(!backup(&room, &id).exists());
    assert_eq!(events(&room, &id, "applied"), 0);
}

#[test]
fn a_failed_copy_or_deletion_after_the_patch_is_restored() {
    let f = Fixture::new();
    let room = f.room(1);
    fs::create_dir(room.path.join("ro")).unwrap();
    fs::write(room.path.join("ro/k"), "k\n").unwrap();
    commit(&room.path);
    // An untracked file that cannot be created, then a deletion Git only warns about.
    let (copy, _) = mission(&room, |dir| {
        fs::write(dir.join("tracked"), "changed\n").unwrap();
        fs::create_dir(dir.join("aaa")).unwrap();
        fs::write(dir.join("aaa/first"), "1").unwrap();
        fs::write(dir.join("ro/new"), "n").unwrap();
    });
    let (delete, _) = mission(&room, |dir| {
        fs::write(dir.join("tracked"), "changed\n").unwrap();
        fs::remove_file(dir.join("ro/k")).unwrap();
    });
    for (id, expected) in [(copy, "ro/new"), (delete, "Could not delete ro/k")] {
        chmod(&room.path.join("ro"), 0o555);
        let before = snapshot(&room.path);
        let result = room.apply(&id);
        let after = snapshot(&room.path);
        chmod(&room.path.join("ro"), 0o755);
        let refusal = result.unwrap_err();
        assert!(refusal.contains(expected) && refusal.contains("were restored"), "{refusal}");
        assert_eq!(after, before);
        assert!(!backup(&room, &id).exists());
    }
}

#[test]
fn apply_waits_for_a_leftover_backup_an_open_chat_and_the_same_repository() {
    let f = Fixture::new();
    let mut room = f.room(1);
    let (id, _) = coded(&room);
    fs::create_dir(backup(&room, &id)).unwrap();
    fs::write(backup(&room, &id).join("evidence"), "keep").unwrap();
    let refusal = room.apply(&id).unwrap_err();
    assert!(refusal.contains(&format!("{id}.apply-backup")), "{refusal}");
    assert_eq!(fs::read_to_string(backup(&room, &id).join("evidence")).unwrap(), "keep");
    fs::remove_dir_all(backup(&room, &id)).unwrap();

    room.test_chats = vec![id.clone()];
    assert!(room.apply(&id).unwrap_err().contains("chat"));
    room.test_chats.clear();

    // A clone would take the patch cleanly, so only the repository check stops it.
    git(&room.path, &["clone", "-q", ".", "clone"]);
    room.save_workspace(&json!({"mode":"git","git_dir":room.path.join("clone")})).unwrap();
    let refusal = room.apply(&id).unwrap_err();
    assert!(refusal.contains("another repository"), "{refusal}");
    assert_eq!(fs::read_to_string(room.path.join("clone/tracked")).unwrap(), "base\n");
    assert_eq!(events(&room, &id, "applied"), 0);
}

#[test]
fn a_record_failure_after_applying_is_a_note_not_an_error() {
    let f = Fixture::new();
    let room = f.room(1);
    let (id, _) = coded(&room);
    fs::create_dir(room.data.join(format!("{id}.applied"))).unwrap();
    let note = room.apply(&id).unwrap().unwrap();
    assert!(note.contains("could not record"), "{note}");
    assert_eq!(fs::read_to_string(room.path.join("tracked")).unwrap(), "changed\n");
}

#[test]
fn undoing_an_applied_mission_makes_it_unapplied_again() {
    let f = Fixture::new();
    let room = f.room(1);
    let (id, dir) = coded(&room);
    let mut input = args("review", "routine");
    input["source"] = json!(id);
    let pending = room.insert(&input, "", 0).unwrap();
    let review = field(&pending, "id").to_owned();
    room.approve(&review).unwrap();
    let copy = room.worktree_for(&room.work(&review).unwrap()).unwrap();
    finish(&room, &review);
    let unapplied = |id: &str| room.ui("job", &json!({"id":id})).unwrap()["unapplied"] == true;
    assert!(unapplied(&id) && unapplied(&review));
    assert_eq!(room.apply(&id).unwrap(), None);
    // The follow-up holds the same changes as its source.
    assert!(!unapplied(&id) && !unapplied(&review));
    fs::write(copy.join("extra"), "review notes").unwrap();
    assert!(unapplied(&review));
    fs::remove_file(copy.join("extra")).unwrap();

    // An edited untracked file is no longer the mission's result.
    fs::write(room.path.join("notes/new.txt"), "edited").unwrap();
    assert!(unapplied(&id));
    git(&room.path, &["checkout", "-q", "."]);
    git(&room.path, &["clean", "-fdq"]);
    let job = room.ui("job", &json!({"id":id})).unwrap();
    assert_eq!((&job["unapplied"], &job["can_apply"], &job["applied"]), (&json!(true), &json!(true), &json!(true)));
    assert!(room.discard_workspace(&id, false).unwrap_err().contains("not applied"));
    assert!(room.discard_workspace(&review, false).is_err());
    assert!(dir.is_dir());
    room.apply(&id).unwrap();
    room.discard_workspace(&review, false).unwrap();
    room.discard_workspace(&id, false).unwrap();
}

// A registration whose directory is temporarily missing, as on an unmounted drive.
fn away(f: &Fixture, repo: &Path) -> impl Fn() -> bool {
    let usb = f.0.join(format!("usb-{}", Uuid::new_v4()));
    git(repo, &["worktree", "add", "-q", "--detach", usb.to_str().unwrap()]);
    let admin = fs::read_to_string(usb.join(".git")).unwrap();
    let admin = PathBuf::from(admin.trim().trim_start_matches("gitdir: "));
    fs::rename(&usb, usb.with_extension("away")).unwrap();
    move || admin.join("gitdir").is_file()
}

#[test]
fn removing_workspaces_keeps_the_users_other_worktrees() {
    let f = Fixture::new();
    let room = f.room(1);
    let kept = away(&f, &room.path);
    let (discarded, first) = mission(&room, |_| {});
    let (broken, second) = mission(&room, |_| {});
    let (forgotten, _) = mission(&room, |_| {});
    room.discard_workspace(&discarded, false).unwrap();
    // Git cannot validate a worktree without its .git file.
    fs::remove_file(second.join(".git")).unwrap();
    room.discard_workspace(&broken, true).unwrap();
    assert!(!first.exists() && !second.exists() && kept());
    let listed = git(&room.path, &["worktree", "list", "--porcelain"]);
    assert!(!listed.contains(&discarded) && !listed.contains(&broken), "{listed}");

    // A workspace made before the project switched repositories.
    git(&room.path, &["clone", "-q", ".", "clone"]);
    room.save_workspace(&json!({"mode":"git","git_dir":room.path.join("clone")})).unwrap();
    Store(f.0.clone()).forget(1, |_| Ok(())).unwrap();
    assert!(kept());
    let listed = git(&room.path, &["worktree", "list", "--porcelain"]);
    assert!(!listed.contains(&forgotten), "{listed}");
}

#[test]
fn submodule_work_is_never_reported_as_applied() {
    let f = Fixture::new();
    let room = f.room(1);
    let module = f.0.join("module");
    fs::create_dir(&module).unwrap();
    git(&module, &["init", "-q"]);
    fs::write(module.join("a"), "a\n").unwrap();
    commit(&module);
    git(&room.path, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", module.to_str().unwrap(), "sub"]);
    commit(&room.path);
    git(&room.path, &["config", "diff.ignoreSubmodules", "all"]);
    let (id, dir) = mission(&room, |dir| {
        git(dir, &["-c", "protocol.file.allow=always", "submodule", "update", "-q", "--init"]);
        fs::write(dir.join("sub/a"), "work\n").unwrap();
    });
    let refusal = room.apply(&id).unwrap_err();
    assert!(refusal.contains("submodule") && refusal.contains(dir.to_str().unwrap()), "{refusal}");
    assert_eq!(events(&room, &id, "applied"), 0);
    let job = room.ui("job", &json!({"id":id})).unwrap();
    assert_eq!((&job["unapplied"], &job["can_apply"]), (&json!(true), &json!(false)));
    assert!(field(&job, "apply_error").contains("submodule"));
    // Even a matching record does not make it safe to delete.
    let changes = runner::Changes::read(&dir, field(&job, "base")).unwrap();
    fs::write(room.data.join(format!("{id}.applied")), &changes.fingerprint).unwrap();
    assert!(room.discard_workspace(&id, false).is_err());
    room.discard_workspace(&id, true).unwrap();
    assert!(!dir.exists());
}

#[test]
fn the_job_view_explains_ignored_files_and_unusable_changes() {
    let f = Fixture::new();
    let room = f.room(1);
    fs::write(room.path.join(".gitignore"), "out/\n").unwrap();
    commit(&room.path);
    let (id, dir) = mission(&room, |dir| {
        fs::create_dir(dir.join("out")).unwrap();
        fs::write(dir.join("out/report.md"), "deliverable").unwrap();
        fs::write(dir.join("out/log"), "x").unwrap();
    });
    let job = room.ui("job", &json!({"id":id})).unwrap();
    assert_eq!((&job["ignored_files"], &job["unapplied"]), (&json!(2), &json!(false)));
    std::os::unix::fs::symlink("tracked", dir.join("link")).unwrap();
    let job = room.ui("job", &json!({"id":id})).unwrap();
    assert!(field(&job, "apply_error").contains("not link"), "{job}");
    assert_eq!(job["unapplied"], true);
    fs::remove_file(dir.join("link")).unwrap();
    // Ignored files alone never force the confirmation.
    room.discard_workspace(&id, false).unwrap();
}

#[test]
fn a_file_replaced_by_a_directory_is_refused_with_the_reason() {
    let f = Fixture::new();
    let room = f.room(1);
    let (id, _) = mission(&room, |dir| {
        fs::remove_file(dir.join("tracked")).unwrap();
        fs::create_dir(dir.join("tracked")).unwrap();
        fs::write(dir.join("tracked/x"), "n").unwrap();
    });
    let before = snapshot(&room.path);
    let refusal = room.apply(&id).unwrap_err();
    assert!(refusal.contains("replaced these files with directories, apply them manually: tracked"), "{refusal}");
    assert_eq!(snapshot(&room.path), before);
}

#[test]
fn user_git_config_does_not_change_the_patch() {
    let f = Fixture::new();
    let room = f.room(1);
    fs::write(room.path.join("long"), numbered("top", "end")).unwrap();
    commit(&room.path);
    for (key, value) in [("color.ui", "always"), ("color.diff", "always"), ("diff.context", "0"), ("diff.noprefix", "true")] {
        git(&room.path, &["config", key, value]);
    }
    let edited = |text: String| text.replace("\n10\n", "\nmission\n");
    let (id, _) = mission(&room, |dir| fs::write(dir.join("long"), edited(numbered("top", "end"))).unwrap());
    // Context lines let the patch follow an edit elsewhere in the file.
    fs::write(room.path.join("long"), format!("added above\n{}", numbered("top", "end"))).unwrap();
    room.apply(&id).unwrap();
    assert_eq!(fs::read_to_string(room.path.join("long")).unwrap(), format!("added above\n{}", edited(numbered("top", "end"))));
}

// Apply, undo with Git, and expect the workspace to count as unapplied again.
fn applied_then_undone(room: &Room, id: &str) {
    let unapplied = || room.ui("job", &json!({"id":id})).unwrap()["unapplied"] == true;
    room.apply(id).unwrap();
    assert!(!unapplied(), "right after apply");
    git(&room.path, &["checkout", "-q", "."]);
    assert!(unapplied(), "after undo");
    assert!(room.discard_workspace(id, false).is_err());
}

#[test]
fn an_undone_mode_change_is_unapplied() {
    let f = Fixture::new();
    let room = f.room(1);
    let (id, _) = mission(&room, |dir| chmod(&dir.join("tracked"), 0o755));
    applied_then_undone(&room, &id);
}

#[test]
fn an_undone_line_in_repetitive_text_is_unapplied() {
    let f = Fixture::new();
    let room = f.room(1);
    fs::write(room.path.join("same"), "x\n".repeat(10)).unwrap();
    commit(&room.path);
    let (id, _) = mission(&room, |dir| fs::write(dir.join("same"), "x\n".repeat(11)).unwrap());
    applied_then_undone(&room, &id);
}

#[test]
fn an_unfinished_apply_is_shown_and_its_backup_kept() {
    let f = Fixture::new();
    let room = f.room(1);
    let (id, _) = coded(&room);
    fs::create_dir(backup(&room, &id)).unwrap();
    fs::write(backup(&room, &id).join("only-copy"), "keep").unwrap();
    let shown = || {
        let job = room.ui("job", &json!({"id":id})).unwrap();
        assert_eq!((&job["unfinished_apply"], &job["can_apply"]), (&json!(true), &json!(false)));
        let message = field(&job, "apply_error");
        assert!(message.contains(&format!("{id}.apply-backup")) && message.contains("did not finish"), "{message}");
    };
    shown();
    room.discard_workspace(&id, true).unwrap();
    shown();
    Store(f.0.clone()).forget(1, |_| Ok(())).unwrap();
    assert_eq!(fs::read_to_string(backup(&room, &id).join("only-copy")).unwrap(), "keep");
}

#[test]
fn memory_without_main_imports_once_and_carries_forward() {
    use std::os::unix::fs::PermissionsExt;
    let f=Fixture::new();
    let dir=f.0.join("alpha/.agent-dashboard");
    fs::create_dir_all(&dir).unwrap();
    let old="# MEMORY\n- 2026-12-30 中文 marker\n  evidence\n- 2026-12-31 second";
    fs::write(dir.join("MEMORY.md"),old).unwrap();
    let room=Room::open_mode(&f.0,1,None,true).unwrap();
    assert!(!exists(&f.0,1));
    let peer=room.peer_token(Provider::Claude).unwrap();
    let items=rpc::call(&room,&peer,"memory_query",&json!({"query":"中文 legacy"}),false).unwrap();
    assert_eq!(items[0]["status"],"proposed");
    assert_eq!(items[0]["author"],"legacy-notes");
    assert!(rpc::call(&room,&peer,"delegate",&args("coding","routine"),false).is_err());
    assert_eq!(fs::read_to_string(dir.join("MEMORY.md.legacy")).unwrap(),old);
    assert_eq!(fs::metadata(dir.join("MEMORY.md")).unwrap().permissions().mode()&0o222,0);
    assert_eq!(inbox(&f.0,&[1]).unwrap()[0]["state"],"memory");
    room.ui("verify",&json!({"ids":[1,2]})).unwrap();
    assert!(inbox(&f.0,&[1]).unwrap().is_empty());
    let main=f.room(1);
    assert!(exists(&f.0,1));
    assert_eq!(main.settings().unwrap()["mode"],"chat");
    assert_eq!(main.db.query("SELECT * FROM memory",&[]).unwrap().len(),2);
    assert_eq!(main.memory_query(&json!({"id":1})).unwrap()["verified_by"],"human");
}
#[test]
fn memory_replacement_is_atomic_and_secrets_are_rejected(){
    let f=Fixture::new();let r=f.room(1);
    let mut args=json!({"title":"Test","body":"evidence","kind":"finding","evidence":"中文 log"});
    for bad in ["sk-1234567890abcdef","password=1234567890abcd","-----BEGIN OPENSSH PRIVATE KEY-----"]{
        args["body"]=json!(bad);
        assert!(r.memory_write(&args,"tab","interactive").is_err());
    }
    args["body"]=json!("good");
    r.memory_write(&args,"tab","interactive").unwrap();
    assert!(r.review_memory("verify",&json!({"ids":[1,999]})).is_err());
    r.review_memory("verify",&json!({"id":1})).unwrap();
    args["supersedes"]=json!(1);
    r.memory_write(&args,"tab","interactive").unwrap();
    assert_eq!(r.memory_query(&json!({"id":1})).unwrap()["status"],"verified");
    r.review_memory("verify",&json!({"id":2})).unwrap();
    assert_eq!(r.memory_query(&json!({"id":1})).unwrap()["status"],"superseded");
    r.review_memory("retire",&json!({"id":2})).unwrap();
    assert!(r.memory_query(&json!({"query":"good"})).unwrap().as_array().unwrap().is_empty());
}
#[test]
fn only_closed_completed_work_verifies_explicit_proposals(){
 for (outcome,action,expected) in [("completed","close","main-review"),("blocked","close",""),("completed","request_decision","")]{
    let f=Fixture::new();let r=f.room(1);
    let w=r.insert(&args("coding","human"),"",0).unwrap();
    let id=field(&w,"id");
    r.approve(id).unwrap();
    r.transition(id,"queued","running").unwrap();
    r.memory_write(&json!({"kind":"verification","title":"Probe","body":"ok","evidence":"fixture"}),"coding:claude",id).unwrap();
    r.finish_worker(id,runner::WorkerResult{outcome:outcome.into(),summary:"done".into(),evidence:"test".into(),question:String::new()}).unwrap();
    r.transition(id,"review_queued","reviewing").unwrap();
    r.finish_review(&r.work(id).unwrap(),runner::MainResult{action:action.into(),summary:"done".into(),options:"approve?".into(),follow_up:Value::Null}).unwrap();
    let rows=r.db.query("SELECT * FROM memory",&[]).unwrap();
    assert_eq!(rows.len(),1);
    assert_eq!(rows[0]["verified_by"],expected);
 }
}

#[test]
fn main_hook_binds_prompt_to_session_and_rejects_fragments() {
    let f = Fixture::new();
    let mut main = profile();
    main.provider=Provider::Claude;
    let room=Room::open(&f.0,1,Some(&main)).unwrap();
    let settings=room.settings().unwrap();
    let session=field(&settings,"session");
    let event=json!({"hook_event_name":"UserPromptSubmit","session_id":session,"prompt":"Please  check it"});
    assert!(room.record_prompt("other",&event).is_err());
    let turn=room.record_prompt(session,&event).unwrap();
    let mut input=args("qa","routine");
    input["user_authorization"]=json!({"turn":turn,"quote":"check it","scope":"QA"});
    let pending=room.delegate(&input).unwrap();
    assert_eq!(pending["state"],"approval");
    assert_eq!(pending["unverified"],1);
    assert!(room.work_authorization(field(&pending,"id")).unwrap().is_none());
    input["user_authorization"]["quote"]=json!("Please check it");
    assert_eq!(room.delegate(&input).unwrap()["state"],"queued");
    let mut bad=event.clone();
    bad["prompt"]=json!("a".repeat(1025));
    assert!(room.record_prompt(session,&bad).is_err());
    assert_eq!(room.delegate(&input).unwrap()["state"],"approval");
    assert!(f.room(2).record_prompt(session,&event).is_err());
    let flags=authorization::main_restrictions(Provider::Claude,true);
    assert_eq!(flags,["--tools","Read,Grep,Glob","--strict-mcp-config","--system-prompt-snapshot","off"]);
}

fn fixture_missions(live: bool) {
    let f = Fixture::new();
    let defaults = Profile { provider: Provider::Codex, model: String::new(), effort: String::new() };
    let mut room = Room::open(&f.0, 1, Some(&defaults.clone().for_mission("main"))).unwrap();
    authorization::set_worker_default(&f.0, &defaults, false).unwrap();
    if !live {
        mock_cli(&f, &mut room, r#"
case "$prompt" in
    *"handling one completed worker event"*) reply "$close_reply";;
    *"Fixture check"*) reply '{"outcome":"completed","summary":"base","evidence":"tracked","question":""}';;
    *) exit 3;;
esac"#);
    }
    for (role, task) in [
        ("simple", "Repeat the word base."),
        ("research", "Identify the file containing base."),
        ("review", "Review tracked for blank lines."),
        ("qa", "Check that tracked has exactly one line."),
        ("coding", "Create copy.txt containing the single line base."),
    ] {
        let mut draft = args(role, "routine");
        draft["task"] = json!(format!("Fixture check. {task}"));
        draft["acceptance"] = json!("Include the exact word base in the summary and name tracked as evidence.");
        let item = room.insert(&draft, "", 0).unwrap();
        let id = field(&item,"id");
        room.approve(id).unwrap();
        room.execute(id).unwrap();
        let job = room.work(id).unwrap();
        assert_eq!(job["state"], "completed", "{role}");
        assert!(field(&job,"summary").contains("base"));
        assert!(field(&job,"evidence").contains("tracked"));
        assert_eq!(serde_json::from_str::<Value>(field(&job,"profile")).unwrap()["model"],defaults.clone().for_mission(role).model);
        if live && role=="coding" {
            assert_eq!(fs::read_to_string(room.worktree(id).join("copy.txt")).unwrap().trim(),"base");
        }
    }
    let rows = room.ui("reliability",&json!({})).unwrap();
    assert_eq!(rows.as_array().unwrap().len(),5);
    assert!(rows.as_array().unwrap().iter().all(|r| r["completed"]==1 && r["total"]==1 && r["avg_ms"].is_number()));
}

#[test]
fn five_mock_missions() {
    fixture_missions(false);
}

#[test]
#[ignore = "Paid Codex workers and reviews. Run only with explicit authorization."]
fn five_live_missions() {
    fixture_missions(true);
}
