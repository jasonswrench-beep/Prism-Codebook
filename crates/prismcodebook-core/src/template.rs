//! Bulk dictionary templates: one file that sets the label, measurement level, value labels and missing-value
//! declarations of many variables at once, and can be used again on the next study.
//!
//! A template is a table (CSV or an Excel sheet) with a `Name` column and any of `New name`, `Label`, `Level`,
//! `Value labels` and `Missing values`, or a dictionary exported by Prism Codebook. A name may hold `*`, which stands
//! for any run of characters, so one row can describe `trust_1` to `trust_12`. The template becomes ordinary recipe
//! steps (rename, relabel, set level, set value labels, set missing values), so it shows in the recipe, replays on the
//! next wave and exports to R like any step made by hand.
//!
//! In a table an empty cell leaves that part of the variable as it is, and `none` clears value labels or missing
//! declarations. A dictionary file says everything about each variable it names, so it is applied as it is.

use crate::export::{csv_field, Dictionary};
use crate::model::*;
use crate::pscale::Planned;
use crate::steps::{describe_missing, join_and, StepKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What one row of a template says about the variables it names. `None` leaves that part unchanged.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// Where the row is, for messages: "row 4" or "`trust_1`".
    pub place: String,
    /// The name it matches, which may hold `*`.
    pub name: String,
    /// A second exact name to match when `name` matches nothing (a dictionary's original name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<Level>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_labels: Option<Vec<ValueLabel>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<MissingDecl>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    /// "table" or "dictionary".
    pub kind: String,
    pub entries: Vec<Entry>,
    /// Cells that could not be read; their rows are used without them.
    pub problems: Vec<String>,
}

fn key(h: &str) -> String {
    h.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// Splits on `sep` where it is not escaped with a backslash, and removes the escapes.
fn split_escaped(s: &str, sep: char, limit: usize) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some(n) => out.last_mut().unwrap().push(n),
                None => out.last_mut().unwrap().push('\\'),
            }
        } else if c == sep && out.len() < limit {
            out.push(String::new());
        } else {
            out.last_mut().unwrap().push(c);
        }
    }
    out
}

fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if matches!(c, '\\' | ';' | '=') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn scalar(s: &str) -> Scalar {
    let t = s.trim();
    match t.parse::<f64>() {
        Ok(v) if v.is_finite() && !t.is_empty() => Scalar::Num(if v == 0.0 { 0.0 } else { v }),
        _ => Scalar::Text(t.to_string()),
    }
}

fn is_none_word(s: &str) -> bool {
    s.trim().eq_ignore_ascii_case("none")
}

/// Reads `1 = Strongly disagree; 2 = Disagree`.
pub fn parse_value_labels(cell: &str) -> Result<Vec<ValueLabel>, String> {
    if is_none_word(cell) {
        return Ok(Vec::new());
    }
    let mut out: Vec<ValueLabel> = Vec::new();
    for part in raw_parts(cell) {
        let kv = split_escaped(&part, '=', 2);
        if kv.len() != 2 || kv[0].trim().is_empty() {
            return Err(format!("\"{}\" is not written as value = label", part.trim()));
        }
        let value = scalar(&kv[0]);
        if out.iter().any(|l| l.value == value) {
            return Err(format!("the value {} is labelled twice", value.display()));
        }
        out.push(ValueLabel { value, label: kv[1].trim().to_string() });
    }
    Ok(out)
}

/// The parts of a cell split on unescaped `;`, with escapes kept so a later split on `=` still sees them.
fn raw_parts(cell: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = cell.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            out.last_mut().unwrap().push('\\');
            if let Some(n) = chars.next() {
                out.last_mut().unwrap().push(n);
            }
        } else if c == ';' {
            out.push(String::new());
        } else {
            out.last_mut().unwrap().push(c);
        }
    }
    out.into_iter().filter(|p| !p.trim().is_empty()).collect()
}

