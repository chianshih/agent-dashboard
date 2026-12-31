use serde::Deserialize;
use std::{collections::HashMap, sync::LazyLock};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Rate {
    pub input: f64,
    pub read: f64,
    pub write: f64,
    pub hour: f64,
    pub output: f64,
    pub max_input: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Table {
    updated: String,
    models: HashMap<String, Rate>,
}
fn parse(text: &str) -> Result<Table, String> {
    let table: Table = serde_json::from_str(text).map_err(crate::error)?;
    if table.updated.trim().is_empty()
        || table.models.iter().any(|(name, r)| {
            name.is_empty()
                || [r.input, r.read, r.write, r.hour, r.output]
                    .iter()
                    .any(|v| !v.is_finite() || *v < 0.)
        })
    {
        return Err("Invalid pricing date, model or rate".into());
    }
    Ok(table)
}

static TABLE: LazyLock<Result<Table, String>> = LazyLock::new(|| {
    let mut table = parse(include_str!("pricing.json"))?;
    if !cfg!(test) {
        let path = crate::management::storage()?.join("pricing.json");
        match std::fs::read_to_string(path) {
            Ok(text) => table.models.extend(parse(&text)?.models),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(crate::error(e)),
        }
    }
    Ok(table)
});

pub(super) fn rate(model: &str) -> Option<&'static Rate> {
    TABLE.as_ref().ok()?.models.get(model)
}
pub(super) fn validate() -> Result<(), String> {
    TABLE
        .as_ref()
        .map(|_| ())
        .map_err(|e| format!("Check pricing.json and restart. {e}"))
}

#[test]
fn validate_rates() {
    assert_eq!(rate("claude-opus-5-6").unwrap().input, 4.);
    assert!(rate("claude-unknown").is_none());
    assert!(parse(&include_str!("pricing.json").replace("\"input\": 4", "\"input\": -4")).is_err());
}
