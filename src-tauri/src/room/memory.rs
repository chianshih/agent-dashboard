use super::*;
use std::{
    io::Write,
    os::unix::{
        fs::{OpenOptionsExt, PermissionsExt},
        io::AsRawFd,
    },
};

pub(super) fn migrate(db: &Db) -> Result<()> {
    db.exec(include_str!("schema.sql"))?;
    for (name, ty) in [
        ("supersedes", "INTEGER"),
        ("updated", "INTEGER NOT NULL DEFAULT 0"),
        ("verified_by", "TEXT NOT NULL DEFAULT ''"),
    ] {
        if db
            .query(
                "SELECT 1 FROM pragma_table_info('memory') WHERE name=?",
                &[name],
            )?
            .is_empty()
        {
            db.exec(&format!("ALTER TABLE memory ADD COLUMN {name} {ty}"))?;
        }
    }
    db.exec(
        "UPDATE memory SET updated=created WHERE updated=0;
 UPDATE memory SET verified_by='human' WHERE status='verified' AND verified_by='';
 PRAGMA user_version=6",
    )
}

pub(super) fn restore(db: &Db, root: &Path, source: Option<u64>) -> Result<()> {
    if db.change(
        "INSERT OR IGNORE INTO memory_meta VALUES('restored','1')",
        &[],
    )? == 0
    {
        return Ok(());
    }
    let Some(id) = source else { return Ok(()) };
    if !db.query("SELECT 1 FROM room LIMIT 1", &[])?.is_empty() {
        return Ok(());
    }
    let path = root.join(format!("rooms/{id}/project.sqlite3"));
    if !path.is_file() {
        return Err("Previous project memory database is missing".into());
    }
    db.query(
        "ATTACH DATABASE ? AS previous",
        &[path.to_str().ok_or("Invalid memory path")?],
    )?;
    let columns = if db
        .query(
            "SELECT 1 FROM pragma_table_info('memory','previous') WHERE name='verified_by'",
            &[],
        )?
        .is_empty()
    {
        "NULL,created,CASE WHEN status='verified' THEN 'human' ELSE '' END"
    } else {
        "supersedes,updated,verified_by"
    };
    db.exec(&format!("INSERT INTO main.memory(id,kind,title,body,evidence,status,author,run,created,supersedes,updated,verified_by)
 SELECT id,kind,title,body,evidence,status,author,run,created,{columns} FROM previous.memory"))
}

pub(super) fn secret(input: &str) -> bool {
    let text = input.to_ascii_lowercase().replace(" =", "=").replace("\": ", "=").replace(": ", "=");
    (text.contains("-----begin ") && text.contains("private key-----"))
        || [
            "sk-",
            "ghp_",
            "github_pat_",
            "akia",
            "xoxb-",
            "aiza",
            "bearer ",
            "token=",
            "password=",
            "api_key=",
            "secret=",
        ]
        .iter()
        .any(|k| {
            text.split(k).skip(1).any(|s| {
                s.trim_start_matches([' ', '\'', '"'])
                    .chars()
                    .take_while(|c| !c.is_whitespace() && !matches!(c, '\'' | '"' | ',' | ';'))
                    .count()
                    >= 12
            })
        })
}

impl Room {
    pub(super) fn memory_query(&self, args: &Value) -> Result<Value> {
        if !args["id"].is_null() {
            let id = args["id"]
                .as_u64()
                .filter(|n| *n > 0)
                .ok_or("Invalid memory ID")?;
            return self
                .db
                .one("SELECT * FROM memory WHERE id=?", &[&id.to_string()]);
        }
        value(args, "query", 160)?;
        Ok(json!(self.search_memory(args, false)?))
    }
    pub(super) fn memory_list(&self, args: &Value) -> Result<Value> {
        let warning = fs::read_to_string(self.data.join("memory-warning")).unwrap_or_default();
        Ok(json!({"entries":self.search_memory(args,true)?,"warning":warning}))
    }
    fn search_memory(&self, args: &Value, ui: bool) -> Result<Vec<Value>> {
        let q = optional(args, "query", 160)?;
        let mut params = vec![optional(args, "kind", 20)?, optional(args, "status", 20)?];
        let cols = if ui {
            "*"
        } else {
            "id,kind,title,substr(body,1,240) AS excerpt,status,author,run,created,updated,verified_by,supersedes"
        };
        let mut sql=format!("SELECT {cols} FROM memory WHERE (?1='' OR kind=?1) AND (status=?2 OR (?2='' AND status IN ('proposed','verified')))");
        for word in q.split_whitespace() {
            params.push(word.into());
            sql.push_str(" AND instr(lower(title||char(10)||body||char(10)||evidence),lower(?))>0");
        }
        let (limit, offset) = if ui {
            (31, args["offset"].as_u64().unwrap_or(0).min(10000000))
        } else {
            (args["limit"].as_u64().unwrap_or(5).clamp(1, 10), 0)
        };
        sql.push_str(&format!(" ORDER BY id DESC LIMIT {limit} OFFSET {offset}"));
        self.db
            .query(&sql, &params.iter().map(String::as_str).collect::<Vec<_>>())
    }
    pub(super) fn memory_write(&self, args: &Value, author: &str, run: &str) -> Result<Value> {
        let kind = value(args, "kind", 12)?;
        if !matches!(
            kind.as_str(),
            "finding" | "decision" | "progress" | "verification"
        ) {
            return Err("Invalid memory kind".into());
        }
        let title = value(args, "title", 120)?;
        let body = value(args, "body", 2048)?;
        let evidence = value(args, "evidence", 1024)?;
        if [&title, &body, &evidence].iter().any(|s| secret(s)) {
            return Err("Possible secret. Redact credentials before saving memory.".into());
        }
        let row=self.db.transaction(||{
    let mut target=String::new();
    if !args["supersedes"].is_null(){
      target=args["supersedes"].as_u64().ok_or("Invalid replacement ID")?.to_string();
      self.db.one("SELECT id FROM memory WHERE id=? AND kind=? AND status='verified'",&[&target,&kind]).map_err(|_|"Choose a verified memory of the same kind")?;
    }
    self.db.change("INSERT INTO memory(kind,title,body,evidence,status,author,run,updated,supersedes) VALUES(?,?,?,?,'proposed',?,?,unixepoch(),NULLIF(?,''))",&[&kind,&title,&body,&evidence,author,run,&target])?;
    self.db.one("SELECT * FROM memory WHERE id=?",&[&self.db.inserted_id().to_string()])
  })?;
        self.sync_memory();
        Ok(row)
    }
    fn verify_one(&self, id: &str, by: &str) -> Result<()> {
        let row = self
            .db
            .one(
                "SELECT supersedes FROM memory WHERE id=? AND status='proposed'",
                &[id],
            )
            .map_err(|_| "Memory is no longer proposed")?;
        if let Some(old) = row["supersedes"].as_i64() {
            if self.db.change("UPDATE memory SET status='superseded',updated=unixepoch() WHERE id=? AND status='verified'",&[&old.to_string()])?!=1 {
        return Err("The previous record was already replaced or retired".into());
     }
        }
        self.db.change(
            "UPDATE memory SET status='verified',verified_by=?,updated=unixepoch() WHERE id=?",
            &[by, id],
        )?;
        Ok(())
    }
    pub(super) fn verify_run(&self, id: &str) -> Result<()> {
        for row in self.db.query(
            "SELECT id FROM memory WHERE run=? AND status='proposed' ORDER BY id",
            &[id],
        )? {
            let key = row["id"].to_string();
            // A conflicting replacement stays proposed for a human to resolve.
            if let Err(e) = self.db.savepoint(|| self.verify_one(&key, "main-review")) {
                if !e.starts_with("The previous record") {
                    return Err(e);
                }
            }
        }
        Ok(())
    }
    pub(super) fn review_memory(&self, action: &str, input: &Value) -> Result<()> {
        let ids = input["ids"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_else(|| std::slice::from_ref(&input["id"]));
        if ids.is_empty() || ids.len() > 100 {
            return Err("Select 1–100 memories".into());
        }
        self.db.transaction(||{
     for row in ids{
       let id=row.as_u64().ok_or("Invalid memory ID")?.to_string();
       if action=="verify"{self.verify_one(&id,"human")?;continue}
       let sql=if action=="retire"{"UPDATE memory SET status='superseded',updated=unixepoch() WHERE id=? AND status IN ('verified','proposed')"}else{"UPDATE memory SET status='rejected',updated=unixepoch() WHERE id=? AND status='proposed'"};
       if self.db.change(sql,&[&id])?!=1{return Err("Memory changed. Refresh and try again.".into())}
     }
     Ok(())
   })?;
        self.sync_memory();
        Ok(())
    }
    pub(super) fn sync_memory(&self) {
        let file = self.data.join("memory-warning");
        match self.export_memory() {
            Ok(()) => {
                let _ = fs::remove_file(file);
            }
            Err(e) => {
                let _ = fs::write(file, format!("Markdown sync paused. {e}"));
            }
        }
    }
    pub(super) fn export_memory(&self) -> Result<()> {
        let registered = Store(self.root.clone()).room_project(self.id)?;
        if !registered.notes {
            return Ok(());
        }
        if registered.path != self.path || self.path.canonicalize().map_err(error)? != self.path {
            return Err("Project path changed".into());
        }
        let lock = File::create(self.data.join("memory-export.lock")).map_err(error)?;
        lock.lock().map_err(error)?;
        let dir = self.path.join(".agent-dashboard");
        if !dir.exists() {
            fs::DirBuilder::new()
                .mode(0o700)
                .create(&dir)
                .map_err(error)?;
        }
        let handle = File::options()
            .read(true)
            .custom_flags(0o600000)
            .open(&dir)
            .map_err(error)?;
        let dir = PathBuf::from(format!("/proc/self/fd/{}", handle.as_raw_fd()));
        for (name, kind) in [
            ("MEMORY", "finding"),
            ("DECISIONS", "decision"),
            ("STATUS", "progress"),
        ] {
            self.export_one(&dir, name, kind)?;
        }
        Ok(())
    }
    fn export_one(&self, dir: &Path, name: &str, kind: &str) -> Result<()> {
        const HEADER: &str = "<!-- Agent Dashboard SQLite export · read only -->";
        let file = dir.join(format!("{name}.md"));
        let old = match file.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Ok(m) if m.is_file() && m.len() <= 8 * 1024 * 1024 => {
                Some(fs::read_to_string(&file).map_err(error)?)
            }
            _ => {
                return Err(format!(
                    "Check {name}.md (regular UTF-8 file up to 8 MiB required)"
                ))
            }
        };
        if let Some(text) = old.as_ref().filter(|s| !s.starts_with(HEADER)) {
            let backup = dir.join(format!("{name}.md.legacy"));
            if !backup.exists() {
                let mut copy = File::options().write(true).create_new(true).mode(0o600)
                    .open(&backup).map_err(error)?;
                copy.write_all(text.as_bytes()).map_err(error)?;
                copy.sync_all().map_err(error)?;
            }
            if !backup.symlink_metadata().map_err(error)?.is_file()
                || fs::read_to_string(&backup).map_err(error)? != *text
            {
                return Err(format!(
                    "Existing {name}.md.legacy differs. Originals preserved."
                ));
            }
            self.db.transaction(||{
      if self.db.change("INSERT OR IGNORE INTO memory_meta VALUES(?,'imported')",&[name])?==0{return Ok(())}
      let mut entries:Vec<String>=vec![];
      for line in text.lines(){
        let line=line.trim();
        if line.is_empty()||line==format!("# {name}"){continue}
        if entries.is_empty()||line.starts_with("- ")||line.starts_with("## ")||line.as_bytes().get(4)==Some(&b'-')&&line.as_bytes()[..4].iter().all(u8::is_ascii_digit){entries.push(String::new());}
        let part=entries.last_mut().unwrap();
        if !part.is_empty(){part.push('\n')}
        part.push_str(line);
      }
      for body in entries{
        if secret(&body){return Err(format!("Possible secret in {name}.md. Original preserved."))}
        let title=body.lines().next().unwrap_or("").chars().take(100).collect::<String>();
        self.db.change("INSERT INTO memory(kind,title,body,evidence,status,author,run,updated) VALUES(?,?,?,?,'proposed','legacy-notes','legacy',unixepoch())",&[kind,&title,&body,&format!("{name}.md.legacy")])?;
      }
      Ok(())
     })?;
        }
        let mut output = format!("{HEADER}\n# {name}\n");
        for row in self.db.query("SELECT id,kind,title,body,status FROM memory WHERE (kind=?1 OR (?1='finding' AND kind='verification')) AND status IN ('verified','proposed') ORDER BY id",&[kind])?{
     if secret(field(&row,"title"))||secret(field(&row,"body")){continue}
     output.push_str(&format!("\n- #{} [{}] {}\n  {}\n",row["id"],field(&row,"status"),field(&row,"title"),field(&row,"body").replace('\n',"\n  ")));
   }
        if old.as_ref() == Some(&output) {
            return Ok(());
        }
        let tmp = dir.join(format!(".{}.tmp", Uuid::new_v4()));
        let mut out = File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)
            .map_err(error)?;
        let result = (|| {
            out.write_all(output.as_bytes()).map_err(error)?;
            out.set_permissions(fs::Permissions::from_mode(0o444))
                .map_err(error)?;
            out.sync_all().map_err(error)?;
            if fs::read_to_string(&file).ok() != old {
                return Err("File changed during export".into());
            }
            fs::rename(&tmp, file).map_err(error)
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
}
pub(crate) fn latest(root: &Path, id: u64) -> Option<String> {
    if !has_db(root,id){return None}
    let db = Db::open(&root.join(format!("rooms/{id}/project.sqlite3"))).ok()?;
    let row=db.one("SELECT substr(body,1,320) AS excerpt FROM memory WHERE status='verified' ORDER BY id DESC LIMIT 1",&[]).ok()?;
    Some(field(&row, "excerpt").into())
}
