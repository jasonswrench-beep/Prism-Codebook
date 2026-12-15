//! The bridge between a file reader and the dataset: a raw table as read from a file, the import settings the user
//! confirmed, and the step that turns the two into the first dataset version with stable variable IDs.

use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One column as a reader found it.
#[derive(Debug, Clone, PartialEq)]
pub struct RawColumn {
    pub name: String,
    /// A label carried by the file (SPSS variable label, a survey export's question text).
    pub label: String,
    pub data: ColumnData,
    pub value_labels: Vec<ValueLabel>,
    pub missing: MissingDecl,
    pub level: Option<Level>,
    pub decimals: Option<u8>,
    /// Items, scales and reverse flags a Prism Survey export carries.
    pub scale: ScaleInfo,
    /// The file itself declares these values dates (SPSS date formats, spreadsheet date cells), already ISO text.
    pub date: bool,
    /// Reasons for system-missing cells, by row index, when the file records one (a Stata extended missing value
    /// such as `.a (Refused)`). Carried into [`Column::sys_reasons`].
    pub sys_reasons: BTreeMap<usize, String>,
    /// Declared missing codes the file stored as Stata extended missing values and the reader put back: the
    /// letter (`a` for `.a`) and the code (99). The R export restores them the same way.
    pub extended_codes: Vec<(char, f64)>,
}

impl RawColumn {
    pub fn text(name: &str, values: Vec<Option<String>>) -> Self {
        RawColumn {
            name: name.to_string(),
            label: String::new(),
            data: ColumnData::Text(values),
            value_labels: Vec::new(),
            missing: MissingDecl::default(),
            level: None,
            decimals: None,
            scale: ScaleInfo::default(),
            date: false,
            sys_reasons: BTreeMap::new(),
            extended_codes: Vec::new(),
        }
    }
}

/// A whole table as read from a file, with notes on what the reader did.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RawTable {
    pub columns: Vec<RawColumn>,
    pub n_rows: usize,
    pub notes: Vec<String>,
    /// Rows under the names that were not data (question text, import IDs).
    pub header_extra: usize,
    /// Other files the recipe's steps read (files to merge), attached by the caller.
    pub lookups: Lookups,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SourceFormat {
    Csv,
    Excel,
    Spss,
    Stata,
    PrismSurvey,
}

/// The import settings for one source column, confirmed by the user, with the stable ID it is given.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceVar {
    pub id: String,
    pub original_name: String,
    /// Other column names confirmed as this variable in later waves.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    pub var_type: VarType,
    #[serde(default)]
    pub role: Role,
    /// For dates: the confirmed source format, such as `MM/DD/YYYY`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_format: Option<String>,
    /// A measurement level the user chose at import; `None` keeps the file's or the inferred one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<Level>,
}

/// The rows at the top of a CSV file, from the one with the names down to the data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HeaderRows {
    /// Found from the file: a row of import IDs, or a row of question text over columns of numbers.
    Detect,
    Names,
    /// Names, then question text.
    NamesLabels,
    /// Names, question text, then import IDs.
    NamesLabelsIds,
}

/// How a source file is read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSpec {
    pub format: SourceFormat,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delimiter: Option<char>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
    /// The row that holds the column names, counted from 1 (CSV and Excel).
    #[serde(default = "one")]
    pub header_row: usize,
    /// Which rows under the names are not data (CSV). Recipes from before this existed have none, and read a file the
    /// way they always did: both rows are skipped when the second holds import IDs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_rows: Option<HeaderRows>,
    pub columns: Vec<SourceVar>,
}

fn one() -> usize {
    1
}

/// What happened when a file's columns were matched to the import settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    /// Variables of the recipe with no column in this file.
    pub unmatched: Vec<Unmatched>,
    /// Columns of this file that are not in the recipe; they are given new IDs.
    pub new_columns: Vec<String>,
    /// Variables matched through a confirmed mapping rather than their own name.
    pub mapped: Vec<(String, String)>,
    /// Columns whose values no longer read as the recipe's type.
    pub type_changes: Vec<TypeChange>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Unmatched {
    pub id: String,
    pub original_name: String,
    /// Columns of the new file that might be this variable, best first.
    pub candidates: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TypeChange {
    pub id: String,
    pub column: String,
    pub expected: VarType,
    pub found: VarType,
    pub examples: Vec<String>,
}

/// A column as the import preview shows it: inferred type and level, for the user to confirm or change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnGuess {
    pub name: String,
    pub var_type: VarType,
    pub level: Level,
    pub role: Role,
    /// A date format the values look like; dates are parsed only when the user confirms it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_format_hint: Option<String>,
    pub why: String,
}

