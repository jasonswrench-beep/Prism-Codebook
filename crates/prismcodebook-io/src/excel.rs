//! Excel workbooks (.xlsx, .xlsm, .xls, .xlsb, .ods), read with calamine (MIT). Formulas are read as the values the
//! workbook stored. The user chooses the sheet and the header row.

use crate::csv::unique_names;
use calamine::{open_workbook_auto, Data, Reader};
use prismcodebook_core::model::{fmt_num, BlankRule, ColumnData, Scalar, ValueLabel};
use prismcodebook_core::template::{parse_level, parse_missing};
use prismcodebook_core::table::{RawColumn, RawTable};
use std::path::Path;

pub fn sheet_names(path: &Path) -> Result<Vec<String>, String> {
    let wb = open_workbook_auto(path).map_err(|e| format!("the workbook could not be opened: {}", e))?;
    Ok(wb.sheet_names())
}

fn date_text(d: &calamine::ExcelDateTime) -> (String, bool) {
    let (y, m, day, h, mi, s, ms) = d.to_ymd_hms_milli();
    if h == 0 && mi == 0 && s == 0 && ms == 0 {
        (format!("{:04}-{:02}-{:02}", y, m, day), true)
    } else {
        (format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", y, m, day, h, mi, s), false)
    }
}

/// Reads one sheet. `sheet` of `None` takes the first. `header_row` counts from 1 on the sheet.
pub fn read(path: &Path, sheet: Option<&str>, header_row: usize) -> Result<(RawTable, String), String> {
    let mut wb = open_workbook_auto(path).map_err(|e| format!("the workbook could not be opened: {}", e))?;
    let names = wb.sheet_names();
    let name = match sheet {
        Some(s) => names.iter().find(|n| n.as_str() == s).cloned().ok_or_else(|| format!("the workbook has no sheet named `{}`", s))?,
        None => names.first().cloned().ok_or("the workbook has no sheets")?,
    };
    let range = wb.worksheet_range(&name).map_err(|e| format!("sheet `{}` could not be read: {}", name, e))?;
    let (r0, c0) = range.start().unwrap_or((0, 0));
    let rows: Vec<&[Data]> = range.rows().collect();
    if header_row == 0 {
        return Err("the header row is counted from 1".into());
    }
    let hidx = (header_row - 1) as i64 - r0 as i64;
    if hidx < 0 || hidx as usize >= rows.len() {
        return Err(format!("sheet `{}` has no row {}", name, header_row));
    }
    let hidx = hidx as usize;
    let width = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let mut notes = Vec::new();
    if c0 > 0 {
        notes.push(format!("The data starts in column {} of the sheet.", c0 + 1));
    }
    let header: Vec<String> = (0..width)
        .map(|k| match rows[hidx].get(k) {
            Some(Data::String(s)) => s.clone(),
            Some(Data::Empty) | None => String::new(),
            Some(Data::Float(f)) => fmt_num(*f),
            Some(Data::Int(i)) => i.to_string(),
            Some(other) => other.to_string(),
        })
        .collect();
    let names = unique_names(&header, &mut notes);
    let mut data_rows: Vec<&[Data]> = rows[hidx + 1..].to_vec();
    while data_rows.last().map(|r| r.iter().all(|c| matches!(c, Data::Empty))).unwrap_or(false) {
        data_rows.pop();
    }
    let n = data_rows.len();
    let mut errors = 0;
    let mut columns = Vec::with_capacity(width);
    for (k, nm) in names.iter().enumerate() {
        let cells: Vec<&Data> = data_rows.iter().map(|r| r.get(k).unwrap_or(&Data::Empty)).collect();
        let filled: Vec<&&Data> = cells.iter().filter(|c| !matches!(c, Data::Empty)).collect();
        let all_num = !filled.is_empty() && filled.iter().all(|c| matches!(c, Data::Int(_) | Data::Float(_)));
        let all_date = !filled.is_empty() && filled.iter().all(|c| matches!(c, Data::DateTime(d) if d.is_datetime()) || matches!(c, Data::DateTimeIso(_)));
        let mut col = if all_num {
            RawColumn {
                data: ColumnData::Num(
                    cells
                        .iter()
                        .map(|c| match c {
                            Data::Int(i) => *i as f64,
                            Data::Float(f) => *f,
                            _ => f64::NAN,
                        })
                        .collect(),
                ),
                ..RawColumn::text(nm, vec![])
            }
        } else {
            let mut whole_days = true;
            let vals: Vec<Option<String>> = cells
                .iter()
                .map(|c| match c {
                    Data::Empty => None,
                    Data::String(s) => {
                        if s.is_empty() {
                            None
                        } else {
                            Some(s.clone())
                        }
                    }
                    Data::Int(i) => Some(i.to_string()),
                    Data::Float(f) => Some(fmt_num(*f)),
                    Data::Bool(b) => Some(if *b { "TRUE".into() } else { "FALSE".into() }),
                    Data::DateTime(d) if d.is_datetime() => {
                        let (t, whole) = date_text(d);
                        whole_days &= whole;
                        Some(t)
                    }
                    Data::DateTime(d) => Some(fmt_num(d.as_f64())),
                    Data::DateTimeIso(s) | Data::DurationIso(s) => Some(s.clone()),
                    Data::Error(_) => {
                        errors += 1;
                        None
                    }
                })
                .collect();
            let mut c = RawColumn::text(nm, vals);
            c.date = all_date && whole_days;
            c
        };
        col.name = nm.clone();
        columns.push(col);
    }
    // A workbook Prism Codebook wrote keeps the documentation in its Variables and Value labels sheets: read it back.
    if wb.sheet_names().first() == Some(&name) && apply_dictionary_sheets(&mut wb, &mut columns) {
        notes.push("Labels, levels, missing values and scales were read from the Variables and Value labels sheets.".into());
    }
    if errors > 0 {
        notes.push(format!("{} cell{} held a formula error and {} read as blank.", errors, if errors == 1 { "" } else { "s" }, if errors == 1 { "is" } else { "are" }));
    }
    Ok((RawTable { columns, n_rows: n, notes, ..Default::default() }, name))
}

fn cell_text(c: &Data) -> String {
    match c {
        Data::String(s) => s.clone(),
        Data::Empty => String::new(),
        Data::Float(f) => fmt_num(*f),
        Data::Int(i) => i.to_string(),
        other => other.to_string(),
    }
}

/// Applies the Variables and Value labels sheets of a workbook written by Prism Codebook to the data columns, by
/// variable name. Returns false, changing nothing, when the workbook has no such sheets or they do not read.
fn apply_dictionary_sheets<R: Reader<std::io::BufReader<std::fs::File>>>(wb: &mut R, columns: &mut [RawColumn]) -> bool {
    let Ok(vars) = wb.worksheet_range("Variables") else { return false };
    let rows: Vec<Vec<String>> = vars.rows().map(|r| r.iter().map(cell_text).collect()).collect();
    let Some(head) = rows.first() else { return false };
    let at = |h: &str| head.iter().position(|x| x == h);
    let (Some(name), Some(label), Some(level), Some(missing), Some(blank)) = (at("Name"), at("Label"), at("Level"), at("Missing values"), at("Blank cells")) else { return false };
    if at("ID").is_none() || at("Original name").is_none() {
        return false;
    }
    let (scales, reversed, min, max) = (at("Scales"), at("Reverse coded"), at("Scale min"), at("Scale max"));
    // Read everything first, so a sheet that does not read changes nothing.
    let mut found = Vec::new();
    for r in &rows[1..] {
        let get = |k: usize| r.get(k).cloned().unwrap_or_default();
        let Some(ci) = columns.iter().position(|c| c.name == get(name)) else { continue };
        let Ok(mut m) = parse_missing(&get(missing)) else { return false };
        if get(blank) == "valid answer" {
            m.blank = BlankRule::Valid;
        }
        let lv = if get(level).is_empty() { None } else { match parse_level(&get(level)) { Ok(l) => Some(l), Err(_) => return false } };
        found.push((ci, get(label), lv, m, r.clone()));
    }
    for (ci, label, lv, m, r) in found {
        let get = |k: Option<usize>| k.and_then(|k| r.get(k).cloned()).unwrap_or_default();
        let c = &mut columns[ci];
        c.label = label;
        c.level = lv.or(c.level);
        let numeric = matches!(c.data, ColumnData::Num(_));
        c.missing = m;
        for code in &mut c.missing.codes {
            if !numeric {
                code.value = Scalar::Text(code.value.display());
            }
        }
        c.scale.scales = get(scales).split(';').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
        c.scale.reversed = get(reversed) == "yes";
        c.scale.min = get(min).parse().ok();
        c.scale.max = get(max).parse().ok();
    }
    if let Ok(vl) = wb.worksheet_range("Value labels") {
        for r in vl.rows().skip(1) {
            let (Some(var), Some(value), Some(label)) = (r.first(), r.get(1), r.get(2)) else { continue };
            let Some(c) = columns.iter_mut().find(|c| c.name == cell_text(var)) else { continue };
            let value = match (value, &c.data) {
                (Data::Float(f), ColumnData::Num(_)) => Scalar::Num(*f),
                (Data::Int(i), ColumnData::Num(_)) => Scalar::Num(*i as f64),
                (v, _) => Scalar::Text(cell_text(v)),
            };
            if !c.value_labels.iter().any(|l| l.value == value) {
                c.value_labels.push(ValueLabel { value, label: cell_text(label) });
            }
        }
    }
    true
}
