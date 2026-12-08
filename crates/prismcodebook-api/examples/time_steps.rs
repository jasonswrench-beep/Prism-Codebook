//! Times the commands the window uses on a large project: opening it, a page of the grid, a step preview, applying
//! steps, the file profile and the canonical CSV export.
//!
//!     cargo run --release -p prismcodebook-api --example time_steps -- <project folder or data file> [work folder]
//!
//! With a data file, a project is made from it in the work folder first (which must be new or empty).

use prismcodebook_api::Api;
use serde_json::{json, Value};
use std::time::Instant;

fn timed(api: &mut Api, what: &str, cmd: &str, args: Value) -> Value {
    let t = Instant::now();
    let out = api.call(cmd, args).unwrap_or_else(|e| panic!("{}: {}", cmd, e.message));
    println!("{:<44} {:>8.2} s", what, t.elapsed().as_secs_f64());
    out
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = args.first().expect("give a project folder or a data file");
    let mut api = Api::new();
    let state = if std::path::Path::new(path).join("project.json").exists() {
        timed(&mut api, "open the project", "project.open", json!({ "folder": path }))
    } else {
        let work = args.get(1).expect("give a work folder for the new project");
        timed(&mut api, "import preview of the file", "import.preview", json!({ "path": path }));
        timed(&mut api, "make a project from the file", "project.create", json!({ "folder": work, "name": "Timing", "path": path }))
    };
    let vars = state["variables"].as_array().unwrap();
    let numeric: Vec<String> = vars.iter().filter(|v| v["type"] == "numeric").map(|v| v["id"].as_str().unwrap().to_string()).take(20).collect();
    println!("{} rows, {} variables, {} steps", state["rows"], vars.len(), state["recipe"]["steps"].as_array().unwrap().len());
    timed(&mut api, "a page of the grid (rows 50,000 to 50,100)", "data.page", json!({ "start": 50000, "count": 100 }));
    let missing = json!({ "type": "setMissing", "vars": numeric, "codes": [{ "value": 99 }] });
    timed(&mut api, "preview: missing codes on 20 variables", "step.preview", json!({ "step": missing }));
    timed(&mut api, "apply it", "step.apply", json!({ "step": missing }));
    let score = json!({ "type": "scaleScore", "name": "timing_score", "items": numeric[..10], "method": "mean", "minAnswered": 8 });
    timed(&mut api, "preview: a scale score of 10 items", "step.preview", json!({ "step": score }));
    timed(&mut api, "apply it", "step.apply", json!({ "step": score }));
    let flag = json!({ "type": "flag", "name": "timing_flag", "rule": "timing_score < 2" });
    timed(&mut api, "preview: a flag by rule", "step.preview", json!({ "step": flag }));
    timed(&mut api, "apply it", "step.apply", json!({ "step": flag }));
    timed(&mut api, "profile of one variable", "variable.profile", json!({ "id": numeric[0] }));
    timed(&mut api, "profile of the file", "profile.file", json!({}));
    let out = std::env::temp_dir().join("prismcodebook-timing.csv");
    timed(&mut api, "canonical CSV export", "export.csv", json!({ "path": out }));
    // Leave the project as it was.
    let now = api.call("project.state", json!({})).unwrap();
    let ids: Vec<String> = now["recipe"]["steps"].as_array().unwrap().iter().rev().take(3).map(|s| s["id"].as_str().unwrap().to_string()).collect();
    for id in ids {
        api.call("step.remove", json!({ "id": id })).unwrap_or_else(|e| panic!("removing {}: {}", id, e.message));
    }
    let _ = std::fs::remove_file(out);
    let _ = std::fs::remove_file(std::env::temp_dir().join("prismcodebook-timing.dictionary.json"));
}
