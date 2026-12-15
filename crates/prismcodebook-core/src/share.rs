//! Shareable copies and the disclosure report.
//!
//! A shareable copy is made from the current dataset by removing or masking the variables the person chooses. The
//! project's data and recipe are not changed. Every change is written down in a masking record, and replaced
//! identifiers are listed in a link file that stays in the project folder and is never part of the copy.
//!
//! The disclosure report lists what a person should still review: direct identifiers that remain, quasi-identifiers
//! and how many rows share each combination of them, rare values, and open-text answers. It is a review aid. It does
//! not certify that data are de-identified.

use crate::export::{esc, esc_code, html_page};
use crate::identify::{self, IdKind};
use crate::model::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;

/// Rows sharing a combination of quasi-identifiers below this count are reported, unless the person chooses another.
pub const DEFAULT_K: usize = 5;

// ---- Masking ------------------------------------------------------------------------------------------------------

/// What happens to one variable in the shareable copy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum Mask {
    /// Copied as it is.
    Keep,
    /// Left out of the copy.
    Remove,
    /// Each distinct value is replaced by a code made from it with the project's private key. The same value gets the
    /// same code in every copy made from this project, so waves still link; the codes cannot be turned back without
    /// the key or the link file.
    Pseudonymize,
    /// Values above `at` become `at`, labelled "`at` or more".
    #[serde(rename_all = "camelCase")]
    TopCode { at: f64 },
    /// Values below `at` become `at`, labelled "`at` or less".
    #[serde(rename_all = "camelCase")]
    BottomCode { at: f64 },
    /// Numbers become the start of their band, `width` wide from `start`, labelled with the band ("18 to 24").
    #[serde(rename_all = "camelCase")]
    Band { width: f64, #[serde(default)] start: f64 },
    /// Numbers are rounded to the nearest multiple of `to`, halves away from zero.
    #[serde(rename_all = "camelCase")]
    Round { to: f64 },
    /// Dates keep only their year (a number) or their year and month (text such as 2026-12).
    #[serde(rename_all = "camelCase")]
    DateTo { unit: DateUnit },
    /// Valid values held by fewer than `min` rows become blank.
    #[serde(rename_all = "camelCase")]
    SuppressRare { min: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DateUnit {
    Year,
    Month,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VarMask {
    pub var: String,
    #[serde(flatten)]
    pub mask: Mask,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ShareSpec {
    /// Variables not listed are kept as they are.
    #[serde(default)]
    pub masks: Vec<VarMask>,
    /// Put the rows in an order made from the private key, so row order says nothing about when people answered.
    #[serde(default)]
    pub shuffle_rows: bool,
}

/// One line of the masking record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaskEntry {
    pub id: String,
    pub name: String,
    pub label: String,
    pub mask: Mask,
    /// What was done, in plain language.
    pub text: String,
    /// Cells whose value changed (for a removed variable, the cells that held a value).
    pub cells_changed: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaskRecord {
    pub entries: Vec<MaskEntry>,
    pub kept: Vec<String>,
    pub removed: Vec<String>,
    pub rows: usize,
    pub shuffled: bool,
}

/// A replaced identifier and its code, for the link file that stays in the project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub var: String,
    pub value: String,
    pub code: String,
}

fn keyed_hex(key: &[u8], parts: &[&[u8]]) -> String {
    let mut h = Sha256::new();
    h.update((key.len() as u64).to_le_bytes());
    h.update(key);
    for p in parts {
        h.update((p.len() as u64).to_le_bytes());
        h.update(p);
    }
    h.finalize().iter().map(|b| format!("{:02x}", b)).collect()
}

fn cell_string(c: &Column, r: usize) -> Option<String> {
    match c.data.get(r) {
        CellRef::Sys => None,
        CellRef::Num(x) => Some(fmt_num(x)),
        CellRef::Text(t) => Some(t.to_string()),
    }
}

fn round_half_away(x: f64) -> f64 {
    if x < 0.0 {
        -((-x) + 0.5).floor()
    } else {
        (x + 0.5).floor()
    }
}

fn numbers<'a>(c: &'a Column, what: &str) -> Result<&'a Vec<f64>, String> {
    match &c.data {
        ColumnData::Num(v) => Ok(v),
        _ => Err(format!("`{}` holds {}, so it cannot be {}", c.var.name, c.var.var_type.word(), what)),
    }
}

/// Applies one mask to a column. Returns the new column (or `None` when it is removed), the record line and the
/// links for replaced values.
fn mask_column(c: &Column, mask: &Mask, key: &[u8]) -> Result<(Option<Column>, MaskEntry, Vec<Link>), String> {
    let n = c.data.len();
    let mut out = c.clone();
    let mut changed = 0usize;
    let mut links = Vec::new();
    let text: String;
    match mask {
        Mask::Keep => text = "Kept as it is.".into(),
        Mask::Remove => {
            changed = (0..n).filter(|r| !matches!(c.data.get(*r), CellRef::Sys)).count();
            let entry = MaskEntry { id: c.var.id.clone(), name: c.var.name.clone(), label: c.var.label.clone(), mask: mask.clone(), text: "Removed from the copy.".into(), cells_changed: changed };
            return Ok((None, entry, links));
        }
        Mask::Pseudonymize => {
            // Distinct valid values, in first-seen order.
            let mut codes: BTreeMap<String, String> = BTreeMap::new();
            let mut order: Vec<String> = Vec::new();
            for r in 0..n {
                if c.kind(r) != CellKind::Valid {
                    continue;
                }
                if let Some(v) = cell_string(c, r) {
                    if !codes.contains_key(&v) {
                        codes.insert(v.clone(), keyed_hex(key, &[b"pseudonym", c.var.id.as_bytes(), v.as_bytes()]));
                        order.push(v);
                    }
                }
            }
            // The shortest code length, from 12 hex digits, at which no two values share a code.
            let mut len = 12;
            loop {
                let mut seen = std::collections::HashSet::new();
                if codes.values().all(|h| seen.insert(&h[..len])) || len >= 64 {
                    break;
                }
                len += 4;
            }
            let data: Vec<Option<String>> = (0..n)
                .map(|r| {
                    if c.kind(r) == CellKind::Valid {
                        cell_string(c, r).map(|v| format!("P{}", &codes[&v][..len]))
                    } else {
                        cell_string(c, r)
                    }
                })
                .collect();
            changed = (0..n).filter(|r| c.kind(*r) == CellKind::Valid).count();
            for v in order {
                links.push(Link { var: c.var.name.clone(), value: v.clone(), code: format!("P{}", &codes[&v][..len]) });
            }
            out.data = ColumnData::Text(data);
            out.var.var_type = VarType::Text;
            out.var.level = Level::Nominal;
            out.var.value_labels.clear();
            for code in &mut out.var.missing.codes {
                code.value = Scalar::Text(code.value.display());
            }
            out.var.missing.range = None;
            text = format!("Each of the {} distinct values was replaced by a code made with the project's private key. The link from codes to values stays in the project folder.", links.len());
        }
        Mask::TopCode { at } => {
            let v = numbers(c, "top coded")?;
            let mut nv = v.clone();
            for (r, x) in nv.iter_mut().enumerate() {
                if c.valid_num(r).is_some_and(|y| y > *at) {
                    *x = *at;
                    changed += 1;
                }
            }
            out.data = ColumnData::Num(nv);
            out.var.value_labels.retain(|l| l.value.as_f64().is_none_or(|y| y < *at || c.var.missing.declares_num(y)));
            out.var.value_labels.push(ValueLabel { value: Scalar::Num(*at), label: format!("{} or more", fmt_num(*at)) });
            text = format!("Values above {0} became {0}, labelled \"{0} or more\".", fmt_num(*at));
        }
        Mask::BottomCode { at } => {
            let v = numbers(c, "bottom coded")?;
            let mut nv = v.clone();
            for (r, x) in nv.iter_mut().enumerate() {
                if c.valid_num(r).is_some_and(|y| y < *at) {
                    *x = *at;
                    changed += 1;
                }
            }
            out.data = ColumnData::Num(nv);
            out.var.value_labels.retain(|l| l.value.as_f64().is_none_or(|y| y > *at || c.var.missing.declares_num(y)));
            out.var.value_labels.push(ValueLabel { value: Scalar::Num(*at), label: format!("{} or less", fmt_num(*at)) });
            text = format!("Values below {0} became {0}, labelled \"{0} or less\".", fmt_num(*at));
        }
        Mask::Band { width, start } => {
            if !(*width > 0.0) {
                return Err(format!("the band width for `{}` must be above 0", c.var.name));
            }
            let v = numbers(c, "put in bands")?;
            let mut nv = v.clone();
            let mut bands: Vec<f64> = Vec::new();
            for (r, x) in nv.iter_mut().enumerate() {
                if let Some(y) = c.valid_num(r) {
                    let b = start + ((y - start) / width).floor() * width;
                    if b != y {
                        changed += 1;
                    }
                    *x = b;
                    if !bands.contains(&b) {
                        bands.push(b);
                    }
                }
            }
            bands.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let whole = width.fract() == 0.0 && start.fract() == 0.0 && (0..n).all(|r| c.valid_num(r).is_none_or(|y| y.fract() == 0.0));
            out.data = ColumnData::Num(nv);
            out.var.value_labels.retain(|l| l.value.as_f64().is_some_and(|y| c.var.missing.declares_num(y)));
            for b in &bands {
                let label = if whole { format!("{} to {}", fmt_num(*b), fmt_num(b + width - 1.0)) } else { format!("{} to under {}", fmt_num(*b), fmt_num(b + width)) };
                out.var.value_labels.push(ValueLabel { value: Scalar::Num(*b), label });
            }
            out.var.level = Level::Ordinal;
            text = format!("Values became the start of their band, {} wide from {}; each band is labelled.", fmt_num(*width), fmt_num(*start));
        }
        Mask::Round { to } => {
            if !(*to > 0.0) {
                return Err(format!("the rounding unit for `{}` must be above 0", c.var.name));
            }
            let v = numbers(c, "rounded")?;
            let mut nv = v.clone();
            for (r, x) in nv.iter_mut().enumerate() {
                if let Some(y) = c.valid_num(r) {
                    let z = round_half_away(y / to) * to;
                    // Keep the result free of binary noise such as 0.30000000000000004.
                    let z: f64 = format!("{:.12}", z).parse().unwrap_or(z);
                    if z != y {
                        changed += 1;
                    }
                    *x = z;
                }
            }
            out.data = ColumnData::Num(nv);
            text = format!("Values were rounded to the nearest multiple of {}.", fmt_num(*to));
        }
        Mask::DateTo { unit } => {
            if c.var.var_type != VarType::Date && !looks_like_dates(c) {
                return Err(format!("`{}` is not a date", c.var.name));
            }
            let get = |r: usize| -> Option<String> {
                match c.data.get(r) {
                    CellRef::Text(t) => Some(t.to_string()),
                    _ => None,
                }
            };
            match unit {
                DateUnit::Year => {
                    let nv: Vec<f64> = (0..n).map(|r| get(r).and_then(|t| t.get(0..4).and_then(|y| y.parse::<f64>().ok())).unwrap_or(f64::NAN)).collect();
                    changed = nv.iter().filter(|x| !x.is_nan()).count();
                    out.data = ColumnData::Num(nv);
                    out.var.var_type = VarType::Numeric;
                    out.var.level = Level::Scale;
                    text = "Dates were cut to their year.".into();
                }
                DateUnit::Month => {
                    let nv: Vec<Option<String>> = (0..n).map(|r| get(r).and_then(|t| t.get(0..7).map(String::from))).collect();
                    changed = nv.iter().filter(|x| x.is_some()).count();
                    out.data = ColumnData::Text(nv);
                    out.var.var_type = VarType::Text;
                    out.var.level = Level::Ordinal;
                    text = "Dates were cut to their year and month.".into();
                }
            }
            out.var.value_labels.clear();
            out.var.missing = MissingDecl::default();
        }
        Mask::SuppressRare { min } => {
            let mut counts: HashMap<String, usize> = HashMap::new();
            for r in 0..n {
                if c.kind(r) == CellKind::Valid {
                    if let Some(v) = cell_string(c, r) {
                        *counts.entry(v).or_default() += 1;
                    }
                }
            }
            let rare: Vec<&String> = counts.iter().filter(|(_, k)| **k < *min).map(|(v, _)| v).collect();
            let reason = format!("Suppressed: fewer than {} rows held this value.", min);
            match &mut out.data {
                ColumnData::Num(v) => {
                    for (r, x) in v.iter_mut().enumerate() {
                        if c.kind(r) == CellKind::Valid && rare.contains(&&fmt_num(*x)) {
                            *x = f64::NAN;
                            out.sys_reasons.insert(r, reason.clone());
                            changed += 1;
                        }
                    }
                }
                ColumnData::Text(v) => {
                    for (r, x) in v.iter_mut().enumerate() {
                        if c.kind(r) == CellKind::Valid && x.as_ref().is_some_and(|s| rare.contains(&s)) {
                            *x = None;
                            out.sys_reasons.insert(r, reason.clone());
                            changed += 1;
                        }
                    }
                }
            }
            text = format!("{} value{} held by fewer than {} rows became blank ({} cell{}).", rare.len(), if rare.len() == 1 { "" } else { "s" }, min, changed, if changed == 1 { "" } else { "s" });
        }
    }
    if !matches!(mask, Mask::Keep) {
        out.var.history.push(VarEvent { step: "share".into(), text: format!("In this shareable copy: {}", text) });
    }
    let entry = MaskEntry { id: c.var.id.clone(), name: c.var.name.clone(), label: c.var.label.clone(), mask: mask.clone(), text, cells_changed: changed };
    Ok((Some(out), entry, links))
}

/// Makes the shareable copy. `key` is the project's private key.
pub fn apply(ds: &Dataset, spec: &ShareSpec, key: &[u8]) -> Result<(Dataset, MaskRecord, Vec<Link>), String> {
    for m in &spec.masks {
        if ds.col(&m.var).is_none() {
            return Err(format!("variable {} is not in the data", m.var));
        }
    }
    let mut out = Dataset { columns: Vec::new(), rows: ds.rows.clone(), ..Default::default() };
    let mut entries = Vec::new();
    let mut links = Vec::new();
    let mut kept = Vec::new();
    let mut removed = Vec::new();
    for c in &ds.columns {
        let mask = spec.masks.iter().rev().find(|m| m.var == c.var.id).map(|m| m.mask.clone()).unwrap_or(Mask::Keep);
        let (col, entry, l) = mask_column(c, &mask, key)?;
        links.extend(l);
        match col {
            Some(col) => {
                if mask == Mask::Keep {
                    kept.push(c.var.name.clone());
                } else {
                    entries.push(entry);
                }
                out.columns.push(col);
            }
            None => {
                removed.push(c.var.name.clone());
                entries.push(entry);
            }
        }
    }
    if spec.shuffle_rows && out.n_rows() > 1 {
        let mut order: Vec<(String, usize)> = (0..out.n_rows()).map(|r| (keyed_hex(key, &[b"rows", &(out.rows[r] as u64).to_le_bytes()]), r)).collect();
        order.sort();
        let idx: Vec<usize> = order.into_iter().map(|(_, r)| r).collect();
        out = reorder(&out, &idx);
    }
    // Row numbers would point back at the source file.
    out.rows = (1..=out.n_rows()).collect();
    let record = MaskRecord { entries, kept, removed, rows: out.n_rows(), shuffled: spec.shuffle_rows };
    Ok((out, record, links))
}

fn reorder(ds: &Dataset, idx: &[usize]) -> Dataset {
    let columns = ds
        .columns
        .iter()
        .map(|c| {
            let data = match &c.data {
                ColumnData::Num(v) => ColumnData::Num(idx.iter().map(|&r| v[r]).collect()),
                ColumnData::Text(v) => ColumnData::Text(idx.iter().map(|&r| v[r].clone()).collect()),
            };
            let mut reasons = BTreeMap::new();
            for (new, &old) in idx.iter().enumerate() {
                if let Some(x) = c.sys_reasons.get(&old) {
                    reasons.insert(new, x.clone());
                }
            }
            Column { var: c.var.clone(), data, sys_reasons: reasons }
        })
        .collect();
    Dataset { columns, rows: idx.iter().map(|&r| ds.rows[r]).collect(), ..Default::default() }
}

// ---- Suggestions --------------------------------------------------------------------------------------------------

/// Words in a variable's name or label that suggest a quasi-identifier: something that, combined with others, can
/// single a person out.
const QUASI_WORDS: &[&str] = &[
    "age", "gender", "sex", "race", "ethnic", "birth", "dob", "zip", "postcode", "postal", "occupation", "job", "profession", "income", "salary", "wage", "education", "degree",
    "marital", "married", "country", "region", "state", "province", "city", "county", "town", "district", "department", "dept", "unit", "team", "site", "school", "employer",
    "tenure", "ward", "language", "religion", "nationality", "citizenship", "disability", "veteran", "height", "weight", "children", "household",
];

fn words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}

