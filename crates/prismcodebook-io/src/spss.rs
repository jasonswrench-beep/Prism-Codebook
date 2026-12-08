//! SPSS system files (.sav, and .zsav for reading), written for Prism Codebook from the published description of the
//! format. Carried in both directions: variable names (long names), variable labels, value labels (short and long
//! strings), missing-value declarations (discrete codes and ranges), measurement levels, print formats (decimals),
//! dates, and very long strings. Prism Codebook's own variable IDs, scale membership, reverse flags and notes travel
//! as variable attributes, so a file written here and read back loses none of them.

use prismcodebook_core::model::*;
use prismcodebook_core::table::{RawColumn, RawTable};
use std::collections::BTreeMap;

const SYSMIS: f64 = -f64::MAX;
/// Seconds from the SPSS epoch (14 October 1582) to 1 January 1970.
const EPOCH_OFFSET_DAYS: i64 = 141_428;

// ---------------------------------------------------------------- dates

pub(crate) fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub(crate) fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// ISO date text to SPSS seconds.
pub fn iso_to_spss(s: &str) -> Option<f64> {
    let p: Vec<&str> = s.split('-').collect();
    if p.len() != 3 {
        return None;
    }
    let (y, m, d) = (p[0].parse::<i64>().ok()?, p[1].parse::<i64>().ok()?, p[2].parse::<i64>().ok()?);
    Some(((days_from_civil(y, m, d) + EPOCH_OFFSET_DAYS) * 86_400) as f64)
}

fn spss_to_iso(secs: f64) -> (String, bool) {
    let days = (secs / 86_400.0).floor();
    let rem = secs - days * 86_400.0;
    let (y, m, d) = civil_from_days(days as i64 - EPOCH_OFFSET_DAYS);
    if rem == 0.0 {
        (format!("{:04}-{:02}-{:02}", y, m, d), true)
    } else {
        let r = rem.round() as i64;
        (format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", y, m, d, r / 3600, (r / 60) % 60, r % 60), false)
    }
}

// ---------------------------------------------------------------- reading

struct Rd<'a> {
    b: &'a [u8],
    pos: usize,
    be: bool,
}

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.pos + n > self.b.len() {
            return Err("the file ends early; it may be damaged or not an SPSS data file".into());
        }
        let s = &self.b[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    fn i32(&mut self) -> Result<i32, String> {
        let s: [u8; 4] = self.take(4)?.try_into().unwrap();
        Ok(if self.be { i32::from_be_bytes(s) } else { i32::from_le_bytes(s) })
    }
    fn i64(&mut self) -> Result<i64, String> {
        let s: [u8; 8] = self.take(8)?.try_into().unwrap();
        Ok(if self.be { i64::from_be_bytes(s) } else { i64::from_le_bytes(s) })
    }
    fn f64(&mut self) -> Result<f64, String> {
        let s: [u8; 8] = self.take(8)?.try_into().unwrap();
        Ok(self.f64_of(s))
    }
    fn f64_of(&self, s: [u8; 8]) -> f64 {
        if self.be {
            f64::from_be_bytes(s)
        } else {
            f64::from_le_bytes(s)
        }
    }
    fn count(&mut self) -> Result<usize, String> {
        let n = self.i32()?;
        if n < 0 || n as usize > self.b.len() {
            return Err("the file has an impossible count; it may be damaged".into());
        }
        Ok(n as usize)
    }
}

#[derive(Debug, Clone)]
struct VarRec {
    width: i32,
    short: String,
    label: Option<Vec<u8>>,
    n_missing: i32,
    missing: Vec<[u8; 8]>,
    print: i32,
    /// Index of the first 8-byte slot of this variable in a case.
    slot: usize,
}

fn fmt_type(f: i32) -> i32 {
    (f >> 16) & 0xff
}
fn fmt_decimals(f: i32) -> u8 {
    (f & 0xff) as u8
}

fn is_date_fmt(t: i32) -> bool {
    matches!(t, 20 | 23 | 24 | 28 | 29 | 30 | 38 | 39)
}
fn is_datetime_fmt(t: i32) -> bool {
    matches!(t, 22 | 86)
}

fn decoder(name: &str) -> &'static encoding_rs::Encoding {
    encoding_rs::Encoding::for_label(name.trim().as_bytes()).unwrap_or(encoding_rs::WINDOWS_1252)
}

fn codepage(cp: i32) -> &'static encoding_rs::Encoding {
    match cp {
        65001 => encoding_rs::UTF_8,
        1 | 2 | 3 | 4 => encoding_rs::WINDOWS_1252,
        n => encoding_rs::Encoding::for_label(format!("windows-{}", n).as_bytes()).or_else(|| encoding_rs::Encoding::for_label(format!("cp{}", n).as_bytes())).unwrap_or(encoding_rs::WINDOWS_1252),
    }
}

fn text(enc: &'static encoding_rs::Encoding, b: &[u8]) -> String {
    let end = b.iter().rposition(|c| *c != b' ' && *c != 0).map(|i| i + 1).unwrap_or(0);
    enc.decode_without_bom_handling(&b[..end]).0.into_owned()
}

