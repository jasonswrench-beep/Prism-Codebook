//! Editing, moving, undoing and redoing steps, through the command layer the window uses.

use prismcodebook_api::Api;
use serde_json::{json, Value};
use std::path::Path;

fn fixture(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures").join(name).display().to_string()
}

fn call(api: &mut Api, cmd: &str, args: Value) -> Value {
    api.call(cmd, args).unwrap_or_else(|e| panic!("{} failed: {}", cmd, e.message))
}

fn refused(api: &mut Api, cmd: &str, args: Value) -> String {
    let before = call(api, "project.state", json!({}));
    let e = api.call(cmd, args).expect_err("should be refused").message;
    assert_eq!(before, call(api, "project.state", json!({})), "a refused change leaves everything as it was");
    e
}

fn id(state: &Value, name: &str) -> String {
    state["variables"].as_array().unwrap().iter().find(|v| v["name"] == name).unwrap_or_else(|| panic!("no variable {}", name))["id"].as_str().unwrap().to_string()
}

fn apply(api: &mut Api, step: Value) -> Value {
    call(api, "step.apply", json!({ "step": step }))["state"].clone()
}

fn csv(api: &mut Api, dir: &Path) -> Vec<u8> {
    let p = dir.join("check.csv");
    call(api, "export.csv", json!({ "path": p }));
    std::fs::read(p).unwrap()
}

fn order(state: &Value) -> Vec<String> {
    state["recipe"]["steps"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap().to_string()).collect()
}

/// Missing codes (s1), reversal (s2), score (s3), flag (s4), exclusion (s5).
fn study(dir: &Path) -> (Api, Value) {
    let mut api = Api::new();
    let s = call(&mut api, "project.create", json!({ "folder": dir.join("study"), "name": "Study", "path": fixture("wave1.csv") }));
    let t: Vec<String> = (1..=5).map(|k| id(&s, &format!("trust_{}", k))).collect();
    apply(&mut api, json!({ "type": "setMissing", "vars": t, "codes": [{ "value": 99, "meaning": "Prefer not to answer" }] }));
    apply(&mut api, json!({ "type": "reverseCode", "vars": [t[1], t[3]], "min": 1, "max": 5 }));
    apply(&mut api, json!({ "type": "scaleScore", "name": "trust", "label": "Trust", "items": t, "method": "mean", "minAnswered": 5 }));
    apply(&mut api, json!({ "type": "flag", "name": "speeder", "rule": "duration_sec < 120" }));
    let s = apply(&mut api, json!({ "type": "excludeFlagged", "flag": "s4.1" }));
    (api, s)
}

