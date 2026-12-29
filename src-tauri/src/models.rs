use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
};

fn read(file: &Path) -> Option<Value> {
    let meta = file.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 8 * 1024 * 1024 {
        return None;
    }
    serde_json::from_slice(&fs::read(file).ok()?).ok()
}

fn ids(models: &Value, key: &str) -> Vec<String> {
    let mut result = Vec::new();
    for m in models.as_array().into_iter().flatten() {
        if key == "slug" && m["visibility"] != "list" {
            continue;
        }
        if key == "id" && !matches!(m["section"].as_str(), Some("main" | "overflow")) {
            continue;
        }
        let Some(id) = m[key].as_str() else { continue };
        if super::agents::valid_model(id) && !result.iter().any(|s| s == id) {
            result.push(id.to_owned());
        }
    }
    result
}

fn claude_models(dir: &Path) -> Vec<String> {
    // Prefer the newest catalog. The directory also contains an index.
    let mut files: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort_by_cached_key(|p| std::cmp::Reverse(p.metadata().and_then(|m| m.modified()).ok()));
    for path in files {
        let Some(data) = read(&path) else { continue };
        if data["catalog"]["surface"] != "cc" {
            continue;
        }
        let names = ids(&data["catalog"]["config"]["models"], "id");
        if !names.is_empty() {
            return names;
        }
    }
    Vec::new()
}

#[tauri::command]
pub fn agent_models() -> Value {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let codex = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".codex"));
    let claude = std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".claude"));
    let cache = read(&codex.join("models_cache.json")).unwrap_or_default();
    serde_json::json!({"codex":ids(&cache["models"],"slug"),"claude":claude_models(&claude.join("cache/model-catalog"))})
}

#[test]
fn only_visible_unique_valid_models() {
    let data = serde_json::json!([
        {"slug":"first","visibility":"list"},{"slug":"private","visibility":"hide"},
        {"slug":"first","visibility":"list"},{"slug":"--invalid","visibility":"list"},
        {"id":"claude-visible","section":"main"},{"id":"claude-older","section":"overflow"},
        {"id":"claude-hidden","section":"hidden"}]);
    assert_eq!(ids(&data, "slug"), ["first"]);
    assert_eq!(ids(&data, "id"), ["claude-visible", "claude-older"]);
}
