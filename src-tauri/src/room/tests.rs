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

fn confirmed_args(role: &str, risk: &str, turn: &str) -> Value {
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
    assert!(call(&alpha, &a, "delegate", &args("coding", "routine")).is_err());
    let job = call(
        &alpha,
        &a,
        "delegate",
        &confirmed_args("coding", "routine", "fixture-go-ahead"),
    )
    .unwrap();
    assert_eq!(job["state"], "queued");
    assert!(call(&beta, &b, "handoff_get", &job).is_err());
    assert!(job.get("mcp_token").is_none());
    assert_eq!(
        f.room(1).settings().unwrap()["session"],
        alpha.settings().unwrap()["session"]
    );
    assert!(rpc::MAIN_GUIDE.len() < 1400);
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
        .delegate(&confirmed_args("qa", "routine", "legacy-approved"))
        .unwrap();
    let b = room
        .delegate(&confirmed_args("coding", "routine", "legacy-approved"))
        .unwrap();
    let c = room
        .delegate(&confirmed_args("review", "routine", "legacy-approved"))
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
    let job = room.delegate(&confirmed_args("research", "routine", "chat")).unwrap();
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

    crate::agents::prepare_memory(&room.path).unwrap();
    for name in ["STATUS", "MEMORY", "DECISIONS"] {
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
    let initial = confirmed_args("qa", "routine", "first-go-ahead");
    let first = room.delegate(&initial).unwrap();
    let id = field(&first, "id");
    assert_eq!(first["state"], "queued");
    let duplicate = room.delegate(&initial).unwrap();
    assert_eq!(duplicate["id"], id);
    assert_eq!(duplicate["reused"], true);
    let concurrent = room
        .delegate(&confirmed_args("qa", "routine", "another-in-flight"))
        .unwrap();
    assert_eq!(concurrent["id"], id);
    assert_eq!(concurrent["reused"], true);
    let mut new_scope = initial.clone();
    new_scope["user_authorization"]["scope"] = json!("Different scope");
    assert!(room.delegate(&new_scope).is_err());
    assert!(room
        .delegate(&confirmed_args("review", "routine", "first-go-ahead"))
        .is_err());

    room.db
        .transaction(|| room.transition(id, "queued", "completed"))
        .unwrap();
    drop(room);
    let reopened = f.room(1);
    assert_eq!(reopened.delegate(&initial).unwrap()["id"], id);
    let later = reopened
        .delegate(&confirmed_args("qa", "routine", "later-go-ahead"))
        .unwrap();
    assert_ne!(later["id"], id);
    assert_eq!(later["state"], "queued");

    reopened
        .ui(
            "automation",
            &json!({"mode":"off","chain_limit":2,"worker_override":null}),
        )
        .unwrap();
    let mut needs_review = confirmed_args("coding", "routine", "human-review");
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
    assert!(beta.delegate(&args("qa", "routine")).is_err());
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
        .delegate(&confirmed_args("qa", "routine", "legacy-go-ahead"))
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
    fs::create_dir(&notes).unwrap();
    fs::write(notes.join("STATUS.md"), "older tab update").unwrap();
    assert_eq!(current()["unverified_status_note"],"older tab update");
    fs::write(notes.join("STATUS.md"), "latest tab update").unwrap();
    assert_eq!(current()["unverified_status_note"],"latest tab update");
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
    assert!(room.startup(rpc::MAIN_GUIDE).len() < 3400);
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
    let coding = room.delegate(&confirmed_args("coding","routine","code")).unwrap();
    let id = field(&coding,"id");
    assert_eq!(coding["base"], "folder");
    assert_eq!(coding["excludes_changes"], 0);
    assert_eq!(room.worktree_for(&coding).unwrap(), dir);
    assert!(room.delegate(&confirmed_args("report","routine","conflict")).is_err());
    let research = room.delegate(&confirmed_args("research","routine","read")).unwrap();
    assert_eq!(room.worktree_for(&research).unwrap(), dir);
    assert!(room.save_workspace(&json!({"mode":"folder","git_dir":""})).is_err());
    room.transition(id,"queued","running").unwrap();
    fs::write(dir.join("tracked"), "live edit").unwrap();
    room.finish_worker(id,runner::WorkerResult {
        outcome:"completed".into(),summary:"Changed".into(),evidence:"tracked".into(),question:String::new()
    }).unwrap();
    room.transition(id,"review_queued","reviewing").unwrap();
    room.transition(id,"reviewing","completed").unwrap();
    let mut args = confirmed_args("qa","routine","qa");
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
    let job = room.delegate(&confirmed_args("coding","routine","nested")).unwrap();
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
