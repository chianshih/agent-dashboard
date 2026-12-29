use super::*;
use crate::Provider;

pub(super) struct Authorization {
    pub id: String,
    pub scope: String,
    pub max_handoffs: u64,
    pub started: u64,
}

impl Authorization {
    pub fn from_row(row: &Value) -> Self {
        Self {
            id: field(row, "id").into(),
            scope: field(row, "scope").into(),
            max_handoffs: row["max_handoffs"].as_u64().unwrap_or_default(),
            started: row["started"].as_u64().unwrap_or_default(),
        }
    }

    pub fn remaining(&self) -> u64 {
        self.max_handoffs.saturating_sub(self.started)
    }
}

pub(super) fn normalized(parts: &[&str]) -> String {
    let parts: Vec<_> = parts
        .iter()
        .map(|part| {
            part.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        })
        .collect();
    json!(parts).to_string()
}

impl Room {
    pub(super) fn authorization(&self, input: &Value) -> Result<Authorization> {
        let auth = &input["user_authorization"];
        let quote = value(auth, "quote", 1024)
            .map_err(|_| "Delegate requires a direct user request or go-ahead from the current chat")?;
        let scope = value(auth, "scope", 2048)?;
        let turn = value(auth, "turn", 80)?;
        let identity = normalized(&[&quote, &scope]);
        let previous = self.db.query(
            "SELECT a.* FROM authorization_turn t JOIN chat_authorization a ON a.id=t.authorization WHERE t.turn=?",
            &[&turn],
        )?;
        if let Some(row) = previous.first() {
            if row["identity"] != identity {
                return Err("An authorization turn must reuse the same quote and scope".into());
            }
            return Ok(Authorization::from_row(row));
        }
        let similar = self.db.query(
            &format!(
                "SELECT a.* FROM chat_authorization a WHERE a.identity=? AND EXISTS (
                SELECT 1 FROM authorized_work aw JOIN work w ON w.id=aw.work
                WHERE aw.authorization=a.id AND (w.state IN {ACTIVE} OR w.state IN {INBOX})
            ) ORDER BY a.rowid DESC LIMIT 1"
            ),
            &[&identity],
        )?;
        let result = if let Some(row) = similar.first() {
            Authorization::from_row(row)
        } else {
            let limit = self.settings()?["chain_limit"]
                .as_u64()
                .ok_or("Missing chain limit")?;
            let id = Uuid::new_v4().to_string();
            self.db.change(
                "INSERT INTO chat_authorization(id,user_message,scope,identity,max_handoffs) VALUES(?,?,?,?,?)",
                &[&id, &quote, &scope, &identity, &limit.to_string()],
            )?;
            Authorization {
                id,
                scope,
                max_handoffs: limit,
                started: 0,
            }
        };
        self.db.change(
            "INSERT INTO authorization_turn(turn,authorization) VALUES(?,?)",
            &[&turn, &result.id],
        )?;
        Ok(result)
    }

    pub(super) fn work_authorization(&self, work: &str) -> Result<Option<Authorization>> {
        Ok(self.db.query(
            "SELECT a.* FROM authorized_work w JOIN chat_authorization a ON a.id=w.authorization WHERE w.work=?",
            &[work],
        )?.first().map(Authorization::from_row))
    }

    pub(super) fn debit(&self, auth: &Authorization) -> Result<()> {
        if self.db.change(
            "UPDATE chat_authorization SET started=started+1 WHERE id=? AND started<max_handoffs",
            &[&auth.id],
        )? != 1
        {
            return Err("The handoff limit for this user authorization has been reached".into());
        }
        Ok(())
    }

    pub(super) fn worker_profile(&self) -> Result<Profile> {
        let profile = self.db.one(
            "SELECT worker_override FROM room_automation WHERE id=1",
            &[],
        )?;
        let override_json = field(&profile, "worker_override");
        if !override_json.is_empty() {
            return serde_json::from_str(override_json).map_err(error);
        }
        match fs::read(self.root.join("worker-profile.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(error),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(self.worker_profile.clone()),
            Err(e) => Err(error(e)),
        }
    }

    pub(super) fn ui_automation(&self, args: &Value) -> Result<()> {
        let mode = value(args, "mode", 16)?;
        if !matches!(mode.as_str(), "off" | "chat" | "limited") {
            return Err("Unknown dispatch mode".into());
        }
        let limit = args["chain_limit"]
            .as_u64()
            .filter(|n| (1..=12).contains(n))
            .ok_or("Choose a handoff limit from 1 to 12")?;
        if mode == "limited" && field(&self.settings()?, "goal").is_empty() {
            return Err("No saved goal grant is available".into());
        }
        let worker = if args["worker_override"].is_null() {
            String::new()
        } else {
            let profile: Profile =
                serde_json::from_value(args["worker_override"].clone()).map_err(error)?;
            profile.flags(false)?;
            serde_json::to_string(&profile).map_err(error)?
        };
        self.db.change(
            "UPDATE room_automation SET mode=?,chain_limit=?,worker_override=? WHERE id=1",
            &[&mode, &limit.to_string(), &worker],
        )?;
        Ok(())
    }
}

pub(super) fn set_worker_default(root: &Path, profile: &Profile, initialize: bool) -> Result<()> {
    use std::io::Write;
    profile.flags(false)?;
    let path = root.join("worker-profile.json");
    let guard = File::create(root.join("worker-profile.lock")).map_err(error)?;
    guard.lock().map_err(error)?;
    if initialize && path.is_file() {
        return Ok(());
    }
    let temp = root.join("worker-profile.tmp");
    let mut file = File::create(&temp).map_err(error)?;
    file.write_all(&serde_json::to_vec(profile).map_err(error)?)
        .map_err(error)?;
    fs::rename(temp, path).map_err(error)
}

pub(super) fn main_restrictions(provider: Provider, resuming: bool) -> Vec<String> {
    match provider {
        Provider::Claude => {
            let mut args = vec![
                "--disallowedTools",
                "Bash,Edit,Write,MultiEdit,NotebookEdit,Agent,Task",
            ];
            if resuming {
                args.extend(["--system-prompt-snapshot", "off"]);
            }
            args.into_iter().map(str::to_owned).collect()
        }
        Provider::Codex => ["--sandbox", "read-only"]
            .into_iter()
            .map(str::to_owned)
            .collect(),
    }
}
