pub(crate) mod drafts;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader},
    path::Path,
    time::UNIX_EPOCH,
};
use time::{format_description::well_known::Rfc3339, OffsetDateTime};

#[derive(Deserialize)]
struct Record {
    timestamp: String,
    #[serde(default)]
    cwd: String,
    #[serde(rename = "type")]
    kind: String,
    message: Message,
}
#[derive(Deserialize)]
struct Message {
    id: String,
    model: String,
    usage: Tokens,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Tokens {
    input_tokens: u64,
    output_tokens: u64,
    cache_read_input_tokens: u64,
    cache_creation_input_tokens: u64,
    cache_creation: Option<Creation>,
    speed: Option<String>,
}
#[derive(Deserialize)]
struct Creation {
    ephemeral_1h_input_tokens: u64,
}

// Standard inference rates, USD per million tokens, 2026-12-24.
// https://platform.claude.com/docs/en/about-claude/pricing
fn estimate(model: &str, t: &Tokens) -> Option<f64> {
    if t.speed.as_deref().is_some_and(|speed| speed != "standard") {
        return None;
    }
    let model = model.strip_prefix("claude-")?;
    let model = match model.rsplit_once('-') {
        Some((name, date)) if date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => model,
    };
    let (input, read) = match model {
        "opus-5-6" | "opus-5-5" => (4., 0.2),
        "opus-5" | "opus-4-8" | "opus-4-7" | "opus-4-6" | "opus-4-5" => (5., 0.5),
        "opus-4-1" | "opus-4" => (15., 1.5),
        "sonnet-5-6" | "sonnet-5-5" => (2., 0.1),
        "sonnet-5" => (2., 0.2),
        "sonnet-4-6" | "sonnet-4-5" | "sonnet-4" => (3., 0.3),
        "haiku-4-5" => (1., 0.1),
        "haiku-5-5"
            if t.input_tokens + t.cache_creation_input_tokens + t.cache_read_input_tokens
                <= 100000 =>
        {
            (0.1, 0.01)
        }
        _ => return None,
    };
    let hour = t
        .cache_creation
        .as_ref()
        .map_or(0, |c| c.ephemeral_1h_input_tokens);
    let short = t.cache_creation_input_tokens.saturating_sub(hour);
    Some(
        (input
            * (t.input_tokens as f64
                + 5. * t.output_tokens as f64
                + 1.25 * short as f64
                + 2. * hour as f64)
            + read * t.cache_read_input_tokens as f64)
            / 1_000_000.,
    )
}

#[derive(Default, Serialize)]
pub struct Total {
    drafts: usize,
    draft_usd: f64,
    usd: f64,
    priced: usize,
    skipped: usize,
    days: Vec<f64>,
    projects: HashMap<String, f64>,
}

#[derive(Serialize, Deserialize)]
struct Charge {
    at: i64,
    usd: Option<f64>,
    project: String,
}

fn collect(
    reader: impl BufRead,
    start: i64,
    end: i64,
    records: &mut HashMap<String, Charge>,
) -> std::io::Result<()> {
    for line in reader.lines() {
        let line = line?;
        let Ok(row) = serde_json::from_str::<Record>(&line) else {
            continue;
        };
        if row.kind != "assistant" || row.message.model.starts_with('<') {
            continue;
        }
        let Ok(time) = OffsetDateTime::parse(&row.timestamp, &Rfc3339) else {
            continue;
        };
        if !(start..end).contains(&time.unix_timestamp()) {
            continue;
        }
        let amount = estimate(&row.message.model, &row.message.usage);
        // One assistant message can have multiple content blocks and copied transcripts.
        let charge = records.entry(row.message.id).or_insert_with(|| Charge {
            at: time.unix_timestamp(),
            usd: amount,
            project: if row.cwd.is_empty() {
                "Unknown project".into()
            } else {
                row.cwd
            },
        });
        if amount > charge.usd {
            charge.usd = amount
        }
    }
    Ok(())
}

fn visit(
    root: &Path,
    start: i64,
    end: i64,
    records: &mut HashMap<String, Charge>,
) -> std::io::Result<()> {
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            visit(&entry.path(), start, end, records)?
        } else if kind.is_file() && entry.path().extension().is_some_and(|v| v == "jsonl") {
            let modified = entry
                .metadata()?
                .modified()?
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default();
            if (modified.as_secs() as i64) < start {
                continue;
            }
            collect(
                BufReader::new(fs::File::open(entry.path())?),
                start,
                end,
                records,
            )?;
        }
    }
    Ok(())
}