/// Whether a variable is an answer to a scale's item, or a score made from such answers: it is in a scale, reverse
/// coded, or one of three or more variables named alike (`tb_1`, `tb_2`) that share the same response labels. The wording of
/// such an item ("I feel at home on this team") says what was asked, not who answered.
fn is_scale_answer(ds: &Dataset, c: &Column) -> bool {
    let v = &c.var;
    if v.var_type != VarType::Numeric {
        return false;
    }
    if !v.scale.scales.is_empty() || v.scale.reversed {
        return true;
    }
    let stem = |n: &str| {
        let s = n.trim_end_matches(|ch: char| ch.is_ascii_digit());
        (s.len() < n.len() && !s.is_empty()).then(|| s.to_lowercase())
    };
    let Some(mine) = stem(&v.name) else { return false };
    v.value_labels.len() >= 3 && ds.columns.iter().filter(|o| o.var.value_labels == v.value_labels && stem(&o.var.name).as_ref() == Some(&mine)).count() >= 3
}

/// Why a variable looks like a quasi-identifier, if it does.
pub fn quasi_reason(ds: &Dataset, c: &Column) -> Option<String> {
    let v = &c.var;
    if v.role == Role::Identifier || is_scale_answer(ds, c) {
        return None;
    }
    if v.var_type == VarType::Date || looks_like_dates(c) {
        return Some("it holds dates".into());
    }
    // A line in the same grid as a scale's items (an attention check) has the grid's question before " - ", which says
    // nothing about this line; only its own words count.
    let label = match v.label.split_once(" - ") {
        Some((grid, own)) if ds.columns.iter().any(|o| o.var.label.split_once(" - ").is_some_and(|(g, _)| g == grid) && is_scale_answer(ds, o)) => own,
        _ => v.label.as_str(),
    };
    let ws: Vec<String> = words(&v.name).into_iter().chain(words(label)).collect();
    for q in QUASI_WORDS {
        // "age" should match "age" and "age_years" but not "page" or "usage".
        if ws.iter().any(|w| w == q || (q.len() > 3 && w.starts_with(q)) || (w.starts_with(q) && w[q.len()..].chars().all(|c| c.is_ascii_digit()))) {
            return Some(format!("its name or label mentions \"{}\"", q));
        }
    }
    None
}

