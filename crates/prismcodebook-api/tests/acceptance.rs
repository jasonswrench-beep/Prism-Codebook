//! The acceptance tests of the specification, run through the same command layer the window uses, on the synthetic
//! survey in tests/fixtures (made by tools/make_fixtures.py).

use prismcodebook_api::Api;
use serde_json::{json, Value};
use std::path::Path;

fn fixture(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures").join(name).display().to_string()
}

fn call(api: &mut Api, cmd: &str, args: Value) -> Value {
    api.call(cmd, args).unwrap_or_else(|e| panic!("{} failed: {}", cmd, e.message))
}

fn var_id(state: &Value, name: &str) -> String {
    state["variables"].as_array().unwrap().iter().find(|v| v["name"] == name).unwrap_or_else(|| panic!("no variable {}", name))["id"].as_str().unwrap().to_string()
}

fn ids(state: &Value, names: &[&str]) -> Vec<String> {
    names.iter().map(|n| var_id(state, n)).collect()
}

const TRUST: [&str; 5] = ["trust_1", "trust_2", "trust_3", "trust_4", "trust_5"];
const SAT: [&str; 4] = ["sat_1", "sat_2", "sat_3", "sat_4"];

/// The core scenario: import wave 1, declare 99 missing, reverse code three items, build two scale scores, flag
/// speeders.
fn build_wave1(dir: &Path) -> (Api, Value) {
    let mut api = Api::new();
    let folder = dir.join("study");
    let s = call(&mut api, "project.create", json!({ "folder": folder, "name": "Synthetic study", "path": fixture("wave1.csv") }));
    let items: Vec<String> = ids(&s, &[&TRUST[..], &SAT[..]].concat());
    call(&mut api, "step.apply", json!({ "step": { "type": "setMissing", "vars": items, "codes": [{ "value": 99, "meaning": "Prefer not to answer" }] } }));
    call(&mut api, "step.apply", json!({ "step": { "type": "setValueLabels", "vars": items, "labels": [
        { "value": 1, "label": "Strongly disagree" }, { "value": 2, "label": "Disagree" }, { "value": 3, "label": "Neither" },
        { "value": 4, "label": "Agree" }, { "value": 5, "label": "Strongly agree" }, { "value": 99, "label": "Prefer not to answer" } ] } }));
    call(&mut api, "step.apply", json!({ "step": { "type": "reverseCode", "vars": ids(&s, &["trust_2", "trust_4", "sat_3"]), "min": 1, "max": 5 }, "note": "Negatively worded items" }));
    call(&mut api, "step.apply", json!({ "step": { "type": "scaleScore", "name": "trust", "label": "Trust (mean)", "items": ids(&s, &TRUST), "method": "mean", "minAnswered": 4 } }));
    call(&mut api, "step.apply", json!({ "step": { "type": "scaleScore", "name": "satisfaction", "label": "Satisfaction (mean)", "items": ids(&s, &SAT), "method": "mean", "minAnswered": 3 } }));
    let out = call(&mut api, "step.apply", json!({ "step": { "type": "flag", "name": "speeder", "label": "Finished in under two minutes", "rule": "duration_sec < 120" } }));
    (api, out["state"].clone())
}

fn read_csv(path: &Path) -> Vec<Vec<String>> {
    let t = std::fs::read_to_string(path).unwrap();
    prismcodebook_io::csv::parse(&t, ',').into_iter().filter(|r| !(r.len() == 1 && r[0].is_empty())).collect()
}

fn column(rows: &[Vec<String>], name: &str) -> Vec<String> {
    let k = rows[0].iter().position(|h| h == name).unwrap_or_else(|| panic!("no column {}", name));
    rows[1..].iter().map(|r| r[k].clone()).collect()
}

#[test]
fn acceptance_respondent_0017_reverse_code_missing_dictionary_and_byte_identical_replay() {
    let dir = tempfile::tempdir().unwrap();
    let (mut api, state) = build_wave1(dir.path());
    // 0017 stays text through import.
    let id = state["variables"].as_array().unwrap().iter().find(|v| v["name"] == "RespondentID").unwrap();
    assert_eq!(id["type"], "text");
    assert_eq!(id["role"], "identifier");

    let out = dir.path().join("run1").join("clean.csv");
    call(&mut api, "export.csv", json!({ "path": out }));
    let rows = read_csv(&out);
    let rid = column(&rows, "RespondentID");
    let k = rid.iter().position(|x| x == "0017").expect("0017 keeps its leading zeros in the CSV");
    // Reverse coding: 0017 answered trust_2 = 1 and trust_4 = 2.
    assert_eq!(column(&rows, "trust_2")[k], "5");
    assert_eq!(column(&rows, "trust_4")[k], "4");
    // 99 stays in the data and is left out of the score: (4 + 5 + 4 + 4) / 4 answered items, with 4 the minimum.
    assert_eq!(column(&rows, "trust_5")[k], "99");
    assert_eq!(column(&rows, "trust")[k], "4.25");
    // Every 1 to 5 answer of a reversed item was mapped x -> 6 - x; 99 and blanks untouched.
    let src = read_csv(Path::new(&fixture("wave1.csv")));
    for name in ["trust_2", "trust_4", "sat_3"] {
        for (a, b) in column(&src, name).iter().zip(column(&rows, name).iter()) {
            match a.as_str() {
                "" | "99" => assert_eq!(a, b),
                v => assert_eq!(b, &(6 - v.parse::<i32>().unwrap()).to_string()),
            }
        }
    }

    // The dictionary explains all three choices in plain language.
    let dict = dir.path().join("run1").join("clean.dictionary.json");
    let d: Value = serde_json::from_str(&std::fs::read_to_string(&dict).unwrap()).unwrap();
    let explain = |name: &str| -> String {
        d["variables"].as_array().unwrap().iter().find(|v| v["name"] == name).unwrap()["explanation"].as_array().unwrap().iter().map(|e| e.as_str().unwrap().to_string()).collect::<Vec<_>>().join(" ")
    };
    let e = explain("RespondentID");
    assert!(e.contains("Imported as text") && e.contains("0017") && e.contains("leading zeros"), "{}", e);
    let e = explain("trust_2");
    assert!(e.contains("99 (Prefer not to answer) is declared a missing response code") && e.contains("left out of calculations"), "{}", e);
    assert!(e.contains("Reverse coded on the 1 to 5 scale: 1 became 5, 2 became 4, 3 stayed 3, 4 became 2, 5 became 1"), "{}", e);
    let e = explain("trust");
    assert!(e.contains("Mean of trust_1, trust_2, trust_3, trust_4, and trust_5, computed when at least 4 of the 5 items have a valid answer") && e.contains("99 (Prefer not to answer)") && e.contains("do not count as answers"), "{}", e);

    // The same source and recipe give the same CSV, byte for byte: after reopening the project...
    let first = std::fs::read(&out).unwrap();
    let mut again = Api::new();
    call(&mut again, "project.open", json!({ "folder": dir.path().join("study") }));
    let out2 = dir.path().join("run2").join("clean.csv");
    call(&mut again, "export.csv", json!({ "path": out2 }));
    assert_eq!(first, std::fs::read(&out2).unwrap());
    // ...and when the recipe is replayed on the same source in a new project.
    let recipe = dir.path().join("recipe.json");
    call(&mut again, "recipe.export", json!({ "path": recipe }));
    let mut fresh = Api::new();
    let r = call(&mut fresh, "replay.start", json!({ "path": fixture("wave1.csv"), "recipePath": recipe }));
    assert_eq!(r["complete"], true, "{}", r);
    call(&mut fresh, "replay.accept", json!({ "folder": dir.path().join("replayed") }));
    let out3 = dir.path().join("run3").join("clean.csv");
    call(&mut fresh, "export.csv", json!({ "path": out3 }));
    assert_eq!(first, std::fs::read(&out3).unwrap());
    // Canonical form: no byte order mark, line feeds only.
    assert!(!first.starts_with(&[0xEF, 0xBB, 0xBF]));
    assert!(!first.contains(&b'\r'));
    assert!(first.ends_with(b"\n"));
}

#[test]
fn acceptance_changed_response_scale_stops_reverse_coding() {
    let dir = tempfile::tempdir().unwrap();
    let (mut api, state) = build_wave1(dir.path());
    let r = call(&mut api, "replay.start", json!({ "path": fixture("wave2_scale7.csv") }));
    assert_eq!(r["complete"], false);
    let reverse = state["recipe"]["steps"].as_array().unwrap().iter().find(|s| s["title"] == "Reverse code").unwrap()["id"].clone();
    assert_eq!(r["stoppedAt"], reverse);
    let log = r["run"]["steps"].as_array().unwrap().iter().find(|s| s["step"] == reverse).unwrap();
    assert_eq!(log["result"], "stopped");
    let diff = &log["diffs"][0];
    assert_eq!(diff["what"], "response scale changed");
    assert_eq!(diff["var"], var_id(&state, "trust_2"));
    assert!(diff["found"].as_str().unwrap().contains("7"), "{}", diff);
    // Earlier steps were reproduced; later ones were not run.
    let results: Vec<&str> = r["run"]["steps"].as_array().unwrap().iter().map(|s| s["result"].as_str().unwrap()).collect();
    assert_eq!(results, vec!["reproduced", "reproduced", "stopped", "notRun", "notRun", "notRun"]);
    // Accepting is refused until the user decides.
    assert!(api.call("replay.accept", json!({})).is_err());
    // Skipping the step is a decision, recorded in a new recipe version.
    let r = call(&mut api, "replay.decide", json!({ "decisions": { "skips": [{ "step": reverse, "reason": "trust_2 was asked on a 1 to 7 scale in wave 2" }] } }));
    assert_eq!(r["complete"], true);
    let s = call(&mut api, "replay.accept", json!({}));
    assert_eq!(s["recipe"]["version"], state["recipe"]["version"].as_u64().unwrap() + 1);
    let last = s["recipe"]["history"].as_array().unwrap().last().unwrap()["summary"].as_str().unwrap().to_string();
    assert!(last.contains("skipped") && last.contains("1 to 7"), "{}", last);
    let replays: Vec<_> = std::fs::read_dir(dir.path().join("study").join("replays")).unwrap().collect();
    assert_eq!(replays.len(), 2, "a Markdown and a JSON replay report");
}

/// Reverses a column of the source file by hand: valid values become `sum - x`, 99 and blanks stay.
fn reversed_by_hand(src: &[Vec<String>], name: &str, sum: f64) -> Vec<String> {
    column(src, name)
        .iter()
        .map(|v| match v.parse::<f64>() {
            Ok(x) if x != 99.0 => format!("{}", sum - x),
            _ => v.clone(),
        })
        .collect()
}

