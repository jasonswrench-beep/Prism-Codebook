//! Excel output, written with rust_xlsxwriter (MIT or Apache 2.0): a Data sheet, a Variables sheet with every
//! dictionary entry (labels, missing declarations, scale membership, explanation), and a Value labels sheet.

use prismcodebook_core::export::{dictionary, DictEntry, Provenance};
use prismcodebook_core::model::*;
use prismcodebook_core::template::missing_cell;
use rust_xlsxwriter::{Format, Workbook, XlsxError};

fn xerr(e: XlsxError) -> String {
    format!("the workbook could not be written: {}", e)
}

/// Days since 1899-12-30, the spreadsheet date serial.
fn serial(iso: &str) -> Option<f64> {
    let p: Vec<&str> = iso.split('-').collect();
    if p.len() != 3 {
        return None;
    }
    let (y, m, d): (i64, i64, i64) = (p[0].parse().ok()?, p[1].parse().ok()?, p[2].parse().ok()?);
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = if y2 >= 0 { y2 } else { y2 - 399 } / 400;
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days_1970 = era * 146_097 + doe - 719_468;
    Some((days_1970 + 25_569) as f64)
}

pub struct XlsxWrite {
    pub bytes: Vec<u8>,
    pub losses: Vec<String>,
}

pub fn write(ds: &Dataset, prov: &Provenance) -> Result<XlsxWrite, String> {
    let mut losses = Vec::new();
    let mut wb = Workbook::new();
    let bold = Format::new().set_bold();
    let datefmt = Format::new().set_num_format("yyyy-mm-dd");
    let text_sys: usize = ds
        .columns
        .iter()
        .map(|c| match &c.data {
            ColumnData::Text(v) if c.var.var_type == VarType::Text => v.iter().filter(|x| x.is_none()).count(),
            _ => 0,
        })
        .sum();
    let valid_blank = ds.columns.iter().any(|c| c.var.missing.blank == BlankRule::Valid);
    if text_sys > 0 && valid_blank {
        losses.push("Blank text cells cannot show whether they are system missing or a valid empty answer; the Variables sheet says which variables treat a blank as valid.".into());
    }
    let reasons: usize = ds.columns.iter().map(|c| c.sys_reasons.len()).sum();
    if reasons > 0 {
        losses.push(format!("{} reason code{} for system-missing values will not be kept.", reasons, if reasons == 1 { "" } else { "s" }));
    }
    {
        let ws = wb.add_worksheet();
        ws.set_name("Data").map_err(xerr)?;
        for (k, c) in ds.columns.iter().enumerate() {
            ws.write_string_with_format(0, k as u16, &c.var.name, &bold).map_err(xerr)?;
        }
        for r in 0..ds.n_rows() {
            let row = (r + 1) as u32;
            if row > 1_048_575 {
                return Err("the data has more rows than a spreadsheet can hold (1,048,575)".into());
            }
            for (k, c) in ds.columns.iter().enumerate() {
                match c.data.get(r) {
                    CellRef::Sys => {}
                    CellRef::Num(x) => {
                        ws.write_number(row, k as u16, x).map_err(xerr)?;
                    }
                    CellRef::Text(t) => {
                        if c.var.var_type == VarType::Date {
                            if let Some(s) = serial(t) {
                                ws.write_number_with_format(row, k as u16, s, &datefmt).map_err(xerr)?;
                                continue;
                            }
                        }
                        ws.write_string(row, k as u16, t).map_err(xerr)?;
                    }
                }
            }
        }
        ws.set_freeze_panes(1, 0).map_err(xerr)?;
    }
    let d = dictionary(ds, prov);
    {
        let ws = wb.add_worksheet();
        ws.set_name("Variables").map_err(xerr)?;
        let head = ["ID", "Original name", "Name", "Label", "Type", "Level", "Role", "Missing values", "Blank cells", "Scales", "Reverse coded", "Scale min", "Scale max", "Origin", "Notes", "Explanation"];
        for (k, h) in head.iter().enumerate() {
            ws.write_string_with_format(0, k as u16, *h, &bold).map_err(xerr)?;
        }
        for (i, v) in d.variables.iter().enumerate() {
            let r = (i + 1) as u32;
            let cells: Vec<String> = row_for(v);
            for (k, s) in cells.iter().enumerate() {
                if !s.is_empty() {
                    ws.write_string(r, k as u16, s).map_err(xerr)?;
                }
            }
        }
        ws.set_freeze_panes(1, 0).map_err(xerr)?;
    }
    {
        let ws = wb.add_worksheet();
        ws.set_name("Value labels").map_err(xerr)?;
        for (k, h) in ["Variable", "Value", "Label", "Declared missing"].iter().enumerate() {
            ws.write_string_with_format(0, k as u16, *h, &bold).map_err(xerr)?;
        }
        let mut r = 1u32;
        for c in &ds.columns {
            for l in &c.var.value_labels {
                ws.write_string(r, 0, &c.var.name).map_err(xerr)?;
                match &l.value {
                    Scalar::Num(x) => ws.write_number(r, 1, *x).map_err(xerr)?,
                    Scalar::Text(t) => ws.write_string(r, 1, t).map_err(xerr)?,
                };
                ws.write_string(r, 2, &l.label).map_err(xerr)?;
                let miss = match &l.value {
                    Scalar::Num(x) => c.var.missing.declares_num(*x),
                    Scalar::Text(t) => c.var.missing.declares_text(t),
                };
                if miss {
                    ws.write_string(r, 3, "yes").map_err(xerr)?;
                }
                r += 1;
            }
        }
    }
    let bytes = wb.save_to_buffer().map_err(xerr)?;
    Ok(XlsxWrite { bytes, losses })
}

