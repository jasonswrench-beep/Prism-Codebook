//! The profile built on import and after each step: per-variable counts, frequencies and summary statistics, missing
//! values by variable and by respondent, missingness patterns, values outside declared response options, duplicate
//! rows and duplicate respondent IDs. Statistics follow R's defaults (sample standard deviation, type 7 quantiles), so
//! they can be checked against R.

use crate::formula::sum_exact;
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Freq {
    pub value: String,
    pub label: Option<String>,
    pub count: usize,
    pub kind: CellKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub n: usize,
    pub mean: f64,
    pub sd: Option<f64>,
    pub min: f64,
    pub q1: f64,
    pub median: f64,
    pub q3: f64,
    pub max: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VarProfile {
    pub id: String,
    pub name: String,
    pub label: String,
    #[serde(rename = "type")]
    pub var_type: VarType,
    pub level: Level,
    pub rows: usize,
    pub valid: usize,
    pub declared_missing: usize,
    pub system_missing: usize,
    pub distinct: usize,
    /// Most common values first (ties in value order), at most 50.
    pub freqs: Vec<Freq>,
    pub freqs_truncated: bool,
    pub summary: Option<Summary>,
    /// Valid values that are not among the declared response options (value labels or the scale range).
    pub out_of_range: Vec<(String, usize)>,
    /// A text description of the frequency chart, for screen readers.
    pub chart_text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pattern {
    /// One character per variable with missing values: `x` missing (either kind), `.` answered.
    pub pattern: String,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateId {
    pub variable: String,
    pub value: String,
    pub rows: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileProfile {
    pub rows: usize,
    pub variables: Vec<VarProfile>,
    /// Number of missing values in a row (either kind) to number of rows with that many.
    pub missing_per_row: Vec<(usize, usize)>,
    /// The variables the patterns describe, in order.
    pub pattern_vars: Vec<String>,
    pub patterns: Vec<Pattern>,
    /// Groups of identical rows (all variables), by source row number.
    pub duplicate_rows: Vec<Vec<usize>>,
    pub duplicate_ids: Vec<DuplicateId>,
    /// Possible identifiers for a person to review (see [`crate::identify`]).
    pub identifiers: Vec<crate::identify::Finding>,
}

/// Type 7 quantile (R's default) of sorted values.
pub fn quantile(sorted: &[f64], p: f64) -> f64 {
    let n = sorted.len();
    if n == 1 {
        return sorted[0];
    }
    let h = (n as f64 - 1.0) * p;
    let lo = h.floor() as usize;
    let hi = h.ceil() as usize;
    sorted[lo] + (h - lo as f64) * (sorted[hi] - sorted[lo])
}

pub fn summarize(xs: &[f64]) -> Option<Summary> {
    if xs.is_empty() {
        return None;
    }
    let mut s = xs.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = s.len();
    let mean = sum_exact(xs) / n as f64;
    let sd = if n > 1 {
        let dev: Vec<f64> = xs.iter().map(|x| (x - mean) * (x - mean)).collect();
        Some((sum_exact(&dev) / (n as f64 - 1.0)).sqrt())
    } else {
        None
    };
    Some(Summary { n, mean, sd, min: s[0], q1: quantile(&s, 0.25), median: quantile(&s, 0.5), q3: quantile(&s, 0.75), max: s[n - 1] })
}

fn key(c: CellRef<'_>) -> String {
    match c {
        CellRef::Sys => String::new(),
        CellRef::Num(x) => fmt_num(x),
        CellRef::Text(t) => t.to_string(),
    }
}

pub fn profile_var(ds: &Dataset, col: &Column) -> VarProfile {
    let n = ds.n_rows();
    let (mut valid, mut decl, mut sys) = (0, 0, 0);
    let mut counts: HashMap<String, (usize, CellKind, Option<f64>)> = HashMap::new();
    let mut nums = Vec::new();
    for r in 0..n {
        let k = col.kind(r);
        match k {
            CellKind::Valid => valid += 1,
            CellKind::DeclaredMissing => decl += 1,
            CellKind::SystemMissing => {
                sys += 1;
                continue;
            }
        }
        let cell = col.data.get(r);
        let num = if let CellRef::Num(x) = cell { Some(x) } else { None };
        if k == CellKind::Valid {
            if let Some(x) = num {
                nums.push(x);
            }
        }
        let e = counts.entry(key(cell)).or_insert((0, k, num));
        e.0 += 1;
    }
    let distinct = counts.len();
    let mut fs: Vec<(String, usize, CellKind, Option<f64>)> = counts.into_iter().map(|(k, (c, kind, num))| (k, c, kind, num)).collect();
    let numeric = col.var.var_type == VarType::Numeric;
    // Categorical (few values or labeled): value order. Otherwise most common first.
    let categorical = col.var.level != Level::Scale || !col.var.value_labels.is_empty() || distinct <= 12;
    if categorical {
        fs.sort_by(|a, b| match (a.3, b.3) {
            (Some(x), Some(y)) => x.partial_cmp(&y).unwrap(),
            _ => a.0.cmp(&b.0),
        });
    } else {
        fs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| match (a.3, b.3) {
            (Some(x), Some(y)) => x.partial_cmp(&y).unwrap(),
            _ => a.0.cmp(&b.0),
        }));
    }
    let truncated = fs.len() > 50;
    let freqs: Vec<Freq> = fs
        .iter()
        .take(50)
        .map(|(v, c, kind, num)| {
            let cell = match num {
                Some(x) => CellRef::Num(*x),
                None => CellRef::Text(v.as_str()),
            };
            Freq { value: v.clone(), label: col.var.label_for(&cell).map(|s| s.to_string()), count: *c, kind: *kind }
        })
        .collect();
    // Out of range: when the variable declares its options.
    let mut out_of_range = Vec::new();
    let has_labels = col.var.value_labels.iter().any(|l| match &l.value {
        Scalar::Num(x) => !col.var.missing.declares_num(*x),
        Scalar::Text(t) => !col.var.missing.declares_text(t),
    });
    let range = match (col.var.scale.min, col.var.scale.max) {
        (Some(a), Some(b)) => Some((a, b)),
        _ => None,
    };
    if (has_labels && col.var.level != Level::Scale) || range.is_some() {
        for (v, c, kind, num) in &fs {
            if *kind != CellKind::Valid {
                continue;
            }
            let cell = match num {
                Some(x) => CellRef::Num(*x),
                None => CellRef::Text(v.as_str()),
            };
            let ok = match range {
                Some((a, b)) => num.map(|x| x >= a && x <= b).unwrap_or(false),
                None => col.var.label_for(&cell).is_some(),
            };
            if !ok {
                out_of_range.push((v.clone(), *c));
            }
        }
    }
    let summary = if numeric { summarize(&nums) } else { None };
    let chart_text = {
        let top: Vec<String> = freqs
            .iter()
            .filter(|f| f.kind == CellKind::Valid)
            .take(8)
            .map(|f| format!("{}{}: {}", f.value, f.label.as_ref().map(|l| format!(" ({})", l)).unwrap_or_default(), f.count))
            .collect();
        format!(
            "{} of {} rows valid, {} declared missing, {} system missing. {}{}",
            valid,
            n,
            decl,
            sys,
            if top.is_empty() { String::new() } else { format!("Most frequent valid values: {}.", top.join("; ")) },
            match &summary {
                Some(s) => format!(" Mean {}, median {}, range {} to {}.", fmt_num(crate::formula::round_half_away(s.mean, 3)), fmt_num(s.median), fmt_num(s.min), fmt_num(s.max)),
                None => String::new(),
            }
        )
    };
    VarProfile {
        id: col.var.id.clone(),
        name: col.var.name.clone(),
        label: col.var.label.clone(),
        var_type: col.var.var_type,
        level: col.var.level,
        rows: n,
        valid,
        declared_missing: decl,
        system_missing: sys,
        distinct,
        freqs,
        freqs_truncated: truncated,
        summary,
        out_of_range,
        chart_text,
    }
}

pub fn profile(ds: &Dataset) -> FileProfile {
    let n = ds.n_rows();
    let variables: Vec<VarProfile> = ds.columns.iter().map(|c| profile_var(ds, c)).collect();
    // Missing per row and patterns over variables that have any missing value.
    let miss_cols: Vec<usize> = ds.columns.iter().enumerate().filter(|(i, _)| variables[*i].valid < n).map(|(i, _)| i).collect();
    let mut per_row: BTreeMap<usize, usize> = BTreeMap::new();
    let mut patterns: HashMap<String, usize> = HashMap::new();
    for r in 0..n {
        let mut m = 0;
        let mut pat = String::with_capacity(miss_cols.len());
        for &i in &miss_cols {
            if ds.columns[i].kind(r) != CellKind::Valid {
                m += 1;
                pat.push('x');
            } else {
                pat.push('.');
            }
        }
        *per_row.entry(m).or_insert(0) += 1;
        if miss_cols.len() <= 200 {
            *patterns.entry(pat).or_insert(0) += 1;
        }
    }
    let mut pats: Vec<Pattern> = patterns.into_iter().map(|(pattern, count)| Pattern { pattern, count }).collect();
    pats.sort_by(|a, b| b.count.cmp(&a.count).then(a.pattern.cmp(&b.pattern)));
    pats.truncate(20);
    // Duplicate rows.
    let mut seen: HashMap<String, Vec<usize>> = HashMap::new();
    for r in 0..n {
        let mut k = String::new();
        for c in &ds.columns {
            k.push_str(&key(c.data.get(r)));
            k.push('\u{1f}');
        }
        seen.entry(k).or_default().push(ds.rows[r]);
    }
    let mut duplicate_rows: Vec<Vec<usize>> = seen.into_values().filter(|v| v.len() > 1).collect();
    duplicate_rows.sort();
    // Duplicate identifiers.
    let mut duplicate_ids = Vec::new();
    for c in ds.columns.iter().filter(|c| c.var.role == Role::Identifier) {
        let mut m: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for r in 0..n {
            if c.kind(r) == CellKind::SystemMissing {
                continue;
            }
            m.entry(key(c.data.get(r))).or_default().push(ds.rows[r]);
        }
        for (value, rows) in m {
            if rows.len() > 1 {
                duplicate_ids.push(DuplicateId { variable: c.var.name.clone(), value, rows });
            }
        }
    }
    FileProfile {
        rows: n,
        variables,
        missing_per_row: per_row.into_iter().collect(),
        pattern_vars: miss_cols.iter().map(|i| ds.columns[*i].var.name.clone()).collect(),
        patterns: pats,
        duplicate_rows,
        duplicate_ids,
        identifiers: crate::identify::find(ds),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantiles_match_r_type_7() {
        let s = [1.0, 2.0, 3.0, 4.0];
        assert_eq!(quantile(&s, 0.25), 1.75);
        assert_eq!(quantile(&s, 0.5), 2.5);
        assert_eq!(quantile(&s, 0.75), 3.25);
        let x = summarize(&[2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]).unwrap();
        assert_eq!(x.mean, 5.0);
        // R: sd(c(2,4,4,4,5,5,7,9)) = 2.13809
        assert!((x.sd.unwrap() - 2.138089935299395).abs() < 1e-12);
    }
}