#[test]
fn an_edited_step_gives_the_same_data_as_having_made_it_that_way() {
    let dir = tempfile::tempdir().unwrap();
    let (mut api, _) = study(dir.path());
    let o = call(&mut api, "step.open", json!({ "id": "s4" }));
    assert_eq!(o["step"]["rule"], "duration_sec < 120", "the rule is shown with names");
    assert_eq!(o["rows"], 200, "the rows as they are before the step, not after the exclusion");
    assert!(!o["variables"].as_array().unwrap().iter().any(|v| v["name"] == "speeder"));

    // Preview says what the final data become, and changes nothing.
    let mut step = o["step"].clone();
    step["rule"] = json!("duration_sec < 300");
    let before = csv(&mut api, dir.path());
    let p = call(&mut api, "step.preview", json!({ "id": "s4", "step": step }));
    assert_eq!(p["ok"], true, "{}", p);
    let fast = std::fs::read_to_string(fixture("wave1.csv")).unwrap().lines().skip(1).filter(|l| l.split(',').nth(1).unwrap().parse::<f64>().unwrap() < 300.0).count();
    assert!(fast > 7);
    assert_eq!((p["effect"]["rowsBefore"].as_u64().unwrap(), p["effect"]["rowsAfter"].as_u64().unwrap() as usize), (193, 200 - fast));
    assert_eq!(p["effect"]["changed"], json!([]));
    assert_eq!(csv(&mut api, dir.path()), before);

    let r = call(&mut api, "step.edit", json!({ "id": "s4", "step": step, "note": "Five minutes after the pilot" }));
    assert_eq!(r["state"]["rows"], 200 - fast);
    assert_eq!(r["state"]["recipe"]["steps"][3]["note"], "Five minutes after the pilot");
    assert_eq!(order(&r["state"]), ["s1", "s2", "s3", "s4", "s5"]);
    let h = r["state"]["recipe"]["history"].as_array().unwrap().last().unwrap()["summary"].to_string();
    assert!(h.contains("Changed step s4") && h.contains("duration_sec < 300") && h.contains("instead of") && h.contains("duration_sec < 120"), "{}", h);
    let edited = csv(&mut api, dir.path());

    let dir2 = tempfile::tempdir().unwrap();
    let mut other = Api::new();
    let s = call(&mut other, "project.create", json!({ "folder": dir2.path().join("study"), "name": "Study", "path": fixture("wave1.csv") }));
    let t: Vec<String> = (1..=5).map(|k| id(&s, &format!("trust_{}", k))).collect();
    apply(&mut other, json!({ "type": "setMissing", "vars": t, "codes": [{ "value": 99, "meaning": "Prefer not to answer" }] }));
    apply(&mut other, json!({ "type": "reverseCode", "vars": [t[1], t[3]], "min": 1, "max": 5 }));
    apply(&mut other, json!({ "type": "scaleScore", "name": "trust", "label": "Trust", "items": t, "method": "mean", "minAnswered": 5 }));
    apply(&mut other, json!({ "type": "flag", "name": "speeder", "rule": "duration_sec < 300" }));
    apply(&mut other, json!({ "type": "excludeFlagged", "flag": "s4.1" }));
    assert_eq!(csv(&mut other, dir2.path()), edited);

    // An edit early in the recipe reaches the score made later.
    let mut score = call(&mut api, "step.open", json!({ "id": "s2" }))["step"].clone();
    score["vars"] = json!([t[1]]);
    let p = call(&mut api, "step.preview", json!({ "id": "s2", "step": score }));
    let names: Vec<&str> = p["effect"]["changed"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["trust_4", "trust"]);

    assert!(refused(&mut api, "step.edit", json!({ "id": "s4", "step": step, "note": "Five minutes after the pilot" })).contains("nothing was changed"));
    assert!(refused(&mut api, "step.edit", json!({ "id": "s4", "step": { "type": "toText", "var": t[0] } })).contains("different kind"));
    assert!(refused(&mut api, "step.edit", json!({ "id": "s9", "step": step })).contains("no step s9"));
}

