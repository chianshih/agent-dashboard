use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

// Keep a small independent history even once the raw CLI log reaches its limit.
#[derive(Default, serde::Deserialize)]
pub(super) struct Activity {
    count: u64,
    steps: Vec<Value>,
}

fn file_label(action: &str, path: &str) -> String {
    let Some(name) = Path::new(path).file_name().and_then(|n| n.to_str()) else {
        return action.into();
    };
    let name: String = name.chars().filter(|c| !c.is_control()).take(96).collect();
    format!("{action} · {name}")
}

fn command_label(command: &str) -> String {
    let mut words = command.split_whitespace();
    let executable = |word: &str| {
        word.trim_matches(['\'', '"'])
            .rsplit('/')
            .next()
            .unwrap_or("")
            .to_owned()
    };
    let mut name = executable(words.next().unwrap_or(""));
    if matches!(name.as_str(), "bash" | "sh" | "zsh") && matches!(words.next(), Some("-lc" | "-c"))
    {
        name = executable(words.next().unwrap_or(""));
    }
    match name.as_str() {
        "git" | "ls" | "cat" | "rg" | "grep" | "sed" | "find" | "head" | "tail" | "wc"
        | "cargo" | "npm" | "pnpm" | "node" | "python" | "python3" | "pytest" | "make" | "go"
        | "rustc" | "tsc" | "cd" | "pwd" | "curl" | "jq" => format!("Run · {name}"),
        _ => "Shell command".into(),
    }
}

impl Activity {
    fn push(&mut self, label: String) {
        self.count += 1;
        let created = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        self.steps.push(json!({"label":label,"created":created}));
        if self.steps.len() > 24 {
            self.steps.remove(0);
        }
    }

    fn observe(&mut self, event: &Value) {
        match field(event, "type") {
            "assistant" => {
                for block in event["message"]["content"].as_array().into_iter().flatten() {
                    if block["type"] != "tool_use" {
                        continue;
                    }
                    let input = &block["input"];
                    let name = field(block, "name");
                    self.push(match name {
                        "Read" | "Write" | "Edit" | "MultiEdit" => {
                            file_label(name, field(input, "file_path"))
                        }
                        "Bash" => command_label(field(input, "command")),
                        "Glob" | "Grep" | "WebSearch" | "WebFetch" => name.into(),
                        n if n.ends_with("__memory_query") => "Search memory".into(),
                        _ => "Tool call".into(),
                    });
                }
            }
            "item.started" | "item.completed" => {
                let item = &event["item"];
                let started = event["type"] == "item.started";
                match field(item, "type") {
                    "command_execution" if started => {
                        self.push(command_label(field(item, "command")))
                    }
                    "mcp_tool_call" if started => self.push("MCP tool".into()),
                    "web_search" if started => self.push("Web search".into()),
                    "file_change" if !started => {
                        for change in item["changes"].as_array().into_iter().flatten() {
                            self.push(file_label(
                                match field(change, "kind") {
                                    "add" => "Add",
                                    "delete" => "Delete",
                                    _ => "Edit",
                                },
                                field(change, "path"),
                            ));
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    pub(super) fn record(&mut self, event: &Value, path: &Path) {
        let before = self.count;
        self.observe(event);
        if before == self.count {
            return;
        }
        let snapshot = json!({"count":self.count,"steps":self.steps});
        let tmp = path.with_extension("tmp");
        if fs::write(&tmp, snapshot.to_string()).is_ok() {
            let _ = fs::rename(tmp, path);
        }
    }
}

impl Room {
    pub(super) fn activity(&self, id: &str) -> Option<Value> {
        uuid(id).ok()?;
        let data = fs::read(self.data.join(format!("{id}.activity.json"))).ok()?;
        serde_json::from_slice(&data).ok()
    }

    // Inspect on demand so old failures work too, and removed files aren't advertised.
    pub(super) fn inspect_work(&self, id: &str) -> Result<Value> {
        let mut job = self.work(id)?;
        if let Some(activity) = self.activity(id) {
            job["activity"] = activity;
        }
        if matches!(
            field(&job, "state"),
            "failed" | "interrupted" | "review_failed"
        ) && job["base"] != FOLDER && !field(&job, "base").is_empty()
            && field(&job, "source").is_empty()
        {
            let dir = self.worktree(id);
            if dir.canonicalize().as_ref().ok() == Some(&dir)
                && dir
                    .join(".git")
                    .symlink_metadata()
                    .is_ok_and(|m| m.is_file())
            {
                match crate::git::recoverable_files(&dir) {
                    Ok(files) if !files.is_empty() => {
                        job["recovery"] = json!({"verified":false,"worktree":dir,"count":files.len(),
                            "files":files.iter().take(100).collect::<Vec<_>>()});
                    }
                    Err(_) => job["recovery_error"] = json!("Could not inspect worktree changes"),
                    _ => {}
                }
            }
        }
        Ok(job)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_tool_metadata_only() {
        let mut feed = Activity::default();
        for _ in 0..30 {
            feed.observe(&json!({"type":"assistant","message":{"content":[
                {"type":"tool_use","name":"Read","input":{"file_path":"/private/report.md"}},
                {"type":"text","text":"private"}
            ]}}));
        }
        feed.observe(&json!({"type":"item.started","item":{"type":"command_execution","command":"/bin/bash -lc 'rg private'"}}));
        feed.observe(&json!({"type":"item.completed","item":{"type":"file_change","changes":[{"path":"private/code.rs","kind":"add"}]}}));
        assert_eq!(feed.steps.len(), 24);
        assert_eq!(feed.count, 32);
        assert_eq!(feed.steps[21]["label"], "Read · report.md");
        assert_eq!(feed.steps[22]["label"], "Run · rg");
        assert_eq!(feed.steps[23]["label"], "Add · code.rs");
        assert!(!json!(feed.steps).to_string().contains("private"));
        assert_eq!(command_label("TOKEN=private npm test"), "Shell command");
    }
}
