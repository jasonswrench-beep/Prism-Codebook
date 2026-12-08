//! Stata data files (.dta), written for Prism Codebook from the published description of the format.
//!
//! Reading: formats 113 to 115 (binary header) and 117 to 119 (tagged sections), in either byte order. Text is
//! Windows-1252 up to format 117 and UTF-8 from 118. Writing: format 118 (119 when there are more than 32,767
//! variables), little-endian, UTF-8.
//!
//! Stata has no declared missing codes. It has 27 missing values instead: `.` (system missing) and the extended
//! `.a` to `.z`. A code Prism Codebook declares missing (99, say) is written as an extended missing value labelled
//! with its meaning, and the characteristic `prismcodebook_missing` records the number each letter stands for, so
//! the reader puts 99 back. Extended missing values in other files are read as system missing, and the letter (with
//! its label) is kept as the reason.
//!
//! Scale membership, reversed items and scale ranges travel in the characteristics `prismcodebook_scales`,
//! `prismcodebook_reversed`, `prismcodebook_min` and `prismcodebook_max`, as they do in SPSS variable attributes.

use crate::spss::{civil_from_days, days_from_civil};
use prismcodebook_core::model::*;
use prismcodebook_core::table::{RawColumn, RawTable};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The first missing value of each integer type (`.`); `.a` is one more, and so on to `.z`.
const BYTE_MISS: i64 = 101;
const INT_MISS: i64 = 32_741;
const LONG_MISS: i64 = 2_147_483_621;
const FLOAT_MISS: u32 = 0x7f00_0000;
const DOUBLE_MISS: u64 = 0x7fe0_0000_0000_0000;
/// The largest whole number a value label can hold (the largest valid long).
const LABEL_MAX: f64 = 2_147_483_620.0;
const LABEL_MIN: f64 = -2_147_483_647.0;

/// Characteristic names Prism Codebook writes.
const CHAR_MISSING: &str = "prismcodebook_missing";
const CHAR_ID: &str = "prismcodebook_id";
const CHAR_SCALES: &str = "prismcodebook_scales";
const CHAR_REVERSED: &str = "prismcodebook_reversed";
const CHAR_MIN: &str = "prismcodebook_min";
const CHAR_MAX: &str = "prismcodebook_max";
/// The longest contents Stata allows in a characteristic, in bytes.
const CHAR_LIMIT: usize = 67_784;

/// Days from 1 January 1970 to 1 January 1960, Stata's day zero.
fn epoch() -> i64 {
    days_from_civil(1960, 1, 1)
}

fn letter(k: u8) -> char {
    (b'a' + k - 1) as char
}

// ---------------------------------------------------------------- storage types

#[derive(Debug, Clone, Copy, PartialEq)]
enum Ty {
    Str(usize),
    StrL,
    Byte,
    Int,
    Long,
    Float,
    Double,
}

impl Ty {
    fn width(self) -> usize {
        match self {
            Ty::Str(n) => n,
            Ty::StrL | Ty::Double => 8,
            Ty::Byte => 1,
            Ty::Int => 2,
            Ty::Long | Ty::Float => 4,
        }
    }
    fn from_new(c: u16) -> Result<Ty, String> {
        Ok(match c {
            1..=2045 => Ty::Str(c as usize),
            32768 => Ty::StrL,
            65526 => Ty::Double,
            65527 => Ty::Float,
            65528 => Ty::Long,
            65529 => Ty::Int,
            65530 => Ty::Byte,
            other => return Err(format!("the file has an unknown variable type ({}); it may be damaged", other)),
        })
    }
    fn from_old(c: u8) -> Result<Ty, String> {
        Ok(match c {
            1..=244 => Ty::Str(c as usize),
            251 => Ty::Byte,
            252 => Ty::Int,
            253 => Ty::Long,
            254 => Ty::Float,
            255 => Ty::Double,
            other => return Err(format!("the file has an unknown variable type ({}); it may be damaged", other)),
        })
    }
    fn new_code(self) -> u16 {
        match self {
            Ty::Str(n) => n as u16,
            Ty::StrL => 32768,
            Ty::Double => 65526,
            Ty::Float => 65527,
            Ty::Long => 65528,
            Ty::Int => 65529,
            Ty::Byte => 65530,
        }
    }
    fn old_code(self) -> u8 {
        match self {
            Ty::Str(n) => n.min(244) as u8,
            Ty::StrL => 244,
            Ty::Byte => 251,
            Ty::Int => 252,
            Ty::Long => 253,
            Ty::Float => 254,
            Ty::Double => 255,
        }
    }
}

/// A numeric cell: a number, or a missing value (0 is `.`, 1 to 26 are `.a` to `.z`).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Val {
    Num(f64),
    Miss(u8),
}

fn miss(k: i64) -> Val {
    Val::Miss(k.clamp(0, 26) as u8)
}

fn num_val(ty: Ty, b: &[u8], be: bool) -> Val {
    macro_rules! get {
        ($t:ty, $n:expr) => {{
            let a: [u8; $n] = b[..$n].try_into().unwrap();
            if be {
                <$t>::from_be_bytes(a)
            } else {
                <$t>::from_le_bytes(a)
            }
        }};
    }
    match ty {
        Ty::Byte => {
            let v = b[0] as i8 as i64;
            if v > 100 {
                miss(v - BYTE_MISS)
            } else if v < -127 {
                Val::Miss(0)
            } else {
                Val::Num(v as f64)
            }
        }
        Ty::Int => {
            let v = get!(i16, 2) as i64;
            if v > 32_740 {
                miss(v - INT_MISS)
            } else if v < -32_767 {
                Val::Miss(0)
            } else {
                Val::Num(v as f64)
            }
        }
        Ty::Long => {
            let v = get!(i32, 4) as i64;
            if v > 2_147_483_620 {
                miss(v - LONG_MISS)
            } else if v < -2_147_483_647 {
                Val::Miss(0)
            } else {
                Val::Num(v as f64)
            }
        }
        Ty::Float => {
            let bits = get!(u32, 4);
            if (FLOAT_MISS..0x8000_0000).contains(&bits) {
                miss(((bits - FLOAT_MISS) >> 11) as i64)
            } else {
                let x = f32::from_bits(bits);
                if x.is_finite() {
                    Val::Num(x as f64)
                } else {
                    Val::Miss(0)
                }
            }
        }
        Ty::Double => {
            let bits = get!(u64, 8);
            if (DOUBLE_MISS..0x8000_0000_0000_0000).contains(&bits) {
                miss(((bits - DOUBLE_MISS) >> 40) as i64)
            } else {
                let x = f64::from_bits(bits);
                if x.is_finite() {
                    Val::Num(x)
                } else {
                    Val::Miss(0)
                }
            }
        }
        Ty::Str(_) | Ty::StrL => Val::Miss(0),
    }
}

// ---------------------------------------------------------------- dates

/// What a display format says about the numbers.
#[derive(Debug, Clone, PartialEq)]
enum TimeKind {
    None,
    /// `%td` (or the older `%d`): days since 1 January 1960.
    Date,
    /// `%tc`, or `%tC` with leap seconds: milliseconds since 1 January 1960.
    DateTime { leap: bool },
    /// Weekly, monthly, quarterly, half-yearly, yearly or business-calendar dates: kept as numbers.
    Other,
}

fn time_kind(fmt: &str) -> TimeKind {
    let f = fmt.trim_start_matches('%').trim_start_matches('-');
    if f.starts_with("td") || f.starts_with('d') {
        TimeKind::Date
    } else if f.starts_with("tc") {
        TimeKind::DateTime { leap: false }
    } else if f.starts_with("tC") {
        TimeKind::DateTime { leap: true }
    } else if f.starts_with('t') {
        TimeKind::Other
    } else {
        TimeKind::None
    }
}

/// Decimals of a fixed format such as `%9.2f` or `%-12.3fc`.
fn fmt_decimals(fmt: &str) -> Option<u8> {
    let f = fmt.trim_start_matches('%').trim_start_matches('-');
    let (_, rest) = f.split_once('.')?;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    let tail = &rest[digits.len()..];
    if tail == "f" || tail == "fc" {
        digits.parse().ok()
    } else {
        None
    }
}

fn days_to_iso(days: f64) -> Option<String> {
    if !days.is_finite() || days.abs() > 1.0e8 {
        return None;
    }
    let (y, m, d) = civil_from_days(days.floor() as i64 + epoch());
    Some(format!("{:04}-{:02}-{:02}", y, m, d))
}

