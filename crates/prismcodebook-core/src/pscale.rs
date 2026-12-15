//! The Prism Survey link: reads a scale definition saved by Prism Survey (a `.pscale` file) and turns it into ordinary
//! recipe steps for the columns that hold its items. The steps are value labels, scale membership, reverse coding and
//! scale scores, so they show in the recipe, replay on the next wave and export to R like any other step.
//!
//! Only the fields the codebook needs are read; the rest of the file is ignored. The format is described in Prism
//! Survey's `docs/PSCALE-FORMAT.md`.

use crate::model::*;
use crate::steps::{NewVar, Otherwise, RecodeFrom, RecodeRule, RecodeTo, ScoreMethod, StepKind};
use serde::{Deserialize, Serialize};

/// The newest `.pscale` version this build reads.
pub const PSCALE_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScaleFile {
    pub pscale_version: u32,
    #[serde(default)]
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub short_name: Option<String>,
    /// What the items' columns are called, before the item number: `tb_` gives `tb_1`, `tb_2`.
    #[serde(default)]
    pub variable_stem: Option<String>,
    pub response: Response,
    pub items: Vec<Item>,
    #[serde(default)]
    pub recode: Option<Recode>,
    #[serde(default)]
    pub subscales: Vec<Subscale>,
    #[serde(default)]
    pub scoring: Option<Scoring>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    pub points: u32,
    #[serde(default)]
    pub labels: Vec<Option<String>>,
    pub values: Vec<i64>,
}