fn looks_like_id_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase().replace([' ', '_', '-', '.'], "");
    n == "id"
        || n.ends_with("id") && (n.starts_with("respondent") || n.starts_with("response") || n.starts_with("participant") || n.starts_with("subject") || n.starts_with("record") || n.starts_with("case") || n.starts_with("person") || n.starts_with("student") || n.starts_with("user"))
        || n == "pid"
        || n == "rid"
        || n == "caseid"
}

/// The number a value reads as, when it is a finite number. "inf" and "NaN" are not numbers here.
fn num_value(s: &str) -> Option<f64> {
    let t = s.trim();
    let first = *t.as_bytes().first()?;
    // Every number starts with a digit, a sign or a point; this skips words without trying to parse them.
    if !(first.is_ascii_digit() || first == b'-' || first == b'+' || first == b'.') {
        return None;
    }
    t.parse::<f64>().ok().filter(|x| x.is_finite())
}

/// A value with a leading zero that a number would lose: `0017`, but not `0` or `0.5`.
fn leading_zero(s: &str) -> bool {
    let t = s.trim();
    t.len() > 1 && t.starts_with('0') && t.as_bytes()[1].is_ascii_digit()
}

/// Guesses a date format from sample values. Only a hint: the user confirms it.
pub fn date_hint(values: &[&str]) -> Option<String> {
    let cands = ["YYYY-MM-DD", "MM/DD/YYYY", "DD/MM/YYYY", "DD.MM.YYYY", "YYYY/MM/DD"];
    let vals: Vec<&str> = values.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    if vals.is_empty() {
        return None;
    }
    cands.iter().find(|f| vals.iter().all(|v| parse_date(v, f).is_some())).map(|s| s.to_string())
}

/// Reads a date in the given format (`YYYY`, `MM`, `DD`, with `-`, `/` or `.` between) as ISO `YYYY-MM-DD`.
/// Month and day may have one digit.
pub fn parse_date(s: &str, fmt: &str) -> Option<String> {
    let s = s.trim();
    // A time part after the date is allowed and dropped only when it is all zeros.
    let s = match s.split_once([' ', 'T']) {
        Some((d, t)) if t.trim_start_matches(['0', ':', '.']).is_empty() => d,
        Some(_) => return None,
        None => s,
    };
    let sep = fmt.chars().find(|c| !c.is_ascii_alphabetic())?;
    let fparts: Vec<&str> = fmt.split(sep).collect();
    let vparts: Vec<&str> = s.split(sep).collect();
    if fparts.len() != 3 || vparts.len() != 3 {
        return None;
    }
    let (mut y, mut m, mut d) = (None, None, None);
    for (f, v) in fparts.iter().zip(vparts.iter()) {
        if v.is_empty() || !v.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let n: u32 = v.parse().ok()?;
        match *f {
            "YYYY" if v.len() == 4 => y = Some(n),
            "MM" if v.len() <= 2 => m = Some(n),
            "DD" if v.len() <= 2 => d = Some(n),
            _ => return None,
        }
    }
    let (y, m, d) = (y?, m?, d?);
    if !(1..=12).contains(&m) || d == 0 || d > days_in_month(y, m) {
        return None;
    }
    Some(format!("{:04}-{:02}-{:02}", y, m, d))
}

fn days_in_month(y: u32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 {
                29
            } else {
                28
            }
        }
    }
}

/// Infers type, level and role for each column of a raw table.
pub fn guess_columns(raw: &RawTable) -> Vec<ColumnGuess> {
    par_map(&raw.columns, guess_column)
}

/// Maps `f` over `items` on several threads, keeping the order. Columns are independent, so this is safe and
/// gives the same result as a plain map.
pub fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).min(16);
    if threads <= 1 || items.len() < 2 {
        return items.iter().map(&f).collect();
    }
    let chunk = items.len().div_ceil(threads);
    std::thread::scope(|s| {
        let handles: Vec<_> = items.chunks(chunk).map(|part| s.spawn(|| part.iter().map(&f).collect::<Vec<R>>())).collect();
        handles.into_iter().flat_map(|h| h.join().expect("a worker thread failed")).collect()
    })
}

