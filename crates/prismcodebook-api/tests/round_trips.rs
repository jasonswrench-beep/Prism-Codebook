//! Round trips through every export format, on the synthetic file of awkward values in `tests/fixtures/roundtrip.csv`
//! (see `prismcodebook_api::round_trip`). Each file is read back by Prism Codebook, and, when R is installed, by R's
//! own readers: haven for SPSS and Stata (an implementation independent of ours), readxl for Excel, `readRDS` for the
//! R data file and `read.csv` for the CSV. The R script exported with the recipe is run too. What a format cannot
//! hold is checked against the list of losses the export shows first.

use prismcodebook_api::{round_trip, Api};
use serde_json::{json, Value};
use std::path::Path;

fn call(api: &mut Api, cmd: &str, args: Value) -> Value {
    api.call(cmd, args).unwrap_or_else(|e| panic!("{} failed: {}", cmd, e.message))
}

fn read_csv(path: &Path) -> Vec<Vec<String>> {
    let t = std::fs::read_to_string(path).unwrap();
    prismcodebook_io::csv::parse(&t, ',').into_iter().filter(|r| !(r.len() == 1 && r[0].is_empty())).collect()
}

fn dictionary(path: &Path) -> Vec<Value> {
    serde_json::from_str::<Value>(&std::fs::read_to_string(path).unwrap()).unwrap()["variables"].as_array().unwrap().clone()
}

fn rscript() -> Option<String> {
    std::env::var("PRISMCODEBOOK_RSCRIPT").ok().or_else(|| std::process::Command::new("Rscript").arg("--version").output().ok().filter(|o| o.status.success()).map(|_| "Rscript".to_string()))
}

/// Two values are the same: equal text, or numbers equal to the last bit (R prints 17 significant digits).
fn same(a: &str, b: &str) -> bool {
    a == b || matches!((a.parse::<f64>(), b.parse::<f64>()), (Ok(x), Ok(y)) if x == y)
}

#[test]
fn every_export_reads_back_into_prism_codebook() {
    let dir = tempfile::tempdir().unwrap();
    let out = round_trip::write_all(dir.path()).unwrap();
    let want = std::fs::read_to_string(out.join("clean.csv")).unwrap();
    let want_dict = dictionary(&out.join("clean.dictionary.json"));
    for f in ["clean.sav", "clean.dta", "clean.xlsx"] {
        let mut api = Api::new();
        call(&mut api, "project.create", json!({ "folder": dir.path().join(format!("back-{}", f)), "name": "Back", "path": out.join(f) }));
        let back = dir.path().join(format!("{}.csv", f));
        call(&mut api, "export.csv", json!({ "path": back }));
        let got = std::fs::read_to_string(&back).unwrap();
        if f == "clean.sav" {
            // SPSS pads text with spaces, so trailing spaces cannot come back; the export lists this loss.
            let trim = |t: &str| read_csv_text(t).into_iter().map(|r| r.into_iter().map(|c| c.trim_end().to_string()).collect::<Vec<_>>()).collect::<Vec<_>>();
            assert_eq!(trim(&got), trim(&want), "{} gives the same data", f);
            assert_ne!(got, want, "the test file has trailing spaces to lose");
        } else {
            assert_eq!(got, want, "{} gives the same canonical CSV", f);
        }
        // The documentation comes back too: labels, value labels, missing declarations and scale membership.
        let dpath = dir.path().join(format!("{}.dictionary.json", f));
        call(&mut api, "export.dictionary", json!({ "path": dpath, "format": "json" }));
        let got_dict = dictionary(&dpath);
        assert_eq!(got_dict.len(), want_dict.len());
        for (w, g) in want_dict.iter().zip(got_dict.iter()) {
            let name = w["name"].as_str().unwrap();
            assert_eq!(g["name"], w["name"], "{}", f);
            for field in ["label", "type", "valueLabels", "scale"] {
                assert_eq!(g[field], w[field], "{}: {} of `{}`", f, field, name);
            }
            // Stata keeps no measurement levels and cannot declare a range or a text code (listed losses).
            if f != "clean.dta" {
                assert_eq!(g["level"], w["level"], "{}: level of `{}`", f, name);
                assert_eq!(g["missing"], w["missing"], "{}: missing values of `{}`", f, name);
            } else {
                assert_eq!(g["missing"]["codes"].as_array().map(|c| c.len()), w["missing"]["codes"].as_array().map(|c| if w["type"] == "text" { 0 } else { c.len() }), "{}: missing codes of `{}`", f, name);
            }
        }
    }
}

fn read_csv_text(t: &str) -> Vec<Vec<String>> {
    prismcodebook_io::csv::parse(t, ',').into_iter().filter(|r| !(r.len() == 1 && r[0].is_empty())).collect()
}