/// Reads `99 = Prefer not to answer; 98; 900 to 999; blank is a valid answer`.
pub fn parse_missing(cell: &str) -> Result<MissingDecl, String> {
    let mut d = MissingDecl::default();
    if is_none_word(cell) {
        return Ok(d);
    }
    for part in raw_parts(cell) {
        let plain = split_escaped(&part, '\u{0}', 1).remove(0);
        let low = plain.trim().to_lowercase();
        if low == "blank is a valid answer" || low == "blank valid" || low == "blank is valid" {
            d.blank = BlankRule::Valid;
            continue;
        }
        if let Some((a, b)) = low.split_once(" to ") {
            if let (Ok(lo), Ok(hi)) = (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
                if d.range.is_some() {
                    return Err("only one missing range can be declared".into());
                }
                if !(lo <= hi) {
                    return Err(format!("the range {} runs backwards", plain.trim()));
                }
                d.range = Some((lo, hi));
                continue;
            }
        }
        let kv = split_escaped(&part, '=', 2);
        if kv[0].trim().is_empty() {
            return Err(format!("\"{}\" has no code before the =", part.trim()));
        }
        let value = scalar(&kv[0]);
        if d.codes.iter().any(|c| c.value == value) {
            return Err(format!("the code {} is given twice", value.display()));
        }
        let meaning = kv.get(1).map(|m| m.trim().to_string()).filter(|m| !m.is_empty());
        d.codes.push(MissingCode { value, meaning });
    }
    Ok(d)
}

pub fn parse_level(cell: &str) -> Result<Level, String> {
    match cell.trim().to_lowercase().as_str() {
        "nominal" => Ok(Level::Nominal),
        "ordinal" => Ok(Level::Ordinal),
        "scale" | "interval" | "ratio" | "continuous" => Ok(Level::Scale),
        other => Err(format!("\"{}\" is not a measurement level (nominal, ordinal or scale)", other)),
    }
}

/// A template from the rows of a table; the first row holds the column names.
pub fn from_rows(rows: &[Vec<String>]) -> Result<Template, String> {
    let header = rows.first().ok_or("the template is empty")?;
    let mut cols: BTreeMap<&str, usize> = BTreeMap::new();
    let mut ignored = Vec::new();
    for (i, h) in header.iter().enumerate() {
        let k = match key(h).as_str() {
            "name" | "variable" | "variablename" => "name",
            "newname" => "new",
            "label" | "variablelabel" => "label",
            "level" | "measurementlevel" | "measure" => "level",
            "valuelabels" => "values",
            "missingvalues" | "missing" | "missingcodes" => "missing",
            _ => {
                if !h.trim().is_empty() {
                    ignored.push(h.trim().to_string());
                }
                continue;
            }
        };
        if cols.insert(k, i).is_some() {
            return Err(format!("the template has two columns for {}", h.trim()));
        }
    }
    cols.get("name").ok_or("the template needs a column called Name")?;
    let mut t = Template { kind: "table".into(), ..Default::default() };
    if !ignored.is_empty() {
        t.problems.push(format!("These columns are not used: {}.", join_and(&ignored)));
    }
    for (r, row) in rows.iter().enumerate().skip(1) {
        let cell = |k: &str| cols.get(k).and_then(|&i| row.get(i)).map(|s| s.trim()).filter(|s| !s.is_empty());
        let Some(name) = cell("name") else {
            if row.iter().any(|c| !c.trim().is_empty()) {
                t.problems.push(format!("Row {} has no name and was skipped.", r + 1));
            }
            continue;
        };
        let place = format!("row {}", r + 1);
        let mut e = Entry { place: place.clone(), name: name.to_string(), ..Default::default() };
        e.new_name = cell("new").map(|s| s.to_string());
        if e.new_name.is_some() && name.contains('*') {
            t.problems.push(format!("Row {} gives a new name for a pattern ({}); a new name needs one variable, so it was not used.", r + 1, name));
            e.new_name = None;
        }
        e.label = cell("label").map(|s| s.to_string());
        if let Some(c) = cell("level") {
            match parse_level(c) {
                Ok(l) => e.level = Some(l),
                Err(m) => t.problems.push(format!("Row {}, Level: {}.", r + 1, m)),
            }
        }
        if let Some(c) = cell("values") {
            match parse_value_labels(c) {
                Ok(v) => e.value_labels = Some(v),
                Err(m) => t.problems.push(format!("Row {}, Value labels: {}.", r + 1, m)),
            }
        }
        if let Some(c) = cell("missing") {
            match parse_missing(c) {
                Ok(m) => e.missing = Some(m),
                Err(m) => t.problems.push(format!("Row {}, Missing values: {}.", r + 1, m)),
            }
        }
        t.entries.push(e);
    }
    Ok(t)
}