/// Reads an SPSS system file.
pub fn read_bytes(b: &[u8]) -> Result<RawTable, String> {
    if b.len() < 176 {
        return Err("the file is too short to be an SPSS data file".into());
    }
    let magic = &b[0..4];
    if magic != b"$FL2" && magic != b"$FL3" {
        return Err("the file is not an SPSS data file (.sav)".into());
    }
    let le = i32::from_le_bytes(b[64..68].try_into().unwrap());
    let be = !(le == 2 || le == 3);
    let mut r = Rd { b, pos: 64, be };
    let _layout = r.i32()?;
    let _nominal = r.i32()?;
    let compression = r.i32()?;
    let _weight = r.i32()?;
    let ncases = r.i32()?;
    let bias = r.f64()?;
    r.take(9 + 8)?;
    let file_label = r.take(64)?.to_vec();
    r.take(3)?;
    let mut vars: Vec<VarRec> = Vec::new();
    let mut slots = 0usize;
    // value labels by dictionary index (1-based slot number)
    let mut vlabels: Vec<(Vec<([u8; 8], Vec<u8>)>, Vec<usize>)> = Vec::new();
    let mut enc_name: Option<String> = None;
    let mut charcode: Option<i32> = None;
    let mut sysmis = SYSMIS;
    let mut highest = f64::MAX;
    let mut lowest = -f64::MAX;
    let mut measures: Vec<i32> = Vec::new();
    let mut long_names: Option<Vec<u8>> = None;
    let mut very_long: Option<Vec<u8>> = None;
    let mut long_labels: Option<Vec<u8>> = None;
    let mut long_missing: Option<Vec<u8>> = None;
    let mut attributes: Option<Vec<u8>> = None;
    let mut notes = Vec::new();
    loop {
        let rt = r.i32()?;
        match rt {
            2 => {
                let width = r.i32()?;
                let has_label = r.i32()?;
                let n_missing = r.i32()?;
                let print = r.i32()?;
                let _write = r.i32()?;
                let short = String::from_utf8_lossy(r.take(8)?).trim_end().to_string();
                let label = if has_label == 1 {
                    let n = r.count()?;
                    let l = r.take(n)?.to_vec();
                    r.take((4 - n % 4) % 4)?;
                    Some(l)
                } else {
                    None
                };
                let mut missing = Vec::new();
                for _ in 0..n_missing.unsigned_abs() {
                    missing.push(r.take(8)?.try_into().unwrap());
                }
                if width != -1 {
                    vars.push(VarRec { width, short, label, n_missing, missing, print, slot: slots });
                }
                slots += 1;
            }
            3 => {
                let n = r.count()?;
                let mut labels = Vec::with_capacity(n);
                for _ in 0..n {
                    let v: [u8; 8] = r.take(8)?.try_into().unwrap();
                    let len = r.take(1)?[0] as usize;
                    let l = r.take(len)?.to_vec();
                    r.take((8 - (len + 1) % 8) % 8)?;
                    labels.push((v, l));
                }
                if r.i32()? != 4 {
                    return Err("a value label record is not followed by its variable list".into());
                }
                let m = r.count()?;
                let mut idx = Vec::with_capacity(m);
                for _ in 0..m {
                    idx.push(r.i32()? as usize);
                }
                vlabels.push((labels, idx));
            }
            6 => {
                let n = r.count()?;
                r.take(n * 80)?;
            }
            7 => {
                let sub = r.i32()?;
                let size = r.count()?;
                let cnt = r.count()?;
                let data = r.take(size * cnt)?.to_vec();
                let mut d = Rd { b: &data, pos: 0, be };
                match sub {
                    3 if data.len() >= 32 => {
                        for _ in 0..7 {
                            d.i32()?;
                        }
                        charcode = Some(d.i32()?);
                    }
                    4 if data.len() >= 24 => {
                        sysmis = d.f64()?;
                        highest = d.f64()?;
                        lowest = d.f64()?;
                    }
                    11 => {
                        let per = if cnt % 3 == 0 && !vars.is_empty() && cnt / 3 == vars.len() { 3 } else { 2 };
                        for k in 0..cnt / per {
                            let mut e = Rd { b: &data, pos: k * per * 4, be };
                            measures.push(e.i32()?);
                        }
                    }
                    13 => long_names = Some(data),
                    14 => very_long = Some(data),
                    18 => attributes = Some(data),
                    20 => enc_name = Some(String::from_utf8_lossy(&data).to_string()),
                    21 => long_labels = Some(data),
                    22 => long_missing = Some(data),
                    _ => {}
                }
            }
            999 => {
                r.i32()?;
                break;
            }
            other => return Err(format!("the file has an unknown record type ({}); it may be damaged", other)),
        }
    }
    let enc = match (&enc_name, charcode) {
        (Some(n), _) => decoder(n),
        (None, Some(cp)) => codepage(cp),
        _ => encoding_rs::WINDOWS_1252,
    };
    // Long names.
    let mut names: Vec<String> = vars.iter().map(|v| v.short.clone()).collect();
    if let Some(ln) = &long_names {
        let s = enc.decode_without_bom_handling(ln).0.into_owned();
        for pair in s.split('\t') {
            if let Some((short, long)) = pair.split_once('=') {
                if let Some(i) = vars.iter().position(|v| v.short.eq_ignore_ascii_case(short.trim())) {
                    names[i] = long.trim_end_matches('\0').to_string();
                }
            }
        }
    }
    // Very long strings: (index of the first segment, full width).
    let mut vls: BTreeMap<usize, usize> = BTreeMap::new();
    if let Some(vl) = &very_long {
        let s = enc.decode_without_bom_handling(vl).0.into_owned();
        for pair in s.split(['\t', '\0']) {
            if let Some((short, w)) = pair.split_once('=') {
                if let (Some(i), Ok(w)) = (vars.iter().position(|v| v.short.eq_ignore_ascii_case(short.trim())), w.trim_end_matches('\0').trim().parse::<usize>()) {
                    vls.insert(i, w);
                }
            }
        }
    }
    // Logical variables: (first var record, width, segments).
    struct Logical {
        rec: usize,
        width: usize,
        segs: Vec<usize>,
    }
    let mut logical: Vec<Logical> = Vec::new();
    let mut i = 0;
    while i < vars.len() {
        if let Some(&w) = vls.get(&i) {
            let n = w.div_ceil(252);
            logical.push(Logical { rec: i, width: w, segs: (i..i + n).collect() });
            i += n;
        } else {
            logical.push(Logical { rec: i, width: vars[i].width.max(0) as usize, segs: vec![i] });
            i += 1;
        }
    }
    // Data words.
    let words_per_case = slots;
    let raw: Vec<u8> = match compression {
        0 => r.b[r.pos..].to_vec(),
        1 => decompress(&r.b[r.pos..], words_per_case, bias, be)?,
        2 => {
            let inflated = inflate_zsav(&r)?;
            decompress(&inflated, words_per_case, bias, be)?
        }
        c => return Err(format!("the file uses compression type {}, which Prism Codebook cannot read", c)),
    };
    let case_bytes = words_per_case * 8;
    if case_bytes == 0 {
        return Err("the file has no variables".into());
    }
    let n = if ncases >= 0 { (ncases as usize).min(raw.len() / case_bytes) } else { raw.len() / case_bytes };
    if ncases >= 0 && (ncases as usize) > raw.len() / case_bytes {
        notes.push(format!("The file says it has {} cases and holds {}; the cases present were read.", ncases, raw.len() / case_bytes));
    }
    let word = |case: usize, slot: usize| -> [u8; 8] { raw[case * case_bytes + slot * 8..case * case_bytes + slot * 8 + 8].try_into().unwrap() };
    let fnum = |w: [u8; 8]| if be { f64::from_be_bytes(w) } else { f64::from_le_bytes(w) };
    let mut columns = Vec::new();
    // slot index (1-based dictionary index) -> logical column
    let mut by_slot: BTreeMap<usize, usize> = BTreeMap::new();
    for (k, lg) in logical.iter().enumerate() {
        by_slot.insert(vars[lg.rec].slot + 1, k);
    }
    for lg in &logical {
        let v = &vars[lg.rec];
        let numeric = v.width == 0;
        let ftype = fmt_type(v.print);
        let mut col = RawColumn::text(&names[lg.rec], vec![]);
        col.label = v.label.as_ref().map(|l| text(enc, l)).unwrap_or_default();
        if numeric {
            let mut xs = Vec::with_capacity(n);
            for c in 0..n {
                let x = fnum(word(c, v.slot));
                xs.push(if x == sysmis || x.is_nan() { f64::NAN } else { x });
            }
            if is_date_fmt(ftype) || is_datetime_fmt(ftype) {
                let mut whole = true;
                let vals: Vec<Option<String>> = xs
                    .iter()
                    .map(|x| {
                        if x.is_nan() {
                            None
                        } else {
                            let (t, w) = spss_to_iso(*x);
                            whole &= w;
                            Some(t)
                        }
                    })
                    .collect();
                col.data = ColumnData::Text(vals);
                col.date = whole;
            } else {
                col.data = ColumnData::Num(xs);
                col.decimals = Some(fmt_decimals(v.print));
            }
        } else {
            let mut vals = Vec::with_capacity(n);
            for c in 0..n {
                let mut bytes: Vec<u8> = Vec::with_capacity(lg.width);
                let nseg = lg.segs.len();
                for (si, &seg) in lg.segs.iter().enumerate() {
                    let sv = &vars[seg];
                    let seg_width = sv.width.max(0) as usize;
                    let take = if nseg == 1 { seg_width } else if si + 1 < nseg { 252 } else { lg.width - 252 * (nseg - 1) };
                    let nwords = seg_width.div_ceil(8);
                    let mut sb = Vec::with_capacity(nwords * 8);
                    for wi in 0..nwords {
                        sb.extend_from_slice(&word(c, sv.slot + wi));
                    }
                    bytes.extend_from_slice(&sb[..take.min(sb.len())]);
                }
                let t = text(enc, &bytes);
                vals.push(if t.is_empty() { None } else { Some(t) });
            }
            col.data = ColumnData::Text(vals);
        }
        // Missing values.
        let mut decl = MissingDecl::default();
        if numeric && !col.date {
            let ms: Vec<f64> = v.missing.iter().map(|m| r.f64_of(*m)).collect();
            let fix = |x: f64| if x == lowest || x == -f64::MAX { f64::NEG_INFINITY } else if x == highest || x == f64::MAX { f64::INFINITY } else { x };
            match v.n_missing {
                1..=3 => decl.codes = ms.iter().map(|x| MissingCode { value: Scalar::Num(*x), meaning: None }).collect(),
                -2 | -3 if ms.len() >= 2 => {
                    decl.range = Some((fix(ms[0]), fix(ms[1])));
                    if v.n_missing == -3 && ms.len() == 3 {
                        decl.codes.push(MissingCode { value: Scalar::Num(ms[2]), meaning: None });
                    }
                }
                _ => {}
            }
        } else if !numeric {
            decl.codes = v.missing.iter().map(|m| MissingCode { value: Scalar::Text(text(enc, m)), meaning: None }).collect();
        }
        col.missing = decl;
        if let Some(&m) = measures.get(lg.rec) {
            col.level = match m {
                1 => Some(Level::Nominal),
                2 => Some(Level::Ordinal),
                3 => Some(Level::Scale),
                _ => None,
            };
        }
        columns.push(col);
    }
    // Value labels for numeric and short string variables.
    for (labels, idx) in &vlabels {
        for di in idx {
            if let Some(&k) = by_slot.get(di) {
                let lg = &logical[k];
                let numeric = vars[lg.rec].width == 0;
                for (v, l) in labels {
                    let value = if numeric {
                        let x = r.f64_of(*v);
                        if columns[k].date {
                            Scalar::Text(spss_to_iso(x).0)
                        } else {
                            Scalar::Num(x)
                        }
                    } else {
                        Scalar::Text(text(enc, v))
                    };
                    columns[k].value_labels.push(ValueLabel { value, label: text(enc, l) });
                }
            }
        }
    }
    let find = |columns: &[RawColumn], name: &str| columns.iter().position(|c| c.name.eq_ignore_ascii_case(name));
    if let Some(data) = &long_labels {
        let mut d = Rd { b: data, pos: 0, be };
        while d.pos < data.len() {
            let nl = d.count()?;
            let name = text(enc, d.take(nl)?);
            let _width = d.i32()?;
            let nlab = d.count()?;
            let k = find(&columns, &name);
            for _ in 0..nlab {
                let vl = d.count()?;
                let v = text(enc, d.take(vl)?);
                let ll = d.count()?;
                let l = text(enc, d.take(ll)?);
                if let Some(k) = k {
                    columns[k].value_labels.push(ValueLabel { value: Scalar::Text(v), label: l });
                }
            }
        }
    }
    if let Some(data) = &long_missing {
        let mut d = Rd { b: data, pos: 0, be };
        while d.pos < data.len() {
            let nl = d.count()?;
            let name = text(enc, d.take(nl)?);
            let nm = d.take(1)?[0] as usize;
            let vlen = d.count()?;
            let mut codes = Vec::new();
            for _ in 0..nm {
                codes.push(MissingCode { value: Scalar::Text(text(enc, d.take(vlen)?)), meaning: None });
            }
            if let Some(k) = find(&columns, &name) {
                columns[k].missing.codes = codes;
            }
        }
    }
    if let Some(data) = &attributes {
        let s = enc.decode_without_bom_handling(data).0.into_owned();
        for (var, attrs) in parse_attributes(&s) {
            if let Some(k) = find(&columns, &var) {
                apply_attributes(&mut columns[k], &attrs);
            }
        }
    }
    let fl = text(enc, &file_label);
    if !fl.is_empty() {
        notes.push(format!("File label: {}", fl));
    }
    Ok(RawTable { columns, n_rows: n, notes, ..Default::default() })
}

