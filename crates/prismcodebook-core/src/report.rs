//! The cleaning report (every step in order, with settings, counts, notes and dates, ready for a methods appendix)
//! and the replay report saved with the project after each replay.

use crate::export::{esc_code, html_page, Provenance};
use crate::model::*;
use crate::recipe::{describe_step, Recipe, Run, StepResult, StepStatus};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

fn date_only(iso: &str) -> &str {
    iso.get(..10).unwrap_or(iso)
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", n, if n == 1 { one } else { many })
}

/// The cleaning report as Markdown.
pub fn cleaning_report_md(recipe: &Recipe, run: &Run, ds: &Dataset, prov: &Provenance, title: &str) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "# {}\n", title);
    let _ = writeln!(s, "## Source\n");
    let _ = writeln!(s, "- File: {} ({} bytes)", prov.source_file, prov.source_bytes);
    let _ = writeln!(s, "- SHA-256: `{}`", prov.source_sha256);
    let _ = writeln!(s, "- Imported: {}", date_only(&prov.imported));
    let _ = writeln!(s, "- Recipe version: {}", recipe.version);
    let n_src = recipe.import.columns.len();
    let ids: Vec<String> = recipe.import.columns.iter().filter(|c| c.role == Role::Identifier).map(|c| format!("`{}`", c.original_name)).collect();
    let _ = writeln!(s, "\nThe source file was stored unchanged and read with {}.", plural(n_src, "variable", "variables"));
    if !ids.is_empty() {
        let _ = writeln!(s, "{} {} imported as text so that leading zeros are kept.", crate::steps::join_and(&ids), if ids.len() == 1 { "was" } else { "were" });
    }
    let dates: Vec<String> = recipe.import.columns.iter().filter(|c| c.var_type == VarType::Date).map(|c| format!("`{}` ({})", c.original_name, c.date_format.as_deref().unwrap_or("YYYY-MM-DD"))).collect();
    if !dates.is_empty() {
        let _ = writeln!(s, "Dates were read in the confirmed formats: {}.", crate::steps::join_and(&dates));
    }
    let _ = writeln!(s, "\n## Steps\n");
    let active: Vec<_> = recipe.steps.iter().collect();
    if active.is_empty() {
        let _ = writeln!(s, "No cleaning steps were applied.");
    }
    for (k, st) in active.iter().enumerate() {
        let log = run.steps.iter().find(|l| l.step == st.id);
        let _ = writeln!(s, "{}. **{}** (step {}, {}): {}.", k + 1, st.kind.type_name(), st.id, date_only(&st.applied), describe_step(&st.kind, ds));
        match (&st.status, log.map(|l| &l.result)) {
            (StepStatus::Skipped { reason }, _) => {
                let _ = writeln!(s, "   Skipped{}.", if reason.is_empty() { String::new() } else { format!(": {}", reason) });
            }
            (_, Some(StepResult::Reproduced { outcome })) => {
                let _ = writeln!(s, "   {}", outcome.summary);
                for w in &outcome.warnings {
                    let _ = writeln!(s, "   Note: {}", w);
                }
            }
            (_, Some(StepResult::Stopped { diffs })) => {
                let _ = writeln!(s, "   Not run: its inputs did not match ({}).", diffs.iter().map(|d| d.what.clone()).collect::<Vec<_>>().join("; "));
            }
            (_, Some(StepResult::Failed { error })) => {
                let _ = writeln!(s, "   Failed: {}.", error);
            }
            _ => {
                let _ = writeln!(s, "   Not run.");
            }
        }
        if let Some(n) = &st.note {
            let _ = writeln!(s, "   Researcher's note: {}", n);
        }
    }
    let _ = writeln!(s, "\n## Result\n");
    let _ = writeln!(s, "The clean dataset has {} and {}.", plural(ds.n_rows(), "row", "rows"), plural(ds.columns.len(), "variable", "variables"));
    let removed = recipe_rows_removed(run);
    if removed > 0 {
        let _ = writeln!(s, "{} excluded by recorded steps; the source file keeps every row.", plural(removed, "row was", "rows were"));
    }
    let _ = writeln!(s, "\n## Recipe history\n");
    for h in &recipe.history {
        let _ = writeln!(s, "- Version {} ({}): {}", h.version, date_only(&h.date), h.summary);
    }
    s
}

fn recipe_rows_removed(run: &Run) -> usize {
    run.steps
        .iter()
        .map(|l| match &l.result {
            StepResult::Reproduced { outcome } => outcome.rows_removed,
            _ => 0,
        })
        .sum()
}

