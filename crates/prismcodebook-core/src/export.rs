//! Outputs that need no outside format library: the canonical CSV, the portable dictionary (JSON, CSV table, HTML)
//! and HTML helpers shared by the reports.
//!
//! The canonical CSV is byte-for-byte reproducible: UTF-8 without a byte order mark, one line feed per row (the last
//! row included), fields quoted only when they hold a comma, a quote, a line feed or a carriage return, dates as
//! `YYYY-MM-DD`, numbers in their shortest exact form, rows in source order, and system missing as an empty field.
//! Declared missing codes (such as 99) stay as their value; the dictionary says they are missing.

use crate::model::*;
use crate::steps::{describe_missing, join_and};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

pub fn csv_field(s: &str, out: &mut String) {
    if s.contains([',', '"', '\n', '\r']) {
        out.push('"');
        out.push_str(&s.replace('"', "\"\""));
        out.push('"');
    } else {
        out.push_str(s);
    }
}

/// Writes the dataset as canonical CSV.
pub fn canonical_csv(ds: &Dataset) -> String {
    let mut out = String::with_capacity(ds.n_rows() * ds.columns.len() * 4 + 64);
    for (k, c) in ds.columns.iter().enumerate() {
        if k > 0 {
            out.push(',');
        }
        csv_field(&c.var.name, &mut out);
    }
    out.push('\n');
    for r in 0..ds.n_rows() {
        for (k, c) in ds.columns.iter().enumerate() {
            if k > 0 {
                out.push(',');
            }
            match c.data.get(r) {
                CellRef::Sys => {}
                CellRef::Num(x) => fmt_num_into(&mut out, x),
                CellRef::Text(t) => csv_field(t, &mut out),
            }
        }
        out.push('\n');
    }
    out
}

/// What a source and recipe the outputs came from, for headers and the dictionary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Provenance {
    pub source_file: String,
    pub source_sha256: String,
    pub source_bytes: u64,
    pub imported: String,
    pub recipe_version: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictEntry {
    pub id: String,
    pub original_name: String,
    pub name: String,
    pub label: String,
    #[serde(rename = "type")]
    pub var_type: VarType,
    pub level: Level,
    pub role: Role,
    pub value_labels: Vec<ValueLabel>,
    pub missing: MissingDecl,
    pub scale: ScaleInfo,
    pub notes: Vec<String>,
    pub origin: Origin,
    /// The choices made for this variable, in plain language, in the order they were made.
    pub explanation: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dictionary {
    pub format: String,
    pub format_version: u32,
    pub provenance: Provenance,
    pub variables: Vec<DictEntry>,
}

/// The plain-language explanation of a variable: its history, then what its missing declarations mean now.
pub fn explain(v: &Variable) -> Vec<String> {
    let mut out: Vec<String> = v.history.iter().map(|e| e.text.clone()).collect();
    let has_missing_note = v.history.iter().any(|e| e.text.contains("missing response code") || e.text.contains("declares"));
    if !v.missing.is_empty() && !has_missing_note {
        let d = describe_missing(&v.missing);
        if !d.is_empty() {
            out.push(format!("{} counts as missing: kept in the data and left out of calculations.", d));
        }
    }
    out
}

pub fn dictionary(ds: &Dataset, prov: &Provenance) -> Dictionary {
    Dictionary {
        format: "prism-codebook-dictionary".into(),
        format_version: 1,
        provenance: prov.clone(),
        variables: ds
            .columns
            .iter()
            .map(|c| {
                let v = &c.var;
                DictEntry {
                    id: v.id.clone(),
                    original_name: v.original_name.clone(),
                    name: v.name.clone(),
                    label: v.label.clone(),
                    var_type: v.var_type,
                    level: v.level,
                    role: v.role,
                    value_labels: v.value_labels.clone(),
                    missing: v.missing.clone(),
                    scale: v.scale.clone(),
                    notes: v.notes.clone(),
                    origin: v.origin.clone(),
                    explanation: explain(v),
                }
            })
            .collect(),
    }
}

pub fn dictionary_json(d: &Dictionary) -> String {
    serde_json::to_string_pretty(d).expect("a dictionary always serializes") + "\n"
}

fn labels_text(ls: &[ValueLabel]) -> String {
    ls.iter().map(|l| format!("{} = {}", l.value.display(), l.label)).collect::<Vec<_>>().join("; ")
}

pub(crate) fn missing_text(m: &MissingDecl) -> String {
    let mut s = describe_missing(m);
    if m.blank == BlankRule::Valid {
        if !s.is_empty() {
            s.push_str("; ");
        }
        s.push_str("blank is a valid answer");
    }
    s
}

pub(crate) fn scale_text(s: &ScaleInfo) -> String {
    let mut parts = Vec::new();
    if !s.scales.is_empty() {
        parts.push(join_and(&s.scales));
    }
    if s.reversed {
        parts.push("reverse coded".into());
    }
    if let (Some(a), Some(b)) = (s.min, s.max) {
        parts.push(format!("{} to {}", fmt_num(a), fmt_num(b)));
    }
    parts.join("; ")
}

pub(crate) fn origin_text(o: &Origin) -> String {
    match o {
        Origin::Source => "source".into(),
        Origin::Derived { step } => format!("step {}", step),
    }
}

/// The dictionary as a readable table, one row per variable (CSV).
pub fn dictionary_table_csv(d: &Dictionary) -> String {
    let mut out = String::new();
    let head = ["ID", "Original name", "Name", "Label", "Type", "Level", "Role", "Value labels", "Missing values", "Scale", "Origin", "Notes", "Explanation"];
    out.push_str(&head.join(","));
    out.push('\n');
    for v in &d.variables {
        let cells = [
            v.id.clone(),
            v.original_name.clone(),
            v.name.clone(),
            v.label.clone(),
            v.var_type.word().to_string(),
            v.level.word().to_string(),
            if v.role == Role::Identifier { "identifier".into() } else { String::new() },
            labels_text(&v.value_labels),
            missing_text(&v.missing),
            scale_text(&v.scale),
            origin_text(&v.origin),
            v.notes.join(" "),
            v.explanation.join(" "),
        ];
        for (k, c) in cells.iter().enumerate() {
            if k > 0 {
                out.push(',');
            }
            csv_field(c, &mut out);
        }
        out.push('\n');
    }
    out
}

pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            _ => o.push(ch),
        }
    }
    o
}