fn decompress(b: &[u8], words_per_case: usize, bias: f64, be: bool) -> Result<Vec<u8>, String> {
    let mut out: Vec<u8> = Vec::with_capacity(b.len() * 2);
    let mut pos = 0;
    let to_bytes = |x: f64| if be { x.to_be_bytes() } else { x.to_le_bytes() };
    'outer: while pos + 8 <= b.len() {
        let codes: [u8; 8] = b[pos..pos + 8].try_into().unwrap();
        pos += 8;
        for c in codes {
            match c {
                0 => {}
                252 => break 'outer,
                253 => {
                    if pos + 8 > b.len() {
                        break 'outer;
                    }
                    out.extend_from_slice(&b[pos..pos + 8]);
                    pos += 8;
                }
                254 => out.extend_from_slice(b"        "),
                255 => out.extend_from_slice(&to_bytes(SYSMIS)),
                n => out.extend_from_slice(&to_bytes(n as f64 - bias)),
            }
        }
    }
    if words_per_case > 0 {
        let cb = words_per_case * 8;
        out.truncate(out.len() / cb * cb);
    }
    Ok(out)
}

fn inflate_zsav(r: &Rd<'_>) -> Result<Vec<u8>, String> {
    let mut h = Rd { b: r.b, pos: r.pos, be: r.be };
    let _zheader_ofs = h.i64()?;
    let ztrailer_ofs = h.i64()? as usize;
    let _ztrailer_len = h.i64()?;
    let mut t = Rd { b: r.b, pos: ztrailer_ofs, be: r.be };
    let _bias = t.i64()?;
    let _zero = t.i64()?;
    let _block = t.i32()?;
    let nblocks = t.count()?;
    let mut out = Vec::new();
    for _ in 0..nblocks {
        let _uofs = t.i64()?;
        let cofs = t.i64()? as usize;
        let _usize = t.i32()?;
        let csize = t.count()?;
        if cofs + csize > r.b.len() {
            return Err("a compressed block lies outside the file".into());
        }
        let block = miniz_oxide::inflate::decompress_to_vec_zlib(&r.b[cofs..cofs + csize]).map_err(|_| "a compressed block could not be read".to_string())?;
        out.extend_from_slice(&block);
    }
    Ok(out)
}

