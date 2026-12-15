//! Recipe sharing between projects: the steps of another project's recipe, added to this project.
//!
//! The other recipe's source variables are matched to this project's by original name (and the aliases either recipe
//! has confirmed), or by a mapping the person chooses; variables the other recipe's steps created take the IDs of the
//! steps as they are added here. Each chosen step is checked against what it expected in its own project (the type
//! of each input, and for reverse coding the response scale), then run, in order, on a copy. A step that cannot run
//! here is left out with the reason, and so is any later step that needs a variable it would have made, reads values
//! it would have changed in place (missing declarations, reverse coding or a recode in place), or comes after a step
//! that changes the rows (excluding flagged rows, stacking, unstacking, merging). Nothing is guessed: a variable with
//! no match stays unmatched until the person maps it.

use crate::model::*;
use crate::recipe::{self, describe_step, Recipe, StepStatus};
use crate::steps::{self, SchemaDiff, StepKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How one source variable of the other recipe is found here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceMatch {
    /// Its ID in the other recipe.
    pub id: String,
    pub original_name: String,
    pub var_type: VarType,
    /// The ID of the variable here, if it was found.
    pub var: Option<String>,
    /// "originalName", "alias" or "chosen".
    pub matched_by: Option<String>,
    /// Whether a chosen step reads it.
    pub used: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "outcome")]
pub enum Outcome {
    /// It runs here, as the step `id`.
    Added { id: String, summary: String },
    /// Not chosen by the person.
    NotChosen,
    /// Skipped in the other project, so there is nothing to repeat.
    SkippedThere,
    /// It cannot be used here.
    LeftOut { reason: String },
    /// Its inputs are not what it expected.
    Stopped { diffs: Vec<SchemaDiff> },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepCheck {
    /// Its ID in the other recipe.
    pub step: String,
    pub title: String,
    /// What it does, with this project's names when it could be matched.
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(flatten)]
    pub outcome: Outcome,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub sources: Vec<SourceMatch>,
    pub steps: Vec<StepCheck>,
}

impl Plan {
    pub fn added(&self) -> usize {
        self.steps.iter().filter(|s| matches!(s.outcome, Outcome::Added { .. })).count()
    }
}

/// The result of using another recipe here: the plan, and the recipe and data with the steps that could run.
pub struct Adopted {
    pub plan: Plan,
    pub recipe: Recipe,
    pub ds: Dataset,
}

/// The variables whose values (or missing declarations) a step changes in place, so later steps that read them
/// depend on it. `None` means it changes the rows themselves, which every later step depends on.
fn changes_in_place(kind: &StepKind) -> Option<Vec<String>> {
    match kind {
        StepKind::SetMissing { vars, .. } => Some(vars.clone()),
        StepKind::ReverseCode { vars, into_suffix: None, .. } => Some(vars.clone()),
        StepKind::Recode { var, into: None, .. } | StepKind::ToNumeric { var, .. } | StepKind::ToText { var } => Some(vec![var.clone()]),
        StepKind::ExcludeFlagged { .. } | StepKind::Stack { .. } | StepKind::Unstack { .. } | StepKind::Merge { .. } => None,
        _ => Some(Vec::new()),
    }
}

/// Whether a step's result depends on the values of its inputs (and not only on their names).
fn reads_values(kind: &StepKind) -> bool {
    !matches!(kind, StepKind::Rename { .. } | StepKind::Relabel { .. } | StepKind::SetNote { .. } | StepKind::SetValueLabels { .. } | StepKind::SetLevel { .. } | StepKind::SetScale { .. } | StepKind::SetMissing { .. })
}

