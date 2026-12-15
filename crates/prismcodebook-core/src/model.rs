//! The data model: variables with stable IDs, their dictionary entries, and the columnar data they hold.
//!
//! A value can be absent for different reasons, and the model keeps them apart (spec, "Missing values and meaning"):
//!
//! - *System missing* is an empty cell or a value removed by survey logic. In a numeric column it is `NaN`; in a text
//!   column it is `None`. An optional reason code is kept beside the column, keyed by row.
//! - *Declared missing* is a real value in the data (99) that the dictionary declares missing. It stays in the data and
//!   is left out of calculations.
//! - *Observed zero* is a real value like any other.
//! - *Blank* cells are system missing unless the variable's [`BlankRule`] says a blank is a valid (empty) answer.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A single value as written in settings and labels: a number or a piece of text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Scalar {
    Num(f64),
    Text(String),
}

impl Scalar {
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Scalar::Num(n) => Some(*n),
            Scalar::Text(t) => t.trim().parse::<f64>().ok().filter(|v| v.is_finite()),
        }
    }
    pub fn display(&self) -> String {
        match self {
            Scalar::Num(n) => fmt_num(*n),
            Scalar::Text(t) => t.clone(),
        }
    }
    /// Whether this scalar names the same value as `cell` holds.
    pub fn matches(&self, cell: &CellRef<'_>) -> bool {
        match (self, cell) {
            (Scalar::Num(a), CellRef::Num(b)) => a == b,
            (Scalar::Text(a), CellRef::Text(b)) => a == b,
            (Scalar::Text(a), CellRef::Num(b)) => a.trim().parse::<f64>().map(|x| x == *b).unwrap_or(false),
            (Scalar::Num(a), CellRef::Text(b)) => b.trim().parse::<f64>().map(|x| x == *a).unwrap_or(false),
            _ => false,
        }
    }
}

/// Writes a number in the canonical form: the shortest decimal that reads back as exactly the stored value, never in
/// exponent notation, with no trailing `.0` on whole numbers, and with negative zero written as `0`.
pub fn fmt_num(v: f64) -> String {
    let mut s = String::new();
    fmt_num_into(&mut s, v);
    s
}

/// A number for reading, not for data: at most 4 decimals, or 4 significant digits below 0.001.
pub fn fmt_short(v: f64) -> String {
    let a = v.abs();
    let digits = if a >= 0.001 || a == 0.0 || !a.is_finite() { 4 } else { (3 - a.log10().floor() as i32).clamp(4, 300) as usize };
    let s = format!("{:.*}", digits, v);
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
    if s == "-0" { "0".into() } else { s.to_string() }
}