/// A template from a dictionary exported by Prism Codebook. Each variable is matched by its name, then by its original
/// name, and takes the dictionary's name, label, level, value labels and missing declarations.
pub fn from_dictionary(text: &str) -> Result<Template, String> {
    let d: Dictionary = serde_json::from_str(text).map_err(|e| format!("the file is not a Prism Codebook dictionary: {}", e))?;
    if d.format != "prism-codebook-dictionary" {
        return Err("the file is not a Prism Codebook dictionary".into());
    }
    if d.format_version > 1 {
        return Err(format!("the dictionary is format version {}, newer than this version of Prism Codebook reads (1)", d.format_version));
    }
    let entries = d
        .variables
        .into_iter()
        .map(|v| Entry {
            place: format!("`{}`", v.name),
            original_name: Some(v.original_name).filter(|o| *o != v.name),
            // A variable found by its original name takes the dictionary's name too.
            new_name: Some(v.name.clone()),
            name: v.name,
            label: Some(v.label),
            level: Some(v.level),
            value_labels: Some(v.value_labels),
            missing: Some(v.missing),
        })
        .collect();
    Ok(Template { kind: "dictionary".into(), entries, problems: Vec::new() })
}

fn value_labels_cell(ls: &[ValueLabel]) -> String {
    ls.iter().map(|l| format!("{} = {}", escape(&l.value.display()), escape(&l.label))).collect::<Vec<_>>().join("; ")
}

/// Missing declarations written as `99 = Prefer not to answer; 900 to 999`, the form [`parse_missing`] reads.
pub fn missing_cell(m: &MissingDecl) -> String {
    let mut parts: Vec<String> = m
        .codes
        .iter()
        .map(|c| match &c.meaning {
            Some(s) if !s.is_empty() => format!("{} = {}", escape(&c.value.display()), escape(s)),
            _ => escape(&c.value.display()),
        })
        .collect();
    if let Some((lo, hi)) = m.range {
        parts.push(format!("{} to {}", fmt_num(lo), fmt_num(hi)));
    }
    if m.blank == BlankRule::Valid {
        parts.push("blank is a valid answer".into());
    }
    parts.join("; ")
}

/// A template filled in from the data as it is now, one row per variable, to edit and read back or use on another
/// study.
pub fn write_csv(ds: &Dataset) -> String {
    let mut out = String::from("Name,New name,Label,Level,Value labels,Missing values\n");
    for c in &ds.columns {
        let v = &c.var;
        let cells = [v.name.clone(), String::new(), v.label.clone(), v.level.word().to_string(), value_labels_cell(&v.value_labels), missing_cell(&v.missing)];
        for (k, s) in cells.iter().enumerate() {
            if k > 0 {
                out.push(',');
            }
            csv_field(s, &mut out);
        }
        out.push('\n');
    }
    out
}

/// Whether `name` fits `pattern`, where `*` stands for any run of characters. Letter case is ignored.
pub fn fits(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let n: Vec<char> = name.to_lowercase().chars().collect();
    let (mut i, mut j) = (0usize, 0usize);
    let (mut star, mut mark) = (None::<usize>, 0usize);
    while j < n.len() {
        if i < p.len() && p[i] != '*' && p[i] == n[j] {
            i += 1;
            j += 1;
        } else if i < p.len() && p[i] == '*' {
            star = Some(i);
            mark = j;
            i += 1;
        } else if let Some(s) = star {
            i = s + 1;
            mark += 1;
            j = mark;
        } else {
            return false;
        }
    }
    while i < p.len() && p[i] == '*' {
        i += 1;
    }
    i == p.len()
}

