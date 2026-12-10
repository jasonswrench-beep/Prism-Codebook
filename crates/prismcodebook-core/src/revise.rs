//! Changing a recipe after its steps were applied: editing a step where it stands, moving it, removing it, and undoing
//! or redoing a change. Each change is tried on the source first and refused, with the reason, when a step would no
//! longer run. A change is always a new recipe version; undoing one restores an earlier version's steps as a new
//! version, so the history keeps what was done and what was undone.

use crate::model::*;
use crate::recipe::{self, Change, Decisions, Recipe, Run, Step, StepResult, StepStatus};
use crate::steps::{self, StepKind};
use crate::table::RawTable;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How a change to the recipe changes the final data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Effect {
    pub rows_before: usize,
    pub rows_after: usize,
    /// Rows only in the data before the change, and only in the data after it.
    pub rows_left_out: usize,
    pub rows_brought_in: usize,
    /// Variables in both, with how many values differ in the rows that are in both.
    pub changed: Vec<Changed>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    /// Variables whose values are the same and whose description (name, labels, missing codes, level) differs.
    pub described: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Changed {
    pub name: String,
    pub values: usize,
}

impl Effect {
    pub fn is_empty(&self) -> bool {
        self.rows_left_out == 0 && self.rows_brought_in == 0 && self.changed.is_empty() && self.added.is_empty() && self.removed.is_empty() && self.described.is_empty()
    }
}

/// The recipe after a change, with the data and run it gives.
#[derive(Debug)]
pub struct Revised {
    pub recipe: Recipe,
    pub ds: Dataset,
    pub run: Run,
}

/// Rows by source row and occurrence, since stacking or merging can repeat a source row.
fn row_keys(ds: &Dataset) -> Vec<(usize, usize)> {
    let mut seen: BTreeMap<usize, usize> = BTreeMap::new();
    ds.rows
        .iter()
        .map(|r| {
            let n = seen.entry(*r).or_insert(0);
            *n += 1;
            (*r, *n)
        })
        .collect()
}

fn same_cell(a: CellRef<'_>, b: CellRef<'_>) -> bool {
    match (a, b) {
        (CellRef::Num(x), CellRef::Num(y)) => x == y,
        _ => a == b,
    }
}

/// Compares the final data before and after a change.
pub fn effect(old: &Dataset, new: &Dataset) -> Effect {
    let at: BTreeMap<(usize, usize), usize> = row_keys(new).into_iter().enumerate().map(|(i, k)| (k, i)).collect();
    let pairs: Vec<(usize, usize)> = row_keys(old).iter().enumerate().filter_map(|(i, k)| at.get(k).map(|j| (i, *j))).collect();
    let mut e = Effect {
        rows_before: old.n_rows(),
        rows_after: new.n_rows(),
        rows_left_out: old.n_rows() - pairs.len(),
        rows_brought_in: new.n_rows() - pairs.len(),
        ..Default::default()
    };
    for o in &old.columns {
        let Some(n) = new.col(&o.var.id) else {
            e.removed.push(o.var.name.clone());
            continue;
        };
        let values = pairs.iter().filter(|(i, j)| !same_cell(o.data.get(*i), n.data.get(*j))).count();
        if values > 0 {
            e.changed.push(Changed { name: n.var.name.clone(), values });
            continue;
        }
        let (a, b) = (&o.var, &n.var);
        let same = a.name == b.name && a.label == b.label && a.var_type == b.var_type && a.level == b.level && a.value_labels == b.value_labels && a.missing == b.missing && a.scale == b.scale;
        if !same || pairs.iter().any(|(i, j)| o.sys_reasons.get(i) != n.sys_reasons.get(j)) {
            e.described.push(b.name.clone());
        }
    }
    e.added = new.columns.iter().filter(|n| old.col(&n.var.id).is_none()).map(|n| n.var.name.clone()).collect();
    e
}

fn position(recipe: &Recipe, step: &str) -> Result<usize, String> {
    recipe.steps.iter().position(|s| s.id == step).ok_or_else(|| format!("there is no step {}", step))
}

/// The data as they are just before a step runs.
pub fn before(recipe: &Recipe, raw: &RawTable, step: &str) -> Result<Dataset, String> {
    let pos = position(recipe, step)?;
    let mut r = recipe.clone();
    r.steps.truncate(pos);
    Ok(recipe::run(&r, raw, &Decisions::default()).0)
}

/// The step a run stopped at and why, with variables by name.
fn stopped(recipe: &Recipe, run: &Run) -> Option<(String, String)> {
    let at = run.stopped_at.clone()?;
    let st = recipe.steps.iter().find(|s| s.id == at);
    let why = run
        .steps
        .iter()
        .find(|l| l.step == at)
        .map(|l| match &l.result {
            StepResult::Stopped { diffs } => diffs
                .iter()
                .map(|d| {
                    let name = st.and_then(|s| s.expects.iter().find(|e| e.id == d.var)).map(|e| e.name.clone()).unwrap_or_else(|| d.var.clone());
                    match d.what.as_str() {
                        "missing column" => format!("`{}` would not be there", name),
                        _ => format!("`{}`: {}, expected {}, found {}", name, d.what, d.expected, d.found),
                    }
                })
                .collect::<Vec<_>>()
                .join("; "),
            StepResult::Failed { error } => error.clone(),
            _ => String::new(),
        })
        .unwrap_or_default();
    Some((at, why))
}

fn title(recipe: &Recipe, step: &str) -> String {
    match recipe.steps.iter().find(|s| s.id == step) {
        Some(s) => format!("step {} ({})", s.id, s.kind.type_name()),
        None => format!("step {}", step),
    }
}

/// What each variable a step creates is, in the order the step creates them. A variable that is still the same thing
/// after an edit keeps its ID, so later steps never read another variable in its place.
fn created_keys(kind: &StepKind) -> Vec<String> {
    match kind {
        StepKind::ReverseCode { vars, into_suffix: Some(_), .. } => vars.clone(),
        StepKind::SplitMultiple { options, .. } => options.clone(),
        StepKind::Stack { groups, .. } => std::iter::once("index".to_string()).chain(groups.iter().map(|g| format!("group {}", g.vars.first().cloned().unwrap_or_default()))).collect(),
        StepKind::Unstack { levels, values, .. } => values.iter().flat_map(|v| levels.iter().map(move |l| format!("{} at {}", v, l.display()))).collect(),
        StepKind::Merge { columns, .. } => columns.iter().map(|c| format!("column {}", c.column)).chain(std::iter::once("flag".to_string())).collect(),
        _ => (0..kind.creates_count()).map(|k| k.to_string()).collect(),
    }
}

fn number(id: &str) -> usize {
    id.rsplit('.').next().and_then(|n| n.parse().ok()).unwrap_or(0)
}

/// IDs for the variables an edited step creates, and the highest number the step has ever used.
fn created_ids(st: &Step, kind: &StepKind) -> (Vec<String>, usize) {
    let mut old: Vec<(String, String)> = created_keys(&st.kind).into_iter().zip(st.creates.iter().cloned()).collect();
    let mut top = st.creates.iter().map(|c| number(c)).max().unwrap_or(0).max(st.last_created);
    let ids = created_keys(kind)
        .into_iter()
        .map(|k| match old.iter().position(|(o, _)| *o == k) {
            Some(i) => old.remove(i).1,
            None => {
                top += 1;
                format!("{}.{}", st.id, top)
            }
        })
        .collect();
    (ids, top)
}

/// Changes a step's settings (and note) where it stands, if it and every later step still run. A step that a replay
/// skipped runs again.
pub fn edit_step(recipe: &Recipe, raw: &RawTable, step: &str, kind: StepKind, note: Option<String>, now: &str) -> Result<Revised, String> {
    let pos = position(recipe, step)?;
    let old = &recipe.steps[pos];
    if std::mem::discriminant(&old.kind) != std::mem::discriminant(&kind) {
        return Err(format!("step {} is \"{}\"; remove it and add another to use a different kind of step", step, old.kind.type_name()));
    }
    let note = note.filter(|n| !n.trim().is_empty());
    let skipped = old.status != StepStatus::Active;
    if old.kind == kind && old.note == note && !skipped {
        return Err("nothing was changed: the settings are the same as before".into());
    }
    let ds = before(recipe, raw, step)?;
    for id in kind.inputs() {
        if ds.col(&id).is_none() {
            return Err(format!("variable {} is not in the data when step {} runs", id, step));
        }
    }
    let mut r = recipe.clone();
    let (creates, top) = created_ids(old, &kind);
    let st = &mut r.steps[pos];
    // Kept only when a later edit could otherwise use a number again.
    st.last_created = if creates.iter().map(|c| number(c)).max().unwrap_or(0) < top { top } else { 0 };
    if old.kind != kind || skipped {
        st.expects = steps::expectations(&kind, &ds);
    }
    st.kind = kind;
    st.creates = creates;
    st.note = note;
    st.status = StepStatus::Active;
    let (ds, run, _) = recipe::run(&r, raw, &Decisions::default());
    if let Some((at, why)) = stopped(&r, &run) {
        return Err(if at == step { why } else { format!("{} could not run after this change: {}. Change or remove that step first", title(&r, &at), why) });
    }
    let summary = if old.kind == r.steps[pos].kind && !skipped {
        format!("Changed the note on step {}.", step)
    } else {
        format!(
            "Changed step {} ({}): {} instead of {}.{}",
            step,
            old.kind.type_name(),
            recipe::describe_step(&r.steps[pos].kind, &ds),
            recipe::describe_step(&old.kind, &ds),
            if skipped { " The step is no longer skipped." } else { "" }
        )
    };
    r.bump(now, summary);
    Ok(Revised { recipe: r, ds, run })
}

/// Moves a step to another place (counted from 0), if every step still runs in the new order.
pub fn move_step(recipe: &Recipe, raw: &RawTable, step: &str, to: usize, now: &str) -> Result<Revised, String> {
    let pos = position(recipe, step)?;
    if to >= recipe.steps.len() || to == pos {
        return Err(format!("step {} cannot be moved there", step));
    }
    let mut r = recipe.clone();
    let st = r.steps.remove(pos);
    r.steps.insert(to, st);
    let (ds, run, _) = recipe::run(&r, raw, &Decisions::default());
    if let Some((at, why)) = stopped(&r, &run) {
        return Err(format!("the steps cannot run in that order: {} would stop ({})", title(&r, &at), why));
    }
    let place = if to == 0 { "to the start".to_string() } else { format!("to after step {}", r.steps[to - 1].id) };
    let summary = format!("Moved step {} ({}) {}.", step, r.steps[to].kind.type_name(), place);
    r.bump(now, summary);
    Ok(Revised { recipe: r, ds, run })
}

/// Removes a step, if the steps after it still run without it.
pub fn remove_step(recipe: &Recipe, raw: &RawTable, step: &str, now: &str) -> Result<Recipe, String> {
    let mut r = recipe.clone();
    let pos = position(recipe, step)?;
    r.last_step = r.highest_step();
    let removed = r.steps.remove(pos);
    let (_, run, _) = recipe::run(&r, raw, &Decisions::default());
    if let Some((at, why)) = stopped(&r, &run) {
        return Err(format!("step {} depends on step {} ({}); remove it first", at, step, why));
    }
    r.bump(now, format!("Removed step {} ({}).", removed.id, removed.kind.type_name()));
    Ok(r)
}

/// The versions whose changes are in force (the last is the latest), and the versions that were undone and can be
/// redone (the last is the next to redo).
fn line(recipe: &Recipe) -> (Vec<u32>, Vec<u32>) {
    let (mut past, mut undone) = (Vec::new(), Vec::new());
    for h in &recipe.history {
        match h.change {
            None => {
                past.push(h.version);
                undone.clear();
            }
            Some(Change::Undo) => undone.extend(past.pop()),
            Some(Change::Redo) => past.extend(undone.pop()),
        }
    }
    (past, undone)
}

/// What can be undone or redone: the version whose change it is, and the version whose steps it brings back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub change: u32,
    pub restore: u32,
}