/// Words in a text variable's name or label that mark free-text answers.
const OPEN_WORDS: &[&str] = &["comment", "comments", "feedback", "remark", "remarks", "note", "notes", "explain", "explanation", "describe", "description", "suggestion", "suggestions", "specify", "verbatim", "opentext", "freetext", "why"];

/// Whether a text column holds dates written as ISO 8601 (`2026-10-01`, with a time, `2026-10-01 08:30:00`, or
/// shortened to the month, `2026-10`), as a CSV file brings them in until the person makes the column a date, and as
/// a copy holds them after shortening. A column with declared codes is not.
pub fn looks_like_dates(c: &Column) -> bool {
    static ISO: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let iso = ISO.get_or_init(|| regex::Regex::new(r"^\d{4}-\d{2}(?:-\d{2}(?:[ T]\d{2}:\d{2}(?::\d{2}(?:\.\d+)?)?)?)?$").unwrap());
    if c.var.var_type != VarType::Text || !c.var.missing.codes.is_empty() {
        return false;
    }
    let mut any = false;
    for r in 0..c.data.len() {
        if let CellRef::Text(t) = c.data.get(r) {
            let t = t.trim();
            if t.is_empty() {
                continue;
            }
            if !iso.is_match(t) {
                return false;
            }
            any = true;
        }
    }
    any
}

