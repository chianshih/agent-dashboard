// Read-only snapshot across projects. No model calls.
use crate::{error, git, history, notes};
use serde::Serialize;
use std::{collections::HashMap, path::PathBuf};

#[derive(Serialize)]
struct Project {
    git: Option<git::Summary>,
    note: String,
}
#[derive(Serialize)]
pub struct Overview {
    projects: HashMap<PathBuf, Project>,
    sessions: HashMap<String, history::Exchange>,
}

fn last_note(text: &str) -> String {
    let start = text.rfind("\n- ").map_or(0, |i| i + 1);
    let note = text[start..].trim();
    if !note.starts_with("- ") {
        return String::new();
    }
    let note = note[2..].split_whitespace().collect::<Vec<_>>().join(" ");
    note.chars().take(320).collect()
}

#[tauri::command]
pub async fn overview(paths: Vec<PathBuf>, sessions: Vec<String>) -> Result<Overview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let projects = paths
            .into_iter()
            .map(|path| {
                let status = path.join(".agent-dashboard/STATUS.md");
                let project = Project {
                    git: crate::room::workspace::panel_dir(&path).ok().flatten().and_then(|dir| git::summary(&dir)),
                    note: last_note(&notes::tail(&status, 4096).unwrap_or_default()),
                };
                (path, project)
            })
            .collect();
        Ok(Overview {
            projects,
            sessions: history::exchanges(&sessions)?,
        })
    })
    .await
    .map_err(error)?
}

#[test]
fn reads_only_the_latest_note() {
    assert_eq!(
        last_note("# STATUS\n\n- old\n- new\n  detail\n"),
        "new detail"
    );
    assert_eq!(last_note("# STATUS\n"), "");
}
