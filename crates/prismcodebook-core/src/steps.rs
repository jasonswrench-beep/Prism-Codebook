//! Cleaning and scoring steps. Each step is a recorded instruction in the recipe; applying it to a dataset version
//! produces the next version. Steps refer to variables by stable ID, never by name.
//!
//! A step's settings are in [`StepKind`]. Each applied step also records the input schema it expects
//! ([`VarExpect`]), which replay checks before it runs the step again on another file.

use crate::formula::{self, sum_exact, Val};
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScoreMethod {
    Sum,
    Mean,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StandardizeMethod {
    /// (x - mean) / sd, with the sample standard deviation (n - 1).
    Z,
    /// x - mean.
    Center,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Unparsable {
    /// Stop: the step cannot be applied while any value does not read as a number.
    #[default]
    Stop,
    /// Values that do not read as numbers become system missing, with reason "not a number".
    Missing,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "match")]
pub enum RecodeFrom {
    /// Any of these values.
    Values { values: Vec<Scalar> },
    /// Numbers from `lo` to `hi`, inclusive.
    Range { lo: f64, hi: f64 },
    /// System-missing cells.
    SystemMissing,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "to")]
pub enum RecodeTo {
    Value { value: Scalar },
    SystemMissing,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecodeRule {
    pub from: RecodeFrom,
    pub to: RecodeTo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Otherwise {
    /// Values no rule matches are kept as they are.
    #[default]
    Copy,
    /// Values no rule matches become system missing.
    SystemMissing,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewVar {
    pub name: String,
    #[serde(default)]
    pub label: String,
}

/// One item of a Reverse code step that is on a scale of its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemScale {
    pub var: String,
    pub min: f64,
    pub max: f64,
}

/// The scale a Reverse code step uses for one item: its own if it has one, otherwise the step's.
pub fn item_scale(scales: &[ItemScale], var: &str, min: f64, max: f64) -> (f64, f64) {
    scales.iter().find(|s| s.var == var).map(|s| (s.min, s.max)).unwrap_or((min, max))
}

/// The items of a Reverse code step grouped by scale, in the order the items are listed.
pub fn scale_groups(vars: &[String], scales: &[ItemScale], min: f64, max: f64) -> Vec<((f64, f64), Vec<String>)> {
    let mut out: Vec<((f64, f64), Vec<String>)> = Vec::new();
    for v in vars {
        let sc = item_scale(scales, v, min, max);
        match out.iter_mut().find(|(s, _)| *s == sc) {
            Some((_, list)) => list.push(v.clone()),
            None => out.push((sc, vec![v.clone()])),
        }
    }
    out
}

/// The settings of a step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum StepKind {
    /// Replaces the missing-value declarations of each variable.
    #[serde(rename_all = "camelCase")]
    SetMissing {
        vars: Vec<String>,
        #[serde(default)]
        codes: Vec<MissingCode>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        range: Option<(f64, f64)>,
        #[serde(default)]
        blank: BlankRule,
    },
    /// Gives blank (system-missing) cells a reason, such as a question hidden by survey logic. With a rule, only in
    /// rows where the rule is true. No value changes, and a blank that already has a reason keeps it.
    #[serde(rename_all = "camelCase")]
    MarkSkipped {
        vars: Vec<String>,
        reason: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        rule: String,
    },
    #[serde(rename_all = "camelCase")]
    Rename { var: String, name: String },
    #[serde(rename_all = "camelCase")]
    Relabel { var: String, label: String },
    #[serde(rename_all = "camelCase")]
    SetValueLabels { vars: Vec<String>, labels: Vec<ValueLabel> },
    /// Replaces a variable's notes, one per line. Notes are documentation: they go to the dictionary and the codebook.
    #[serde(rename_all = "camelCase")]
    SetNote { var: String, note: String },
    #[serde(rename_all = "camelCase")]
    SetLevel { vars: Vec<String>, level: Level },
    #[serde(rename_all = "camelCase")]
    SetScale {
        vars: Vec<String>,
        scale: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<f64>,
    },
    #[serde(rename_all = "camelCase")]
    ToNumeric {
        var: String,
        #[serde(default)]
        unparsable: Unparsable,
    },
    #[serde(rename_all = "camelCase")]
    ToText { var: String },
    #[serde(rename_all = "camelCase")]
    Recode {
        var: String,
        rules: Vec<RecodeRule>,
        #[serde(default)]
        otherwise: Otherwise,
        /// Write into a new variable instead of changing this one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        into: Option<NewVar>,
        /// Value labels for the result; `None` keeps the source's labels.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        labels: Option<Vec<ValueLabel>>,
    },
    /// Reverse codes each item on the scale from `min` to `max`: a value x becomes min + max - x.
    #[serde(rename_all = "camelCase")]
    ReverseCode {
        vars: Vec<String>,
        min: f64,
        max: f64,
        /// Write each result into a new variable named with this suffix instead of changing the item.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        into_suffix: Option<String>,
        /// Items on a scale of their own, for example after a new wave changed one item's scale. Every other item
        /// uses `min` and `max`. Empty in recipes made before this existed, which read and save as they did.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        scales: Vec<ItemScale>,
    },
    #[serde(rename_all = "camelCase")]
    ScaleScore {
        name: String,
        #[serde(default)]
        label: String,
        items: Vec<String>,
        method: ScoreMethod,
        /// The fewest answered items for a score; with fewer, the score is system missing.
        min_answered: usize,
    },
    #[serde(rename_all = "camelCase")]
    Compute {
        name: String,
        #[serde(default)]
        label: String,
        /// The bound formula (names replaced by `{id}`).
        formula: String,
    },
    #[serde(rename_all = "camelCase")]
    Standardize { var: String, method: StandardizeMethod, name: String },
    /// Marks rows where the rule is true with 1 in a new flag variable, and 0 elsewhere. Never removes a row.
    #[serde(rename_all = "camelCase")]
    Flag {
        name: String,
        #[serde(default)]
        label: String,
        rule: String,
    },
    /// Removes the rows a flag variable marks with 1 from this dataset version. The source keeps every row.
    #[serde(rename_all = "camelCase")]
    ExcludeFlagged { flag: String },
    /// Splits a multiple-response text variable into 0/1 indicator variables, one per option.
    /// Wide to long: groups of repeated variables become rows, one per position, with an index variable.
    #[serde(rename_all = "camelCase")]
    Stack {
        groups: Vec<crate::reshape::StackGroup>,
        index_name: String,
        #[serde(default)]
        index_label: String,
        index_values: Vec<Scalar>,
    },
    /// Long to wide: one row per respondent, with one variable for each value variable and index value.
    #[serde(rename_all = "camelCase")]
    Unstack {
        ids: Vec<String>,
        index: String,
        levels: Vec<Scalar>,
        values: Vec<String>,
        /// Variables that hold one value per respondent and are kept; every other variable is left out.
        #[serde(default)]
        carry: Vec<String>,
    },
    /// Brings columns in from another file in the project, matching rows on keys. Every row is kept; rows without a
    /// match are flagged.
    #[serde(rename_all = "camelCase")]
    Merge {
        /// The file's ID in the project.
        file: String,
        /// The file's name, for messages and reports.
        file_name: String,
        keys: Vec<crate::reshape::MergeKey>,
        columns: Vec<crate::reshape::MergeColumn>,
        flag_name: String,
        /// Repeat rows whose key appears more than once in the file, instead of stopping.
        #[serde(default)]
        allow_repeats: bool,
    },
    #[serde(rename_all = "camelCase")]
    SplitMultiple { var: String, separator: String, prefix: String, options: Vec<String> },
    /// Quality flag: marks rows completed faster than a cutoff, given in seconds or as a fraction of the median
    /// duration of this file. Rows with no valid duration are not flagged. Never removes a row.
    #[serde(rename_all = "camelCase")]
    FlagSpeed {
        name: String,
        #[serde(default)]
        label: String,
        var: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        below_seconds: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        below_median_fraction: Option<f64>,
    },
    /// Quality flag: marks rows that gave the same answer to every answered item, when at least `min_answered`
    /// items were answered. Declared missing codes and blanks are not answers. Never removes a row.
    #[serde(rename_all = "camelCase")]
    FlagStraightline {
        name: String,
        #[serde(default)]
        label: String,
        items: Vec<String>,
        min_answered: usize,
    },
    /// Quality flag: marks rows whose answer to an attention check is not one of the correct answers. A missing
    /// answer is flagged only when `missing_fails` is set. Never removes a row.
    #[serde(rename_all = "camelCase")]
    FlagAttention {
        name: String,
        #[serde(default)]
        label: String,
        var: String,
        correct: Vec<Scalar>,
        #[serde(default)]
        missing_fails: bool,
    },
}

impl StepKind {
    pub fn type_name(&self) -> &'static str {
        match self {
            StepKind::SetMissing { .. } => "Set missing values",
            StepKind::MarkSkipped { .. } => "Mark skipped questions",
            StepKind::Rename { .. } => "Rename",
            StepKind::Relabel { .. } => "Relabel",
            StepKind::SetValueLabels { .. } => "Set value labels",
            StepKind::SetNote { .. } => "Write a note",
            StepKind::SetLevel { .. } => "Set measurement level",
            StepKind::SetScale { .. } => "Set scale membership",
            StepKind::ToNumeric { .. } => "Convert to numeric",
            StepKind::ToText { .. } => "Convert to text",
            StepKind::Recode { .. } => "Recode",
            StepKind::ReverseCode { .. } => "Reverse code",
            StepKind::ScaleScore { .. } => "Scale score",
            StepKind::Compute { .. } => "Compute",
            StepKind::Standardize { .. } => "Standardize",
            StepKind::Flag { .. } => "Flag rows",
            StepKind::ExcludeFlagged { .. } => "Exclude flagged rows",
            StepKind::SplitMultiple { .. } => "Split multiple response",
            StepKind::Stack { .. } => "Stack into rows",
            StepKind::Unstack { .. } => "Unstack into variables",
            StepKind::Merge { .. } => "Merge from a file",
            StepKind::FlagSpeed { .. } => "Flag fast completion",
            StepKind::FlagStraightline { .. } => "Flag identical answers",
            StepKind::FlagAttention { .. } => "Flag failed attention check",
        }
    }

