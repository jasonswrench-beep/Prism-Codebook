//! R data files (`.rds`), written directly in R's own serialization format (version 2, big-endian XDR, not
//! compressed; `readRDS()` reads such files as they are).
//!
//! The data become a data frame. Each variable carries its labels the way R's haven package carries an SPSS file read
//! with `user_na = TRUE`: the variable label in the attribute `label`, value labels as a named vector in `labels`,
//! and declared missing codes, which stay in the data, in `na_values` and `na_range`, with the classes
//! `haven_labelled_spss` and `haven_labelled`. With haven loaded, R treats them exactly as it treats such an SPSS
//! file; without it they are plain numbers or text with attributes. Dates are R `Date` values. Prism Codebook's own
//! variable ID, measurement level and scale membership travel as attributes named `prismcodebook_*`.

use crate::spss::days_from_civil;
use prismcodebook_core::model::*;

/// A written file and what it could not hold.
pub struct RdsOut {
    pub bytes: Vec<u8>,
    pub losses: Vec<String>,
}

const NILVALUE: i32 = 254;
const LISTSXP: i32 = 2;
const SYMSXP: i32 = 1;
const CHARSXP: i32 = 9;
const LGLSXP: i32 = 10;
const INTSXP: i32 = 13;
const REALSXP: i32 = 14;
const STRSXP: i32 = 16;
const VECSXP: i32 = 19;
const IS_OBJECT: i32 = 1 << 8;
const HAS_ATTR: i32 = 1 << 9;
const HAS_TAG: i32 = 1 << 10;
/// Character encoding flags of a CHARSXP, in its `levels` bits.
const UTF8: i32 = 1 << 3;
const ASCII: i32 = 1 << 6;
/// R's NA for doubles: a NaN with the payload 1954.
const NA_REAL: u64 = 0x7FF0_0000_0000_07A2;
const NA_INT: i32 = i32::MIN;

/// An R value to serialize.
enum R {
    Real(Vec<Option<f64>>, Vec<(String, R)>),
    Int(Vec<i32>, Vec<(String, R)>),
    Lgl(Vec<bool>),
    Str(Vec<Option<String>>, Vec<(String, R)>),
    List(Vec<R>, Vec<(String, R)>),
}

struct W(Vec<u8>);

impl W {
    fn int(&mut self, x: i32) {
        self.0.extend_from_slice(&x.to_be_bytes());
    }

    fn chars(&mut self, s: Option<&str>) {
        match s {
            None => {
                self.int(CHARSXP);
                self.int(-1);
            }
            Some(s) => {
                let enc = if s.is_ascii() { ASCII } else { UTF8 };
                self.int(CHARSXP | (enc << 12));
                self.int(s.len() as i32);
                self.0.extend_from_slice(s.as_bytes());
            }
        }
    }

    fn attrs(&mut self, attrs: &[(String, R)]) {
        for (name, v) in attrs {
            self.int(LISTSXP | HAS_TAG);
            self.int(SYMSXP);
            self.chars(Some(name));
            self.item(v);
        }
        self.int(NILVALUE);
    }

    fn head(&mut self, t: i32, attrs: &[(String, R)], len: usize) {
        // A value with a class is an object, so R dispatches its methods (print, is.na, format) on it.
        let object = if attrs.iter().any(|(k, _)| k == "class") { IS_OBJECT } else { 0 };
        self.int(t | object | if attrs.is_empty() { 0 } else { HAS_ATTR });
        self.int(len as i32);
    }

    fn item(&mut self, v: &R) {
        match v {
            R::Real(x, a) => {
                self.head(REALSXP, a, x.len());
                for y in x {
                    let bits = match y {
                        Some(f) if !f.is_nan() => f.to_bits(),
                        _ => NA_REAL,
                    };
                    self.0.extend_from_slice(&bits.to_be_bytes());
                }
                if !a.is_empty() {
                    self.attrs(a);
                }
            }
            R::Int(x, a) => {
                self.head(INTSXP, a, x.len());
                for y in x {
                    self.int(*y);
                }
                if !a.is_empty() {
                    self.attrs(a);
                }
            }
            R::Lgl(x) => {
                self.head(LGLSXP, &[], x.len());
                for y in x {
                    self.int(*y as i32);
                }
            }
            R::Str(x, a) => {
                self.head(STRSXP, a, x.len());
                for y in x {
                    self.chars(y.as_deref());
                }
                if !a.is_empty() {
                    self.attrs(a);
                }
            }
            R::List(x, a) => {
                self.head(VECSXP, a, x.len());
                for y in x {
                    self.item(y);
                }
                if !a.is_empty() {
                    self.attrs(a);
                }
            }
        }
    }
}

