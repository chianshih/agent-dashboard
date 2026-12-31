use crate::{error, management::storage};
use serde_json::{json, Value};
use std::{fs, io::Read, path::PathBuf, process::Command};
use tauri::Emitter;

pub fn settings(key: &str, args: &mut Vec<String>) -> Result<(), String> {
    session_settings(key, args, None)
}

pub fn session_settings(
    key: &str,
    args: &mut Vec<String>,
    project: Option<u64>,
) -> Result<(), String> {
    let key = uuid::Uuid::parse_str(key).map_err(error)?;
    let exe = crate::dashboard_executable()?;
    let exe = exe
        .to_str()
        .ok_or("Invalid executable path")?
        .replace('\'', "'\\''");
    let command = format!("'{exe}' --session-hook {key}");
    let mut config = if let Some(i) = args.iter().position(|s| s == "--settings") {
        args.remove(i);
        serde_json::from_str(&args.remove(i)).map_err(error)?
    } else {
        json!({"hooks":{}})
    };
    for event in [
        "SessionStart",
        "UserPromptSubmit",
        "PreToolUse",
        "PostToolUse",
        "Notification",
        "PermissionRequest",
        "Stop",
        "SessionEnd",
    ] {
        let command = match (event, project) {
            ("UserPromptSubmit", Some(id)) => format!("{command} {id}"),
            _ => command.clone(),
        };
        let entry = &mut config["hooks"][event];
        if entry.is_null() {
            *entry = json!([]);
        }
        entry
            .as_array_mut()
            .ok_or("Invalid hooks")?
            .push(json!({"hooks":[{"type":"command","command":command,"timeout":3}]}));
    }
    args.extend(["--settings".into(), config.to_string()]);
    Ok(())
}

fn signal(input: &Value) -> Option<(&'static str, String)> {
    let state = match input["hook_event_name"].as_str()? {
        "UserPromptSubmit" | "PreToolUse" | "PostToolUse" => "working",
        "PermissionRequest" => "permission",
        "Notification" => match input["notification_type"].as_str()? {
            "permission_prompt" => "permission",
            "idle_prompt" | "elicitation_dialog" => "waiting",
            _ => return None,
        },
        "SessionStart" => "starting",
        "Stop" => "idle",
        "SessionEnd" => "ended",
        _ => return None,
    };
    let tool = input["tool_name"]
        .as_str()
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        .take(50)
        .collect();
    Some((state, tool))
}

pub fn hook(key: &str, project: Option<u64>) -> Option<()> {
    let id = uuid::Uuid::parse_str(key).ok()?;
    let input: Value = serde_json::from_reader(std::io::stdin().take(4 * 1024 * 1024)).ok()?;
    let (state, tool) = signal(&input)?;
    if let Some(project) = project {
        if let Ok(turn) = crate::room::record_prompt(project, key, &input) {
            println!(
                "{}",
                json!({"hookSpecificOutput":{"hookEventName":"UserPromptSubmit",
                "additionalContext":format!("Dashboard user_authorization turn ID: {turn}. Use the exact user prompt as quote.")}})
            );
        }
    }
    let dir = storage().ok()?.join("sessions");
    fs::create_dir_all(&dir).ok()?;
    let tmp = dir.join(uuid::Uuid::new_v4().to_string());
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis() as u64;
    fs::write(
        &tmp,
        json!({"event":input["hook_event_name"],"state":state,"at":at,"tool":tool}).to_string(),
    )
    .ok()?;
    fs::rename(tmp, dir.join(format!("{id}.json"))).ok()
}

pub fn recent(key: &str) -> Option<(String, u64, String)> {
    let id = uuid::Uuid::parse_str(key).ok()?;
    let record: Value = serde_json::from_slice(
        &fs::read(storage().ok()?.join(format!("sessions/{id}.json"))).ok()?,
    )
    .ok()?;
    let at = record["at"].as_u64()?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis() as u64;
    (now.checked_sub(at)? < 30000).then(|| {
        (
            record["state"].as_str().unwrap_or_default().into(),
            at,
            record["tool"].as_str().unwrap_or_default().into(),
        )
    })
}

#[tauri::command]
pub fn open_folder(path: PathBuf, editor: bool) -> Result<(), String> {
    if !path.is_absolute() || !path.is_dir() {
        return Err("Folder unavailable".into());
    }
    let mut child = Command::new(if editor { "code" } else { "xdg-open" })
        .arg(path)
        .spawn()
        .map_err(error)?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[tauri::command]
pub async fn alert(
    window: tauri::WebviewWindow,
    key: String,
    status: String,
) -> Result<(), String> {
    if window.is_focused().unwrap_or(true) {
        return Ok(());
    }
    let _ = window.request_user_attention(Some(tauri::UserAttentionType::Informational));
    tauri::async_runtime::spawn_blocking(move || {
        let output = Command::new("timeout")
            .args([
                "90s",
                "notify-send",
                "-a",
                "Agent Dashboard",
                "-A",
                "default=Open",
                "--",
                "Agent Dashboard",
                &status,
            ])
            .output()
            .map_err(error)?;
        if output.stdout.starts_with(b"default") {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
            window.emit("dashboard-open", key).map_err(error)?;
        }
        Ok::<_, String>(())
    })
    .await
    .map_err(error)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn events_and_notes_coexist() {
        let mut args = vec![
            "--settings".into(),
            r#"{"hooks":{"Stop":[{"hooks":[]}]}}"#.into(),
        ];
        settings(&uuid::Uuid::new_v4().to_string(), &mut args).unwrap();
        let config: Value = serde_json::from_str(&args[1]).unwrap();
        assert_eq!(config["hooks"]["Stop"].as_array().unwrap().len(), 2);
        for (event, kind, state) in [
            ("SessionStart", "", "starting"),
            ("UserPromptSubmit", "", "working"),
            ("PreToolUse", "", "working"),
            ("PostToolUse", "", "working"),
            ("Stop", "", "idle"),
            ("SessionEnd", "", "ended"),
            ("Notification", "idle_prompt", "waiting"),
            ("Notification", "permission_prompt", "permission"),
            ("PermissionRequest", "", "permission"),
        ] {
            assert!(config["hooks"][event].is_array());
            assert_eq!(
                signal(&json!({"hook_event_name":event,"notification_type":kind}))
                    .unwrap()
                    .0,
                state
            );
        }
        assert!(signal(&json!({"hook_event_name":"Notification"})).is_none());
    }
}