pub fn guess_column(c: &RawColumn) -> ColumnGuess {
    match &c.data {
        ColumnData::Num(v) => {
            let mut distinct: Vec<f64> = Vec::new();
            let mut whole = true;
            for x in v.iter().filter(|x| !x.is_nan()) {
                if x.fract() != 0.0 {
                    whole = false;
                }
                if distinct.len() <= 11 && !distinct.contains(x) {
                    distinct.push(*x);
                }
            }
            let level = c.level.unwrap_or(if !c.value_labels.is_empty() || (whole && distinct.len() <= 10) { Level::Ordinal } else { Level::Scale });
            let role = if looks_like_id_name(&c.name) { Role::Identifier } else { Role::Normal };
            ColumnGuess {
                name: c.name.clone(),
                var_type: if role == Role::Identifier { VarType::Text } else { VarType::Numeric },
                level: if role == Role::Identifier { Level::Nominal } else { level },
                role,
                date_format_hint: None,
                why: if role == Role::Identifier { "The name says it identifies respondents, so it is kept as text.".into() } else { "Every value is a number.".into() },
            }
        }
        ColumnData::Text(_) if c.date => ColumnGuess {
            name: c.name.clone(),
            var_type: VarType::Date,
            level: c.level.unwrap_or(Level::Scale),
            role: Role::Normal,
            date_format_hint: Some("YYYY-MM-DD".into()),
            why: "The file declares these values dates.".into(),
        },
        ColumnData::Text(v) => {
            let vals: Vec<&str> = v.iter().filter_map(|x| x.as_deref()).filter(|s| !s.trim().is_empty()).collect();
            // One pass: the numbers, if every value is one.
            let mut nums: Vec<f64> = Vec::with_capacity(vals.len());
            for s in &vals {
                match num_value(s) {
                    Some(x) => nums.push(x),
                    None => break,
                }
            }
            let all_num = !vals.is_empty() && nums.len() == vals.len();
            let zeros = vals.iter().any(|s| leading_zero(s));
            let id_name = looks_like_id_name(&c.name);
            if id_name || (all_num && zeros) {
                return ColumnGuess {
                    name: c.name.clone(),
                    var_type: VarType::Text,
                    level: Level::Nominal,
                    role: Role::Identifier,
                    date_format_hint: None,
                    why: if zeros { "Values have leading zeros (such as 0017), so they are kept as text identifiers.".into() } else { "The name says it identifies respondents, so it is kept as text.".into() },
                };
            }
            if all_num {
                let mut distinct: Vec<f64> = Vec::new();
                let mut whole = true;
                for &x in &nums {
                    if x.fract() != 0.0 {
                        whole = false;
                    }
                    if distinct.len() <= 11 && !distinct.contains(&x) {
                        distinct.push(x);
                    }
                }
                let level = c.level.unwrap_or(if !c.value_labels.is_empty() || (whole && distinct.len() <= 10) { Level::Ordinal } else { Level::Scale });
                return ColumnGuess { name: c.name.clone(), var_type: VarType::Numeric, level, role: Role::Normal, date_format_hint: None, why: "Every value is a number.".into() };
            }
            let sample: Vec<&str> = vals.iter().take(200).cloned().collect();
            let hint = date_hint(&sample);
            ColumnGuess {
                name: c.name.clone(),
                var_type: VarType::Text,
                level: c.level.unwrap_or(Level::Nominal),
                role: Role::Normal,
                why: match &hint {
                    Some(f) => format!("Values look like dates ({}); they stay text until you confirm the format.", f),
                    None if vals.is_empty() => "The column is empty.".into(),
                    None => "Some values are not numbers.".into(),
                },
                date_format_hint: hint,
            }
        }
    }
}

/// Builds the import settings for a first import from the user's confirmed guesses. IDs are `v1`, `v2`, ... in
/// column order.
pub fn spec_from_guesses(format: SourceFormat, guesses: &[ColumnGuess]) -> ImportSpec {
    ImportSpec {
        format,
        delimiter: None,
        encoding: None,
        sheet: None,
        header_row: 1,
        header_rows: None,
        columns: guesses
            .iter()
            .enumerate()
            .map(|(i, g)| SourceVar {
                id: format!("v{}", i + 1),
                original_name: g.name.clone(),
                aliases: Vec::new(),
                var_type: g.var_type,
                role: g.role,
                date_format: if g.var_type == VarType::Date { g.date_format_hint.clone() } else { None },
                level: Some(g.level),
            })
            .collect(),
    }
}

