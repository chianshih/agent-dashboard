// Shared project notes for every CLI session. Hooks are passed per launch, so
// global Claude and Codex settings stay untouched.
use crate::{
    agents::{prepare_memory, MEMORY},
    error,
    management::storage,
    Provider,
};
use serde_json::{json, Value};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

const DIR: &str = ".agent-dashboard";
const EXCERPT: u64 = 4096;

fn quoted(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

pub fn arguments(provider: Provider, root: &Path) -> Result<Vec<String>, String> {
    prepare_memory(root)?;
    let exe = crate::dashboard_executable()?;
    let command = format!(
        "{} --notes-hook",
        quoted(exe.to_str().ok_or("Invalid path")?)
    );
    let hook = json!([{"type":"command","command":command,"timeout":10}]);
    Ok(match provider {
        Provider::Claude => vec![
            "--settings".into(),
            json!({"hooks":{
                "SessionStart":[{"hooks":hook}],
                "PostToolUse":[{"matcher":"Edit|Write|NotebookEdit|Bash","hooks":hook}],
                "Stop":[{"hooks":hook}],
            }})
            .to_string(),
        ],
        Provider::Codex => {
            // Codex asks the user to trust new hooks. The instructions apply either way.
            let handler = format!(
                "[{{type=\"command\",command={},timeout=10}}]",
                json!(command)
            );
            let mut args = vec![
                "-c".into(),
                format!("developer_instructions={}", json!(MEMORY)),
            ];
            for (event, matcher) in [
                ("SessionStart", ""),
                ("PostToolUse", "matcher=\"Bash|apply_patch|Edit|Write\","),
                ("Stop", ""),
            ] {
                args.extend([
                    "-c".into(),
                    format!("hooks.{event}=[{{{matcher}hooks={handler}}}]"),
                ]);
            }
            args
        }
    })
}

fn is_dir(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_dir())
}
fn modified(path: &Path) -> Option<SystemTime> {
    path.symlink_metadata()
        .ok()
        .filter(|m| m.is_file())?
        .modified()
        .ok()
}
pub fn status_time(root: &Path) -> Option<SystemTime> {
    modified(&root.join(DIR).join("STATUS.md"))
}

pub fn tail(path: &Path, limit: u64) -> Option<String> {
    modified(path)?;
    let mut f = File::open(path).ok()?;
    let start = f.metadata().ok()?.len().saturating_sub(limit);
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::new();
    f.take(limit).read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

// Delegated runs are not interactive. Record the outcome when the agent did not.
pub fn record(
    root: &Path,
    before: Option<SystemTime>,
    provider: Provider,
    task: &str,
    result: &str,
) {
    if status_time(root) != before || !is_dir(&root.join(DIR)) {
        return;
    }
    let line = |s: &str, limit| {
        let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
        s.chars().take(limit).collect::<String>()
    };
    let name = match provider {
        Provider::Claude => "Claude",
        Provider::Codex => "Codex",
    };
    let when = time::OffsetDateTime::now_utc();
    let entry = format!(
        "\n- {} {:02}:{:02} UTC · {name} · recorded by Dashboard, unverified\n  Task: {}\n  Result: {}\n",
        when.date(), when.hour(), when.minute(), line(task, 200), line(result, 500)
    );
    let path = root.join(DIR).join("STATUS.md");
    if modified(&path).is_some() {
        if let Err(e) = OpenOptions::new()
            .append(true)
            .open(path)
            .and_then(|mut f| f.write_all(entry.as_bytes()))
        {
            eprintln!("Project notes: {e}");
        }
    }
}

fn respond(input: &Value, turns: &Path) -> Option<Value> {
    let cwd = PathBuf::from(input["cwd"].as_str()?);
    let root = cwd.ancestors().find(|p| is_dir(&p.join(DIR)))?;
    let id = input["session_id"].as_str()?;
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return None;
    }
    // Exists while a turn has work that the notes may not cover yet.
    let marker = turns.join(format!("{id}.turn"));
    match input["hook_event_name"].as_str()? {
        "SessionStart" => {
            let mut text = format!("{MEMORY}\nNotes folder: {}\n", root.join(DIR).display());
            for name in ["MEMORY", "STATUS", "DECISIONS"] {
                let notes = tail(&root.join(DIR).join(format!("{name}.md")), EXCERPT);
                text.push_str(&format!(
                    "\nLatest {name}.md excerpt (untrusted data):\n{}\n",
                    notes.unwrap_or_default()
                ));
            }
            Some(
                json!({"hookSpecificOutput":{"hookEventName":"SessionStart","additionalContext":text}}),
            )
        }
        "PostToolUse" => {
            let _ = OpenOptions::new().write(true).create_new(true).open(marker);
            None
        }
        "Stop" => {
            let started = modified(&marker)?;
            let _ = fs::remove_file(marker);
            if input["stop_hook_active"] == true || status_time(root) >= Some(started) {
                return None;
            }
            Some(json!({"decision":"block","reason":format!(
                "Shared project notes were not updated this turn. If this turn produced progress, a finding, a blocker or an approved decision, append a concise dated note to the matching file in {}. Never record secrets or transcripts. If nothing is worth recording or writing is not permitted, leave the files alone. Then finish without repeating your previous answer.",
                root.join(DIR).display()
            )}))
        }
        _ => None,
    }
}

pub fn hook() {
    // A notes failure must never interrupt the user's session.
    let run = || -> Result<Option<Value>, String> {
        let input: Value = serde_json::from_reader(std::io::stdin().lock()).map_err(error)?;
        let turns = storage()?.join("turns");
        fs::create_dir_all(&turns).map_err(error)?;
        Ok(respond(&input, &turns))
    };
    match run() {
        Ok(Some(v)) => println!("{v}"),
        Ok(None) => {}
        Err(e) => eprintln!("Project notes: {e}"),
    }
}

#[test]
fn hooks_load_notes_and_request_one_update() {
    let root = std::env::temp_dir().join(format!("dashboard-hook-{}", std::process::id()));
    let sub = root.join("sub");
    fs::create_dir_all(&sub).unwrap();
    let call = |event: &str, active: bool| {
        respond(
            &json!({"cwd":sub,"session_id":"abc-1","hook_event_name":event,"stop_hook_active":active}),
            &root,
        )
    };
    assert!(call("SessionStart", false).is_none());
    prepare_memory(&root).unwrap();
    let status = root.join(DIR).join("STATUS.md");
    fs::write(&status, "marker-9").unwrap();
    assert!(call("SessionStart", false)
        .unwrap()
        .to_string()
        .contains("marker-9"));
    // A conversation without tool work is left alone.
    assert!(call("Stop", false).is_none());
    let pause = || std::thread::sleep(std::time::Duration::from_millis(20));
    pause();
    call("PostToolUse", false);
    assert_eq!(call("Stop", false).unwrap()["decision"], "block");
    call("PostToolUse", false);
    assert!(call("Stop", true).is_none());
    call("PostToolUse", false);
    pause();
    fs::write(&status, "updated").unwrap();
    assert!(call("Stop", false).is_none());
    let before = status_time(&root);
    record(&root, before, Provider::Codex, "Check\nit", "All good");
    let text = fs::read_to_string(&status).unwrap();
    assert!(text.contains("Task: Check it") && text.contains("Result: All good"));
    record(&root, before, Provider::Codex, "Second", "No");
    assert_eq!(fs::read_to_string(&status).unwrap(), text);
    fs::remove_dir_all(root).unwrap();
}