    /// The IDs of the variables this step reads or changes.
    pub fn inputs(&self) -> Vec<String> {
        match self {
            StepKind::SetMissing { vars, .. }
            | StepKind::SetValueLabels { vars, .. }
            | StepKind::SetLevel { vars, .. }
            | StepKind::SetScale { vars, .. }
            | StepKind::ReverseCode { vars, .. } => vars.clone(),
            StepKind::Rename { var, .. }
            | StepKind::Relabel { var, .. }
            | StepKind::SetNote { var, .. }
            | StepKind::ToNumeric { var, .. }
            | StepKind::ToText { var }
            | StepKind::Recode { var, .. }
            | StepKind::Standardize { var, .. }
            | StepKind::SplitMultiple { var, .. }
            | StepKind::FlagSpeed { var, .. }
            | StepKind::FlagAttention { var, .. } => vec![var.clone()],
            StepKind::ScaleScore { items, .. } | StepKind::FlagStraightline { items, .. } => items.clone(),
            StepKind::Compute { formula, .. } => formula::references(formula),
            StepKind::Flag { rule, .. } => formula::references(rule),
            StepKind::MarkSkipped { vars, rule, .. } => {
                let mut all = vars.clone();
                all.extend(formula::references(rule).into_iter().filter(|r| !vars.contains(r)));
                all
            }
            StepKind::ExcludeFlagged { flag } => vec![flag.clone()],
            StepKind::Stack { groups, .. } => groups.iter().flat_map(|g| g.vars.clone()).collect(),
            StepKind::Unstack { ids, index, values, carry, .. } => ids.iter().chain(std::iter::once(index)).chain(values).chain(carry).cloned().collect(),
            StepKind::Merge { keys, .. } => keys.iter().map(|k| k.var.clone()).collect(),
        }
    }

    /// The same step with every variable ID it reads or changes replaced by `f(id)`, for using a step in another
    /// project. Names, labels and values are kept.
    pub fn map_ids(&self, f: &dyn Fn(&str) -> String) -> StepKind {
        let mut k = self.clone();
        let all = |v: &mut Vec<String>| v.iter_mut().for_each(|x| *x = f(x));
        match &mut k {
            StepKind::SetMissing { vars, .. }
            | StepKind::SetValueLabels { vars, .. }
            | StepKind::SetLevel { vars, .. }
            | StepKind::SetScale { vars, .. }
            | StepKind::ReverseCode { vars, .. } => all(vars),
            StepKind::Rename { var, .. }
            | StepKind::Relabel { var, .. }
            | StepKind::SetNote { var, .. }
            | StepKind::ToNumeric { var, .. }
            | StepKind::ToText { var }
            | StepKind::Recode { var, .. }
            | StepKind::Standardize { var, .. }
            | StepKind::SplitMultiple { var, .. }
            | StepKind::FlagSpeed { var, .. }
            | StepKind::FlagAttention { var, .. } => *var = f(var),
            StepKind::ScaleScore { items, .. } | StepKind::FlagStraightline { items, .. } => all(items),
            StepKind::Compute { formula: rule, .. } | StepKind::Flag { rule, .. } => *rule = formula::remap(rule, f),
            StepKind::MarkSkipped { vars, rule, .. } => {
                all(vars);
                *rule = formula::remap(rule, f);
            }
            StepKind::ExcludeFlagged { flag } => *flag = f(flag),
            StepKind::Stack { groups, .. } => groups.iter_mut().for_each(|g| all(&mut g.vars)),
            StepKind::Unstack { ids, index, values, carry, .. } => {
                all(ids);
                *index = f(index);
                all(values);
                all(carry);
            }
            StepKind::Merge { keys, .. } => keys.iter_mut().for_each(|key| key.var = f(&key.var)),
        }
        k
    }

    /// How many new variables the step creates.
    pub fn creates_count(&self) -> usize {
        match self {
            StepKind::Recode { into, .. } => into.is_some() as usize,
            StepKind::ReverseCode { vars, into_suffix, .. } => {
                if into_suffix.is_some() {
                    vars.len()
                } else {
                    0
                }
            }
            StepKind::ScaleScore { .. }
            | StepKind::Compute { .. }
            | StepKind::Standardize { .. }
            | StepKind::Flag { .. }
            | StepKind::FlagSpeed { .. }
            | StepKind::FlagStraightline { .. }
            | StepKind::FlagAttention { .. } => 1,
            StepKind::SplitMultiple { options, .. } => options.len(),
            StepKind::Stack { groups, .. } => 1 + groups.len(),
            StepKind::Unstack { levels, values, .. } => levels.len() * values.len(),
            StepKind::Merge { columns, .. } => columns.len() + 1,
            _ => 0,
        }
    }
}

/// What a step expects of one input variable. Replay compares these with the new file before running the step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VarExpect {
    pub id: String,
    pub original_name: String,
    pub name: String,
    pub var_type: VarType,
    /// The response range valid values must fall in (reverse coding).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<(f64, f64)>,
}

/// One difference between what a step expects and what the data holds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaDiff {
    pub var: String,
    pub what: String,
    pub expected: String,
    pub found: String,
}

/// Builds the expectations for a step's inputs from the dataset it is about to be applied to.
pub fn expectations(kind: &StepKind, ds: &Dataset) -> Vec<VarExpect> {
    let range = |id: &str| match kind {
        StepKind::ReverseCode { min, max, scales, .. } => Some(item_scale(scales, id, *min, *max)),
        _ => None,
    };
    kind.inputs()
        .iter()
        .filter_map(|id| ds.col(id))
        .map(|c| VarExpect {
            id: c.var.id.clone(),
            original_name: c.var.original_name.clone(),
            name: c.var.name.clone(),
            var_type: c.var.var_type,
            range: range(&c.var.id),
        })
        .collect()
}