fn similarity(a: &str, b: &str) -> f64 {
    let a = a.to_lowercase();
    let b = b.to_lowercase();
    if a == b {
        return 1.0;
    }
    let ac: Vec<char> = a.chars().collect();
    let bc: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=bc.len()).collect();
    for i in 1..=ac.len() {
        let mut cur = vec![i; bc.len() + 1];
        for j in 1..=bc.len() {
            let cost = if ac[i - 1] == bc[j - 1] { 0 } else { 1 };
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        prev = cur;
    }
    1.0 - prev[bc.len()] as f64 / ac.len().max(bc.len()).max(1) as f64
}

/// Converts a raw column to the type the import settings ask for. Returns the data and any values that would not
/// convert (in which case the column keeps the type it reads as).
pub(crate) fn convert(raw: &RawColumn, want: VarType, date_format: Option<&str>) -> (ColumnData, VarType, Vec<String>, BTreeMap<usize, String>) {
    let mut reasons = BTreeMap::new();
    match (&raw.data, want) {
        (ColumnData::Num(v), VarType::Numeric) => (ColumnData::Num(v.clone()), VarType::Numeric, vec![], reasons),
        (ColumnData::Num(v), VarType::Text) => (ColumnData::Text(v.iter().map(|x| if x.is_nan() { None } else { Some(fmt_num(*x)) }).collect()), VarType::Text, vec![], reasons),
        (ColumnData::Num(v), VarType::Date) => {
            // A numeric date column (spreadsheet serials are converted by the reader); keep the numbers.
            (ColumnData::Num(v.clone()), VarType::Numeric, vec!["numbers".into()], reasons)
        }
        (ColumnData::Text(v), VarType::Text) => (
            ColumnData::Text(v.iter().map(|x| x.as_ref().filter(|s| !s.is_empty()).cloned()).collect()),
            VarType::Text,
            vec![],
            reasons,
        ),
        (ColumnData::Text(v), VarType::Numeric) => {
            let mut bad = Vec::new();
            let mut out = Vec::with_capacity(v.len());
            for x in v {
                match x.as_deref().map(str::trim) {
                    None | Some("") => out.push(f64::NAN),
                    Some(s) => match num_value(s) {
                        Some(x) => out.push(x),
                        None => {
                            if bad.len() < 5 && !bad.contains(&s.to_string()) {
                                bad.push(s.to_string());
                            }
                            out.push(f64::NAN);
                        }
                    },
                }
            }
            if bad.is_empty() {
                (ColumnData::Num(out), VarType::Numeric, bad, reasons)
            } else {
                (ColumnData::Text(v.iter().map(|x| x.as_ref().filter(|s| !s.is_empty()).cloned()).collect()), VarType::Text, bad, reasons)
            }
        }
        (ColumnData::Text(v), VarType::Date) => {
            let fmt = date_format.unwrap_or("YYYY-MM-DD");
            let mut bad = Vec::new();
            let mut out = Vec::with_capacity(v.len());
            for (r, x) in v.iter().enumerate() {
                match x.as_deref().map(str::trim) {
                    None | Some("") => out.push(None),
                    Some(s) => match parse_date(s, fmt) {
                        Some(iso) => out.push(Some(iso)),
                        None => {
                            if bad.len() < 5 {
                                bad.push(s.to_string());
                            }
                            reasons.insert(r, "not a date".to_string());
                            out.push(None);
                        }
                    },
                }
            }
            if bad.is_empty() {
                (ColumnData::Text(out), VarType::Date, bad, reasons)
            } else {
                (ColumnData::Text(v.iter().map(|x| x.as_ref().filter(|s| !s.is_empty()).cloned()).collect()), VarType::Text, bad, BTreeMap::new())
            }
        }
    }
}

