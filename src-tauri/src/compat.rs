use crate::Provider;
use serde::Serialize;
use std::{
    collections::HashMap,
    process::{Command, Stdio},
    sync::{LazyLock, Mutex},
};

#[derive(Clone, Serialize)]
pub struct Check {
    name: &'static str,
    version: String,
    tested: bool,
    missing: Vec<String>,
}
static CACHE: LazyLock<Mutex<HashMap<String, Check>>> = LazyLock::new(Default::default);

fn output(name: &str, args: &[&str]) -> Option<String> {
    let dir = std::env::temp_dir().join(format!("dashboard-probe-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&dir).ok()?;
    let out = Command::new("timeout")
        .args(["-k", "1", "4", name])
        .args(args)
        .current_dir(&dir)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", &dir)
        .env("DISABLE_AUTOUPDATER", "1")
        .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
        .stdin(Stdio::null())
        .output();
    let _ = std::fs::remove_dir_all(dir);
    let result = out.ok()?;
    result
        .status
        .success()
        .then(|| String::from_utf8_lossy(&result.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
}

fn has_flag(text: &str, flag: &str) -> bool {
    text.split(|c: char| c.is_whitespace() || matches!(c, ',' | '=' | '[' | ']'))
        .any(|s| s == flag)
}

fn check(provider: Provider) -> Check {
    let name = if provider == Provider::Claude {
        "claude"
    } else {
        "codex"
    };
    let version = output(name, &["--version"]).unwrap_or_default();
    let key = format!("{name}:{version}");
    if let Some(saved) = CACHE.lock().unwrap().get(&key) {
        return saved.clone();
    }
    let tested = version.split_whitespace().any(|s| match provider {
        Provider::Claude => matches!(s, "2.1.357" | "2.1.358"),
        Provider::Codex => s == "0.180.0",
    });
    let mut result = Check {
        name,
        version,
        tested,
        missing: vec![],
    };
    if result.version.is_empty() {
        return result;
    }
    let mut verify = |args: &[&str], flags: &str| {
        let help = output(name, args).unwrap_or_default();
        for flag in flags.split_whitespace() {
            if !has_flag(&help, flag) {
                result.missing.push(flag.into());
            }
        }
    };
    match provider{
        Provider::Claude=>verify(&["--help"],"--json-schema --tools --disallowedTools --permission-mode --session-id --resume --settings --mcp-config --strict-mcp-config --append-system-prompt --output-format --system-prompt-snapshot --effort --model"),
        Provider::Codex=>{
            verify(&["exec","--help"],"--output-schema --output-last-message --json --sandbox --no-subagents --skip-git-repo-check --ignore-user-config -c resume");
            verify(&["resume","--help"],"--include-non-interactive");
        }
    }
    CACHE.lock().unwrap().insert(key, result.clone());
    result
}

pub fn all() -> Vec<Check> {
    [Provider::Claude, Provider::Codex]
        .into_iter()
        .map(check)
        .collect()
}

#[tauri::command]
pub async fn cli_checks() -> Result<Vec<Check>, String> {
    tauri::async_runtime::spawn_blocking(all)
        .await
        .map_err(crate::error)
}

// Each runner is a new process. Inspect its actual command, including resume.
pub fn schema(provider: Provider, resume: bool) -> bool {
    if cfg!(test) {
        return true;
    }
    let (name, args, flag): (&str, &[&str], &str) = match provider {
        Provider::Claude => ("claude", &["--help"], "--json-schema"),
        Provider::Codex if resume => ("codex", &["exec", "resume", "--help"], "--output-schema"),
        Provider::Codex => ("codex", &["exec", "--help"], "--output-schema"),
    };
    output(name, args).is_some_and(|text| has_flag(&text, flag))
}

#[test]
fn checks_whole_options() {
    assert!(has_flag("  -c, --config <value>", "-c"));
    assert!(!has_flag("--json-schema <value>", "--json"));
}