/// Compares a step's expectations with the dataset. An empty list means the step can run.
pub fn check(expects: &[VarExpect], ds: &Dataset) -> Vec<SchemaDiff> {
    let mut out = Vec::new();
    for e in expects {
        let c = match ds.col(&e.id) {
            Some(c) => c,
            None => {
                out.push(SchemaDiff {
                    var: e.id.clone(),
                    what: "missing column".into(),
                    expected: format!("a column `{}` ({})", e.original_name, e.var_type.word()),
                    found: "no column with that name or a confirmed mapping".into(),
                });
                continue;
            }
        };
        if c.var.var_type != e.var_type {
            out.push(SchemaDiff {
                var: e.id.clone(),
                what: "type changed".into(),
                expected: e.var_type.word().into(),
                found: c.var.var_type.word().into(),
            });
            continue;
        }
        if let Some((lo, hi)) = e.range {
            let mut outside: Vec<f64> = Vec::new();
            for r in 0..ds.n_rows() {
                if let Some(v) = c.valid_num(r) {
                    if (v < lo || v > hi) && !outside.contains(&v) {
                        outside.push(v);
                    }
                }
            }
            for l in &c.var.value_labels {
                if let Some(v) = l.value.as_f64() {
                    if !c.var.missing.declares_num(v) && (v < lo || v > hi) && !outside.contains(&v) {
                        outside.push(v);
                    }
                }
            }
            if !outside.is_empty() {
                outside.sort_by(|a, b| a.partial_cmp(b).unwrap());
                let (mut fmin, mut fmax) = (lo, hi);
                for v in &outside {
                    fmin = fmin.min(*v);
                    fmax = fmax.max(*v);
                }
                out.push(SchemaDiff {
                    var: e.id.clone(),
                    what: "response scale changed".into(),
                    expected: format!("valid values from {} to {}", fmt_num(lo), fmt_num(hi)),
                    found: format!(
                        "values from {} to {} (outside the expected scale: {})",
                        fmt_num(fmin),
                        fmt_num(fmax),
                        outside.iter().take(8).map(|v| fmt_num(*v)).collect::<Vec<_>>().join(", ")
                    ),
                });
            }
        }
    }
    out
}

/// What applying a step did.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    /// One line for the cleaning report.
    pub summary: String,
    pub values_changed: usize,
    pub rows_affected: usize,
    pub rows_removed: usize,
    pub warnings: Vec<String>,
}

pub(crate) fn col_idx(ds: &Dataset, id: &str) -> Result<usize, String> {
    ds.index_of(id).ok_or_else(|| format!("variable {} is not in the data", id))
}

pub(crate) fn check_new_name(ds: &Dataset, name: &str) -> Result<(), String> {
    let n = name.trim();
    if n.is_empty() {
        return Err("a new variable needs a name".into());
    }
    if n.len() > 64 {
        return Err(format!("`{}` is longer than 64 characters", n));
    }
    if ds.name_taken(n) {
        return Err(format!("a variable named `{}` already exists", n));
    }
    Ok(())
}

pub(crate) fn push_col(ds: &mut Dataset, var: Variable, data: ColumnData) {
    ds.columns.push(Column { var, data, sys_reasons: BTreeMap::new() });
}

/// A new 0/1 flag variable with the labels every flag shares, so "Exclude flagged rows" can use it.
pub(crate) fn flag_var(id: &str, name: &str, label: &str, step: &str, history: String) -> Variable {
    let mut v = Variable::new(id, name.trim(), VarType::Numeric, Origin::Derived { step: step.into() });
    v.label = label.to_string();
    v.level = Level::Nominal;
    v.value_labels = vec![
        ValueLabel { value: Scalar::Num(0.0), label: "Not flagged".into() },
        ValueLabel { value: Scalar::Num(1.0), label: "Flagged".into() },
    ];
    event(&mut v, step, history);
    v
}

fn plural(n: usize) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

pub(crate) fn event(var: &mut Variable, step: &str, text: String) {
    var.history.push(VarEvent { step: step.to_string(), text });
}

fn list_names(ds: &Dataset, ids: &[String]) -> String {
    let names: Vec<String> = ids.iter().map(|id| ds.col(id).map(|c| c.var.name.clone()).unwrap_or_else(|| id.clone())).collect();
    join_and(&names)
}

pub fn join_and(xs: &[String]) -> String {
    match xs.len() {
        0 => String::new(),
        1 => xs[0].clone(),
        2 => format!("{} and {}", xs[0], xs[1]),
        _ => format!("{}, and {}", xs[..xs.len() - 1].join(", "), xs[xs.len() - 1]),
    }
}

/// Describes a variable's missing declarations in plain language ("99 (Prefer not to answer)").
pub fn describe_missing(m: &MissingDecl) -> String {
    let mut parts: Vec<String> = m
        .codes
        .iter()
        .map(|c| match &c.meaning {
            Some(s) if !s.is_empty() => format!("{} ({})", c.value.display(), s),
            _ => c.value.display(),
        })
        .collect();
    if let Some((lo, hi)) = m.range {
        parts.push(format!("any value from {} to {}", fmt_num(lo), fmt_num(hi)));
    }
    join_and(&parts)
}

fn scalar_for(var: &Variable, s: &Scalar) -> Result<Scalar, String> {
    match var.var_type {
        VarType::Numeric => s
            .as_f64()
            .map(Scalar::Num)
            .ok_or_else(|| format!("`{}` is numeric, and `{}` is not a number", var.name, s.display())),
        _ => Ok(Scalar::Text(s.display())),
    }
}

