use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader},
    path::Path,
    sync::Mutex,
    time::UNIX_EPOCH,
};

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Row {
    #[serde(rename = "type")]
    kind: String,
    cwd: String,
    custom_title: String,
    ai_title: String,
    is_meta: bool,
    is_sidechain: bool,
    message: Option<Message>,
    effort: Option<String>,
    per_turn_effort: Option<String>,
}

#[derive(Deserialize)]
struct Message {
    content: Content,
    model: Option<String>,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Content {
    Plain(String),
    Blocks(Vec<Block>),
}

#[derive(Deserialize)]
struct Block {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
}

#[derive(Deserialize, Serialize, Clone)]
struct Usage {
    input_tokens: u64,
    output_tokens: u64,
    #[serde(default)]
    cache_read_input_tokens: u64,
    #[serde(default)]
    cache_creation_input_tokens: u64,
}

#[derive(Default, Serialize, Clone)]
pub struct LastRequest {
    model: Option<String>,
    effort: Option<String>,
    usage: Option<Usage>,
}

#[derive(Default)]
struct Transcript {
    path: String,
    title: String,
    messages: Vec<String>,
    has_title: bool,
    latest: LastRequest,
}

fn parse(reader: impl BufRead) -> Transcript {
    let mut chat = Transcript::default();
    let mut suggested = String::new();
    for line in reader.lines().map_while(Result::ok) {
        let Ok(row) = serde_json::from_str::<Row>(&line) else {
            continue;
        };
        if row.is_sidechain || row.is_meta {
            continue;
        }
        match row.kind.as_str() {
            "custom-title" => chat.title = row.custom_title,
            "ai-title" => suggested = row.ai_title,
            "user" | "assistant" => {
                if chat.path.is_empty() && row.cwd.starts_with('/') {
                    chat.path = row.cwd
                }
                let Some(message) = row.message else { continue };
                if row.kind == "assistant"
                    && message
                        .model
                        .as_deref()
                        .is_some_and(|model| !model.starts_with('<'))
                {
                    if let Some(effort) = row.per_turn_effort.or(row.effort) {
                        chat.latest.effort = Some(effort);
                    }
                    chat.latest.model = message.model;
                    if message.usage.is_some() {
                        chat.latest.usage = message.usage;
                    }
                }
                let text = match message.content {
                    Content::Plain(s) => s,
                    Content::Blocks(blocks) => blocks
                        .into_iter()
                        .filter(|b| b.kind == "text")
                        .filter_map(|b| b.text)
                        .collect::<Vec<_>>()
                        .join("\n"),
                };
                let text = text.trim();
                if !text.is_empty()
                    && !text.starts_with("<local-command")
                    && !text.starts_with("<command-name>")
                {
                    chat.messages.push(format!("{} · {}", row.kind, text))
                }
            }
            _ => {}
        }
    }
    if chat.title.is_empty() {
        chat.title = suggested
    }
    chat.has_title = !chat.title.trim().is_empty();
    if !chat.has_title {
        chat.title = chat
            .messages
            .first()
            .and_then(|s| s.split_once(" · "))
            .map(|(_, s)| s.lines().next().unwrap_or("").chars().take(90).collect())
            .unwrap_or_default()
    }
    chat
}

#[derive(Serialize)]
pub struct Entry {
    id: String,
    path: String,
    title: String,
    updated: u64,
    preview: String,
    available: bool,
}

type Cache = HashMap<String, (u128, u64, Transcript)>;
static INDEX: Mutex<Option<Cache>> = Mutex::new(None);

fn scan(
    root: &Path,
    sessions: Option<&[String]>,
    mut visit: impl FnMut(&str, &Transcript, u64),
) -> Result<(), String> {
    let mut guard = INDEX.lock().map_err(super::error)?;
    let cache = guard.get_or_insert_with(HashMap::new);
    for dir in fs::read_dir(root).map_err(super::error)?.flatten() {
        if !dir.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let Ok(files) = fs::read_dir(dir.path()) else {
            continue;
        };
        for file in files.flatten() {
            let path = file.path();
            if path.extension().and_then(|v| v.to_str()) != Some("jsonl")
                || !file.file_type().is_ok_and(|t| t.is_file())
            {
                continue;
            }
            let Some(id) = path.file_stem().and_then(|v| v.to_str()) else {
                continue;
            };
            if sessions.is_some_and(|list| !list.iter().any(|key| key == id))
                || uuid::Uuid::parse_str(id).is_err()
            {
                continue;
            }
            let Ok(meta) = file.metadata() else { continue };
            let modified = meta
                .modified()
                .map_err(super::error)?
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default();
            let key = path.to_string_lossy().into_owned();
            if !cache
                .get(&key)
                .is_some_and(|(time, len, _)| (*time, *len) == (modified.as_nanos(), meta.len()))
            {
                let Ok(f) = fs::File::open(&path) else {
                    continue;
                };
                cache.insert(
                    key.clone(),
                    (modified.as_nanos(), meta.len(), parse(BufReader::new(f))),
                );
            }
            let chat = &cache[&key].2;
            visit(id, chat, modified.as_secs());
        }
    }
    Ok(())
}

fn search(root: &Path, query: &str) -> Result<Vec<Entry>, String> {
    let mut result = Vec::new();
    let query = query.trim().to_lowercase();
    scan(root, None, |id, chat, updated| {
        if chat.path.is_empty() || chat.messages.is_empty() {
            return;
        }
        let mut preview = String::new();
        if !query.is_empty()
            && !format!("{} {} {}", chat.title, chat.path, id)
                .to_lowercase()
                .contains(&query)
        {
            let Some((s, pos)) = chat.messages.iter().find_map(|s| {
                let lower = s.to_lowercase();
                lower.find(&query).map(|i| (s, lower[..i].chars().count()))
            }) else {
                return;
            };
            preview = s.chars().skip(pos.saturating_sub(100)).take(600).collect();
        } else {
            for s in chat.messages.iter().rev().take(3).rev() {
                preview.extend(s.chars().take(450));
                preview.push('\n');
            }
        }
        result.push(Entry {
            id: id.into(),
            path: chat.path.clone(),
            title: chat.title.clone(),
            preview,
            updated,
            available: Path::new(&chat.path).is_dir(),
        });
    })?;
    result.sort_by_key(|e| std::cmp::Reverse(e.updated));
    Ok(result)
}

pub fn has_transcript(id: &str) -> bool {
    if uuid::Uuid::parse_str(id).is_err() {
        return false;
    }
    let filename = format!("{id}.jsonl");
    fs::read_dir(config_root().join("projects")).is_ok_and(|projects| {
        projects
            .flatten()
            .any(|project| project.path().join(&filename).is_file())
    })
}

fn config_root() -> std::path::PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| Path::new(&std::env::var_os("HOME").unwrap_or_default()).join(".claude"))
}