#[test]
fn created_variables_keep_their_ids_when_the_step_is_edited() {
    let dir = tempfile::tempdir().unwrap();
    let mut api = Api::new();
    let s = call(&mut api, "project.create", json!({ "folder": dir.path().join("study"), "name": "Ids", "path": fixture("wave1.csv") }));
    let sat: Vec<String> = (1..=4).map(|k| id(&s, &format!("sat_{}", k))).collect();
    apply(&mut api, json!({ "type": "setMissing", "vars": sat, "codes": [{ "value": 99 }] }));
    let rev = |v: Value| json!({ "type": "reverseCode", "vars": v, "min": 1, "max": 5, "intoSuffix": "_r" });
    let s = apply(&mut api, rev(json!([sat[0], sat[1], sat[2]])));
    let third = id(&s, "sat_3_r");
    assert_eq!(third, "s2.3");
    let s = apply(&mut api, json!({ "type": "compute", "name": "twice", "formula": "sat_3_r * 2" }));
    let twice = id(&s, "twice");
    let before = csv(&mut api, dir.path());
    let col = |b: &[u8], n: &str| -> Vec<String> {
        let t = String::from_utf8(b.to_vec()).unwrap();
        let rows = prismcodebook_io::csv::parse(&t, ',');
        let k = rows[0].iter().position(|h| h == n).unwrap();
        rows[1..].iter().filter(|r| r.len() > 1).map(|r| r[k].clone()).collect()
    };

    // Dropping the second item must not make the formula read another item in place of the third.
    let r = call(&mut api, "step.edit", json!({ "id": "s2", "step": rev(json!([sat[2], sat[0]])) }));
    assert_eq!(id(&r["state"], "sat_3_r"), third);
    assert_eq!(id(&r["state"], "twice"), twice);
    assert_eq!(r["effect"]["removed"], json!(["sat_2_r"]));
    assert_eq!(r["effect"]["changed"], json!([]));
    let after = csv(&mut api, dir.path());
    assert_eq!(col(&before, "twice"), col(&after, "twice"));

    // A number an edit took away is not given to another variable, even after reopening.
    call(&mut api, "project.open", json!({ "folder": dir.path().join("study") }));
    let r = call(&mut api, "step.edit", json!({ "id": "s2", "step": rev(json!([sat[2]])) }));
    assert_eq!(id(&r["state"], "sat_3_r"), third);
    let r = call(&mut api, "step.edit", json!({ "id": "s2", "step": rev(json!([sat[2], sat[3]])) }));
    assert_eq!(id(&r["state"], "sat_4_r"), "s2.4");

    // Taking away what a later step reads is refused, by name.
    let e = refused(&mut api, "step.edit", json!({ "id": "s2", "step": rev(json!([sat[3]])) }));
    assert!(e.contains("step s3 (Compute") && e.contains("`sat_3_r` would not be there"), "{}", e);
    let p = call(&mut api, "step.preview", json!({ "id": "s2", "step": rev(json!([sat[3]])) }));
    assert_eq!((&p["ok"], &p["error"]), (&json!(false), &json!(e)));
}

#[test]
fn a_moved_step_runs_in_its_new_place_and_asks_when_data_change() {
    let dir = tempfile::tempdir().unwrap();
    let (mut api, s) = study(dir.path());
    let start = csv(&mut api, dir.path());

    // The exclusion needs the flag, and the reversal needs 99 declared missing first.
    let e = refused(&mut api, "step.move", json!({ "id": "s5", "to": 2 }));
    assert!(e.contains("step s5 (Exclude flagged rows) would stop") && e.contains("`speeder` would not be there"), "{}", e);
    let e = refused(&mut api, "step.move", json!({ "id": "s2", "to": 0 }));
    assert!(e.contains("step s2") && e.contains("response scale changed"), "{}", e);
    refused(&mut api, "step.move", json!({ "id": "s2", "to": 1 }));
    refused(&mut api, "step.move", json!({ "id": "s2", "to": 5 }));

    // Moving the flag to the start changes no value.
    let r = call(&mut api, "step.move", json!({ "id": "s4", "to": 0 }));
    assert!(r["needsConfirm"].is_null());
    assert_eq!(order(&r["state"]), ["s4", "s1", "s2", "s3", "s5"]);

    // Scoring before reversing changes the score, so it is shown first and kept only on confirmation.
    let r = call(&mut api, "step.move", json!({ "id": "s3", "to": 2 }));
    assert_eq!(r["needsConfirm"], true);
    let c = r["effect"]["changed"].as_array().unwrap();
    assert_eq!(c.len(), 1);
    assert_eq!(c[0]["name"], "trust");
    assert_eq!(order(&call(&mut api, "project.state", json!({}))), ["s4", "s1", "s2", "s3", "s5"], "nothing moved yet");
    let r = call(&mut api, "step.move", json!({ "id": "s3", "to": 2, "confirm": true }));
    assert_eq!(order(&r["state"]), ["s4", "s1", "s3", "s2", "s5"]);
    assert_ne!(csv(&mut api, dir.path()), start);

    // The order survives reopening, and two undos bring back the first data exactly.
    let o = call(&mut api, "project.open", json!({ "folder": dir.path().join("study") }));
    assert_eq!(order(&o), ["s4", "s1", "s3", "s2", "s5"]);
    call(&mut api, "recipe.undo", json!({}));
    let u = call(&mut api, "recipe.undo", json!({}));
    assert_eq!(order(&u["state"]), order(&s));
    assert_eq!(csv(&mut api, dir.path()), start);
}

