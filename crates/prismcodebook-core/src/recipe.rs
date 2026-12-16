//! The recipe: the import settings and an ordered list of steps, each with the schema it expects. Running a recipe on
//! a raw table produces the final dataset version; replaying it on a new file stops at the first step whose inputs no
//! longer match and shows the difference. It never guesses.

use crate::model::*;
use crate::steps::{self, Outcome, SchemaDiff, StepKind, VarExpect};
use crate::table::{build_dataset, HeaderRows, ImportReport, ImportSpec, RawTable};
use serde::{Deserialize, Serialize};

pub const RECIPE_FORMAT: &str = "prism-codebook-recipe";
/// The newest recipe format this version reads. A recipe is written as format 1 unless it holds something that 0.1.2 and
/// earlier would refuse or read differently (see [`Recipe::to_json`]), so those copies open every recipe they can.
pub const RECIPE_FORMAT_VERSION: u32 = 2;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "state")]
pub enum StepStatus {
    Active,
    /// Skipped on the user's decision during a replay, with the reason they gave.
    Skipped { reason: String },
}

fn active() -> StepStatus {
    StepStatus::Active
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub id: String,
    #[serde(flatten)]
    pub kind: StepKind,
    /// IDs of the variables this step creates.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub creates: Vec<String>,
    /// The input schema the step expects.
    #[serde(default)]
    pub expects: Vec<VarExpect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// When the step was added (ISO 8601, UTC).
    pub applied: String,
    #[serde(default = "active")]
    pub status: StepStatus,
    /// The highest number an edit took away from a variable this step created, so the number is never used again for
    /// another variable. 0 when no edit did.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub last_created: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// A version that undid or redid another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Change {
    Undo,
    Redo,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionEntry {
    pub version: u32,
    pub date: String,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<Change>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recipe {
    pub format: String,
    pub format_version: u32,
    pub version: u32,
    pub created: String,
    pub import: ImportSpec,
    pub steps: Vec<Step>,
    #[serde(default)]
    pub history: Vec<VersionEntry>,
    /// The highest step number in use when a step was last removed or undone. A step's number is never used again, so
    /// a variable of another wave with the same ID is always the same variable.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub last_step: usize,
}

impl Recipe {
    pub fn new(import: ImportSpec, now: &str) -> Self {
        Recipe {
            format: RECIPE_FORMAT.into(),
            format_version: 1,
            version: 1,
            created: now.into(),
            import,
            steps: Vec::new(),
            history: vec![VersionEntry { version: 1, date: now.into(), summary: "Imported the source file.".into(), change: None }],
            last_step: 0,
        }
    }

    pub fn from_json(s: &str) -> Result<Recipe, String> {
        let v: serde_json::Value = serde_json::from_str(s).map_err(|e| format!("the recipe file is not valid JSON: {}", e))?;
        if v.get("format").and_then(|f| f.as_str()) != Some(RECIPE_FORMAT) {
            return Err("this file is not a Prism Codebook recipe".into());
        }
        let fv = v.get("formatVersion").and_then(|f| f.as_u64()).unwrap_or(0) as u32;
        if fv > RECIPE_FORMAT_VERSION {
            return Err(format!("this recipe uses format version {}, and this copy of Prism Codebook reads up to version {}; update Prism Codebook to open it", fv, RECIPE_FORMAT_VERSION));
        }
        serde_json::from_value(v).map_err(|e| format!("the recipe could not be read: {}", e))
    }

    /// The recipe as it is stored. It is format 2 when a file of it had question text under the names without import IDs
    /// (see [`Recipe::read_with`]), when the rows above the data were chosen, or when it has a note step: an earlier copy
    /// would count the question text as a respondent, or not know the step, so it must say it is too old instead.
    pub fn to_json(&self) -> String {
        let chosen = !matches!(self.import.header_rows, None | Some(HeaderRows::Detect));
        let newer = chosen || self.steps.iter().any(|s| matches!(s.kind, StepKind::SetNote { .. }));
        let mut r = std::borrow::Cow::Borrowed(self);
        if newer && self.format_version < 2 {
            r.to_mut().format_version = 2;
        }
        serde_json::to_string_pretty(r.as_ref()).expect("a recipe always serializes") + "\n"
    }

    /// Records that this recipe was used on `raw`, whose layout an earlier copy of the program may not know.
    pub fn read_with(&mut self, raw: &RawTable) {
        if raw.header_extra == 1 {
            self.format_version = self.format_version.max(2);
        }
    }

    pub(crate) fn bump(&mut self, now: &str, summary: String) {
        self.version += 1;
        self.history.push(VersionEntry { version: self.version, date: now.into(), summary, change: None });
    }

    /// The highest step number this recipe has ever used, as far as it knows.
    pub fn highest_step(&self) -> usize {
        self.steps.iter().filter_map(|s| s.id.strip_prefix('s').and_then(|x| x.parse::<usize>().ok())).max().unwrap_or(0).max(self.last_step)
    }

    pub fn next_step_id(&self) -> String {
        format!("s{}", self.highest_step() + 1)
    }
}

/// What happened to one step in a run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "result")]
pub enum StepResult {
    Reproduced { outcome: Outcome },
    /// The step was not run: its inputs do not match what it expects.
    Stopped { diffs: Vec<SchemaDiff> },
    /// The step's inputs matched, and applying it failed.
    Failed { error: String },
    Skipped { reason: String },
    /// Not reached because an earlier step stopped.
    NotRun,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepLog {
    pub step: String,
    pub title: String,
    #[serde(flatten)]
    pub result: StepResult,
    /// The step was changed by a replay decision.
    #[serde(default)]
    pub updated: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub import: ImportReport,
    pub steps: Vec<StepLog>,
    /// The step the run stopped at, if any.
    pub stopped_at: Option<String>,
    pub rows: usize,
}

impl Run {
    pub fn complete(&self) -> bool {
        self.stopped_at.is_none()
    }
}

/// Decisions the user makes when a replay stops. They are recorded in a new recipe version.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Decisions {
    /// Variable ID to the column of the new file that holds it.
    #[serde(default)]
    pub mappings: Vec<Mapping>,
    #[serde(default)]
    pub skips: Vec<Skip>,
    #[serde(default)]
    pub updates: Vec<Update>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mapping {
    pub id: String,
    pub column: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Skip {
    pub step: String,
    #[serde(default)]
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    pub step: String,
    pub kind: StepKind,
}

impl Decisions {
    pub fn is_empty(&self) -> bool {
        self.mappings.is_empty() && self.skips.is_empty() && self.updates.is_empty()
    }
}

/// Runs the recipe on a raw table. With `decisions`, mappings, skips and updates are applied as the run goes; the
/// returned recipe records them (and the expectations of updated steps) but is only kept if the caller saves it.
pub fn run(recipe: &Recipe, raw: &RawTable, decisions: &Decisions) -> (Dataset, Run, Recipe) {
    let maps: Vec<(String, String)> = decisions.mappings.iter().map(|m| (m.id.clone(), m.column.clone())).collect();
    let (mut ds, import) = build_dataset(raw, &recipe.import, &maps);
    let mut out = recipe.clone();
    let mut logs = Vec::new();
    let mut stopped_at = None;
    for (k, st) in recipe.steps.iter().enumerate() {
        let title = st.kind.type_name().to_string();
        if stopped_at.is_some() {
            logs.push(StepLog { step: st.id.clone(), title, result: StepResult::NotRun, updated: false });
            continue;
        }
        if let Some(sk) = decisions.skips.iter().find(|s| s.step == st.id) {
            out.steps[k].status = StepStatus::Skipped { reason: sk.reason.clone() };
            logs.push(StepLog { step: st.id.clone(), title, result: StepResult::Skipped { reason: sk.reason.clone() }, updated: false });
            continue;
        }
        if let StepStatus::Skipped { reason } = &st.status {
            logs.push(StepLog { step: st.id.clone(), title, result: StepResult::Skipped { reason: reason.clone() }, updated: false });
            continue;
        }
        let update = decisions.updates.iter().find(|u| u.step == st.id);
        let kind = update.map(|u| u.kind.clone()).unwrap_or_else(|| st.kind.clone());
        let expects = if update.is_some() { steps::expectations(&kind, &ds) } else { st.expects.clone() };
        // An updated step must still have its inputs.
        let mut diffs = steps::check(&expects, &ds);
        if update.is_some() {
            for id in kind.inputs() {
                if ds.col(&id).is_none() && !diffs.iter().any(|d| d.var == id) {
                    diffs.push(SchemaDiff { var: id.clone(), what: "missing column".into(), expected: "a column for this variable".into(), found: "none".into() });
                }
            }
        }
        if !diffs.is_empty() {
            logs.push(StepLog { step: st.id.clone(), title, result: StepResult::Stopped { diffs }, updated: update.is_some() });
            stopped_at = Some(st.id.clone());
            continue;
        }
        let creates = if kind.creates_count() == st.creates.len() {
            st.creates.clone()
        } else {
            (1..=kind.creates_count()).map(|i| format!("{}.{}", st.id, i)).collect()
        };
        let moved_needlessly = if update.is_some() { needless_scale_moves(&st.kind, &kind, &st.expects, &ds) } else { Vec::new() };
        match steps::apply(&kind, &st.id, &creates, &mut ds) {
            Ok(mut outcome) => {
                if let (false, StepKind::ReverseCode { vars, min, max, scales, .. }) = (moved_needlessly.is_empty(), &st.kind) {
                    let names: Vec<String> = moved_needlessly.iter().map(|id| ds.col(id).map(|c| c.var.name.clone()).unwrap_or_else(|| id.clone())).collect();
                    let old: Vec<String> = steps::scale_groups(vars, scales, *min, *max)
                        .iter()
                        .filter(|(_, items)| items.iter().any(|i| moved_needlessly.contains(i)))
                        .map(|((lo, hi), _)| format!("{} to {}", fmt_num(*lo), fmt_num(*hi)))
                        .collect();
                    outcome.warnings.push(format!(
                        "{} {} on the new scale, but every value in this file still fits the old one ({}). If only the other items changed scale, undo this update and update only those.",
                        steps::join_and(&names),
                        if names.len() == 1 { "is now reversed" } else { "are now reversed" },
                        old.join(", ")
                    ));
                }
                if update.is_some() {
                    out.steps[k].kind = kind.clone();
                    out.steps[k].expects = expects;
                    out.steps[k].creates = creates;
                }
                logs.push(StepLog { step: st.id.clone(), title, result: StepResult::Reproduced { outcome }, updated: update.is_some() });
            }
            Err(error) => {
                logs.push(StepLog { step: st.id.clone(), title, result: StepResult::Failed { error }, updated: update.is_some() });
                stopped_at = Some(st.id.clone());
            }
        }
    }
    for m in &decisions.mappings {
        if let Some(sv) = out.import.columns.iter_mut().find(|c| c.id == m.id) {
            if sv.original_name != m.column && !sv.aliases.contains(&m.column) {
                sv.aliases.push(m.column.clone());
            }
        }
    }
    let rows = ds.n_rows();
    (ds, Run { import, steps: logs, stopped_at, rows }, out)
}

/// For an updated Reverse code step: the items given a new scale although the file's values all fit the scale the
/// step expected of them before. Reversing such an item on the new scale is almost always a mistake.
fn needless_scale_moves(before: &StepKind, after: &StepKind, expects: &[steps::VarExpect], ds: &Dataset) -> Vec<String> {
    let (StepKind::ReverseCode { vars, min, max, scales, .. }, StepKind::ReverseCode { min: nmin, max: nmax, scales: nscales, .. }) = (before, after) else {
        return Vec::new();
    };
    let fits_old: Vec<String> = {
        let diffs = steps::check(expects, ds);
        vars.iter().filter(|v| !diffs.iter().any(|d| &d.var == *v)).cloned().collect()
    };
    vars.iter()
        .filter(|v| fits_old.contains(v))
        .filter(|v| steps::item_scale(scales, v, *min, *max) != steps::item_scale(nscales, v, *nmin, *nmax))
        .cloned()
        .collect()
}

/// Records replay decisions as a new recipe version. Call only when the run with those decisions completed.
pub fn record_decisions(updated: &mut Recipe, base_version: u32, decisions: &Decisions, now: &str, ds: &Dataset) {
    if decisions.is_empty() {
        return;
    }
    let mut parts = Vec::new();
    for m in &decisions.mappings {
        let name = updated.import.columns.iter().find(|c| c.id == m.id).map(|c| c.original_name.clone()).unwrap_or_else(|| m.id.clone());
        parts.push(format!("column `{}` mapped to variable `{}` ({})", m.column, name, m.id));
    }
    for s in &decisions.skips {
        parts.push(format!("step {} skipped{}", s.step, if s.reason.is_empty() { String::new() } else { format!(" ({})", s.reason) }));
    }
    for u in &decisions.updates {
        parts.push(format!("step {} updated: {}", u.step, describe_step(&u.kind, ds)));
    }
    updated.version = base_version;
    updated.bump(now, format!("Replay decisions: {}.", parts.join("; ")));
}

/// Adds a step to the recipe after applying it to `ds` (the current final dataset version). On success `ds` holds the
/// new version and the recipe has a new version.
pub fn add_step(recipe: &mut Recipe, ds: &mut Dataset, kind: StepKind, note: Option<String>, now: &str) -> Result<Outcome, String> {
    let id = recipe.next_step_id();
    let creates: Vec<String> = (1..=kind.creates_count()).map(|i| format!("{}.{}", id, i)).collect();
    let expects = steps::expectations(&kind, ds);
    for inp in kind.inputs() {
        if ds.col(&inp).is_none() {
            return Err(format!("variable {} is not in the data", inp));
        }
    }
    let mut work = ds.clone();
    let outcome = steps::apply(&kind, &id, &creates, &mut work)?;
    let summary = format!("Added step {}: {}", id, outcome.summary);
    recipe.steps.push(Step { id, kind, creates, expects, note: note.filter(|n| !n.trim().is_empty()), applied: now.into(), status: StepStatus::Active, last_created: 0 });
    recipe.bump(now, summary);
    *ds = work;
    Ok(outcome)
}

/// Changes a step's note.
pub fn set_note(recipe: &mut Recipe, step: &str, note: Option<String>, now: &str) -> Result<(), String> {
    let s = recipe.steps.iter_mut().find(|s| s.id == step).ok_or_else(|| format!("there is no step {}", step))?;
    s.note = note.filter(|n| !n.trim().is_empty());
    recipe.bump(now, format!("Changed the note on step {}.", step));
    Ok(())
}

/// A sample of how a step changes values, shown before it is applied.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub ok: bool,
    pub error: Option<String>,
    pub outcome: Option<Outcome>,
    /// Values that differ, per variable.
    pub changed_values: usize,
    pub rows_affected: usize,
    pub rows_removed: usize,
    /// The number of rows after the step, which differs from before when the step changes the shape of the data.
    pub rows_after: usize,
    pub new_variables: Vec<String>,
    pub samples: Vec<Sample>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    pub row: usize,
    pub variable: String,
    pub before: String,
    pub after: String,
}

pub fn cell_text(c: CellRef<'_>) -> String {
    match c {
        CellRef::Sys => String::new(),
        CellRef::Num(x) => fmt_num(x),
        CellRef::Text(t) => t.to_string(),
    }
}

/// A cell for the preview: numbers are shortened for reading, and the data keep every digit.
fn sample_text(c: CellRef<'_>) -> String {
    match c {
        CellRef::Num(x) => fmt_short(x),
        _ => cell_text(c),
    }
}

/// Shows what a step would do without applying it.
pub fn preview(ds: &Dataset, kind: &StepKind, next_id: &str) -> Preview {
    let creates: Vec<String> = (1..=kind.creates_count()).map(|i| format!("{}.{}", next_id, i)).collect();
    let mut work = ds.clone();
    match steps::apply(kind, next_id, &creates, &mut work) {
        Err(e) => Preview { ok: false, error: Some(e), outcome: None, changed_values: 0, rows_affected: 0, rows_removed: 0, rows_after: ds.n_rows(), new_variables: vec![], samples: vec![], warnings: vec![] },
        Ok(outcome) => {
            let mut samples = Vec::new();
            let mut changed = 0usize;
            let mut rows_hit = std::collections::BTreeSet::new();
            let same_rows = work.n_rows() == ds.n_rows();
            if same_rows {
                for c in &ds.columns {
                    if let Some(w) = work.col(&c.var.id) {
                        for r in 0..ds.n_rows() {
                            let a = c.data.get(r);
                            let b = w.data.get(r);
                            let differ = match (a, b) {
                                (CellRef::Num(x), CellRef::Num(y)) => x != y,
                                _ => a != b,
                            };
                            if differ {
                                changed += 1;
                                rows_hit.insert(r);
                                if samples.len() < 12 {
                                    let (mut before, mut after) = (sample_text(a), sample_text(b));
                                    if before == after {
                                        (before, after) = (cell_text(a), cell_text(b));
                                    }
                                    samples.push(Sample { row: ds.rows[r], variable: w.var.name.clone(), before, after });
                                }
                            }
                        }
                        // A blank given a reason has no new value, so its reason is shown.
                        if matches!(kind, StepKind::MarkSkipped { .. }) {
                            let new = w.sys_reasons.iter().filter(|(r, _)| !c.sys_reasons.contains_key(r));
                            for (r, why) in new.take(12usize.saturating_sub(samples.len())) {
                                samples.push(Sample { row: ds.rows[*r], variable: w.var.name.clone(), before: String::new(), after: format!("blank: {}", why) });
                            }
                        }
                    }
                }
            }
            let new_vars: Vec<&Column> = work.columns.iter().filter(|c| ds.col(&c.var.id).is_none()).collect();
            {
                for nc in &new_vars {
                    // For a flag, show flagged rows first: they are the ones worth checking.
                    let is_flag = nc.var.value_labels.iter().any(|l| l.label == "Flagged");
                    let mut rows: Vec<usize> = (0..work.n_rows()).collect();
                    if is_flag {
                        rows.sort_by_key(|&r| (nc.valid_num(r) != Some(1.0), r));
                    }
                    for r in rows.into_iter().take(6) {
                        if samples.len() >= 18 {
                            break;
                        }
                        samples.push(Sample { row: work.rows[r], variable: nc.var.name.clone(), before: String::new(), after: sample_text(nc.data.get(r)) });
                    }
                }
            }
            Preview {
                ok: true,
                error: None,
                changed_values: changed,
                rows_affected: if same_rows { rows_hit.len().max(outcome.rows_affected) } else { 0 },
                rows_removed: ds.n_rows().saturating_sub(work.n_rows()),
                rows_after: work.n_rows(),
                new_variables: new_vars.iter().map(|c| c.var.name.clone()).collect(),
                samples,
                warnings: outcome.warnings.clone(),
                outcome: Some(outcome),
            }
        }
    }
}

fn names(ds: &Dataset, ids: &[String]) -> String {
    steps::join_and(&ids.iter().map(|id| ds.col(id).map(|c| format!("`{}`", c.var.name)).unwrap_or_else(|| id.clone())).collect::<Vec<_>>())
}

/// One line describing a step's settings, with current variable names.
pub fn describe_step(kind: &StepKind, ds: &Dataset) -> String {
    use crate::formula::display;
    match kind {
        StepKind::SetMissing { vars, codes, range, blank } => {
            let d = steps::describe_missing(&MissingDecl { codes: codes.clone(), range: *range, blank: *blank });
            format!("{}: missing codes {}{}", names(ds, vars), if d.is_empty() { "none".into() } else { d }, if *blank == BlankRule::Valid { "; blanks are valid answers" } else { "" })
        }
        StepKind::Rename { var, name } => format!("{} renamed to `{}`", names(ds, &[var.clone()]), name),
        StepKind::Relabel { var, label } if label.is_empty() => format!("{}: label removed", names(ds, &[var.clone()])),
        StepKind::Relabel { var, label } => format!("{} labeled \"{}\"", names(ds, &[var.clone()]), label),
        StepKind::SetValueLabels { vars, labels } => format!("{}: {}", names(ds, vars), labels.iter().map(|l| format!("{} = {}", l.value.display(), l.label)).collect::<Vec<_>>().join("; ")),
        StepKind::SetNote { var, note } if note.trim().is_empty() => format!("{}: note removed", names(ds, &[var.clone()])),
        StepKind::SetNote { var, note } => format!("{} noted \"{}\"", names(ds, &[var.clone()]), note.split_whitespace().collect::<Vec<_>>().join(" ")),
        StepKind::SetLevel { vars, level } => format!("{} set to {}", names(ds, vars), level.word()),
        StepKind::SetScale { vars, scale, min, max } => format!(
            "{} in scale \"{}\"{}",
            names(ds, vars),
            scale,
            match (min, max) {
                (Some(a), Some(b)) => format!(", {} to {}", fmt_num(*a), fmt_num(*b)),
                _ => String::new(),
            }
        ),
        StepKind::ToNumeric { var, unparsable } => format!("{} to numeric{}", names(ds, &[var.clone()]), if *unparsable == steps::Unparsable::Missing { ", non-numbers become system missing" } else { "" }),
        StepKind::ToText { var } => format!("{} to text", names(ds, &[var.clone()])),
        StepKind::Recode { var, rules, into, .. } => format!(
            "{}{}, {} rule{}",
            names(ds, &[var.clone()]),
            into.as_ref().map(|n| format!(" into `{}`", n.name)).unwrap_or_default(),
            rules.len(),
            if rules.len() == 1 { "" } else { "s" }
        ),
        StepKind::ReverseCode { vars, min, max, into_suffix, scales } => format!(
            "{}{}",
            steps::scale_groups(vars, scales, *min, *max)
                .iter()
                .map(|((lo, hi), items)| format!("{} on {} to {}", names(ds, items), fmt_num(*lo), fmt_num(*hi)))
                .collect::<Vec<_>>()
                .join("; "),
            into_suffix.as_ref().map(|s| format!(", into new variables ending \"{}\"", s)).unwrap_or_default()
        ),
        StepKind::ScaleScore { name, items, method, min_answered, .. } => format!(
            "`{}` = {} of {}, at least {} answered",
            name,
            match method {
                steps::ScoreMethod::Sum => "sum",
                steps::ScoreMethod::Mean => "mean",
            },
            names(ds, items),
            min_answered
        ),
        StepKind::Compute { name, formula, .. } => format!("`{}` = {}", name, display(formula, ds)),
        StepKind::Standardize { var, method, name } => format!(
            "`{}` = {} {}",
            name,
            match method {
                steps::StandardizeMethod::Z => "z-score of",
                steps::StandardizeMethod::Center => "centered",
            },
            names(ds, &[var.clone()])
        ),
        StepKind::Flag { name, rule, .. } => format!("`{}` marks rows where {}", name, display(rule, ds)),
        StepKind::MarkSkipped { vars, reason, rule } => format!(
            "blanks of {} marked \"{}\"{}",
            names(ds, vars),
            reason.trim(),
            if rule.trim().is_empty() { String::new() } else { format!(" where {}", display(rule.trim(), ds)) }
        ),
        StepKind::ExcludeFlagged { flag } => format!("rows flagged by {} excluded", names(ds, &[flag.clone()])),
        StepKind::Stack { groups, index_name, index_values, .. } => format!(
            "{} stacked into one row per position ({}), with `{}` saying which",
            groups.iter().map(|g| format!("{} into `{}`", names(ds, &g.vars), g.name.trim())).collect::<Vec<_>>().join("; "),
            index_values.iter().map(|v| v.display()).collect::<Vec<_>>().join(", "),
            index_name.trim()
        ),
        StepKind::Unstack { ids, index, levels, values, carry } => format!(
            "{} spread into one variable per value of {} ({}), one row for each {}{}",
            names(ds, values),
            names(ds, &[index.clone()]),
            levels.iter().map(|v| v.display()).collect::<Vec<_>>().join(", "),
            names(ds, ids),
            if carry.is_empty() { String::new() } else { format!(", keeping {}", names(ds, carry)) }
        ),
        StepKind::Merge { file_name, keys, columns, flag_name, allow_repeats, .. } => format!(
            "{} from {} matched on {}; rows without a match flagged in `{}`{}",
            steps::join_and(&columns.iter().map(|c| format!("`{}`", c.name.trim())).collect::<Vec<_>>()),
            file_name,
            steps::join_and(&keys.iter().map(|k| format!("{} = `{}`", names(ds, &[k.var.clone()]), k.column)).collect::<Vec<_>>()),
            flag_name.trim(),
            if *allow_repeats { "; rows with a repeated key in the file are repeated" } else { "" }
        ),
        StepKind::SplitMultiple { var, separator, prefix, options } => format!("{} split at \"{}\" into {}1 to {}{}", names(ds, &[var.clone()]), separator, prefix, prefix, options.len()),
        StepKind::FlagSpeed { name, var, below_seconds, below_median_fraction, .. } => format!(
            "`{}` marks rows where {} is {}",
            name,
            names(ds, &[var.clone()]),
            match (below_seconds, below_median_fraction) {
                (Some(s), _) => format!("under {} seconds", crate::model::fmt_num(*s)),
                (_, Some(f)) => format!("under {} of the median", crate::model::fmt_num(*f)),
                _ => "below the cutoff".into(),
            }
        ),
        StepKind::FlagStraightline { name, items, min_answered, .. } => format!("`{}` marks rows with the same answer to every answered item of {}, at least {} answered", name, names(ds, items), min_answered),
        StepKind::FlagAttention { name, var, correct, missing_fails, .. } => format!(
            "`{}` marks rows whose answer to {} is not {}{}",
            name,
            names(ds, &[var.clone()]),
            steps::join_and(&correct.iter().map(|c| c.display()).collect::<Vec<_>>()),
            if *missing_fails { ", or is missing" } else { "" }
        ),
    }
}