/// A small Markdown-to-HTML conversion for the reports this module writes (headings, lists, paragraphs, code spans,
/// bold). Not a general Markdown renderer.
pub fn md_to_html(md: &str, title: &str) -> String {
    let mut b = String::new();
    let mut in_ul = false;
    let mut in_ol = false;
    let close = |b: &mut String, in_ul: &mut bool, in_ol: &mut bool| {
        if *in_ul {
            b.push_str("</ul>\n");
            *in_ul = false;
        }
        if *in_ol {
            b.push_str("</li>\n</ol>\n");
            *in_ol = false;
        }
    };
    let inline = |t: &str| -> String {
        let e = esc_code(t);
        // **bold**
        let mut out = String::new();
        let mut open = false;
        let mut rest = e.as_str();
        while let Some(i) = rest.find("**") {
            out.push_str(&rest[..i]);
            out.push_str(if open { "</strong>" } else { "<strong>" });
            open = !open;
            rest = &rest[i + 2..];
        }
        out.push_str(rest);
        if open {
            out.push_str("</strong>");
        }
        out
    };
    for line in md.lines() {
        if let Some(h) = line.strip_prefix("# ") {
            close(&mut b, &mut in_ul, &mut in_ol);
            let _ = writeln!(b, "<h1>{}</h1>", inline(h));
        } else if let Some(h) = line.strip_prefix("## ") {
            close(&mut b, &mut in_ul, &mut in_ol);
            let _ = writeln!(b, "<h2>{}</h2>", inline(h));
        } else if let Some(item) = line.strip_prefix("- ") {
            if in_ol {
                close(&mut b, &mut in_ul, &mut in_ol);
            }
            if !in_ul {
                b.push_str("<ul>\n");
                in_ul = true;
            }
            let _ = writeln!(b, "<li>{}</li>", inline(item));
        } else if let Some((num, item)) = line.split_once(". ").filter(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())) {
            let _ = num;
            if in_ul {
                close(&mut b, &mut in_ul, &mut in_ol);
            }
            if !in_ol {
                b.push_str("<ol class=\"steps\">\n<li>");
                in_ol = true;
            } else {
                b.push_str("</li>\n<li>");
            }
            let _ = write!(b, "<p>{}</p>", inline(item));
        } else if line.starts_with("   ") && in_ol {
            let _ = write!(b, "<p>{}</p>", inline(line.trim()));
        } else if line.trim().is_empty() {
            if in_ul {
                close(&mut b, &mut in_ul, &mut in_ol);
            }
        } else {
            close(&mut b, &mut in_ul, &mut in_ol);
            let _ = writeln!(b, "<p>{}</p>", inline(line));
        }
    }
    close(&mut b, &mut in_ul, &mut in_ol);
    html_page(title, &b)
}

/// The replay report saved with the project: what was reproduced, where it stopped and why, and the decisions made.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplayReport {
    pub date: String,
    pub source_file: String,
    pub source_sha256: String,
    pub recipe_version_in: u32,
    pub recipe_version_out: u32,
    pub complete: bool,
    pub run: Run,
    pub decisions: crate::recipe::Decisions,
}

pub fn replay_report_md(r: &ReplayReport, recipe: &Recipe, ds: &Dataset) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "# Replay of recipe version {} on {}\n", r.recipe_version_in, r.source_file);
    let _ = writeln!(s, "- Date: {}", r.date);
    let _ = writeln!(s, "- Source SHA-256: `{}`", r.source_sha256);
    let _ = writeln!(
        s,
        "- Result: {}",
        if r.complete {
            format!("every step reproduced or decided; {} rows", r.run.rows)
        } else {
            format!("stopped at step {}", r.run.stopped_at.clone().unwrap_or_default())
        }
    );
    if r.recipe_version_out != r.recipe_version_in {
        let _ = writeln!(s, "- Decisions recorded in recipe version {}", r.recipe_version_out);
    }
    let imp = &r.run.import;
    if !imp.unmatched.is_empty() || !imp.new_columns.is_empty() || !imp.mapped.is_empty() || !imp.type_changes.is_empty() {
        let _ = writeln!(s, "\n## Columns\n");
        for u in &imp.unmatched {
            let _ = writeln!(s, "- Variable `{}` ({}) has no column in this file{}.", u.original_name, u.id, if u.candidates.is_empty() { String::new() } else { format!("; possible matches: {}", u.candidates.iter().map(|c| format!("`{}`", c)).collect::<Vec<_>>().join(", ")) });
        }
        for (id, col) in &imp.mapped {
            let _ = writeln!(s, "- Column `{}` was read as variable {} through a confirmed mapping.", col, id);
        }
        for t in &imp.type_changes {
            let _ = writeln!(s, "- Column `{}` was expected to be {} and reads as {} (for example {}).", t.column, t.expected.word(), t.found.word(), t.examples.join(", "));
        }
        for c in &imp.new_columns {
            let _ = writeln!(s, "- Column `{}` is new: it is not in the recipe.", c);
        }
    }
    let _ = writeln!(s, "\n## Steps\n");
    for l in &r.run.steps {
        let st = recipe.steps.iter().find(|x| x.id == l.step);
        let what = st.map(|x| describe_step(&x.kind, ds)).unwrap_or_default();
        let line = match &l.result {
            StepResult::Reproduced { outcome } => format!("reproduced{}. {}", if l.updated { " with updated settings" } else { "" }, outcome.summary),
            StepResult::Stopped { diffs } => format!(
                "STOPPED. {}",
                diffs.iter().map(|d| format!("{} ({}): expected {}, found {}.", d.what, d.var, d.expected, d.found)).collect::<Vec<_>>().join(" ")
            ),
            StepResult::Failed { error } => format!("FAILED: {}.", error),
            StepResult::Skipped { reason } => format!("skipped{}.", if reason.is_empty() { String::new() } else { format!(": {}", reason) }),
            StepResult::NotRun => "not run (an earlier step stopped).".into(),
        };
        let _ = writeln!(s, "- Step {} {} ({}): {}", l.step, l.title, what, line);
    }
    if !r.decisions.is_empty() {
        let _ = writeln!(s, "\n## Decisions\n");
        for m in &r.decisions.mappings {
            let _ = writeln!(s, "- Mapped column `{}` to variable {}.", m.column, m.id);
        }
        for k in &r.decisions.skips {
            let _ = writeln!(s, "- Skipped step {}{}.", k.step, if k.reason.is_empty() { String::new() } else { format!(": {}", k.reason) });
        }
        for u in &r.decisions.updates {
            let _ = writeln!(s, "- Updated step {}: {}.", u.step, describe_step(&u.kind, ds));
        }
    }
    s
}

