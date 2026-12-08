//! The synthetic round-trip project, for checking the export files in other programs (the round-trip test and the
//! `round_trip_files` example). It is built from `tests/fixtures/roundtrip.csv` with a recipe of awkward cases: an
//! identifier with leading zeros, a confirmed date, a declared missing code and range, 99 codes with value labels, a
//! reversed item, a scale score, a text missing code, text in several scripts, numbers that need every digit, a
//! computed variable with repeating decimals and a split multiple-response question.

use crate::Api;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/roundtrip.csv")
}

fn call(api: &mut Api, cmd: &str, args: Value) -> Result<Value, String> {
    api.call(cmd, args).map_err(|e| format!("{} failed: {}", cmd, e.message))
}

fn id(state: &Value, name: &str) -> String {
    state["variables"].as_array().unwrap().iter().find(|v| v["name"] == name).map(|v| v["id"].as_str().unwrap().to_string()).unwrap_or_default()
}

/// Makes the project in `dir/study` and returns the open project.
pub fn build(dir: &Path) -> Result<Api, String> {
    let mut api = Api::new();
    let col = |name: &str, t: &str| json!({ "name": name, "varType": t });
    let s = call(
        &mut api,
        "project.create",
        json!({ "folder": dir.join("study"), "name": "Round trip", "path": fixture(), "columns": [
            { "name": "id", "varType": "text", "role": "identifier", "level": "nominal" },
            { "name": "visit", "varType": "date", "dateFormat": "YYYY-MM-DD" },
            col("age", "numeric"), col("income", "numeric"), col("q1", "numeric"), col("q2", "numeric"), col("q3", "numeric"),
            col("city", "text"), col("note", "text"), col("exact", "numeric"), col("channels", "text"),
        ] }),
    )?;
    let q: Vec<String> = ["q1", "q2", "q3"].iter().map(|n| id(&s, n)).collect();
    let steps = [
        json!({ "type": "setMissing", "vars": [id(&s, "income")], "codes": [{ "value": 999, "meaning": "Refused" }], "range": [900, 998] }),
        json!({ "type": "setMissing", "vars": q, "codes": [{ "value": 99, "meaning": "Prefer not to answer" }] }),
        json!({ "type": "setValueLabels", "vars": q, "labels": [
            { "value": 1, "label": "Strongly disagree" }, { "value": 2, "label": "Disagree" }, { "value": 3, "label": "Neither agree nor disagree" },
            { "value": 4, "label": "Agree" }, { "value": 5, "label": "Strongly agree" }, { "value": 99, "label": "Prefer not to answer" } ] }),
        json!({ "type": "reverseCode", "vars": [id(&s, "q2")], "min": 1, "max": 5 }),
        json!({ "type": "scaleScore", "name": "qmean", "label": "Mean of q1 to q3", "items": q, "method": "mean", "minAnswered": 2 }),
        json!({ "type": "setMissing", "vars": [id(&s, "city")], "codes": [{ "value": "n/a", "meaning": "Not applicable" }] }),
        json!({ "type": "relabel", "var": id(&s, "age"), "label": "Age in years" }),
        json!({ "type": "setLevel", "vars": q, "level": "ordinal" }),
        json!({ "type": "compute", "name": "age_third", "label": "Age divided by three", "formula": "age / 3" }),
        json!({ "type": "splitMultiple", "var": id(&s, "channels"), "separator": ";", "prefix": "ch_", "options": ["email", "phone", "post", "text"] }),
    ];
    for step in steps {
        call(&mut api, "step.apply", json!({ "step": step }))?;
    }
    Ok(api)
}

/// Builds the project and writes every export format into `dir/out`, which it returns.
pub fn write_all(dir: &Path) -> Result<PathBuf, String> {
    let mut api = build(dir)?;
    let out = dir.join("out");
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    call(&mut api, "export.csv", json!({ "path": out.join("clean.csv") }))?;
    for (cmd, file) in [("export.spss", "clean.sav"), ("export.stata", "clean.dta"), ("export.xlsx", "clean.xlsx"), ("export.rds", "clean.rds")] {
        call(&mut api, cmd, json!({ "path": out.join(file), "confirm": true }))?;
    }
    // The other formats wrote their own copies of the CSV's dictionary file; write it last so it is the CSV's.
    call(&mut api, "export.csv", json!({ "path": out.join("clean.csv") }))?;
    call(&mut api, "export.dictionary", json!({ "path": out.join("dictionary.csv"), "format": "csv" }))?;
    call(&mut api, "export.r", json!({ "path": out.join("recipe.R") }))?;
    std::fs::copy(fixture(), out.join("roundtrip.csv")).map_err(|e| e.to_string())?;
    Ok(out)
}
