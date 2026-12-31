use super::*;
use crate::Provider;
use std::io::Read;

// Native worker and Main review events share a bounded log. Only accept the
// worker's startup event, never a UUID from the review or from assistant text.
pub(super) fn native_id(event: &Value, provider: Provider) -> Option<&str> {
    let key = match provider {
        Provider::Claude if event["type"] == "system" && event["subtype"] == "init" => "session_id",
        Provider::Codex if event["type"] == "thread.started" => "thread_id",
        _ => return None,
    };
    uuid(event[key].as_str()?).ok()
}

fn from_log(log: &str, provider: Provider) -> Option<String> {
    log.lines()
        .take_while(|line| *line != "Main received a project result.")
        .find_map(|line| {
            let event = serde_json::from_str(line).ok()?;
            native_id(&event, provider).map(str::to_owned)
        })
}

impl Room {
    pub(super) fn chat_id(&self, id: &str, provider: Provider) -> Option<String> {
        if let Ok(saved) = fs::read_to_string(self.data.join(format!("{id}.session"))) {
            return uuid(&saved).ok().map(str::to_owned);
        }
        // Older handoffs predate the separate session ID file.
        let mut bytes = Vec::new();
        File::open(self.data.join(format!("{id}.log")))
            .ok()?
            .take(96 * 1024)
            .read_to_end(&mut bytes)
            .ok()?;
        from_log(&String::from_utf8_lossy(&bytes), provider)
    }

    // The directory a saved native session belongs to, if it is still usable.
    pub(super) fn session_dir(&self, job: &Value) -> Result<PathBuf> {
        let direct = job["base"] == FOLDER;
        if direct && self.workspace()?["mode"] != FOLDER {
            return Err("Switch back to Folder mode to resume this mission.".into());
        }
        let cwd = self.job_dir(job);
        if !cwd.is_dir()
            || fs::canonicalize(&cwd).map_err(error)? != cwd
            || (!direct && !cwd.join(".git").is_file())
        {
            return Err("The worker worktree is unavailable.".into());
        }
        Ok(cwd)
    }

    pub(super) fn chat(&self, id: &str, job: &Value) -> Result<(PathBuf, Vec<String>)> {
        uuid(id)?;
        if job["role"] == "decision"
            || field(job, "base").is_empty()
            || matches!(
                field(job, "state"),
                "queued" | "running" | "reviewing" | "review_queued"
            )
        {
            return Err("Wait for the worker and Main review to finish.".into());
        }
        let cwd = self.session_dir(job)?;
        let profile: Profile = serde_json::from_str(field(job, "profile")).map_err(error)?;
        let thread = self
            .chat_id(id, profile.provider)
            .ok_or("No saved native worker session was found.")?;
        let read_only = workspace::read_only(field(job, "role"));
        let guide = "Continue this worker conversation with the user in this workspace. Answer normally. The automated assignment ended. Do not submit a structured result, use expired Dashboard tools, or delegate.";
        let mut args: Vec<String> = match profile.provider {
            Provider::Claude => {
                if !crate::history::has_transcript(&thread) {
                    return Err("The Claude worker transcript is unavailable.".into());
                }
                let mut cli = vec![
                    "claude",
                    "--resume",
                    &thread,
                    "--system-prompt-snapshot",
                    "off",
                    "--disallowedTools",
                    "Agent,Task",
                    "--append-system-prompt",
                    guide,
                ];
                if read_only {
                    cli.extend(["--permission-mode", "plan"]);
                }
                cli.into_iter().map(str::to_owned).collect()
            }
            Provider::Codex => vec![
                "codex".into(),
                "resume".into(),
                "--include-non-interactive".into(),
                thread,
                "--sandbox".into(),
                if read_only {
                    "read-only"
                } else {
                    "workspace-write"
                }
                .into(),
                "-c".into(),
                format!("developer_instructions={}", json!(guide)),
            ],
        };
        args.extend(profile.flags(true)?);
        Ok((cwd, args))
    }
}

pub fn launch(project: u64, path: &Path, id: &str) -> Result<(PathBuf, Vec<String>)> {
    let room = Room::open(&management::storage()?, project, None)?;
    if room.path != path {
        return Err("Worker belongs to a different project.".into());
    }
    let job = room.work(id)?;
    let (directory, mut args) = room.chat(id, &job)?;
    let profile: Profile = serde_json::from_str(field(&job, "profile")).map_err(error)?;
    args.extend(room.peer_arguments(profile.provider)?);
    Ok((directory, args))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_resume_worker_startup_events() {
        let id = Uuid::new_v4().to_string();
        let review = json!({"type":"thread.started","thread_id":Uuid::new_v4().to_string()});
        let log = format!(
            "Worker qa\n{}\nMain received a project result.\n{review}",
            json!({"type":"system","subtype":"init","session_id":id})
        );
        assert_eq!(from_log(&log, Provider::Claude), Some(id.clone()));
        assert_eq!(from_log(&log, Provider::Codex), None);
        assert_eq!(
            from_log(&review.to_string(), Provider::Codex).as_deref(),
            review["thread_id"].as_str()
        );
        assert!(from_log(
            r#"{"type":"thread.started","thread_id":"--last"}"#,
            Provider::Codex
        )
        .is_none());
    }
}