/// Inline code spans written as `name` in plain text become <code> in HTML.
pub fn esc_code(s: &str) -> String {
    let e = esc(s);
    let mut out = String::new();
    let mut open = false;
    for ch in e.chars() {
        if ch == '`' {
            out.push_str(if open { "</code>" } else { "<code>" });
            open = !open;
        } else {
            out.push(ch);
        }
    }
    if open {
        out.push_str("</code>");
    }
    out
}

pub const HTML_STYLE: &str = "body{font-family:system-ui,-apple-system,'Segoe UI',sans-serif;line-height:1.5;margin:2rem auto;max-width:72rem;padding:0 1rem;color:#1b1b1f;background:#fff}h1{font-size:1.6rem}h2{font-size:1.25rem;margin-top:2rem}h3{font-size:1.05rem;margin-bottom:.25rem}table{border-collapse:collapse;width:100%;margin:.5rem 0 1rem}caption{text-align:left;font-weight:600;padding:.25rem 0}th,td{border:1px solid #8a8a99;padding:.3rem .5rem;text-align:left;vertical-align:top}th{background:#eef0f6}code{background:#f2f2f6;padding:0 .2rem;border-radius:3px}.meta{color:#3a3a46}ol.steps>li{margin-bottom:1rem}.warn{color:#7a3b00}@media print{body{margin:0}}";

pub fn html_page(title: &str, body: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{}</title>\n<style>{}</style>\n</head>\n<body>\n<main>\n{}</main>\n</body>\n</html>\n",
        esc(title),
        HTML_STYLE,
        body
    )
}