/// [`fmt_num`] appended to `out`, without a separate allocation.
pub fn fmt_num_into(out: &mut String, v: f64) {
    use std::fmt::Write;
    if v == 0.0 {
        out.push('0');
    } else if v.fract() == 0.0 && v.abs() < 9.0e15 {
        // Whole numbers print the same as integers, and integer formatting is much faster.
        let _ = write!(out, "{}", v as i64);
    } else {
        // Rust's `Display` for f64 is the shortest round-trip representation and never uses an exponent.
        let _ = write!(out, "{}", v);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VarType {
    Numeric,
    Text,
    /// A date stored as ISO 8601 text (`YYYY-MM-DD`), parsed only after the user confirmed the source format.
    Date,
}

impl VarType {
    pub fn word(&self) -> &'static str {
        match self {
            VarType::Numeric => "numeric",
            VarType::Text => "text",
            VarType::Date => "date",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Nominal,
    Ordinal,
    Scale,
}

impl Level {
    pub fn word(&self) -> &'static str {
        match self {
            Level::Nominal => "nominal",
            Level::Ordinal => "ordinal",
            Level::Scale => "scale",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    #[default]
    Normal,
    /// A respondent or record identifier: imported as text, checked for duplicates.
    Identifier,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum BlankRule {
    /// A blank cell is system missing (the default).
    #[default]
    SystemMissing,
    /// A blank cell is a valid, empty answer (text variables only).
    Valid,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValueLabel {
    pub value: Scalar,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MissingCode {
    pub value: Scalar,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meaning: Option<String>,
}

/// A variable's missing-value declarations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MissingDecl {
    /// Declared missing codes, kept in the data and left out of calculations.
    #[serde(default)]
    pub codes: Vec<MissingCode>,
    /// A declared missing range (inclusive), as SPSS allows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<(f64, f64)>,
    #[serde(default)]
    pub blank: BlankRule,
}

impl MissingDecl {
    pub fn is_empty(&self) -> bool {
        self.codes.is_empty() && self.range.is_none() && self.blank == BlankRule::SystemMissing
    }
    pub fn declares_num(&self, v: f64) -> bool {
        if let Some((lo, hi)) = self.range {
            if v >= lo && v <= hi {
                return true;
            }
        }
        self.codes.iter().any(|c| c.value.matches(&CellRef::Num(v)))
    }
    pub fn declares_text(&self, t: &str) -> bool {
        self.codes.iter().any(|c| c.value.matches(&CellRef::Text(t)))
    }
}

/// Scale membership and the response range a reverse code uses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ScaleInfo {
    #[serde(default)]
    pub scales: Vec<String>,
    #[serde(default)]
    pub reversed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
}

impl ScaleInfo {
    pub fn is_empty(&self) -> bool {
        self.scales.is_empty() && !self.reversed && self.min.is_none() && self.max.is_none()
    }
}

/// Where a variable came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Origin {
    Source,
    Derived { step: String },
}

/// One plain-language entry in a variable's history, written by the step that made the change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VarEvent {
    pub step: String,
    pub text: String,
}

/// A variable: one column with its dictionary entry. The `id` never changes, whatever happens to the name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Variable {
    pub id: String,
    pub original_name: String,
    pub name: String,
    #[serde(default)]
    pub label: String,
    pub var_type: VarType,
    pub level: Level,
    #[serde(default)]
    pub role: Role,
    #[serde(default)]
    pub value_labels: Vec<ValueLabel>,
    #[serde(default)]
    pub missing: MissingDecl,
    #[serde(default, skip_serializing_if = "ScaleInfo::is_empty")]
    pub scale: ScaleInfo,
    #[serde(default)]
    pub notes: Vec<String>,
    pub origin: Origin,
    #[serde(default)]
    pub history: Vec<VarEvent>,
    /// Display decimals, used by exports that need them (SPSS print format). `None` lets the writer choose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decimals: Option<u8>,
}

impl Variable {
    pub fn new(id: &str, name: &str, var_type: VarType, origin: Origin) -> Self {
        Variable {
            id: id.to_string(),
            original_name: name.to_string(),
            name: name.to_string(),
            label: String::new(),
            var_type,
            level: if var_type == VarType::Numeric { Level::Scale } else { Level::Nominal },
            role: Role::Normal,
            value_labels: Vec::new(),
            missing: MissingDecl::default(),
            scale: ScaleInfo::default(),
            notes: Vec::new(),
            origin,
            history: Vec::new(),
            decimals: None,
        }
    }

    pub fn label_for(&self, v: &CellRef<'_>) -> Option<&str> {
        self.value_labels.iter().find(|l| l.value.matches(v)).map(|l| l.label.as_str())
    }
}

/// A borrowed view of one cell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CellRef<'a> {
    Sys,
    Num(f64),
    Text(&'a str),
}

/// What kind of value a cell holds once the dictionary is applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CellKind {
    Valid,
    DeclaredMissing,
    SystemMissing,
}

/// Columnar storage for one variable.
#[derive(Debug, Clone, PartialEq)]
pub enum ColumnData {
    /// Numbers; `NaN` is system missing.
    Num(Vec<f64>),
    /// Text; `None` is system missing.
    Text(Vec<Option<String>>),
}

impl ColumnData {
    pub fn len(&self) -> usize {
        match self {
            ColumnData::Num(v) => v.len(),
            ColumnData::Text(v) => v.len(),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn get(&self, row: usize) -> CellRef<'_> {
        match self {
            ColumnData::Num(v) => {
                let x = v[row];
                if x.is_nan() {
                    CellRef::Sys
                } else {
                    CellRef::Num(x)
                }
            }
            ColumnData::Text(v) => match &v[row] {
                None => CellRef::Sys,
                Some(s) => CellRef::Text(s.as_str()),
            },
        }
    }
    pub fn keep_rows(&mut self, keep: &[bool]) {
        match self {
            ColumnData::Num(v) => {
                let mut i = 0;
                v.retain(|_| {
                    let k = keep[i];
                    i += 1;
                    k
                });
            }
            ColumnData::Text(v) => {
                let mut i = 0;
                v.retain(|_| {
                    let k = keep[i];
                    i += 1;
                    k
                });
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    pub var: Variable,
    pub data: ColumnData,
    /// Optional reason codes for system-missing cells, by row index.
    pub sys_reasons: BTreeMap<usize, String>,
}

impl Column {
    pub fn kind(&self, row: usize) -> CellKind {
        match self.data.get(row) {
            CellRef::Sys => CellKind::SystemMissing,
            CellRef::Num(v) => {
                if self.var.missing.declares_num(v) {
                    CellKind::DeclaredMissing
                } else {
                    CellKind::Valid
                }
            }
            CellRef::Text(t) => {
                if self.var.missing.declares_text(t) {
                    CellKind::DeclaredMissing
                } else {
                    CellKind::Valid
                }
            }
        }
    }
    /// The value as a number when it is valid (neither kind of missing) and numeric.
    pub fn valid_num(&self, row: usize) -> Option<f64> {
        match self.data.get(row) {
            CellRef::Num(v) if !self.var.missing.declares_num(v) => Some(v),
            _ => None,
        }
    }
}

/// The data after a given step of the recipe. Derived from the source, never stored over it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Dataset {
    pub columns: Vec<Column>,
    /// The source row each row came from (1-based data row number), in source order.
    pub rows: Vec<usize>,
    /// Other files a step reads, such as a file to merge, by their ID in the project.
    pub lookups: Lookups,
}

/// Tables a step can read besides the data itself, by ID. Shared, because every dataset version carries them.
pub type Lookups = std::sync::Arc<BTreeMap<String, crate::table::RawTable>>;

impl Dataset {
    pub fn n_rows(&self) -> usize {
        self.rows.len()
    }
    pub fn index_of(&self, id: &str) -> Option<usize> {
        self.columns.iter().position(|c| c.var.id == id)
    }
    pub fn col(&self, id: &str) -> Option<&Column> {
        self.columns.iter().find(|c| c.var.id == id)
    }
    pub fn col_mut(&mut self, id: &str) -> Option<&mut Column> {
        self.columns.iter_mut().find(|c| c.var.id == id)
    }
    pub fn by_name(&self, name: &str) -> Option<&Column> {
        self.columns.iter().find(|c| c.var.name == name)
    }
    pub fn name_taken(&self, name: &str) -> bool {
        self.columns.iter().any(|c| c.var.name.eq_ignore_ascii_case(name))
    }
    pub fn variables(&self) -> Vec<Variable> {
        self.columns.iter().map(|c| c.var.clone()).collect()
    }
    pub fn keep_rows(&mut self, keep: &[bool]) {
        for c in &mut self.columns {
            c.data.keep_rows(keep);
            let mut map = BTreeMap::new();
            let mut new_index = 0usize;
            for (old, k) in keep.iter().enumerate() {
                if *k {
                    if let Some(r) = c.sys_reasons.get(&old) {
                        map.insert(new_index, r.clone());
                    }
                    new_index += 1;
                }
            }
            c.sys_reasons = map;
        }
        let mut i = 0;
        self.rows.retain(|_| {
            let k = keep[i];
            i += 1;
            k
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_numbers_are_for_reading() {
        for (x, want) in [(93.89999999999999, "93.9"), (3.8333333333333335, "3.8333"), (-2.0, "-2"), (1200.0, "1200"), (0.0, "0"), (-0.00001234567, "-0.00001235"), (0.1 + 0.2, "0.3")] {
            assert_eq!(fmt_short(x), want);
        }
    }

    #[test]
    fn canonical_numbers() {
        assert_eq!(fmt_num(3.0), "3");
        assert_eq!(fmt_num(2.5), "2.5");
        assert_eq!(fmt_num(0.1), "0.1");
        assert_eq!(fmt_num(-0.0), "0");
        assert_eq!(fmt_num(1.0 / 3.0), "0.3333333333333333");
        assert_eq!(fmt_num(1e21), "1000000000000000000000");
        assert_eq!(fmt_num(1e-7), "0.0000001");
        let x = 0.1 + 0.2;
        assert_eq!(fmt_num(x).parse::<f64>().unwrap(), x);
    }

    #[test]
    fn missing_kinds_are_kept_apart() {
        let mut v = Variable::new("v1", "q1", VarType::Numeric, Origin::Source);
        v.missing.codes.push(MissingCode { value: Scalar::Num(99.0), meaning: Some("Prefer not to answer".into()) });
        let c = Column { var: v, data: ColumnData::Num(vec![0.0, 99.0, f64::NAN, 3.0]), sys_reasons: BTreeMap::new() };
        assert_eq!(c.kind(0), CellKind::Valid);
        assert_eq!(c.kind(1), CellKind::DeclaredMissing);
        assert_eq!(c.kind(2), CellKind::SystemMissing);
        assert_eq!(c.valid_num(0), Some(0.0));
        assert_eq!(c.valid_num(1), None);
    }
}