impl Response {
    pub fn lowest(&self) -> f64 {
        self.values.iter().copied().min().unwrap_or(1) as f64
    }
    pub fn highest(&self) -> f64 {
        self.values.iter().copied().max().unwrap_or(self.points as i64) as f64
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub number: u32,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub left: Option<String>,
    #[serde(default)]
    pub right: Option<String>,
    #[serde(default)]
    pub reverse: Reverse,
}

impl Item {
    /// The wording shown for the item: its text, or the two ends of a semantic differential.
    pub fn wording(&self) -> String {
        if !self.text.trim().is_empty() {
            return self.text.trim().to_string();
        }
        match (&self.left, &self.right) {
            (Some(l), Some(r)) => format!("{} / {}", l.trim(), r.trim()),
            _ => String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum ReverseState {
    #[default]
    NotReversed,
    Suggested,
    Confirmed,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Reverse {
    #[serde(default)]
    pub state: ReverseState,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum RecodeKind {
    Reflect,
    Table { pairs: Vec<(i64, i64)> },
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recode {
    pub rule: RecodeKind,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Selector {
    List { numbers: Vec<u32> },
    Odd,
    Even,
    Block { first: u32, last: u32 },
}

impl Selector {
    /// The item numbers selected from a scale whose highest item number is `count`, in order, without repeats.
    pub fn resolve(&self, count: u32) -> Vec<u32> {
        let mut out: Vec<u32> = match self {
            Selector::List { numbers } => numbers.clone(),
            Selector::Odd => (1..=count).filter(|n| n % 2 == 1).collect(),
            Selector::Even => (1..=count).filter(|n| n % 2 == 0).collect(),
            Selector::Block { first, last } => (*first..=*last).collect(),
        };
        let mut seen = std::collections::HashSet::new();
        out.retain(|n| seen.insert(*n));
        out
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Subscale {
    pub name: String,
    pub items: Selector,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Method {
    #[default]
    Sum,
    Mean,
}

impl Method {
    fn score(self) -> ScoreMethod {
        match self {
            Method::Sum => ScoreMethod::Sum,
            Method::Mean => ScoreMethod::Mean,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum TotalFrom {
    #[default]
    Items,
    Subscales,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Scoring {
    #[serde(default)]
    pub subscale_method: Method,
    #[serde(default)]
    pub total_method: Method,
    #[serde(default)]
    pub total_from: TotalFrom,
    #[serde(default = "yes")]
    pub has_total: bool,
    #[serde(default)]
    pub total_name: Option<String>,
    /// How many of the scale's items must be answered for a total; a subscale asks for the same share of its items.
    #[serde(default)]
    pub min_answered: Option<u32>,
}

fn yes() -> bool {
    true
}

impl Default for Scoring {
    fn default() -> Self {
        Scoring { subscale_method: Method::Sum, total_method: Method::Sum, total_from: TotalFrom::Items, has_total: true, total_name: None, min_answered: None }
    }
}

impl ScaleFile {
    /// The share of a score's items that must be answered, from 0 to 1: what the scale says, or every item.
    pub fn share_answered(&self) -> f64 {
        match self.scoring.as_ref().and_then(|s| s.min_answered) {
            Some(n) if n >= 1 && !self.items.is_empty() => (n as f64 / self.items.len() as f64).min(1.0),
            _ => 1.0,
        }
    }

    /// The stem the scale names for its columns, in the form [`split_name`] gives.
    fn stem(&self) -> Option<String> {
        self.variable_stem.as_deref().map(|s| s.trim().trim_end_matches(['_', '.', '-']).to_lowercase()).filter(|s| !s.is_empty())
    }
}

/// Reads a `.pscale` file's text. A newer version is refused whole, never half read.
pub fn parse(text: &str) -> Result<ScaleFile, String> {
    let v: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("the file is not a scale definition ({})", e))?;
    let version = v.get("pscaleVersion").and_then(|x| x.as_u64()).ok_or("the file has no pscaleVersion, so it is not a Prism Survey scale")?;
    if version > PSCALE_VERSION as u64 {
        return Err(format!("the scale was saved by a newer Prism Survey (format version {}); this version of Prism Codebook reads version {} and older", version, PSCALE_VERSION));
    }
    let s: ScaleFile = serde_json::from_value(v).map_err(|e| format!("the scale definition could not be read ({})", e))?;
    if s.items.is_empty() {
        return Err("the scale has no items".into());
    }
    if s.response.values.is_empty() {
        return Err("the scale has no response values".into());
    }
    Ok(s)
}

// ---- Matching items to columns ------------------------------------------------------------------------------------

/// How an item was matched to a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MatchedBy {
    /// The column's label is the item's wording.
    Label,
    /// The column's name is a common stem followed by the item number.
    Name,
    /// Chosen by the person.
    Chosen,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemMatch {
    pub number: u32,
    pub wording: String,
    pub reverse: ReverseState,
    /// The variable ID of the column, when one was found.
    pub var: Option<String>,
    pub matched_by: Option<MatchedBy>,
}

fn norm(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase().trim_end_matches(['.', '?', ':']).to_string()
}

/// The stem and number of a name that ends in digits, with any `_`, `.` or `-` before them dropped: `ses_7` gives
/// (`ses`, 7).
fn split_name(name: &str) -> Option<(String, u32)> {
    let digits = name.len() - name.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    if digits == 0 || digits == name.len() {
        return None;
    }
    let (stem, num) = name.split_at(name.len() - digits);
    let n: u32 = num.parse().ok()?;
    let stem = stem.trim_end_matches(['_', '.', '-']);
    if stem.is_empty() {
        return None;
    }
    Some((stem.to_lowercase(), n))
}

/// Stems under which every item number of the scale has exactly one numeric source column, best first: the stem the
/// scale itself names (offered as soon as one column has it), a stem that matches its short name, then shorter stems.
pub fn stems(scale: &ScaleFile, ds: &Dataset) -> Vec<String> {
    let numbers: Vec<u32> = scale.items.iter().map(|i| i.number).collect();
    let mut by_stem: std::collections::BTreeMap<String, Vec<u32>> = Default::default();
    for c in &ds.columns {
        if c.var.var_type != VarType::Numeric {
            continue;
        }
        if let Some((stem, n)) = split_name(&c.var.name) {
            by_stem.entry(stem).or_default().push(n);
        }
    }
    let own = scale.stem();
    let mut out: Vec<String> = by_stem
        .into_iter()
        .filter(|(s, ns)| (Some(s) == own.as_ref() && numbers.iter().any(|n| ns.contains(n))) || numbers.iter().all(|n| ns.iter().filter(|m| *m == n).count() == 1))
        .map(|(s, _)| s)
        .collect();
    let short = scale.short_name.as_deref().map(|s| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>()).unwrap_or_default();
    out.sort_by_key(|s| (Some(s) != own.as_ref(), !(short.len() > 1 && s.chars().filter(|c| c.is_alphanumeric()).collect::<String>() == short), s.len(), s.clone()));
    out
}

/// Suggests a column for each item: the column whose label is the item's wording, otherwise the column named with
/// `stem` (or the best stem) and the item number. Only numeric columns are suggested.
pub fn suggest(scale: &ScaleFile, ds: &Dataset, stem: Option<&str>) -> Vec<ItemMatch> {
    let stem = stem.map(|s| s.to_lowercase()).or_else(|| stems(scale, ds).into_iter().next());
    let mut used: Vec<String> = Vec::new();
    scale
        .items
        .iter()
        .map(|it| {
            let wording = it.wording();
            let w = norm(&wording);
            let by_label = if w.is_empty() {
                None
            } else {
                let hits: Vec<&Column> = ds.columns.iter().filter(|c| c.var.var_type == VarType::Numeric && norm(&c.var.label) == w).collect();
                if hits.len() == 1 && !used.contains(&hits[0].var.id) {
                    Some(hits[0].var.id.clone())
                } else {
                    None
                }
            };
            let (var, by) = match by_label {
                Some(id) => (Some(id), Some(MatchedBy::Label)),
                None => {
                    let found = stem.as_ref().and_then(|st| {
                        ds.columns
                            .iter()
                            .find(|c| c.var.var_type == VarType::Numeric && split_name(&c.var.name).is_some_and(|(s, n)| &s == st && n == it.number) && !used.contains(&c.var.id))
                            .map(|c| c.var.id.clone())
                    });
                    let by = found.as_ref().map(|_| MatchedBy::Name);
                    (found, by)
                }
            };
            if let Some(id) = &var {
                used.push(id.clone());
            }
            ItemMatch { number: it.number, wording, reverse: it.reverse.state, var, matched_by: by }
        })
        .collect()
}

// ---- The steps ----------------------------------------------------------------------------------------------------

/// How reversed items are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum ReverseInto {
    /// A new variable beside each item, named with the suffix; the item keeps the answers as given.
    #[default]
    NewVariables,
    /// The item itself is changed.
    InPlace,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    #[serde(default)]
    pub reverse_into: ReverseInto,
    #[serde(default = "default_suffix")]
    pub suffix: String,
    /// Also reverse items Prism Survey only suggested reversing (not confirmed there).
    #[serde(default)]
    pub include_suggested: bool,
    #[serde(default = "yes")]
    pub scores: bool,
    /// The share of a score's items that must be answered for a score, from 0 to 1. 1 means every item; left out, the
    /// scale's own rule is used.
    #[serde(default)]
    pub min_answered: Option<f64>,
    /// Names chosen for the scores, by subscale name; the total is under the key "total".
    #[serde(default)]
    pub score_names: std::collections::BTreeMap<String, String>,
}

fn default_suffix() -> String {
    "_r".into()
}

impl Default for Options {
    fn default() -> Self {
        Options { reverse_into: ReverseInto::NewVariables, suffix: default_suffix(), include_suggested: false, scores: true, min_answered: None, score_names: Default::default() }
    }
}

/// A step to add, with its variables given by **name**: the names are turned into IDs just before the step is
/// applied, because reversed copies and subscale scores only get their IDs when the step that makes them runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Planned {
    pub kind: StepKind,
    /// What the step will do, in plain language.
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub steps: Vec<Planned>,
    /// Things the person should know before applying, such as reversals that were only suggested.
    pub notes: Vec<String>,
}

/// A variable name made from free text: lower case letters, digits and underscores, starting with a letter.
pub fn name_from(text: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            if gap && !out.is_empty() {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
            gap = false;
        } else {
            gap = true;
        }
    }
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert_str(0, "s_");
    }
    out.truncate(48);
    out
}

fn fmt(x: f64) -> String {
    fmt_num(x)
}

fn names_list(ns: &[String]) -> String {
    ns.iter().map(|n| format!("`{}`", n)).collect::<Vec<_>>().join(", ")
}

/// The steps that bring the scale into the data, given which variable (by ID) holds each item number.
pub fn plan(scale: &ScaleFile, ds: &Dataset, mapping: &[(u32, String)], opts: &Options) -> Result<Plan, String> {
    let mut notes = Vec::new();
    let name_of = |id: &str| -> Result<String, String> { ds.col(id).map(|c| c.var.name.clone()).ok_or_else(|| format!("variable {} is not in the data", id)) };
    // Item number to column name, for the items that were matched.
    let mut item_name: std::collections::BTreeMap<u32, String> = Default::default();
    for (n, id) in mapping {
        if !scale.items.iter().any(|i| i.number == *n) {
            return Err(format!("the scale has no item {}", n));
        }
        let c = ds.col(id).ok_or_else(|| format!("variable {} is not in the data", id))?;
        if c.var.var_type != VarType::Numeric {
            return Err(format!("`{}` holds text; convert it to numbers before linking it to item {}", c.var.name, n));
        }
        let name = name_of(id)?;
        if item_name.values().any(|x| x == &name) {
            return Err(format!("`{}` is chosen for more than one item", name));
        }
        item_name.insert(*n, name);
    }
    if item_name.is_empty() {
        return Err("no column is linked to an item of the scale".into());
    }
    let unmatched: Vec<String> = scale.items.iter().filter(|i| !item_name.contains_key(&i.number)).map(|i| i.number.to_string()).collect();
    if !unmatched.is_empty() {
        notes.push(format!("No column is linked to item{} {}, so {} left out of the labels and scores.", if unmatched.len() == 1 { "" } else { "s" }, unmatched.join(", "), if unmatched.len() == 1 { "it is" } else { "they are" }));
    }
    let r = &scale.response;
    let (lo, hi) = (r.lowest(), r.highest());
    let items: Vec<String> = item_name.values().cloned().collect();
    let mut steps = Vec::new();

    // 1. Item wording as the label of each item that has none yet (Jason, 2026-12-10: when unlabelled).
    let mut item_number: std::collections::BTreeMap<&str, u32> = Default::default();
    for (n, name) in &item_name {
        item_number.insert(name.as_str(), *n);
        let wording = scale.items.iter().find(|i| i.number == *n).map(|i| i.wording()).unwrap_or_default();
        let unlabelled = ds.by_name(name).map(|c| c.var.label.trim().is_empty()).unwrap_or(false);
        if unlabelled && !wording.is_empty() {
            steps.push(Planned { text: format!("Label `{}` \"{}\".", name, wording), kind: StepKind::Relabel { var: name.clone(), label: wording } });
        }
    }

    // 2. Value labels from the response points. An item with its own two ends (a semantic differential) takes them
    // as the labels of the lowest and highest points (Jason, 2026-12-10).
    let labels: Vec<ValueLabel> = r
        .values
        .iter()
        .zip(r.labels.iter().chain(std::iter::repeat(&None)))
        .filter_map(|(v, l)| l.as_ref().filter(|l| !l.trim().is_empty()).map(|l| ValueLabel { value: Scalar::Num(*v as f64), label: l.trim().to_string() }))
        .collect();
    let ends = |name: &str| -> Option<(String, String)> {
        let it = scale.items.iter().find(|i| Some(&i.number) == item_number.get(name))?;
        match (it.left.as_deref().map(str::trim), it.right.as_deref().map(str::trim)) {
            (Some(l), Some(r)) if !l.is_empty() && !r.is_empty() => Some((l.to_string(), r.to_string())),
            _ => None,
        }
    };
    let shared: Vec<String> = items.iter().filter(|n| ends(n).is_none()).cloned().collect();
    if !labels.is_empty() && !shared.is_empty() {
        steps.push(Planned {
            text: format!("Label the {} response points of {}.", labels.len(), names_list(&shared)),
            kind: StepKind::SetValueLabels { vars: shared.clone(), labels: labels.clone() },
        });
    }
    for name in &items {
        if let Some((left, right)) = ends(name) {
            let mut own: Vec<ValueLabel> = labels.iter().filter(|l| l.value != Scalar::Num(lo) && l.value != Scalar::Num(hi)).cloned().collect();
            own.insert(0, ValueLabel { value: Scalar::Num(lo), label: left.clone() });
            own.push(ValueLabel { value: Scalar::Num(hi), label: right.clone() });
            own.sort_by(|a, b| match (&a.value, &b.value) {
                (Scalar::Num(x), Scalar::Num(y)) => x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal),
                _ => std::cmp::Ordering::Equal,
            });
            steps.push(Planned {
                text: format!("Label the ends of `{}`: {} = {}, {} = {}.", name, fmt(lo), left, fmt(hi), right),
                kind: StepKind::SetValueLabels { vars: vec![name.clone()], labels: own },
            });
        }
    }

    // 3. Scale membership, for the scale and each subscale.
    steps.push(Planned {
        text: format!("Mark {} as items of \"{}\", on a {} to {} response scale.", names_list(&items), scale.title, fmt(lo), fmt(hi)),
        kind: StepKind::SetScale { vars: items.clone(), scale: scale.title.clone(), min: Some(lo), max: Some(hi) },
    });
    let count = scale.items.iter().map(|i| i.number).max().unwrap_or(0);
    let sub_items: Vec<(String, Vec<u32>)> = scale.subscales.iter().map(|s| (s.name.clone(), s.items.resolve(count))).collect();
    for (name, nums) in &sub_items {
        let vars: Vec<String> = nums.iter().filter_map(|n| item_name.get(n).cloned()).collect();
        if vars.is_empty() {
            continue;
        }
        steps.push(Planned {
            text: format!("Mark {} as items of the subscale \"{}\".", names_list(&vars), name),
            kind: StepKind::SetScale { vars, scale: format!("{}: {}", scale.title, name), min: None, max: None },
        });
    }

    // 4. Reverse coding.
    let suggested: Vec<u32> = scale.items.iter().filter(|i| i.reverse.state == ReverseState::Suggested).map(|i| i.number).collect();
    if !suggested.is_empty() && !opts.include_suggested {
        notes.push(format!(
            "Prism Survey suggests reversing item{} {}, but the suggestion was not confirmed there, so {} not reversed here.",
            if suggested.len() == 1 { "" } else { "s" },
            suggested.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(", "),
            if suggested.len() == 1 { "it is" } else { "they are" }
        ));
    }
    let reversed: Vec<u32> = scale
        .items
        .iter()
        .filter(|i| i.reverse.state == ReverseState::Confirmed || (opts.include_suggested && i.reverse.state == ReverseState::Suggested))
        .map(|i| i.number)
        .filter(|n| item_name.contains_key(n))
        .collect();
    let into = |name: &str| -> String {
        match opts.reverse_into {
            ReverseInto::NewVariables => format!("{}{}", name, opts.suffix),
            ReverseInto::InPlace => name.to_string(),
        }
    };
    // The name each item is scored under: its reversed copy when it is reversed into a new variable.
    let scored: std::collections::BTreeMap<u32, String> = item_name.iter().map(|(n, name)| (*n, if reversed.contains(n) { into(name) } else { name.clone() })).collect();
    if !reversed.is_empty() {
        if opts.reverse_into == ReverseInto::NewVariables && opts.suffix.trim().is_empty() {
            return Err("a suffix is needed to name the reversed copies".into());
        }
        let vars: Vec<String> = reversed.iter().map(|n| item_name[n].clone()).collect();
        let rule = scale.recode.as_ref().map(|r| r.rule.clone()).unwrap_or(RecodeKind::Reflect);
        match rule {
            RecodeKind::Reflect => steps.push(Planned {
                text: format!(
                    "Reverse code {} on the {} to {} scale{}.",
                    names_list(&vars),
                    fmt(lo),
                    fmt(hi),
                    match opts.reverse_into {
                        ReverseInto::NewVariables => format!(", into new variables named with `{}`", opts.suffix),
                        ReverseInto::InPlace => String::new(),
                    }
                ),
                kind: StepKind::ReverseCode {
                    vars,
                    min: lo,
                    max: hi,
                    into_suffix: match opts.reverse_into {
                        ReverseInto::NewVariables => Some(opts.suffix.clone()),
                        ReverseInto::InPlace => None,
                    },
                    scales: Vec::new(),
                },
            }),
            RecodeKind::Table { pairs } => {
                // The label that went with each answer goes with the value it becomes.
                let result_labels: Vec<ValueLabel> = pairs
                    .iter()
                    .filter_map(|(from, to)| labels.iter().find(|l| l.value == Scalar::Num(*from as f64)).map(|l| ValueLabel { value: Scalar::Num(*to as f64), label: l.label.clone() }))
                    .collect();
                let rules: Vec<RecodeRule> = pairs.iter().map(|(from, to)| RecodeRule { from: RecodeFrom::Values { values: vec![Scalar::Num(*from as f64)] }, to: RecodeTo::Value { value: Scalar::Num(*to as f64) } }).collect();
                let table = pairs.iter().map(|(a, b)| if a == b { format!("{} stays {}", a, b) } else { format!("{} becomes {}", a, b) }).collect::<Vec<_>>().join(", ");
                for v in vars {
                    let target = into(&v);
                    steps.push(Planned {
                        text: format!("Recode `{}` with the scale's own table ({}){}.", v, table, if target != v { format!(" into `{}`", target) } else { String::new() }),
                        kind: StepKind::Recode {
                            var: v.clone(),
                            rules: rules.clone(),
                            otherwise: Otherwise::Copy,
                            into: if target != v { Some(NewVar { name: target, label: String::new() }) } else { None },
                            labels: if result_labels.is_empty() { None } else { Some(result_labels.clone()) },
                        },
                    });
                }
            }
        }
    }

    // 5. Scores.
    if opts.scores {
        let share = opts.min_answered.unwrap_or_else(|| scale.share_answered());
        if !(share > 0.0 && share <= 1.0) {
            return Err("the share of items that must be answered is between 0 and 1".into());
        }
        let need = |n: usize| -> usize { ((share * n as f64) - 1e-9).ceil().max(1.0) as usize };
        let scoring = scale.scoring.clone().unwrap_or_default();
        let mut sub_scores: Vec<String> = Vec::new();
        for (name, nums) in &sub_items {
            let vars: Vec<String> = nums.iter().filter_map(|n| scored.get(n).cloned()).collect();
            if vars.is_empty() {
                continue;
            }
            if vars.len() < nums.len() {
                notes.push(format!("The score for \"{}\" uses {} of its {} items, because the others are not linked to a column.", name, vars.len(), nums.len()));
            }
            let score = opts.score_names.get(name).cloned().unwrap_or_else(|| name_from(name));
            let k = need(vars.len());
            steps.push(Planned {
                text: format!("Score \"{}\" as the {} of {} into `{}`, when at least {} of {} are answered.", name, method_word(scoring.subscale_method), names_list(&vars), score, k, vars.len()),
                kind: StepKind::ScaleScore { name: score.clone(), label: format!("{}: {}", scale.title, name), items: vars, method: scoring.subscale_method.score(), min_answered: k },
            });
            sub_scores.push(score);
        }
        if scoring.has_total || sub_items.is_empty() {
            let from_subs = scoring.total_from == TotalFrom::Subscales && !sub_scores.is_empty();
            let vars: Vec<String> = if from_subs { sub_scores.clone() } else { scored.values().cloned().collect() };
            let default_name = scoring
                .total_name
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or(scale.short_name.as_deref().filter(|s| !s.trim().is_empty()))
                .map(|s| format!("{}_total", name_from(s)))
                .unwrap_or_else(|| format!("{}_total", name_from(&scale.title)));
            let score = opts.score_names.get("total").cloned().unwrap_or(default_name);
            let k = need(vars.len());
            let label = scoring.total_name.clone().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| format!("{}: total", scale.title));
            steps.push(Planned {
                text: format!(
                    "Score the total as the {} of {} into `{}`, when at least {} of {} {} answered.",
                    method_word(scoring.total_method),
                    names_list(&vars),
                    score,
                    k,
                    vars.len(),
                    if from_subs { "subscale scores are" } else { "items are" }
                ),
                kind: StepKind::ScaleScore { name: score, label, items: vars, method: scoring.total_method.score(), min_answered: k },
            });
        }
    }
    Ok(Plan { steps, notes })
}

fn method_word(m: Method) -> &'static str {
    match m {
        Method::Sum => "sum",
        Method::Mean => "mean",
    }
}

/// Turns the variable names in a planned step into the IDs they have in `ds` now.
pub fn bind_names(kind: &StepKind, ds: &Dataset) -> Result<StepKind, String> {
    let id = |name: &str| -> Result<String, String> {
        ds.columns.iter().find(|c| c.var.name == name).map(|c| c.var.id.clone()).ok_or_else(|| format!("there is no variable named `{}`", name))
    };
    let ids = |names: &[String]| -> Result<Vec<String>, String> { names.iter().map(|n| id(n)).collect() };
    let mut k = kind.clone();
    match &mut k {
        StepKind::SetValueLabels { vars, .. } | StepKind::SetScale { vars, .. } | StepKind::ReverseCode { vars, .. } => *vars = ids(vars)?,
        StepKind::Recode { var, .. } | StepKind::Relabel { var, .. } => *var = id(var)?,
        StepKind::ScaleScore { items, .. } => *items = ids(items)?,
        _ => {}
    }
    Ok(k)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCALE: &str = r#"{
      "pscaleVersion": 1, "id": "s1", "title": "Garden Care Scale", "shortName": "GCS",
      "format": "likertBoxGrid",
      "response": { "points": 5, "anchorSet": "agreement", "labelMode": "every",
        "labels": ["Strongly disagree", "Disagree", "Neither", "Agree", "Strongly agree"], "values": [1,2,3,4,5] },
      "instructions": { "text": "Rate each statement.", "origin": "house" },
      "items": [
        { "number": 1, "text": "I water the plants on time." },
        { "number": 2, "text": "I forget to weed.", "reverse": { "state": "confirmed" } },
        { "number": 3, "text": "I enjoy pruning." },
        { "number": 4, "text": "Gardening bores me.", "reverse": { "state": "suggested" } }
      ],
      "recode": { "rule": { "kind": "reflect" } },
      "subscales": [ { "name": "Routine", "items": { "kind": "list", "numbers": [1, 2] } },
                     { "name": "Enjoyment", "items": { "kind": "block", "first": 3, "last": 4 } } ],
      "scoring": { "subscaleMethod": "mean", "totalMethod": "mean", "totalFrom": "items", "hasTotal": true },
      "licence": { "status": "localOnly" }, "provenance": [], "history": []
    }"#;

    fn ds() -> Dataset {
        let mut cols = Vec::new();
        for (k, name) in ["id", "gcs_1", "gcs_2", "gcs_3", "gcs_4", "age"].iter().enumerate() {
            let var = Variable::new(&format!("v{}", k + 1), name, VarType::Numeric, Origin::Source);
            cols.push(Column { var, data: ColumnData::Num(vec![1.0, 2.0, 5.0]), sys_reasons: Default::default() });
        }
        Dataset { columns: cols, rows: vec![1, 2, 3], ..Default::default() }
    }

    #[test]
    fn newer_versions_are_refused() {
        let e = parse(&SCALE.replace("\"pscaleVersion\": 1", "\"pscaleVersion\": 2")).unwrap_err();
        assert!(e.contains("newer"), "{}", e);
        assert!(parse("{}").is_err());
    }

    #[test]
    fn items_are_matched_by_stem_and_by_label() {
        let s = parse(SCALE).unwrap();
        let mut d = ds();
        assert_eq!(stems(&s, &d), vec!["gcs".to_string()]);
        let m = suggest(&s, &d, None);
        assert_eq!(m.iter().map(|x| x.var.clone().unwrap()).collect::<Vec<_>>(), vec!["v2", "v3", "v4", "v5"]);
        // A label equal to the wording wins over the name.
        d.columns[5].var.label = "I enjoy  pruning".into();
        let m = suggest(&s, &d, None);
        assert_eq!(m[2].var.as_deref(), Some("v6"));
        assert_eq!(m[2].matched_by, Some(MatchedBy::Label));
    }

    #[test]
    fn the_scale_can_name_its_columns_and_the_answers_a_score_needs() {
        let d = ds();
        let mut v: serde_json::Value = serde_json::from_str(SCALE).unwrap();
        v["variableStem"] = "GCS_".into();
        v["scoring"]["minAnswered"] = 2.into();
        let s = parse(&v.to_string()).unwrap();
        assert_eq!(stems(&s, &d)[0], "gcs");
        assert_eq!(s.share_answered(), 2.0 / s.items.len() as f64);
        let mapping: Vec<(u32, String)> = suggest(&s, &d, None).into_iter().filter_map(|m| m.var.map(|v| (m.number, v))).collect();
        let needed = |o: &Options| plan(&s, &d, &mapping, o).unwrap().steps.iter().filter_map(|x| match &x.kind { StepKind::ScaleScore { items, min_answered, .. } => Some((items.len(), *min_answered)), _ => None }).collect::<Vec<_>>();
        for (n, k) in needed(&Options::default()) {
            assert_eq!(k, (n * 2).div_ceil(s.items.len()));
        }
        // The person's own choice wins.
        assert!(needed(&Options { min_answered: Some(1.0), ..Options::default() }).iter().all(|(n, k)| n == k));
        // A stem no column has changes nothing.
        v["variableStem"] = "zz_".into();
        assert_eq!(stems(&parse(&v.to_string()).unwrap(), &d), stems(&parse(SCALE).unwrap(), &d));
    }

    #[test]
    fn the_plan_labels_marks_reverses_and_scores() {
        let s = parse(SCALE).unwrap();
        let d = ds();
        let mapping: Vec<(u32, String)> = suggest(&s, &d, None).into_iter().map(|m| (m.number, m.var.unwrap())).collect();
        let p = plan(&s, &d, &mapping, &Options::default()).unwrap();
        // Each unlabelled item first takes its wording as its label.
        match &p.steps[0].kind {
            StepKind::Relabel { var, label } => assert_eq!((var.as_str(), label.as_str()), ("gcs_1", "I water the plants on time.")),
            k => panic!("{:?}", k),
        }
        let p = Plan { steps: p.steps.into_iter().filter(|x| !matches!(x.kind, StepKind::Relabel { .. })).collect(), notes: p.notes };
        let kinds: Vec<&str> = p.steps.iter().map(|x| x.kind.type_name()).collect();
        assert_eq!(kinds, vec!["Set value labels", "Set scale membership", "Set scale membership", "Set scale membership", "Reverse code", "Scale score", "Scale score", "Scale score"]);
        // Only the confirmed reversal is applied; the suggested one is named in a note.
        match &p.steps[4].kind {
            StepKind::ReverseCode { vars, min, max, into_suffix, .. } => {
                assert_eq!(vars, &vec!["gcs_2".to_string()]);
                assert_eq!((*min, *max), (1.0, 5.0));
                assert_eq!(into_suffix.as_deref(), Some("_r"));
            }
            k => panic!("{:?}", k),
        }
        assert!(p.notes.iter().any(|n| n.contains("item 4")));
        // Scores use the reversed copy, and every item must be answered by default.
        match &p.steps[5].kind {
            StepKind::ScaleScore { name, items, method, min_answered, .. } => {
                assert_eq!(name, "routine");
                assert_eq!(items, &vec!["gcs_1".to_string(), "gcs_2_r".to_string()]);
                assert_eq!(*method, ScoreMethod::Mean);
                assert_eq!(*min_answered, 2);
            }
            k => panic!("{:?}", k),
        }
        match &p.steps[7].kind {
            StepKind::ScaleScore { name, items, .. } => {
                assert_eq!(name, "gcs_total");
                assert_eq!(items.len(), 4);
            }
            k => panic!("{:?}", k),
        }
        // A share of items lowers the count needed.
        let p = plan(&s, &d, &mapping, &Options { min_answered: Some(0.5), include_suggested: true, ..Options::default() }).unwrap();
        match &p.steps.last().unwrap().kind {
            StepKind::ScaleScore { items, min_answered, .. } => {
                assert_eq!(*min_answered, 2);
                assert!(items.contains(&"gcs_4_r".to_string()));
            }
            k => panic!("{:?}", k),
        }
    }

    #[test]
    fn a_label_the_file_has_is_kept_and_differential_ends_label_each_item() {
        let mut d = ds();
        d.columns[1].var.label = "Watering".into();
        let s = parse(SCALE).unwrap();
        let mapping = vec![(1, "v2".to_string()), (2, "v3".to_string())];
        let p = plan(&s, &d, &mapping, &Options::default()).unwrap();
        let relabelled: Vec<&str> = p.steps.iter().filter_map(|x| match &x.kind { StepKind::Relabel { var, .. } => Some(var.as_str()), _ => None }).collect();
        assert_eq!(relabelled, vec!["gcs_2"]);

        let sd = SCALE
            .replace(r#"{ "number": 1, "text": "I water the plants on time." }"#, r#"{ "number": 1, "text": "", "left": "Dry", "right": "Lush" }"#)
            .replace(r#"{ "number": 2, "text": "I forget to weed.", "reverse": { "state": "confirmed" } }"#, r#"{ "number": 2, "text": "", "left": "Wild", "right": "Neat", "reverse": { "state": "confirmed" } }"#);
        let s = parse(&sd).unwrap();
        let p = plan(&s, &ds(), &mapping, &Options::default()).unwrap();
        let label_steps: Vec<(&Vec<String>, &Vec<ValueLabel>)> = p.steps.iter().filter_map(|x| match &x.kind { StepKind::SetValueLabels { vars, labels } => Some((vars, labels)), _ => None }).collect();
        assert_eq!(label_steps.len(), 2, "one label step per item with its own ends");
        let (vars, labels) = label_steps[0];
        assert_eq!(vars, &vec!["gcs_1".to_string()]);
        assert_eq!(labels.first().unwrap(), &ValueLabel { value: Scalar::Num(1.0), label: "Dry".into() });
        assert_eq!(labels.last().unwrap(), &ValueLabel { value: Scalar::Num(5.0), label: "Lush".into() });
        assert!(labels.iter().any(|l| l.label == "Neither"), "the middle points keep the shared labels");
        assert!(p.steps.iter().any(|x| x.text == "Label `gcs_1` \"Dry / Lush\"."));
        assert!(p.steps.iter().any(|x| x.text.contains("Label the ends of `gcs_2`: 1 = Wild, 5 = Neat.")));
    }

    #[test]
    fn a_table_recode_moves_labels_with_values() {
        let s = parse(&SCALE.replace(r#"{ "kind": "reflect" }"#, r#"{ "kind": "table", "pairs": [[1,5],[2,4],[3,3],[4,2],[5,1]] }"#)).unwrap();
        let d = ds();
        let mapping = vec![(1, "v2".to_string()), (2, "v3".to_string())];
        let p = plan(&s, &d, &mapping, &Options::default()).unwrap();
        let rec = p.steps.iter().find(|x| matches!(x.kind, StepKind::Recode { .. })).unwrap();
        assert!(rec.text.contains("(1 becomes 5, 2 becomes 4, 3 stays 3, 4 becomes 2, 5 becomes 1)"), "{}", rec.text);
        match &rec.kind {
            StepKind::Recode { rules, otherwise, .. } => assert!(crate::steps::describe_rules(rules, *otherwise).contains("2 became 4; 3 stayed 3;")),
            _ => unreachable!(),
        }
        match &rec.kind {
            StepKind::Recode { var, into, labels, .. } => {
                assert_eq!(var, "gcs_2");
                assert_eq!(into.as_ref().unwrap().name, "gcs_2_r");
                let l = labels.as_ref().unwrap();
                assert_eq!(l.iter().find(|x| x.value == Scalar::Num(5.0)).unwrap().label, "Strongly disagree");
            }
            _ => unreachable!(),
        }
        assert!(p.notes.iter().any(|n| n.contains("items 3, 4")));
    }

    #[test]
    fn names_from_text() {
        assert_eq!(name_from("Hostile sexism"), "hostile_sexism");
        assert_eq!(name_from("16-item total"), "s_16_item_total");
        assert_eq!(name_from("  "), "s_");
    }
}