/// Which variables one entry of the template describes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Matched {
    pub place: String,
    pub name: String,
    pub vars: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    /// The steps to add, with variable IDs; nothing creates a variable, so the IDs are known now.
    pub steps: Vec<Planned>,
    pub matched: Vec<Matched>,
    /// Entries that match no variable.
    pub unmatched: Vec<String>,
    /// Variables the template names that already are as it says.
    pub unchanged: Vec<String>,
    /// How many variables the template does not mention; they are left as they are.
    pub not_mentioned: usize,
    /// Things the person should know before applying: cells that could not be read, and parts that do not fit a
    /// variable and are left out.
    pub notes: Vec<String>,
}

fn labels_fit(v: &Variable, ls: &[ValueLabel]) -> Result<Vec<ValueLabel>, String> {
    ls.iter()
        .map(|l| match v.var_type {
            VarType::Numeric => l.value.as_f64().map(|x| ValueLabel { value: Scalar::Num(x), label: l.label.clone() }).ok_or_else(|| format!("`{}` is numeric and the label for \"{}\" is not on a number", v.name, l.value.display())),
            VarType::Date => Err(format!("`{}` is a date and dates do not take value labels", v.name)),
            VarType::Text => Ok(ValueLabel { value: Scalar::Text(l.value.display()), label: l.label.clone() }),
        })
        .collect()
}

fn missing_fits(v: &Variable, m: &MissingDecl) -> Result<MissingDecl, String> {
    let mut out = m.clone();
    match v.var_type {
        VarType::Numeric => {
            if m.blank == BlankRule::Valid {
                return Err(format!("`{}` is numeric, so a blank cannot be a valid answer", v.name));
            }
            for c in &mut out.codes {
                c.value = Scalar::Num(c.value.as_f64().ok_or_else(|| format!("`{}` is numeric and the missing code \"{}\" is not a number", v.name, c.value.display()))?);
            }
        }
        VarType::Text => {
            if m.range.is_some() {
                return Err(format!("`{}` is text, and a missing range needs a numeric variable", v.name));
            }
            for c in &mut out.codes {
                c.value = Scalar::Text(c.value.display());
            }
        }
        VarType::Date => {
            if !m.codes.is_empty() || m.range.is_some() {
                return Err(format!("`{}` is a date and dates do not take missing codes", v.name));
            }
        }
    }
    Ok(out)
}

fn names(ds: &Dataset, ids: &[String]) -> String {
    let ns: Vec<String> = ids.iter().map(|id| format!("`{}`", ds.col(id).map(|c| c.var.name.as_str()).unwrap_or(id))).collect();
    join_and(&ns)
}