fn row_for(v: &DictEntry) -> Vec<String> {
    vec![
        v.id.clone(),
        v.original_name.clone(),
        v.name.clone(),
        v.label.clone(),
        v.var_type.word().into(),
        v.level.word().into(),
        if v.role == Role::Identifier { "identifier".into() } else { String::new() },
        missing_cell(&MissingDecl { blank: BlankRule::SystemMissing, ..v.missing.clone() }),
        if v.missing.blank == BlankRule::Valid { "valid answer".into() } else { "system missing".into() },
        v.scale.scales.join("; "),
        if v.scale.reversed { "yes".into() } else { String::new() },
        v.scale.min.map(fmt_num).unwrap_or_default(),
        v.scale.max.map(fmt_num).unwrap_or_default(),
        match &v.origin {
            Origin::Source => "source".into(),
            Origin::Derived { step } => format!("step {}", step),
        },
        v.notes.join(" "),
        v.explanation.join(" "),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn writes_a_workbook_that_reads_back() {
        let mut q = Variable::new("v1", "q1", VarType::Numeric, Origin::Source);
        q.value_labels.push(ValueLabel { value: Scalar::Num(1.0), label: "Low".into() });
        let id = Variable::new("v2", "id", VarType::Text, Origin::Source);
        let dt = Variable::new("v3", "when", VarType::Date, Origin::Source);
        let ds = Dataset {
            columns: vec![
                Column { var: q, data: ColumnData::Num(vec![1.0, f64::NAN]), sys_reasons: BTreeMap::new() },
                Column { var: id, data: ColumnData::Text(vec![Some("0017".into()), Some("0018".into())]), sys_reasons: BTreeMap::new() },
                Column { var: dt, data: ColumnData::Text(vec![Some("2026-03-04".into()), None]), sys_reasons: BTreeMap::new() },
            ],
            rows: vec![1, 2],
            lookups: Default::default(),
        };
        let out = write(&ds, &Provenance::default()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("t.xlsx");
        std::fs::write(&p, &out.bytes).unwrap();
        let (t, sheet) = crate::excel::read(&p, None, 1).unwrap();
        assert_eq!(sheet, "Data");
        assert_eq!(t.n_rows, 2);
        assert_eq!(t.columns[0].data.get(0), CellRef::Num(1.0));
        assert_eq!(t.columns[0].data.get(1), CellRef::Sys);
        assert_eq!(t.columns[1].data.get(0), CellRef::Text("0017"));
        assert_eq!(t.columns[2].data.get(0), CellRef::Text("2026-03-04"));
        assert!(t.columns[2].date);
        assert_eq!(crate::excel::sheet_names(&p).unwrap(), vec!["Data", "Variables", "Value labels"]);
    }
}