/// Builds the first dataset version from a raw table and the import settings. Columns are matched to the settings
/// by original name, then by a confirmed alias. `extra_mappings` (variable ID to column name) are mappings being
/// decided during a replay and not yet in the recipe. Columns not in the settings get new IDs after the highest one.
pub fn build_dataset(raw: &RawTable, spec: &ImportSpec, extra_mappings: &[(String, String)]) -> (Dataset, ImportReport) {
    let mut report = ImportReport { notes: raw.notes.clone(), ..Default::default() };
    let mut used = vec![false; raw.columns.len()];
    let mut assigned: Vec<(usize, &SourceVar)> = Vec::new();
    for sv in &spec.columns {
        let by_name = raw.columns.iter().position(|c| c.name == sv.original_name);
        let found = by_name
            .filter(|i| !used[*i])
            .map(|i| (i, false))
            .or_else(|| {
                extra_mappings
                    .iter()
                    .find(|(id, _)| id == &sv.id)
                    .and_then(|(_, col)| raw.columns.iter().position(|c| &c.name == col))
                    .filter(|i| !used[*i])
                    .map(|i| (i, true))
            })
            .or_else(|| sv.aliases.iter().find_map(|a| raw.columns.iter().position(|c| &c.name == a)).filter(|i| !used[*i]).map(|i| (i, true)));
        match found {
            Some((i, mapped)) => {
                used[i] = true;
                if mapped {
                    report.mapped.push((sv.id.clone(), raw.columns[i].name.clone()));
                }
                assigned.push((i, sv));
            }
            None => report.unmatched.push(Unmatched { id: sv.id.clone(), original_name: sv.original_name.clone(), candidates: Vec::new() }),
        }
    }
    // Suggest candidates for unmatched variables among unused columns.
    let unused: Vec<&RawColumn> = raw.columns.iter().enumerate().filter(|(i, _)| !used[*i]).map(|(_, c)| c).collect();
    for u in &mut report.unmatched {
        let mut scored: Vec<(f64, String)> = unused.iter().map(|c| (similarity(&u.original_name, &c.name), c.name.clone())).collect();
        scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap().then(a.1.cmp(&b.1)));
        u.candidates = scored.into_iter().filter(|(s, _)| *s >= 0.3).take(5).map(|(_, n)| n).collect();
        if u.candidates.is_empty() {
            u.candidates = unused.iter().take(5).map(|c| c.name.clone()).collect();
        }
    }
    let mut next_id = spec
        .columns
        .iter()
        .filter_map(|c| c.id.strip_prefix('v').and_then(|n| n.parse::<usize>().ok()))
        .max()
        .unwrap_or(0)
        + 1;
    // Keep the file's column order.
    let mut order: Vec<(usize, Option<&SourceVar>)> = Vec::new();
    for (i, _) in raw.columns.iter().enumerate() {
        let sv = assigned.iter().find(|(j, _)| *j == i).map(|(_, s)| *s);
        order.push((i, sv));
    }
    let mut ds = Dataset { columns: Vec::new(), rows: (1..=raw.n_rows).collect(), lookups: raw.lookups.clone() };
    // Guessing and converting are per column, so they run in parallel; the rest stays in file order.
    let guesses: Vec<Option<ColumnGuess>> = par_map(&order, |(i, sv)| if sv.is_none() { Some(guess_column(&raw.columns[*i])) } else { None });
    let wants: Vec<(VarType, Option<String>)> = order
        .iter()
        .zip(&guesses)
        .map(|((_, sv), g)| match (sv, g) {
            (Some(s), _) => (s.var_type, s.date_format.clone()),
            (None, Some(g)) => (g.var_type, None),
            (None, None) => unreachable!(),
        })
        .collect();
    let jobs: Vec<(usize, VarType, Option<String>)> = order.iter().zip(&wants).map(|((i, _), (w, d))| (*i, *w, d.clone())).collect();
    let mut converted: Vec<Option<(ColumnData, VarType, Vec<String>, BTreeMap<usize, String>)>> =
        par_map(&jobs, |(i, w, d)| Some(convert(&raw.columns[*i], *w, d.as_deref())));
    for (k, ((i, sv), g)) in order.into_iter().zip(guesses).enumerate() {
        let rc = &raw.columns[i];
        let (id, want, role, level) = match (sv, g) {
            (Some(s), _) => (s.id.clone(), s.var_type, s.role, s.level),
            (None, Some(g)) => {
                let id = format!("v{}", next_id);
                next_id += 1;
                report.new_columns.push(rc.name.clone());
                (id, g.var_type, g.role, Some(g.level))
            }
            (None, None) => unreachable!(),
        };
        let (data, found_type, bad, converted_reasons) = converted[k].take().expect("converted once");
        // Reasons the file gave, then those the conversion found.
        let mut reasons = rc.sys_reasons.clone();
        reasons.extend(converted_reasons);
        if found_type != want {
            report.type_changes.push(TypeChange { id: id.clone(), column: rc.name.clone(), expected: want, found: found_type, examples: bad });
        }
        let mut var = Variable::new(&id, &rc.name, found_type, Origin::Source);
        if let Some(s) = sv {
            var.original_name = s.original_name.clone();
            if rc.name != s.original_name {
                // A mapped column takes the recipe's name, so later steps and outputs are unchanged.
                var.notes.push(format!("Read from column `{}` in this file.", rc.name));
            }
        }
        var.name = var.original_name.clone();
        var.label = rc.label.clone();
        var.role = role;
        var.level = level.or(rc.level).unwrap_or(var.level);
        if found_type == VarType::Text && var.level == Level::Scale {
            var.level = Level::Nominal;
        }
        var.value_labels = rc.value_labels.clone();
        var.missing = rc.missing.clone();
        var.scale = rc.scale.clone();
        var.decimals = rc.decimals;
        if found_type != VarType::Numeric {
            for c in &mut var.missing.codes {
                c.value = Scalar::Text(c.value.display());
            }
            var.missing.range = None;
            for l in &mut var.value_labels {
                l.value = Scalar::Text(l.value.display());
            }
        }
        if role == Role::Identifier && found_type == VarType::Text {
            var.history.push(VarEvent { step: "import".into(), text: "Imported as text because it identifies respondents, so values such as 0017 keep their leading zeros.".into() });
        }
        if found_type == VarType::Date {
            var.history.push(VarEvent {
                step: "import".into(),
                text: format!("Dates read in the confirmed format {} and stored as YYYY-MM-DD.", wants[k].1.as_deref().unwrap_or("YYYY-MM-DD")),
            });
        }
        if !rc.missing.is_empty() && found_type == VarType::Numeric {
            var.history.push(VarEvent {
                step: "import".into(),
                text: format!("The source file declares {} as missing.", crate::steps::describe_missing(&rc.missing)),
            });
        }
        ds.columns.push(Column { var, data, sys_reasons: reasons });
    }
    (ds, report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw() -> RawTable {
        RawTable {
            columns: vec![
                RawColumn::text("RespondentID", vec![Some("0017".into()), Some("0018".into())]),
                RawColumn::text("q1", vec![Some("1".into()), Some("".into())]),
                RawColumn::text("when", vec![Some("03/04/2026".into()), Some("12/31/2026".into())]),
                RawColumn::text("comment", vec![Some("ok".into()), None]),
            ],
            n_rows: 2,
            header_extra: 0,
            notes: vec![],
            lookups: Default::default(),
        }
    }

    #[test]
    fn guesses_keep_ids_as_text_and_hint_dates() {
        let g = guess_columns(&raw());
        assert_eq!(g[0].var_type, VarType::Text);
        assert_eq!(g[0].role, Role::Identifier);
        assert_eq!(g[1].var_type, VarType::Numeric);
        assert_eq!(g[2].var_type, VarType::Text);
        assert_eq!(g[2].date_format_hint.as_deref(), Some("MM/DD/YYYY"));
        let zeros = RawColumn::text("code", vec![Some("007".into()), Some("12".into())]);
        assert_eq!(guess_column(&zeros).var_type, VarType::Text);
    }

    #[test]
    fn dates_parse_only_when_confirmed() {
        let r = raw();
        let mut spec = spec_from_guesses(SourceFormat::Csv, &guess_columns(&r));
        let (ds, _) = build_dataset(&r, &spec, &[]);
        assert_eq!(ds.columns[2].var.var_type, VarType::Text);
        spec.columns[2].var_type = VarType::Date;
        spec.columns[2].date_format = Some("MM/DD/YYYY".into());
        let (ds, rep) = build_dataset(&r, &spec, &[]);
        assert!(rep.type_changes.is_empty());
        assert_eq!(ds.columns[2].data.get(0), CellRef::Text("2026-03-04"));
        assert_eq!(ds.columns[0].data.get(0), CellRef::Text("0017"));
        assert_eq!(ds.columns[1].data.get(1), CellRef::Sys);
        assert_eq!(parse_date("2/30/2026", "MM/DD/YYYY"), None);
    }

    #[test]
    fn matching_by_name_then_alias() {
        let r = raw();
        let mut spec = spec_from_guesses(SourceFormat::Csv, &guess_columns(&r));
        spec.columns[1].original_name = "item1".into();
        let (ds, rep) = build_dataset(&r, &spec, &[]);
        assert_eq!(rep.unmatched.len(), 1);
        assert_eq!(rep.unmatched[0].candidates[0], "q1");
        assert_eq!(rep.new_columns, vec!["q1".to_string()]);
        assert!(ds.col("v2").is_none());
        spec.columns[1].aliases.push("q1".into());
        let (ds, rep) = build_dataset(&r, &spec, &[]);
        assert!(rep.unmatched.is_empty());
        assert_eq!(ds.col("v2").unwrap().var.name, "item1");
    }
}