/// The fault in the course's memo of 2026-12-10: when a new wave changes the scale of one item of a Reverse code
/// step, updating the step must move only that item to the new scale. The others keep theirs.
#[test]
fn updating_a_reverse_code_step_moves_only_the_item_whose_scale_changed() {
    let dir = tempfile::tempdir().unwrap();
    let (mut api, state) = build_wave1(dir.path());
    let steps = state["recipe"]["steps"].as_array().unwrap();
    let reverse = steps.iter().find(|s| s["title"] == "Reverse code").unwrap();
    let id = reverse["id"].as_str().unwrap().to_string();
    let r = call(&mut api, "replay.start", json!({ "path": fixture("wave2_scale7.csv") }));
    assert_eq!(r["stoppedAt"], id);
    // What the window sends: the step as it was, with trust_2 alone on the new scale.
    let mut kind = reverse["step"].clone();
    kind["scales"] = json!([{ "var": var_id(&state, "trust_2"), "min": 1, "max": 7 }]);
    let r = call(&mut api, "replay.decide", json!({ "decisions": { "updates": [{ "step": id, "kind": kind }] } }));
    assert_eq!(r["complete"], true, "{}", r);
    let log = r["run"]["steps"].as_array().unwrap().iter().find(|s| s["step"] == id).unwrap();
    let summary = log["outcome"]["summary"].as_str().unwrap();
    assert!(summary.contains("trust_2 on the 1 to 7 scale") && summary.contains("trust_4 and sat_3 on the 1 to 5 scale"), "{}", summary);
    assert!(log["outcome"]["warnings"].as_array().unwrap().is_empty(), "{}", log);
    let s = call(&mut api, "replay.accept", json!({}));
    let out = dir.path().join("wave2-clean.csv");
    call(&mut api, "export.csv", json!({ "path": out }));
    let clean = read_csv(&out);
    let src = read_csv(Path::new(&fixture("wave2_scale7.csv")));
    assert_eq!(column(&clean, "trust_2"), reversed_by_hand(&src, "trust_2", 8.0));
    assert_eq!(column(&clean, "trust_4"), reversed_by_hand(&src, "trust_4", 6.0));
    assert_eq!(column(&clean, "sat_3"), reversed_by_hand(&src, "sat_3", 6.0));
    for name in ["trust_4", "sat_3"] {
        assert!(column(&clean, name).iter().all(|v| ["", "1", "2", "3", "4", "5", "99"].contains(&v.as_str())), "{} left its 1 to 5 scale", name);
    }
    // The recipe says which item is on which scale, and the next wave checks each item against its own scale.
    let last = s["recipe"]["history"].as_array().unwrap().last().unwrap()["summary"].as_str().unwrap().to_string();
    assert!(last.contains("`trust_2` on 1 to 7") && last.contains("`trust_4` and `sat_3` on 1 to 5"), "{}", last);
    // The R script reverses each item on its own scale too.
    let script = dir.path().join("recipe.R");
    call(&mut api, "export.r", json!({ "path": script }));
    let rs = std::fs::read_to_string(&script).unwrap();
    r_balanced(&rs).unwrap();
    assert!(rs.contains("x[ok] <- 8 - x[ok]") && rs.contains("x[ok] <- 6 - x[ok]"), "{}", rs);
    compare_with_r(&mut api, dir.path(), &fixture("wave2_scale7.csv"), &script);
    let r = call(&mut api, "replay.start", json!({ "path": fixture("wave1.csv") }));
    assert_eq!(r["complete"], true, "wave 1 fits every item's scale: {}", r);
    call(&mut api, "replay.cancel", json!({}));
}

/// When every item of the step moved to the new scale, all of them are reversed on it, and an item whose values
/// still fit its old scale is named in a warning, since that is the sign of a step updated too widely.
#[test]
fn updating_every_item_of_a_reverse_code_step_reverses_all_on_the_new_scale_and_warns() {
    let dir = tempfile::tempdir().unwrap();
    let (mut api, state) = build_wave1(dir.path());
    let reverse = state["recipe"]["steps"].as_array().unwrap().iter().find(|s| s["title"] == "Reverse code").unwrap().clone();
    let id = reverse["id"].as_str().unwrap().to_string();
    call(&mut api, "replay.start", json!({ "path": fixture("wave2_scale7.csv") }));
    let mut kind = reverse["step"].clone();
    kind["max"] = json!(7);
    let r = call(&mut api, "replay.decide", json!({ "decisions": { "updates": [{ "step": id, "kind": kind }] } }));
    assert_eq!(r["complete"], true);
    let log = r["run"]["steps"].as_array().unwrap().iter().find(|s| s["step"] == id).unwrap();
    let warnings: Vec<&str> = log["outcome"]["warnings"].as_array().unwrap().iter().map(|w| w.as_str().unwrap()).collect();
    assert_eq!(warnings.len(), 1, "{:?}", warnings);
    assert!(warnings[0].contains("trust_4") && warnings[0].contains("sat_3") && !warnings[0].contains("trust_2") && warnings[0].contains("1 to 5"), "{}", warnings[0]);
    call(&mut api, "replay.accept", json!({}));
    let out = dir.path().join("wave2-clean.csv");
    call(&mut api, "export.csv", json!({ "path": out }));
    let clean = read_csv(&out);
    let src = read_csv(Path::new(&fixture("wave2_scale7.csv")));
    for name in ["trust_2", "trust_4", "sat_3"] {
        assert_eq!(column(&clean, name), reversed_by_hand(&src, name, 8.0), "{}", name);
    }
}

#[test]
fn rename_in_a_new_wave_is_resolved_through_a_mapping() {
    let dir = tempfile::tempdir().unwrap();
    let (mut api, state) = build_wave1(dir.path());
    let t4 = var_id(&state, "trust_4");
    let r = call(&mut api, "replay.start", json!({ "path": fixture("wave2_renamed.csv") }));
    assert_eq!(r["complete"], false);
    let un = &r["run"]["import"]["unmatched"][0];
    assert_eq!(un["id"], t4);
    assert_eq!(un["candidates"][0], "trust4");
    assert_eq!(r["run"]["import"]["newColumns"][0], "trust4");
    let r = call(&mut api, "replay.decide", json!({ "decisions": { "mappings": [{ "id": t4, "column": "trust4" }] } }));
    assert_eq!(r["complete"], true, "{}", r["run"]);
    let s = call(&mut api, "replay.accept", json!({}));
    let v = s["recipe"]["version"].as_u64().unwrap();
    assert_eq!(v, state["recipe"]["version"].as_u64().unwrap() + 1);
    let col = s["recipe"]["import"]["columns"].as_array().unwrap().iter().find(|c| c["id"] == t4).unwrap().clone();
    assert_eq!(col["aliases"], json!(["trust4"]));
    let last = s["recipe"]["history"].as_array().unwrap().last().unwrap()["summary"].as_str().unwrap().to_string();
    assert!(last.contains("column `trust4` mapped to variable `trust_4`"), "{}", last);
    // The variable keeps its ID and name, and the stored recipe version file exists.
    assert_eq!(var_id(&s, "trust_4"), t4);
    assert!(dir.path().join("study").join("recipe-versions").join(format!("recipe-v{:04}.json", v)).exists());
    assert_eq!(s["sources"].as_array().unwrap().len(), 2);
    // A later wave with the same new name now matches without asking.
    let r = call(&mut api, "replay.start", json!({ "path": fixture("wave2_renamed.csv") }));
    assert_eq!(r["complete"], true);
}

#[test]
fn a_filter_flags_first_and_removal_is_a_separate_recorded_step() {
    let dir = tempfile::tempdir().unwrap();
    let (mut api, state) = build_wave1(dir.path());
    let flag = var_id(&state, "speeder");
    let src = read_csv(Path::new(&fixture("wave1.csv")));
    let fast = column(&src, "duration_sec").iter().filter(|d| d.parse::<f64>().unwrap() < 120.0).count();
    assert!(fast > 0);
    assert_eq!(state["rows"], 200, "flagging removes no row");
    let p = call(&mut api, "step.preview", json!({ "step": { "type": "excludeFlagged", "flag": flag } }));
    assert_eq!(p["rowsRemoved"], fast);
    let out = call(&mut api, "step.apply", json!({ "step": { "type": "excludeFlagged", "flag": flag }, "note": "Speeders excluded before analysis" }));
    let s = &out["state"];
    assert_eq!(s["rows"], 200 - fast);
    assert_eq!(s["sourceRows"], 200);
    let steps = s["recipe"]["steps"].as_array().unwrap();
    assert_eq!(steps[steps.len() - 2]["title"], "Flag rows");
    assert_eq!(steps[steps.len() - 1]["title"], "Exclude flagged rows");
    // The source copy in the project is untouched and read-only.
    let src_path = dir.path().join("study").join("source").join("wave1.csv");
    assert_eq!(std::fs::read(&src_path).unwrap(), std::fs::read(fixture("wave1.csv")).unwrap());
    assert!(std::fs::metadata(&src_path).unwrap().permissions().readonly());
}

#[test]
fn spss_round_trip_and_loss_warnings() {
    let dir = tempfile::tempdir().unwrap();
    let (mut api, state) = build_wave1(dir.path());
    // A plain CSV cannot mark 99 as missing: the warning lists it.
    let l = call(&mut api, "export.lossCheck", json!({ "format": "csv-plain" }));
    let text = l["losses"].to_string();
    assert!(text.contains("declared missing") && text.contains("99 (Prefer not to answer)"), "{}", text);
    // SPSS has no system missing for text: writing asks first and lists what is lost.
    let sav = dir.path().join("out").join("clean.sav");
    let r = call(&mut api, "export.spss", json!({ "path": sav }));
    assert_eq!(r["needsConfirm"], true);
    assert!(r["losses"].to_string().contains("system-missing text"), "{}", r);
    assert!(!sav.exists());
    call(&mut api, "export.spss", json!({ "path": sav, "confirm": true }));
    let raw = prismcodebook_io::spss::read(&sav).unwrap();
    assert_eq!(raw.n_rows, 200);
    for v in state["variables"].as_array().unwrap() {
        let c = raw.columns.iter().find(|c| c.name == v["name"].as_str().unwrap()).unwrap_or_else(|| panic!("{} is not in the SPSS file", v["name"]));
        assert_eq!(c.label, v["label"].as_str().unwrap(), "label of {}", v["name"]);
        assert_eq!(serde_json::to_value(&c.value_labels).unwrap(), v["valueLabels"], "value labels of {}", v["name"]);
        assert_eq!(serde_json::to_value(&c.missing.codes).unwrap(), v["missing"]["codes"], "missing codes of {}", v["name"]);
        assert_eq!(serde_json::to_value(c.level).unwrap(), v["level"], "level of {}", v["name"]);
    }
    let rid = raw.columns.iter().find(|c| c.name == "RespondentID").unwrap();
    assert!((0..raw.n_rows).any(|r| rid.data.get(r) == prismcodebook_core::CellRef::Text("0017")));
    // Excel too, with a dictionary sheet.
    let x = dir.path().join("out").join("clean.xlsx");
    call(&mut api, "export.xlsx", json!({ "path": x, "confirm": true }));
    assert_eq!(prismcodebook_io::excel::sheet_names(&x).unwrap(), vec!["Data", "Variables", "Value labels"]);
    // And a whole SPSS file imports as a new project with labels carried in.
    let mut api2 = Api::new();
    let s2 = call(&mut api2, "project.create", json!({ "folder": dir.path().join("from-sav"), "path": sav }));
    let t2 = s2["variables"].as_array().unwrap().iter().find(|v| v["name"] == "trust_2").unwrap();
    assert_eq!(t2["missing"]["codes"][0]["value"], 99.0);
    assert_eq!(t2["missing"]["codes"][0]["meaning"], "Prefer not to answer");
    assert_eq!(t2["scale"]["reversed"], true);
}

#[test]
fn multi_header_layout_gives_names_and_labels() {
    let api = Api::new();
    let p = api_preview(api, &fixture("multiheader.csv"));
    assert_eq!(p["multiHeader"], true);
    assert_eq!(p["rows"], 3);
    let cols = p["columns"].as_array().unwrap();
    let names: Vec<&str> = cols.iter().map(|c| c["name"].as_str().unwrap()).collect();
    let labels: Vec<&str> = cols.iter().map(|c| c["label"].as_str().unwrap()).collect();
    assert_eq!(names, vec!["ResponseId", "Q1", "Q2_1", "Q2_2", "Q3"]);
    assert_eq!(labels, vec!["Response ID", "How satisfied are you with your team?", "Trust - My manager", "Trust - My coworkers", "Age, in years"]);
    assert_eq!(cols[0]["role"], "identifier");
    assert_eq!(cols[1]["varType"], "numeric");
}

#[test]
fn question_text_without_import_ids_is_read_the_same_way_on_replay_and_in_r() {
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str, rows: &str| {
        let p = dir.path().join(name);
        std::fs::write(&p, format!("id,q1,q2\nResponse ID,How satisfied are you?,\"Hours, per week\"\n{}", rows)).unwrap();
        p.to_str().unwrap().to_string()
    };
    let (one, two) = (file("one.csv", "R_1,4,30\nR_2,3,41\n"), file("two.csv", "R_3,4,10\nR_4,3,20\nR_5,1,20\n"));
    let mut api = Api::new();
    let s = call(&mut api, "project.create", json!({ "folder": dir.path().join("p").to_str().unwrap(), "path": one }));
    assert_eq!((s["rows"].as_u64(), s["variables"][1]["type"].as_str()), (Some(2), Some("numeric")));
    let out = call(&mut api, "step.apply", json!({ "step": { "type": "setNote", "var": var_id(&s, "q2"), "note": "Asked in wave 1 only.\n\nSelf-reported." } }));
    assert_eq!(out["state"]["variables"][2]["notes"], json!(["Asked in wave 1 only.", "Self-reported."]));
    let r = call(&mut api, "replay.start", json!({ "path": two }));
    assert_eq!((r["complete"].as_bool(), r["rows"].as_u64()), (Some(true), Some(3)));
    let script = dir.path().join("clean.R");
    call(&mut api, "export.r", json!({ "path": script.to_str().unwrap() }));
    let script = std::fs::read_to_string(script).unwrap();
    assert!(script.contains("first <- header_row + 2"), "{}", script);
    // The person can say the row is data.
    let p = call(&mut api, "import.preview", json!({ "path": one, "headerRows": "names" }));
    assert_eq!((p["rows"].as_u64(), p["headerRows"].as_str()), (Some(3), Some("names")));
}