pub(super) fn projects_root() -> std::path::PathBuf {
    config_root().join("projects")
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LiveSession {
    pid: u32,
    session_id: String,
    name: Option<String>,
    status: Option<String>,
    status_updated_at: Option<u64>,
}

#[tauri::command]
pub async fn activity() -> Result<HashMap<String, (String, u64, String, bool)>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let root = config_root();
        pane_processes()
            .lines()
            .filter_map(|line| {
                let (name, pid) = line.split_once(' ')?;
                let key = name.strip_prefix("dashboard-")?;
                if let Some(status) = crate::desktop::recent(key) {
                    return Some((key.to_string(), (status.0, status.1, status.2, true)));
                }
                let info = live_info(&root, pid.parse().ok()?)?;
                Some((
                    key.to_string(),
                    (
                        info.status?,
                        info.status_updated_at.unwrap_or_default(),
                        String::new(),
                        false,
                    ),
                ))
            })
            .collect()
    })
    .await
    .map_err(super::error)
}

fn live_info(root: &Path, pid: u32) -> Option<LiveSession> {
    let data = fs::read(root.join("sessions").join(format!("{pid}.json"))).ok()?;
    let info: LiveSession = serde_json::from_slice(&data).ok()?;
    (info.pid == pid).then_some(info)
}

fn latest_request(key: &str) -> Result<LastRequest, String> {
    let target = super::session_name(key)?;
    let id = pane_processes()
        .lines()
        .find_map(|line| {
            let (name, pid) = line.split_once(' ')?;
            if name != target {
                return None;
            }
            Some(live_info(&config_root(), pid.parse().ok()?)?.session_id)
        })
        .unwrap_or_else(|| key.to_owned());
    let mut latest = LastRequest::default();
    let root = projects_root();
    if root.is_dir() {
        scan(&root, Some(&[id]), |_, chat, _| {
            latest = chat.latest.clone()
        })?;
    }
    Ok(latest)
}

#[tauri::command]
pub async fn last_request(key: String) -> Result<LastRequest, String> {
    tauri::async_runtime::spawn_blocking(move || latest_request(&key))
        .await
        .map_err(super::error)?
}

