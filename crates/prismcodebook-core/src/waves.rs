//! Multiple-wave views: the waves of one project side by side, matched by stable variable ID, and one combined file
//! with a `wave` variable.
//!
//! Each wave is cleaned by the recipe version it was accepted with (or a later one the person chose), so the data of
//! each wave are what that recipe made of that file. The comparison and the combined file only read those datasets.

use crate::model::*;
use crate::profile;
use crate::recipe::{describe_step, Recipe};
use crate::steps::{describe_missing, join_and};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One wave's cleaned data, as the caller made it.
pub struct Wave<'a> {
    pub id: String,
    pub label: String,
    pub ds: &'a Dataset,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Share {
    pub value: String,
    pub label: Option<String>,
    pub count: usize,
    /// Percent of valid values.
    pub percent: f64,
}

/// A variable in one wave.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cell {
    pub name: String,
    #[serde(rename = "type")]
    pub var_type: VarType,
    pub rows: usize,
    pub valid: usize,
    pub declared_missing: usize,
    pub system_missing: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mean: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    /// Valid values and their share, for variables with value labels or at most ten distinct values.
    pub shares: Vec<Share>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub id: String,
    /// The name in the latest wave that holds the variable.
    pub name: String,
    pub label: String,
    /// One entry per wave, in the order the waves were given; `None` when the wave does not have the variable.
    pub waves: Vec<Option<Cell>>,
    /// How the variable's description differs between waves.
    pub differences: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaveTotal {
    pub id: String,
    pub label: String,
    pub rows: usize,
    pub variables: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    pub waves: Vec<WaveTotal>,
    pub variables: Vec<Row>,
}

/// Variable IDs in the order of the latest wave. A variable only earlier waves have is placed after the variable it
/// followed in the latest of those waves, so a dropped question stays beside its neighbours.
fn id_order(waves: &[Wave]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for w in waves.iter().rev() {
        // Where the next new ID goes: after the last ID of this wave already placed, or first.
        let mut at = 0;
        for c in &w.ds.columns {
            let id = &c.var.id;
            if seen.contains(id) {
                at = out.iter().position(|x| x == id).map(|p| p + 1).unwrap_or(at);
            } else {
                seen.insert(id.clone());
                out.insert(at, id.clone());
                at += 1;
            }
        }
    }
    out
}

fn labels_text(ls: &[ValueLabel]) -> String {
    if ls.is_empty() {
        return "none".into();
    }
    ls.iter().map(|l| format!("{} = {}", l.value.display(), l.label)).collect::<Vec<_>>().join("; ")
}

fn missing_text(m: &MissingDecl) -> String {
    let d = describe_missing(m);
    if d.is_empty() {
        "none".into()
    } else {
        d
    }
}

/// How a variable's description differs across the waves that have it, one sentence per kind of difference.
fn differences(vars: &[(String, &Variable)]) -> Vec<String> {
    let mut out = Vec::new();
    let mut check = |what: &str, f: &dyn Fn(&Variable) -> String| {
        let first = f(vars[0].1);
        if vars.iter().any(|(_, v)| f(v) != first) {
            let parts: Vec<String> = vars.iter().map(|(w, v)| format!("{}: {}", w, f(v))).collect();
            out.push(format!("{} differs ({})", what, parts.join("; ")));
        }
    };
    check("Name", &|v| format!("`{}`", v.name));
    check("Type", &|v| v.var_type.word().to_string());
    check("Label", &|v| format!("\"{}\"", v.label));
    check("Value labels", &|v| labels_text(&v.value_labels));
    check("Missing values", &|v| missing_text(&v.missing));
    out
}

