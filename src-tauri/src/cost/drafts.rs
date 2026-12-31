// Commit-message requests use ephemeral CLIs, outside the transcript scanner.
use super::{Charge, Total};
use crate::{agents::Profile, management, Provider};
use serde_json::Value;
use std::{
    fs::{File, OpenOptions},
    io::{self, BufRead, BufReader, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};
use time::OffsetDateTime;

const FILE: &str = "commit-message-costs.jsonl";

// Standard API-equivalent USD per million tokens, checked 2026-12-31.
// https://developers.openai.com/api/docs/models/gpt-6-luna
fn luna(usage: &Value) -> Option<f64> {
    let input = usage["input_tokens"].as_u64()?;
    let cached = usage["cached_input_tokens"].as_u64().unwrap_or(0);
    let written = usage["cache_creation_input_tokens"].as_u64().unwrap_or(0);
    let regular = input.checked_sub(cached)?.checked_sub(written)?;
    // Reasoning tokens are already included in output_tokens.
    let output = usage["output_tokens"].as_u64()?;
    let long = input > 272_000;
    let rate = super::pricing::rate("gpt-6-luna")?;
    let inputs = regular as f64 * rate.input + cached as f64 * rate.read + written as f64 * rate.write;
    let outputs = output as f64 * rate.output;
    Some(
        if long {
            2. * inputs + 1.5 * outputs
        } else {
            inputs + outputs
        } / 1_000_000.,
    )
}

pub(crate) fn amount(profile: &Profile, event: &Value) -> Option<f64> {
    if let Some(usd) = event["total_cost_usd"].as_f64().filter(|n| *n >= 0.) {
        return Some(usd);
    }
    match profile.provider {
        Provider::Codex if profile.model == "gpt-6-luna" => luna(&event["usage"]),
        Provider::Claude => {
            let models = event["modelUsage"].as_object().filter(|m| !m.is_empty())?;
            models
                .values()
                .map(|m| m["costUSD"].as_f64().filter(|n| *n >= 0.))
                .sum()
        }
        _ => None,
    }
}

pub(crate) fn record(project: &Path, usd: Option<f64>) -> Result<(), String> {
    let path = management::storage()?.join(FILE);
    let row = Charge {
        at: OffsetDateTime::now_utc().unix_timestamp(),
        project: project.to_string_lossy().into_owned(),
        usd,
    };
    let mut line = serde_json::to_vec(&row).map_err(crate::error)?;
    line.push(b'\n');
    OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)
        .and_then(|mut f| f.write_all(&line))
        .map_err(crate::error)
}

pub(super) fn include(total: &mut Total, boundaries: &[i64]) -> Result<(), String> {
    let file = match File::open(management::storage()?.join(FILE)) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(crate::error(e)),
    };
    collect(BufReader::new(file), total, boundaries).map_err(crate::error)
}

fn collect(reader: impl BufRead, total: &mut Total, boundaries: &[i64]) -> io::Result<()> {
    for line in reader.lines() {
        let Ok(charge) = serde_json::from_str::<Charge>(&line?) else {
            continue;
        };
        if (boundaries[0]..boundaries[boundaries.len() - 1]).contains(&charge.at) {
            total.drafts += 1;
            total.draft_usd += charge.usd.unwrap_or_default();
            total.add(charge, boundaries);
        }
    }
    Ok(())
}

#[test]
fn counts_only_drafts_in_local_period_and_keeps_unpriced_visible() {
    let records = concat!(
        "{\"at\":9,\"project\":\"a\",\"usd\":1}\n",
        "{\"at\":10,\"project\":\"a\",\"usd\":0.0001}\n",
        "{\"at\":20,\"project\":\"a\",\"usd\":0.0002}\n",
        "{\"at\":21,\"project\":\"b\",\"usd\":null}\n",
        "{\"at\":30,\"project\":\"a\",\"usd\":1}\n"
    );
    let dates = [10, 20, 30];
    let mut total = super::summarize(Default::default(), &dates);
    collect(records.as_bytes(), &mut total, &dates).unwrap();
    assert_eq!(total.days, [0.0001, 0.0002]);
    assert_eq!(total.projects["a"], total.draft_usd);
    assert_eq!((total.drafts, total.priced, total.skipped), (3, 2, 1));
    assert!((total.usd - 0.0003).abs() < 1e-10);
}

#[test]
fn cached_input_and_reasoning_are_not_charged_twice() {
    let usage = serde_json::json!({"input_tokens":1000,"cached_input_tokens":500,
        "output_tokens":100,"reasoning_output_tokens":40});
    assert!((luna(&usage).unwrap() - 0.000105).abs() < 1e-12);
}