/// Whether a text variable holds free text answers rather than codes.
fn is_open_text(c: &Column) -> bool {
    if c.var.var_type != VarType::Text || c.var.role == Role::Identifier {
        return false;
    }
    let vals: Vec<&str> = (0..c.data.len())
        .filter_map(|r| match c.data.get(r) {
            CellRef::Text(t) if !t.trim().is_empty() => Some(t),
            _ => None,
        })
        .collect();
    if vals.is_empty() || looks_like_dates(c) || identify::name_hint(&c.var.name).is_some() {
        return false;
    }
    // Phone and identification numbers written with spaces are not answers in words.
    let numberish = |t: &&str| t.chars().all(|ch| ch.is_ascii_digit() || " +-().".contains(ch));
    if vals.iter().filter(|t| numberish(t)).count() * 2 > vals.len() {
        return false;
    }
    // A name such as "comment" or "please specify" says so whatever the answers look like.
    let ws: Vec<String> = words(&c.var.name).into_iter().chain(words(&c.var.label)).collect();
    if ws.iter().any(|w| OPEN_WORDS.iter().any(|o| w == o || (o.len() > 4 && w.starts_with(o)))) {
        return true;
    }
    let distinct: std::collections::HashSet<&str> = vals.iter().copied().collect();
    let mean_len = vals.iter().map(|v| v.chars().count()).sum::<usize>() as f64 / vals.len() as f64;
    (distinct.len() > 20 || distinct.len() * 2 > vals.len()) && mean_len >= 12.0 && vals.iter().any(|v| v.contains(' '))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub var: String,
    pub name: String,
    #[serde(flatten)]
    pub mask: Mask,
    pub reason: String,
    /// The variable looks like a quasi-identifier, so it belongs in the disclosure check.
    pub quasi: bool,
    /// The variable holds dates, as a date or as ISO text, so it can be shortened to its year or month.
    pub dates: bool,
}

/// A starting point for the person to review: identifiers are replaced by codes, contact details, addresses, names
/// and open text are removed, dates of birth keep their year, and everything else is kept.
pub fn suggest(ds: &Dataset) -> Vec<Suggestion> {
    let findings = identify::find(ds);
    ds.columns
        .iter()
        .map(|c| {
            let v = &c.var;
            let mine: Vec<&identify::Finding> = findings.iter().filter(|f| f.var == v.id).collect();
            let f = mine.iter().find(|f| f.kind != IdKind::ColumnName).or_else(|| mine.first());
            // A finding from the column's name alone says what the name suggests.
            let kind = f.map(|f| if f.kind == IdKind::ColumnName { identify::name_hint(&v.name).or_else(|| identify::name_hint(&v.original_name)).map(|h| h.0).unwrap_or(f.kind) } else { f.kind });
            let quasi = quasi_reason(ds, c);
            let dates = v.var_type == VarType::Date || looks_like_dates(c);
            let (mask, reason) = if v.role == Role::Identifier {
                (Mask::Pseudonymize, "It identifies respondents.".to_string())
            } else if is_open_text(c) {
                let mut kinds: Vec<&str> = mine.iter().filter(|f| f.kind != IdKind::ColumnName).map(|f| f.kind.word()).collect();
                kinds.dedup();
                let also = if kinds.is_empty() { String::new() } else { format!(", and some hold {}", crate::steps::join_and(&kinds.iter().map(|k| k.to_string()).collect::<Vec<_>>())) };
                (Mask::Remove, format!("It holds open-text answers, which can name people or places{}.", also))
            } else if let Some(kind) = kind {
                match kind {
                    IdKind::DateOfBirth if dates => (Mask::DateTo { unit: DateUnit::Year }, "It looks like dates of birth; the copy keeps the year.".to_string()),
                    IdKind::Postcode => (Mask::Remove, "It may hold postcodes, and a full postcode points to a few households.".to_string()),
                    IdKind::DateOfBirth | IdKind::ColumnName if quasi.is_some() => (Mask::Keep, format!("It may hold {}; review it in the disclosure check.", kind.word())),
                    _ => (Mask::Remove, format!("It may hold {}.", kind.word())),
                }
            } else if dates {
                // Exact dates of events, with other details, can single a person out (Jason, 2026-12-09: year and month).
                (Mask::DateTo { unit: DateUnit::Month }, "It holds dates; the copy keeps the year and month.".to_string())
            } else {
                (Mask::Keep, String::new())
            };
            Suggestion { var: v.id.clone(), name: v.name.clone(), mask, reason, quasi: quasi.is_some(), dates }
        })
        .collect()
}