const ATTR_PREFIX: &str = "PrismCodebook";

fn parse_attributes(s: &str) -> Vec<(String, Vec<(String, String)>)> {
    let mut out = Vec::new();
    for part in s.split('/') {
        let Some((var, rest)) = part.split_once(':') else { continue };
        let mut attrs = Vec::new();
        let mut rest = rest;
        while let Some(open) = rest.find('(') {
            let name = rest[..open].to_string();
            let Some(close) = rest[open..].find("\n)") else { break };
            let body = &rest[open + 1..open + close];
            let value = body.trim_start_matches('\'').trim_end_matches('\'').replace("''", "'");
            attrs.push((name, value));
            rest = &rest[open + close + 2..];
        }
        out.push((var.to_string(), attrs));
    }
    out
}

fn apply_attributes(c: &mut RawColumn, attrs: &[(String, String)]) {
    for (k, v) in attrs {
        match k.strip_prefix(ATTR_PREFIX) {
            Some("Scales") => c.scale.scales = v.split('|').filter(|s| !s.is_empty()).map(|s| s.to_string()).collect(),
            Some("Reversed") => c.scale.reversed = v == "1",
            Some("Min") => c.scale.min = v.parse().ok(),
            Some("Max") => c.scale.max = v.parse().ok(),
            Some("Meanings") => {
                for (i, m) in v.split('|').enumerate() {
                    if let Some(code) = c.missing.codes.get_mut(i) {
                        if !m.is_empty() {
                            code.meaning = Some(m.to_string());
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

pub fn read(path: &std::path::Path) -> Result<RawTable, String> {
    let b = std::fs::read(path).map_err(|e| format!("the file could not be read: {}", e))?;
    read_bytes(&b)
}

// ---------------------------------------------------------------- writing

#[derive(Debug, Clone, PartialEq)]
pub struct SpssWrite {
    pub bytes: Vec<u8>,
    /// What the SPSS format could not hold, for the warning shown before writing.
    pub losses: Vec<String>,
    /// Names changed to meet SPSS rules (old, new).
    pub renamed: Vec<(String, String)>,
}

const RESERVED: &[&str] = &["ALL", "AND", "BY", "EQ", "GE", "GT", "LE", "LT", "NE", "NOT", "OR", "TO", "WITH"];

fn spss_name(name: &str) -> String {
    let mut s: String = name.chars().map(|c| if c.is_alphanumeric() || matches!(c, '_' | '.' | '@' | '#' | '$') { c } else { '_' }).collect();
    if s.is_empty() || !s.chars().next().map(|c| c.is_alphabetic() || c == '@' || c == '#' || c == '$').unwrap_or(false) || s.starts_with('#') || s.starts_with('$') {
        s = format!("v{}", s);
    }
    while s.ends_with('.') {
        s.pop();
    }
    while s.len() > 64 {
        s.pop();
    }
    if RESERVED.contains(&s.to_ascii_uppercase().as_str()) {
        s = format!("{}_", s);
    }
    s
}

fn pad(s: &[u8], n: usize) -> Vec<u8> {
    let mut v = s[..s.len().min(n)].to_vec();
    v.resize(n, b' ');
    v
}

fn truncate_utf8(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

struct W {
    b: Vec<u8>,
}

impl W {
    fn i32(&mut self, v: i32) {
        self.b.extend_from_slice(&v.to_le_bytes());
    }
    fn f64(&mut self, v: f64) {
        self.b.extend_from_slice(&v.to_le_bytes());
    }
    fn bytes(&mut self, v: &[u8]) {
        self.b.extend_from_slice(v);
    }
}

struct OutVar {
    name: String,
    short: String,
    /// 0 numeric; string width otherwise.
    width: usize,
    date: bool,
    decimals: u8,
    col: usize,
}

fn decimals_needed(xs: &[f64]) -> u8 {
    let mut d = 0usize;
    for x in xs.iter().filter(|x| !x.is_nan()) {
        if let Some((_, f)) = fmt_num(*x).split_once('.') {
            d = d.max(f.len());
        }
    }
    d.min(16) as u8
}

/// Writes the dataset as an SPSS system file (bytecode compressed, little-endian, UTF-8).
/// `created` is `(date "dd Mon yy", time "hh:mm:ss")`, passed in so that output can be reproduced.
pub fn write(ds: &Dataset, file_label: &str, created: (&str, &str)) -> SpssWrite {
    let mut losses: Vec<String> = Vec::new();
    let mut renamed = Vec::new();
    // Names.
    let mut used: Vec<String> = Vec::new();
    let mut shorts: Vec<String> = Vec::new();
    let mut outs: Vec<OutVar> = Vec::new();
    let mut text_sys = 0usize;
    let mut trailing = 0usize;
    let mut reasons = 0usize;
    for (ci, c) in ds.columns.iter().enumerate() {
        let mut name = spss_name(&c.var.name);
        let base = name.clone();
        let mut i = 2;
        while used.iter().any(|u| u.eq_ignore_ascii_case(&name)) {
            let sfx = format!("_{}", i);
            name = format!("{}{}", truncate_utf8(&base, 64 - sfx.len()), sfx);
            i += 1;
        }
        used.push(name.clone());
        if name != c.var.name {
            renamed.push((c.var.name.clone(), name.clone()));
        }
        reasons += c.sys_reasons.len();
        let (width, date, decimals) = match (&c.var.var_type, &c.data) {
            (VarType::Date, _) => (0, true, 0),
            (_, ColumnData::Num(xs)) => (0, false, c.var.decimals.unwrap_or_else(|| decimals_needed(xs))),
            (_, ColumnData::Text(vs)) => {
                let mut w = 1usize;
                for v in vs {
                    match v {
                        Some(s) => {
                            w = w.max(s.len());
                            if s.ends_with(' ') {
                                trailing += 1;
                            }
                        }
                        None => text_sys += 1,
                    }
                }
                for l in &c.var.value_labels {
                    w = w.max(l.value.display().len());
                }
                for m in &c.var.missing.codes {
                    w = w.max(m.value.display().len());
                }
                if w > 32767 {
                    losses.push(format!("`{}`: text longer than 32767 bytes was cut to 32767.", c.var.name));
                    w = 32767;
                }
                (w, false, 0)
            }
        };
        outs.push(OutVar { name, short: String::new(), width, date, decimals, col: ci });
    }
    if text_sys > 0 {
        losses.push(format!("{} system-missing text value{} will be written as blank text: SPSS text has no system missing, so they will read back as blank answers.", text_sys, if text_sys == 1 { "" } else { "s" }));
    }
    if trailing > 0 {
        losses.push(format!("{} text value{} end{} in spaces: SPSS pads text with spaces, so programs that read the file drop them.", trailing, if trailing == 1 { "" } else { "s" }, if trailing == 1 { "s" } else { "" }));
    }
    if reasons > 0 {
        losses.push(format!("{} reason code{} for system-missing values will not be kept.", reasons, if reasons == 1 { "" } else { "s" }));
    }
    // Short names, including those for very long string segments.
    let short_for = |long: &str, shorts: &mut Vec<String>| -> String {
        let up: String = long.to_ascii_uppercase().chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '@' | '#' | '$' | '.')).collect();
        let mut base: String = up.chars().take(8).collect();
        if base.is_empty() || !base.chars().next().unwrap().is_ascii_alphabetic() && !base.starts_with('@') {
            base = format!("V{}", base).chars().take(8).collect();
        }
        let mut s = base.clone();
        let mut i = 1;
        while shorts.contains(&s) || RESERVED.contains(&s.as_str()) {
            let sfx = i.to_string();
            s = format!("{}{}", &base[..base.len().min(8 - sfx.len())], sfx);
            i += 1;
        }
        shorts.push(s.clone());
        s
    };
    for o in outs.iter_mut() {
        o.short = short_for(&o.name, &mut shorts);
    }
    // Layout: (out var, segment index, segment width, first slot).
    struct Seg {
        var: usize,
        short: String,
        width: usize,
        slot: usize,
    }
    let mut segs: Vec<Seg> = Vec::new();
    let mut slot = 0usize;
    for (k, o) in outs.iter().enumerate() {
        if o.width > 255 {
            let n = o.width.div_ceil(252);
            for s in 0..n {
                let w = if s + 1 < n { 255 } else { o.width - 252 * (n - 1) };
                let short = if s == 0 { o.short.clone() } else { short_for(&format!("{}{}", &o.short[..o.short.len().min(5)], s), &mut shorts) };
                segs.push(Seg { var: k, short, width: w, slot });
                slot += w.div_ceil(8);
            }
        } else {
            let w = o.width;
            segs.push(Seg { var: k, short: o.short.clone(), width: w, slot });
            slot += if w == 0 { 1 } else { w.div_ceil(8) };
        }
    }
    let nominal = slot;
    let mut w = W { b: Vec::new() };
    w.bytes(b"$FL2");
    w.bytes(&pad(b"@(#) SPSS DATA FILE Prism Codebook", 60));
    w.i32(2);
    w.i32(nominal as i32);
    w.i32(1);
    w.i32(0);
    w.i32(ds.n_rows() as i32);
    w.f64(100.0);
    w.bytes(&pad(created.0.as_bytes(), 9));
    w.bytes(&pad(created.1.as_bytes(), 8));
    w.bytes(&pad(truncate_utf8(file_label, 64).as_bytes(), 64));
    w.bytes(&[0, 0, 0]);
    // Variable records.
    for (si, sg) in segs.iter().enumerate() {
        let o = &outs[sg.var];
        let c = &ds.columns[o.col];
        let first = si == 0 || segs[si - 1].var != sg.var;
        let numeric = o.width == 0;
        w.i32(2);
        w.i32(if numeric { 0 } else { sg.width as i32 });
        let label = if first && !c.var.label.is_empty() { Some(c.var.label.as_str()) } else { None };
        w.i32(label.is_some() as i32);
        // Missing values on the first segment only.
        let mut miss: Vec<[u8; 8]> = Vec::new();
        let mut nmiss = 0i32;
        if first {
            let m = &c.var.missing;
            if numeric && !o.date {
                let codes: Vec<f64> = m.codes.iter().filter_map(|c| c.value.as_f64()).collect();
                match m.range {
                    Some((lo, hi)) => {
                        let lo = if lo == f64::NEG_INFINITY { -f64::MAX } else { lo };
                        let hi = if hi == f64::INFINITY { f64::MAX } else { hi };
                        miss.push(lo.to_le_bytes());
                        miss.push(hi.to_le_bytes());
                        nmiss = -2;
                        if let Some(x) = codes.first() {
                            miss.push(x.to_le_bytes());
                            nmiss = -3;
                        }
                        if codes.len() > 1 {
                            losses.push(format!("`{}`: SPSS holds a missing range and one code; {} of its codes will not be declared missing.", c.var.name, codes.len() - 1));
                        }
                    }
                    None => {
                        for x in codes.iter().take(3) {
                            miss.push(x.to_le_bytes());
                        }
                        nmiss = miss.len() as i32;
                        if codes.len() > 3 {
                            losses.push(format!("`{}`: SPSS holds three missing codes; {} more will not be declared missing.", c.var.name, codes.len() - 3));
                        }
                    }
                }
            } else if o.date && !m.codes.is_empty() {
                losses.push(format!("`{}`: missing codes on a date variable will not be kept.", c.var.name));
            } else if !numeric && o.width <= 8 {
                for code in m.codes.iter().take(3) {
                    let t = code.value.display();
                    if t.len() > 8 {
                        losses.push(format!("`{}`: the missing code \"{}\" is longer than SPSS allows (8 bytes) and will not be declared missing.", c.var.name, t));
                        continue;
                    }
                    let mut b = pad(t.as_bytes(), 8);
                    b.resize(8, b' ');
                    miss.push(b.try_into().unwrap());
                }
                nmiss = miss.len() as i32;
                if m.codes.len() > 3 {
                    losses.push(format!("`{}`: SPSS holds three missing codes; {} more will not be declared missing.", c.var.name, m.codes.len() - 3));
                }
            }
        }
        w.i32(nmiss);
        let fmt = if o.date {
            (20 << 16) | (11 << 8)
        } else if numeric {
            let wd = (o.decimals as i32 + 10).clamp(8, 40);
            (5 << 16) | (wd << 8) | o.decimals as i32
        } else {
            (1 << 16) | ((sg.width.min(255) as i32) << 8)
        };
        w.i32(fmt);
        w.i32(fmt);
        w.bytes(&pad(sg.short.as_bytes(), 8));
        if let Some(l) = label {
            let mut l = truncate_utf8(l, 256);
            if l.len() < c.var.label.len() {
                losses.push(format!("`{}`: the label was cut to 256 bytes.", c.var.name));
                l = truncate_utf8(l, 256);
            }
            w.i32(l.len() as i32);
            w.bytes(l.as_bytes());
            w.bytes(&vec![b' '; (4 - l.len() % 4) % 4]);
        }
        for m in &miss {
            w.bytes(m);
        }
        // Continuation records.
        if !numeric {
            for _ in 1..sg.width.div_ceil(8) {
                w.i32(2);
                w.i32(-1);
                w.i32(0);
                w.i32(0);
                w.i32(0);
                w.i32(0);
                w.bytes(b"        ");
            }
        }
    }
    // Value labels: numeric and short strings.
    let mut long_labels: Vec<u8> = Vec::new();
    for o in &outs {
        let c = &ds.columns[o.col];
        if c.var.value_labels.is_empty() {
            continue;
        }
        if o.width > 8 {
            long_labels.extend_from_slice(&(o.name.len() as i32).to_le_bytes());
            long_labels.extend_from_slice(o.name.as_bytes());
            long_labels.extend_from_slice(&(o.width as i32).to_le_bytes());
            long_labels.extend_from_slice(&(c.var.value_labels.len() as i32).to_le_bytes());
            for l in &c.var.value_labels {
                let v = l.value.display();
                long_labels.extend_from_slice(&(v.len() as i32).to_le_bytes());
                long_labels.extend_from_slice(v.as_bytes());
                let lab = truncate_utf8(&l.label, 120);
                long_labels.extend_from_slice(&(lab.len() as i32).to_le_bytes());
                long_labels.extend_from_slice(lab.as_bytes());
            }
            continue;
        }
        w.i32(3);
        w.i32(c.var.value_labels.len() as i32);
        for l in &c.var.value_labels {
            let v: [u8; 8] = if o.width == 0 {
                let x = if o.date { iso_to_spss(&l.value.display()).unwrap_or(SYSMIS) } else { l.value.as_f64().unwrap_or(SYSMIS) };
                x.to_le_bytes()
            } else {
                pad(l.value.display().as_bytes(), 8).try_into().unwrap()
            };
            w.bytes(&v);
            let lab = truncate_utf8(&l.label, 120);
            if lab.len() < l.label.len() {
                losses.push(format!("`{}`: the value label for {} was cut to 120 bytes.", c.var.name, l.value.display()));
            }
            w.bytes(&[lab.len() as u8]);
            w.bytes(lab.as_bytes());
            w.bytes(&vec![b' '; (8 - (lab.len() + 1) % 8) % 8]);
        }
        w.i32(4);
        w.i32(1);
        let first_slot = segs.iter().find(|s| outs[s.var].col == o.col).map(|s| s.slot).unwrap();
        w.i32(first_slot as i32 + 1);
    }
    // Machine integer info.
    w.i32(7);
    w.i32(3);
    w.i32(4);
    w.i32(8);
    for v in [1, 0, 0, -1, 1, 1, 2, 65001] {
        w.i32(v);
    }
    // Machine float info.
    w.i32(7);
    w.i32(4);
    w.i32(8);
    w.i32(3);
    w.f64(SYSMIS);
    w.f64(f64::MAX);
    w.f64(-f64::MAX);
    // Display parameters: one entry per variable record (segments included).
    w.i32(7);
    w.i32(11);
    w.i32(4);
    w.i32((segs.len() * 3) as i32);
    for sg in &segs {
        let c = &ds.columns[outs[sg.var].col];
        w.i32(match c.var.level {
            Level::Nominal => 1,
            Level::Ordinal => 2,
            Level::Scale => 3,
        });
        w.i32(if outs[sg.var].width == 0 { 8 } else { sg.width.clamp(1, 40) as i32 });
        w.i32(if outs[sg.var].width == 0 { 1 } else { 0 });
    }
    // Long names.
    let ln: Vec<String> = outs.iter().map(|o| format!("{}={}", o.short, o.name)).collect();
    let ln = ln.join("\t");
    w.i32(7);
    w.i32(13);
    w.i32(1);
    w.i32(ln.len() as i32);
    w.bytes(ln.as_bytes());
    // Very long strings.
    let vl: Vec<String> = outs.iter().filter(|o| o.width > 255).map(|o| format!("{}={:05}\0", o.short, o.width)).collect();
    if !vl.is_empty() {
        let s = vl.join("\t");
        w.i32(7);
        w.i32(14);
        w.i32(1);
        w.i32(s.len() as i32);
        w.bytes(s.as_bytes());
    }
    // Variable attributes: scale membership, reverse flags and missing-code meanings.
    let mut attrs: Vec<String> = Vec::new();
    let q = |s: &str| format!("('{}'\n)", s.replace('\'', "''"));
    for o in &outs {
        let v = &ds.columns[o.col].var;
        let mut a = String::new();
        if !v.scale.scales.is_empty() {
            a.push_str(&format!("{}Scales{}", ATTR_PREFIX, q(&v.scale.scales.join("|"))));
        }
        if v.scale.reversed {
            a.push_str(&format!("{}Reversed{}", ATTR_PREFIX, q("1")));
        }
        if let Some(x) = v.scale.min {
            a.push_str(&format!("{}Min{}", ATTR_PREFIX, q(&fmt_num(x))));
        }
        if let Some(x) = v.scale.max {
            a.push_str(&format!("{}Max{}", ATTR_PREFIX, q(&fmt_num(x))));
        }
        if v.missing.codes.iter().any(|c| c.meaning.is_some()) {
            let m: Vec<String> = v.missing.codes.iter().map(|c| c.meaning.clone().unwrap_or_default().replace('|', "/")).collect();
            a.push_str(&format!("{}Meanings{}", ATTR_PREFIX, q(&m.join("|"))));
        }
        if !a.is_empty() {
            attrs.push(format!("{}:{}", o.name, a));
        }
    }
    if !attrs.is_empty() {
        let s = attrs.join("/");
        w.i32(7);
        w.i32(18);
        w.i32(1);
        w.i32(s.len() as i32);
        w.bytes(s.as_bytes());
    }
    // Encoding.
    w.i32(7);
    w.i32(20);
    w.i32(1);
    w.i32(5);
    w.bytes(b"UTF-8");
    if !long_labels.is_empty() {
        w.i32(7);
        w.i32(21);
        w.i32(1);
        w.i32(long_labels.len() as i32);
        w.bytes(&long_labels);
    }
    // Long string missing values.
    let mut lm: Vec<u8> = Vec::new();
    for o in &outs {
        let c = &ds.columns[o.col];
        if o.width > 8 && !c.var.missing.codes.is_empty() {
            let codes: Vec<String> = c.var.missing.codes.iter().map(|m| m.value.display()).filter(|t| {
                if t.len() > 8 {
                    losses.push(format!("`{}`: the missing code \"{}\" is longer than SPSS allows (8 bytes) and will not be declared missing.", c.var.name, t));
                    false
                } else {
                    true
                }
            }).take(3).collect();
            if codes.is_empty() {
                continue;
            }
            lm.extend_from_slice(&(o.name.len() as i32).to_le_bytes());
            lm.extend_from_slice(o.name.as_bytes());
            lm.push(codes.len() as u8);
            lm.extend_from_slice(&8i32.to_le_bytes());
            for t in codes {
                lm.extend_from_slice(&pad(t.as_bytes(), 8));
            }
        }
    }
    if !lm.is_empty() {
        w.i32(7);
        w.i32(22);
        w.i32(1);
        w.i32(lm.len() as i32);
        w.bytes(&lm);
    }
    w.i32(999);
    w.i32(0);
    // Data, bytecode compressed.
    let mut codes: Vec<u8> = Vec::with_capacity(8);
    let mut pending: Vec<u8> = Vec::new();
    let flush = |w: &mut W, codes: &mut Vec<u8>, pending: &mut Vec<u8>| {
        while codes.len() < 8 {
            codes.push(0);
        }
        w.bytes(codes);
        w.bytes(pending);
        codes.clear();
        pending.clear();
    };
    let emit = |w: &mut W, code: u8, raw: Option<[u8; 8]>, codes: &mut Vec<u8>, pending: &mut Vec<u8>| {
        codes.push(code);
        if let Some(r) = raw {
            pending.extend_from_slice(&r);
        }
        if codes.len() == 8 {
            flush(w, codes, pending);
        }
    };
    // Each segment's position within its variable.
    let seg_no: Vec<usize> = segs.iter().enumerate().map(|(i, s)| segs[..i].iter().filter(|p| p.var == s.var).count()).collect();
    for r in 0..ds.n_rows() {
        for (gi, sg) in segs.iter().enumerate() {
            let o = &outs[sg.var];
            let c = &ds.columns[o.col];
            if o.width == 0 {
                let x = if o.date {
                    match c.data.get(r) {
                        CellRef::Text(t) => iso_to_spss(t).unwrap_or(f64::NAN),
                        CellRef::Num(x) => x,
                        CellRef::Sys => f64::NAN,
                    }
                } else {
                    match c.data.get(r) {
                        CellRef::Num(x) => x,
                        _ => f64::NAN,
                    }
                };
                if x.is_nan() {
                    emit(&mut w, 255, None, &mut codes, &mut pending);
                } else if x.fract() == 0.0 && (-99.0..=151.0).contains(&x) && !(x == 0.0 && x.is_sign_negative()) {
                    emit(&mut w, (x + 100.0) as u8, None, &mut codes, &mut pending);
                } else {
                    emit(&mut w, 253, Some(x.to_le_bytes()), &mut codes, &mut pending);
                }
            } else {
                let full = match c.data.get(r) {
                    CellRef::Text(t) => truncate_utf8(t, o.width).as_bytes().to_vec(),
                    CellRef::Num(x) => fmt_num(x).into_bytes(),
                    CellRef::Sys => Vec::new(),
                };
                // This segment's share of the value.
                let si = seg_no[gi];
                let start = 252 * si;
                let part: &[u8] = if start < full.len() { &full[start..full.len().min(start + if o.width > 255 { 252 } else { o.width })] } else { &[] };
                let padded = pad(part, sg.width.div_ceil(8) * 8);
                for chunk in padded.chunks(8) {
                    if chunk.iter().all(|b| *b == b' ') {
                        emit(&mut w, 254, None, &mut codes, &mut pending);
                    } else {
                        emit(&mut w, 253, Some(chunk.try_into().unwrap()), &mut codes, &mut pending);
                    }
                }
            }
        }
    }
    if !codes.is_empty() {
        flush(&mut w, &mut codes, &mut pending);
    }
    let has_ids_or_notes = ds.columns.iter().any(|c| !c.var.notes.is_empty() || !c.var.history.is_empty());
    if has_ids_or_notes {
        losses.push("Variable IDs, notes and the plain-language explanations are not part of the SPSS format; the sidecar dictionary keeps them.".into());
    }
    SpssWrite { bytes: w.b, losses, renamed }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn sample() -> Dataset {
        let mut id = Variable::new("v1", "RespondentID", VarType::Text, Origin::Source);
        id.role = Role::Identifier;
        id.label = "Respondent identifier".into();
        let mut q = Variable::new("v2", "trust_1", VarType::Numeric, Origin::Source);
        q.label = "I trust my team".into();
        q.level = Level::Ordinal;
        q.value_labels = vec![
            ValueLabel { value: Scalar::Num(1.0), label: "Strongly disagree".into() },
            ValueLabel { value: Scalar::Num(5.0), label: "Strongly agree".into() },
            ValueLabel { value: Scalar::Num(99.0), label: "Prefer not to answer".into() },
        ];
        q.missing.codes.push(MissingCode { value: Scalar::Num(99.0), meaning: Some("Prefer not to answer".into()) });
        q.scale = ScaleInfo { scales: vec!["Trust".into()], reversed: true, min: Some(1.0), max: Some(5.0) };
        let mut r = Variable::new("v3", "income", VarType::Numeric, Origin::Source);
        r.missing.range = Some((-9.0, -1.0));
        r.missing.codes.push(MissingCode { value: Scalar::Num(999999.0), meaning: None });
        let mut d = Variable::new("v4", "start date", VarType::Date, Origin::Source);
        d.level = Level::Scale;
        let mut t = Variable::new("v5", "comment", VarType::Text, Origin::Source);
        t.missing.codes.push(MissingCode { value: Scalar::Text("NA".into()), meaning: None });
        t.value_labels.push(ValueLabel { value: Scalar::Text("none at all".into()), label: "No comment".into() });
        let long = "x".repeat(600);
        let cols = vec![
            Column { var: id, data: ColumnData::Text(vec![Some("0017".into()), Some("0018".into()), Some("0019".into())]), sys_reasons: BTreeMap::new() },
            Column { var: q, data: ColumnData::Num(vec![1.0, 99.0, f64::NAN]), sys_reasons: BTreeMap::new() },
            Column { var: r, data: ColumnData::Num(vec![52000.5, -9.0, 0.1 + 0.2]), sys_reasons: BTreeMap::new() },
            Column { var: d, data: ColumnData::Text(vec![Some("2026-03-04".into()), None, Some("1999-12-31".into())]), sys_reasons: BTreeMap::new() },
            Column { var: t, data: ColumnData::Text(vec![Some(long.clone()), Some("caf\u{e9} \u{2603}".into()), Some("NA".into())]), sys_reasons: BTreeMap::new() },
        ];
        Dataset { columns: cols, rows: vec![1, 2, 3], ..Default::default() }
    }

    #[test]
    fn dates_convert_both_ways() {
        assert_eq!(spss_to_iso(iso_to_spss("2026-03-04").unwrap()).0, "2026-03-04");
        assert_eq!(spss_to_iso(0.0).0, "1582-10-14");
    }

    #[test]
    fn round_trip_keeps_labels_value_labels_and_missing() {
        let ds = sample();
        let out = write(&ds, "Synthetic test", ("07 Dec 26", "12:00:00"));
        assert!(out.renamed.contains(&("start date".to_string(), "start_date".to_string())));
        let raw = read_bytes(&out.bytes).unwrap();
        assert_eq!(raw.n_rows, 3);
        let c = |n: &str| raw.columns.iter().find(|c| c.name == n).unwrap();
        assert_eq!(c("RespondentID").data.get(0), CellRef::Text("0017"));
        assert_eq!(c("RespondentID").label, "Respondent identifier");
        let q = c("trust_1");
        assert_eq!(q.label, "I trust my team");
        assert_eq!(q.level, Some(Level::Ordinal));
        assert_eq!(q.value_labels, ds.columns[1].var.value_labels);
        assert_eq!(q.missing.codes, ds.columns[1].var.missing.codes);
        assert_eq!(q.scale, ds.columns[1].var.scale);
        assert_eq!((q.data.get(0), q.data.get(1), q.data.get(2)), (CellRef::Num(1.0), CellRef::Num(99.0), CellRef::Sys));
        let inc = c("income");
        assert_eq!(inc.missing.range, Some((-9.0, -1.0)));
        assert_eq!(inc.missing.codes[0].value, Scalar::Num(999999.0));
        assert_eq!(inc.data.get(2), CellRef::Num(0.1 + 0.2));
        assert_eq!(inc.data.get(0), CellRef::Num(52000.5));
        let d = c("start_date");
        assert!(d.date);
        assert_eq!(d.data.get(0), CellRef::Text("2026-03-04"));
        assert_eq!(d.data.get(1), CellRef::Sys);
        let t = c("comment");
        assert_eq!(t.data.get(0), CellRef::Text("x".repeat(600).as_str()));
        assert_eq!(t.data.get(1), CellRef::Text("caf\u{e9} \u{2603}"));
        assert_eq!(t.missing.codes, vec![MissingCode { value: Scalar::Text("NA".into()), meaning: None }]);
        assert_eq!(t.value_labels, ds.columns[4].var.value_labels);
    }

}
