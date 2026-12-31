// Read-only snapshot across projects. No model calls.
use crate::{error, git, history, management};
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

#[tauri::command]
pub async fn overview(paths: Vec<PathBuf>, sessions: Vec<String>) -> Result<Overview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let projects = paths
            .into_iter()
            .map(|path| {
                let note=management::storage().ok().and_then(|root|{
                    let id=management::Store(root.clone()).project_at(&path).ok()??;
                    crate::room::memory::latest(&root,id)
                }).unwrap_or_default();
                let project = Project {
                    git: crate::room::workspace::panel_dir(&path).ok().flatten().and_then(|dir| git::summary(&dir)),
                    note,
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