fn find_source(other: &crate::table::SourceVar, this: &Recipe, ds: &Dataset) -> Option<(String, &'static str)> {
    let here = |id: &str| ds.col(id).is_some();
    if let Some(sv) = this.import.columns.iter().find(|c| c.original_name == other.original_name && here(&c.id)) {
        return Some((sv.id.clone(), "originalName"));
    }
    this.import
        .columns
        .iter()
        .find(|c| here(&c.id) && (c.aliases.contains(&other.original_name) || other.aliases.contains(&c.original_name)))
        .map(|c| (c.id.clone(), "alias"))
}

/// Uses the steps of `other` in this project. `mapping` gives this project's variable for source variables of the
/// other recipe (by its ID there); `chosen` lists the other recipe's steps to use, or all of them when `None`.
/// `note` gives, for a step's ID in the other recipe, the text put before the step's own note.
pub fn adopt(other: &Recipe, this: &Recipe, ds: &Dataset, mapping: &BTreeMap<String, String>, chosen: Option<&[String]>, note: &dyn Fn(&str) -> String, now: &str) -> Adopted {
    let mut sources: Vec<SourceMatch> = other
        .import
        .columns
        .iter()
        .map(|sv| {
            let (var, by) = match mapping.get(&sv.id).filter(|v| ds.col(v).is_some()) {
                Some(v) => (Some(v.clone()), Some("chosen".to_string())),
                None => match find_source(sv, this, ds) {
                    Some((v, by)) => (Some(v), Some(by.to_string())),
                    None => (None, None),
                },
            };
            SourceMatch { id: sv.id.clone(), original_name: sv.original_name.clone(), var_type: sv.var_type, var, matched_by: by, used: false }
        })
        .collect();
    // Other ID to ID here; a created variable is added once the step that makes it has run here.
    let mut ids: BTreeMap<String, String> = sources.iter().filter_map(|s| s.var.clone().map(|v| (s.id.clone(), v))).collect();
    // Created variables of steps that did not come across, with the step that would have made them.
    let mut missing_from: BTreeMap<String, String> = BTreeMap::new();
    // Variables a step that did not come across would have changed in place, with that step.
    let mut tainted: BTreeMap<String, Vec<String>> = BTreeMap::new();
    // The first step that changes the rows and did not come across: every step after it saw other rows.
    let mut rows_from: Option<String> = None;
    let mut recipe = this.clone();
    let mut work = ds.clone();
    let mut checks = Vec::new();
    for st in &other.steps {
        let title = st.kind.type_name().to_string();
        let mut check = StepCheck { step: st.id.clone(), title, text: String::new(), note: st.note.clone(), outcome: Outcome::NotChosen };
        let take = chosen.map(|c| c.iter().any(|x| *x == st.id)).unwrap_or(true);
        // A step that does not come across: what it would have made is missing, and what it would have changed in
        // place is not as later steps expect.
        let mark_lost = |missing_from: &mut BTreeMap<String, String>, tainted: &mut BTreeMap<String, Vec<String>>, rows_from: &mut Option<String>| {
            for c in &st.creates {
                missing_from.insert(c.clone(), st.id.clone());
            }
            match changes_in_place(&st.kind) {
                Some(vs) => {
                    for v in vs {
                        tainted.entry(v).or_default().push(st.id.clone());
                    }
                }
                None => {
                    rows_from.get_or_insert_with(|| st.id.clone());
                }
            }
        };
        for id in st.kind.inputs() {
            if let Some(s) = sources.iter_mut().find(|s| s.id == id) {
                if take {
                    s.used = true;
                }
            }
        }
        if !take {
            check.text = describe_with(&st.kind, &ids, &sources, &missing_from, &work);
            mark_lost(&mut missing_from, &mut tainted, &mut rows_from);
            checks.push(check);
            continue;
        }
        if matches!(st.status, StepStatus::Skipped { .. }) {
            check.text = describe_with(&st.kind, &ids, &sources, &missing_from, &work);
            check.outcome = Outcome::SkippedThere;
            // It did not run there either, so later steps never saw its changes; only what it would make is missing.
            for c in &st.creates {
                missing_from.insert(c.clone(), st.id.clone());
            }
            checks.push(check);
            continue;
        }
        if let StepKind::Merge { file_name, .. } = &st.kind {
            check.text = describe_with(&st.kind, &ids, &sources, &missing_from, &work);
            check.outcome = Outcome::LeftOut { reason: format!("a merge reads a file kept in its own project; add {} to this project and build the merge here", file_name) };
            mark_lost(&mut missing_from, &mut tainted, &mut rows_from);
            checks.push(check);
            continue;
        }
        // Every input needs a variable here.
        let mut unresolved = Vec::new();
        for id in st.kind.inputs() {
            if ids.contains_key(&id) {
                continue;
            }
            let why = if let Some(step) = missing_from.get(&id) {
                format!("a variable made by step {}, which is not added", step)
            } else if let Some(s) = sources.iter().find(|s| s.id == id) {
                format!("`{}`, which has no variable here; choose one to use", s.original_name)
            } else {
                format!("variable {}, which the other recipe does not describe", id)
            };
            if !unresolved.contains(&why) {
                unresolved.push(why);
            }
        }
        if let Some(step) = &rows_from {
            unresolved.push(format!("the rows as they were after step {}, which is not added", step));
        }
        if reads_values(&st.kind) {
            let mut by_step: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for id in st.kind.inputs() {
                // A variable with no match here is already named above; choosing one may also bring back the step.
                let Some(here) = ids.get(&id) else { continue };
                let name = work
                    .col(here)
                    .map(|c| format!("`{}`", c.var.name))
                    .or_else(|| sources.iter().find(|s| s.id == id).map(|s| format!("`{}`", s.original_name)))
                    .unwrap_or_else(|| id.clone());
                for step in tainted.get(&id).into_iter().flatten() {
                    by_step.entry(step.clone()).or_default().push(name.clone());
                }
            }
            for (step, names) in by_step {
                unresolved.push(format!("the values step {} sets in {}, and that step is not added", step, crate::steps::join_and(&names)));
            }
        }
        if !unresolved.is_empty() {
            check.text = describe_with(&st.kind, &ids, &sources, &missing_from, &work);
            check.outcome = Outcome::LeftOut { reason: format!("it needs {}", crate::steps::join_and(&unresolved)) };
            mark_lost(&mut missing_from, &mut tainted, &mut rows_from);
            checks.push(check);
            continue;
        }
        let map = |id: &str| ids.get(id).cloned().unwrap_or_else(|| id.to_string());
        let kind = st.kind.map_ids(&map);
        check.text = describe_step(&kind, &work);
        // What the step expected in its own project, pointed at the variables here.
        let expects: Vec<steps::VarExpect> = st.expects.iter().map(|e| steps::VarExpect { id: map(&e.id), ..e.clone() }).collect();
        let diffs = steps::check(&expects, &work);
        if !diffs.is_empty() {
            check.outcome = Outcome::Stopped { diffs };
            mark_lost(&mut missing_from, &mut tainted, &mut rows_from);
            checks.push(check);
            continue;
        }
        let new_id = recipe.next_step_id();
        let step_note = match &st.note {
            Some(n) if !n.trim().is_empty() => format!("{} {}", note(&st.id), n.trim()),
            _ => note(&st.id),
        };
        match recipe::add_step(&mut recipe, &mut work, kind, Some(step_note), now) {
            Ok(out) => {
                let made = &recipe.steps.last().unwrap().creates;
                for (k, c) in st.creates.iter().enumerate() {
                    if let Some(n) = made.get(k) {
                        ids.insert(c.clone(), n.clone());
                    }
                }
                check.outcome = Outcome::Added { id: new_id, summary: out.summary };
            }
            Err(e) => {
                check.outcome = Outcome::LeftOut { reason: e };
                mark_lost(&mut missing_from, &mut tainted, &mut rows_from);
            }
        }
        checks.push(check);
    }
    Adopted { plan: Plan { sources, steps: checks }, recipe, ds: work }
}