/// The waves side by side, one row per variable ID.
pub fn compare(waves: &[Wave]) -> Comparison {
    let profiles: Vec<BTreeMap<String, profile::VarProfile>> = waves.iter().map(|w| profile::profile(w.ds).variables.into_iter().map(|p| (p.id.clone(), p)).collect()).collect();
    let mut rows = Vec::new();
    for id in id_order(waves) {
        let mut cells = Vec::new();
        let mut vars: Vec<(String, &Variable)> = Vec::new();
        for (k, w) in waves.iter().enumerate() {
            match (w.ds.col(&id), profiles[k].get(&id)) {
                (Some(c), Some(p)) => {
                    vars.push((w.label.clone(), &c.var));
                    let few = !c.var.value_labels.is_empty() || p.distinct <= 10;
                    let shares = if few && !p.freqs_truncated {
                        let mut s: Vec<Share> = p
                            .freqs
                            .iter()
                            .filter(|f| f.kind == CellKind::Valid)
                            .map(|f| Share { value: f.value.clone(), label: f.label.clone(), count: f.count, percent: if p.valid == 0 { 0.0 } else { 100.0 * f.count as f64 / p.valid as f64 } })
                            .collect();
                        // In value order, so the waves line up.
                        s.sort_by(|a, b| match (a.value.parse::<f64>(), b.value.parse::<f64>()) {
                            (Ok(x), Ok(y)) => x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal),
                            _ => a.value.cmp(&b.value),
                        });
                        s
                    } else {
                        Vec::new()
                    };
                    cells.push(Some(Cell {
                        name: c.var.name.clone(),
                        var_type: c.var.var_type,
                        rows: p.rows,
                        valid: p.valid,
                        declared_missing: p.declared_missing,
                        system_missing: p.system_missing,
                        mean: p.summary.as_ref().map(|s| s.mean),
                        sd: p.summary.as_ref().and_then(|s| s.sd),
                        min: p.summary.as_ref().map(|s| s.min),
                        max: p.summary.as_ref().map(|s| s.max),
                        shares,
                    }));
                }
                _ => cells.push(None),
            }
        }
        let latest = vars.last().map(|(_, v)| *v).expect("an ID comes from some wave");
        let mut diffs = differences(&vars);
        let missing_in: Vec<String> = waves.iter().zip(&cells).filter(|(_, c)| c.is_none()).map(|(w, _)| w.label.clone()).collect();
        if !missing_in.is_empty() {
            diffs.insert(0, format!("Not in {}", join_and(&missing_in)));
        }
        rows.push(Row { id: id.clone(), name: latest.name.clone(), label: latest.label.clone(), waves: cells, differences: diffs });
    }
    Comparison { waves: waves.iter().map(|w| WaveTotal { id: w.id.clone(), label: w.label.clone(), rows: w.ds.n_rows(), variables: w.ds.columns.len() }).collect(), variables: rows }
}

/// The waves stacked into one dataset, with a text variable `wave` first that holds each row's wave label. Variables
/// are matched by ID; each takes its description from the latest wave that has it. Returns the dataset and what the
/// person should know before it is written: variables some waves lack, and descriptions that differ.
pub fn combine(waves: &[Wave]) -> (Dataset, Vec<String>) {
    let ids = id_order(waves);
    let total: usize = waves.iter().map(|w| w.ds.n_rows()).sum();
    let mut notes = Vec::new();
    let taken: Vec<String> = waves.iter().flat_map(|w| w.ds.columns.iter().map(|c| c.var.name.to_lowercase())).collect();
    let mut wave_name = "wave".to_string();
    let mut k = 2;
    while taken.contains(&wave_name) {
        wave_name = format!("wave_{}", k);
        k += 1;
    }
    let mut wave_var = Variable::new("wave", &wave_name, VarType::Text, Origin::Source);
    wave_var.label = "Wave".into();
    wave_var.level = Level::Nominal;
    let mut wave_cells = Vec::with_capacity(total);
    let mut rows = Vec::with_capacity(total);
    for w in waves {
        wave_cells.extend(std::iter::repeat(Some(w.label.clone())).take(w.ds.n_rows()));
        rows.extend(w.ds.rows.iter().copied());
    }
    let mut columns = vec![Column { var: wave_var, data: ColumnData::Text(wave_cells), sys_reasons: BTreeMap::new() }];
    for id in ids {
        let present: Vec<(&Wave, &Column)> = waves.iter().filter_map(|w| w.ds.col(&id).map(|c| (w, c))).collect();
        let latest = present.last().unwrap().1;
        let mut var = latest.var.clone();
        let vars: Vec<(String, &Variable)> = present.iter().map(|(w, c)| (w.label.clone(), &c.var)).collect();
        let diffs = differences(&vars);
        let same_type = present.iter().all(|(_, c)| c.var.var_type == latest.var.var_type);
        if !same_type {
            var.var_type = VarType::Text;
            var.value_labels.clear();
            var.missing = MissingDecl::default();
            notes.push(format!("`{}` is not the same type in every wave, so it is written as text, without value labels or missing codes.", var.name));
        }
        let lacking: Vec<String> = waves.iter().filter(|w| w.ds.col(&id).is_none()).map(|w| w.label.clone()).collect();
        if !lacking.is_empty() {
            notes.push(format!("`{}` is not in {}; those rows are system missing.", var.name, join_and(&lacking)));
        }
        for d in diffs.iter().filter(|d| !d.starts_with("Type")) {
            notes.push(format!("`{}`: {}; the combined file uses {}.", var.name, d.to_lowercase().replacen("differs", "differs between waves", 1), present.last().unwrap().0.label));
        }
        let mut sys_reasons = BTreeMap::new();
        let numeric = var.var_type == VarType::Numeric || (same_type && matches!(latest.data, ColumnData::Num(_)));
        let data = if numeric {
            let mut v = Vec::with_capacity(total);
            for w in waves {
                match w.ds.col(&id) {
                    Some(c) => {
                        let base = v.len();
                        for r in 0..w.ds.n_rows() {
                            v.push(match c.data.get(r) {
                                CellRef::Num(x) => x,
                                _ => f64::NAN,
                            });
                        }
                        for (r, why) in &c.sys_reasons {
                            sys_reasons.insert(base + r, why.clone());
                        }
                    }
                    None => v.extend(std::iter::repeat(f64::NAN).take(w.ds.n_rows())),
                }
            }
            ColumnData::Num(v)
        } else {
            let mut v: Vec<Option<String>> = Vec::with_capacity(total);
            for w in waves {
                match w.ds.col(&id) {
                    Some(c) => {
                        let base = v.len();
                        for r in 0..w.ds.n_rows() {
                            v.push(match c.data.get(r) {
                                CellRef::Num(x) => Some(fmt_num(x)),
                                CellRef::Text(t) => Some(t.to_string()),
                                CellRef::Sys => None,
                            });
                        }
                        for (r, why) in &c.sys_reasons {
                            sys_reasons.insert(base + r, why.clone());
                        }
                    }
                    None => v.extend(std::iter::repeat(None).take(w.ds.n_rows())),
                }
            }
            ColumnData::Text(v)
        };
        columns.push(Column { var, data, sys_reasons });
    }
    let lookups = waves.last().map(|w| w.ds.lookups.clone()).unwrap_or_default();
    (Dataset { columns, rows, lookups }, notes)
}