// ---- Disclosure report --------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuasiVar {
    pub id: String,
    pub name: String,
    pub why: String,
    pub distinct: usize,
    /// Values held by fewer than k rows, with their counts (at most 20).
    pub rare: Vec<(String, usize)>,
    pub rare_total: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectId {
    pub name: String,
    pub what: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenText {
    pub name: String,
    pub rows: usize,
    pub findings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Disclosure {
    pub rows: usize,
    pub k: usize,
    pub direct: Vec<DirectId>,
    pub quasi: Vec<QuasiVar>,
    /// Distinct combinations of the quasi-identifiers. A missing value counts as a value of its own.
    pub classes: usize,
    /// How many of those combinations hold a missing value (a blank or a declared missing code).
    #[serde(default)]
    pub classes_missing: usize,
    /// The fewest rows sharing one combination.
    pub smallest: usize,
    /// Rows whose combination no other row has.
    pub unique_rows: usize,
    /// Rows whose combination fewer than k rows share.
    pub rows_below_k: usize,
    pub open_text: Vec<OpenText>,
    /// Repository or institution rules applied. None are applied until a target is named.
    pub rules: Vec<String>,
}

/// Reviews `ds` for disclosure risk. `quasi` lists the quasi-identifiers by ID; `None` uses the suggested ones.
pub fn disclosure(ds: &Dataset, quasi: Option<&[String]>, k: usize) -> Disclosure {
    let k = k.max(2);
    let findings = identify::find(ds);
    let mut direct: Vec<DirectId> = Vec::new();
    for c in &ds.columns {
        if c.var.role == Role::Identifier {
            let pseudo = c.var.history.iter().any(|h| h.step == "share" && h.text.contains("code made with the project's private key"));
            if !pseudo {
                direct.push(DirectId { name: c.var.name.clone(), what: "It identifies respondents.".into() });
            }
        }
    }
    for f in &findings {
        if matches!(f.kind, IdKind::ColumnName) && ds.col(&f.var).is_some_and(|c| quasi_reason(ds, c).is_some()) {
            continue;
        }
        if matches!(f.kind, IdKind::Postcode | IdKind::DateOfBirth) && ds.col(&f.var).is_some_and(|c| quasi_reason(ds, c).is_some()) {
            continue;
        }
        if ds.col(&f.var).is_some_and(|c| is_open_text(c)) {
            continue;
        }
        direct.push(DirectId { name: f.name.clone(), what: identify::describe(f) });
    }
    let chosen: Vec<&Column> = match quasi {
        Some(ids) => ds.columns.iter().filter(|c| ids.contains(&c.var.id)).collect(),
        None => ds.columns.iter().filter(|c| quasi_reason(ds, c).is_some()).collect(),
    };
    let n = ds.n_rows();
    let key = |c: &Column, r: usize| -> String {
        match c.kind(r) {
            CellKind::SystemMissing => "(blank)".into(),
            _ => cell_string(c, r).unwrap_or_default(),
        }
    };
    let mut quasi_vars = Vec::new();
    for c in &chosen {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for r in 0..n {
            *counts.entry(key(c, r)).or_default() += 1;
        }
        let mut rare: Vec<(String, usize)> = counts.iter().filter(|(_, x)| **x < k).map(|(v, x)| (v.clone(), *x)).collect();
        rare.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
        let rare_total = rare.len();
        rare.truncate(20);
        quasi_vars.push(QuasiVar {
            id: c.var.id.clone(),
            name: c.var.name.clone(),
            why: quasi_reason(ds, c).unwrap_or_else(|| "chosen by the person".into()),
            distinct: counts.len(),
            rare,
            rare_total,
        });
    }
    let mut classes: HashMap<Vec<String>, usize> = HashMap::new();
    let mut with_missing: std::collections::HashSet<Vec<String>> = Default::default();
    if !chosen.is_empty() {
        for r in 0..n {
            let k: Vec<String> = chosen.iter().map(|c| key(c, r)).collect();
            if chosen.iter().any(|c| c.kind(r) != CellKind::Valid) {
                with_missing.insert(k.clone());
            }
            *classes.entry(k).or_default() += 1;
        }
    }
    let smallest = classes.values().copied().min().unwrap_or(0);
    let unique_rows = classes.values().filter(|x| **x == 1).count();
    let rows_below_k = classes.values().filter(|x| **x < k).sum();
    let open_text = ds
        .columns
        .iter()
        .filter(|c| is_open_text(c))
        .map(|c| OpenText {
            name: c.var.name.clone(),
            rows: (0..n).filter(|r| matches!(c.data.get(*r), CellRef::Text(t) if !t.trim().is_empty())).count(),
            findings: findings.iter().filter(|f| f.var == c.var.id).map(identify::describe).collect(),
        })
        .collect();
    Disclosure { rows: n, k, direct, quasi: quasi_vars, classes: classes.len(), classes_missing: with_missing.len(), smallest, unique_rows, rows_below_k, open_text, rules: Vec::new() }
}

pub const NOT_CERTIFIED: &str = "This report lists what a person should review before data are shared. It is made by searching for common patterns and counting combinations of values; it does not certify that the data are de-identified, and it cannot see information outside this file that could be linked to it.";

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", n, if n == 1 { one } else { many })
}

/// Says how many of the combinations hold a missing value, or nothing when none does.
fn missing_note(d: &Disclosure) -> String {
    if d.classes_missing == 0 {
        return String::new();
    }
    format!(
        " A missing value counts as a value of its own: {} of the {} {} at least one, so a count of complete rows only gives {}.",
        d.classes_missing,
        plural(d.classes, "combination", "combinations"),
        if d.classes_missing == 1 { "holds" } else { "hold" },
        d.classes - d.classes_missing
    )
}

/// The disclosure report as Markdown.
pub fn disclosure_md(d: &Disclosure, title: &str) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "# {}\n\n{}\n", title, NOT_CERTIFIED);
    let _ = writeln!(s, "## Direct identifiers\n");
    if d.direct.is_empty() {
        let _ = writeln!(s, "None found.\n");
    } else {
        for x in &d.direct {
            let _ = writeln!(s, "- `{}`: {}", x.name, x.what);
        }
        s.push('\n');
    }
    let _ = writeln!(s, "## Quasi-identifiers\n");
    if d.quasi.is_empty() {
        let _ = writeln!(s, "None chosen.\n");
    } else {
        let _ = writeln!(
            s,
            "Checked together: {}. Across {}, they form {}. The smallest group has {}; {} {} a combination no other row has, and {} {} in groups of fewer than {}.{}\n",
            d.quasi.iter().map(|q| format!("`{}`", q.name)).collect::<Vec<_>>().join(", "),
            plural(d.rows, "row", "rows"),
            plural(d.classes, "combination", "combinations"),
            plural(d.smallest, "row", "rows"),
            plural(d.unique_rows, "row", "rows"),
            if d.unique_rows == 1 { "has" } else { "have" },
            plural(d.rows_below_k, "row", "rows"),
            if d.rows_below_k == 1 { "is" } else { "are" },
            d.k,
            missing_note(d)
        );
        let _ = writeln!(s, "| Variable | Why | Distinct values | Values held by fewer than {} rows |\n|---|---|---|---|", d.k);
        for q in &d.quasi {
            let rare = if q.rare.is_empty() { "none".to_string() } else { rare_text(q) };
            let _ = writeln!(s, "| `{}` | {} | {} | {} |", q.name, q.why, q.distinct, rare.replace('|', "\\|"));
        }
        s.push('\n');
    }
    let _ = writeln!(s, "## Open-text answers\n");
    if d.open_text.is_empty() {
        let _ = writeln!(s, "None found.\n");
    } else {
        for o in &d.open_text {
            let _ = writeln!(s, "- `{}`: {} with text to read before sharing.{}", o.name, plural(o.rows, "row", "rows"), if o.findings.is_empty() { String::new() } else { format!(" {}", o.findings.join(" ")) });
        }
        s.push('\n');
    }
    let _ = writeln!(s, "## Repository and institution rules\n");
    if d.rules.is_empty() {
        let _ = writeln!(s, "None applied, because no repository or institution was named.");
    } else {
        for r in &d.rules {
            let _ = writeln!(s, "- {}", r);
        }
    }
    s
}

fn rare_text(q: &QuasiVar) -> String {
    let mut t = q.rare.iter().map(|(v, n)| format!("{} ({})", v, n)).collect::<Vec<_>>().join(", ");
    if q.rare_total > q.rare.len() {
        t.push_str(&format!(" and {} more", q.rare_total - q.rare.len()));
    }
    t
}