#[test]
fn a_recipe_an_earlier_copy_would_misread_says_it_is_newer() {
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str, text: &str| {
        let p = dir.path().join(name);
        std::fs::write(&p, text).unwrap();
        p.to_str().unwrap().to_string()
    };
    let plain = file("plain.csv", "id,q1,q2\nR_1,4,30\nR_2,3,41\n");
    let worded = file("worded.csv", "id,q1,q2\nResponse ID,How satisfied are you?,\"Hours, per week\"\nR_3,4,10\nR_4,3,20\n");
    let version = |name: &str| -> u64 { serde_json::from_str::<Value>(&std::fs::read_to_string(dir.path().join(name).join("recipe.json")).unwrap()).unwrap()["formatVersion"].as_u64().unwrap() };
    let create = |api: &mut Api, name: &str, path: &str, rows: &str| call(api, "project.create", json!({ "folder": dir.path().join(name).to_str().unwrap(), "path": path, "headerRows": rows }));
    let mut api = Api::new();
    // An ordinary file and the old steps stay open to earlier copies.
    let s = create(&mut api, "a", &plain, "detect");
    call(&mut api, "step.apply", json!({ "step": { "type": "relabel", "var": var_id(&s, "q1"), "label": "Satisfaction" } }));
    assert_eq!(version("a"), 1);
    // A note does not, and undoing it gives the earlier recipe back.
    call(&mut api, "step.apply", json!({ "step": { "type": "setNote", "var": var_id(&s, "q1"), "note": "Pilot wording." } }));
    assert_eq!(version("a"), 2);
    call(&mut api, "recipe.undo", json!({}));
    assert_eq!(version("a"), 1);
    // Nor does a file with question text, found in the first file or in a later wave, or rows the person chose.
    let r = call(&mut api, "replay.start", json!({ "path": worded }));
    assert_eq!((r["complete"].as_bool(), r["rows"].as_u64()), (Some(true), Some(2)));
    call(&mut api, "replay.accept", json!({}));
    assert_eq!(version("a"), 2);
    create(&mut api, "b", &worded, "detect");
    assert_eq!(version("b"), 2);
    create(&mut api, "c", &plain, "names");
    assert_eq!(version("c"), 2);
    let s = call(&mut api, "project.open", json!({ "folder": dir.path().join("b").to_str().unwrap() }));
    assert_eq!(s["rows"], 2);
}

fn api_preview(mut api: Api, path: &str) -> Value {
    call(&mut api, "import.preview", json!({ "path": path }))
}

/// Profile counts and scale scores, checked against an independent computation from the raw file (the same rules
/// written plainly: 99 and blanks excluded, mean over answered items, a minimum number answered).
#[test]
fn profile_counts_and_scale_scores_match_an_independent_computation() {
    let dir = tempfile::tempdir().unwrap();
    let (mut api, state) = build_wave1(dir.path());
    let src = read_csv(Path::new(&fixture("wave1.csv")));
    for name in TRUST.iter().chain(SAT.iter()) {
        let col = column(&src, name);
        let p = call(&mut api, "variable.profile", json!({ "id": var_id(&state, name) }));
        assert_eq!(p["declaredMissing"], col.iter().filter(|v| *v == "99").count(), "{}", name);
        assert_eq!(p["systemMissing"], col.iter().filter(|v| v.is_empty()).count(), "{}", name);
        assert_eq!(p["valid"], col.iter().filter(|v| !v.is_empty() && *v != "99").count(), "{}", name);
    }
    let out = dir.path().join("x.csv");
    call(&mut api, "export.csv", json!({ "path": out }));
    let rows = read_csv(&out);
    let rev = ["trust_2", "trust_4", "sat_3"];
    for (scale, items, min) in [("trust", &TRUST[..], 4usize), ("satisfaction", &SAT[..], 3usize)] {
        let got = column(&rows, scale);
        for (r, g) in got.iter().enumerate() {
            let mut vals = Vec::new();
            for it in items {
                let v = &column(&src, it)[r];
                if v.is_empty() || v == "99" {
                    continue;
                }
                let x: f64 = v.parse().unwrap();
                vals.push(if rev.contains(it) { 6.0 - x } else { x });
            }
            if vals.len() < min {
                assert_eq!(g, "", "row {} of {}", r + 1, scale);
            } else {
                let mean = vals.iter().sum::<f64>() / vals.len() as f64;
                assert!((g.parse::<f64>().unwrap() - mean).abs() < 1e-12, "row {} of {}: {} vs {}", r + 1, scale, g, mean);
            }
        }
    }
    let fp = call(&mut api, "profile.file", json!({}));
    // One repeated ID, and the ID of the exactly duplicated row.
    assert_eq!(fp["duplicateIds"].as_array().unwrap().len(), 2);
    assert_eq!(fp["duplicateRows"].as_array().unwrap().len(), 1);
}


#[test]
fn quality_flags_mark_rows_and_match_an_independent_count() {
    let dir = tempfile::tempdir().unwrap();
    let mut api = Api::new();
    let s = call(&mut api, "project.create", json!({ "folder": dir.path().join("q"), "path": fixture("wave1.csv") }));
    let trust = ids(&s, &TRUST);
    call(&mut api, "step.apply", json!({ "step": { "type": "setMissing", "vars": trust, "codes": [{ "value": 99, "meaning": "Prefer not to answer" }] } }));
    let src = read_csv(Path::new(&fixture("wave1.csv")));

    // Fast completion, as a fraction of this file's median duration.
    let mut d: Vec<f64> = column(&src, "duration_sec").iter().map(|x| x.parse().unwrap()).collect();
    d.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let h = (d.len() - 1) as f64 * 0.5;
    let median = d[h.floor() as usize] + (h - h.floor()) * (d[h.ceil() as usize] - d[h.floor() as usize]);
    let fast = d.iter().filter(|x| **x < median * 0.25).count();
    let out = call(&mut api, "step.apply", json!({ "step": { "type": "flagSpeed", "name": "fast", "var": var_id(&s, "duration_sec"), "belowMedianFraction": 0.25 } }));
    assert_eq!(out["outcome"]["rowsAffected"], fast);
    assert_eq!(out["state"]["rows"], 200, "a flag never removes a row");

    // Identical answers across the trust items, with at least four answered.
    let cols: Vec<Vec<String>> = TRUST.iter().map(|n| column(&src, n)).collect();
    let straight = (0..200)
        .filter(|&r| {
            let a: Vec<&str> = cols.iter().map(|c| c[r].as_str()).filter(|v| !v.is_empty() && *v != "99").collect();
            a.len() >= 4 && a.iter().all(|v| *v == a[0])
        })
        .count();
    assert!(straight > 0, "the fixture plants straight-lined rows");
    let out = call(&mut api, "step.apply", json!({ "step": { "type": "flagStraightline", "name": "straight", "items": trust, "minAnswered": 4 } }));
    assert_eq!(out["outcome"]["rowsAffected"], straight);

    // A failed attention check: the correct answer is 4.
    let failed = column(&src, "attn_check").iter().filter(|v| v.as_str() != "4").count();
    assert!(failed > 0);
    let out = call(&mut api, "step.apply", json!({ "step": { "type": "flagAttention", "name": "inattentive", "var": var_id(&s, "attn_check"), "correct": [4] } }));
    assert_eq!(out["outcome"]["rowsAffected"], failed);
    let st = &out["state"];
    let flag = st["variables"].as_array().unwrap().iter().find(|v| v["name"] == "inattentive").unwrap();
    assert_eq!(flag["valueLabels"][1]["label"], "Flagged");

    // Each flag can be excluded as its own recorded step.
    let p = call(&mut api, "step.preview", json!({ "step": { "type": "excludeFlagged", "flag": var_id(st, "inattentive") } }));
    assert_eq!(p["rowsRemoved"], failed);
}

/// Checks that brackets and quotes in an R script balance, ignoring strings and comments.
fn r_balanced(script: &str) -> Result<(), String> {
    let mut stack: Vec<char> = Vec::new();
    for (ln, line) in script.lines().enumerate() {
        let mut chars = line.chars().peekable();
        let mut quote: Option<char> = None;
        while let Some(c) = chars.next() {
            if let Some(qc) = quote {
                if c == '\\' {
                    chars.next();
                } else if c == qc {
                    quote = None;
                }
                continue;
            }
            match c {
                '#' => break,
                '"' | '\'' => quote = Some(c),
                '(' | '[' | '{' => stack.push(c),
                ')' | ']' | '}' => {
                    let want = match c {
                        ')' => '(',
                        ']' => '[',
                        _ => '{',
                    };
                    if stack.pop() != Some(want) {
                        return Err(format!("line {}: unbalanced {}: {}", ln + 1, c, line));
                    }
                }
                _ => {}
            }
        }
        if quote.is_some() {
            return Err(format!("line {}: unclosed string: {}", ln + 1, line));
        }
    }
    if stack.is_empty() {
        Ok(())
    } else {
        Err(format!("unclosed {:?}", stack))
    }
}

#[test]
fn r_export_repeats_every_step() {
    let dir = tempfile::tempdir().unwrap();
    let (mut api, state) = build_wave1(dir.path());
    // A few more step kinds, so the script covers them.
    call(&mut api, "step.apply", json!({ "step": { "type": "compute", "name": "trust_x2", "formula": "round(trust * 2, 1) + if(missing(age), 0, 1)" } }));
    call(&mut api, "step.apply", json!({ "step": { "type": "flag", "name": "bracketed", "rule": "not (age > 60) and (trust_1 == 5 or (trust_2 == 1 and sat_1 < 3))" } }));
    call(&mut api, "step.apply", json!({ "step": { "type": "recode", "var": var_id(&state, "gender"), "rules": [
        { "from": { "match": "values", "values": [9] }, "to": { "to": "systemMissing" } },
        { "from": { "match": "range", "lo": 1, "hi": 2 }, "to": { "to": "value", "value": 1 } } ],
        "otherwise": "copy", "into": { "name": "gender2" } } }));
    call(&mut api, "step.apply", json!({ "step": { "type": "splitMultiple", "var": var_id(&state, "channels"), "separator": ";", "prefix": "ch_", "options": ["email", "phone", "text", "post"] } }));
    call(&mut api, "step.apply", json!({ "step": { "type": "flagStraightline", "name": "straight", "items": ids(&state, &TRUST), "minAnswered": 4 } }));
    call(&mut api, "step.apply", json!({ "step": { "type": "flagAttention", "name": "inattentive", "var": var_id(&state, "attn_check"), "correct": [4] } }));
    call(&mut api, "step.apply", json!({ "step": { "type": "rename", "var": var_id(&state, "age"), "name": "age_years" } }));
    // An edited step, whose created variables are no longer numbered in a row, and a moved one.
    let st = call(&mut api, "project.state", json!({}));
    let find = |t: &str| st["recipe"]["steps"].as_array().unwrap().iter().find(|s| s["step"]["type"] == t).unwrap().clone();
    let (split, rename) = (find("splitMultiple"), find("rename"));
    let mut kind = split["step"].clone();
    kind["options"] = json!(["email", "text", "post"]);
    call(&mut api, "step.edit", json!({ "id": split["id"], "step": kind }));
    let m = call(&mut api, "step.move", json!({ "id": rename["id"], "to": 0 }));
    assert_eq!(m["state"]["recipe"]["steps"][0]["id"], rename["id"]);
    let path = dir.path().join("recipe.R");
    call(&mut api, "export.r", json!({ "path": path }));
    let r = std::fs::read_to_string(&path).unwrap();
    r_balanced(&r).unwrap();
    let st = call(&mut api, "project.state", json!({}));
    for step in st["recipe"]["steps"].as_array().unwrap() {
        assert!(r.contains(&format!("# Step {}: ", step["id"].as_str().unwrap())), "no section for step {}", step["id"]);
    }
    let t1 = var_id(&st, "trust_1");
    assert!(r.contains(&format!("pc_missing[[\"{}\"]] <- list(codes = c(99))", t1)));
    assert!(r.contains("x[ok] <- 6 - x[ok]"), "reverse coding on 1 to 5");
    let trust_items: Vec<String> = ids(&st, &TRUST).iter().map(|i| format!("\"{}\"", i)).collect();
    assert!(r.contains(&format!("pc_score(c({}), \"mean\", 4)", trust_items.join(", "))));
    assert!(r.contains(&format!("pc_cmp(pc_valid(\"{}\"), 120, \"<\")", var_id(&st, "duration_sec"))));
    assert!(r.contains("pc_round(pc_arith(pc_valid("), "{}", r);
    assert!(r.contains("as.numeric(is.na(pc_valid("));
    assert!(r.contains("%in% c(9)") && r.contains("x >= 1 & x <= 2"));
    assert!(r.contains("\"post\" %in% p"));
    assert!(r.contains(&format!("\"{}\" = \"age_years\"", var_id(&st, "age_years"))), "final names include renames");
    assert!(!r.contains("—"));
    // Export all writes it too.
    let all = call(&mut api, "export.all", json!({}));
    let files: Vec<String> = all["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap().to_string()).collect();
    for want in ["recipe.R", "codebook.html", "codebook.docx", "codebook.pdf"] {
        assert!(files.iter().any(|f| f.ends_with(want)), "export.all writes {}", want);
    }
    let cb = std::fs::read_to_string(dir.path().join("study").join("exports").join("codebook.html")).unwrap();
    assert!(cb.contains("<caption>Response options of trust_1</caption>"));
    assert!(cb.contains("Prefer not to answer</td><td>"), "the 99 option keeps its label");
    let pdf = std::fs::read(dir.path().join("study").join("exports").join("codebook.pdf")).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.contains("/StructTreeRoot") && text.contains("/MarkInfo"), "the PDF is tagged");
    assert!(text.contains("(Response options of trust_1)"), "table captions are in the PDF");
    // A character the PDF's font lacks is named in a warning, and the other formats still carry it.
    call(&mut api, "step.apply", json!({ "step": { "type": "relabel", "var": var_id(&st, "age_years"), "label": "Age \u{2265} 18, in years (\u{03b1} check)" } }));
    let w = call(&mut api, "export.codebook", json!({ "path": dir.path().join("cb.pdf"), "format": "pdf" }));
    let warn = w["warnings"][0].as_str().unwrap();
    assert!(warn.contains("U+2265") && warn.contains("U+03B1"), "{}", warn);

    // With R installed, the script must reproduce the canonical CSV's values.
    compare_with_r(&mut api, dir.path(), &fixture("wave1.csv"), &path);
}