#[derive(Serialize, Clone, Default)]
pub struct Exchange {
    prompt: String,
    reply: String,
    updated: u64,
}
fn exchange(chat: &Transcript, updated: u64) -> Exchange {
    let excerpt = |s: &str| {
        let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
        s.chars().take(280).collect::<String>()
    };
    // Notifications and hook output are recorded as user rows starting with a tag.
    let asked = chat.messages.iter().rposition(|m| {
        m.strip_prefix("user · ")
            .is_some_and(|s| !s.starts_with('<'))
    });
    let after = asked.map_or(0, |i| i + 1);
    Exchange {
        prompt: asked
            .and_then(|i| chat.messages[i].strip_prefix("user · "))
            .map(excerpt)
            .unwrap_or_default(),
        reply: chat.messages[after..]
            .iter()
            .rev()
            .find_map(|m| m.strip_prefix("assistant · "))
            .map(excerpt)
            .unwrap_or_default(),
        updated,
    }
}
pub fn exchanges(keys: &[String]) -> Result<HashMap<String, Exchange>, String> {
    let root = projects_root();
    if keys.is_empty() || !root.is_dir() {
        return Ok(HashMap::new());
    }
    // A CLI can move to another conversation, so follow the live process.
    let mut ids: HashMap<String, String> = keys.iter().map(|k| (k.clone(), k.clone())).collect();
    for line in pane_processes().lines() {
        let Some((name, pid)) = line.split_once(' ') else {
            continue;
        };
        let Some(id) = name.strip_prefix("dashboard-").and_then(|k| ids.get_mut(k)) else {
            continue;
        };
        if let Some(info) = pid.parse().ok().and_then(|p| live_info(&config_root(), p)) {
            *id = info.session_id;
        }
    }
    let wanted: Vec<_> = ids.values().cloned().collect();
    let mut found = HashMap::new();
    scan(&root, Some(&wanted), |id, chat, updated| {
        found.insert(id.to_string(), exchange(chat, updated));
    })?;
    Ok(ids
        .into_iter()
        .filter_map(|(key, id)| Some((key, found.get(&id)?.clone())))
        .collect())
}

#[test]
fn exchange_pairs_the_reply_with_the_last_prompt() {
    let mut chat = Transcript::default();
    chat.messages = [
        "user · one",
        "assistant · old",
        "user · two  words",
        "user · <task>",
    ]
    .map(String::from)
    .to_vec();
    let e = exchange(&chat, 1);
    assert_eq!((e.prompt.as_str(), e.reply.as_str()), ("two words", ""));
    chat.messages.push("assistant · done".into());
    assert_eq!(exchange(&chat, 1).reply, "done");
}

fn resolve_titles(
    root: &Path,
    sessions: &[String],
    panes: &str,
) -> Result<HashMap<String, String>, String> {
    let mut titles = HashMap::new();
    let mut transcripts: HashMap<String, String> =
        sessions.iter().map(|s| (s.clone(), s.clone())).collect();
    for line in panes.lines() {
        let Some((key, raw_pid)) = line.split_once(' ') else {
            continue;
        };
        let Some(key) = key.strip_prefix("dashboard-") else {
            continue;
        };
        if !transcripts.contains_key(key) {
            continue;
        }
        let Ok(pid) = raw_pid.parse::<u32>() else {
            continue;
        };
        // Claude can switch conversations without changing the tmux session or process.
        let Some(info) = live_info(root, pid) else {
            continue;
        };
        if let Some(name) = info.name.filter(|name| !name.trim().is_empty()) {
            titles.insert(key.to_owned(), name);
            transcripts.remove(key);
        } else {
            transcripts.insert(key.to_owned(), info.session_id);
        }
    }
    if !transcripts.is_empty() && root.join("projects").is_dir() {
        let ids = transcripts.values().cloned().collect::<Vec<_>>();
        scan(&root.join("projects"), Some(&ids), |id, chat, _| {
            if chat.has_title {
                for (key, conversation) in &transcripts {
                    if conversation == id {
                        titles.insert(key.clone(), chat.title.clone());
                    }
                }
            }
        })?;
    }
    Ok(titles)
}

fn pane_processes() -> String {
    super::tmux()
        .args(["list-panes", "-a", "-F", "#{session_name} #{pane_pid}"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default()
}

#[tauri::command]
pub async fn session_titles(sessions: Vec<String>) -> Result<HashMap<String, String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        resolve_titles(&config_root(), &sessions, &pane_processes())
    })
    .await
    .map_err(super::error)?
}

#[tauri::command]
pub async fn history(query: String) -> Result<Vec<Entry>, String> {
    let root = projects_root();
    tauri::async_runtime::spawn_blocking(move || search(&root, &query))
        .await
        .map_err(super::error)?
}