/// Applies one step to the dataset. `step` is the step's ID; `creates` are the IDs for the variables it makes.
pub fn apply(kind: &StepKind, step: &str, creates: &[String], ds: &mut Dataset) -> Result<Outcome, String> {
    if creates.len() != kind.creates_count() {
        return Err(format!("the step should create {} variables, and {} IDs were given", kind.creates_count(), creates.len()));
    }
    let mut out = Outcome::default();
    match kind {
        StepKind::SetMissing { vars, codes, range, blank } => {
            // One row can hold a declared code in several variables, so rows and values are counted apart.
            let mut rows = vec![false; ds.n_rows()];
            let mut declared = 0usize;
            for id in vars {
                let i = col_idx(ds, id)?;
                let var = ds.columns[i].var.clone();
                let mut cs = Vec::new();
                for c in codes {
                    cs.push(MissingCode { value: scalar_for(&var, &c.value)?, meaning: c.meaning.clone() });
                }
                if range.is_some() && var.var_type != VarType::Numeric {
                    return Err(format!("a missing range needs a numeric variable, and `{}` is {}", var.name, var.var_type.word()));
                }
                if *blank == BlankRule::Valid && var.var_type == VarType::Numeric {
                    return Err(format!("`{}` is numeric, so a blank cannot be a valid answer", var.name));
                }
                let decl = MissingDecl { codes: cs, range: *range, blank: *blank };
                let col = &mut ds.columns[i];
                // A text column whose blanks become valid holds them as empty text; back to system missing otherwise.
                if let ColumnData::Text(v) = &mut col.data {
                    for (r, cell) in v.iter_mut().enumerate() {
                        match (*blank, cell.as_deref()) {
                            (BlankRule::Valid, None) if !col.sys_reasons.contains_key(&r) => {
                                *cell = Some(String::new());
                                out.values_changed += 1;
                                rows[r] = true;
                            }
                            (BlankRule::SystemMissing, Some("")) => {
                                *cell = None;
                                out.values_changed += 1;
                                rows[r] = true;
                            }
                            _ => {}
                        }
                    }
                }
                for (r, hit) in rows.iter_mut().enumerate() {
                    let is_declared = match col.data.get(r) {
                        CellRef::Num(v) => decl.declares_num(v),
                        CellRef::Text(t) => decl.declares_text(t),
                        CellRef::Sys => false,
                    };
                    if is_declared {
                        declared += 1;
                        *hit = true;
                    }
                }
                let text = if decl.codes.is_empty() && decl.range.is_none() {
                    "No values are declared missing.".to_string()
                } else {
                    let what = describe_missing(&decl);
                    let n = decl.codes.len() + decl.range.is_some() as usize;
                    format!(
                        "{} {} declared {} missing response code{}. {} kept in the data and left out of calculations.",
                        what,
                        if n == 1 { "is" } else { "are" },
                        if n == 1 { "a" } else { "as" },
                        if n == 1 { "" } else { "s" },
                        if n == 1 { "It is" } else { "They are" }
                    )
                };
                let blank_text = match decl.blank {
                    BlankRule::SystemMissing => " Blank cells are system missing.",
                    BlankRule::Valid => " A blank cell is a valid, empty answer.",
                };
                col.var.missing = decl;
                event(&mut col.var, step, format!("{}{}", text, blank_text));
            }
            out.rows_affected = rows.iter().filter(|x| **x).count();
            out.summary = format!(
                "Declared missing values for {}: {}. {} now count{} as declared missing.",
                list_names(ds, vars),
                if codes.is_empty() && range.is_none() { "none".to_string() } else { describe_missing(&MissingDecl { codes: codes.clone(), range: *range, blank: *blank }) },
                if declared == 1 { "1 value".to_string() } else { format!("{} values", declared) },
                if declared == 1 { "s" } else { "" }
            );
        }
        StepKind::MarkSkipped { vars, reason, rule } => {
            let reason = reason.trim();
            if reason.is_empty() {
                return Err("the skipped questions need a reason".into());
            }
            if vars.is_empty() {
                return Err("choose at least one variable".into());
            }
            let idx: Vec<usize> = vars.iter().map(|id| col_idx(ds, id)).collect::<Result<_, _>>()?;
            let n = ds.n_rows();
            // Whether each row should have been skipped; `None` when a missing value leaves the rule undecided.
            let skipped: Vec<Option<bool>> = if rule.trim().is_empty() {
                vec![Some(true); n]
            } else {
                let e = formula::compile(rule, ds)?;
                (0..n)
                    .map(|r| match formula::eval(&e, ds, r) {
                        Val::Miss => None,
                        Val::Num(x) => Some(x != 0.0),
                        Val::Text(s) => Some(!s.is_empty()),
                    })
                    .collect()
            };
            let shown = formula::display(rule.trim(), ds);
            let place = if rule.trim().is_empty() { String::new() } else { format!(" in rows where {}", shown) };
            let mut rows = vec![false; n];
            let (mut marked, mut kept, mut undecided) = (0usize, 0usize, 0usize);
            let mut answered: Vec<String> = Vec::new();
            for i in idx {
                let col = &mut ds.columns[i];
                let (mut here, mut full) = (0usize, 0usize);
                for r in 0..n {
                    let blank = matches!(col.data.get(r), CellRef::Sys);
                    match (skipped[r], blank) {
                        (Some(true), true) if col.sys_reasons.contains_key(&r) => kept += 1,
                        (Some(true), true) => {
                            col.sys_reasons.insert(r, reason.to_string());
                            rows[r] = true;
                            here += 1;
                        }
                        (Some(true), false) => full += 1,
                        (None, true) => undecided += 1,
                        _ => {}
                    }
                }
                marked += here;
                if full > 0 {
                    answered.push(format!("{} ({} row{})", col.var.name, full, plural(full)));
                }
                event(&mut col.var, step, format!("{} blank{}{} marked as skipped, with the reason \"{}\". {} still system missing and left out of calculations.", here, plural(here), place, reason, if here == 1 { "It is" } else { "They are" }));
            }
            out.rows_affected = rows.iter().filter(|x| **x).count();
            out.summary = format!("Marked {} blank{} of {}{} as skipped, with the reason \"{}\". No value changed.", marked, plural(marked), list_names(ds, vars), place, reason);
            if !answered.is_empty() && !rule.trim().is_empty() {
                out.warnings.push(format!("Some rows where {} have an answer anyway: {}. The answers were kept; check the rule, the variables chosen or the survey's logic.", shown, answered.join(", ")));
            }
            if undecided > 0 {
                out.warnings.push(format!("The rule could not be decided for {} blank{} because a value it needs was missing; {} not marked.", undecided, plural(undecided), if undecided == 1 { "it was" } else { "they were" }));
            }
            if kept > 0 {
                out.warnings.push(format!("{} blank{} already had a reason and kept it.", kept, plural(kept)));
            }
        }
        StepKind::Rename { var, name } => {
            let i = col_idx(ds, var)?;
            let old = ds.columns[i].var.name.clone();
            if !old.eq_ignore_ascii_case(name.trim()) {
                check_new_name(ds, name)?;
            }
            let col = &mut ds.columns[i];
            col.var.name = name.trim().to_string();
            event(&mut col.var, step, format!("Renamed from `{}` to `{}`.", old, name.trim()));
            out.summary = format!("Renamed `{}` to `{}`.", old, name.trim());
        }
        StepKind::Relabel { var, label } => {
            let i = col_idx(ds, var)?;
            let col = &mut ds.columns[i];
            col.var.label = label.clone();
            event(&mut col.var, step, format!("Label set to \"{}\".", label));
            out.summary = format!("Relabeled `{}`.", col.var.name);
        }
        StepKind::SetNote { var, note } => {
            let i = col_idx(ds, var)?;
            let col = &mut ds.columns[i];
            col.var.notes = note.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
            out.summary = format!("{} `{}`.", if col.var.notes.is_empty() { "Removed the note on" } else { "Wrote a note on" }, col.var.name);
        }
        StepKind::SetValueLabels { vars, labels } => {
            for id in vars {
                let i = col_idx(ds, id)?;
                let var = &ds.columns[i].var;
                let mut ls = Vec::new();
                for l in labels {
                    ls.push(ValueLabel { value: scalar_for(var, &l.value)?, label: l.label.clone() });
                }
                let col = &mut ds.columns[i];
                col.var.value_labels = ls;
                let desc: Vec<String> = labels.iter().map(|l| format!("{} = {}", l.value.display(), l.label)).collect();
                event(&mut col.var, step, format!("Value labels set: {}.", desc.join("; ")));
            }
            out.summary = format!("Set value labels for {}.", list_names(ds, vars));
        }
        StepKind::SetLevel { vars, level } => {
            for id in vars {
                let i = col_idx(ds, id)?;
                let col = &mut ds.columns[i];
                col.var.level = *level;
                event(&mut col.var, step, format!("Measurement level set to {}.", level.word()));
            }
            out.summary = format!("Set the measurement level of {} to {}.", list_names(ds, vars), level.word());
        }
        StepKind::SetScale { vars, scale, min, max } => {
            for id in vars {
                let i = col_idx(ds, id)?;
                let col = &mut ds.columns[i];
                if !col.var.scale.scales.contains(scale) {
                    col.var.scale.scales.push(scale.clone());
                }
                if min.is_some() {
                    col.var.scale.min = *min;
                }
                if max.is_some() {
                    col.var.scale.max = *max;
                }
                let range = match (min, max) {
                    (Some(a), Some(b)) => format!(" Its response scale runs from {} to {}.", fmt_num(*a), fmt_num(*b)),
                    _ => String::new(),
                };
                event(&mut col.var, step, format!("Item of the scale \"{}\".{}", scale, range));
            }
            out.summary = format!("Marked {} as items of the scale \"{}\".", list_names(ds, vars), scale);
        }
        StepKind::ToNumeric { var, unparsable } => {
            let i = col_idx(ds, var)?;
            let col = &mut ds.columns[i];
            let vals = match &col.data {
                ColumnData::Num(_) => return Err(format!("`{}` is already numeric", col.var.name)),
                ColumnData::Text(v) => v.clone(),
            };
            let mut nums = Vec::with_capacity(vals.len());
            let mut bad: Vec<String> = Vec::new();
            let mut nbad = 0;
            for (r, v) in vals.iter().enumerate() {
                match v {
                    None => nums.push(f64::NAN),
                    Some(s) if s.trim().is_empty() => nums.push(f64::NAN),
                    Some(s) => match s.trim().parse::<f64>() {
                        Ok(x) if x.is_finite() => nums.push(x),
                        _ => {
                            nbad += 1;
                            if bad.len() < 8 && !bad.contains(s) {
                                bad.push(s.clone());
                            }
                            nums.push(f64::NAN);
                            col.sys_reasons.insert(r, "not a number".into());
                        }
                    },
                }
            }
            if nbad > 0 && *unparsable == Unparsable::Stop {
                return Err(format!(
                    "{} value{} in `{}` do not read as numbers ({}); choose to make them system missing, or recode them first",
                    nbad,
                    if nbad == 1 { "" } else { "s" },
                    col.var.name,
                    bad.join(", ")
                ));
            }
            col.data = ColumnData::Num(nums);
            col.var.var_type = VarType::Numeric;
            let mut codes = Vec::new();
            for c in &col.var.missing.codes {
                if let Some(x) = c.value.as_f64() {
                    codes.push(MissingCode { value: Scalar::Num(x), meaning: c.meaning.clone() });
                }
            }
            col.var.missing.codes = codes;
            col.var.missing.blank = BlankRule::SystemMissing;
            let labels: Vec<ValueLabel> = col
                .var
                .value_labels
                .iter()
                .filter_map(|l| l.value.as_f64().map(|x| ValueLabel { value: Scalar::Num(x), label: l.label.clone() }))
                .collect();
            col.var.value_labels = labels;
            let extra = if nbad > 0 { format!(" {} value{} that did not read as numbers became system missing.", nbad, if nbad == 1 { "" } else { "s" }) } else { String::new() };
            event(&mut col.var, step, format!("Converted from text to numeric.{}", extra));
            out.values_changed = nbad;
            out.summary = format!("Converted `{}` to numeric.{}", col.var.name, extra);
            if nbad > 0 {
                out.warnings.push(format!("{} value{} became system missing: {}", nbad, if nbad == 1 { "" } else { "s" }, bad.join(", ")));
            }
        }
        StepKind::ToText { var } => {
            let i = col_idx(ds, var)?;
            let col = &mut ds.columns[i];
            let nums = match &col.data {
                ColumnData::Num(v) => v.clone(),
                ColumnData::Text(_) => return Err(format!("`{}` is already text", col.var.name)),
            };
            col.data = ColumnData::Text(nums.iter().map(|x| if x.is_nan() { None } else { Some(fmt_num(*x)) }).collect());
            col.var.var_type = VarType::Text;
            col.var.level = Level::Nominal;
            for c in &mut col.var.missing.codes {
                c.value = Scalar::Text(c.value.display());
            }
            if col.var.missing.range.take().is_some() {
                out.warnings.push("The missing range was dropped: text has no ranges.".into());
            }
            for l in &mut col.var.value_labels {
                l.value = Scalar::Text(l.value.display());
            }
            event(&mut col.var, step, "Converted from numeric to text.".into());
            out.summary = format!("Converted `{}` to text.", col.var.name);
        }
        StepKind::Recode { var, rules, otherwise, into, labels } => {
            let i = col_idx(ds, var)?;
            let src = ds.columns[i].clone();
            let numeric = src.var.var_type == VarType::Numeric;
            // The result type: numeric when the source is numeric and every target is a number.
            for r in rules {
                if let RecodeTo::Value { value } = &r.to {
                    if numeric && value.as_f64().is_none() {
                        return Err(format!("`{}` is numeric, and `{}` is not a number; recode into a text variable after converting it", src.var.name, value.display()));
                    }
                }
                if let RecodeFrom::Range { .. } = r.from {
                    if !numeric {
                        return Err(format!("a range needs a numeric variable, and `{}` is {}", src.var.name, src.var.var_type.word()));
                    }
                }
            }
            let n = ds.n_rows();
            let mut changed = 0usize;
            let mut new_num: Vec<f64> = Vec::new();
            let mut new_txt: Vec<Option<String>> = Vec::new();
            for r in 0..n {
                let cell = src.data.get(r);
                let mut hit: Option<&RecodeTo> = None;
                for rule in rules {
                    let m = match (&rule.from, cell) {
                        (RecodeFrom::SystemMissing, CellRef::Sys) => true,
                        (RecodeFrom::SystemMissing, _) => false,
                        (_, CellRef::Sys) => false,
                        (RecodeFrom::Values { values }, c) => values.iter().any(|v| v.matches(&c)),
                        (RecodeFrom::Range { lo, hi }, CellRef::Num(x)) => x >= *lo && x <= *hi,
                        (RecodeFrom::Range { .. }, _) => false,
                    };
                    if m {
                        hit = Some(&rule.to);
                        break;
                    }
                }
                let res: CellOwned = match hit {
                    Some(RecodeTo::SystemMissing) => CellOwned::Sys,
                    Some(RecodeTo::Value { value }) => {
                        if numeric {
                            CellOwned::Num(value.as_f64().unwrap())
                        } else {
                            CellOwned::Text(value.display())
                        }
                    }
                    None => match otherwise {
                        Otherwise::Copy => CellOwned::from(cell),
                        Otherwise::SystemMissing => CellOwned::Sys,
                    },
                };
                if CellOwned::from(cell) != res {
                    changed += 1;
                }
                match res {
                    CellOwned::Sys => {
                        new_num.push(f64::NAN);
                        new_txt.push(None);
                    }
                    CellOwned::Num(x) => {
                        new_num.push(x);
                        new_txt.push(None);
                    }
                    CellOwned::Text(t) => {
                        new_num.push(f64::NAN);
                        new_txt.push(Some(t));
                    }
                }
            }
            let data = if numeric { ColumnData::Num(new_num) } else { ColumnData::Text(new_txt) };
            // A blank that stays blank keeps its reason; one that became a value has none.
            let sys_reasons: BTreeMap<usize, String> = src.sys_reasons.iter().filter(|(r, _)| matches!(data.get(**r), CellRef::Sys)).map(|(r, x)| (*r, x.clone())).collect();
            let desc = describe_rules(rules, *otherwise);
            match into {
                Some(nv) => {
                    check_new_name(ds, &nv.name)?;
                    let mut v = Variable::new(&creates[0], nv.name.trim(), src.var.var_type, Origin::Derived { step: step.into() });
                    v.label = if nv.label.is_empty() { src.var.label.clone() } else { nv.label.clone() };
                    v.level = src.var.level;
                    v.missing = src.var.missing.clone();
                    v.value_labels = labels.clone().unwrap_or_else(|| src.var.value_labels.clone());
                    event(&mut v, step, format!("Recoded from `{}`: {}", src.var.name, desc));
                    ds.columns.push(Column { var: v, data, sys_reasons });
                    out.summary = format!("Recoded `{}` into new variable `{}`: {} {} value{} differ from the source.", src.var.name, nv.name.trim(), desc, changed, if changed == 1 { "" } else { "s" });
                }
                None => {
                    let col = &mut ds.columns[i];
                    col.data = data;
                    col.sys_reasons = sys_reasons;
                    if let Some(ls) = labels {
                        col.var.value_labels = ls.clone();
                    }
                    event(&mut col.var, step, format!("Recoded: {}", desc));
                    out.summary = format!("Recoded `{}`: {} {} value{} changed.", src.var.name, desc, changed, if changed == 1 { "" } else { "s" });
                }
            }
            out.values_changed = changed;
            out.rows_affected = changed;
        }
        StepKind::ReverseCode { vars, min, max, into_suffix, scales } => {
            if !(min < max) {
                return Err(format!("the scale minimum ({}) must be below the maximum ({})", fmt_num(*min), fmt_num(*max)));
            }
            for s in scales {
                if !vars.contains(&s.var) {
                    return Err(format!("variable {} has a scale of its own but is not one of the step's items", s.var));
                }
                if !(s.min < s.max) {
                    return Err(format!("the scale minimum ({}) must be below the maximum ({})", fmt_num(s.min), fmt_num(s.max)));
                }
            }
            let (step_min, step_max) = (*min, *max);
            let mut total = 0usize;
            let mut rows = vec![false; ds.n_rows()];
            for (k, id) in vars.iter().enumerate() {
                let (min, max) = item_scale(scales, id, step_min, step_max);
                let (min, max) = (&min, &max);
                let i = col_idx(ds, id)?;
                let src = ds.columns[i].clone();
                if src.var.var_type != VarType::Numeric {
                    return Err(format!("`{}` is {}, and only numeric items can be reverse coded", src.var.name, src.var.var_type.word()));
                }
                // Every valid value must lie on the declared scale.
                let mut outside: Vec<f64> = Vec::new();
                for r in 0..ds.n_rows() {
                    if let Some(v) = src.valid_num(r) {
                        if (v < *min || v > *max) && !outside.contains(&v) {
                            outside.push(v);
                        }
                    }
                }
                if !outside.is_empty() {
                    outside.sort_by(|a, b| a.partial_cmp(b).unwrap());
                    return Err(format!(
                        "`{}` has valid values outside the {} to {} scale ({}); declare them missing or recode them first",
                        src.var.name,
                        fmt_num(*min),
                        fmt_num(*max),
                        outside.iter().take(8).map(|v| fmt_num(*v)).collect::<Vec<_>>().join(", ")
                    ));
                }
                let mut nums = match &src.data {
                    ColumnData::Num(v) => v.clone(),
                    _ => unreachable!(),
                };
                let mut changed = 0;
                for (r, x) in nums.iter_mut().enumerate() {
                    if src.valid_num(r).is_some() {
                        let y = min + max - *x;
                        if y != *x {
                            changed += 1;
                            rows[r] = true;
                        }
                        *x = y;
                    }
                }
                total += changed;
                let mapping = reverse_mapping(*min, *max);
                let missing = describe_missing(&src.var.missing);
                let miss_text = if missing.is_empty() {
                    "Blanks were left as they were.".to_string()
                } else {
                    format!("Missing values ({} and blanks) were left as they were.", missing)
                };
                let text = format!("Reverse coded on the {} to {} scale: {}. {}", fmt_num(*min), fmt_num(*max), mapping, miss_text);
                // Value labels move with their values.
                let flip = |ls: &[ValueLabel]| -> Vec<ValueLabel> {
                    let mut out: Vec<ValueLabel> = ls
                        .iter()
                        .map(|l| match l.value.as_f64() {
                            Some(v) if v >= *min && v <= *max && !src.var.missing.declares_num(v) => {
                                ValueLabel { value: Scalar::Num(min + max - v), label: l.label.clone() }
                            }
                            _ => l.clone(),
                        })
                        .collect();
                    out.sort_by(|a, b| a.value.as_f64().unwrap_or(f64::MAX).partial_cmp(&b.value.as_f64().unwrap_or(f64::MAX)).unwrap());
                    out
                };
                match into_suffix {
                    Some(sfx) => {
                        let name = format!("{}{}", src.var.name, sfx);
                        check_new_name(ds, &name)?;
                        let mut v = src.var.clone();
                        v.id = creates[k].clone();
                        v.original_name = name.clone();
                        v.name = name;
                        v.origin = Origin::Derived { step: step.into() };
                        v.history.clear();
                        v.value_labels = flip(&src.var.value_labels);
                        v.scale.reversed = true;
                        v.scale.min = Some(*min);
                        v.scale.max = Some(*max);
                        event(&mut v, step, format!("Copy of `{}`, {}", src.var.name, lower_first(&text)));
                        ds.columns.push(Column { var: v, data: ColumnData::Num(nums), sys_reasons: src.sys_reasons.clone() });
                    }
                    None => {
                        let col = &mut ds.columns[i];
                        col.data = ColumnData::Num(nums);
                        col.var.value_labels = flip(&src.var.value_labels);
                        col.var.scale.reversed = true;
                        col.var.scale.min = Some(*min);
                        col.var.scale.max = Some(*max);
                        event(&mut col.var, step, text);
                    }
                }
            }
            out.values_changed = total;
            out.rows_affected = rows.iter().filter(|x| **x).count();
            let on: Vec<String> = scale_groups(vars, scales, step_min, step_max)
                .iter()
                .map(|((lo, hi), items)| format!("{} on the {} to {} scale ({})", list_names(ds, items), fmt_num(*lo), fmt_num(*hi), reverse_mapping(*lo, *hi)))
                .collect();
            out.summary = format!(
                "Reverse coded {}. {} value{} changed; missing values were left as they were.",
                on.join("; "),
                total,
                if total == 1 { "" } else { "s" }
            );
        }
        StepKind::ScaleScore { name, label, items, method, min_answered } => {
            check_new_name(ds, name)?;
            if items.is_empty() {
                return Err("a scale score needs at least one item".into());
            }
            if *min_answered == 0 || *min_answered > items.len() {
                return Err(format!("the minimum number of answered items must be from 1 to {}", items.len()));
            }
            let idx: Vec<usize> = items.iter().map(|id| col_idx(ds, id)).collect::<Result<_, _>>()?;
            for &i in &idx {
                if ds.columns[i].var.var_type != VarType::Numeric {
                    return Err(format!("`{}` is {}, and a scale score needs numeric items", ds.columns[i].var.name, ds.columns[i].var.var_type.word()));
                }
            }
            let n = ds.n_rows();
            let mut res = Vec::with_capacity(n);
            let mut too_few = 0;
            for r in 0..n {
                let xs: Vec<f64> = idx.iter().filter_map(|&i| ds.columns[i].valid_num(r)).collect();
                if xs.len() < *min_answered {
                    res.push(f64::NAN);
                    too_few += 1;
                } else {
                    let s = sum_exact(&xs);
                    res.push(match method {
                        ScoreMethod::Sum => s,
                        ScoreMethod::Mean => s / xs.len() as f64,
                    });
                }
            }
            let names = list_names(ds, items);
            let mut codes: Vec<String> = Vec::new();
            for &i in &idx {
                let d = describe_missing(&ds.columns[i].var.missing);
                if !d.is_empty() && !codes.contains(&d) {
                    codes.push(d);
                }
            }
            let excluded = if codes.is_empty() {
                "Blanks do not count as answers.".to_string()
            } else {
                format!("Declared missing codes ({}) and blanks do not count as answers.", join_and(&codes))
            };
            let how = match method {
                ScoreMethod::Sum => "Sum",
                ScoreMethod::Mean => "Mean",
            };
            let text = format!(
                "{} of {}, computed when at least {} of the {} items {} a valid answer. {} With fewer answers the score is system missing.",
                how,
                names,
                min_answered,
                items.len(),
                if *min_answered == 1 { "has" } else { "have" },
                excluded
            );
            let mut v = Variable::new(&creates[0], name.trim(), VarType::Numeric, Origin::Derived { step: step.into() });
            v.label = label.clone();
            v.level = Level::Scale;
            v.scale.scales = vec![name.trim().to_string()];
            event(&mut v, step, text.clone());
            let mut sys_reasons = BTreeMap::new();
            for (r, x) in res.iter().enumerate() {
                if x.is_nan() {
                    sys_reasons.insert(r, "too few answered items".to_string());
                }
            }
            ds.columns.push(Column { var: v, data: ColumnData::Num(res), sys_reasons });
            for &i in &idx {
                let col = &mut ds.columns[i];
                if !col.var.scale.scales.iter().any(|s| s == name.trim()) {
                    col.var.scale.scales.push(name.trim().to_string());
                }
            }
            out.rows_affected = n - too_few;
            out.summary = format!("Computed `{}`: {} {} row{} had too few answered items and got no score.", name.trim(), text, too_few, if too_few == 1 { "" } else { "s" });
        }
        StepKind::Compute { name, label, formula: f } => {
            check_new_name(ds, name)?;
            let e = formula::compile(f, ds)?;
            let n = ds.n_rows();
            let vals: Vec<Val> = (0..n).map(|r| formula::eval(&e, ds, r)).collect();
            let any_text = vals.iter().any(|v| matches!(v, Val::Text(_)));
            let any_num = vals.iter().any(|v| matches!(v, Val::Num(_)));
            if any_text && any_num {
                return Err("the formula gives numbers for some rows and text for others".into());
            }
            let nmiss = vals.iter().filter(|v| **v == Val::Miss).count();
            let shown = formula::display(f, ds);
            let (vt, data) = if any_text {
                (VarType::Text, ColumnData::Text(vals.into_iter().map(|v| if let Val::Text(t) = v { Some(t) } else { None }).collect()))
            } else {
                (VarType::Numeric, ColumnData::Num(vals.into_iter().map(|v| if let Val::Num(x) = v { x } else { f64::NAN }).collect()))
            };
            let mut v = Variable::new(&creates[0], name.trim(), vt, Origin::Derived { step: step.into() });
            v.label = label.clone();
            event(&mut v, step, format!("Computed as {}. Rows where an input is missing (either kind) get system missing.", shown));
            push_col(ds, v, data);
            out.rows_affected = n - nmiss;
            out.summary = format!("Computed `{}` = {}. {} row{} got system missing.", name.trim(), shown, nmiss, if nmiss == 1 { "" } else { "s" });
        }
        StepKind::Standardize { var, method, name } => {
            check_new_name(ds, name)?;
            let i = col_idx(ds, var)?;
            let src = &ds.columns[i];
            if src.var.var_type != VarType::Numeric {
                return Err(format!("`{}` is {}, and only numeric variables can be standardized", src.var.name, src.var.var_type.word()));
            }
            let xs: Vec<f64> = (0..ds.n_rows()).filter_map(|r| src.valid_num(r)).collect();
            if xs.len() < 2 {
                return Err(format!("`{}` has fewer than two valid values", src.var.name));
            }
            let mean = sum_exact(&xs) / xs.len() as f64;
            let dev: Vec<f64> = xs.iter().map(|x| (x - mean) * (x - mean)).collect();
            let sd = (sum_exact(&dev) / (xs.len() as f64 - 1.0)).sqrt();
            if *method == StandardizeMethod::Z && sd == 0.0 {
                return Err(format!("`{}` has no variation, so it cannot be standardized", src.var.name));
            }
            let res: Vec<f64> = (0..ds.n_rows())
                .map(|r| match src.valid_num(r) {
                    Some(x) => match method {
                        StandardizeMethod::Z => (x - mean) / sd,
                        StandardizeMethod::Center => x - mean,
                    },
                    None => f64::NAN,
                })
                .collect();
            let text = match method {
                StandardizeMethod::Z => format!("Standardized `{}`: (value - {}) / {} (mean and sample standard deviation of its {} valid values).", src.var.name, fmt_num(mean), fmt_num(sd), xs.len()),
                StandardizeMethod::Center => format!("Centered `{}`: value - {} (the mean of its {} valid values).", src.var.name, fmt_num(mean), xs.len()),
            };
            let mut v = Variable::new(&creates[0], name.trim(), VarType::Numeric, Origin::Derived { step: step.into() });
            v.label = src.var.label.clone();
            event(&mut v, step, format!("{} Missing values stay missing.", text));
            push_col(ds, v, ColumnData::Num(res));
            out.rows_affected = xs.len();
            out.summary = text;
        }
        StepKind::Flag { name, label, rule } => {
            check_new_name(ds, name)?;
            let e = formula::compile(rule, ds)?;
            let n = ds.n_rows();
            let mut flags = Vec::with_capacity(n);
            let mut unknown = 0;
            for r in 0..n {
                let v = formula::eval(&e, ds, r);
                let t = match &v {
                    Val::Miss => {
                        unknown += 1;
                        false
                    }
                    Val::Num(x) => *x != 0.0,
                    Val::Text(s) => !s.is_empty(),
                };
                flags.push(if t { 1.0 } else { 0.0 });
            }
            let nflag = flags.iter().filter(|x| **x == 1.0).count();
            let shown = formula::display(rule, ds);
            let mut v = Variable::new(&creates[0], name.trim(), VarType::Numeric, Origin::Derived { step: step.into() });
            v.label = label.clone();
            v.level = Level::Nominal;
            v.value_labels = vec![
                ValueLabel { value: Scalar::Num(0.0), label: "Not flagged".into() },
                ValueLabel { value: Scalar::Num(1.0), label: "Flagged".into() },
            ];
            event(&mut v, step, format!("1 marks rows where {} is true; 0 marks the rest, including rows where the rule could not be decided because a value was missing. No row was removed.", shown));
            push_col(ds, v, ColumnData::Num(flags));
            out.rows_affected = nflag;
            out.summary = format!("Flagged {} row{} where {}. No row was removed.", nflag, if nflag == 1 { "" } else { "s" }, shown);
            if unknown > 0 {
                out.warnings.push(format!("The rule could not be decided for {} row{} because a value was missing; they are not flagged.", unknown, if unknown == 1 { "" } else { "s" }));
            }
        }
        StepKind::FlagSpeed { name, label, var, below_seconds, below_median_fraction } => {
            check_new_name(ds, name)?;
            let i = col_idx(ds, var)?;
            let col = &ds.columns[i];
            if col.var.var_type != VarType::Numeric {
                return Err(format!("`{}` is not numeric, so it cannot be a duration", col.var.name));
            }
            let vname = col.var.name.clone();
            let n = ds.n_rows();
            let durations: Vec<Option<f64>> = (0..n).map(|r| col.valid_num(r)).collect();
            let (cutoff, how) = match (below_seconds, below_median_fraction) {
                (Some(sec), None) => {
                    if !(sec.is_finite() && *sec > 0.0) {
                        return Err("the cutoff in seconds must be a positive number".into());
                    }
                    (*sec, format!("under {} seconds", fmt_num(*sec)))
                }
                (None, Some(frac)) => {
                    if !(frac.is_finite() && *frac > 0.0 && *frac < 1.0) {
                        return Err("the fraction of the median must be between 0 and 1".into());
                    }
                    let mut xs: Vec<f64> = durations.iter().flatten().copied().collect();
                    if xs.is_empty() {
                        return Err(format!("`{}` has no valid durations, so there is no median", vname));
                    }
                    xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
                    let median = crate::profile::quantile(&xs, 0.5);
                    let cut = median * frac;
                    (cut, format!("under {} of the median duration (the median of this file is {}, so the cutoff is {})", fmt_num(*frac), fmt_short(median), fmt_short(cut)))
                }
                _ => return Err("give the cutoff either in seconds or as a fraction of the median, not both".into()),
            };
            let flags: Vec<f64> = durations.iter().map(|d| if matches!(d, Some(x) if *x < cutoff) { 1.0 } else { 0.0 }).collect();
            let nflag = flags.iter().filter(|x| **x == 1.0).count();
            let nmiss = durations.iter().filter(|d| d.is_none()).count();
            let text = format!("1 marks rows where `{}` is {}; 0 marks the rest, including rows with no valid duration. No row was removed.", vname, how);
            push_col(ds, flag_var(&creates[0], name, label, step, text), ColumnData::Num(flags));
            out.rows_affected = nflag;
            out.summary = format!("Flagged {} row{} where `{}` is {}. No row was removed.", nflag, plural(nflag), vname, how);
            if nmiss > 0 {
                out.warnings.push(format!("{} row{} had no valid duration and {} not flagged.", nmiss, plural(nmiss), if nmiss == 1 { "is" } else { "are" }));
            }
        }
        StepKind::FlagStraightline { name, label, items, min_answered } => {
            check_new_name(ds, name)?;
            if items.len() < 2 {
                return Err("choose at least two items".into());
            }
            if *min_answered < 2 || *min_answered > items.len() {
                return Err(format!("the fewest answered items must be from 2 to {}", items.len()));
            }
            let mut cols = Vec::with_capacity(items.len());
            for id in items {
                let c = &ds.columns[col_idx(ds, id)?];
                if c.var.var_type != VarType::Numeric {
                    return Err(format!("`{}` is not numeric", c.var.name));
                }
                cols.push(c);
            }
            let n = ds.n_rows();
            let mut flags = Vec::with_capacity(n);
            let mut too_few = 0;
            for r in 0..n {
                let answers: Vec<f64> = cols.iter().filter_map(|c| c.valid_num(r)).collect();
                if answers.len() < *min_answered {
                    too_few += 1;
                    flags.push(0.0);
                } else {
                    flags.push(if answers.iter().all(|x| *x == answers[0]) { 1.0 } else { 0.0 });
                }
            }
            let nflag = flags.iter().filter(|x| **x == 1.0).count();
            let list = list_names(ds, items);
            let text = format!(
                "1 marks rows that gave the same answer to every answered item of {}, with at least {} of the {} items answered; 0 marks the rest. Declared missing codes and blanks are not answers. No row was removed.",
                list,
                min_answered,
                items.len()
            );
            push_col(ds, flag_var(&creates[0], name, label, step, text), ColumnData::Num(flags));
            out.rows_affected = nflag;
            out.summary = format!("Flagged {} row{} that gave the same answer to every answered item of {}. No row was removed.", nflag, plural(nflag), list);
            if too_few > 0 {
                out.warnings.push(format!("{} row{} answered fewer than {} items and {} not flagged.", too_few, plural(too_few), min_answered, if too_few == 1 { "is" } else { "are" }));
            }
        }
        StepKind::FlagAttention { name, label, var, correct, missing_fails } => {
            check_new_name(ds, name)?;
            if correct.is_empty() {
                return Err("give at least one correct answer".into());
            }
            let col = &ds.columns[col_idx(ds, var)?];
            let vname = col.var.name.clone();
            let n = ds.n_rows();
            let mut flags = Vec::with_capacity(n);
            let (mut wrong, mut missing) = (0, 0);
            for r in 0..n {
                let f = if col.kind(r) == CellKind::Valid {
                    let cell = col.data.get(r);
                    let ok = correct.iter().any(|c| c.matches(&cell));
                    if !ok {
                        wrong += 1;
                    }
                    !ok
                } else {
                    missing += 1;
                    *missing_fails
                };
                flags.push(if f { 1.0 } else { 0.0 });
            }
            let nflag = flags.iter().filter(|x| **x == 1.0).count();
            let answers = join_and(&correct.iter().map(|c| c.display()).collect::<Vec<_>>());
            let miss_text = if *missing_fails { "A missing answer counts as a failed check." } else { "A missing answer is not flagged." };
            let text = format!("1 marks rows whose answer to `{}` is not {}; 0 marks the rest. {} No row was removed.", vname, answers, miss_text);
            push_col(ds, flag_var(&creates[0], name, label, step, text), ColumnData::Num(flags));
            out.rows_affected = nflag;
            out.summary = format!(
                "Flagged {} row{} that failed the attention check `{}` (correct: {}). {} gave another answer; {} {} no answer{}. No row was removed.",
                nflag,
                plural(nflag),
                vname,
                answers,
                wrong,
                missing,
                "gave",
                if *missing_fails { ", which counts as failing" } else { ", which is not flagged" }
            );
        }
        StepKind::ExcludeFlagged { flag } => {
            let i = col_idx(ds, flag)?;
            let col = &ds.columns[i];
            if col.var.var_type != VarType::Numeric {
                return Err(format!("`{}` is not a flag variable", col.var.name));
            }
            let keep: Vec<bool> = (0..ds.n_rows()).map(|r| col.valid_num(r) != Some(1.0)).collect();
            let removed = keep.iter().filter(|k| !**k).count();
            let fname = col.var.name.clone();
            ds.keep_rows(&keep);
            out.rows_removed = removed;
            out.summary = format!(
                "Excluded {} row{} flagged by `{}` from this dataset. The source file keeps every row.",
                removed,
                if removed == 1 { "" } else { "s" },
                fname
            );
        }
        StepKind::Stack { groups, index_name, index_label, index_values } => {
            out = crate::reshape::stack(groups, index_name, index_label, index_values, step, creates, ds)?;
        }
        StepKind::Unstack { ids, index, levels, values, carry } => {
            out = crate::reshape::unstack(ids, index, levels, values, carry, step, creates, ds)?;
        }
        StepKind::Merge { file, file_name, keys, columns, flag_name, allow_repeats } => {
            out = crate::reshape::merge(file, file_name, keys, columns, flag_name, *allow_repeats, step, creates, ds)?;
        }
        StepKind::SplitMultiple { var, separator, prefix, options } => {
            let i = col_idx(ds, var)?;
            let src = ds.columns[i].clone();
            if options.is_empty() {
                return Err("list the options to split into".into());
            }
            if separator.is_empty() {
                return Err("the separator cannot be empty".into());
            }
            let names: Vec<String> = (1..=options.len()).map(|k| format!("{}{}", prefix, k)).collect();
            for nm in &names {
                check_new_name(ds, nm)?;
            }
            let n = ds.n_rows();
            let mut cols: Vec<Vec<f64>> = vec![Vec::with_capacity(n); options.len()];
            let mut unknown: Vec<String> = Vec::new();
            for r in 0..n {
                let parts: Option<Vec<String>> = match (src.data.get(r), src.kind(r)) {
                    (_, CellKind::DeclaredMissing) | (CellRef::Sys, _) => None,
                    (CellRef::Text(t), _) => Some(t.split(separator.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()),
                    (CellRef::Num(x), _) => Some(vec![fmt_num(x)]),
                };
                for (k, opt) in options.iter().enumerate() {
                    cols[k].push(match &parts {
                        None => f64::NAN,
                        Some(ps) => {
                            if ps.iter().any(|p| p == opt) {
                                1.0
                            } else {
                                0.0
                            }
                        }
                    });
                }
                if let Some(ps) = parts {
                    for p in ps {
                        if !options.contains(&p) && !unknown.contains(&p) {
                            unknown.push(p);
                        }
                    }
                }
            }
            for (k, opt) in options.iter().enumerate() {
                let mut v = Variable::new(&creates[k], &names[k], VarType::Numeric, Origin::Derived { step: step.into() });
                v.label = if src.var.label.is_empty() { opt.clone() } else { format!("{}: {}", src.var.label, opt) };
                v.level = Level::Nominal;
                v.value_labels = vec![
                    ValueLabel { value: Scalar::Num(0.0), label: "Not selected".into() },
                    ValueLabel { value: Scalar::Num(1.0), label: "Selected".into() },
                ];
                event(&mut v, step, format!("1 when `{}` includes \"{}\", 0 when it does not, system missing when `{}` is missing.", src.var.name, opt, src.var.name));
                push_col(ds, v, ColumnData::Num(std::mem::take(&mut cols[k])));
            }
            out.summary = format!("Split `{}` at \"{}\" into {} indicator variables ({}).", src.var.name, separator, options.len(), join_and(&names));
            if !unknown.is_empty() {
                out.warnings.push(format!("Answers not among the options were ignored: {}", unknown.iter().take(10).cloned().collect::<Vec<_>>().join(", ")));
            }
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, PartialEq)]
enum CellOwned {
    Sys,
    Num(f64),
    Text(String),
}

impl From<CellRef<'_>> for CellOwned {
    fn from(c: CellRef<'_>) -> Self {
        match c {
            CellRef::Sys => CellOwned::Sys,
            CellRef::Num(x) => CellOwned::Num(x),
            CellRef::Text(t) => CellOwned::Text(t.to_string()),
        }
    }
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// "1 became 5, 2 became 4, 3 stayed 3, 4 became 2, 5 became 1" for whole-number scales; a formula otherwise.
pub fn reverse_mapping(min: f64, max: f64) -> String {
    if min.fract() == 0.0 && max.fract() == 0.0 && max - min <= 20.0 {
        let mut parts = Vec::new();
        let mut v = min;
        while v <= max {
            let to = min + max - v;
            parts.push(if to == v { format!("{} stayed {}", fmt_num(v), fmt_num(to)) } else { format!("{} became {}", fmt_num(v), fmt_num(to)) });
            v += 1.0;
        }
        parts.join(", ")
    } else {
        format!("each value x became {} - x", fmt_num(min + max))
    }
}

pub(crate) fn describe_rules(rules: &[RecodeRule], otherwise: Otherwise) -> String {
    let mut parts: Vec<String> = rules
        .iter()
        .map(|r| {
            let from = match &r.from {
                RecodeFrom::Values { values } => values.iter().map(|v| v.display()).collect::<Vec<_>>().join(", "),
                RecodeFrom::Range { lo, hi } => format!("{} to {}", fmt_num(*lo), fmt_num(*hi)),
                RecodeFrom::SystemMissing => "system missing".into(),
            };
            let to = match &r.to {
                RecodeTo::Value { value } => value.display(),
                RecodeTo::SystemMissing => "system missing".into(),
            };
            if from == to {
                format!("{} stayed {}", from, to)
            } else {
                format!("{} became {}", from, to)
            }
        })
        .collect();
    parts.push(match otherwise {
        Otherwise::Copy => "other values were kept".into(),
        Otherwise::SystemMissing => "other values became system missing".into(),
    });
    format!("{}.", parts.join("; "))
}