#[test]
fn undo_and_redo_walk_the_changes_and_keep_the_record() {
    let dir = tempfile::tempdir().unwrap();
    let (mut api, s) = study(dir.path());
    let full = csv(&mut api, dir.path());
    let v = s["recipe"]["version"].as_u64().unwrap();
    assert!(s["recipe"]["undo"].as_str().unwrap().starts_with("Added step s5"));
    assert!(s["recipe"]["redo"].is_null());

    // Back to the import, one change at a time, then forward again.
    let mut st = s.clone();
    for k in (0..5).rev() {
        st = call(&mut api, "recipe.undo", json!({}))["state"].clone();
        assert_eq!(order(&st).len(), k);
    }
    assert!(st["recipe"]["undo"].is_null(), "the import is not a change to undo");
    assert!(refused(&mut api, "recipe.undo", json!({})).contains("nothing to undo"));
    assert_eq!(st["rows"], 200);
    // It also works after closing the project.
    call(&mut api, "project.open", json!({ "folder": dir.path().join("study") }));
    for _ in 0..5 {
        st = call(&mut api, "recipe.redo", json!({}))["state"].clone();
    }
    assert_eq!(csv(&mut api, dir.path()), full);
    assert!(refused(&mut api, "recipe.redo", json!({})).contains("nothing to redo"));
    // Every version stays on record.
    assert_eq!(st["recipe"]["version"].as_u64().unwrap(), v + 10);
    let h = st["recipe"]["history"].as_array().unwrap();
    assert_eq!(h.len() as u64, v + 10);
    assert!(h[v as usize]["summary"].as_str().unwrap().starts_with(&format!("Undid version {}: Added step s5", v)));

    // Removing and noting are changes too. A new change ends what could be redone.
    call(&mut api, "step.note", json!({ "id": "s1", "note": "Codebook p. 4" }));
    let st = call(&mut api, "step.remove", json!({ "id": "s5" }));
    assert_eq!(st["rows"], 200);
    let st = call(&mut api, "recipe.undo", json!({}))["state"].clone();
    assert_eq!((&st["rows"], &st["recipe"]["steps"][0]["note"]), (&json!(193), &json!("Codebook p. 4")));
    let st = call(&mut api, "recipe.undo", json!({}))["state"].clone();
    assert!(st["recipe"]["steps"][0]["note"].is_null());
    assert!(!st["recipe"]["redo"].is_null());
    let age = id(&st, "age");
    let st = apply(&mut api, json!({ "type": "relabel", "var": age, "label": "Age in years" }));
    assert!(st["recipe"]["redo"].is_null());
}

#[test]
fn a_step_number_is_never_used_for_another_step() {
    let dir = tempfile::tempdir().unwrap();
    let (mut api, s) = study(dir.path());
    let add = |api: &mut Api, n: &str| {
        let s = apply(api, json!({ "type": "compute", "name": n, "formula": "age + 1" }));
        order(&s).last().unwrap().clone()
    };
    call(&mut api, "recipe.undo", json!({}));
    assert_eq!(add(&mut api, "a"), "s6", "s5 was undone, and its number stays its own");
    call(&mut api, "step.remove", json!({ "id": "s6" }));
    call(&mut api, "project.open", json!({ "folder": dir.path().join("study") }));
    assert_eq!(add(&mut api, "b"), "s7");
    assert_eq!(id(&s, "speeder"), "s4.1");
}