/// Runs an exported R script on its source, when R is installed (`Rscript` on the path or `PRISMCODEBOOK_RSCRIPT`),
/// and compares every value it writes with the canonical CSV.
fn compare_with_r(api: &mut Api, dir: &Path, source: &str, script: &Path) {
    let rscript = std::env::var("PRISMCODEBOOK_RSCRIPT").ok().or_else(|| {
        std::process::Command::new("Rscript").arg("--version").output().ok().filter(|o| o.status.success()).map(|_| "Rscript".to_string())
    });
    let Some(rscript) = rscript else {
        eprintln!("Rscript not found; the generated script was checked for structure only");
        return;
    };
    let work = dir.join("rrun");
    std::fs::create_dir_all(&work).unwrap();
    let src = Path::new(source);
    std::fs::copy(src, work.join(src.file_name().unwrap())).unwrap();
    std::fs::copy(script, work.join("recipe.R")).unwrap();
    let out = std::process::Command::new(rscript).arg("recipe.R").current_dir(&work).output().unwrap();
    assert!(out.status.success(), "R failed: {}", String::from_utf8_lossy(&out.stderr));
    let ours_path = dir.join("ours.csv");
    call(api, "export.csv", json!({ "path": ours_path }));
    let ours = read_csv(&ours_path);
    let theirs = read_csv(&work.join("clean-from-r.csv"));
    assert_eq!(ours[0], theirs[0], "same columns");
    assert_eq!(ours.len(), theirs.len(), "same rows");
    for (a, b) in ours.iter().zip(theirs.iter()).skip(1) {
        for (k, (x, y)) in a.iter().zip(b.iter()).enumerate() {
            let same = x == y || matches!((x.parse::<f64>(), y.parse::<f64>()), (Ok(p), Ok(q)) if (p - q).abs() <= 1e-9 * p.abs().max(1.0));
            assert!(same, "{} differs: {} in Prism Codebook, {} in R", ours[0][k], x, y);
        }
    }
}

#[test]
fn a_prism_survey_scale_labels_reverses_and_scores_its_items() {
    let dir = tempfile::tempdir().unwrap();
    let mut api = Api::new();
    let s = call(&mut api, "project.create", json!({ "folder": dir.path().join("study"), "name": "Scale link", "path": fixture("wave1.csv") }));
    call(&mut api, "step.apply", json!({ "step": { "type": "setMissing", "vars": ids(&s, &TRUST), "codes": [{ "value": 99, "meaning": "Prefer not to answer" }] } }));
    let read = call(&mut api, "scale.read", json!({ "path": fixture("trust.pscale") }));
    assert_eq!(read["title"], "Workplace Trust Scale");
    assert_eq!(read["stems"][0], "trust");
    let mapping: Vec<Value> = read["items"].as_array().unwrap().iter().map(|m| json!({ "item": m["number"], "var": m["var"] })).collect();
    assert_eq!(mapping.iter().map(|m| m["var"].as_str().unwrap().to_string()).collect::<Vec<_>>(), ids(&s, &TRUST));
    assert!(read["plan"]["steps"].as_array().unwrap().len() >= 6);

    // A step that cannot run adds nothing: item 2 is reversed, and age lies outside the 1 to 5 scale.
    let before = call(&mut api, "project.state", json!({}))["recipe"]["steps"].as_array().unwrap().len();
    let mut bad = mapping.clone();
    bad[1]["var"] = json!(var_id(&s, "age"));
    let e = api.call("scale.apply", json!({ "path": fixture("trust.pscale"), "mapping": bad })).unwrap_err();
    assert!(e.message.contains("nothing was added"), "{}", e.message);
    assert_eq!(call(&mut api, "project.state", json!({}))["recipe"]["steps"].as_array().unwrap().len(), before);

    let out = call(&mut api, "scale.apply", json!({ "path": fixture("trust.pscale"), "mapping": mapping, "options": { "minAnswered": 0.8 } }));
    let state = &out["state"];
    let steps = state["recipe"]["steps"].as_array().unwrap();
    assert!(steps.len() > before);
    // All the scale's steps are one new version of the recipe.
    assert_eq!(state["recipe"]["version"], 3);
    assert!(state["recipe"]["history"].as_array().unwrap().last().unwrap()["summary"].as_str().unwrap().contains("Prism Survey scale"));
    assert!(steps.last().unwrap()["note"].as_str().unwrap().contains("Workplace Trust Scale"));
    let t2 = state["variables"].as_array().unwrap().iter().find(|v| v["name"] == "trust_2").unwrap();
    assert_eq!(t2["valueLabels"].as_array().unwrap().len(), 5);
    for name in ["trust_2_r", "trust_4_r", "manager_trust", "coworker_trust", "trust_total"] {
        var_id(state, name);
    }

    // The scores, against an independent computation from the source file.
    let path = dir.path().join("scale.csv");
    call(&mut api, "export.csv", json!({ "path": path }));
    let rows = read_csv(&path);
    let src = read_csv(Path::new(&fixture("wave1.csv")));
    // (score, items, how many must be answered): 80% of 3 is 3, of 2 is 2, of 5 is 4.
    for (score, items, need) in [("manager_trust", &TRUST[0..3], 3usize), ("coworker_trust", &TRUST[3..5], 2), ("trust_total", &TRUST[..], 4)] {
        let got = column(&rows, score);
        for (r, g) in got.iter().enumerate() {
            let vals: Vec<f64> = items
                .iter()
                .filter_map(|it| {
                    let v = &column(&src, it)[r];
                    if v.is_empty() || v == "99" {
                        return None;
                    }
                    let x: f64 = v.parse().unwrap();
                    Some(if *it == "trust_2" || *it == "trust_4" { 6.0 - x } else { x })
                })
                .collect();
            if vals.len() < need {
                assert_eq!(g, "", "row {} of {}", r + 1, score);
            } else {
                let mean = vals.iter().sum::<f64>() / vals.len() as f64;
                assert!((g.parse::<f64>().unwrap() - mean).abs() < 1e-12, "row {} of {}: {} vs {}", r + 1, score, g, mean);
            }
        }
    }
    // The items keep the answers as given.
    assert_eq!(column(&rows, "trust_2"), column(&src, "trust_2"));

    // The steps replay on the next wave like any other.
    let rs = call(&mut api, "replay.start", json!({ "path": fixture("wave2.csv") }));
    assert!(rs["stoppedAt"].is_null(), "{}", rs);
}