impl Total {
    fn add(&mut self, charge: Charge, boundaries: &[i64]) {
        if let Some(usd) = charge.usd {
            self.usd += usd;
            self.priced += 1;
            let slot = boundaries.partition_point(|v| *v <= charge.at) - 1;
            self.days[slot] += usd;
            *self.projects.entry(charge.project).or_default() += usd;
        } else {
            self.skipped += 1;
        }
    }
}

fn summarize(records: HashMap<String, Charge>, boundaries: &[i64]) -> Total {
    let mut total = Total {
        days: vec![0.; boundaries.len() - 1],
        ..Default::default()
    };
    for charge in records.into_values() {
        total.add(charge, boundaries);
    }
    total
}

#[tauri::command]
pub async fn daily_cost(boundaries: Vec<i64>) -> Result<Total, String> {
    if !(2..=32).contains(&boundaries.len()) || boundaries.windows(2).any(|b| b[0] >= b[1]) {
        return Err("Invalid reporting period".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let root = super::history::projects_root();
        let mut records = HashMap::new();
        if root.is_dir() {
            visit(
                &root,
                boundaries[0],
                boundaries[boundaries.len() - 1],
                &mut records,
            )
            .map_err(super::error)?
        }
        let mut total = summarize(records, &boundaries);
        drafts::include(&mut total, &boundaries)?;
        Ok(total)
    })
    .await
    .map_err(super::error)?
}

#[test]
fn groups_by_day_and_project() {
    let records = HashMap::from([
        (
            "a".into(),
            Charge {
                at: 1,
                usd: Some(2.),
                project: "one".into(),
            },
        ),
        (
            "b".into(),
            Charge {
                at: 10,
                usd: Some(3.),
                project: "one".into(),
            },
        ),
        (
            "c".into(),
            Charge {
                at: 11,
                usd: Some(1.),
                project: "two".into(),
            },
        ),
        (
            "d".into(),
            Charge {
                at: 11,
                usd: None,
                project: "two".into(),
            },
        ),
    ]);
    let total = summarize(records, &[0, 10, 20]);
    assert_eq!(total.days, [2., 4.]);
    assert_eq!(total.projects["one"], 5.);
    assert_eq!(total.skipped, 1);
    assert_eq!(total.usd, 6.);
}

#[test]
fn local_day_and_repeated_blocks() {
    let mut records = HashMap::new();
    for (time, id) in [
        ("15:59:59", "before"),
        ("16:00:00", "first"),
        ("16:00:01", "first"),
        ("16:00:02", "next"),
    ] {
        let line = serde_json::json!({"type":"assistant","timestamp":format!("2026-12-23T{time}Z"),"message":{"id":id,"model":"claude-opus-5-6","usage":{"input_tokens":100,"output_tokens":20,"cache_read_input_tokens":500,"cache_creation_input_tokens":100,"cache_creation":{"ephemeral_1h_input_tokens":50}}}});
        let start = OffsetDateTime::parse("2026-12-24T00:00:00+08:00", &Rfc3339)
            .unwrap()
            .unix_timestamp();
        collect(line.to_string().as_bytes(), start, start + 2, &mut records).unwrap();
    }
    assert_eq!(records.len(), 1);
    assert!((records["first"].usd.unwrap() - 0.00155).abs() < 1e-10);
    assert_eq!(estimate("claude-unknown", &Tokens::default()), None);
}