/// The disclosure report as an accessible web page.
pub fn disclosure_html(d: &Disclosure, title: &str) -> String {
    let mut b = String::new();
    let _ = writeln!(b, "<h1>{}</h1>\n<p class=\"warn\">{}</p>", esc(title), esc(NOT_CERTIFIED));
    let _ = writeln!(b, "<h2>Direct identifiers</h2>");
    if d.direct.is_empty() {
        b.push_str("<p>None found.</p>\n");
    } else {
        b.push_str("<ul>\n");
        for x in &d.direct {
            let _ = writeln!(b, "<li><code>{}</code>: {}</li>", esc(&x.name), esc_code(&x.what));
        }
        b.push_str("</ul>\n");
    }
    let _ = writeln!(b, "<h2>Quasi-identifiers</h2>");
    if d.quasi.is_empty() {
        b.push_str("<p>None chosen.</p>\n");
    } else {
        let _ = writeln!(
            b,
            "<p>Across {}, the quasi-identifiers form {}. The smallest group has {}; {} {} a combination no other row has, and {} {} in groups of fewer than {}.{}</p>",
            plural(d.rows, "row", "rows"),
            plural(d.classes, "combination", "combinations"),
            plural(d.smallest, "row", "rows"),
            plural(d.unique_rows, "row", "rows"),
            if d.unique_rows == 1 { "has" } else { "have" },
            plural(d.rows_below_k, "row", "rows"),
            if d.rows_below_k == 1 { "is" } else { "are" },
            d.k,
            missing_note(d)
        );
        let _ = writeln!(b, "<table>\n<caption>Quasi-identifiers checked together</caption>\n<thead><tr><th scope=\"col\">Variable</th><th scope=\"col\">Why</th><th scope=\"col\">Distinct values</th><th scope=\"col\">Values held by fewer than {} rows</th></tr></thead>\n<tbody>", d.k);
        for q in &d.quasi {
            let rare = if q.rare.is_empty() { "none".to_string() } else { rare_text(q) };
            let _ = writeln!(b, "<tr><th scope=\"row\"><code>{}</code></th><td>{}</td><td>{}</td><td>{}</td></tr>", esc(&q.name), esc(&q.why), q.distinct, esc(&rare));
        }
        b.push_str("</tbody>\n</table>\n");
    }
    let _ = writeln!(b, "<h2>Open-text answers</h2>");
    if d.open_text.is_empty() {
        b.push_str("<p>None found.</p>\n");
    } else {
        b.push_str("<ul>\n");
        for o in &d.open_text {
            let _ = writeln!(b, "<li><code>{}</code>: {} with text to read before sharing.{}</li>", esc(&o.name), plural(o.rows, "row", "rows"), if o.findings.is_empty() { String::new() } else { format!(" {}", esc_code(&o.findings.join(" "))) });
        }
        b.push_str("</ul>\n");
    }
    let _ = writeln!(b, "<h2>Repository and institution rules</h2>");
    if d.rules.is_empty() {
        b.push_str("<p>None applied, because no repository or institution was named.</p>\n");
    } else {
        b.push_str("<ul>\n");
        for r in &d.rules {
            let _ = writeln!(b, "<li>{}</li>", esc(r));
        }
        b.push_str("</ul>\n");
    }
    html_page(title, &b)
}

/// Where a shareable copy came from, for the masking record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareSource {
    pub project: String,
    pub source_file: String,
    pub source_sha256: String,
    pub recipe_version: u32,
    pub created: String,
}

/// The masking record as Markdown: the explicit list of what was removed or masked.
pub fn record_md(r: &MaskRecord, src: &ShareSource) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "# Masking record\n");
    let _ = writeln!(
        s,
        "A shareable copy of the project \"{}\", made on {} from the source file {} (SHA-256 `{}`) and recipe version {}. The project's own data and recipe were not changed.\n",
        src.project, src.created, src.source_file, src.source_sha256, src.recipe_version
    );
    let _ = writeln!(s, "The copy has {} and {}.{}\n", plural(r.rows, "row", "rows"), plural(r.kept.len() + r.entries.iter().filter(|e| e.mask != Mask::Remove).count(), "variable", "variables"), if r.shuffled { " Its rows are in a new order." } else { "" });
    let _ = writeln!(s, "## Removed or masked\n");
    if r.entries.is_empty() {
        let _ = writeln!(s, "Nothing was removed or masked.\n");
    } else {
        let _ = writeln!(s, "| Variable | ID | What was done | Cells changed |\n|---|---|---|---|");
        for e in &r.entries {
            let _ = writeln!(s, "| `{}` | {} | {} | {} |", e.name, e.id, e.text.replace('|', "\\|"), e.cells_changed);
        }
        s.push('\n');
    }
    let _ = writeln!(s, "## Kept as they are\n");
    if r.kept.is_empty() {
        let _ = writeln!(s, "None.");
    } else {
        let _ = writeln!(s, "{}", r.kept.iter().map(|n| format!("`{}`", n)).collect::<Vec<_>>().join(", "));
    }
    s
}