#[test]
fn a_shareable_copy_masks_what_was_chosen_and_records_it() {
    let dir = tempfile::tempdir().unwrap();
    let (mut api, state) = build_wave1(dir.path());
    let version = state["recipe"]["version"].clone();
    let sug = call(&mut api, "share.suggest", json!({}));
    let by_name = |n: &str| sug["suggestions"].as_array().unwrap().iter().find(|s| s["name"] == n).unwrap().clone();
    assert_eq!(by_name("RespondentID")["action"], "pseudonymize");
    assert_eq!(by_name("comment")["action"], "remove");
    assert_eq!(by_name("age")["quasi"], true);
    assert!(sug["disclosure"]["direct"].as_array().unwrap().iter().any(|d| d["name"] == "RespondentID"));

    // Take the suggestions, and put age in bands of ten.
    let mut masks: Vec<Value> = sug["suggestions"].as_array().unwrap().iter().filter(|s| s["action"] != "keep").map(|s| { let mut m = s.clone(); m.as_object_mut().unwrap().remove("name"); m.as_object_mut().unwrap().remove("reason"); m.as_object_mut().unwrap().remove("quasi"); m }).collect();
    masks.push(json!({ "var": var_id(&state, "age"), "action": "band", "width": 10, "start": 0 }));
    let spec = json!({ "masks": masks, "shuffleRows": false });
    let quasi = ids(&state, &["age", "gender"]);
    let pre = call(&mut api, "share.preview", json!({ "spec": spec, "quasi": quasi, "k": 5 }));
    assert!(pre["record"]["removed"].as_array().unwrap().iter().any(|n| n == "comment"));
    assert!(pre["disclosure"]["direct"].as_array().unwrap().iter().all(|d| d["name"] != "RespondentID"), "replaced IDs are no longer direct identifiers");

    let out = call(&mut api, "share.export", json!({ "spec": spec, "quasi": quasi, "k": 5, "name": "for the archive" }));
    let folder = Path::new(out["folder"].as_str().unwrap()).to_path_buf();
    assert!(folder.ends_with("for-the-archive"));
    for f in ["data.csv", "data.dictionary.json", "masking-record.md", "masking-record.html", "disclosure-report.md", "disclosure-report.html", "share-settings.json"] {
        assert!(folder.join(f).exists(), "{}", f);
    }
    let rows = read_csv(&folder.join("data.csv"));
    assert!(!rows[0].contains(&"comment".to_string()));
    let src = read_csv(Path::new(&fixture("wave1.csv")));
    let ids_out = column(&rows, "RespondentID");
    for original in column(&src, "RespondentID") {
        assert!(!ids_out.contains(&original), "{} appears in the copy", original);
    }
    // Ages are bands; the 99 code stays a declared missing code.
    for (a, b) in column(&src, "age").iter().zip(column(&rows, "age")) {
        if a.is_empty() || a == "99" {
            assert_eq!(&b, a);
        } else {
            let x: f64 = a.parse().unwrap();
            assert_eq!(b.parse::<f64>().unwrap(), (x / 10.0).floor() * 10.0);
        }
    }
    // The link file stays in the project, outside the copy.
    let link = Path::new(out["linkFile"].as_str().unwrap());
    assert!(link.exists() && !link.starts_with(&folder));
    let record = std::fs::read_to_string(folder.join("masking-record.md")).unwrap();
    assert!(record.contains("`comment`") && record.contains("Removed from the copy."));
    let report = std::fs::read_to_string(folder.join("disclosure-report.md")).unwrap();
    assert!(report.contains("does not certify"));
    // The project itself is unchanged.
    assert_eq!(call(&mut api, "project.state", json!({}))["recipe"]["version"], version);
    // A second copy uses the same key, so the same respondent gets the same code.
    let out2 = call(&mut api, "share.export", json!({ "spec": spec, "name": "second" }));
    assert_eq!(column(&read_csv(&Path::new(out2["folder"].as_str().unwrap()).join("data.csv")), "RespondentID"), ids_out);
    assert!(api.call("share.export", json!({ "spec": spec, "name": "second" })).is_err(), "a copy is never overwritten");

    // The copy in SPSS, Excel and Stata too: the losses are shown first and nothing is written until confirmed.
    let ask = call(&mut api, "share.export", json!({ "spec": spec, "name": "formats", "formats": ["spss", "xlsx", "stata", "rds"] }));
    assert_eq!(ask["needsConfirm"], true);
    assert!(ask["losses"]["stata"].as_array().unwrap().iter().any(|w| w.as_str().unwrap().contains("Stata has no declared missing codes")));
    assert!(!ask["losses"].to_string().contains("dictionary keeps"), "{}", ask["losses"]);
    assert!(!dir.path().join("study").join("shares").join("formats").exists());
    let out3 = call(&mut api, "share.export", json!({ "spec": spec, "name": "formats", "formats": ["spss", "xlsx", "stata", "rds"], "confirm": true }));
    let f3 = Path::new(out3["folder"].as_str().unwrap()).to_path_buf();
    for f in ["data.sav", "data.xlsx", "data.dta", "data.rds", "data.csv"] {
        assert!(f3.join(f).exists(), "{}", f);
    }
    // Each file holds the masked copy: read back, its canonical CSV is the copy's.
    let want = std::fs::read_to_string(f3.join("data.csv")).unwrap();
    for f in ["data.sav", "data.dta"] {
        let mut api2 = Api::new();
        call(&mut api2, "project.create", json!({ "folder": dir.path().join(format!("from-{}", f)), "name": "Check", "path": f3.join(f) }));
        let back = dir.path().join(format!("{}.csv", f));
        call(&mut api2, "export.csv", json!({ "path": back }));
        assert_eq!(std::fs::read_to_string(&back).unwrap(), want, "{} holds the masked copy", f);
    }
    // R reads the .rds file: the same values as the CSV, the labels and declared codes as the haven package expects.
    if let Some(rscript) = rscript() {
        let check = dir.path().join("check-rds.R");
        std::fs::write(&check, r#"
d <- readRDS("data.rds")
stopifnot(is.data.frame(d), inherits(d$trust_1, "haven_labelled_spss"))
stopifnot(attr(d$trust_1, "na_values") == 99, names(attr(d$trust_1, "labels"))[attr(d$trust_1, "labels") == 99] == "Prefer not to answer")
x <- unclass(d$trust_1); attributes(x) <- NULL; stopifnot(sum(is.na(haven::zap_missing(d$trust_1))) == sum(is.na(x) | x %in% 99), any(x %in% 99))
plain <- as.data.frame(lapply(d, function(x) { if (inherits(x, "Date")) format(x, "%Y-%m-%d") else { attributes(x) <- NULL; x } }), check.names = FALSE)
write.csv(plain, "from-rds.csv", row.names = FALSE, na = "", fileEncoding = "UTF-8")
"#).unwrap();
        let out = std::process::Command::new(rscript).arg(&check).current_dir(&f3).output().unwrap();
        assert!(out.status.success(), "R failed: {} {}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        let ours = read_csv(&f3.join("data.csv"));
        let theirs = read_csv(&f3.join("from-rds.csv"));
        assert_eq!(ours[0], theirs[0]);
        assert_eq!(ours.len(), theirs.len());
        for (a, b) in ours.iter().zip(theirs.iter()).skip(1) {
            for (k, (x, y)) in a.iter().zip(b.iter()).enumerate() {
                let same = x == y || matches!((x.parse::<f64>(), y.parse::<f64>()), (Ok(p), Ok(q)) if (p - q).abs() <= 1e-9 * p.abs().max(1.0));
                assert!(same, "{}: {} in the CSV, {} from the .rds", ours[0][k], x, y);
            }
        }
        std::fs::remove_file(f3.join("from-rds.csv")).unwrap();
    } else {
        eprintln!("Rscript not found; the .rds file was not opened in R");
    }
}

fn rscript() -> Option<String> {
    std::env::var("PRISMCODEBOOK_RSCRIPT").ok().or_else(|| std::process::Command::new("Rscript").arg("--version").output().ok().filter(|o| o.status.success()).map(|_| "Rscript".to_string()))
}

#[test]
fn merge_stack_and_unstack_keep_every_row_accounted_for() {
    let dir = tempfile::tempdir().unwrap();
    let (mut api, state) = build_wave1(dir.path());
    // A synthetic file to merge: a site for most respondents, none for every tenth, and one key that matches nobody.
    let mut sites = String::from("person,site,region_code\n");
    for i in 1..=200 {
        if i % 10 != 0 {
            sites.push_str(&format!("{:04},{},{}\n", i, if i % 2 == 0 { "North" } else { "South" }, i % 3 + 1));
        }
    }
    sites.push_str("0999,East,9\n");
    let sites_path = dir.path().join("sites.csv");
    std::fs::write(&sites_path, &sites).unwrap();
    let added = call(&mut api, "merge.addFile", json!({ "path": sites_path }));
    let file = added["file"]["id"].as_str().unwrap().to_string();
    assert_eq!(added["file"]["rows"], 181);
    let stored = added["file"]["file"].as_str().unwrap().to_string();
    let merge = json!({ "type": "merge", "file": file, "fileName": stored,
        "keys": [{ "var": var_id(&state, "RespondentID"), "column": "person" }],
        "columns": [{ "column": "site", "name": "site", "varType": "text" }, { "column": "region_code", "name": "region", "label": "Region", "varType": "numeric" }],
        "flagName": "no_site" });
    // Expected counts, worked out from the fixture itself (it repeats two IDs and skips two).
    let src_ids = column(&read_csv(Path::new(&fixture("wave1.csv"))), "RespondentID");
    let in_file = |x: &str| x.parse::<u32>().map(|n| (1..=200).contains(&n) && n % 10 != 0).unwrap_or(false);
    let matched = src_ids.iter().filter(|x| in_file(x)).count() as u64;
    let file_unmatched = (1..=200u32).filter(|n| n % 10 != 0 && !src_ids.contains(&format!("{:04}", n))).count() as u64 + 1;
    let chk = call(&mut api, "merge.check", json!({ "step": merge }));
    assert_eq!((chk["matchedRows"].as_u64(), chk["unmatchedRows"].as_u64(), chk["fileUnmatchedKeys"].as_u64()), (Some(matched), Some(200 - matched), Some(file_unmatched)));
    let out = call(&mut api, "step.apply", json!({ "step": merge }));
    assert!(out["outcome"]["warnings"][0].as_str().unwrap().contains("0999"));
    let st = out["state"].clone();
    let wide = dir.path().join("wide.csv");
    call(&mut api, "export.csv", json!({ "path": wide }));
    let w = read_csv(&wide);
    let rid = column(&w, "RespondentID");
    let k10 = rid.iter().position(|x| x == "0010").unwrap();
    let k7 = rid.iter().position(|x| x == "0007").unwrap();
    assert_eq!((column(&w, "site")[k10].as_str(), column(&w, "no_site")[k10].as_str()), ("", "1"));
    assert_eq!((column(&w, "site")[k7].as_str(), column(&w, "region")[k7].as_str(), column(&w, "no_site")[k7].as_str()), ("South", "2", "0"));

    // The merge survives closing and opening the project, and a changed file is refused.
    let folder = dir.path().join("study");
    call(&mut api, "project.open", json!({ "folder": folder }));
    let again = dir.path().join("again.csv");
    call(&mut api, "export.csv", json!({ "path": again }));
    assert_eq!(std::fs::read(&wide).unwrap(), std::fs::read(&again).unwrap());

    // Stack the four satisfaction items into one row per item, then spread them back.
    let pv = call(&mut api, "step.preview", json!({ "step": { "type": "stack", "groups": [{ "name": "sat", "vars": ids(&st, &SAT) }], "indexName": "item", "indexValues": [1, 2, 3, 4] } }));
    assert_eq!(pv["rowsAfter"], 800);
    let out = call(&mut api, "step.apply", json!({ "step": { "type": "stack", "groups": [{ "name": "sat", "vars": ids(&st, &SAT) }], "indexName": "item", "indexValues": [1, 2, 3, 4] } }));
    let st2 = out["state"].clone();
    assert_eq!(st2["rows"], 800);
    // The fixture repeats two respondent IDs, so spreading on the ID alone is refused until they are dealt with.
    let unstack = |st: &Value| json!({ "step": { "type": "unstack", "ids": [var_id(st, "RespondentID")], "index": var_id(st, "item"),
        "levels": [1, 2, 3, 4], "values": [var_id(st, "sat")], "carry": ids(st, &["site", "no_site"]) } });
    let e = api.call("step.apply", unstack(&st2)).unwrap_err();
    assert!(e.message.contains("may appear once"), "{}", e.message);
    let out = call(&mut api, "step.apply", json!({ "step": { "type": "flag", "name": "repeated_id", "rule": "RespondentID = \"0040\" or RespondentID = \"0121\"" } }));
    call(&mut api, "step.apply", json!({ "step": { "type": "excludeFlagged", "flag": var_id(&out["state"], "repeated_id") } }));
    let out = call(&mut api, "step.apply", unstack(&st2));
    assert_eq!(out["state"]["rows"], 196);
    let back = dir.path().join("back.csv");
    call(&mut api, "export.csv", json!({ "path": back }));
    let b = read_csv(&back);
    assert_eq!(b[0], vec!["RespondentID", "site", "no_site", "sat_1", "sat_2", "sat_3", "sat_4"]);
    let kept: Vec<usize> = (0..rid.len()).filter(|&i| rid[i] != "0040" && rid[i] != "0121").collect();
    assert_eq!(column(&b, "RespondentID"), kept.iter().map(|&i| rid[i].clone()).collect::<Vec<_>>());
    for name in SAT {
        let was = column(&w, name);
        assert_eq!(column(&b, name), kept.iter().map(|&i| was[i].clone()).collect::<Vec<_>>(), "{} comes back unchanged", name);
    }

    // The R script repeats all three.
    let path = dir.path().join("recipe.R");
    call(&mut api, "export.r", json!({ "path": path }));
    let r = std::fs::read_to_string(&path).unwrap();
    r_balanced(&r).unwrap();
    assert!(r.contains(&format!("pc_read_other(file.path(dirname(src), \"{}\"))", stored)));
    let rscript = std::env::var("PRISMCODEBOOK_RSCRIPT").ok().or_else(|| {
        std::process::Command::new("Rscript").arg("--version").output().ok().filter(|o| o.status.success()).map(|_| "Rscript".to_string())
    });
    if let Some(rscript) = rscript {
        let work = dir.path().join("rrun");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::copy(fixture("wave1.csv"), work.join("wave1.csv")).unwrap();
        std::fs::copy(&sites_path, work.join(&stored)).unwrap();
        std::fs::copy(&path, work.join("recipe.R")).unwrap();
        let out = std::process::Command::new(rscript).arg("recipe.R").current_dir(&work).output().unwrap();
        assert!(out.status.success(), "R failed: {}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(read_csv(&work.join("clean-from-r.csv")), b, "R gives the same result");
    } else {
        eprintln!("Rscript not found; the generated script was checked for structure only");
    }

    // A file to merge that was changed outside the program stops the project from opening.
    let p = folder.join("source").join(&stored);
    let mut perm = std::fs::metadata(&p).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perm.set_readonly(false);
    std::fs::set_permissions(&p, perm).unwrap();
    std::fs::write(&p, sites.replace("South", "West")).unwrap();
    let e = api.call("project.open", json!({ "folder": folder })).unwrap_err();
    assert!(e.message.contains("no longer matches its hash"), "{}", e.message);
}

/// Wave 1 with the standard steps, written as a Stata file and imported as a new project: the canonical CSV and the
/// declared missing codes come back as they were.
#[test]
fn stata_round_trip_keeps_the_data_and_the_declared_codes() {
    let dir = tempfile::tempdir().unwrap();
    let (mut api, state) = build_wave1(dir.path());
    let dta = dir.path().join("out").join("clean.dta");
    // The declared 99 becomes the extended missing value .a; the person sees that before anything is written.
    let l = call(&mut api, "export.lossCheck", json!({ "format": "stata" }));
    let text = l["losses"].to_string();
    assert!(text.contains("99 (Prefer not to answer) as .a") && text.contains("`trust_1`, `trust_2`"), "{}", text);
    let r = call(&mut api, "export.stata", json!({ "path": dta }));
    assert_eq!(r["needsConfirm"], true);
    assert_eq!(r["losses"], l["losses"]);
    assert!(!dta.exists());
    let r = call(&mut api, "export.stata", json!({ "path": dta, "confirm": true }));
    assert_eq!(r["files"].as_array().unwrap().len(), 2, "the file and its sidecar dictionary");
    assert!(dir.path().join("out").join("clean.dictionary.json").exists());

    // A new project from the .dta.
    let p = call(&mut api, "import.preview", json!({ "path": dta }));
    assert_eq!(p["format"], "stata");
    assert!(p["notes"].to_string().contains("File label: Synthetic study"), "{}", p["notes"]);
    let mut api2 = Api::new();
    let s2 = call(&mut api2, "project.create", json!({ "folder": dir.path().join("from-dta"), "path": dta }));
    let a = dir.path().join("a.csv");
    let b = dir.path().join("b.csv");
    call(&mut api, "export.csv", json!({ "path": a }));
    call(&mut api2, "export.csv", json!({ "path": b }));
    assert_eq!(std::fs::read_to_string(&a).unwrap(), std::fs::read_to_string(&b).unwrap(), "the canonical CSV is the same");
    for v in state["variables"].as_array().unwrap() {
        let name = v["name"].as_str().unwrap();
        let w = s2["variables"].as_array().unwrap().iter().find(|x| x["name"] == name).unwrap_or_else(|| panic!("{} is not in the new project", name));
        assert_eq!(w["missing"]["codes"], v["missing"]["codes"], "missing codes of {}", name);
        assert_eq!(w["label"], v["label"], "label of {}", name);
        assert_eq!(w["valueLabels"], v["valueLabels"], "value labels of {}", name);
        assert_eq!(w["scale"], v["scale"], "scale membership, reverse flag and range of {}", name);
    }
    // Scale membership, reversed items and the 1 to 5 range came back from the file's characteristics.
    assert!(!text.contains("scale membership"), "{}", text);
    let t2 = s2["variables"].as_array().unwrap().iter().find(|v| v["name"] == "trust_2").unwrap();
    assert_eq!(t2["scale"], json!({ "scales": ["trust"], "reversed": true, "min": 1.0, "max": 5.0 }), "{}", t2);
    let rid = s2["variables"].as_array().unwrap().iter().find(|v| v["name"] == "RespondentID").unwrap();
    assert_eq!(rid["type"], "text");

    // The R export reads the .dta with haven and puts the declared codes back.
    let script = dir.path().join("from-dta.R");
    call(&mut api2, "export.r", json!({ "path": script }));
    let r = std::fs::read_to_string(&script).unwrap();
    r_balanced(&r).unwrap();
    assert!(r.contains("raw <- haven::read_dta(src)"), "{}", r);
    assert!(r.contains("raw[[\"trust_1\"]] <- pc_untag(raw[[\"trust_1\"]], c(a = 99))"), "{}", r);
    compare_with_r(&mut api2, dir.path(), &dta.display().to_string(), &script);
}

/// Opens a file written here in Stata itself, when `PRISMCODEBOOK_STATA` names the Stata executable:
/// `cargo test -p prismcodebook-api stata_opens -- --ignored`. Stata describes the file, lists its labels, codebook,
/// characteristics and a table with missing values, and exports the data as CSV; every value must match the
/// canonical CSV, with the declared codes as Stata's extended missing values.
#[test]
#[ignore]
fn stata_opens_the_file_and_its_values_match() {
    let exe = std::env::var("PRISMCODEBOOK_STATA").expect("set PRISMCODEBOOK_STATA to the Stata executable");
    let dir = tempfile::tempdir().unwrap();
    let (mut api, state) = build_wave1(dir.path());
    let work = dir.path().join("stata");
    call(&mut api, "export.stata", json!({ "path": work.join("clean.dta"), "confirm": true }));
    call(&mut api, "export.csv", json!({ "path": work.join("ours.csv") }));
    let script = "version 14\nset more off\nuse clean.dta, clear\ndescribe\nlabel list\ncodebook\nchar list\ntabulate trust_1, missing\ntabulate trust_1, missing nolabel\ncount if trust_1 == .a\nexport delimited using fromstata.csv, nolabel replace\n";
    std::fs::write(work.join("check.do"), script).unwrap();
    let st = std::process::Command::new(&exe).args(["/e", "do", "check.do"]).current_dir(&work).status().unwrap();
    assert!(st.success());
    let log = std::fs::read_to_string(work.join("check.log")).unwrap();
    eprintln!("{}", log);
    assert!(!log.lines().any(|l| l.starts_with("r(")), "Stata reported an error");
    for want in ["Synthetic study", "Prefer not to answer", "prismcodebook_missing", "a=99|Prefer not to answer", "prismcodebook_scales", "prismcodebook_reversed", "speeder"] {
        assert!(log.contains(want), "the log lacks {:?}", want);
    }
    let ours = read_csv(&work.join("ours.csv"));
    let theirs = read_csv(&work.join("fromstata.csv"));
    assert_eq!(ours[0], theirs[0], "same columns");
    assert_eq!(ours.len(), theirs.len(), "same rows");
    let declared: Vec<(String, Vec<f64>)> = state["variables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| (v["name"].as_str().unwrap().to_string(), v["missing"]["codes"].as_array().unwrap().iter().filter_map(|c| c["value"].as_f64()).collect()))
        .collect();
    for (a, b) in ours.iter().zip(theirs.iter()).skip(1) {
        for (k, (x, y)) in a.iter().zip(b.iter()).enumerate() {
            let codes = &declared.iter().find(|(n, _)| *n == ours[0][k]).unwrap().1;
            if x.parse::<f64>().map(|v| codes.contains(&v)).unwrap_or(false) {
                assert!(y.is_empty() || y == ".a", "{}: {} should be .a in Stata, found {:?}", ours[0][k], x, y);
                continue;
            }
            let same = x == y || matches!((x.parse::<f64>(), y.parse::<f64>()), (Ok(p), Ok(q)) if (p - q).abs() <= 1e-6 * p.abs().max(1.0));
            assert!(same, "{} differs: {} in Prism Codebook, {} in Stata", ours[0][k], x, y);
        }
    }
}

#[test]
fn the_pdf_codebook_can_use_a_font_from_this_computer() {
    let dir = tempfile::tempdir().unwrap();
    let (mut api, state) = build_wave1(dir.path());
    call(&mut api, "step.apply", json!({ "step": { "type": "relabel", "var": var_id(&state, "age"), "label": "Age \u{2265} 18 (\u{03b1} check)" } }));
    let e = api.call("codebook.setFont", json!({ "family": "No Such Font 12345" })).unwrap_err();
    assert!(e.message.contains("not installed"), "{}", e.message);
    let fams = call(&mut api, "fonts.list", json!({}));
    // A family that has the Greek alpha and the sign, so nothing is left as a question mark.
    let usable: Vec<String> = fams.as_array().unwrap().iter().filter(|f| f["problem"].is_null() && f["hasBold"] == true).map(|f| f["family"].as_str().unwrap().to_string()).collect();
    let Some(family) = ["Arial", "Segoe UI", "DejaVu Sans", "Helvetica Neue"].iter().find(|f| usable.iter().any(|u| u == *f)) else {
        eprintln!("no suitable font installed; skipped");
        return;
    };
    let st = call(&mut api, "codebook.setFont", json!({ "family": family }));
    assert_eq!(st["pdfFont"]["family"], *family);
    let out = call(&mut api, "export.codebook", json!({ "path": dir.path().join("cb.pdf"), "format": "pdf" }));
    assert!(out.get("warnings").is_none(), "{}", out);
    let pdf = std::fs::read(dir.path().join("cb.pdf")).unwrap();
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.contains("/FontFile2") && text.contains("<pdfuaid:part>1</pdfuaid:part>"));
    // The choice is saved with the project; clearing it goes back to the standard fonts.
    let reopened = call(&mut api, "project.open", json!({ "folder": dir.path().join("study") }));
    assert_eq!(reopened["pdfFont"]["family"], *family);
    call(&mut api, "codebook.setFont", json!({}));
    let out = call(&mut api, "export.codebook", json!({ "path": dir.path().join("cb2.pdf"), "format": "pdf" }));
    assert!(out["warnings"][0].as_str().unwrap().contains("Choosing a font installed on this computer"));
}

fn variable<'a>(state: &'a Value, name: &str) -> &'a Value {
    state["variables"].as_array().unwrap().iter().find(|v| v["name"] == name).unwrap_or_else(|| panic!("no variable {}", name))
}

#[test]
fn a_dictionary_template_describes_many_variables_at_once_and_carries_to_another_project() {
    let dir = tempfile::tempdir().unwrap();
    let mut api = Api::new();
    call(&mut api, "project.create", json!({ "folder": dir.path().join("study"), "name": "Templates", "path": fixture("wave1.csv") }));

    // A template written from the data, read straight back, changes nothing.
    let blank = dir.path().join("blank-template.csv");
    call(&mut api, "template.write", json!({ "path": blank }));
    assert!(std::fs::read_to_string(&blank).unwrap().starts_with("Name,New name,Label,Level,Value labels,Missing values\n"));
    let p = call(&mut api, "template.plan", json!({ "path": blank }));
    assert_eq!(p["steps"].as_array().unwrap().len(), 0, "{}", p);
    assert!(api.call("template.apply", json!({ "path": blank })).unwrap_err().message.contains("changes nothing"));

    let t = dir.path().join("template.csv");
    std::fs::write(
        &t,
        "Name,Label,Level,Value labels,Missing values,New name\n\
         trust_*,,ordinal,1 = Strongly disagree; 2 = Disagree; 3 = Neither; 4 = Agree; 5 = Strongly agree,99 = Prefer not to answer,\n\
         sat_*,,ordinal,,99 = Prefer not to answer,\n\
         gender,Gender,nominal,1 = Woman; 2 = Man; 9 = Prefer not to say,9 = Prefer not to say,\n\
         comment,Any other comments,,,blank is a valid answer,open_comment\n\
         age,,,,blank is a valid answer,\n\
         unknown_*,x,,,,\n",
    )
    .unwrap();
    let p = call(&mut api, "template.plan", json!({ "path": t }));
    assert_eq!(p["unmatched"], json!(["row 7 (unknown_*)"]));
    assert_eq!(p["matched"][0]["vars"], json!(TRUST));
    assert!(p["notes"].as_array().unwrap().iter().any(|n| n.as_str().unwrap().contains("`age` is numeric, so a blank cannot be a valid answer")), "{}", p);
    // The five trust items share one value-label step and one missing-values step with the satisfaction items.
    let texts: Vec<String> = p["steps"].as_array().unwrap().iter().map(|s| s["text"].as_str().unwrap().to_string()).collect();
    assert_eq!(texts.iter().filter(|t| t.starts_with("Value labels for `trust_1`, `trust_2`")).count(), 1, "{:?}", texts);
    assert!(texts.iter().any(|t| t.starts_with("Missing values for `trust_1`") && t.contains("`sat_4`")), "{:?}", texts);

    let before = call(&mut api, "project.state", json!({}));
    let version = before["recipe"]["version"].as_u64().unwrap();
    let out = call(&mut api, "template.apply", json!({ "path": t }));
    let s = &out["state"];
    assert_eq!(s["recipe"]["version"].as_u64().unwrap(), version + 1, "one template is one recipe version");
    assert!(s["recipe"]["history"].as_array().unwrap().last().unwrap()["summary"].as_str().unwrap().contains("dictionary template template.csv"));
    assert_eq!(variable(s, "trust_3")["valueLabels"].as_array().unwrap().len(), 5);
    assert_eq!(variable(s, "trust_3")["level"], "ordinal");
    assert_eq!(variable(s, "sat_2")["missing"]["codes"][0]["value"], json!(99.0));
    assert_eq!(variable(s, "gender")["label"], "Gender");
    assert_eq!(variable(s, "open_comment")["missing"]["blank"], "valid");
    assert_eq!(variable(s, "age")["missing"]["blank"], "systemMissing");

    // The dictionary of this project is a template for another project made from the same kind of file.
    let dict = dir.path().join("dictionary.json");
    call(&mut api, "export.dictionary", json!({ "path": dict, "format": "json" }));
    let mut other = Api::new();
    call(&mut other, "project.create", json!({ "folder": dir.path().join("other"), "name": "Other", "path": fixture("wave1.csv") }));
    let p = call(&mut other, "template.plan", json!({ "path": dict }));
    assert!(p["unmatched"].as_array().unwrap().is_empty(), "{}", p);
    let s2 = call(&mut other, "template.apply", json!({ "path": dict }))["state"].clone();
    for v in s["variables"].as_array().unwrap() {
        let w = variable(&s2, v["name"].as_str().unwrap());
        for k in ["label", "level", "valueLabels", "missing", "originalName"] {
            assert_eq!(v[k], w[k], "{} of {}", k, v["name"]);
        }
    }
    // Applying it again changes nothing.
    assert_eq!(call(&mut other, "template.plan", json!({ "path": dict }))["steps"].as_array().unwrap().len(), 0);

    // So is its Excel export, which opens at the data: the template is its Variables sheet.
    let xlsx = dir.path().join("export.xlsx");
    call(&mut api, "export.xlsx", json!({ "path": xlsx, "confirm": true }));
    let mut third = Api::new();
    call(&mut third, "project.create", json!({ "folder": dir.path().join("third"), "name": "Third", "path": fixture("wave1.csv") }));
    let s3 = call(&mut third, "template.apply", json!({ "path": xlsx }))["state"].clone();
    for v in s["variables"].as_array().unwrap() {
        let w = variable(&s3, v["name"].as_str().unwrap());
        for k in ["label", "level", "valueLabels", "missing", "originalName"] {
            assert_eq!(v[k], w[k], "{} of {} from the Excel export", k, v["name"]);
        }
    }
}

#[test]
fn steps_from_another_project_are_matched_by_original_name_and_never_guessed() {
    let dir = tempfile::tempdir().unwrap();
    let (mut a, sa) = build_wave1(dir.path());
    let other = dir.path().join("study");
    let t4_a = var_id(&sa, "trust_4");

    // Project B comes from a file where trust_4 is called trust4, and has a step of its own.
    let mut b = Api::new();
    let sb = call(&mut b, "project.create", json!({ "folder": dir.path().join("b"), "name": "Wave 2 study", "path": fixture("wave2_renamed.csv") }));
    call(&mut b, "step.apply", json!({ "step": { "type": "relabel", "var": var_id(&sb, "age"), "label": "Age in years" } }));

    let p = call(&mut b, "recipe.adoptPlan", json!({ "path": other }))["plan"].clone();
    let src = p["sources"].as_array().unwrap().iter().find(|s| s["id"] == t4_a).unwrap();
    assert!(src["var"].is_null(), "trust_4 has no match by original name: {}", src);
    assert_eq!(src["used"], true);
    let outcome = |p: &Value, step: &str| p["steps"].as_array().unwrap().iter().find(|s| s["step"] == step).unwrap().clone();
    let s1 = outcome(&p, "s1");
    assert_eq!(s1["outcome"], "leftOut");
    assert!(s1["reason"].as_str().unwrap().contains("`trust_4`, which has no variable here"), "{}", s1);
    // The satisfaction score reads values the missing declarations and the reversal would have set.
    let s5 = outcome(&p, "s5");
    assert_eq!(s5["outcome"], "leftOut");
    assert!(s5["reason"].as_str().unwrap().contains("the values step s1 sets in"), "{}", s5);
    assert!(s5["reason"].as_str().unwrap().contains("step s3"), "{}", s5);
    // A reason names variables, never their internal IDs.
    for st in p["steps"].as_array().unwrap() {
        let reason = st["reason"].as_str().unwrap_or("");
        assert!(!reason.split(|c: char| !c.is_alphanumeric()).any(|w| w == t4_a), "{}", st);
    }
    // The speeder flag needs nothing that is missing.
    assert_eq!(outcome(&p, "s6")["outcome"], "added");

    // With trust4 chosen for trust_4, every step comes across, numbered after B's own step.
    let t4_b = var_id(&sb, "trust4");
    let args = json!({ "path": other, "mapping": { t4_a.clone(): t4_b } });
    let p = call(&mut b, "recipe.adoptPlan", args.clone())["plan"].clone();
    for st in p["steps"].as_array().unwrap() {
        assert_eq!(st["outcome"], "added", "{}", st);
    }
    assert_eq!(outcome(&p, "s1")["id"], "s2");
    let version = call(&mut b, "project.state", json!({}))["recipe"]["version"].as_u64().unwrap();
    let out = call(&mut b, "recipe.adopt", args);
    let s = &out["state"];
    assert_eq!(s["recipe"]["version"].as_u64().unwrap(), version + 1);
    assert_eq!(s["recipe"]["steps"].as_array().unwrap().len(), 7);
    let last = s["recipe"]["history"].as_array().unwrap().last().unwrap()["summary"].as_str().unwrap().to_string();
    assert!(last.contains("steps s2 to s7 from the recipe of the project \"Synthetic study\""), "{}", last);
    let reverse = s["recipe"]["steps"].as_array().unwrap().iter().find(|st| st["id"] == "s4").unwrap();
    assert!(reverse["note"].as_str().unwrap().starts_with("From step s3 of the recipe of the project \"Synthetic study\""), "{}", reverse);
    assert!(reverse["note"].as_str().unwrap().ends_with("Negatively worded items"));

    // The values are the ones a replay of the same recipe on the same file gives.
    let r = call(&mut a, "replay.start", json!({ "path": fixture("wave2_renamed.csv") }));
    assert_eq!(r["complete"], false);
    call(&mut a, "replay.decide", json!({ "decisions": { "mappings": [{ "id": t4_a, "column": "trust4" }] } }));
    call(&mut a, "replay.accept", json!({}));
    let (pa, pb) = (dir.path().join("a.csv"), dir.path().join("b.csv"));
    call(&mut a, "export.csv", json!({ "path": pa }));
    call(&mut b, "export.csv", json!({ "path": pb }));
    let (ra, rb) = (read_csv(&pa), read_csv(&pb));
    for name in ["trust_2", "sat_3", "trust", "satisfaction", "speeder"] {
        assert_eq!(column(&ra, name), column(&rb, name), "{}", name);
    }
    assert_eq!(column(&ra, "trust_4"), column(&rb, "trust4"));

    // A step chosen without the step that makes its input is left out and says which step to add.
    let p = call(&mut b, "recipe.adoptPlan", json!({ "path": other, "steps": ["s1", "s2"] }))["plan"].clone();
    assert_eq!(outcome(&p, "s4")["outcome"], "notChosen");
    let mut c = Api::new();
    call(&mut c, "project.create", json!({ "folder": dir.path().join("c"), "name": "C", "path": fixture("wave1.csv") }));
    let p = call(&mut c, "recipe.adoptPlan", json!({ "path": other.join("recipe.json"), "steps": ["s6"] }))["plan"].clone();
    assert_eq!(outcome(&p, "s6")["outcome"], "added");
    let e = c.call("recipe.adopt", json!({ "path": other, "steps": ["s99"] })).unwrap_err();
    assert!(e.message.contains("none of the chosen steps"), "{}", e.message);
}

#[test]
fn every_wave_keeps_the_recipe_version_that_cleaned_it_and_the_waves_combine() {
    let dir = tempfile::tempdir().unwrap();
    let (mut api, state) = build_wave1(dir.path());
    let v_in = state["recipe"]["version"].as_u64().unwrap();
    let first = dir.path().join("wave1-clean.csv");
    call(&mut api, "export.csv", json!({ "path": first }));
    let wave1 = read_csv(&first);

    // Wave 2 asks trust_2 on a 1 to 7 scale, so the reversal is skipped from now on.
    let reverse = state["recipe"]["steps"].as_array().unwrap().iter().find(|s| s["title"] == "Reverse code").unwrap()["id"].as_str().unwrap().to_string();
    call(&mut api, "replay.start", json!({ "path": fixture("wave2_scale7.csv") }));
    call(&mut api, "replay.decide", json!({ "decisions": { "skips": [{ "step": reverse, "reason": "asked on a 1 to 7 scale" }] } }));
    call(&mut api, "replay.accept", json!({}));

    let w = call(&mut api, "waves.list", json!({}));
    let list = w["waves"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["label"], "Wave 1");
    assert_eq!(list[0]["recipeVersion"].as_u64().unwrap(), v_in, "wave 1 keeps the version that cleaned it");
    assert_eq!(list[0]["current"], false);
    assert_eq!(list[1]["active"], true);
    assert_eq!(list[1]["current"], true);
    assert_eq!(list[0]["rows"], 200);

    // What changed since wave 1's version is listed before it is brought up to date.
    let ch = call(&mut api, "waves.changes", json!({ "id": "src1" }));
    assert!(ch["changes"].as_array().unwrap().iter().any(|c| c.as_str().unwrap().starts_with(&format!("Step {} is now skipped (asked on a 1 to 7 scale)", reverse))), "{}", ch);

    // Names are the person's to choose, and unique.
    call(&mut api, "waves.label", json!({ "id": "src1", "label": "Spring 2026" }));
    assert!(api.call("waves.label", json!({ "id": "src2", "label": "spring 2026" })).is_err());

    // The waves side by side, by variable ID.
    let c = call(&mut api, "waves.compare", json!({}));
    assert_eq!(c["waves"][0]["label"], "Spring 2026");
    let t2 = c["variables"].as_array().unwrap().iter().find(|v| v["name"] == "trust_2").unwrap();
    assert_eq!(t2["waves"].as_array().unwrap().len(), 2);
    assert!(t2["waves"][1]["shares"].as_array().unwrap().iter().any(|s| s["value"] == "7"), "{}", t2);

    // The combined file: wave 1's rows are as wave 1 was cleaned (trust_2 reversed), wave 2's as the current recipe.
    let out_path = dir.path().join("all-waves.csv");
    let out = call(&mut api, "waves.combine", json!({ "path": out_path }));
    let out = if out["needsConfirm"] == true { call(&mut api, "waves.combine", json!({ "path": out_path, "confirm": true })) } else { out };
    let all = read_csv(&out_path);
    assert_eq!(all[0][0], "wave");
    let n2 = out["rows"].as_u64().unwrap() as usize - 200;
    let wave_col = column(&all, "wave");
    assert_eq!(wave_col.iter().filter(|w| *w == "Spring 2026").count(), 200);
    assert_eq!(wave_col.iter().filter(|w| *w == "Wave 2").count(), n2);
    for name in ["RespondentID", "trust_2", "trust", "satisfaction", "speeder"] {
        assert_eq!(&column(&all, name)[..200], &column(&wave1, name)[..], "{}", name);
    }
    let src2 = read_csv(Path::new(&fixture("wave2_scale7.csv")));
    assert_eq!(&column(&all, "trust_2")[200..], &column(&src2, "trust_2")[..], "wave 2 is not reversed");
    let dict: Value = serde_json::from_str(&std::fs::read_to_string(out["files"][1].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(dict["variables"][0]["name"], "wave");

    // Brought up to date, wave 1 follows the current recipe: its trust_2 is no longer reversed.
    let w = call(&mut api, "waves.update", json!({ "id": "src1" }));
    assert_eq!(w["waves"][0]["current"], true);
    call(&mut api, "waves.combine", json!({ "path": out_path, "confirm": true }));
    let all = read_csv(&out_path);
    let src1 = read_csv(Path::new(&fixture("wave1.csv")));
    assert_eq!(&column(&all, "trust_2")[..200], &column(&src1, "trust_2")[..]);
    // The project remembers it.
    let mut again = Api::new();
    call(&mut again, "project.open", json!({ "folder": dir.path().join("study") }));
    let w = call(&mut again, "waves.list", json!({}));
    assert_eq!(w["waves"][0]["label"], "Spring 2026");
    assert_eq!(w["waves"][0]["current"], true);
}

/// The specification's acceptance test, against R itself: an R script written by hand (not the exported one) reads
/// the source, applies the scenario's rules in base R, and computes counts, summaries, frequencies and the scale
/// scores; every number must equal the profile and the exported scores.
#[test]
fn profile_counts_and_scale_scores_match_r() {
    let Some(rscript) = rscript() else {
        eprintln!("Rscript not found (set PRISMCODEBOOK_RSCRIPT); the comparison with R was not run");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let (mut api, state) = build_wave1(dir.path());
    let script = r#"
d <- read.csv("wave1.csv", colClasses = "character", na.strings = character(0))
items <- c("trust_1","trust_2","trust_3","trust_4","trust_5","sat_1","sat_2","sat_3","sat_4")
num <- function(x) { x[x == ""] <- NA; as.numeric(x) }
rows <- list()
add <- function(v, stat, value) rows[[length(rows) + 1]] <<- data.frame(variable = v, stat = stat, value = format(value, digits = 17))
vals <- list()
for (v in c("duration_sec", "age", "gender", "attn_check", items)) {
  x <- num(d[[v]])
  sys <- is.na(x)
  decl <- if (v %in% items) !sys & x == 99 else rep(FALSE, length(x))
  valid <- x[!sys & !decl]
  if (v %in% c("trust_2", "trust_4", "sat_3")) valid <- 6 - valid
  vals[[v]] <- ifelse(sys | decl, NA, if (v %in% c("trust_2", "trust_4", "sat_3")) 6 - x else x)
  add(v, "valid", length(valid)); add(v, "declaredMissing", sum(decl)); add(v, "systemMissing", sum(sys))
  add(v, "mean", mean(valid)); add(v, "sd", sd(valid)); add(v, "min", min(valid)); add(v, "max", max(valid))
  q <- quantile(valid, c(0.25, 0.5, 0.75), type = 7, names = FALSE)
  add(v, "q1", q[1]); add(v, "median", q[2]); add(v, "q3", q[3])
  if (v %in% c("gender", items)) { t <- table(valid); for (k in names(t)) add(v, paste0("freq:", as.numeric(k)), t[[k]]) }
}
score <- function(its, need) { m <- do.call(cbind, vals[its]); n <- rowSums(!is.na(m)); s <- rowMeans(m, na.rm = TRUE); s[n < need] <- NA; s }
sc <- data.frame(trust = score(items[1:5], 4), satisfaction = score(items[6:9], 3))
for (v in names(sc)) {
  x <- sc[[v]]; valid <- x[!is.na(x)]
  add(v, "valid", length(valid)); add(v, "systemMissing", sum(is.na(x))); add(v, "mean", mean(valid)); add(v, "sd", sd(valid))
  q <- quantile(valid, c(0, 0.25, 0.5, 0.75, 1), type = 7, names = FALSE)
  add(v, "min", q[1]); add(v, "q1", q[2]); add(v, "median", q[3]); add(v, "q3", q[4]); add(v, "max", q[5])
}
write.csv(do.call(rbind, rows), "stats-from-r.csv", row.names = FALSE)
write.csv(sc, "scores-from-r.csv", row.names = FALSE, na = "")
"#;
    let work = dir.path().join("rstats");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::copy(fixture("wave1.csv"), work.join("wave1.csv")).unwrap();
    std::fs::write(work.join("stats.R"), script).unwrap();
    let out = std::process::Command::new(&rscript).arg("stats.R").current_dir(&work).output().unwrap();
    assert!(out.status.success(), "R failed: {}", String::from_utf8_lossy(&out.stderr));

    let close = |a: f64, b: f64| (a - b).abs() <= 1e-12 * a.abs().max(1.0);
    let stats = read_csv(&work.join("stats-from-r.csv"));
    let fp = call(&mut api, "profile.file", json!({}));
    let mut checked = 0;
    for row in &stats[1..] {
        let (v, stat, value) = (&row[0], &row[1], row[2].trim().parse::<f64>().unwrap());
        let p = fp["variables"].as_array().unwrap().iter().find(|p| p["id"] == var_id(&state, v)).unwrap_or_else(|| panic!("no profile for {}", v));
        let ours = if let Some(k) = stat.strip_prefix("freq:") {
            p["freqs"].as_array().unwrap().iter().find(|f| f["kind"] == "valid" && f["value"].as_str().unwrap().parse::<f64>().ok() == k.parse::<f64>().ok()).map(|f| f["count"].as_f64().unwrap()).unwrap_or(0.0)
        } else if ["valid", "declaredMissing", "systemMissing"].contains(&stat.as_str()) {
            p[stat.as_str()].as_f64().unwrap()
        } else {
            p["summary"][stat.as_str()].as_f64().unwrap_or_else(|| panic!("{} has no {}: {}", v, stat, p["summary"]))
        };
        assert!(close(ours, value), "{} {}: {} in Prism Codebook, {} in R", v, stat, ours, value);
        checked += 1;
    }
    assert!(checked > 150, "only {} numbers compared", checked);
    eprintln!("{} profile numbers equal R's", checked);

    // Each row's scores, including rows with too few answered items.
    let ours_path = dir.path().join("ours.csv");
    call(&mut api, "export.csv", json!({ "path": ours_path }));
    let ours = read_csv(&ours_path);
    let theirs = read_csv(&work.join("scores-from-r.csv"));
    for name in ["trust", "satisfaction"] {
        let (a, b) = (column(&ours, name), column(&theirs, name));
        assert_eq!(a.len(), b.len());
        assert!(b.iter().any(|x| x.is_empty()), "some rows of {} have too few items", name);
        for (r, (x, y)) in a.iter().zip(&b).enumerate() {
            let same = x == y || matches!((x.parse::<f64>(), y.parse::<f64>()), (Ok(p), Ok(q)) if close(p, q));
            assert!(same, "row {} of {}: {} in Prism Codebook, {} in R", r + 1, name, x, y);
        }
    }
}

#[test]
fn declaring_missing_codes_counts_rows_and_values_apart() {
    let dir = tempfile::tempdir().unwrap();
    let mut api = Api::new();
    let s = call(&mut api, "project.create", json!({ "folder": dir.path().join("study"), "name": "Counts", "path": fixture("wave1.csv") }));
    let items = [&TRUST[..], &SAT[..]].concat();
    let src = read_csv(Path::new(&fixture("wave1.csv")));
    let cols: Vec<Vec<String>> = items.iter().map(|n| column(&src, n)).collect();
    let values = cols.iter().flatten().filter(|x| *x == "99").count();
    let rows = (0..cols[0].len()).filter(|r| cols.iter().any(|c| c[*r] == "99")).count();
    assert!(rows < values, "some respondents gave 99 more than once");
    let p = call(&mut api, "step.preview", json!({ "step": { "type": "setMissing", "vars": ids(&s, &items), "codes": [{ "value": 99, "meaning": "Prefer not to answer" }] } }));
    assert_eq!(p["rowsAffected"], rows);
    assert!(p["outcome"]["summary"].as_str().unwrap().contains(&format!("{} values now count as declared missing", values)), "{}", p);
}

#[test]
fn skipped_questions_keep_their_reason_and_no_value_changes() {
    let dir = tempfile::tempdir().unwrap();
    // Employed (1) people are asked about their job; others (2) skip it. Row 5 answered although the rule says it was
    // skipped, row 6 did not say whether they are employed, and row 2 left one question blank.
    let wave1 = dir.path().join("w1.csv");
    std::fs::write(&wave1, "pid,employed,job_sat,job_hours
p1,1,4,40
p2,1,,38
p3,2,,
p4,2,,
p5,2,3,
p6,,,
").unwrap();
    let mut api = Api::new();
    let s = call(&mut api, "project.create", json!({ "folder": dir.path().join("study"), "name": "Skips", "path": wave1 }));
    let before = dir.path().join("before.csv");
    call(&mut api, "export.csv", json!({ "path": before }));
    let vars = ids(&s, &["job_sat", "job_hours"]);
    let step = json!({ "type": "markSkipped", "vars": vars, "reason": "Not asked: not employed", "rule": "employed == 2" });

    let p = call(&mut api, "step.preview", json!({ "step": step }));
    assert_eq!((p["ok"].as_bool(), p["changedValues"].as_u64(), p["rowsAffected"].as_u64()), (Some(true), Some(0), Some(3)), "{}", p);
    assert_eq!(p["samples"][0]["after"], "blank: Not asked: not employed");
    let w = p["warnings"].to_string();
    assert!(w.contains("Some rows where employed == 2 have an answer anyway: job_sat (1 row).") && w.contains("could not be decided for 2 blanks"), "{}", w);

    call(&mut api, "step.apply", json!({ "step": step }));
    let prof = |api: &mut Api, name: &str| -> Value { call(api, "profile.file", json!({}))["variables"].as_array().unwrap().iter().find(|v| v["name"] == name).unwrap()["missingReasons"].clone() };
    assert_eq!(prof(&mut api, "job_sat"), json!([["Not asked: not employed", 2]]));
    assert_eq!(prof(&mut api, "job_hours"), json!([["Not asked: not employed", 3]]));

    // Every other blank: those with a reason keep it.
    let out = call(&mut api, "step.apply", json!({ "step": { "type": "markSkipped", "vars": vars, "reason": "No answer" } }));
    assert!(out["outcome"]["warnings"].to_string().contains("5 blanks already had a reason"), "{}", out["outcome"]);
    assert_eq!(prof(&mut api, "job_sat"), json!([["No answer", 2], ["Not asked: not employed", 2]]));

    // No value changed.
    let after = dir.path().join("after.csv");
    call(&mut api, "export.csv", json!({ "path": after }));
    assert_eq!(std::fs::read(&before).unwrap(), std::fs::read(&after).unwrap());

    // The exports explain it, and a format that cannot hold reasons says so.
    call(&mut api, "export.all", json!({}));
    let exports = dir.path().join("study").join("exports");
    let cb = std::fs::read_to_string(exports.join("codebook.html")).unwrap();
    assert!(cb.contains("Why rows are blank: No answer (2); Not asked: not employed (2)."), "{}", cb);
    for (cmd, file) in [("export.spss", "x.sav"), ("export.stata", "x.dta"), ("export.xlsx", "x.xlsx")] {
        let l = call(&mut api, cmd, json!({ "path": dir.path().join(file) }));
        assert!(l["losses"].to_string().contains("reason"), "{}: {}", cmd, l);
    }
    let r = dir.path().join("recipe.R");
    call(&mut api, "export.r", json!({ "path": r }));
    assert!(std::fs::read_to_string(&r).unwrap().contains("Not asked: not employed"));

    // A blank recoded to a value loses its reason; a recoded copy keeps the reasons of the blanks that stay.
    let st = call(&mut api, "project.state", json!({}));
    call(&mut api, "step.apply", json!({ "step": { "type": "recode", "var": var_id(&st, "job_sat"), "rules": [{ "from": { "match": "values", "values": [4] }, "to": { "to": "value", "value": 5 } }], "otherwise": "copy", "into": { "name": "sat2" } } }));
    assert_eq!(prof(&mut api, "sat2"), json!([["No answer", 2], ["Not asked: not employed", 2]]));
    call(&mut api, "step.apply", json!({ "step": { "type": "recode", "var": var_id(&st, "job_hours"), "rules": [{ "from": { "match": "systemMissing" }, "to": { "to": "value", "value": 0 } }], "otherwise": "copy" } }));
    assert_eq!(prof(&mut api, "job_hours"), json!([]));

    // The recipe marks the next wave by the same rule.
    let recipe = dir.path().join("recipe.json");
    call(&mut api, "recipe.export", json!({ "path": recipe }));
    let wave2 = dir.path().join("w2.csv");
    std::fs::write(&wave2, "pid,employed,job_sat,job_hours
q1,2,,
q2,1,5,20
q3,2,,
q4,2,,
").unwrap();
    let mut next = Api::new();
    call(&mut next, "replay.start", json!({ "path": wave2, "recipePath": recipe }));
    call(&mut next, "replay.accept", json!({ "folder": dir.path().join("study2") }));
    assert_eq!(prof(&mut next, "job_sat"), json!([["Not asked: not employed", 3]]));
}