fn s1(s: &str) -> R {
    R::Str(vec![Some(s.to_string())], vec![])
}

fn strs(v: &[&str]) -> R {
    R::Str(v.iter().map(|s| Some(s.to_string())).collect(), vec![])
}

/// Days since 1 January 1970 of an ISO date (`2026-12-08`, any time part ignored).
fn iso_days(s: &str) -> Option<f64> {
    let d = s.get(..10)?;
    let p: Vec<&str> = d.split('-').collect();
    if p.len() != 3 {
        return None;
    }
    Some(days_from_civil(p[0].parse().ok()?, p[1].parse().ok()?, p[2].parse().ok()?) as f64)
}

/// The data as an R data frame.
pub fn write(ds: &Dataset) -> RdsOut {
    let mut losses = Vec::new();
    let n = ds.n_rows();
    let mut cols = Vec::new();
    let mut reasons = 0usize;
    for c in &ds.columns {
        let v = &c.var;
        reasons += c.sys_reasons.len();
        let numeric = v.var_type == VarType::Numeric;
        let mut a: Vec<(String, R)> = Vec::new();
        if !v.label.is_empty() {
            a.push(("label".into(), s1(&v.label)));
        }
        // Value labels, with the meanings of declared codes that have no label of their own.
        let mut labels: Vec<(Scalar, String)> = v.value_labels.iter().map(|l| (l.value.clone(), l.label.clone())).collect();
        for m in &v.missing.codes {
            if let Some(meaning) = &m.meaning {
                if !labels.iter().any(|(x, _)| *x == m.value) {
                    labels.push((m.value.clone(), meaning.clone()));
                }
            }
        }
        let names = |labels: &[(Scalar, String)]| R::Str(labels.iter().map(|(_, l)| Some(l.clone())).collect(), vec![]);
        let mut haven = false;
        if !labels.is_empty() && v.var_type != VarType::Date {
            let vals = if numeric {
                let nums: Vec<Option<f64>> = labels.iter().map(|(x, _)| x.as_f64()).collect();
                if nums.iter().any(|x| x.is_none()) {
                    losses.push(format!("`{}`: value labels on values that are not numbers are left out.", v.name));
                }
                let keep: Vec<(Scalar, String)> = labels.iter().filter(|(x, _)| x.as_f64().is_some()).cloned().collect();
                R::Real(keep.iter().map(|(x, _)| x.as_f64()).collect(), vec![("names".into(), names(&keep))])
            } else {
                R::Str(labels.iter().map(|(x, _)| Some(x.display())).collect(), vec![("names".into(), names(&labels))])
            };
            a.push(("labels".into(), vals));
            haven = true;
        }
        if !v.missing.codes.is_empty() {
            let nv = if numeric {
                R::Real(v.missing.codes.iter().map(|m| m.value.as_f64()).collect(), vec![])
            } else {
                R::Str(v.missing.codes.iter().map(|m| Some(m.value.display())).collect(), vec![])
            };
            a.push(("na_values".into(), nv));
            haven = true;
        }
        if let Some((lo, hi)) = v.missing.range {
            a.push(("na_range".into(), R::Real(vec![Some(lo), Some(hi)], vec![])));
            haven = true;
        }
        a.push(("prismcodebook_id".into(), s1(&v.id)));
        a.push(("prismcodebook_level".into(), s1(v.level.word())));
        if !v.scale.scales.is_empty() {
            a.push(("prismcodebook_scales".into(), R::Str(v.scale.scales.iter().map(|s| Some(s.clone())).collect(), vec![])));
        }
        if v.scale.reversed {
            a.push(("prismcodebook_reversed".into(), R::Lgl(vec![true])));
        }
        if let (Some(lo), Some(hi)) = (v.scale.min, v.scale.max) {
            a.push(("prismcodebook_range".into(), R::Real(vec![Some(lo), Some(hi)], vec![])));
        }
        let col = match v.var_type {
            VarType::Date => {
                if haven {
                    losses.push(format!("`{}`: labels and missing codes on a date are left out.", v.name));
                }
                a.retain(|(k, _)| !matches!(k.as_str(), "labels" | "na_values" | "na_range"));
                let mut bad = 0;
                let x: Vec<Option<f64>> = (0..n)
                    .map(|r| match c.data.get(r) {
                        CellRef::Text(t) => {
                            let d = iso_days(t);
                            if d.is_none() {
                                bad += 1;
                            }
                            d
                        }
                        CellRef::Num(_) | CellRef::Sys => None,
                    })
                    .collect();
                if bad > 0 {
                    losses.push(format!("`{}`: {} value{} that are not dates become NA.", v.name, bad, if bad == 1 { "" } else { "s" }));
                }
                a.push(("class".into(), s1("Date")));
                R::Real(x, a)
            }
            VarType::Numeric => {
                if haven {
                    a.push(("class".into(), strs(&["haven_labelled_spss", "haven_labelled", "vctrs_vctr", "double"])));
                }
                R::Real((0..n).map(|r| if let CellRef::Num(x) = c.data.get(r) { Some(x) } else { None }).collect(), a)
            }
            VarType::Text => {
                if haven {
                    a.push(("class".into(), strs(&["haven_labelled_spss", "haven_labelled", "vctrs_vctr", "character"])));
                }
                R::Str(
                    (0..n)
                        .map(|r| match c.data.get(r) {
                            CellRef::Text(t) => Some(t.to_string()),
                            CellRef::Num(x) => Some(fmt_num(x)),
                            CellRef::Sys => None,
                        })
                        .collect(),
                    a,
                )
            }
        };
        cols.push(col);
    }
    if reasons > 0 {
        losses.push(format!("The reasons recorded for {} system-missing cell{} (such as a Stata `.a`) are not kept; the cells are NA.", reasons, if reasons == 1 { "" } else { "s" }));
    }
    let frame = R::List(
        cols,
        vec![
            ("names".into(), R::Str(ds.columns.iter().map(|c| Some(c.var.name.clone())).collect(), vec![])),
            ("class".into(), s1("data.frame")),
            // Compact row names: 1 to n.
            ("row.names".into(), R::Int(vec![NA_INT, -(n as i32)], vec![])),
        ],
    );
    let mut w = W(b"X\n".to_vec());
    w.int(2);
    // Written as by R 4.6.1, readable by R 2.3.0 and later.
    w.int((4 << 16) | (6 << 8) | 1);
    w.int((2 << 16) | (3 << 8));
    w.item(&frame);
    RdsOut { bytes: w.0, losses }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ds() -> Dataset {
        let mut a = Variable::new("v1", "trust_1", VarType::Numeric, Origin::Source);
        a.label = "I trust my manager".into();
        a.value_labels = vec![ValueLabel { value: Scalar::Num(1.0), label: "Disagree".into() }, ValueLabel { value: Scalar::Num(5.0), label: "Agree".into() }];
        a.missing.codes.push(MissingCode { value: Scalar::Num(99.0), meaning: Some("Prefer not to answer".into()) });
        let b = Variable::new("v2", "comment", VarType::Text, Origin::Source);
        let d = Variable::new("v3", "start", VarType::Date, Origin::Source);
        Dataset {
            columns: vec![
                Column { var: a, data: ColumnData::Num(vec![1.0, 99.0, f64::NAN]), sys_reasons: Default::default() },
                Column { var: b, data: ColumnData::Text(vec![Some("caf\u{e9}".into()), None, Some("ok".into())]), sys_reasons: Default::default() },
                Column { var: d, data: ColumnData::Text(vec![Some("1970-01-02".into()), Some("2026-12-08".into()), None]), sys_reasons: Default::default() },
            ],
            rows: vec![1, 2, 3],
            lookups: Default::default(),
        }
    }

    fn find(hay: &[u8], needle: &[u8]) -> bool {
        hay.windows(needle.len()).any(|w| w == needle)
    }

    #[test]
    fn writes_a_data_frame_with_labels_and_missing_codes() {
        let out = write(&ds());
        let b = &out.bytes;
        assert!(b.starts_with(b"X\n\0\0\0\x02"));
        assert!(out.losses.is_empty(), "{:?}", out.losses);
        // A list of three columns, with names, class and compact row names.
        assert_eq!(&b[14..22], &[0, 0, 3, 19, 0, 0, 0, 3]);
        for want in [&b"data.frame"[..], b"row.names", b"haven_labelled_spss", b"na_values", b"Prefer not to answer", b"I trust my manager", b"Date", "caf\u{e9}".as_bytes()] {
            assert!(find(b, want), "missing {}", String::from_utf8_lossy(want));
        }
        assert!(find(b, &NA_REAL.to_be_bytes()), "NA for the blank cell");
        assert!(find(b, &20_795f64.to_be_bytes()), "2026-12-08 is day 20795");
    }
}