pub fn undo_target(recipe: &Recipe) -> Option<Target> {
    let (past, _) = line(recipe);
    match past.as_slice() {
        [.., restore, change] => Some(Target { change: *change, restore: *restore }),
        _ => None,
    }
}

pub fn redo_target(recipe: &Recipe) -> Option<Target> {
    line(recipe).1.last().map(|v| Target { change: *v, restore: *v })
}

/// Brings back the steps of an earlier version as a new version. `target` is from [`undo_target`] or [`redo_target`],
/// and `stored` is the version it restores.
pub fn restore(recipe: &Recipe, raw: &RawTable, stored: &Recipe, target: &Target, change: Change, now: &str) -> Result<Revised, String> {
    let what = recipe.history.iter().find(|h| h.version == target.change).map(|h| h.summary.clone()).unwrap_or_default();
    let (word, done) = match change {
        Change::Undo => ("undone", "Undid"),
        Change::Redo => ("redone", "Redid"),
    };
    // A column matched for a new file belongs to that file; without it the variable would lose its data.
    if stored.import != recipe.import {
        return Err(format!("this change cannot be {}: it holds decisions made when a new file was accepted ({})", word, what.trim_end_matches('.')));
    }
    let mut r = recipe.clone();
    r.last_step = r.highest_step().max(stored.highest_step());
    r.steps = stored.steps.clone();
    let (ds, run, _) = recipe::run(&r, raw, &Decisions::default());
    if let Some((at, why)) = stopped(&r, &run) {
        return Err(format!("this change cannot be {}: {} would not run on the current file ({})", word, title(&r, &at), why));
    }
    r.bump(now, format!("{} version {}: {}", done, target.change, what));
    if let Some(h) = r.history.last_mut() {
        h.change = Some(change);
    }
    Ok(Revised { recipe: r, ds, run })
}