#[test]
fn the_exports_list_what_each_format_loses() {
    let dir = tempfile::tempdir().unwrap();
    let mut api = round_trip::build(dir.path()).unwrap();
    let losses = |api: &mut Api, cmd: &str, f: &str| -> Vec<String> {
        let r = call(api, cmd, json!({ "path": dir.path().join(f) }));
        assert_eq!(r["needsConfirm"], true, "{} asks first", cmd);
        r["losses"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect()
    };
    let spss = losses(&mut api, "export.spss", "x.sav");
    assert!(spss.iter().any(|l| l.contains("4 text values end in spaces")), "{:?}", spss);
    let stata = losses(&mut api, "export.stata", "x.dta");
    assert!(stata.iter().any(|l| l.contains("`income`: a Stata file cannot declare the missing range 900 to 998")), "{:?}", stata);
    assert!(stata.iter().any(|l| l.starts_with("`q1`, `q2`, `q3`: Stata has no declared missing codes, so the code is written as an extended missing value labelled with its meaning: 99 (Prefer not to answer) as .a.")), "{:?}", stata);
    assert!(stata.iter().any(|l| l.contains("`city`: Stata has no missing codes for text")), "{:?}", stata);
    assert!(!dir.path().join("x.sav").exists() && !dir.path().join("x.dta").exists(), "nothing is written before the person confirms");
}

/// Reads every file with R's own readers and writes, for each format, the variables' names, labels, value labels,
/// declared codes and values as text.
const READ_ALL: &str = r#"
suppressMessages(library(jsonlite))
dir <- commandArgs(trailingOnly = TRUE)[1]
norm <- function(d) lapply(names(d), function(n) {
  x <- d[[n]]
  labs <- attr(x, "labels", exact = TRUE)
  vals <- if (inherits(x, "Date") || inherits(x, "POSIXct")) format(x, "%Y-%m-%d") else {
    y <- x; attributes(y) <- NULL
    if (is.numeric(y)) vapply(y, function(v) if (is.na(v)) NA_character_ else format(v, digits = 17), "") else as.character(y)
  }
  list(name = n, label = if (is.null(attr(x, "label", exact = TRUE))) "" else attr(x, "label", exact = TRUE),
       labels = if (is.null(labs)) NULL else setNames(as.list(unname(as.character(labs))), names(labs)),
       na_values = if (is.null(attr(x, "na_values"))) NULL else as.list(as.character(attr(x, "na_values"))),
       na_range = attr(x, "na_range"), values = vals)
})
out <- function(name, d) writeLines(toJSON(list(rows = nrow(d), vars = norm(d)), auto_unbox = TRUE, null = "null", na = "null", digits = NA), file.path(dir, paste0("r-", name, ".json")), useBytes = TRUE)
out("csv", read.csv(file.path(dir, "clean.csv"), colClasses = "character", na.strings = "", encoding = "UTF-8", check.names = FALSE))
out("rds", readRDS(file.path(dir, "clean.rds")))
if (requireNamespace("haven", quietly = TRUE)) {
  out("sav", haven::read_sav(file.path(dir, "clean.sav"), user_na = TRUE))
  out("dta", haven::read_dta(file.path(dir, "clean.dta")))
}
if (requireNamespace("readxl", quietly = TRUE)) out("xlsx", as.data.frame(readxl::read_xlsx(file.path(dir, "clean.xlsx"), sheet = 1, trim_ws = FALSE, guess_max = 100000)))
"#;

#[test]
fn every_export_reads_in_r() {
    let Some(rscript) = rscript() else {
        eprintln!("Rscript not found; the exports were not opened in R");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let out = round_trip::write_all(dir.path()).unwrap();
    std::fs::write(dir.path().join("read-all.R"), READ_ALL).unwrap();
    let run = std::process::Command::new(&rscript).arg(dir.path().join("read-all.R")).arg(&out).output().unwrap();
    assert!(run.status.success(), "R failed: {}", String::from_utf8_lossy(&run.stderr));

    let rows = read_csv(&out.join("clean.csv"));
    let (head, data) = (&rows[0], &rows[1..]);
    let dict = dictionary(&out.join("clean.dictionary.json"));
    let var = |name: &str| dict.iter().find(|v| v["name"] == name).unwrap().clone();
    let declared = |v: &Value, cell: &str| -> bool {
        let m = &v["missing"];
        let n = cell.parse::<f64>().ok();
        m["codes"].as_array().unwrap().iter().any(|c| c["value"].as_f64().zip(n).map(|(a, b)| a == b).unwrap_or(c["value"].as_str() == Some(cell)))
            || matches!((m["range"].as_array(), n), (Some(r), Some(x)) if x >= r[0].as_f64().unwrap() && x <= r[1].as_f64().unwrap())
    };
    let mut checked = Vec::new();
    for fmt in ["csv", "rds", "sav", "dta", "xlsx"] {
        let p = out.join(format!("r-{}.json", fmt));
        if !p.exists() {
            eprintln!("R could not read the .{} file here (a package is missing)", fmt);
            continue;
        }
        checked.push(fmt);
        let got: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
        assert_eq!(got["rows"].as_u64().unwrap() as usize, data.len(), "{}: rows", fmt);
        let names: Vec<&str> = got["vars"].as_array().unwrap().iter().map(|v| v["name"].as_str().unwrap()).collect();
        assert_eq!(names, head.iter().map(|s| s.as_str()).collect::<Vec<_>>(), "{}: names", fmt);
        for (k, g) in got["vars"].as_array().unwrap().iter().enumerate() {
            let name = head[k].as_str();
            let d = var(name);
            for (r, (want, have)) in data.iter().map(|row| row[k].as_str()).zip(g["values"].as_array().unwrap()).enumerate() {
                let have = have.as_str();
                let ok = match (want, have) {
                    ("", None) => true,
                    (w, Some(h)) if same(w, h) => true,
                    // SPSS pads text with spaces (a listed loss), and haven trims them from Stata text as well.
                    (w, Some(h)) if (fmt == "sav" || fmt == "dta") && w.trim_end() == h => true,
                    // Stata holds a declared code as an extended missing value (a listed conversion); R reads it as NA.
                    (w, None) if fmt == "dta" && d["missing"]["codes"].as_array().unwrap().iter().any(|c| c["value"].as_f64() == w.parse::<f64>().ok()) => true,
                    _ => false,
                };
                assert!(ok, "{}: `{}` row {}: {:?} in the CSV, {:?} in R", fmt, name, r + 1, want, have);
                let _ = declared(&d, want);
            }
            if matches!(fmt, "sav" | "rds") {
                assert_eq!(g["label"].as_str().unwrap(), d["label"].as_str().unwrap(), "{}: label of `{}`", fmt, name);
                // Value labels as the dictionary has them; the R file also labels each declared code with its meaning.
                let mut want_labels: Vec<(String, String)> = d["valueLabels"].as_array().unwrap().iter().map(|l| (num_or_text(&l["value"]), l["label"].as_str().unwrap().to_string())).collect();
                if fmt == "rds" {
                    for c in d["missing"]["codes"].as_array().unwrap() {
                        if let Some(m) = c["meaning"].as_str() {
                            if !want_labels.iter().any(|(v, _)| *v == num_or_text(&c["value"])) {
                                want_labels.push((num_or_text(&c["value"]), m.to_string()));
                            }
                        }
                    }
                }
                let mut have_labels: Vec<(String, String)> = g["labels"].as_object().map(|o| o.iter().map(|(l, v)| (norm_num(v.as_str().unwrap()), l.clone())).collect()).unwrap_or_default();
                want_labels.sort();
                have_labels.sort();
                assert_eq!(have_labels, want_labels, "{}: value labels of `{}`", fmt, name);
                let mut want_codes: Vec<String> = d["missing"]["codes"].as_array().unwrap().iter().map(|c| num_or_text(&c["value"])).collect();
                let mut have_codes: Vec<String> = g["na_values"].as_array().map(|a| a.iter().map(|x| norm_num(x.as_str().unwrap())).collect()).unwrap_or_default();
                want_codes.sort();
                have_codes.sort();
                assert_eq!(have_codes, want_codes, "{}: declared codes of `{}`", fmt, name);
                let want_range = d["missing"]["range"].as_array().map(|r| (r[0].as_f64().unwrap(), r[1].as_f64().unwrap()));
                let have_range = g["na_range"].as_array().map(|r| (r[0].as_f64().unwrap(), r[1].as_f64().unwrap()));
                assert_eq!(have_range, want_range, "{}: declared range of `{}`", fmt, name);
            }
        }
    }
    assert!(checked.contains(&"csv") && checked.contains(&"rds"));

    // The R script exported with the recipe repeats the cleaning from the source file and gets the same data.
    let run = std::process::Command::new(&rscript).arg(out.join("recipe.R")).current_dir(&out).output().unwrap();
    assert!(run.status.success(), "the R script failed: {}", String::from_utf8_lossy(&run.stderr));
    let theirs = read_csv(&out.join("clean-from-r.csv"));
    assert_eq!(theirs[0], rows[0]);
    assert_eq!(theirs.len(), rows.len());
    for (r, (a, b)) in rows.iter().zip(theirs.iter()).enumerate().skip(1) {
        for (k, (x, y)) in a.iter().zip(b.iter()).enumerate() {
            let close = matches!((x.parse::<f64>(), y.parse::<f64>()), (Ok(p), Ok(q)) if (p - q).abs() <= 1e-12 * p.abs().max(1.0));
            assert!(x == y || close, "the R script: `{}` row {}: {:?} here, {:?} from R", rows[0][k], r, x, y);
        }
    }
}

fn num_or_text(v: &Value) -> String {
    match v.as_f64() {
        Some(x) => norm_num(&x.to_string()),
        None => v.as_str().unwrap_or_default().to_string(),
    }
}

fn norm_num(s: &str) -> String {
    match s.parse::<f64>() {
        Ok(x) => format!("{}", x),
        Err(_) => s.to_string(),
    }
}