#[test]
fn replay_decisions_are_not_undone_and_a_replay_in_progress_protects_the_recipe() {
    let dir = tempfile::tempdir().unwrap();
    let (mut api, s) = study(dir.path());
    let t4 = id(&s, "trust_4");
    call(&mut api, "replay.start", json!({ "path": fixture("wave2_renamed.csv") }));
    let e = api.call("step.remove", json!({ "id": "s5" })).unwrap_err().message;
    assert!(e.contains("a replay of this recipe is in progress"), "{}", e);
    assert!(api.call("recipe.undo", json!({})).is_err());
    call(&mut api, "replay.decide", json!({ "decisions": { "mappings": [{ "id": t4, "column": "trust4" }] } }));
    call(&mut api, "replay.accept", json!({}));
    let e = refused(&mut api, "recipe.undo", json!({}));
    assert!(e.contains("decisions made when a new file was accepted") && e.contains("trust4"), "{}", e);

    // A change made after it is undone as usual, and the first wave keeps its own version throughout.
    let mut step = call(&mut api, "step.open", json!({ "id": "s4" }))["step"].clone();
    step["rule"] = json!("duration_sec < 300");
    call(&mut api, "step.edit", json!({ "id": "s4", "step": step }));
    call(&mut api, "step.move", json!({ "id": "s4", "to": 0 }));
    let c = call(&mut api, "waves.changes", json!({ "id": "src1" }))["changes"].to_string();
    assert!(c.contains("Step s4 was changed") && c.contains("The steps run in another order: s4, s1, s2, s3, s5."), "{}", c);
    let w = call(&mut api, "waves.list", json!({}));
    assert_eq!(w["waves"][0]["rows"], 193);
    call(&mut api, "recipe.undo", json!({}));
    call(&mut api, "recipe.undo", json!({}));
    refused(&mut api, "recipe.undo", json!({}));
}

#[test]
fn a_skipped_step_runs_again_once_it_is_edited() {
    let dir = tempfile::tempdir().unwrap();
    let (mut api, _) = study(dir.path());
    call(&mut api, "replay.start", json!({ "path": fixture("wave2_scale7.csv") }));
    call(&mut api, "replay.decide", json!({ "decisions": { "skips": [{ "step": "s2", "reason": "Now 1 to 7" }] } }));
    let s = call(&mut api, "replay.accept", json!({}));
    assert_eq!(s["recipe"]["steps"][1]["status"]["state"], "skipped");
    let e = refused(&mut api, "recipe.undo", json!({}));
    assert!(e.contains("step s2 (Reverse code) would not run on the current file"), "{}", e);
    let mut step = call(&mut api, "step.open", json!({ "id": "s2" }))["step"].clone();
    step["max"] = json!(7);
    let r = call(&mut api, "step.edit", json!({ "id": "s2", "step": step }));
    assert_eq!(r["state"]["recipe"]["steps"][1]["status"]["state"], "active");
    assert!(r["state"]["recipe"]["history"].as_array().unwrap().last().unwrap()["summary"].as_str().unwrap().contains("no longer skipped"));
}

#[test]
fn a_project_started_from_a_recipe_undoes_only_its_own_changes() {
    let dir = tempfile::tempdir().unwrap();
    let (mut api, _) = study(dir.path());
    let recipe = dir.path().join("recipe.json");
    call(&mut api, "recipe.export", json!({ "path": recipe }));
    let mut other = Api::new();
    call(&mut other, "replay.start", json!({ "path": fixture("wave2.csv"), "recipePath": recipe }));
    let s = call(&mut other, "replay.accept", json!({ "folder": dir.path().join("second") }));
    assert!(s["recipe"]["undo"].is_null(), "the earlier versions are in the other project");
    let s = call(&mut other, "step.remove", json!({ "id": "s5" }));
    assert!(s["recipe"]["undo"].as_str().unwrap().starts_with("Removed step s5"));
    assert_eq!(order(&call(&mut other, "recipe.undo", json!({}))["state"]).len(), 5);
}