/// The dictionary as an accessible HTML page: a summary table and one section per variable with its explanation.
pub fn dictionary_html(d: &Dictionary, title: &str) -> String {
    let mut b = String::new();
    let _ = writeln!(b, "<h1>{}</h1>", esc(title));
    let p = &d.provenance;
    let _ = writeln!(
        b,
        "<p class=\"meta\">Source file {} (SHA-256 <code>{}</code>), recipe version {}. {} variables.</p>",
        esc(&p.source_file),
        esc(&p.source_sha256),
        p.recipe_version,
        d.variables.len()
    );
    b.push_str("<table>\n<caption>Variables</caption>\n<thead><tr><th scope=\"col\">ID</th><th scope=\"col\">Name</th><th scope=\"col\">Original name</th><th scope=\"col\">Label</th><th scope=\"col\">Type</th><th scope=\"col\">Level</th><th scope=\"col\">Missing values</th><th scope=\"col\">Scale</th></tr></thead>\n<tbody>\n");
    for v in &d.variables {
        let _ = writeln!(
            b,
            "<tr><td>{}</td><th scope=\"row\"><a href=\"#var-{}\">{}</a></th><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            esc(&v.id),
            esc(&v.id),
            esc(&v.name),
            esc(&v.original_name),
            esc(&v.label),
            v.var_type.word(),
            v.level.word(),
            esc(&missing_text(&v.missing)),
            esc(&scale_text(&v.scale))
        );
    }
    b.push_str("</tbody>\n</table>\n<h2>Variable details</h2>\n");
    for v in &d.variables {
        let _ = writeln!(b, "<section aria-labelledby=\"var-{}\">\n<h3 id=\"var-{}\">{}{}</h3>", esc(&v.id), esc(&v.id), esc(&v.name), if v.label.is_empty() { String::new() } else { format!(": {}", esc(&v.label)) });
        let _ = writeln!(b, "<p class=\"meta\">ID {}, original name <code>{}</code>, {} {}, from the {}.</p>", esc(&v.id), esc(&v.original_name), v.level.word(), v.var_type.word(), esc(&origin_text(&v.origin)));
        if !v.value_labels.is_empty() {
            b.push_str("<table>\n<caption>Value labels</caption>\n<thead><tr><th scope=\"col\">Value</th><th scope=\"col\">Label</th><th scope=\"col\">Missing</th></tr></thead>\n<tbody>\n");
            for l in &v.value_labels {
                let miss = match &l.value {
                    Scalar::Num(x) => v.missing.declares_num(*x),
                    Scalar::Text(t) => v.missing.declares_text(t),
                };
                let _ = writeln!(b, "<tr><td>{}</td><td>{}</td><td>{}</td></tr>", esc(&l.value.display()), esc(&l.label), if miss { "declared missing" } else { "" });
            }
            b.push_str("</tbody>\n</table>\n");
        }
        if !v.explanation.is_empty() {
            b.push_str("<ul>\n");
            for e in &v.explanation {
                let _ = writeln!(b, "<li>{}</li>", esc_code(e));
            }
            b.push_str("</ul>\n");
        }
        for n in &v.notes {
            let _ = writeln!(b, "<p>Note: {}</p>", esc_code(n));
        }
        b.push_str("</section>\n");
    }
    html_page(title, &b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn canonical_csv_is_plain_and_exact() {
        let id = Variable::new("v1", "id", VarType::Text, Origin::Source);
        let mut q = Variable::new("v2", "q1", VarType::Numeric, Origin::Source);
        q.missing.codes.push(MissingCode { value: Scalar::Num(99.0), meaning: None });
        let c = Variable::new("v3", "say, \"hi\"", VarType::Text, Origin::Source);
        let ds = Dataset {
            columns: vec![
                Column { var: id, data: ColumnData::Text(vec![Some("0017".into()), Some("0018".into())]), sys_reasons: BTreeMap::new() },
                Column { var: q, data: ColumnData::Num(vec![99.0, 2.5]), sys_reasons: BTreeMap::new() },
                Column { var: c, data: ColumnData::Text(vec![Some("a,b".into()), None]), sys_reasons: BTreeMap::new() },
            ],
            rows: vec![1, 2],
            lookups: Default::default(),
        };
        assert_eq!(canonical_csv(&ds), "id,q1,\"say, \"\"hi\"\"\"\n0017,99,\"a,b\"\n0018,2.5,\n");
    }
}