/// How the current recipe differs from an earlier version: steps added, removed, changed in their settings, or
/// skipped since. Descriptions use the names in `ds`.
pub fn recipe_changes(old: &Recipe, current: &Recipe, ds: &Dataset) -> Vec<String> {
    let mut out = Vec::new();
    for st in &current.steps {
        match old.steps.iter().find(|o| o.id == st.id) {
            None => out.push(format!("Step {} was added: {}: {}.", st.id, st.kind.type_name(), describe_step(&st.kind, ds))),
            Some(o) => {
                if o.kind != st.kind {
                    out.push(format!("Step {} was changed: {} instead of {}.", st.id, describe_step(&st.kind, ds), describe_step(&o.kind, ds)));
                }
                if o.status != st.status {
                    out.push(match &st.status {
                        crate::recipe::StepStatus::Skipped { reason } => format!("Step {} is now skipped{}.", st.id, if reason.is_empty() { String::new() } else { format!(" ({})", reason) }),
                        _ => format!("Step {} runs again.", st.id),
                    });
                }
            }
        }
    }
    for o in &old.steps {
        if !current.steps.iter().any(|s| s.id == o.id) {
            out.push(format!("Step {} was removed: {}: {}.", o.id, o.kind.type_name(), describe_step(&o.kind, ds)));
        }
    }
    let common = |a: &Recipe, b: &Recipe| -> Vec<String> { a.steps.iter().filter(|s| b.steps.iter().any(|o| o.id == s.id)).map(|s| s.id.clone()).collect() };
    let order = common(current, old);
    if order != common(old, current) {
        out.push(format!("The steps run in another order: {}.", order.join(", ")));
    }
    for c in &current.import.columns {
        if let Some(o) = old.import.columns.iter().find(|o| o.id == c.id) {
            for a in c.aliases.iter().filter(|a| !o.aliases.contains(a)) {
                out.push(format!("A column named `{}` is now matched to `{}`.", a, c.original_name));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ds(cols: Vec<(&str, &str, ColumnData)>) -> Dataset {
        let n = cols[0].2.len();
        Dataset {
            columns: cols
                .into_iter()
                .map(|(id, name, data)| {
                    let t = if matches!(data, ColumnData::Num(_)) { VarType::Numeric } else { VarType::Text };
                    Column { var: Variable::new(id, name, t, Origin::Source), data, sys_reasons: BTreeMap::new() }
                })
                .collect(),
            rows: (1..=n).collect(),
            lookups: Default::default(),
        }
    }

    #[test]
    fn waves_line_up_by_id_and_combine_with_a_wave_variable() {
        let mut a = ds(vec![("v1", "id", ColumnData::Text(vec![Some("0017".into()), Some("0018".into())])), ("v2", "q1", ColumnData::Num(vec![1.0, 99.0])), ("v3", "old", ColumnData::Num(vec![5.0, 6.0]))]);
        a.columns[1].var.missing.codes.push(MissingCode { value: Scalar::Num(99.0), meaning: None });
        let mut b = ds(vec![("v1", "id", ColumnData::Text(vec![Some("0019".into())])), ("v2", "q_1", ColumnData::Num(vec![2.0])), ("v4", "new", ColumnData::Text(vec![Some("x".into())]))]);
        b.columns[1].var.missing.codes.push(MissingCode { value: Scalar::Num(99.0), meaning: None });
        b.columns[1].var.missing.codes.push(MissingCode { value: Scalar::Num(98.0), meaning: None });
        let waves = [Wave { id: "src1".into(), label: "Wave 1".into(), ds: &a }, Wave { id: "src2".into(), label: "Wave 2".into(), ds: &b }];
        let c = compare(&waves);
        let ids: Vec<&str> = c.variables.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, vec!["v1", "v2", "v3", "v4"]);
        let q = &c.variables[1];
        assert_eq!(q.name, "q_1");
        assert_eq!(q.waves[0].as_ref().unwrap().declared_missing, 1);
        assert!(q.differences.iter().any(|d| d.starts_with("Name differs (Wave 1: `q1`; Wave 2: `q_1`)")), "{:?}", q.differences);
        assert!(q.differences.iter().any(|d| d.starts_with("Missing values differs")), "{:?}", q.differences);
        assert_eq!(c.variables[2].differences[0], "Not in Wave 2");
        assert!(c.variables[2].waves[1].is_none());

        let (all, notes) = combine(&waves);
        assert_eq!(all.n_rows(), 3);
        assert_eq!(all.columns[0].var.name, "wave");
        assert_eq!(all.columns[0].data.get(2), CellRef::Text("Wave 2"));
        let names: Vec<&str> = all.columns.iter().map(|c| c.var.name.as_str()).collect();
        assert_eq!(names, vec!["wave", "id", "q_1", "old", "new"]);
        assert_eq!(all.col("v3").unwrap().data.get(2), CellRef::Sys);
        assert_eq!(all.col("v1").unwrap().data.get(0), CellRef::Text("0017"));
        assert!(notes.iter().any(|n| n.contains("`old` is not in Wave 2")), "{:?}", notes);
        assert!(notes.iter().any(|n| n.contains("`q_1`: missing values differs between waves")), "{:?}", notes);
        assert_eq!(all.col("v2").unwrap().var.missing.codes.len(), 2);
    }

    #[test]
    fn a_variable_a_later_wave_dropped_stays_beside_its_neighbours() {
        let n = |v: f64| ColumnData::Num(vec![v]);
        let a = ds(vec![("v1", "a", n(1.0)), ("v2", "b", n(1.0)), ("v3", "c", n(1.0)), ("v4", "d", n(1.0))]);
        let b = ds(vec![("v0", "first", n(1.0)), ("v1", "a", n(1.0)), ("v3", "c", n(1.0)), ("v5", "e", n(1.0))]);
        let c = ds(vec![("v1", "a", n(1.0)), ("v5", "e", n(1.0))]);
        let waves = [Wave { id: "1".into(), label: "1".into(), ds: &a }, Wave { id: "2".into(), label: "2".into(), ds: &b }, Wave { id: "3".into(), label: "3".into(), ds: &c }];
        let ids: Vec<String> = compare(&waves).variables.into_iter().map(|r| r.id).collect();
        assert_eq!(ids, vec!["v0", "v1", "v2", "v3", "v4", "v5"]);
    }

    #[test]
    fn a_type_that_differs_between_waves_is_written_as_text() {
        let a = ds(vec![("v1", "x", ColumnData::Num(vec![1.5]))]);
        let b = ds(vec![("v1", "x", ColumnData::Text(vec![Some("n/a".into())]))]);
        let waves = [Wave { id: "a".into(), label: "A".into(), ds: &a }, Wave { id: "b".into(), label: "B".into(), ds: &b }];
        let (all, notes) = combine(&waves);
        assert_eq!(all.col("v1").unwrap().var.var_type, VarType::Text);
        assert_eq!(all.col("v1").unwrap().data.get(0), CellRef::Text("1.5"));
        assert!(notes[0].contains("not the same type"));
    }
}