/// The masking record as an accessible web page.
pub fn record_html(r: &MaskRecord, src: &ShareSource) -> String {
    let mut b = String::new();
    let _ = writeln!(b, "<h1>Masking record</h1>");
    let _ = writeln!(
        b,
        "<p class=\"meta\">A shareable copy of the project \"{}\", made on {} from the source file {} (SHA-256 <code>{}</code>) and recipe version {}. The project's own data and recipe were not changed.</p>",
        esc(&src.project),
        esc(&src.created),
        esc(&src.source_file),
        esc(&src.source_sha256),
        src.recipe_version
    );
    let _ = writeln!(b, "<p>The copy has {} and {}.{}</p>", plural(r.rows, "row", "rows"), plural(r.kept.len() + r.entries.iter().filter(|e| e.mask != Mask::Remove).count(), "variable", "variables"), if r.shuffled { " Its rows are in a new order." } else { "" });
    let _ = writeln!(b, "<h2>Removed or masked</h2>");
    if r.entries.is_empty() {
        b.push_str("<p>Nothing was removed or masked.</p>\n");
    } else {
        b.push_str("<table>\n<caption>Variables removed or masked</caption>\n<thead><tr><th scope=\"col\">Variable</th><th scope=\"col\">ID</th><th scope=\"col\">What was done</th><th scope=\"col\">Cells changed</th></tr></thead>\n<tbody>\n");
        for e in &r.entries {
            let _ = writeln!(b, "<tr><th scope=\"row\"><code>{}</code></th><td>{}</td><td>{}</td><td>{}</td></tr>", esc(&e.name), esc(&e.id), esc_code(&e.text), e.cells_changed);
        }
        b.push_str("</tbody>\n</table>\n");
    }
    let _ = writeln!(b, "<h2>Kept as they are</h2>");
    if r.kept.is_empty() {
        b.push_str("<p>None.</p>\n");
    } else {
        let _ = writeln!(b, "<p>{}</p>", r.kept.iter().map(|n| format!("<code>{}</code>", esc(n))).collect::<Vec<_>>().join(", "));
    }
    html_page("Masking record", &b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn col(id: &str, name: &str, t: VarType, data: ColumnData) -> Column {
        let mut var = Variable::new(id, name, t, Origin::Source);
        var.original_name = name.into();
        Column { var, data, sys_reasons: Default::default() }
    }

    fn ds() -> Dataset {
        let mut rid = col("v1", "RespondentID", VarType::Text, ColumnData::Text(["0001", "0002", "0003", "0004", "0005", "0006"].iter().map(|s| Some(s.to_string())).collect()));
        rid.var.role = Role::Identifier;
        let mut age = col("v2", "age", VarType::Numeric, ColumnData::Num(vec![19.0, 23.0, 37.0, 91.0, 99.0, f64::NAN]));
        age.var.missing.codes.push(MissingCode { value: Scalar::Num(99.0), meaning: Some("Refused".into()) });
        let gender = col("v3", "gender", VarType::Numeric, ColumnData::Num(vec![1.0, 1.0, 2.0, 2.0, 1.0, 3.0]));
        let email = col("v4", "contact", VarType::Text, ColumnData::Text(vec![Some("a@example.org".into()), None, Some("b@example.org".into()), None, None, None]));
        let comment = col(
            "v5",
            "comment",
            VarType::Text,
            ColumnData::Text(vec![
                Some("The new rota works well for me".into()),
                Some("Too many meetings on Mondays".into()),
                Some("Please fix the heating in block C".into()),
                None,
                Some("More training for new staff please".into()),
                Some("My manager listens to the whole team".into()),
            ]),
        );
        let seen = col("v6", "joined", VarType::Date, ColumnData::Text(vec![Some("2021-03-04".into()), Some("2019-11-30".into()), None, Some("2024-01-02".into()), Some("2020-06-15".into()), Some("2020-06-16".into())]));
        Dataset { columns: vec![rid, age, gender, email, comment, seen], rows: (1..=6).collect(), ..Default::default() }
    }

    #[test]
    fn suggestions_cover_identifiers_contact_details_and_open_text() {
        let s = suggest(&ds());
        let get = |n: &str| s.iter().find(|x| x.name == n).unwrap().clone();
        assert_eq!(get("RespondentID").mask, Mask::Pseudonymize);
        assert_eq!(get("contact").mask, Mask::Remove);
        assert_eq!(get("comment").mask, Mask::Remove);
        assert_eq!(get("age").mask, Mask::Keep);
        assert!(get("age").quasi && get("gender").quasi && get("joined").quasi);
        assert!(!get("comment").quasi);
        // Dates of events keep their year and month.
        assert_eq!(get("joined").mask, Mask::DateTo { unit: DateUnit::Month });
        let mut d = ds();
        d.columns.push(col("v7", "postcode", VarType::Text, ColumnData::Text(vec![Some("ZZ1 1BH".into()); 6])));
        let p = suggest(&d).into_iter().find(|x| x.name == "postcode").unwrap();
        assert_eq!((p.mask, p.quasi), (Mask::Remove, true));
    }

    #[test]
    fn a_csv_file_of_contact_details_dates_and_numbers_gets_the_right_suggestions() {
        let t = |v: &[&str]| ColumnData::Text(v.iter().map(|s| if s.is_empty() { None } else { Some(s.to_string()) }).collect());
        let d = Dataset {
            columns: vec![
                col("v1", "dob", VarType::Text, t(&["1987-03-14", "1990-01-02", "", "1955-12-31"])),
                col("v2", "StartDate", VarType::Text, t(&["2026-10-01 08:30:00", "2026-10-02 09:41:12", "2026-10-03 10:00:00", "2026-10-04 11:15:00"])),
                col("v3", "nhs_number", VarType::Text, t(&["943 476 5919", "943 476 5870", "943 476 5862", "943 476 5854"])),
                col("v4", "mobile", VarType::Text, t(&["07700 900123", "07700 900456", "07700 900789", "07700 900321"])),
                col("v5", "LocationLatitude", VarType::Numeric, ColumnData::Num(vec![51.5, 51.6, 51.4, 51.45])),
                col(
                    "v6",
                    "comments",
                    VarType::Text,
                    t(&["Call me on 07700 900111 please", "The wait was far too long for us", "Email me at sam@example.org", "Kind staff on the ward every day"]),
                ),
            ],
            rows: (1..=4).collect(),
            ..Default::default()
        };
        let s = suggest(&d);
        let get = |n: &str| s.iter().find(|x| x.name == n).unwrap().clone();
        // Dates a CSV file brings in as text are still dates: a date of birth keeps its year, a date-time is a quasi-identifier.
        assert_eq!(get("dob").mask, Mask::DateTo { unit: DateUnit::Year });
        assert!(get("dob").reason.contains("dates of birth"));
        assert_eq!((get("StartDate").mask, get("StartDate").quasi), (Mask::DateTo { unit: DateUnit::Month }, true));
        assert_eq!(get("nhs_number").mask, Mask::Remove);
        assert!(get("nhs_number").reason.contains("identification numbers"), "{}", get("nhs_number").reason);
        assert!(get("mobile").reason.contains("phone numbers"));
        assert!(get("LocationLatitude").reason.contains("map coordinates"));
        assert_eq!(get("comments").reason, "It holds open-text answers, which can name people or places, and some hold phone numbers and email addresses.");
        // Numbers written with spaces are direct identifiers, not answers to read.
        let r = disclosure(&d, Some(&[]), 5);
        let direct: Vec<&str> = r.direct.iter().map(|x| x.name.as_str()).collect();
        assert!(direct.contains(&"nhs_number") && direct.contains(&"mobile"), "{:?}", direct);
        assert_eq!(r.open_text.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), vec!["comments"]);
        // Cutting text dates to their year works as it does for dates.
        let (out, _, _) = apply(&d, &ShareSpec { masks: vec![VarMask { var: "v1".into(), mask: Mask::DateTo { unit: DateUnit::Year } }], shuffle_rows: false }, b"k").unwrap();
        assert_eq!(shown(&out.by_name("dob").unwrap()), shown_vals(&[1987.0, 1990.0, f64::NAN, 1955.0]));
        // Shortened to the month, they are still dates for the disclosure review of the copy.
        let (out, _, _) = apply(&d, &ShareSpec { masks: vec![VarMask { var: "v2".into(), mask: Mask::DateTo { unit: DateUnit::Month } }], shuffle_rows: false }, b"k").unwrap();
        assert_eq!(quasi_reason(&out, out.by_name("StartDate").unwrap()).as_deref(), Some("it holds dates"));
    }

    #[test]
    fn masks_change_only_valid_values_and_are_recorded() {
        let d = ds();
        let spec = ShareSpec {
            masks: vec![
                VarMask { var: "v1".into(), mask: Mask::Pseudonymize },
                VarMask { var: "v2".into(), mask: Mask::TopCode { at: 80.0 } },
                VarMask { var: "v4".into(), mask: Mask::Remove },
                VarMask { var: "v6".into(), mask: Mask::DateTo { unit: DateUnit::Year } },
                VarMask { var: "v3".into(), mask: Mask::SuppressRare { min: 2 } },
            ],
            shuffle_rows: false,
        };
        let (out, rec, links) = apply(&d, &spec, b"secret").unwrap();
        assert!(out.by_name("contact").is_none());
        assert_eq!(rec.removed, vec!["contact".to_string()]);
        // The declared code 99 and the blank stay; 91 is top coded.
        assert_eq!(shown(&out.by_name("age").unwrap()), shown_vals(&[19.0, 23.0, 37.0, 80.0, 99.0, f64::NAN]));
        let ids: Vec<String> = (0..6).map(|r| cell_string(out.by_name("RespondentID").unwrap(), r).unwrap()).collect();
        assert!(ids.iter().all(|x| x.starts_with('P') && x.len() == 13));
        assert_eq!(links.len(), 6);
        assert!(!ids.contains(&"0001".to_string()));
        // The same key gives the same codes; another key gives others.
        let (again, _, _) = apply(&d, &spec, b"secret").unwrap();
        assert_eq!(cell_string(again.by_name("RespondentID").unwrap(), 0), Some(ids[0].clone()));
        let (other, _, _) = apply(&d, &spec, b"another").unwrap();
        assert_ne!(cell_string(other.by_name("RespondentID").unwrap(), 0), Some(ids[0].clone()));
        assert_eq!(shown(&out.by_name("joined").unwrap()), shown_vals(&[2021.0, 2019.0, f64::NAN, 2024.0, 2020.0, 2020.0]));
        // Gender 3 is held by one row only.
        let g = out.by_name("gender").unwrap();
        assert!(matches!(g.data.get(5), CellRef::Sys));
        assert!(g.sys_reasons[&5].contains("fewer than 2"));
        let age_entry = rec.entries.iter().find(|e| e.name == "age").unwrap();
        assert_eq!(age_entry.cells_changed, 1);
        let md = record_md(&rec, &ShareSource { project: "P".into(), source_file: "f.csv".into(), source_sha256: "ab".into(), recipe_version: 3, created: "2026-12-08".into() });
        assert!(md.contains("| `contact` | v4 | Removed from the copy. | 2 |"), "{}", md);
    }

    #[test]
    fn bands_and_rounding() {
        let d = ds();
        let spec = ShareSpec { masks: vec![VarMask { var: "v2".into(), mask: Mask::Band { width: 10.0, start: 0.0 } }], shuffle_rows: false };
        let (out, _, _) = apply(&d, &spec, b"k").unwrap();
        let a = out.by_name("age").unwrap();
        assert_eq!(shown(&a), shown_vals(&[10.0, 20.0, 30.0, 90.0, 99.0, f64::NAN]));
        assert!(a.var.value_labels.iter().any(|l| l.value == Scalar::Num(10.0) && l.label == "10 to 19"));
        let spec = ShareSpec { masks: vec![VarMask { var: "v2".into(), mask: Mask::Round { to: 5.0 } }], shuffle_rows: true };
        let (out, rec, _) = apply(&d, &spec, b"k").unwrap();
        assert!(rec.shuffled);
        let mut vals: Vec<f64> = match &out.by_name("age").unwrap().data {
            ColumnData::Num(v) => v.iter().copied().filter(|x| !x.is_nan()).collect(),
            _ => unreachable!(),
        };
        vals.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(vals, vec![20.0, 25.0, 35.0, 90.0, 99.0]);
        assert_eq!(out.rows, (1..=6).collect::<Vec<_>>());
        assert!(apply(&d, &ShareSpec { masks: vec![VarMask { var: "v5".into(), mask: Mask::Round { to: 5.0 } }], shuffle_rows: false }, b"k").is_err());
    }

    #[test]
    fn answers_to_a_scale_are_not_quasi_identifiers() {
        let item = |id: &str, name: &str, label: &str, labels: usize| {
            let mut v = Variable::new(id, name, VarType::Numeric, Origin::Source);
            v.label = label.into();
            v.value_labels = (1..=labels).map(|x| ValueLabel { value: Scalar::Num(x as f64), label: format!("Point {}", x) }).collect();
            Column { var: v, data: ColumnData::Num(vec![1.0, 2.0]), sys_reasons: Default::default() }
        };
        let mut d = Dataset {
            columns: vec![
                item("v1", "tb_1", "I feel at home on this team.", 5),
                item("v2", "tb_2", "I often think of changing my job.", 5),
                item("v3", "tb_3", "I trust my team.", 5),
                item("v4", "team_belonging", "Team belonging", 0),
                item("v5", "age_1", "Age of the first child", 0),
                item("v6", "q_1", "What is your age?", 4),
                item("v7", "q_2", "Where is your school?", 3),
            ],
            rows: vec![1, 2],
            ..Default::default()
        };
        let quasi = |d: &Dataset| suggest(d).into_iter().filter(|s| s.quasi).map(|s| s.name).collect::<Vec<_>>();
        // The items are recognized by their shared names and labels, and the score once it is in a scale.
        assert_eq!(quasi(&d), vec!["team_belonging", "age_1", "q_1", "q_2"]);
        d.columns[3].var.scale.scales = vec!["team_belonging".into()];
        assert_eq!(quasi(&d), vec!["age_1", "q_1", "q_2"]);
        // An attention check in the items' grid is judged by its own words, not the grid's question.
        d.columns[0].var.label = "Your team - I feel at home.".into();
        d.columns[5].var.label = "Your team - Choose Disagree for this line.".into();
        assert_eq!(quasi(&d), vec!["age_1", "q_2"]);
    }

    #[test]
    fn combinations_with_a_missing_value_are_counted_and_named() {
        let mut v = Variable::new("v1", "role", VarType::Numeric, Origin::Source);
        v.missing.codes = vec![MissingCode { value: Scalar::Num(99.0), meaning: None }];
        let d = Dataset { columns: vec![Column { var: v, data: ColumnData::Num(vec![1.0, 1.0, 2.0, 99.0, f64::NAN]), sys_reasons: Default::default() }], rows: vec![1, 2, 3, 4, 5], ..Default::default() };
        let r = disclosure(&d, Some(&["v1".to_string()]), 2);
        assert_eq!((r.classes, r.classes_missing), (4, 2));
        for text in [disclosure_md(&r, "t"), disclosure_html(&r, "t")] {
            assert!(text.contains("2 of the 4 combinations hold at least one, so a count of complete rows only gives 2."), "{}", text);
        }
    }

    #[test]
    fn the_disclosure_report_counts_combinations() {
        let d = ds();
        let r = disclosure(&d, Some(&["v3".to_string()]), 2);
        // Gender: 1 three times, 2 twice, 3 once.
        assert_eq!((r.classes, r.smallest, r.unique_rows, r.rows_below_k), (3, 1, 1, 1));
        assert!(r.direct.iter().any(|x| x.name == "RespondentID"));
        assert!(r.direct.iter().any(|x| x.name == "contact"));
        assert_eq!(r.open_text.len(), 1);
        let md = disclosure_md(&r, "Disclosure review");
        assert!(md.contains(NOT_CERTIFIED));
        assert!(md.contains("no repository or institution was named"));
        let html = disclosure_html(&r, "Disclosure review");
        assert!(html.contains("<caption>Quasi-identifiers checked together</caption>"));
    }

    fn shown(c: &Column) -> Vec<String> {
        (0..c.data.len()).map(|r| cell_string(c, r).unwrap_or_default()).collect()
    }
    fn shown_vals(v: &[f64]) -> Vec<String> {
        v.iter().map(|x| if x.is_nan() { String::new() } else { fmt_num(*x) }).collect()
    }
}