/// A step's description with this project's names where its variables are matched, and otherwise the other
/// recipe's original name or the step that would have made the variable.
fn describe_with(kind: &StepKind, ids: &BTreeMap<String, String>, sources: &[SourceMatch], missing_from: &BTreeMap<String, String>, ds: &Dataset) -> String {
    let k = kind.map_ids(&|id: &str| match ids.get(id) {
        Some(v) => v.clone(),
        None => match (sources.iter().find(|s| s.id == id), missing_from.get(id)) {
            (Some(s), _) => format!("`{}` (not matched here)", s.original_name),
            (None, Some(step)) => format!("a variable made by step {}", step),
            _ => format!("variable {}", id),
        },
    });
    describe_step(&k, ds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Every variable a step reads is re-pointed, and nothing else changes.
    #[test]
    fn map_ids_moves_exactly_the_inputs_of_every_kind_of_step() {
        let kinds = [
            json!({ "type": "setMissing", "vars": ["v1", "v2"], "codes": [] }),
            json!({ "type": "rename", "var": "v1", "name": "v2" }),
            json!({ "type": "relabel", "var": "v1", "label": "v2" }),
            json!({ "type": "setValueLabels", "vars": ["v1"], "labels": [] }),
            json!({ "type": "setLevel", "vars": ["v1"], "level": "ordinal" }),
            json!({ "type": "setScale", "vars": ["v1"], "scale": "v2" }),
            json!({ "type": "toNumeric", "var": "v1" }),
            json!({ "type": "toText", "var": "v1" }),
            json!({ "type": "recode", "var": "v1", "rules": [] }),
            json!({ "type": "reverseCode", "vars": ["v1", "s2.1"], "min": 1, "max": 5 }),
            json!({ "type": "scaleScore", "name": "v9", "items": ["v1", "v2"], "method": "sum", "minAnswered": 1 }),
            json!({ "type": "compute", "name": "v9", "formula": "{v1} + {s2.1} * 2 + \"{v3}\"" }),
            json!({ "type": "standardize", "var": "v1", "method": "z", "name": "v1_z" }),
            json!({ "type": "flag", "name": "f", "rule": "{v1} < 3" }),
            json!({ "type": "excludeFlagged", "flag": "s3.1" }),
            json!({ "type": "stack", "groups": [{ "name": "x", "vars": ["v1", "v2"] }], "indexName": "i", "indexValues": [1, 2] }),
            json!({ "type": "unstack", "ids": ["v1"], "index": "v2", "levels": [1], "values": ["v3"], "carry": ["v4"] }),
            json!({ "type": "merge", "file": "m1", "fileName": "x.csv", "keys": [{ "var": "v1", "column": "v1" }], "columns": [], "flagName": "f" }),
            json!({ "type": "splitMultiple", "var": "v1", "separator": ";", "prefix": "v1", "options": [] }),
            json!({ "type": "flagSpeed", "name": "f", "var": "v1", "belowSeconds": 60 }),
            json!({ "type": "flagStraightline", "name": "f", "items": ["v1", "v2"], "minAnswered": 2 }),
            json!({ "type": "flagAttention", "name": "f", "var": "v1", "correct": [1] }),
        ];
        for k in kinds {
            let kind: StepKind = serde_json::from_value(k.clone()).unwrap_or_else(|e| panic!("{}: {}", k, e));
            let moved = kind.map_ids(&|id: &str| format!("x{}", id));
            let want: Vec<String> = kind.inputs().iter().map(|i| format!("x{}", i)).collect();
            assert_eq!(moved.inputs(), want, "{}", k);
            assert!(!want.is_empty(), "{}", k);
            // Back again gives the step as it was.
            assert_eq!(moved.map_ids(&|id: &str| id.trim_start_matches('x').to_string()), kind, "{}", k);
        }
    }
}