/// The steps that make the data say what the template says. Each variable takes the first entry that names it
/// exactly, by its name and then by its original name; failing that, the first entry whose pattern fits its name.
pub fn plan(t: &Template, ds: &Dataset) -> Plan {
    let mut p = Plan { notes: t.problems.clone(), ..Default::default() };
    let mut matched: Vec<Vec<String>> = vec![Vec::new(); t.entries.len()];
    let mut chosen: Vec<(usize, usize)> = Vec::new(); // (column, entry)
    for (ci, c) in ds.columns.iter().enumerate() {
        let v = &c.var;
        let exact: Vec<usize> = t.entries.iter().enumerate().filter(|(_, e)| !e.name.contains('*') && e.name.eq_ignore_ascii_case(&v.name)).map(|(i, _)| i).collect();
        let by_original: Vec<usize> = t
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.original_name.as_deref().map(|o| o.eq_ignore_ascii_case(&v.original_name)).unwrap_or(false))
            .map(|(i, _)| i)
            .collect();
        let pick = if let Some(&i) = exact.first() {
            if exact.len() > 1 {
                p.notes.push(format!("`{}` is named by {}; {} is used.", v.name, join_and(&exact.iter().map(|&k| t.entries[k].place.clone()).collect::<Vec<_>>()), t.entries[i].place));
            }
            Some(i)
        } else if let Some(&i) = by_original.first() {
            Some(i)
        } else {
            t.entries.iter().position(|e| e.name.contains('*') && fits(&e.name, &v.name))
        };
        if let Some(i) = pick {
            matched[i].push(v.id.clone());
            chosen.push((ci, i));
        }
    }
    for (i, e) in t.entries.iter().enumerate() {
        if matched[i].is_empty() {
            // A dictionary's place is already the name.
            p.unmatched.push(if e.place == format!("`{}`", e.name) { e.place.clone() } else { format!("{} ({})", e.place, e.name) });
        } else {
            p.matched.push(Matched { place: e.place.clone(), name: e.name.clone(), vars: matched[i].iter().map(|id| ds.col(id).unwrap().var.name.clone()).collect() });
        }
    }
    p.not_mentioned = ds.columns.len() - chosen.len();

    // What changes, gathered so variables that take the same change share one step.
    let mut labels: Vec<(String, String)> = Vec::new();
    let mut levels: BTreeMap<&'static str, (Level, Vec<String>)> = BTreeMap::new();
    let mut vlabels: Vec<(Vec<ValueLabel>, Vec<String>)> = Vec::new();
    let mut missing: Vec<(MissingDecl, Vec<String>)> = Vec::new();
    let mut renames: Vec<(String, String)> = Vec::new();
    let mut taken: Vec<String> = ds.columns.iter().map(|c| c.var.name.to_lowercase()).collect();
    for &(ci, ei) in &chosen {
        let v = &ds.columns[ci].var;
        let e = &t.entries[ei];
        let mut changed = false;
        if let Some(l) = &e.label {
            if *l != v.label {
                labels.push((v.id.clone(), l.clone()));
                changed = true;
            }
        }
        if let Some(l) = e.level {
            if l != v.level {
                levels.entry(l.word()).or_insert((l, Vec::new())).1.push(v.id.clone());
                changed = true;
            }
        }
        if let Some(ls) = &e.value_labels {
            match labels_fit(v, ls) {
                Ok(ls) if ls != v.value_labels => {
                    match vlabels.iter_mut().find(|(k, _)| *k == ls) {
                        Some((_, ids)) => ids.push(v.id.clone()),
                        None => vlabels.push((ls, vec![v.id.clone()])),
                    }
                    changed = true;
                }
                Ok(_) => {}
                Err(m) => p.notes.push(format!("Value labels from {} are left out: {}.", e.place, m)),
            }
        }
        if let Some(m) = &e.missing {
            match missing_fits(v, m) {
                Ok(m) if m != v.missing => {
                    match missing.iter_mut().find(|(k, _)| *k == m) {
                        Some((_, ids)) => ids.push(v.id.clone()),
                        None => missing.push((m, vec![v.id.clone()])),
                    }
                    changed = true;
                }
                Ok(_) => {}
                Err(m) => p.notes.push(format!("Missing values from {} are left out: {}.", e.place, m)),
            }
        }
        if let Some(n) = &e.new_name {
            let n = n.trim();
            if n != v.name {
                if n.chars().count() > 64 {
                    p.notes.push(format!("`{}` was not renamed: `{}` is longer than 64 characters.", v.name, n));
                } else if !n.eq_ignore_ascii_case(&v.name) && taken.contains(&n.to_lowercase()) {
                    p.notes.push(format!("`{}` was not renamed: another variable is already called `{}`.", v.name, n));
                } else {
                    taken.push(n.to_lowercase());
                    renames.push((v.id.clone(), n.to_string()));
                    changed = true;
                }
            }
        }
        if !changed {
            p.unchanged.push(v.name.clone());
        }
    }
    for (id, l) in labels {
        p.steps.push(Planned { text: if l.is_empty() { format!("Remove the label of {}.", names(ds, &[id.clone()])) } else { format!("Label {}: \"{}\".", names(ds, &[id.clone()]), l) }, kind: StepKind::Relabel { var: id, label: l } });
    }
    for (_, (level, ids)) in levels {
        p.steps.push(Planned { text: format!("Set the measurement level of {} to {}.", names(ds, &ids), level.word()), kind: StepKind::SetLevel { vars: ids, level } });
    }
    for (ls, ids) in vlabels {
        let desc = if ls.is_empty() { "none".to_string() } else { ls.iter().map(|l| format!("{} = {}", l.value.display(), l.label)).collect::<Vec<_>>().join("; ") };
        p.steps.push(Planned { text: format!("Value labels for {}: {}.", names(ds, &ids), desc), kind: StepKind::SetValueLabels { vars: ids, labels: ls } });
    }
    for (m, ids) in missing {
        let mut desc = describe_missing(&m);
        if desc.is_empty() {
            desc = "none".into();
        }
        if m.blank == BlankRule::Valid {
            desc.push_str("; a blank is a valid answer");
        }
        p.steps.push(Planned { text: format!("Missing values for {}: {}.", names(ds, &ids), desc), kind: StepKind::SetMissing { vars: ids, codes: m.codes, range: m.range, blank: m.blank } });
    }
    for (id, n) in renames {
        p.steps.push(Planned { text: format!("Rename {} to `{}`.", names(ds, &[id.clone()]), n), kind: StepKind::Rename { var: id, name: n } });
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ds() -> Dataset {
        let mut d = Dataset::default();
        let mk = |id: &str, name: &str, t: VarType| Variable::new(id, name, t, Origin::Source);
        d.columns.push(Column { var: mk("v1", "id", VarType::Text), data: ColumnData::Text(vec![Some("0017".into())]), sys_reasons: Default::default() });
        d.columns.push(Column { var: mk("v2", "trust_1", VarType::Numeric), data: ColumnData::Num(vec![1.0]), sys_reasons: Default::default() });
        d.columns.push(Column { var: mk("v3", "trust_2", VarType::Numeric), data: ColumnData::Num(vec![99.0]), sys_reasons: Default::default() });
        d.columns.push(Column { var: mk("v4", "comment", VarType::Text), data: ColumnData::Text(vec![None]), sys_reasons: Default::default() });
        d
    }

    fn rows(lines: &[&[&str]]) -> Vec<Vec<String>> {
        lines.iter().map(|r| r.iter().map(|s| s.to_string()).collect()).collect()
    }

    #[test]
    fn patterns_fit_names() {
        assert!(fits("trust_*", "trust_1"));
        assert!(fits("TRUST_*", "trust_12"));
        assert!(fits("*_r", "trust_1_r"));
        assert!(fits("a*b*c", "aXXbYYc"));
        assert!(!fits("trust_*", "trusty"));
        assert!(fits("*", "anything"));
        assert!(!fits("trust", "trust_1"));
    }

    #[test]
    fn cells_read_and_write_back() {
        let ls = parse_value_labels("1 = Strongly disagree; 2 = Dis\\;agree; 5 = Strongly agree").unwrap();
        assert_eq!(ls[1].label, "Dis;agree");
        assert_eq!(parse_value_labels(&value_labels_cell(&ls)).unwrap(), ls);
        let m = parse_missing("99 = Prefer not to answer; 98; 900 to 999").unwrap();
        assert_eq!(m.codes.len(), 2);
        assert_eq!(m.codes[0].meaning.as_deref(), Some("Prefer not to answer"));
        assert_eq!(m.codes[1].meaning, None);
        assert_eq!(m.range, Some((900.0, 999.0)));
        assert_eq!(parse_missing(&missing_cell(&m)).unwrap(), m);
        let t = parse_missing("n/a = Not asked; blank is a valid answer").unwrap();
        assert_eq!(t.codes[0].value, Scalar::Text("n/a".into()));
        assert_eq!(t.blank, BlankRule::Valid);
        assert!(parse_missing("none").unwrap().is_empty());
        assert!(parse_value_labels("1 Strongly disagree").is_err());
        assert!(parse_missing("99; 99").is_err());
    }

    #[test]
    fn a_pattern_row_describes_many_variables_and_exact_names_come_first() {
        let t = from_rows(&rows(&[
            &["Name", "New name", "Label", "Level", "Value labels", "Missing values", "Comment"],
            &["trust_*", "", "", "ordinal", "1 = Low; 5 = High", "99 = Prefer not to answer", ""],
            &["trust_2", "", "I trust my coworkers", "", "", "", ""],
            &["id", "respondent", "", "", "", "", ""],
            &["nothing_*", "", "x", "", "", "", ""],
            &["comment", "", "", "", "a = b", "blank is a valid answer", ""],
        ]))
        .unwrap();
        assert!(t.problems[0].contains("Comment"));
        let d = ds();
        let p = plan(&t, &d);
        // trust_2 takes its own row, not the pattern; trust_1 takes the pattern.
        assert_eq!(p.matched[0].vars, vec!["trust_1"]);
        assert_eq!(p.matched[1].vars, vec!["trust_2"]);
        assert_eq!(p.unmatched, vec!["row 5 (nothing_*)"]);
        let texts: Vec<&str> = p.steps.iter().map(|s| s.text.as_str()).collect();
        assert!(texts.contains(&"Label `trust_2`: \"I trust my coworkers\"."), "{:?}", texts);
        assert!(texts.contains(&"Rename `id` to `respondent`."), "{:?}", texts);
        assert!(texts.iter().any(|t| t.starts_with("Value labels for `trust_1`: 1 = Low")));
        assert!(texts.iter().any(|t| t.starts_with("Missing values for `trust_1`: 99 (Prefer not to answer)")));
        assert!(texts.iter().any(|t| t.starts_with("Value labels for `comment`: a = b")));
        assert!(texts.iter().any(|t| t.starts_with("Missing values for `comment`: none; a blank is a valid answer")));
        assert_eq!(p.not_mentioned, 0);
    }

    #[test]
    fn parts_that_do_not_fit_are_named_and_left_out() {
        let t = from_rows(&rows(&[&["name", "value labels", "missing values", "new name", "level"], &["trust_1", "a = Apple", "n/a", "trust_2", "loud"]])).unwrap();
        assert!(t.problems.iter().any(|m| m.contains("not a measurement level")));
        let p = plan(&t, &ds());
        assert!(p.steps.is_empty(), "{:?}", p.steps);
        assert!(p.notes.iter().any(|m| m.contains("not on a number")));
        assert!(p.notes.iter().any(|m| m.contains("not a number")));
        assert!(p.notes.iter().any(|m| m.contains("already called `trust_2`")));
        assert_eq!(p.unchanged, vec!["trust_1"]);
    }

    #[test]
    fn a_template_written_from_the_data_changes_nothing() {
        let mut d = ds();
        d.columns[1].var.value_labels = vec![ValueLabel { value: Scalar::Num(1.0), label: "Low; really".into() }];
        d.columns[2].var.missing = MissingDecl { codes: vec![MissingCode { value: Scalar::Num(99.0), meaning: Some("a = b".into()) }], range: Some((900.0, 999.0)), blank: BlankRule::SystemMissing };
        d.columns[3].var.missing.blank = BlankRule::Valid;
        d.columns[0].var.label = "Respondent, \"quoted\"".into();
        let text = write_csv(&d);
        let rows: Vec<Vec<String>> = text.lines().map(|l| l.to_string()).map(|l| simple_csv(&l)).collect();
        let p = plan(&from_rows(&rows).unwrap(), &d);
        assert!(p.steps.is_empty(), "{:?}", p.steps);
        assert_eq!(p.unchanged.len(), 4);
    }

    #[test]
    fn a_dictionary_without_a_label_removes_the_label() {
        let mut d = ds();
        d.columns[0].var.label = "Respondent".into();
        let e = Entry { place: "`id`".into(), name: "id".into(), original_name: None, new_name: None, label: Some(String::new()), level: None, value_labels: None, missing: None };
        let p = plan(&Template { kind: "dictionary".into(), entries: vec![e], problems: Vec::new() }, &d);
        let texts: Vec<&str> = p.steps.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, vec!["Remove the label of `id`."]);
        // A dictionary entry that matches nothing is named once.
        let e = Entry { place: "`gone`".into(), name: "gone".into(), ..Default::default() };
        assert_eq!(plan(&Template { kind: "dictionary".into(), entries: vec![e], problems: Vec::new() }, &d).unmatched, vec!["`gone`"]);
    }

    fn simple_csv(line: &str) -> Vec<String> {
        let mut out = vec![String::new()];
        let mut q = false;
        let cs: Vec<char> = line.chars().collect();
        let mut i = 0;
        while i < cs.len() {
            let c = cs[i];
            if q {
                if c == '"' && cs.get(i + 1) == Some(&'"') {
                    out.last_mut().unwrap().push('"');
                    i += 1;
                } else if c == '"' {
                    q = false;
                } else {
                    out.last_mut().unwrap().push(c);
                }
            } else if c == '"' {
                q = true;
            } else if c == ',' {
                out.push(String::new());
            } else {
                out.last_mut().unwrap().push(c);
            }
            i += 1;
        }
        out
    }
}