fn iso_to_days(s: &str) -> Option<f64> {
    let p: Vec<&str> = s.trim().split('-').collect();
    if p.len() != 3 {
        return None;
    }
    let (y, m, d) = (p[0].parse::<i64>().ok()?, p[1].parse::<i64>().ok()?, p[2].parse::<i64>().ok()?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some((days_from_civil(y, m, d) - epoch()) as f64)
}

/// The days that ended with a leap second, which `%tC` counts and `%tc` does not.
const LEAP_DAYS: [(i64, i64, i64); 27] = [
    (1972, 6, 30),
    (1972, 12, 31),
    (1973, 12, 31),
    (1974, 12, 31),
    (1975, 12, 31),
    (1976, 12, 31),
    (1977, 12, 31),
    (1978, 12, 31),
    (1979, 12, 31),
    (1981, 6, 30),
    (1982, 6, 30),
    (1983, 6, 30),
    (1985, 6, 30),
    (1987, 12, 31),
    (1989, 12, 31),
    (1990, 12, 31),
    (1992, 6, 30),
    (1993, 6, 30),
    (1994, 6, 30),
    (1995, 12, 31),
    (1997, 6, 30),
    (1998, 12, 31),
    (2005, 12, 31),
    (2008, 12, 31),
    (2012, 6, 30),
    (2015, 6, 30),
    (2016, 12, 31),
];

/// Milliseconds since 1960 as `YYYY-MM-DD HH:MM:SS` (fractions of a second are dropped).
fn ms_to_text(ms: f64, leap: bool) -> Option<String> {
    if !ms.is_finite() || ms.abs() > 1.0e16 {
        return None;
    }
    let mut secs = (ms / 1000.0).floor() as i64;
    if leap {
        // Take away the leap seconds before this moment; a time inside a leap second shows as 23:59:59.
        let mut n = 0i64;
        for (i, (y, m, d)) in LEAP_DAYS.iter().enumerate() {
            // Where leap second i starts, counted with the i leap seconds before it.
            let start = (days_from_civil(*y, *m, *d) + 1 - epoch()) * 86_400 + i as i64;
            if secs > start {
                n = i as i64 + 1;
            } else {
                if secs == start {
                    n = i as i64 + 1;
                }
                break;
            }
        }
        secs -= n;
    }
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days + epoch());
    Some(format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", y, m, d, rem / 3600, (rem / 60) % 60, rem % 60))
}

// ---------------------------------------------------------------- reading

struct Rd<'a> {
    b: &'a [u8],
    pos: usize,
    be: bool,
}

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if n > self.b.len() || self.pos > self.b.len() - n {
            return Err("the file ends early; it may be damaged or not a Stata data file".into());
        }
        let s = &self.b[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    fn uint(&mut self, n: usize) -> Result<u64, String> {
        let s = self.take(n)?;
        Ok(uint_of(s, self.be))
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, String> {
        Ok(self.uint(2)? as u16)
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(self.uint(4)? as u32)
    }
    fn u64(&mut self) -> Result<u64, String> {
        self.uint(8)
    }
    fn count(&mut self, n: usize) -> Result<usize, String> {
        let v = self.uint(n)?;
        if v > self.b.len() as u64 * 8 + 1_000_000 {
            return Err("the file has an impossible count; it may be damaged".into());
        }
        Ok(v as usize)
    }
    fn peek(&self, t: &str) -> bool {
        self.b[self.pos.min(self.b.len())..].starts_with(t.as_bytes())
    }
    fn tag(&mut self, t: &str) -> Result<(), String> {
        if self.peek(t) {
            self.pos += t.len();
            Ok(())
        } else {
            Err(format!("the file does not have the expected {} section; it may be damaged", t))
        }
    }
}

fn uint_of(s: &[u8], be: bool) -> u64 {
    let mut v = 0u64;
    if be {
        for b in s {
            v = (v << 8) | *b as u64;
        }
    } else {
        for b in s.iter().rev() {
            v = (v << 8) | *b as u64;
        }
    }
    v
}

/// Text up to the first null byte.
fn cstr(enc: &'static encoding_rs::Encoding, b: &[u8]) -> String {
    let end = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    enc.decode_without_bom_handling(&b[..end]).0.into_owned()
}

struct Var {
    name: String,
    ty: Ty,
    fmt: String,
    vlab: String,
    label: String,
}

struct Parsed<'a> {
    release: u16,
    be: bool,
    enc: &'static encoding_rs::Encoding,
    vars: Vec<Var>,
    n: usize,
    data: &'a [u8],
    label: String,
    /// (variable or `_dta`, characteristic name, contents)
    chars: Vec<(String, String, String)>,
    strls: HashMap<(u64, u64), String>,
    vlabels: HashMap<String, Vec<(i32, String)>>,
}

fn encoding_for(release: u16) -> &'static encoding_rs::Encoding {
    if release >= 118 {
        encoding_rs::UTF_8
    } else {
        encoding_rs::WINDOWS_1252
    }
}

fn label_table(t: &[u8], be: bool, enc: &'static encoding_rs::Encoding) -> Result<Vec<(i32, String)>, String> {
    let mut r = Rd { b: t, pos: 0, be };
    let n = r.count(4)?;
    let txtlen = r.count(4)?;
    let mut off = Vec::with_capacity(n.min(t.len()));
    for _ in 0..n {
        off.push(r.u32()? as usize);
    }
    let mut val = Vec::with_capacity(n.min(t.len()));
    for _ in 0..n {
        val.push(r.u32()? as i32);
    }
    let txt = r.take(txtlen)?;
    Ok(off.iter().zip(val).map(|(o, v)| (v, cstr(enc, txt.get(*o..).unwrap_or(&[])))).collect())
}

fn read_old(b: &[u8]) -> Result<Parsed<'_>, String> {
    let release = b[0] as u16;
    if !(113..=115).contains(&release) {
        return Err(format!("the file is in Stata format {}, which Prism Codebook does not read; save it again from Stata 8 or later", release));
    }
    let be = match b.get(1) {
        Some(1) => true,
        Some(2) => false,
        _ => return Err("the file's byte order is not recorded; it may be damaged or not a Stata data file".into()),
    };
    let enc = encoding_for(release);
    let mut r = Rd { b, pos: 4, be };
    let k = r.u16()? as usize;
    let n = r.u32()? as usize;
    let label = cstr(enc, r.take(81)?);
    r.take(18)?;
    let mut types = Vec::with_capacity(k);
    for _ in 0..k {
        types.push(Ty::from_old(r.u8()?)?);
    }
    let names: Vec<String> = (0..k).map(|_| r.take(33).map(|s| cstr(enc, s))).collect::<Result<_, _>>()?;
    r.take(2 * (k + 1))?;
    let flen = if release == 113 { 12 } else { 49 };
    let fmts: Vec<String> = (0..k).map(|_| r.take(flen).map(|s| cstr(enc, s))).collect::<Result<_, _>>()?;
    let vlabs: Vec<String> = (0..k).map(|_| r.take(33).map(|s| cstr(enc, s))).collect::<Result<_, _>>()?;
    let labels: Vec<String> = (0..k).map(|_| r.take(81).map(|s| cstr(enc, s))).collect::<Result<_, _>>()?;
    let mut chars = Vec::new();
    loop {
        let t = r.u8()?;
        let len = r.count(4)?;
        if t == 0 && len == 0 {
            break;
        }
        let c = r.take(len)?;
        if t == 1 && len >= 66 {
            chars.push((cstr(enc, &c[..33]), cstr(enc, &c[33..66]), cstr(enc, &c[66..])));
        }
    }
    let vars: Vec<Var> = (0..k).map(|i| Var { name: names[i].clone(), ty: types[i], fmt: fmts[i].clone(), vlab: vlabs[i].clone(), label: labels[i].clone() }).collect();
    let width: usize = vars.iter().map(|v| v.ty.width()).sum();
    let data = r.take(width.checked_mul(n).ok_or("the file has an impossible size; it may be damaged")?)?;
    let mut vlabels = HashMap::new();
    while r.pos + 4 <= b.len() {
        let len = r.count(4)?;
        let name = cstr(enc, r.take(33)?);
        r.take(3)?;
        let t = r.take(len)?;
        vlabels.insert(name, label_table(t, be, enc)?);
    }
    Ok(Parsed { release, be, enc, vars, n, data, label, chars, strls: HashMap::new(), vlabels })
}

fn read_new(b: &[u8]) -> Result<Parsed<'_>, String> {
    let mut r = Rd { b, pos: 0, be: false };
    r.tag("<stata_dta>")?;
    r.tag("<header>")?;
    r.tag("<release>")?;
    let rel = String::from_utf8_lossy(r.take(3)?).to_string();
    let release: u16 = rel.parse().map_err(|_| "the file's format number cannot be read; it may be damaged".to_string())?;
    if !(117..=119).contains(&release) {
        return Err(format!("the file is in Stata format {}, which Prism Codebook does not read (it reads 113 to 115 and 117 to 119)", release));
    }
    r.tag("</release>")?;
    r.tag("<byteorder>")?;
    r.be = match r.take(3)? {
        b"MSF" => true,
        b"LSF" => false,
        _ => return Err("the file's byte order is not recorded; it may be damaged".into()),
    };
    r.tag("</byteorder>")?;
    let enc = encoding_for(release);
    r.tag("<K>")?;
    let k = if release >= 119 { r.count(4)? } else { r.u16()? as usize };
    r.tag("</K>")?;
    r.tag("<N>")?;
    let n = if release == 117 { r.count(4)? } else { r.count(8)? };
    r.tag("</N>")?;
    r.tag("<label>")?;
    let ll = if release == 117 { r.u8()? as usize } else { r.u16()? as usize };
    let label = cstr(enc, r.take(ll)?);
    r.tag("</label>")?;
    r.tag("<timestamp>")?;
    let tl = r.u8()? as usize;
    r.take(tl)?;
    r.tag("</timestamp>")?;
    r.tag("</header>")?;
    r.tag("<map>")?;
    r.take(14 * 8)?;
    r.tag("</map>")?;
    r.tag("<variable_types>")?;
    let mut types = Vec::with_capacity(k.min(b.len()));
    for _ in 0..k {
        types.push(Ty::from_new(r.u16()?)?);
    }
    r.tag("</variable_types>")?;
    let nlen = if release >= 118 { 129 } else { 33 };
    let fields = |r: &mut Rd<'_>, tag: &str, len: usize| -> Result<Vec<String>, String> {
        r.tag(&format!("<{}>", tag))?;
        let v: Vec<String> = (0..k).map(|_| r.take(len).map(|s| cstr(enc, s))).collect::<Result<_, _>>()?;
        r.tag(&format!("</{}>", tag))?;
        Ok(v)
    };
    let names = fields(&mut r, "varnames", nlen)?;
    r.tag("<sortlist>")?;
    r.take((k + 1) * if release >= 119 { 4 } else { 2 })?;
    r.tag("</sortlist>")?;
    let fmts = fields(&mut r, "formats", if release >= 118 { 57 } else { 49 })?;
    let vlabs = fields(&mut r, "value_label_names", nlen)?;
    let labels = fields(&mut r, "variable_labels", if release >= 118 { 321 } else { 81 })?;
    r.tag("<characteristics>")?;
    let mut chars = Vec::new();
    while r.peek("<ch>") {
        r.tag("<ch>")?;
        let len = r.count(4)?;
        let c = r.take(len)?;
        if c.len() >= 2 * nlen {
            chars.push((cstr(enc, &c[..nlen]), cstr(enc, &c[nlen..2 * nlen]), cstr(enc, &c[2 * nlen..])));
        }
        r.tag("</ch>")?;
    }
    r.tag("</characteristics>")?;
    let vars: Vec<Var> = (0..k).map(|i| Var { name: names[i].clone(), ty: types[i], fmt: fmts[i].clone(), vlab: vlabs[i].clone(), label: labels[i].clone() }).collect();
    let width: usize = vars.iter().map(|v| v.ty.width()).sum();
    r.tag("<data>")?;
    let data = r.take(width.checked_mul(n).ok_or("the file has an impossible size; it may be damaged")?)?;
    r.tag("</data>")?;
    r.tag("<strls>")?;
    let mut strls = HashMap::new();
    while r.peek("GSO") {
        r.take(3)?;
        let v = r.u32()? as u64;
        let o = if release == 117 { r.u32()? as u64 } else { r.u64()? };
        let _t = r.u8()?;
        let len = r.count(4)?;
        let s = r.take(len)?;
        strls.insert((v, o), cstr(enc, s));
    }
    r.tag("</strls>")?;
    r.tag("<value_labels>")?;
    let mut vlabels = HashMap::new();
    while r.peek("<lbl>") {
        r.tag("<lbl>")?;
        let len = r.count(4)?;
        let name = cstr(enc, r.take(nlen)?);
        r.take(3)?;
        let t = r.take(len)?;
        vlabels.insert(name, label_table(t, r.be, enc)?);
        r.tag("</lbl>")?;
    }
    r.tag("</value_labels>")?;
    Ok(Parsed { release, be: r.be, enc, vars, n, data, label, chars, strls, vlabels })
}