#[test]
fn reads_chat_without_tools() {
    let chat=parse(br#"{"type":"user","cwd":"/tmp/a b","message":{"content":"hello"}}
{"type":"assistant","message":{"content":[{"type":"text","text":"ok"},{"type":"tool_use","text":"hidden"}]}}
invalid
{"type":"custom-title","customTitle":"Rename"}"#.as_slice());
    assert_eq!(chat.path, "/tmp/a b");
    assert_eq!(chat.title, "Rename");
    assert_eq!(chat.messages, ["user · hello", "assistant · ok"]);
}

#[test]
fn finds_message_and_refreshes_changed_transcript() {
    let root = std::env::temp_dir().join(format!("dashboard-history-{}", std::process::id()));
    let project = root.join("project");
    fs::create_dir_all(&project).unwrap();
    let file = project.join("f7f534c6-c083-47e6-b31b-47273fb676e6.jsonl");
    let row = r#"{"type":"user","cwd":"/tmp","message":{"content":"first question"}}"#;
    fs::write(&file, row).unwrap();
    assert!(search(&root, "測試").unwrap().is_empty());
    fs::write(
        &file,
        format!(
            "{row}\n{}",
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"測試 Answer"}]}}"#
        ),
    )
    .unwrap();
    let rows = search(&root, "測試 answer").unwrap();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].preview.contains("測試 Answer"));
    assert_eq!(rows[0].path, "/tmp");
    fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "read-only check of the current user's Claude history"]
fn local_history() {
    let root = Path::new(&std::env::var_os("HOME").unwrap()).join(".claude/projects");
    let rows = search(&root, "").unwrap();
    eprintln!("{} readable conversations", rows.len());
    assert!(!rows.is_empty());
    assert!(!search(&root, &rows[0].id).unwrap().is_empty());
}

#[test]
fn latest_claude_title_unless_renamed() {
    let titles = br#"{"type":"ai-title","aiTitle":"First"}
{"type":"ai-title","aiTitle":"Latest"}"#;
    let chat = parse(titles.as_slice());
    assert!(chat.has_title);
    assert_eq!(chat.title, "Latest");
    let renamed = parse(
        br#"{"type":"custom-title","customTitle":"My name"}
{"type":"ai-title","aiTitle":"Generated"}"#
            .as_slice(),
    );
    assert_eq!(renamed.title, "My name");
    assert!(!parse(br#"{"type":"user","message":{"content":"hello"}}"#.as_slice()).has_title);
}

#[test]
fn live_name_tracks_process_even_if_conversation_id_changes() {
    let root = std::env::temp_dir().join(format!("dashboard-live-{}", std::process::id()));
    let dir = root.join("sessions");
    fs::create_dir_all(&dir).unwrap();
    let ids = vec!["launch".to_string()];
    for name in ["第一個標題", "Renamed"] {
        fs::write(
            dir.join("123.json"),
            serde_json::json!({"pid":123,"sessionId":"different","name":name}).to_string(),
        )
        .unwrap();
        let titles = resolve_titles(&root, &ids, "dashboard-launch 123").unwrap();
        assert_eq!(titles["launch"], name);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "requires running dashboard sessions with named Claude panes"]
fn compare_live_pane_titles() {
    let ids = super::running().unwrap();
    assert!(!ids.is_empty());
    let titles = resolve_titles(&config_root(), &ids, &pane_processes()).unwrap();
    let output = super::tmux()
        .args(["list-panes", "-a", "-F", "#{session_name} #{pane_title}"])
        .output()
        .unwrap();
    for id in &ids {
        assert!(String::from_utf8_lossy(&output.stdout)
            .lines()
            .any(
                |line| line.starts_with(&format!("dashboard-{id} ")) && line.ends_with(&titles[id])
            ));
    }
    eprintln!("{} live names matched Claude terminal titles", ids.len());
}

#[test]
fn request_metrics_prefer_turn_effort() {
    let chat=parse(br#"{"type":"assistant","effort":"low","perTurnEffort":"medium","message":{"model":"demo","content":[],"usage":{"input_tokens":12,"output_tokens":7,"cache_read_input_tokens":120}}}"#.as_slice());
    assert_eq!(chat.latest.effort.as_deref(), Some("medium"));
    assert_eq!(chat.latest.usage.unwrap().output_tokens, 7);
}

#[test]
#[ignore = "requires active Claude conversations with completed requests"]
fn current_dashboard_metrics() {
    let ids = super::running().unwrap();
    assert!(!ids.is_empty());
    for key in ids {
        let request = latest_request(&key).unwrap();
        assert!(request.usage.is_some() && request.effort.is_some() && request.model.is_some());
    }
}
