//! Steps that change the shape of the data: stacking repeated variables into rows (wide to long), unstacking rows
//! into variables (long to wide), and merging columns from another file.
//!
//! Each keeps track of the source row every output row came from, never drops a row without saying so, and stops
//! with the reason when its inputs do not fit, instead of guessing.

use crate::model::*;
use crate::steps::{check_new_name, col_idx, event, flag_var, join_and, Outcome};
use crate::table::{convert, RawColumn};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StackGroup {
    /// The name of the stacked variable.
    pub name: String,
    #[serde(default)]
    pub label: String,
    /// The variables that become its rows, in position order.
    pub vars: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeKey {
    /// The variable in this data.
    pub var: String,
    /// The column in the file to merge.
    pub column: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeColumn {
    pub column: String,
    /// The new variable's name.
    pub name: String,
    #[serde(default)]
    pub label: String,
    pub var_type: VarType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_format: Option<String>,
}

fn cell_key(c: &Column, r: usize) -> String {
    match c.data.get(r) {
        CellRef::Sys => String::new(),
        CellRef::Num(x) => fmt_num(x),
        CellRef::Text(t) => t.to_string(),
    }
}

/// Repeats or picks rows: output row `i` is input row `idx[i]`.
fn take_rows(c: &Column, idx: &[usize]) -> Column {
    let data = match &c.data {
        ColumnData::Num(v) => ColumnData::Num(idx.iter().map(|&r| v[r]).collect()),
        ColumnData::Text(v) => ColumnData::Text(idx.iter().map(|&r| v[r].clone()).collect()),
    };
    let mut reasons = BTreeMap::new();
    for (i, &r) in idx.iter().enumerate() {
        if let Some(x) = c.sys_reasons.get(&r) {
            reasons.insert(i, x.clone());
        }
    }
    Column { var: c.var.clone(), data, sys_reasons: reasons }
}

fn scalar_text(s: &Scalar) -> String {
    s.display()
}

/// Wide to long: each row becomes one row per position, with an index variable saying which position it holds.
pub fn stack(groups: &[StackGroup], index_name: &str, index_label: &str, index_values: &[Scalar], step: &str, creates: &[String], ds: &mut Dataset) -> Result<Outcome, String> {
    if groups.is_empty() {
        return Err("choose at least one group of variables to stack".into());
    }
    let k = groups[0].vars.len();
    if k < 2 {
        return Err("a group needs at least two variables to stack".into());
    }
    for g in groups {
        if g.vars.len() != k {
            return Err(format!("every group needs the same number of variables; \"{}\" has {} and \"{}\" has {}", groups[0].name, k, g.name, g.vars.len()));
        }
    }
    if index_values.len() != k {
        return Err(format!("give one index value for each of the {} positions", k));
    }
    let mut seen = Vec::new();
    for g in groups {
        for v in &g.vars {
            col_idx(ds, v)?;
            if seen.contains(v) {
                return Err(format!("`{}` is in more than one place", ds.col(v).map(|c| c.var.name.clone()).unwrap_or_default()));
            }
            seen.push(v.clone());
        }
    }
    check_new_name(ds, index_name)?;
    let mut new_names = vec![index_name.trim().to_lowercase()];
    for g in groups {
        // A stacked variable may take the name of one of its own variables, since they go.
        let own = g.vars.iter().any(|v| ds.col(v).is_some_and(|c| c.var.name.eq_ignore_ascii_case(g.name.trim())));
        if !own {
            check_new_name(ds, &g.name)?;
        }
        if g.name.trim().is_empty() || new_names.contains(&g.name.trim().to_lowercase()) {
            return Err(format!("the name `{}` is used twice", g.name.trim()));
        }
        new_names.push(g.name.trim().to_lowercase());
    }
    let n = ds.n_rows();
    let idx: Vec<usize> = (0..n).flat_map(|r| std::iter::repeat_n(r, k)).collect();
    let mut warnings = Vec::new();
    // Stacked variables, built before the originals go.
    let mut stacked: Vec<Column> = Vec::new();
    for (gi, g) in groups.iter().enumerate() {
        let cols: Vec<&Column> = g.vars.iter().map(|v| ds.col(v).unwrap()).collect();
        let t = cols[0].var.var_type;
        if let Some(c) = cols.iter().find(|c| c.var.var_type != t) {
            return Err(format!("`{}` is {} but `{}` is {}; a stacked variable needs one type", cols[0].var.name, t.word(), c.var.name, c.var.var_type.word()));
        }
        let differ: Vec<String> = cols.iter().skip(1).filter(|c| c.var.value_labels != cols[0].var.value_labels || c.var.missing != cols[0].var.missing).map(|c| c.var.name.clone()).collect();
        if !differ.is_empty() {
            warnings.push(format!("{} {} other value labels or missing codes than `{}`; the stacked variable `{}` takes those of `{}`.", join_and(&differ.iter().map(|d| format!("`{}`", d)).collect::<Vec<_>>()), if differ.len() == 1 { "has" } else { "have" }, cols[0].var.name, g.name.trim(), cols[0].var.name));
        }
        let mut reasons = BTreeMap::new();
        let data = match t {
            VarType::Numeric => {
                let mut v = Vec::with_capacity(n * k);
                for r in 0..n {
                    for (j, c) in cols.iter().enumerate() {
                        v.push(match c.data.get(r) {
                            CellRef::Num(x) => x,
                            _ => f64::NAN,
                        });
                        if let Some(x) = c.sys_reasons.get(&r) {
                            reasons.insert(r * k + j, x.clone());
                        }
                    }
                }
                ColumnData::Num(v)
            }
            _ => {
                let mut v = Vec::with_capacity(n * k);
                for r in 0..n {
                    for (j, c) in cols.iter().enumerate() {
                        v.push(match c.data.get(r) {
                            CellRef::Text(x) => Some(x.to_string()),
                            CellRef::Num(x) => Some(fmt_num(x)),
                            CellRef::Sys => None,
                        });
                        if let Some(x) = c.sys_reasons.get(&r) {
                            reasons.insert(r * k + j, x.clone());
                        }
                    }
                }
                ColumnData::Text(v)
            }
        };
        let mut var = cols[0].var.clone();
        var.id = creates[gi + 1].clone();
        var.name = g.name.trim().to_string();
        var.original_name = var.name.clone();
        var.label = if g.label.is_empty() { cols[0].var.label.clone() } else { g.label.clone() };
        var.origin = Origin::Derived { step: step.into() };
        var.history.clear();
        var.notes.clear();
        var.scale.reversed = false;
        let names: Vec<String> = cols.iter().map(|c| format!("`{}`", c.var.name)).collect();
        event(&mut var, step, format!("Stacked from {} into one row per position; `{}` says which.", join_and(&names), index_name.trim()));
        stacked.push(Column { var, data, sys_reasons: reasons });
    }
    let all_num = index_values.iter().all(|s| matches!(s, Scalar::Num(_)));
    let mut ivar = Variable::new(&creates[0], index_name.trim(), if all_num { VarType::Numeric } else { VarType::Text }, Origin::Derived { step: step.into() });
    ivar.label = index_label.to_string();
    ivar.level = if all_num { Level::Ordinal } else { Level::Nominal };
    for (j, v) in index_values.iter().enumerate() {
        let from: Vec<String> = groups.iter().map(|g| format!("`{}`", ds.col(&g.vars[j]).unwrap().var.name)).collect();
        if all_num {
            ivar.value_labels.push(ValueLabel { value: v.clone(), label: format!("From {}", join_and(&from)) });
        }
    }
    event(&mut ivar, step, format!("Which position each stacked row holds: {}.", index_values.iter().map(scalar_text).collect::<Vec<_>>().join(", ")));
    let idata = if all_num {
        ColumnData::Num((0..n).flat_map(|_| index_values.iter().map(|s| s.as_f64().unwrap())).collect())
    } else {
        ColumnData::Text((0..n).flat_map(|_| index_values.iter().map(|s| Some(scalar_text(s)))).collect())
    };
    // Every other variable repeats on each of a row's new rows.
    let removed: Vec<String> = seen.iter().map(|v| ds.col(v).unwrap().var.name.clone()).collect();
    let mut columns: Vec<Column> = ds.columns.iter().filter(|c| !seen.contains(&c.var.id)).map(|c| take_rows(c, &idx)).collect();
    columns.push(Column { var: ivar, data: idata, sys_reasons: BTreeMap::new() });
    columns.extend(stacked);
    let rows: Vec<usize> = idx.iter().map(|&r| ds.rows[r]).collect();
    ds.columns = columns;
    ds.rows = rows;
    Ok(Outcome {
        summary: format!(
            "Stacked {} into {}: each of the {} rows became {} rows, {} in all, with `{}` saying which position each holds. The stacked variables replace {}.",
            if groups.len() == 1 { "one group" } else { "the groups" },
            join_and(&groups.iter().map(|g| format!("`{}`", g.name.trim())).collect::<Vec<_>>()),
            n,
            k,
            n * k,
            index_name.trim(),
            join_and(&removed.iter().map(|r| format!("`{}`", r)).collect::<Vec<_>>())
        ),
        values_changed: 0,
        rows_affected: n * k,
        rows_removed: 0,
        warnings,
    })
}

/// The name an unstacked variable gets: the value variable's name and the level, joined by an underscore.
pub fn unstacked_name(value: &str, level: &Scalar) -> String {
    let l: String = scalar_text(level).chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
    format!("{}_{}", value, l.trim_matches('_'))
}

/// Long to wide: one row for each combination of the ID variables, with one variable per value variable and level.
pub fn unstack(ids: &[String], index: &str, levels: &[Scalar], values: &[String], carry: &[String], step: &str, creates: &[String], ds: &mut Dataset) -> Result<Outcome, String> {
    if ids.is_empty() {
        return Err("choose the variables that identify a respondent".into());
    }
    if values.is_empty() {
        return Err("choose at least one variable to spread into columns".into());
    }
    if levels.is_empty() {
        return Err("list the index values to make columns for".into());
    }
    for v in ids.iter().chain(values).chain(carry).chain(std::iter::once(&index.to_string())) {
        col_idx(ds, v)?;
    }
    let ic = ds.col(index).unwrap().clone();
    let level_keys: Vec<String> = levels.iter().map(scalar_text).collect();
    let n = ds.n_rows();
    // Groups in order of first appearance.
    let mut group_of: HashMap<Vec<String>, usize> = HashMap::new();
    let mut first_row: Vec<usize> = Vec::new();
    let mut cell: Vec<Vec<Option<usize>>> = Vec::new();
    let mut unknown: Vec<String> = Vec::new();
    let mut blank_index = 0usize;
    for r in 0..n {
        let key: Vec<String> = ids.iter().map(|id| cell_key(ds.col(id).unwrap(), r)).collect();
        let g = *group_of.entry(key.clone()).or_insert_with(|| {
            first_row.push(r);
            cell.push(vec![None; levels.len()]);
            first_row.len() - 1
        });
        if ic.kind(r) != CellKind::Valid {
            blank_index += 1;
            continue;
        }
        let lv = cell_key(&ic, r);
        match level_keys.iter().position(|l| *l == lv) {
            Some(j) => {
                if let Some(prev) = cell[g][j] {
                    return Err(format!(
                        "rows {} and {} have the same {} and the same `{}` ({}); each combination may appear once",
                        ds.rows[prev],
                        ds.rows[r],
                        if ids.len() == 1 { format!("`{}`", ds.col(&ids[0]).unwrap().var.name) } else { "identifiers".to_string() },
                        ic.var.name,
                        lv
                    ));
                }
                cell[g][j] = Some(r);
            }
            None => {
                if !unknown.contains(&lv) {
                    unknown.push(lv);
                }
            }
        }
    }
    if !unknown.is_empty() {
        return Err(format!("`{}` has values that are not in the list: {}; add them or recode them first", ic.var.name, unknown.iter().take(8).cloned().collect::<Vec<_>>().join(", ")));
    }
    if blank_index > 0 {
        return Err(format!("{} row{} no value in `{}`, so it is not clear which column {} belong{} in; recode or flag {} first", blank_index, if blank_index == 1 { " has" } else { "s have" }, ic.var.name, if blank_index == 1 { "it" } else { "they" }, if blank_index == 1 { "s" } else { "" }, if blank_index == 1 { "it" } else { "them" }));
    }
    // Carried variables must hold one value per respondent.
    for c in carry {
        let col = ds.col(c).unwrap();
        for (g, row) in cell.iter().enumerate() {
            let first = cell_key(col, first_row[g]);
            if let Some(r) = row.iter().flatten().find(|&&r| cell_key(col, r) != first) {
                return Err(format!("`{}` differs within one respondent (rows {} and {}); it cannot be carried into one row", col.var.name, ds.rows[first_row[g]], ds.rows[*r]));
            }
        }
    }
    let names: Vec<String> = values.iter().flat_map(|v| levels.iter().map(move |l| (v, l))).map(|(v, l)| unstacked_name(&ds.col(v).unwrap().var.name, l)).collect();
    let keep: Vec<&String> = ids.iter().chain(carry).collect();
    for nm in &names {
        if ds.columns.iter().any(|c| c.var.name.eq_ignore_ascii_case(nm) && keep.contains(&&c.var.id)) {
            return Err(format!("a variable named `{}` already exists", nm));
        }
    }
    let gcount = first_row.len();
    let mut columns: Vec<Column> = Vec::new();
    for id in ids.iter().chain(carry) {
        columns.push(take_rows(ds.col(id).unwrap(), &first_row));
    }
    let mut k = 0;
    for v in values {
        let src = ds.col(v).unwrap();
        for (j, l) in levels.iter().enumerate() {
            let pick: Vec<Option<usize>> = cell.iter().map(|row| row[j]).collect();
            let data = match &src.data {
                ColumnData::Num(x) => ColumnData::Num(pick.iter().map(|p| p.map(|r| x[r]).unwrap_or(f64::NAN)).collect()),
                ColumnData::Text(x) => ColumnData::Text(pick.iter().map(|p| p.and_then(|r| x[r].clone())).collect()),
            };
            let mut reasons = BTreeMap::new();
            for (g, p) in pick.iter().enumerate() {
                match p {
                    Some(r) => {
                        if let Some(x) = src.sys_reasons.get(r) {
                            reasons.insert(g, x.clone());
                        }
                    }
                    None => {
                        reasons.insert(g, format!("No row with `{}` = {}.", ic.var.name, scalar_text(l)));
                    }
                }
            }
            let mut var = src.var.clone();
            var.id = creates[k].clone();
            var.name = names[k].clone();
            var.original_name = var.name.clone();
            var.label = format!("{} ({} = {})", if src.var.label.is_empty() { &src.var.name } else { &src.var.label }, ic.var.name, scalar_text(l));
            var.origin = Origin::Derived { step: step.into() };
            var.history.clear();
            var.notes.clear();
            event(&mut var, step, format!("`{}` from the rows where `{}` is {}; blank where a respondent has no such row.", src.var.name, ic.var.name, scalar_text(l)));
            columns.push(Column { var, data, sys_reasons: reasons });
            k += 1;
        }
    }
    let dropped: Vec<String> = ds.columns.iter().filter(|c| !ids.contains(&c.var.id) && !carry.contains(&c.var.id) && c.var.id != index && !values.contains(&c.var.id)).map(|c| format!("`{}`", c.var.name)).collect();
    let rows: Vec<usize> = first_row.iter().map(|&r| ds.rows[r]).collect();
    let summary = format!(
        "Unstacked {} rows into {} rows, one for each {}, with {} new variable{} ({}). Not carried into the new rows: {}.",
        n,
        gcount,
        if ids.len() == 1 { format!("`{}`", ds.col(&ids[0]).unwrap().var.name) } else { "combination of the identifiers".to_string() },
        names.len(),
        if names.len() == 1 { "" } else { "s" },
        join_and(&names.iter().map(|x| format!("`{}`", x)).collect::<Vec<_>>()),
        if dropped.is_empty() { "none".to_string() } else { join_and(&dropped) }
    );
    ds.columns = columns;
    ds.rows = rows;
    Ok(Outcome { summary, values_changed: 0, rows_affected: gcount, rows_removed: n - gcount, warnings: Vec::new() })
}

/// The key a raw cell of the file to merge gives, read the way this data's key variable reads.
fn raw_key(c: &RawColumn, r: usize, numeric: bool) -> Option<String> {
    let s = match c.data.get(r) {
        CellRef::Sys => return None,
        CellRef::Num(x) => fmt_num(x),
        CellRef::Text(t) => t.trim().to_string(),
    };
    if s.is_empty() {
        return None;
    }
    if numeric {
        s.parse::<f64>().ok().filter(|x| x.is_finite()).map(fmt_num).or(Some(s))
    } else {
        Some(s)
    }
}

/// How a merge would go, for the preview and the step summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MergeCheck {
    pub rows: usize,
    pub matched_rows: usize,
    pub unmatched_rows: usize,
    pub unmatched_examples: Vec<String>,
    pub file_rows: usize,
    /// Keys in the file that match no row here.
    pub file_unmatched_keys: usize,
    pub file_unmatched_examples: Vec<String>,
    /// Keys that appear more than once in the file and match rows here.
    pub repeated_keys: usize,
    /// Rows here whose key appears more than once in the file.
    #[serde(default)]
    pub repeated_rows: usize,
    /// Rows the merge would add by repeating rows for repeated keys.
    pub extra_rows: usize,
}

/// Merges columns from a file into the data, matching rows on key variables. Every row is kept; rows with no match
/// get blanks and are marked in a flag variable, so removing them is a separate step.
#[allow(clippy::too_many_arguments)]
pub fn merge(file: &str, file_name: &str, keys: &[MergeKey], columns: &[MergeColumn], flag_name: &str, allow_repeats: bool, step: &str, creates: &[String], ds: &mut Dataset) -> Result<Outcome, String> {
    let (check, out_rows, picks, cols) = merge_plan(file, file_name, keys, columns, flag_name, ds)?;
    if check.extra_rows > 0 && !allow_repeats {
        return Err(format!(
            "{} key{} in {} appear{} more than once, so {} row{} here would be repeated ({} extra row{}); allow repeated rows or remove the repeats from the file first",
            check.repeated_keys,
            if check.repeated_keys == 1 { "" } else { "s" },
            file_name,
            if check.repeated_keys == 1 { "s" } else { "" },
            check.repeated_rows,
            if check.repeated_rows == 1 { "" } else { "s" },
            check.extra_rows,
            if check.extra_rows == 1 { "" } else { "s" }
        ));
    }
    let key_names: Vec<String> = keys.iter().map(|k| format!("`{}`", ds.col(&k.var).map(|c| c.var.name.clone()).unwrap_or_default())).collect();
    let mut new_cols: Vec<Column> = ds.columns.iter().map(|c| take_rows(c, &out_rows)).collect();
    for (k, (mc, (data, reasons))) in columns.iter().zip(cols).enumerate() {
        let raw = ds.lookups.get(file).unwrap().columns.iter().find(|c| c.name == mc.column).unwrap();
        let mut var = Variable::new(&creates[k], mc.name.trim(), mc.var_type, Origin::Derived { step: step.into() });
        var.label = if mc.label.is_empty() { raw.label.clone() } else { mc.label.clone() };
        if mc.var_type == VarType::Numeric {
            var.value_labels = raw.value_labels.clone();
            var.missing = raw.missing.clone();
        }
        if let Some(l) = raw.level {
            var.level = l;
        } else if mc.var_type != VarType::Numeric {
            var.level = Level::Nominal;
        }
        event(&mut var, step, format!("From column `{}` of {}, matched on {}; blank where no row of the file matches.", mc.column, file_name, join_and(&key_names)));
        let picked = match &data {
            ColumnData::Num(x) => ColumnData::Num(picks.iter().map(|p| p.map(|r| x[r]).unwrap_or(f64::NAN)).collect()),
            ColumnData::Text(x) => ColumnData::Text(picks.iter().map(|p| p.and_then(|r| x[r].clone())).collect()),
        };
        let mut rs = BTreeMap::new();
        for (i, p) in picks.iter().enumerate() {
            match p {
                Some(r) => {
                    if let Some(x) = reasons.get(r) {
                        rs.insert(i, x.clone());
                    }
                }
                None => {
                    rs.insert(i, format!("No matching row in {}.", file_name));
                }
            }
        }
        new_cols.push(Column { var, data: picked, sys_reasons: rs });
    }
    let fv = flag_var(&creates[columns.len()], flag_name, &format!("No matching row in {}", file_name), step, format!("1 for rows that found no matching row in {} on {}, 0 for rows that did.", file_name, join_and(&key_names)));
    new_cols.push(Column { var: fv, data: ColumnData::Num(picks.iter().map(|p| if p.is_some() { 0.0 } else { 1.0 }).collect()), sys_reasons: BTreeMap::new() });
    let rows: Vec<usize> = out_rows.iter().map(|&r| ds.rows[r]).collect();
    ds.columns = new_cols;
    ds.rows = rows;
    let mut warnings = Vec::new();
    if check.file_unmatched_keys > 0 {
        warnings.push(format!(
            "{} key{} in {} matched no row here (for example {}).",
            check.file_unmatched_keys,
            if check.file_unmatched_keys == 1 { "" } else { "s" },
            file_name,
            check.file_unmatched_examples.join(", ")
        ));
    }
    Ok(Outcome {
        summary: format!(
            "Merged {} from {} on {}: {} of {} rows found a match{}; {} row{} found none and {} flagged in `{}`.{}",
            join_and(&columns.iter().map(|c| format!("`{}`", c.name.trim())).collect::<Vec<_>>()),
            file_name,
            join_and(&key_names),
            check.matched_rows,
            check.rows,
            if check.extra_rows > 0 { format!(", and {} rows were repeated for keys that appear more than once in the file", check.extra_rows) } else { String::new() },
            check.unmatched_rows,
            if check.unmatched_rows == 1 { "" } else { "s" },
            if check.unmatched_rows == 1 { "is" } else { "are" },
            flag_name.trim(),
            if check.file_unmatched_keys > 0 { format!(" {} key{} in the file matched no row here.", check.file_unmatched_keys, if check.file_unmatched_keys == 1 { "" } else { "s" }) } else { String::new() }
        ),
        values_changed: 0,
        rows_affected: check.matched_rows,
        rows_removed: 0,
        warnings,
    })
}

type Converted = (ColumnData, BTreeMap<usize, String>);

/// Matches the rows and converts the file's columns. Returns the check, the input row of each output row, the file
/// row each output row takes its values from, and the converted columns.
#[allow(clippy::type_complexity)]
fn merge_plan(file: &str, file_name: &str, keys: &[MergeKey], columns: &[MergeColumn], flag_name: &str, ds: &Dataset) -> Result<(MergeCheck, Vec<usize>, Vec<Option<usize>>, Vec<Converted>), String> {
    let table = ds.lookups.get(file).ok_or_else(|| format!("the file to merge, {}, is not in the project", file_name))?;
    if keys.is_empty() {
        return Err("choose at least one key to match rows on".into());
    }
    if columns.is_empty() {
        return Err("choose at least one column to bring in".into());
    }
    let mut key_cols: Vec<(&Column, &RawColumn)> = Vec::new();
    for k in keys {
        let c = ds.col(&k.var).ok_or_else(|| format!("variable {} is not in the data", k.var))?;
        let rc = table.columns.iter().find(|x| x.name == k.column).ok_or_else(|| format!("{} has no column named `{}`", file_name, k.column))?;
        key_cols.push((c, rc));
    }
    check_new_name(ds, flag_name)?;
    let mut new_names: Vec<String> = vec![flag_name.trim().to_lowercase()];
    let mut converted = Vec::new();
    for mc in columns {
        check_new_name(ds, &mc.name)?;
        if new_names.contains(&mc.name.trim().to_lowercase()) {
            return Err(format!("the name `{}` is used twice", mc.name.trim()));
        }
        new_names.push(mc.name.trim().to_lowercase());
        let rc = table.columns.iter().find(|x| x.name == mc.column).ok_or_else(|| format!("{} has no column named `{}`", file_name, mc.column))?;
        let (data, found, bad, reasons) = convert(rc, mc.var_type, mc.date_format.as_deref());
        if found != mc.var_type {
            return Err(format!(
                "column `{}` of {} should hold {} but has values that are not ({}); check the file or change the type",
                mc.column,
                file_name,
                mc.var_type.word(),
                bad.join(", ")
            ));
        }
        converted.push((data, reasons));
    }
    // Index the file's rows by key.
    let mut by_key: HashMap<Vec<String>, Vec<usize>> = HashMap::new();
    for r in 0..table.n_rows {
        let key: Option<Vec<String>> = key_cols.iter().map(|(c, rc)| raw_key(rc, r, c.var.var_type == VarType::Numeric)).collect();
        if let Some(k) = key {
            by_key.entry(k).or_default().push(r);
        }
    }
    let n = ds.n_rows();
    let mut check = MergeCheck { rows: n, file_rows: table.n_rows, ..Default::default() };
    let mut out_rows = Vec::with_capacity(n);
    let mut picks = Vec::with_capacity(n);
    let mut used: std::collections::HashSet<Vec<String>> = Default::default();
    let mut repeated: std::collections::HashSet<Vec<String>> = Default::default();
    for r in 0..n {
        let key: Option<Vec<String>> = key_cols.iter().map(|(c, _)| if c.kind(r) == CellKind::Valid { Some(cell_key(c, r)) } else { None }).collect();
        let matches = key.as_ref().and_then(|k| by_key.get(k));
        match matches {
            Some(ms) => {
                check.matched_rows += 1;
                let k = key.unwrap();
                if ms.len() > 1 {
                    check.repeated_rows += 1;
                    check.extra_rows += ms.len() - 1;
                    repeated.insert(k.clone());
                }
                used.insert(k);
                for m in ms {
                    out_rows.push(r);
                    picks.push(Some(*m));
                }
            }
            None => {
                check.unmatched_rows += 1;
                if check.unmatched_examples.len() < 5 {
                    check.unmatched_examples.push(key.map(|k| k.join(" / ")).unwrap_or_else(|| format!("row {} (no key)", ds.rows[r])));
                }
                out_rows.push(r);
                picks.push(None);
            }
        }
    }
    check.repeated_keys = repeated.len();
    let mut unmatched: Vec<&Vec<String>> = by_key.keys().filter(|k| !used.contains(*k)).collect();
    unmatched.sort();
    check.file_unmatched_keys = unmatched.len();
    check.file_unmatched_examples = unmatched.iter().take(5).map(|k| k.join(" / ")).collect();
    Ok((check, out_rows, picks, converted))
}

/// What a merge would do, without changing anything: matched and unmatched rows on each side, and repeated rows.
pub fn merge_check(file: &str, file_name: &str, keys: &[MergeKey], columns: &[MergeColumn], flag_name: &str, ds: &Dataset) -> Result<MergeCheck, String> {
    merge_plan(file, file_name, keys, columns, flag_name, ds).map(|x| x.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::RawTable;

    fn ds() -> Dataset {
        let mut id = Variable::new("v1", "pid", VarType::Text, Origin::Source);
        id.role = Role::Identifier;
        let mut a1 = Variable::new("v2", "score_1", VarType::Numeric, Origin::Source);
        a1.missing.codes.push(MissingCode { value: Scalar::Num(99.0), meaning: None });
        let a2 = Variable::new("v3", "score_2", VarType::Numeric, Origin::Source);
        let g = Variable::new("v4", "group", VarType::Numeric, Origin::Source);
        Dataset {
            columns: vec![
                Column { var: id, data: ColumnData::Text(vec![Some("a".into()), Some("b".into()), Some("c".into())]), sys_reasons: Default::default() },
                Column { var: a1, data: ColumnData::Num(vec![1.0, 99.0, f64::NAN]), sys_reasons: Default::default() },
                Column { var: a2, data: ColumnData::Num(vec![4.0, 5.0, 6.0]), sys_reasons: Default::default() },
                Column { var: g, data: ColumnData::Num(vec![1.0, 2.0, 1.0]), sys_reasons: Default::default() },
            ],
            rows: vec![1, 2, 3],
            lookups: Default::default(),
        }
    }

    fn shown(c: &Column) -> Vec<String> {
        (0..c.data.len()).map(|r| cell_key(c, r)).collect()
    }

    #[test]
    fn stack_then_unstack_gives_the_data_back() {
        let mut d = ds();
        let g = vec![StackGroup { name: "score".into(), label: "Score".into(), vars: vec!["v2".into(), "v3".into()] }];
        let out = stack(&g, "time", "Time point", &[Scalar::Num(1.0), Scalar::Num(2.0)], "s1", &["s1.1".into(), "s1.2".into()], &mut d).unwrap();
        assert_eq!(d.n_rows(), 6);
        assert_eq!(d.rows, vec![1, 1, 2, 2, 3, 3]);
        assert_eq!(shown(d.by_name("pid").unwrap()), vec!["a", "a", "b", "b", "c", "c"]);
        assert_eq!(shown(d.by_name("time").unwrap()), vec!["1", "2", "1", "2", "1", "2"]);
        assert_eq!(shown(d.by_name("score").unwrap()), vec!["1", "4", "99", "5", "", "6"]);
        // The declared code stays declared.
        assert_eq!(d.by_name("score").unwrap().kind(2), CellKind::DeclaredMissing);
        assert!(d.by_name("score_1").is_none());
        assert!(out.summary.contains("6 in all"), "{}", out.summary);

        let out = unstack(&["v1".into()], "s1.1", &[Scalar::Num(1.0), Scalar::Num(2.0)], &["s1.2".into()], &["v4".into()], "s2", &["s2.1".into(), "s2.2".into()], &mut d).unwrap();
        assert_eq!(d.n_rows(), 3);
        assert_eq!(d.rows, vec![1, 2, 3]);
        assert_eq!(shown(d.by_name("score_1").unwrap()), vec!["1", "99", ""]);
        assert_eq!(shown(d.by_name("score_2").unwrap()), vec!["4", "5", "6"]);
        assert_eq!(shown(d.by_name("group").unwrap()), vec!["1", "2", "1"]);
        assert_eq!(out.rows_removed, 3);
        // The index and the spread variable are not named as left behind.
        assert!(out.summary.ends_with("Not carried into the new rows: none."), "{}", out.summary);
    }

    #[test]
    fn unstack_stops_on_repeats_unknown_levels_and_varying_carried_values() {
        let d = ds();
        // `group` has a 2 that is not in the list.
        let e = unstack(&["v1".into()], "v4", &[Scalar::Num(1.0)], &["v3".into()], &[], "s1", &["s1.1".into()], &mut d.clone()).unwrap_err();
        assert!(e.contains("not in the list"), "{}", e);
        // Long data: respondent a has two rows.
        let mut long = d.clone();
        long.columns[0].data = ColumnData::Text(vec![Some("a".into()), Some("a".into()), Some("b".into())]);
        let e = unstack(&["v1".into()], "v4", &[Scalar::Num(1.0), Scalar::Num(2.0)], &["v2".into()], &["v3".into()], "s1", &["s1.1".into(), "s1.2".into()], &mut long.clone()).unwrap_err();
        assert!(e.contains("cannot be carried"), "{}", e);
        let mut rep = long.clone();
        rep.columns[3].data = ColumnData::Num(vec![1.0, 1.0, 2.0]);
        let e = unstack(&["v1".into()], "v4", &[Scalar::Num(1.0), Scalar::Num(2.0)], &["v3".into()], &[], "s1", &["s1.1".into(), "s1.2".into()], &mut rep).unwrap_err();
        assert!(e.contains("may appear once"), "{}", e);
    }

    fn with_file(d: &mut Dataset, rows: &[(&str, &str)]) {
        let t = RawTable {
            columns: vec![
                RawColumn::text("person", rows.iter().map(|r| Some(r.0.to_string())).collect()),
                RawColumn::text("dept", rows.iter().map(|r| Some(r.1.to_string())).collect()),
            ],
            n_rows: rows.len(),
            ..Default::default()
        };
        let mut m = BTreeMap::new();
        m.insert("m1".to_string(), t);
        d.lookups = std::sync::Arc::new(m);
    }

    fn cols() -> Vec<MergeColumn> {
        vec![MergeColumn { column: "dept".into(), name: "dept".into(), label: String::new(), var_type: VarType::Text, date_format: None }]
    }

    #[test]
    fn merge_keeps_every_row_and_flags_the_unmatched() {
        let mut d = ds();
        with_file(&mut d, &[("a", "Sales"), ("c", "Finance"), ("z", "Legal")]);
        let keys = vec![MergeKey { var: "v1".into(), column: "person".into() }];
        let chk = merge_check("m1", "staff.csv", &keys, &cols(), "no_match", &d).unwrap();
        assert_eq!((chk.matched_rows, chk.unmatched_rows, chk.file_unmatched_keys, chk.extra_rows), (2, 1, 1, 0));
        let out = merge("m1", "staff.csv", &keys, &cols(), "no_match", false, "s1", &["s1.1".into(), "s1.2".into()], &mut d).unwrap();
        assert_eq!(shown(d.by_name("dept").unwrap()), vec!["Sales", "", "Finance"]);
        assert_eq!(shown(d.by_name("no_match").unwrap()), vec!["0", "1", "0"]);
        assert!(out.warnings[0].contains("z"));
        assert_eq!(d.n_rows(), 3);
    }

    #[test]
    fn repeated_keys_stop_unless_allowed() {
        let mut d = ds();
        with_file(&mut d, &[("a", "Sales"), ("a", "Support"), ("b", "Finance")]);
        let keys = vec![MergeKey { var: "v1".into(), column: "person".into() }];
        let e = merge("m1", "staff.csv", &keys, &cols(), "no_match", false, "s1", &["s1.1".into(), "s1.2".into()], &mut d.clone()).unwrap_err();
        // Row "a" is the only row here whose key repeats; "b" matches once and "c" not at all.
        assert!(e.contains("1 key in staff.csv appears more than once, so 1 row here would be repeated (1 extra row);"), "{}", e);
        merge("m1", "staff.csv", &keys, &cols(), "no_match", true, "s1", &["s1.1".into(), "s1.2".into()], &mut d).unwrap();
        assert_eq!(d.rows, vec![1, 1, 2, 3]);
        assert_eq!(shown(d.by_name("dept").unwrap()), vec!["Sales", "Support", "Finance", ""]);
    }

    #[test]
    fn numeric_keys_match_however_the_file_writes_them() {
        let mut d = ds();
        with_file(&mut d, &[("1.0", "One"), ("2", "Two")]);
        let keys = vec![MergeKey { var: "v4".into(), column: "person".into() }];
        merge("m1", "f.csv", &keys, &cols(), "nm", false, "s1", &["s1.1".into(), "s1.2".into()], &mut d).unwrap();
        assert_eq!(shown(d.by_name("dept").unwrap()), vec!["One", "Two", "One"]);
    }
}