/// The (variable, observation) key of a strL cell.
fn strl_key(release: u16, be: bool, b: &[u8]) -> (u64, u64) {
    let vl = match release {
        117 => 4,
        118 => 2,
        _ => 3,
    };
    (uint_of(&b[..vl], be), uint_of(&b[vl..8], be))
}

/// Reads the `prismcodebook_missing` characteristic: `a=99|Prefer not to answer;b=98`.
fn parse_missing_char(s: &str) -> Vec<(u8, f64, Option<String>)> {
    let mut out = Vec::new();
    let mut entries = Vec::new();
    let mut cur = String::new();
    let mut esc = false;
    for c in s.chars() {
        if esc {
            cur.push(c);
            esc = false;
        } else if c == '\\' {
            esc = true;
            cur.push(c);
        } else if c == ';' {
            entries.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    entries.push(cur);
    for e in entries {
        let Some((l, rest)) = e.split_once('=') else { continue };
        let l = l.trim();
        if l.len() != 1 || !l.as_bytes()[0].is_ascii_lowercase() {
            continue;
        }
        let k = l.as_bytes()[0] - b'a' + 1;
        let (num, meaning) = match rest.split_once('|') {
            Some((n, m)) => (n, Some(unescape(m))),
            None => (rest, None),
        };
        if let Ok(x) = num.trim().parse::<f64>() {
            out.push((k, x, meaning));
        }
    }
    out
}

fn escape(s: &str) -> String {
    escape_sep(s, ';')
}

/// Escapes `\` and the separator `sep` with `\`.
fn escape_sep(s: &str, sep: char) -> String {
    s.replace('\\', "\\\\").replace(sep, &format!("\\{}", sep))
}

/// Splits on `sep` where it is not escaped, and unescapes each part.
fn split_escaped(s: &str, sep: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut esc = false;
    for c in s.chars() {
        if esc {
            cur.push(c);
            esc = false;
        } else if c == '\\' {
            esc = true;
        } else if c == sep {
            out.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    out.push(cur);
    out
}

/// Scale membership, the reverse flag and the scale range from a variable's characteristics.
fn scale_from_chars(chars: &[(String, String, String)], var: &str) -> ScaleInfo {
    let get = |n: &str| chars.iter().find(|(v, name, _)| v == var && name == n).map(|(_, _, c)| c.as_str());
    ScaleInfo {
        scales: get(CHAR_SCALES).map(|s| split_escaped(s, '|').into_iter().filter(|x| !x.is_empty()).collect()).unwrap_or_default(),
        reversed: get(CHAR_REVERSED).map(str::trim) == Some("1"),
        min: get(CHAR_MIN).and_then(|s| s.trim().parse().ok()),
        max: get(CHAR_MAX).and_then(|s| s.trim().parse().ok()),
    }
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut esc = false;
    for c in s.chars() {
        if esc {
            out.push(c);
            esc = false;
        } else if c == '\\' {
            esc = true;
        } else {
            out.push(c);
        }
    }
    out
}

/// The extended missing letter (1 for `.a`) and label of a reason written as `.a` or `.a (Refused)`.
fn ext_reason(r: &str) -> Option<(u8, Option<&str>)> {
    let b = r.as_bytes();
    if b.len() < 2 || b[0] != b'.' || !b[1].is_ascii_lowercase() {
        return None;
    }
    let k = b[1] - b'a' + 1;
    let rest = &r[2..];
    if rest.is_empty() {
        Some((k, None))
    } else if rest.starts_with(" (") && rest.ends_with(')') {
        Some((k, Some(&rest[2..rest.len() - 1])))
    } else {
        None
    }
}

/// Reads a Stata data file.
pub fn read_bytes(b: &[u8]) -> Result<RawTable, String> {
    let p = if b.starts_with(b"<stata_dta>") {
        read_new(b)?
    } else if b.len() >= 109 && matches!(b[0], 102..=115) {
        read_old(b)?
    } else {
        return Err("the file is not a Stata data file (.dta)".into());
    };
    let mut notes = Vec::new();
    let rec: usize = p.vars.iter().map(|v| v.ty.width()).sum();
    let mut off = 0usize;
    let mut columns = Vec::with_capacity(p.vars.len());
    for v in &p.vars {
        let at = |row: usize| &p.data[row * rec + off..row * rec + off + v.ty.width()];
        let mut col = RawColumn::text(&v.name, vec![]);
        col.label = v.label.clone();
        match v.ty {
            Ty::Str(_) => {
                let vals = (0..p.n).map(|r| Some(cstr(p.enc, at(r))).filter(|s| !s.is_empty())).collect();
                col.data = ColumnData::Text(vals);
            }
            Ty::StrL => {
                let vals = (0..p.n)
                    .map(|r| {
                        let key = strl_key(p.release, p.be, at(r));
                        if key == (0, 0) {
                            None
                        } else {
                            p.strls.get(&key).cloned().filter(|s| !s.is_empty())
                        }
                    })
                    .collect();
                col.data = ColumnData::Text(vals);
            }
            ty => {
                let mut vals: Vec<Val> = (0..p.n).map(|r| num_val(ty, at(r), p.be)).collect();
                let kind = time_kind(&v.fmt);
                let labels = p.vlabels.get(&v.vlab).filter(|_| !v.vlab.is_empty());
                let mut ext_labels: BTreeMap<u8, String> = BTreeMap::new();
                let mut plain: Vec<(i32, String)> = Vec::new();
                for (x, l) in labels.into_iter().flatten() {
                    let x = *x as i64;
                    if x > 2_147_483_620 {
                        let k = x - LONG_MISS;
                        if (1..=26).contains(&k) {
                            ext_labels.insert(k as u8, l.clone());
                        }
                    } else {
                        plain.push((x as i32, l.clone()));
                    }
                }
                // Codes Prism Codebook declared missing come back as the numbers they were.
                if kind == TimeKind::None {
                    if let Some((_, _, s)) = p.chars.iter().find(|(var, name, _)| var == &v.name && name == CHAR_MISSING) {
                        let codes = parse_missing_char(s);
                        for cell in vals.iter_mut() {
                            if let Val::Miss(k) = *cell {
                                if let Some((_, x, _)) = codes.iter().find(|(l, _, _)| *l == k) {
                                    *cell = Val::Num(*x);
                                }
                            }
                        }
                        for (k, x, m) in &codes {
                            col.missing.codes.push(MissingCode { value: Scalar::Num(*x), meaning: m.clone() });
                            col.extended_codes.push((letter(*k), *x));
                        }
                    }
                }
                for (r, cell) in vals.iter().enumerate() {
                    if let Val::Miss(k) = *cell {
                        if k > 0 {
                            let reason = match ext_labels.get(&k) {
                                Some(l) if !l.is_empty() => format!(".{} ({})", letter(k), l),
                                _ => format!(".{}", letter(k)),
                            };
                            col.sys_reasons.insert(r, reason);
                        }
                    }
                }
                match kind {
                    TimeKind::Date => {
                        col.data = ColumnData::Text(vals.iter().map(|c| if let Val::Num(x) = c { days_to_iso(*x) } else { None }).collect());
                        col.date = true;
                        col.value_labels = plain.iter().filter_map(|(x, l)| days_to_iso(*x as f64).map(|d| ValueLabel { value: Scalar::Text(d), label: l.clone() })).collect();
                    }
                    TimeKind::DateTime { leap } => {
                        col.data = ColumnData::Text(vals.iter().map(|c| if let Val::Num(x) = c { ms_to_text(*x, leap) } else { None }).collect());
                        notes.push(format!("`{}` holds date-times (Stata format {}); they were read as text in the form YYYY-MM-DD HH:MM:SS.", v.name, v.fmt));
                    }
                    other => {
                        col.data = ColumnData::Num(vals.iter().map(|c| if let Val::Num(x) = c { *x } else { f64::NAN }).collect());
                        col.decimals = fmt_decimals(&v.fmt);
                        col.value_labels = plain.iter().map(|(x, l)| ValueLabel { value: Scalar::Num(*x as f64), label: l.clone() }).collect();
                        if other == TimeKind::Other {
                            notes.push(format!("`{}` holds dates in Stata format {}; the numbers were kept as they are.", v.name, v.fmt));
                        }
                    }
                }
            }
        }
        col.scale = scale_from_chars(&p.chars, &v.name);
        off += v.ty.width();
        columns.push(col);
    }
    if !p.label.is_empty() {
        notes.push(format!("File label: {}", p.label));
    }
    Ok(RawTable { columns, n_rows: p.n, notes, ..Default::default() })
}

pub fn read(path: &std::path::Path) -> Result<RawTable, String> {
    let b = std::fs::read(path).map_err(|e| format!("the file could not be read: {}", e))?;
    read_bytes(&b)
}

// ---------------------------------------------------------------- writing

#[derive(Debug, Clone, PartialEq)]
pub struct StataWrite {
    pub bytes: Vec<u8>,
    /// What the Stata format could not hold, or holds differently, for the warning shown before writing.
    pub losses: Vec<String>,
    /// Names changed to meet Stata rules (old, new).
    pub renamed: Vec<(String, String)>,
}

fn reserved(s: &str) -> bool {
    const WORDS: &[&str] = &["_all", "_b", "byte", "_coef", "_cons", "double", "float", "if", "in", "int", "long", "_n", "_N", "_pi", "_pred", "_rc", "_skip", "strL", "using", "with"];
    if WORDS.contains(&s) {
        return true;
    }
    // str1 to str2045
    s.strip_prefix("str").and_then(|n| if n.starts_with('0') { None } else { n.parse::<u32>().ok() }).map(|n| (1..=2045).contains(&n)).unwrap_or(false)
}

fn name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || (!c.is_ascii() && c.is_alphabetic())
}

/// A valid Stata name: 1 to 32 characters, letters, digits and underscores, not starting with a digit, not reserved.
fn stata_name(name: &str) -> String {
    let mut s: String = name.chars().map(|c| if name_char(c) { c } else { '_' }).collect();
    if s.is_empty() || s.starts_with(|c: char| c.is_ascii_digit()) {
        s = format!("v{}", s);
    }
    let mut s: String = s.chars().take(32).collect();
    if reserved(&s) {
        if s.chars().count() >= 32 {
            s.pop();
        }
        s.push('_');
    }
    s
}

fn chars_prefix(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

fn truncate_bytes(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Num,
    Date,
    Text,
}

struct PlanVar {
    name: String,
    col: usize,
    kind: Kind,
    ty: Ty,
    fmt: String,
    label: String,
    /// Declared codes written as extended missing values: (letter, code, meaning).
    codes: Vec<(u8, f64, Option<String>)>,
    /// The value label set, sorted by value; named like the variable.
    labels: Vec<(i32, String)>,
    chars: Vec<(String, String)>,
}

struct Plan {
    vars: Vec<PlanVar>,
    label: String,
    timestamp: String,
}

fn plan(ds: &Dataset, data_label: &str, timestamp: &str) -> (Plan, Vec<String>, Vec<(String, String)>) {
    let mut losses: Vec<String> = Vec::new();
    let mut renamed = Vec::new();
    let mut used: Vec<String> = Vec::new();
    let mut vars = Vec::with_capacity(ds.columns.len());
    let mut lost_reasons = 0usize;
    // Variables grouped by how their declared codes are written, for one line each.
    let mut conversions: Vec<(String, Vec<String>)> = Vec::new();
    let limit = f64::from_bits(DOUBLE_MISS);
    for (ci, c) in ds.columns.iter().enumerate() {
        let v = &c.var;
        let base = stata_name(&v.name);
        let mut name = base.clone();
        let mut i = 2;
        while used.contains(&name) {
            let sfx = format!("_{}", i);
            name = format!("{}{}", chars_prefix(&base, 32 - sfx.len()), sfx);
            i += 1;
        }
        used.push(name.clone());
        if name != v.name {
            renamed.push((v.name.clone(), name.clone()));
        }
        let kind = match (&v.var_type, &c.data) {
            (VarType::Date, _) => Kind::Date,
            (_, ColumnData::Num(_)) => Kind::Num,
            (_, ColumnData::Text(_)) => Kind::Text,
        };
        // Extended missing values already given as reasons, with their labels.
        let mut reason_letters: BTreeSet<u8> = BTreeSet::new();
        let mut ext_labels: BTreeMap<u8, String> = BTreeMap::new();
        for r in c.sys_reasons.values() {
            match ext_reason(r) {
                Some((k, l)) if kind != Kind::Text => {
                    reason_letters.insert(k);
                    if let Some(l) = l {
                        ext_labels.entry(k).or_insert_with(|| l.to_string());
                    }
                }
                _ => lost_reasons += 1,
            }
        }
        let mut codes: Vec<(u8, f64, Option<String>)> = Vec::new();
        let mut labels: Vec<(i32, String)> = Vec::new();
        let m = &v.missing;
        let (ty, fmt) = match kind {
            Kind::Num => {
                let mut next = 1u8;
                let mut extra: Vec<String> = Vec::new();
                for code in &m.codes {
                    let Some(x) = code.value.as_f64() else {
                        extra.push(code.value.display());
                        continue;
                    };
                    while reason_letters.contains(&next) {
                        next += 1;
                    }
                    if next > 26 {
                        extra.push(fmt_num(x));
                        continue;
                    }
                    codes.push((next, x, code.meaning.clone()));
                    next += 1;
                }
                if !extra.is_empty() {
                    losses.push(format!("`{}`: Stata has 26 extended missing values; the declared code{} {} will be ordinary values.", v.name, if extra.len() == 1 { "" } else { "s" }, extra.join(", ")));
                }
                if let Some((lo, hi)) = m.range {
                    losses.push(format!("`{}`: a Stata file cannot declare the missing range {} to {}; those values stay in the data as ordinary numbers.", v.name, fmt_num(lo), fmt_num(hi)));
                }
                if !codes.is_empty() {
                    let d: Vec<String> = codes
                        .iter()
                        .map(|(k, x, mn)| match mn {
                            Some(mn) => format!("{} ({}) as .{}", fmt_num(*x), mn, letter(*k)),
                            None => format!("{} as .{}", fmt_num(*x), letter(*k)),
                        })
                        .collect();
                    let d = d.join(", ");
                    match conversions.iter_mut().find(|(k, _)| *k == d) {
                        Some((_, vs)) => vs.push(v.name.clone()),
                        None => conversions.push((d, vec![v.name.clone()])),
                    }
                }
                // The smallest type that holds every value written as a number.
                let (mut lo, mut hi, mut whole, mut too_big) = (0.0f64, 0.0f64, true, 0usize);
                if let ColumnData::Num(xs) = &c.data {
                    for &x in xs {
                        if x.is_nan() || codes.iter().any(|(_, cx, _)| *cx == x) {
                            continue;
                        }
                        if x >= limit {
                            too_big += 1;
                            continue;
                        }
                        lo = lo.min(x);
                        hi = hi.max(x);
                        whole &= x.fract() == 0.0;
                    }
                }
                if too_big > 0 {
                    losses.push(format!("`{}`: {} value{} larger than Stata's largest number will be written as missing.", v.name, too_big, if too_big == 1 { "" } else { "s" }));
                }
                let ty = if !whole {
                    Ty::Double
                } else if lo >= -127.0 && hi <= 100.0 {
                    Ty::Byte
                } else if lo >= -32_767.0 && hi <= 32_740.0 {
                    Ty::Int
                } else if lo >= -2_147_483_647.0 && hi <= 2_147_483_620.0 {
                    Ty::Long
                } else {
                    Ty::Double
                };
                let fmt = match (ty, v.decimals) {
                    (Ty::Double, Some(d)) if d > 0 => format!("%{}.{}f", (d as usize + 9).min(40), d),
                    (Ty::Double, _) => "%10.0g".to_string(),
                    _ => "%8.0g".to_string(),
                };
                let mut bad: Vec<String> = Vec::new();
                for l in &v.value_labels {
                    match l.value.as_f64() {
                        Some(x) if x.fract() == 0.0 && (LABEL_MIN..=LABEL_MAX).contains(&x) => labels.push((x as i32, l.label.clone())),
                        _ => bad.push(l.value.display()),
                    }
                }
                if !bad.is_empty() {
                    losses.push(format!("`{}`: Stata labels only whole numbers, so the label{} for {} will not be kept.", v.name, if bad.len() == 1 { "" } else { "s" }, bad.join(", ")));
                }
                for (k, x, mn) in &codes {
                    let text = mn.clone().or_else(|| v.value_labels.iter().find(|l| l.value.as_f64() == Some(*x)).map(|l| l.label.clone())).unwrap_or_else(|| fmt_num(*x));
                    ext_labels.insert(*k, text);
                }
                (ty, fmt)
            }
            Kind::Date => {
                if !m.codes.is_empty() || m.range.is_some() {
                    losses.push(format!("`{}`: missing codes on a date variable will not be kept.", v.name));
                }
                if !v.value_labels.is_empty() {
                    losses.push(format!("`{}`: value labels on a date variable will not be kept.", v.name));
                }
                (Ty::Long, "%td".to_string())
            }
            Kind::Text => {
                let mut w = 1usize;
                let mut blank_valid = false;
                if let ColumnData::Text(vs) = &c.data {
                    for s in vs.iter().flatten() {
                        w = w.max(s.len());
                        blank_valid |= s.is_empty();
                    }
                } else if let ColumnData::Num(xs) = &c.data {
                    for x in xs.iter().filter(|x| !x.is_nan()) {
                        w = w.max(fmt_num(*x).len());
                    }
                }
                if !m.codes.is_empty() {
                    let cs: Vec<String> = m.codes.iter().map(|c| format!("\"{}\"", c.value.display())).collect();
                    losses.push(format!("`{}`: Stata has no missing codes for text, so {} will be ordinary text.", v.name, cs.join(", ")));
                }
                if !v.value_labels.is_empty() {
                    losses.push(format!("`{}`: Stata cannot label text values; its {} value label{} will not be kept.", v.name, v.value_labels.len(), if v.value_labels.len() == 1 { "" } else { "s" }));
                }
                if blank_valid {
                    losses.push(format!("`{}`: blank answers counted as valid will read back as system missing; Stata text has no system missing.", v.name));
                }
                if w > 2045 {
                    (Ty::StrL, "%9s".to_string())
                } else {
                    (Ty::Str(w), format!("%{}s", w))
                }
            }
        };
        for (k, l) in &ext_labels {
            labels.push(((LONG_MISS + *k as i64) as i32, l.clone()));
        }
        labels.sort_by_key(|(x, _)| *x);
        labels.dedup_by_key(|(x, _)| *x);
        for (x, l) in labels.iter_mut() {
            let t = truncate_bytes(l, 32_000);
            if t.len() < l.len() {
                losses.push(format!("`{}`: the value label for {} was cut to 32,000 bytes.", v.name, x));
                *l = t.to_string();
            }
        }
        let mut label = v.label.clone();
        if label.chars().count() > 80 {
            label = chars_prefix(&label, 80);
            losses.push(format!("`{}`: the label was cut to 80 characters.", v.name));
        }
        let mut chars = vec![(CHAR_ID.to_string(), v.id.clone())];
        if !codes.is_empty() {
            let s: Vec<String> = codes
                .iter()
                .map(|(k, x, mn)| match mn {
                    Some(mn) => format!("{}={}|{}", letter(*k), fmt_num(*x), escape(mn)),
                    None => format!("{}={}", letter(*k), fmt_num(*x)),
                })
                .collect();
            chars.push((CHAR_MISSING.to_string(), s.join(";")));
        }
        // Scale membership: as many whole names as fit in one characteristic; the rest are listed as lost.
        let mut scales = String::new();
        let mut dropped: Vec<&str> = Vec::new();
        for sc in &v.scale.scales {
            let e = escape_sep(sc, '|');
            let sep = usize::from(!scales.is_empty());
            if scales.len() + sep + e.len() > CHAR_LIMIT {
                dropped.push(sc);
                continue;
            }
            if sep == 1 {
                scales.push('|');
            }
            scales.push_str(&e);
        }
        if !dropped.is_empty() {
            losses.push(format!(
                "`{}`: a Stata characteristic holds at most 67,784 bytes, so membership of {} scale{} will not be kept.",
                v.name,
                dropped.len(),
                if dropped.len() == 1 { "" } else { "s" }
            ));
        }
        if !scales.is_empty() {
            chars.push((CHAR_SCALES.to_string(), scales));
        }
        if v.scale.reversed {
            chars.push((CHAR_REVERSED.to_string(), "1".to_string()));
        }
        if let Some(x) = v.scale.min {
            chars.push((CHAR_MIN.to_string(), fmt_num(x)));
        }
        if let Some(x) = v.scale.max {
            chars.push((CHAR_MAX.to_string(), fmt_num(x)));
        }
        vars.push(PlanVar { name, col: ci, kind, ty, fmt, label, codes, labels, chars });
    }
    for (d, vs) in conversions {
        let names: Vec<String> = vs.iter().map(|n| format!("`{}`", n)).collect();
        let many = d.matches(" as .").count() > 1;
        losses.push(format!(
            "{}: Stata has no declared missing codes, so the code{} {} will be written as extended missing value{}, labelled with {} meaning. Stata treats {} as missing; Prism Codebook reads {} back as the code{}.",
            names.join(", "),
            if many { "s" } else { "" },
            d,
            if many { "s" } else { "" },
            if many { "their" } else { "its" },
            if many { "them" } else { "it" },
            if many { "them" } else { "it" },
            if many { "s" } else { "" },
        ));
    }
    if lost_reasons > 0 {
        losses.push(format!("{} reason code{} for system-missing values will not be kept; Stata keeps only the extended missing values .a to .z.", lost_reasons, if lost_reasons == 1 { "" } else { "s" }));
    }
    let mut label = data_label.to_string();
    if label.chars().count() > 80 {
        label = chars_prefix(&label, 80);
        losses.push("The dataset label was cut to 80 characters.".into());
    }
    if !ds.columns.is_empty() {
        losses.push("Measurement levels, notes and the plain-language explanations are not part of the Stata format; the sidecar dictionary keeps them.".into());
    }
    (Plan { vars, label, timestamp: timestamp.to_string() }, losses, renamed)
}

struct W {
    b: Vec<u8>,
    be: bool,
}

impl W {
    fn raw(&mut self, s: &[u8]) {
        self.b.extend_from_slice(s);
    }
    fn tag(&mut self, s: &str) {
        self.b.extend_from_slice(s.as_bytes());
    }
    fn uint(&mut self, v: u64, n: usize) {
        if self.be {
            for i in (0..n).rev() {
                self.b.push((v >> (8 * i)) as u8);
            }
        } else {
            for i in 0..n {
                self.b.push((v >> (8 * i)) as u8);
            }
        }
    }
    fn u8(&mut self, v: u8) {
        self.b.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.uint(v as u64, 2);
    }
    fn u32(&mut self, v: u32) {
        self.uint(v as u64, 4);
    }
    fn u64(&mut self, v: u64) {
        self.uint(v, 8);
    }
    /// A null-padded field of `n` bytes; the text keeps at least one null at the end.
    fn fixed(&mut self, s: &[u8], n: usize) {
        let m = s.len().min(n - 1);
        self.b.extend_from_slice(&s[..m]);
        self.b.resize(self.b.len() + n - m, 0);
    }
    fn pos(&self) -> u64 {
        self.b.len() as u64
    }
}

fn put_num(w: &mut W, ty: Ty, v: Val) {
    match (ty, v) {
        (Ty::Byte, Val::Num(x)) => w.u8(x as i8 as u8),
        (Ty::Byte, Val::Miss(k)) => w.u8((BYTE_MISS + k as i64) as u8),
        (Ty::Int, Val::Num(x)) => w.u16(x as i16 as u16),
        (Ty::Int, Val::Miss(k)) => w.u16((INT_MISS + k as i64) as u16),
        (Ty::Long, Val::Num(x)) => w.u32(x as i32 as u32),
        (Ty::Long, Val::Miss(k)) => w.u32((LONG_MISS + k as i64) as u32),
        (Ty::Float, Val::Num(x)) => w.u32((x as f32).to_bits()),
        (Ty::Float, Val::Miss(k)) => w.u32(FLOAT_MISS + ((k as u32) << 11)),
        (Ty::Double, Val::Num(x)) => w.u64(x.to_bits()),
        (Ty::Double, Val::Miss(k)) => w.u64(DOUBLE_MISS + ((k as u64) << 40)),
        (Ty::Str(_) | Ty::StrL, _) => {}
    }
}

/// The value written for a numeric or date cell.
fn num_cell(pv: &PlanVar, c: &Column, r: usize, limit: f64) -> Val {
    let reason = || c.sys_reasons.get(&r).and_then(|s| ext_reason(s)).map(|x| x.0).unwrap_or(0);
    match (pv.kind, c.data.get(r)) {
        (_, CellRef::Sys) => Val::Miss(reason()),
        (Kind::Date, CellRef::Text(t)) => iso_to_days(t).map(Val::Num).unwrap_or(Val::Miss(0)),
        (_, CellRef::Num(x)) => match pv.codes.iter().find(|(_, cx, _)| *cx == x) {
            Some((k, _, _)) => Val::Miss(*k),
            None if x >= limit => Val::Miss(0),
            None => Val::Num(x),
        },
        (_, CellRef::Text(t)) => t.trim().parse::<f64>().ok().filter(|x| x.is_finite() && *x < limit).map(Val::Num).unwrap_or(Val::Miss(0)),
    }
}

fn text_cell(c: &Column, r: usize) -> String {
    match c.data.get(r) {
        CellRef::Text(t) => t.to_string(),
        CellRef::Num(x) => fmt_num(x),
        CellRef::Sys => String::new(),
    }
}

/// Writes the plan in the given format (113 to 115 or 117 to 119) and byte order. Prism Codebook writes 118 or 119
/// little-endian; the other formats are for the tests of the reader.
fn encode(ds: &Dataset, p: &Plan, release: u16, be: bool) -> Vec<u8> {
    let enc = encoding_for(release);
    let tx = |s: &str| -> Vec<u8> { if release >= 118 { s.as_bytes().to_vec() } else { enc.encode(s).0.into_owned() } };
    let mut w = W { b: Vec::new(), be };
    let k = p.vars.len();
    let n = ds.n_rows();
    let old = release < 117;
    let nlen = if release >= 118 { 129 } else { 33 };
    let llen = if release >= 118 { 321 } else { 81 };
    let flen = match release {
        113 => 12,
        114..=117 => 49,
        _ => 57,
    };
    let mut map = [0u64; 14];
    let mut map_at = 0usize;
    if old {
        w.u8(release as u8);
        w.u8(if be { 1 } else { 2 });
        w.u8(1);
        w.u8(0);
        w.u16(k as u16);
        w.u32(n as u32);
        w.fixed(&tx(&p.label), 81);
        w.fixed(&tx(&p.timestamp), 18);
        for v in &p.vars {
            w.u8(v.ty.old_code());
        }
    } else {
        w.tag("<stata_dta><header><release>");
        w.tag(&release.to_string());
        w.tag("</release><byteorder>");
        w.tag(if be { "MSF" } else { "LSF" });
        w.tag("</byteorder><K>");
        if release >= 119 {
            w.u32(k as u32);
        } else {
            w.u16(k as u16);
        }
        w.tag("</K><N>");
        if release == 117 {
            w.u32(n as u32);
        } else {
            w.u64(n as u64);
        }
        w.tag("</N><label>");
        let l = tx(&p.label);
        if release == 117 {
            w.u8(l.len() as u8);
        } else {
            w.u16(l.len() as u16);
        }
        w.raw(&l);
        w.tag("</label><timestamp>");
        let t = tx(&p.timestamp);
        w.u8(t.len() as u8);
        w.raw(&t);
        w.tag("</timestamp></header>");
        map[1] = w.pos();
        w.tag("<map>");
        map_at = w.b.len();
        for _ in 0..14 {
            w.u64(0);
        }
        w.tag("</map>");
        map[2] = w.pos();
        w.tag("<variable_types>");
        for v in &p.vars {
            w.u16(v.ty.new_code());
        }
        w.tag("</variable_types>");
    }
    let mut section = |w: &mut W, i: usize, name: &str, body: &mut dyn FnMut(&mut W)| {
        if old {
            body(w);
        } else {
            map[i] = w.pos();
            w.tag(&format!("<{}>", name));
            body(w);
            w.tag(&format!("</{}>", name));
        }
    };
    section(&mut w, 3, "varnames", &mut |w| {
        for v in &p.vars {
            w.fixed(&tx(&v.name), nlen);
        }
    });
    section(&mut w, 4, "sortlist", &mut |w| {
        let size = if release >= 119 { 4 } else { 2 };
        w.raw(&vec![0u8; size * (k + 1)]);
    });
    section(&mut w, 5, "formats", &mut |w| {
        for v in &p.vars {
            w.fixed(v.fmt.as_bytes(), flen);
        }
    });
    section(&mut w, 6, "value_label_names", &mut |w| {
        for v in &p.vars {
            let name = if v.labels.is_empty() { Vec::new() } else { tx(&v.name) };
            w.fixed(&name, nlen);
        }
    });
    section(&mut w, 7, "variable_labels", &mut |w| {
        for v in &p.vars {
            w.fixed(&tx(&v.label), llen);
        }
    });
    section(&mut w, 8, "characteristics", &mut |w| {
        for v in &p.vars {
            for (name, contents) in &v.chars {
                let c = tx(contents);
                if old {
                    w.u8(1);
                    w.u32((2 * nlen + c.len() + 1) as u32);
                } else {
                    w.tag("<ch>");
                    w.u32((2 * nlen + c.len() + 1) as u32);
                }
                w.fixed(&tx(&v.name), nlen);
                w.fixed(name.as_bytes(), nlen);
                w.raw(&c);
                w.u8(0);
                if !old {
                    w.tag("</ch>");
                }
            }
        }
        if old {
            w.u8(0);
            w.u32(0);
        }
    });
    let limit = f64::from_bits(DOUBLE_MISS);
    let mut gsos: Vec<(u64, u64, Vec<u8>)> = Vec::new();
    section(&mut w, 9, "data", &mut |w| {
        for r in 0..n {
            for (j, v) in p.vars.iter().enumerate() {
                let c = &ds.columns[v.col];
                match v.ty {
                    Ty::Str(width) => {
                        let t = tx(&text_cell(c, r));
                        let t = &t[..t.len().min(width)];
                        w.raw(t);
                        w.raw(&vec![0u8; width - t.len()]);
                    }
                    Ty::StrL => {
                        let t = text_cell(c, r);
                        let (vv, oo) = if t.is_empty() { (0u64, 0u64) } else { (j as u64 + 1, r as u64 + 1) };
                        if !t.is_empty() {
                            let mut bytes = tx(&t);
                            bytes.push(0);
                            gsos.push((vv, oo, bytes));
                        }
                        match release {
                            117 => {
                                w.u32(vv as u32);
                                w.u32(oo as u32);
                            }
                            _ => {
                                let vl = if release == 118 { 2 } else { 3 };
                                w.uint(vv, vl);
                                w.uint(oo, 8 - vl);
                            }
                        }
                    }
                    ty => put_num(w, ty, num_cell(v, c, r, limit)),
                }
            }
        }
    });
    if !old {
        section(&mut w, 10, "strls", &mut |w| {
            for (v, o, bytes) in &gsos {
                w.tag("GSO");
                w.u32(*v as u32);
                if release == 117 {
                    w.u32(*o as u32);
                } else {
                    w.u64(*o);
                }
                w.u8(130);
                w.u32(bytes.len() as u32);
                w.raw(bytes);
            }
        });
    }
    section(&mut w, 11, "value_labels", &mut |w| {
        for v in p.vars.iter().filter(|v| !v.labels.is_empty()) {
            let mut txt: Vec<u8> = Vec::new();
            let mut offs = Vec::new();
            for (_, l) in &v.labels {
                offs.push(txt.len() as u32);
                txt.extend_from_slice(&tx(l));
                txt.push(0);
            }
            let nl = v.labels.len();
            let len = 8 + 8 * nl + txt.len();
            if !old {
                w.tag("<lbl>");
            }
            w.u32(len as u32);
            w.fixed(&tx(&v.name), nlen);
            w.raw(&[0, 0, 0]);
            w.u32(nl as u32);
            w.u32(txt.len() as u32);
            for o in &offs {
                w.u32(*o);
            }
            for (x, _) in &v.labels {
                w.u32(*x as u32);
            }
            w.raw(&txt);
            if !old {
                w.tag("</lbl>");
            }
        }
    });
    if !old {
        map[12] = w.pos();
        w.tag("</stata_dta>");
        map[13] = w.pos();
        let mut m = W { b: Vec::new(), be };
        for x in map {
            m.u64(x);
        }
        w.b[map_at..map_at + 14 * 8].copy_from_slice(&m.b);
    }
    w.b
}

/// Writes the dataset as a Stata data file: format 118 (119 with more than 32,767 variables), little-endian, UTF-8.
/// `timestamp` is `dd Mon yyyy hh:mm`, passed in so that output can be reproduced.
pub fn write(ds: &Dataset, data_label: &str, timestamp: &str) -> StataWrite {
    let (p, losses, renamed) = plan(ds, data_label, timestamp);
    let release = if p.vars.len() > 32_767 { 119 } else { 118 };
    StataWrite { bytes: encode(ds, &p, release, false), losses, renamed }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn col(var: Variable, data: ColumnData) -> Column {
        Column { var, data, sys_reasons: BTreeMap::new() }
    }

    /// Every type, labels, a date, a long text, declared codes and extended missing reasons.
    fn sample() -> Dataset {
        let mut id = Variable::new("v1", "RespondentID", VarType::Text, Origin::Source);
        id.label = "Respondent identifier".into();
        let mut q = Variable::new("v2", "trust_1", VarType::Numeric, Origin::Source);
        q.label = "I trust my team".into();
        q.value_labels = vec![
            ValueLabel { value: Scalar::Num(1.0), label: "Strongly disagree".into() },
            ValueLabel { value: Scalar::Num(5.0), label: "Strongly agree".into() },
            ValueLabel { value: Scalar::Num(99.0), label: "Prefer not to answer".into() },
        ];
        q.missing.codes.push(MissingCode { value: Scalar::Num(99.0), meaning: Some("Prefer not to answer".into()) });
        q.missing.codes.push(MissingCode { value: Scalar::Num(98.0), meaning: Some("Don't know; unsure".into()) });
        let mut big = Variable::new("v3", "income", VarType::Numeric, Origin::Source);
        big.decimals = Some(2);
        let ints = Variable::new("v4", "count", VarType::Numeric, Origin::Source);
        let longs = Variable::new("v5", "population", VarType::Numeric, Origin::Source);
        let d = Variable::new("v6", "start date", VarType::Date, Origin::Source);
        let t = Variable::new("v7", "comment", VarType::Text, Origin::Source);
        let long = format!("{}\u{2603}", "x".repeat(3000));
        let mut cols = vec![
            col(id, ColumnData::Text(vec![Some("0017".into()), Some("0018".into()), Some("0019".into())])),
            col(q, ColumnData::Num(vec![1.0, 99.0, f64::NAN])),
            col(big, ColumnData::Num(vec![52000.5, -0.25, 0.1 + 0.2])),
            col(ints, ColumnData::Num(vec![1000.0, -32767.0, f64::NAN])),
            col(longs, ColumnData::Num(vec![2_000_000_000.0, 0.0, 98.0])),
            col(d, ColumnData::Text(vec![Some("2026-03-04".into()), None, Some("1959-12-31".into())])),
            col(t, ColumnData::Text(vec![Some(long), Some("caf\u{e9} \u{2603}".into()), None])),
        ];
        cols[1].data = ColumnData::Num(vec![1.0, 99.0, 98.0]);
        cols[3].sys_reasons.insert(2, ".c (Refused)".into());
        cols[5].sys_reasons.insert(1, ".b".into());
        Dataset { columns: cols, rows: vec![1, 2, 3], lookups: Default::default() }
    }

    fn by<'a>(raw: &'a RawTable, name: &str) -> &'a RawColumn {
        raw.columns.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("no column {}", name))
    }

    #[test]
    fn round_trip_keeps_types_labels_dates_and_codes() {
        let ds = sample();
        let out = write(&ds, "Synthetic test", "08 Dec 2026 12:00");
        assert!(out.renamed.contains(&("start date".to_string(), "start_date".to_string())));
        let text = out.losses.join("\n");
        assert!(text.contains("99 (Prefer not to answer) as .a, 98 (Don't know; unsure) as .b"), "{}", text);
        let raw = read_bytes(&out.bytes).unwrap();
        assert_eq!(raw.n_rows, 3);
        assert!(raw.notes.contains(&"File label: Synthetic test".to_string()));
        let id = by(&raw, "RespondentID");
        assert_eq!(id.label, "Respondent identifier");
        assert_eq!(id.data.get(0), CellRef::Text("0017"));
        let q = by(&raw, "trust_1");
        assert_eq!(q.label, "I trust my team");
        assert_eq!((q.data.get(0), q.data.get(1), q.data.get(2)), (CellRef::Num(1.0), CellRef::Num(99.0), CellRef::Num(98.0)));
        assert_eq!(q.missing.codes, ds.columns[1].var.missing.codes);
        assert_eq!(q.value_labels, ds.columns[1].var.value_labels);
        assert_eq!(q.extended_codes, vec![('a', 99.0), ('b', 98.0)]);
        assert!(q.sys_reasons.is_empty());
        let inc = by(&raw, "income");
        assert_eq!(inc.data, ds.columns[2].data);
        assert_eq!(inc.decimals, Some(2));
        let cnt = by(&raw, "count");
        assert_eq!((cnt.data.get(0), cnt.data.get(1), cnt.data.get(2)), (CellRef::Num(1000.0), CellRef::Num(-32767.0), CellRef::Sys));
        assert_eq!(cnt.sys_reasons.get(&2).map(String::as_str), Some(".c (Refused)"));
        assert_eq!(by(&raw, "population").data, ds.columns[4].data);
        let d = by(&raw, "start_date");
        assert!(d.date);
        assert_eq!((d.data.get(0), d.data.get(1), d.data.get(2)), (CellRef::Text("2026-03-04"), CellRef::Sys, CellRef::Text("1959-12-31")));
        assert_eq!(d.sys_reasons.get(&1).map(String::as_str), Some(".b"));
        let t = by(&raw, "comment");
        assert_eq!(t.data, ds.columns[6].data);
        // The smallest types: byte, double, int, long, long (date), str4, strL.
        let p = plan(&ds, "", "").0;
        let tys: Vec<Ty> = p.vars.iter().map(|v| v.ty).collect();
        assert_eq!(tys, vec![Ty::Str(4), Ty::Byte, Ty::Double, Ty::Int, Ty::Long, Ty::Long, Ty::StrL]);
    }

    #[test]
    fn output_is_reproducible_and_carries_ids() {
        let ds = sample();
        let a = write(&ds, "x", "08 Dec 2026 12:00").bytes;
        assert_eq!(a, write(&ds, "x", "08 Dec 2026 12:00").bytes);
        let p = read_new(&a).unwrap();
        assert_eq!(p.release, 118);
        assert!(p.chars.iter().any(|(v, n, c)| v == "trust_1" && n == CHAR_ID && c == "v2"));
        assert!(p.chars.iter().any(|(v, n, c)| v == "trust_1" && n == CHAR_MISSING && c == "a=99|Prefer not to answer;b=98|Don't know\\; unsure"));
        // The .a label carries the meaning.
        let l = &p.vlabels["trust_1"];
        assert!(l.contains(&((LONG_MISS + 1) as i32, "Prefer not to answer".to_string())));
        assert!(l.windows(2).all(|w| w[0].0 < w[1].0), "sorted by value");
    }

    #[test]
    fn extended_missing_without_our_characteristic_is_system_missing_with_a_reason() {
        let mut ds = sample();
        // Drop the declared codes: 99 and 98 are now ordinary values.
        ds.columns[1].var.missing.codes.clear();
        ds.columns[1].data = ColumnData::Num(vec![1.0, f64::NAN, f64::NAN]);
        ds.columns[1].sys_reasons.insert(1, ".a (Refused)".into());
        ds.columns[1].sys_reasons.insert(2, "not a number".into());
        let out = write(&ds, "", "");
        assert!(out.losses.iter().any(|l| l.starts_with("1 reason code for system-missing values")), "{:?}", out.losses);
        let raw = read_bytes(&out.bytes).unwrap();
        let q = by(&raw, "trust_1");
        assert!(q.missing.codes.is_empty());
        assert_eq!(q.data.get(1), CellRef::Sys);
        assert_eq!(q.sys_reasons.get(&1).map(String::as_str), Some(".a (Refused)"));
        assert_eq!(q.sys_reasons.get(&2), None);
    }

    #[test]
    fn declared_codes_skip_letters_already_used_by_reasons() {
        let mut ds = sample();
        ds.columns[1].data = ColumnData::Num(vec![1.0, 99.0, f64::NAN]);
        ds.columns[1].sys_reasons.insert(2, ".a (Refused)".into());
        let p = plan(&ds, "", "").0;
        assert_eq!(p.vars[1].codes.iter().map(|c| c.0).collect::<Vec<_>>(), vec![2, 3]);
        let raw = read_bytes(&write(&ds, "", "").bytes).unwrap();
        let q = by(&raw, "trust_1");
        assert_eq!(q.data.get(1), CellRef::Num(99.0));
        assert_eq!(q.data.get(2), CellRef::Sys);
        assert_eq!(q.sys_reasons.get(&2).map(String::as_str), Some(".a (Refused)"));
        assert_eq!(q.extended_codes, vec![('b', 99.0), ('c', 98.0)]);
    }

    #[test]
    fn losses_list_what_stata_cannot_hold() {
        let mut ds = sample();
        ds.columns[2].var.missing.range = Some((-9.0, -1.0));
        ds.columns[2].var.value_labels.push(ValueLabel { value: Scalar::Num(2.5), label: "half".into() });
        ds.columns[6].var.missing.codes.push(MissingCode { value: Scalar::Text("NA".into()), meaning: None });
        ds.columns[6].var.value_labels.push(ValueLabel { value: Scalar::Text("x".into()), label: "X".into() });
        ds.columns[0].var.label = "y".repeat(90);
        let out = write(&ds, "", "");
        let t = out.losses.join("\n");
        for want in ["missing range -9 to -1", "the label for 2.5", "\"NA\" will be ordinary text", "cannot label text values", "`RespondentID`: the label was cut to 80 characters", "Measurement levels"] {
            assert!(t.contains(want), "missing {:?} in {}", want, t);
        }
        let raw = read_bytes(&out.bytes).unwrap();
        assert_eq!(by(&raw, "RespondentID").label, "y".repeat(80));
        assert_eq!(by(&raw, "income").missing.range, None);
    }

    #[test]
    fn names_follow_stata_rules() {
        assert_eq!(stata_name("start date"), "start_date");
        assert_eq!(stata_name("1st"), "v1st");
        assert_eq!(stata_name(""), "v");
        assert_eq!(stata_name("_n"), "_n_");
        assert_eq!(stata_name("int"), "int_");
        assert_eq!(stata_name("str80"), "str80_");
        assert_eq!(stata_name("strL"), "strL_");
        assert_eq!(stata_name("str2046"), "str2046");
        assert_eq!(stata_name("caf\u{e9}"), "caf\u{e9}");
        assert_eq!(stata_name(&"a".repeat(40)).len(), 32);
        let mut ds = sample();
        ds.columns[2].var.name = "trust-1".into();
        ds.columns[3].var.name = "a".repeat(40);
        ds.columns[4].var.name = format!("{}b", "a".repeat(40));
        let out = write(&ds, "", "");
        assert!(out.renamed.contains(&("trust-1".to_string(), "trust_1_2".to_string())));
        assert!(out.renamed.contains(&(format!("{}b", "a".repeat(40)), format!("{}_2", "a".repeat(30)))));
        let raw = read_bytes(&out.bytes).unwrap();
        assert!(raw.columns.iter().any(|c| c.name == "trust_1_2"));
    }

    /// The sample without what the older formats cannot hold (strL), in Windows-1252 text.
    fn old_sample() -> Dataset {
        let mut ds = sample();
        ds.columns[6].data = ColumnData::Text(vec![Some("x".repeat(200)), Some("caf\u{e9}".into()), None]);
        ds
    }

    #[test]
    fn every_format_and_byte_order_reads_the_same() {
        let ds = old_sample();
        let p = plan(&ds, "Synthetic test", "08 Dec 2026 12:00").0;
        let reference = read_bytes(&encode(&ds, &p, 118, false)).unwrap();
        assert_eq!(by(&reference, "comment").data.get(1), CellRef::Text("caf\u{e9}"));
        for release in [114u16, 115, 117, 118, 119] {
            for be in [false, true] {
                let bytes = encode(&ds, &p, release, be);
                let raw = read_bytes(&bytes).unwrap_or_else(|e| panic!("{} {}: {}", release, be, e));
                assert_eq!(format!("{:?}", raw), format!("{:?}", reference), "format {} big-endian {}", release, be);
            }
        }
        // strL in both byte orders and in 117 and 119 (text that Windows-1252 can hold, for 117).
        let mut ds = sample();
        ds.columns[6].data = ColumnData::Text(vec![Some(format!("{}\u{e9}", "x".repeat(3000))), Some("caf\u{e9}".into()), None]);
        let p = plan(&ds, "", "").0;
        let reference = read_bytes(&encode(&ds, &p, 118, false)).unwrap();
        for release in [117u16, 118, 119] {
            for be in [false, true] {
                assert_eq!(format!("{:?}", read_bytes(&encode(&ds, &p, release, be)).unwrap()), format!("{:?}", reference), "format {} big-endian {}", release, be);
            }
        }
    }

    #[test]
    fn floats_and_missing_values_of_every_type_decode() {
        for (ty, k) in [(Ty::Byte, 0u8), (Ty::Int, 3), (Ty::Long, 26), (Ty::Float, 1), (Ty::Double, 2)] {
            for be in [false, true] {
                let mut w = W { b: Vec::new(), be };
                put_num(&mut w, ty, Val::Miss(k));
                put_num(&mut w, ty, Val::Num(-5.0));
                assert_eq!(num_val(ty, &w.b, be), Val::Miss(k), "{:?}", ty);
                assert_eq!(num_val(ty, &w.b[ty.width()..], be), Val::Num(-5.0), "{:?}", ty);
            }
        }
        let mut w = W { b: Vec::new(), be: false };
        put_num(&mut w, Ty::Float, Val::Num(0.5));
        assert_eq!(num_val(Ty::Float, &w.b, false), Val::Num(0.5));
    }

    #[test]
    fn dates_and_date_times_convert() {
        assert_eq!(iso_to_days("1960-01-01"), Some(0.0));
        assert_eq!(iso_to_days("2026-03-04").and_then(days_to_iso).as_deref(), Some("2026-03-04"));
        assert_eq!(days_to_iso(-1.0).as_deref(), Some("1959-12-31"));
        assert_eq!(ms_to_text(0.0, false).as_deref(), Some("1960-01-01 00:00:00"));
        assert_eq!(ms_to_text(-1.0, false).as_deref(), Some("1959-12-31 23:59:59"));
        let ms = |iso: &str, h: i64, m: i64, s: i64| (iso_to_days(iso).unwrap() * 86_400_000.0) + ((h * 3600 + m * 60 + s) * 1000) as f64;
        assert_eq!(ms_to_text(ms("2026-03-04", 9, 30, 15) + 500.0, false).as_deref(), Some("2026-03-04 09:30:15"));
        // %tC counts the 27 leap seconds since 1972.
        assert_eq!(ms_to_text(ms("2026-03-04", 9, 30, 15) + 27_000.0, true).as_deref(), Some("2026-03-04 09:30:15"));
        assert_eq!(ms_to_text(ms("1972-07-01", 0, 0, 0) + 1_000.0, true).as_deref(), Some("1972-07-01 00:00:00"));
        assert_eq!(ms_to_text(ms("1972-06-30", 23, 59, 59), true).as_deref(), Some("1972-06-30 23:59:59"));
        assert_eq!(ms_to_text(ms("1972-07-01", 0, 0, 0), true).as_deref(), Some("1972-06-30 23:59:59"));
        assert_eq!(time_kind("%td"), TimeKind::Date);
        assert_eq!(time_kind("%tdDD/NN/CCYY"), TimeKind::Date);
        assert_eq!(time_kind("%-d"), TimeKind::Date);
        assert_eq!(time_kind("%tcCCYY-NN-DD_HH:MM:SS"), TimeKind::DateTime { leap: false });
        assert_eq!(time_kind("%tC"), TimeKind::DateTime { leap: true });
        assert_eq!(time_kind("%tm"), TimeKind::Other);
        assert_eq!(time_kind("%9.0g"), TimeKind::None);
        assert_eq!(fmt_decimals("%9.2f"), Some(2));
        assert_eq!(fmt_decimals("%-12.3fc"), Some(3));
        assert_eq!(fmt_decimals("%9.0g"), None);
    }

    #[test]
    fn the_missing_characteristic_reads_back() {
        let c = parse_missing_char("a=99|Prefer not to answer;b=98|Don't know\\; unsure;c=-9");
        assert_eq!(c, vec![(1, 99.0, Some("Prefer not to answer".into())), (2, 98.0, Some("Don't know; unsure".into())), (3, -9.0, None)]);
        assert_eq!(ext_reason(".a (Refused)"), Some((1, Some("Refused"))));
        assert_eq!(ext_reason(".z"), Some((26, None)));
        assert_eq!(ext_reason("not a number"), None);
    }

    #[test]
    fn scales_reversed_items_and_ranges_round_trip() {
        let mut ds = sample();
        ds.columns[1].var.scale = ScaleInfo { scales: vec!["Trust".into(), "Team | climate".into(), "C:\\x".into()], reversed: true, min: Some(1.0), max: Some(5.0) };
        ds.columns[2].var.scale = ScaleInfo { scales: vec![], reversed: false, min: Some(-0.5), max: Some(0.1 + 0.2) };
        ds.columns[6].var.scale.scales = vec!["Comments".into()];
        let out = write(&ds, "", "");
        assert!(!out.losses.join("\n").contains("scale"), "{:?}", out.losses);
        let p = read_new(&out.bytes).unwrap();
        assert!(p.chars.iter().any(|(v, n, c)| v == "trust_1" && n == CHAR_SCALES && c == "Trust|Team \\| climate|C:\\\\x"));
        assert!(p.chars.iter().any(|(v, n, c)| v == "trust_1" && n == CHAR_REVERSED && c == "1"));
        assert!(p.chars.iter().any(|(v, n, c)| v == "income" && n == CHAR_MAX && c == "0.30000000000000004"));
        assert!(!p.chars.iter().any(|(v, n, _)| v == "count" && n.starts_with("prismcodebook_") && n != CHAR_ID));
        let raw = read_bytes(&out.bytes).unwrap();
        assert_eq!(by(&raw, "trust_1").scale, ds.columns[1].var.scale);
        assert_eq!(by(&raw, "income").scale, ds.columns[2].var.scale);
        assert_eq!(by(&raw, "comment").scale, ds.columns[6].var.scale);
        assert_eq!(by(&raw, "count").scale, ScaleInfo::default());
        // The same in the older formats and in both byte orders (with text the older formats can hold).
        let mut ds = old_sample();
        ds.columns[1].var.scale = ScaleInfo { scales: vec!["Trust".into(), "Team | climate".into()], reversed: true, min: Some(1.0), max: Some(5.0) };
        let pl = plan(&ds, "", "").0;
        for release in [114u16, 115, 117, 119] {
            for be in [false, true] {
                let raw = read_bytes(&encode(&ds, &pl, release, be)).unwrap();
                assert_eq!(by(&raw, "trust_1").scale, ds.columns[1].var.scale, "format {} big-endian {}", release, be);
            }
        }
    }

    #[test]
    fn files_without_scale_characteristics_read_as_before() {
        let raw = read_bytes(&write(&sample(), "", "").bytes).unwrap();
        assert!(raw.columns.iter().all(|c| c.scale == ScaleInfo::default()));
        let raw = read_bytes(&std::fs::read(fixture("wave1_118.dta")).unwrap()).unwrap();
        assert!(raw.columns.iter().all(|c| c.scale == ScaleInfo::default()));
        assert_eq!(split_escaped("a\\|b|c\\\\|", '|'), vec!["a|b".to_string(), "c\\".into(), "".into()]);
    }

    #[test]
    fn scale_names_beyond_the_characteristic_limit_are_listed_as_lost() {
        let mut ds = sample();
        ds.columns[1].var.scale.scales = vec!["A".into(), "x".repeat(CHAR_LIMIT), "B".into()];
        let out = write(&ds, "", "");
        let t = out.losses.join("\n");
        assert!(t.contains("`trust_1`: a Stata characteristic holds at most 67,784 bytes, so membership of 1 scale will not be kept."), "{}", t);
        let raw = read_bytes(&out.bytes).unwrap();
        assert_eq!(by(&raw, "trust_1").scale.scales, vec!["A".to_string(), "B".into()]);
    }

    fn fixture(name: &str) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures").join(name)
    }

    /// The files Stata itself wrote from wave1.csv (tools/make_stata_fixtures.do) in formats 118, 117 and 115.
    #[test]
    fn files_written_by_stata_read_the_same_in_every_format() {
        let mut tables = Vec::new();
        for (file, release) in [("wave1_118.dta", 118u16), ("wave1_117.dta", 117), ("wave1_115.dta", 115)] {
            let b = std::fs::read(fixture(file)).unwrap();
            let p = if release >= 117 { read_new(&b) } else { read_old(&b) }.unwrap();
            assert_eq!(p.release, release, "{}", file);
            assert_eq!(crate::detect_format(&fixture(file)).unwrap(), prismcodebook_core::table::SourceFormat::Stata);
            tables.push(read_bytes(&b).unwrap());
        }
        for t in &tables[1..] {
            assert_eq!(format!("{:?}", t), format!("{:?}", tables[0]));
        }
        let t = &tables[0];
        assert_eq!(t.n_rows, 200);
        assert!(t.notes.contains(&"File label: Synthetic wave 1 for Prism Codebook tests".to_string()), "{:?}", t.notes);
        assert!(t.notes.iter().any(|n| n.starts_with("`submitted` holds date-times")), "{:?}", t.notes);
        assert!(t.notes.iter().any(|n| n.starts_with("`month` holds dates in Stata format %tm")), "{:?}", t.notes);
        assert_eq!(by(t, "RespondentID").data.get(0), CellRef::Text("0001"));
        assert_eq!(by(t, "RespondentID").label, "Respondent identifier");
        let t1 = by(t, "trust_1");
        assert_eq!(t1.label, "I trust my team");
        assert_eq!(t1.value_labels.len(), 5);
        assert_eq!(t1.value_labels[4], ValueLabel { value: Scalar::Num(5.0), label: "Strongly agree".into() });
        assert_eq!(t1.data.get(2), CellRef::Sys);
        assert_eq!(t1.sys_reasons.get(&2).map(String::as_str), Some(".a (Refused)"));
        assert_eq!(by(t, "sat_2").sys_reasons.get(&4).map(String::as_str), Some(".b (Don't know)"));
        assert_eq!(by(t, "age").sys_reasons.get(&9).map(String::as_str), Some(".b"));
        let note = by(t, "note");
        assert!(matches!(note.data.get(0), CellRef::Text(s) if s.len() == 215 && s.ends_with("End.")));
        assert_eq!(note.data.get(1), CellRef::Text("Short note."));
        assert_eq!(note.data.get(2), CellRef::Sys);
        let d = by(t, "startdate");
        assert!(d.date);
        assert_eq!(d.data.get(0), CellRef::Text("2026-03-02"));
        assert_eq!(d.data.get(3), CellRef::Sys);
        assert_eq!(d.sys_reasons.get(&3).map(String::as_str), Some(".a"));
        assert_eq!(by(t, "submitted").data.get(0), CellRef::Text("2026-03-01 09:31:16"));
        assert_eq!(by(t, "month").data.get(0), CellRef::Num(794.0));
        assert_eq!(by(t, "weight").data.get(0), CellRef::Num(1.125));
        // Every other value is the CSV's.
        let csv = std::fs::read_to_string(fixture("wave1.csv")).unwrap();
        let rows = crate::csv::parse(&csv, ',');
        let changed = [("trust_1", 2usize), ("trust_3", 6), ("sat_2", 4), ("age", 9)];
        for (k, name) in rows[0].iter().enumerate() {
            let c = by(t, name);
            for r in 0..200 {
                let want = rows[r + 1][k].as_str();
                let got = match c.data.get(r) {
                    CellRef::Sys => String::new(),
                    CellRef::Num(x) => fmt_num(x),
                    CellRef::Text(s) => s.to_string(),
                };
                if changed.contains(&(name.as_str(), r)) {
                    assert_eq!(got, "");
                } else {
                    assert_eq!(got, want, "{} row {}", name, r + 1);
                }
            }
        }
    }
}
