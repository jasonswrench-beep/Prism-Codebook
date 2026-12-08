//! The codebook as a tagged, accessible PDF, written directly with no other program.
//!
//! The content follows the web page and the Word document: the title, the summary line, a list of variables that
//! link to their sections, then one section per variable. Every piece of real content is marked content that belongs
//! to a structure element (headings, paragraphs, tables with header cells and scopes, lists, links), and everything
//! else (page numbers, table rules, header rows repeated on a new page) is marked as an artifact. The document has a
//! title shown in the window, a language, bookmarks and XMP metadata.
//!
//! Text is set in the standard fonts Helvetica, Helvetica-Bold and Courier with the WinAnsi encoding, not embedded.
//! A character outside that encoding is shown as `?`, reported in [`PdfOut::unsupported`], and the element that holds
//! it carries the real text as `/ActualText` so that assistive technology reads it correctly.
//! The streams are not compressed, and the same codebook and timestamp always give the same bytes.

use crate::codebook::{counts_line, entry_meta, heading, pct, summary_line, Codebook};
use std::collections::BTreeSet;
use std::fmt::Write;

/// A written PDF and the distinct characters it could not show (each written as `?`), in code point order.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfOut {
    pub bytes: Vec<u8>,
    pub unsupported: Vec<char>,
}

const PAGE_W: f64 = 612.0;
const PAGE_H: f64 = 792.0;
const MARGIN: f64 = 72.0;
const LEFT: f64 = MARGIN;
const TOP: f64 = PAGE_H - MARGIN;
const BOTTOM: f64 = MARGIN;
const WIDTH: f64 = PAGE_W - 2.0 * MARGIN;
/// Inner space of a table cell, on every side.
const PAD: f64 = 3.5;
/// Indent of list item text; the bullet sits in front of it.
const INDENT: f64 = 18.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Font {
    Regular,
    Bold,
    Mono,
}

impl Font {
    fn key(self) -> &'static str {
        match self {
            Font::Regular => "F1",
            Font::Bold => "F2",
            Font::Mono => "F3",
        }
    }

    /// Advance width of a WinAnsi code in thousandths of the font size.
    fn advance(self, code: u8) -> u32 {
        if code < 32 {
            return 0;
        }
        match self {
            Font::Mono => 600,
            Font::Regular => HELVETICA[(code - 32) as usize] as u32,
            Font::Bold => HELVETICA_BOLD[(code - 32) as usize] as u32,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Style {
    font: Font,
    size: f64,
    lead: f64,
}

const BODY: Style = Style { font: Font::Regular, size: 10.0, lead: 13.0 };
const HEAD_CELL: Style = Style { font: Font::Bold, size: 10.0, lead: 13.0 };
const CAPTION: Style = Style { font: Font::Bold, size: 10.0, lead: 13.0 };
const H1: Style = Style { font: Font::Bold, size: 18.0, lead: 22.0 };
const H2: Style = Style { font: Font::Bold, size: 13.0, lead: 16.0 };
const H3: Style = Style { font: Font::Bold, size: 11.0, lead: 14.0 };
const FOOTER_SIZE: f64 = 9.0;

impl Style {
    /// Distance from the top of a line box to the baseline.
    fn ascent(self) -> f64 {
        0.75 * self.size + (self.lead - self.size) / 2.0
    }
}

// Advance widths of WinAnsi codes 32 to 255, from the published font metrics (AFM) of Helvetica and Helvetica-Bold (glyph
// names looked up through the WinAnsi encoding; codes the encoding leaves unused take the bullet's width).
const HELVETICA: [u16; 224] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, //
    556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, //
    1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, //
    667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, //
    333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, //
    556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584, 350, //
    556, 350, 222, 556, 333, 1000, 556, 556, 333, 1000, 667, 333, 1000, 350, 611, 350, //
    350, 222, 222, 333, 333, 350, 556, 1000, 333, 1000, 500, 333, 944, 350, 500, 667, //
    278, 333, 556, 556, 556, 556, 260, 556, 333, 737, 370, 556, 584, 333, 737, 333, //
    400, 584, 333, 333, 333, 556, 537, 278, 333, 333, 365, 556, 834, 834, 834, 611, //
    667, 667, 667, 667, 667, 667, 1000, 722, 667, 667, 667, 667, 278, 278, 278, 278, //
    722, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722, 722, 667, 667, 611, //
    556, 556, 556, 556, 556, 556, 889, 500, 556, 556, 556, 556, 278, 278, 278, 278, //
    556, 556, 556, 556, 556, 556, 556, 584, 611, 556, 556, 556, 556, 500, 556, 500, //
];

const HELVETICA_BOLD: [u16; 224] = [
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278, //
    556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611, //
    975, 722, 722, 722, 722, 667, 611, 778, 722, 278, 556, 722, 611, 833, 722, 778, //
    667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 333, 278, 333, 584, 556, //
    333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556, 278, 889, 611, 611, //
    611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584, 350, //
    556, 350, 278, 556, 500, 1000, 556, 556, 333, 1000, 667, 333, 1000, 350, 611, 350, //
    350, 278, 278, 500, 500, 350, 556, 1000, 333, 1000, 556, 333, 944, 350, 500, 667, //
    278, 333, 556, 556, 556, 556, 280, 556, 333, 737, 370, 556, 584, 333, 737, 333, //
    400, 584, 333, 333, 333, 611, 556, 278, 333, 333, 365, 556, 834, 834, 834, 611, //
    722, 722, 722, 722, 722, 722, 1000, 722, 667, 667, 667, 667, 278, 278, 278, 278, //
    722, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722, 722, 667, 667, 611, //
    556, 556, 556, 556, 556, 556, 889, 556, 556, 556, 556, 556, 278, 278, 278, 278, //
    611, 611, 611, 611, 611, 611, 611, 584, 611, 611, 611, 611, 611, 556, 611, 556, //
];

/// The characters of WinAnsi codes 0x80 to 0x9F; 0 marks a code the encoding leaves unused.
const WIN_HIGH: [u32; 32] = [
    0x20AC, 0, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0, 0x017D, 0, //
    0, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0, 0x017E, 0x0178,
];

/// The WinAnsi code of a printable character, if the encoding has it.
fn win_ansi(c: char) -> Option<u8> {
    let u = c as u32;
    match u {
        0x20..=0x7E | 0xA0..=0xFF => Some(u as u8),
        0 => None,
        _ => WIN_HIGH.iter().position(|&x| x == u).map(|i| 0x80 + i as u8),
    }
}

/// Text split where backticks mark code: code parts are set in Courier and the backticks are dropped.
fn segs(s: &str, base: Font) -> Vec<(Font, String)> {
    s.split('`')
        .enumerate()
        .filter(|(_, p)| !p.is_empty())
        .map(|(k, p)| (if k % 2 == 1 { Font::Mono } else { base }, p.to_string()))
        .collect()
}

fn plain(s: &str) -> String {
    s.replace('`', "")
}

/// A word: one or more runs with no space between them, and the font of the space before it, if any.
struct Word {
    parts: Vec<(Font, Vec<u8>)>,
    units: u32,
    space: Option<Font>,
}

#[derive(Debug, Clone, Default)]
struct Line {
    runs: Vec<(Font, Vec<u8>)>,
    width: f64,
}

impl Line {
    fn push(&mut self, f: Font, b: u8, size: f64) {
        match self.runs.last_mut() {
            Some((lf, bytes)) if *lf == f => bytes.push(b),
            _ => self.runs.push((f, vec![b])),
        }
        self.width += f.advance(b) as f64 * size / 1000.0;
    }
}

/// Lines no wider than `max`, broken at spaces; a word wider than a line is broken between characters.
fn wrap(words: Vec<Word>, size: f64, max: f64) -> Vec<Line> {
    let k = size / 1000.0;
    let mut lines = Vec::new();
    let mut line = Line::default();
    for w in words {
        let sp = w.space.map(|f| f.advance(b' ') as f64 * k).unwrap_or(0.0);
        let ww = w.units as f64 * k;
        if !line.runs.is_empty() && line.width + sp + ww > max + 0.001 {
            lines.push(std::mem::take(&mut line));
        }
        if !line.runs.is_empty() {
            if let Some(f) = w.space {
                line.push(f, b' ', size);
            }
        }
        if line.runs.is_empty() && ww > max {
            for (f, bytes) in &w.parts {
                for &b in bytes {
                    if !line.runs.is_empty() && line.width + f.advance(b) as f64 * k > max + 0.001 {
                        lines.push(std::mem::take(&mut line));
                    }
                    line.push(*f, b, size);
                }
            }
        } else {
            for (f, bytes) in &w.parts {
                for &b in bytes {
                    line.push(*f, b, size);
                }
            }
        }
    }
    if !line.runs.is_empty() {
        lines.push(line);
    }
    lines
}

enum Kid {
    Elem(usize),
    Mc { page: usize, mcid: usize },
    Annot(usize),
}

struct Elem {
    tag: &'static str,
    parent: Option<usize>,
    kids: Vec<Kid>,
    attrs: Option<&'static str>,
    actual: Option<String>,
}

struct Page {
    content: String,
    /// The structure element of each MCID on the page, in MCID order.
    mcids: Vec<usize>,
    annots: Vec<usize>,
}

struct Annot {
    page: usize,
    rect: [f64; 4],
    dest: usize,
    /// The Link structure element the annotation belongs to.
    elem: usize,
    contents: String,
}

/// Where a line was drawn: page, left, bottom, right, top.
struct LineBox {
    page: usize,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

const SCOPE_COL: &str = "/O /Table /Scope /Column";
const SCOPE_ROW: &str = "/O /Table /Scope /Row";

struct Layout {
    pages: Vec<Page>,
    elems: Vec<Elem>,
    annots: Vec<Annot>,
    y: f64,
    unsupported: BTreeSet<char>,
    /// Destinations: the title first, then each entry's heading, as page and top.
    dests: Vec<(usize, f64)>,
}

impl Layout {
    fn cur(&self) -> usize {
        self.pages.len() - 1
    }

    fn out(&mut self) -> &mut String {
        let k = self.cur();
        &mut self.pages[k].content
    }

    fn new_page(&mut self) {
        self.pages.push(Page { content: String::new(), mcids: Vec::new(), annots: Vec::new() });
        self.y = TOP;
    }

    fn fits(&self, h: f64) -> bool {
        self.y - h >= BOTTOM - 0.001
    }

    /// Starts a new page unless `h` points fit, or the page is still empty.
    fn need(&mut self, h: f64) {
        if !self.fits(h) && self.y < TOP - 0.001 {
            self.new_page();
        }
    }

    fn elem(&mut self, tag: &'static str, parent: Option<usize>, attrs: Option<&'static str>) -> usize {
        let k = self.elems.len();
        self.elems.push(Elem { tag, parent, kids: Vec::new(), attrs, actual: None });
        if let Some(p) = parent {
            self.elems[p].kids.push(Kid::Elem(k));
        }
        k
    }

    fn mc_begin(&mut self, elem: usize) {
        let page = self.cur();
        let mcid = self.pages[page].mcids.len();
        self.pages[page].mcids.push(elem);
        self.elems[elem].kids.push(Kid::Mc { page, mcid });
        let tag = self.elems[elem].tag;
        let _ = writeln!(self.out(), "/{} <</MCID {}>> BDC", tag, mcid);
    }

    fn mc_end(&mut self) {
        self.out().push_str("EMC\n");
    }

    fn put_line(&mut self, line: &Line, x: f64, baseline: f64, size: f64) {
        let c = self.out();
        let _ = writeln!(c, "BT\n1 0 0 1 {} {} Tm", num(x), num(baseline));
        let mut font = None;
        for (f, bytes) in &line.runs {
            if font != Some(*f) {
                let _ = writeln!(c, "/{} {} Tf", f.key(), num(size));
                font = Some(*f);
            }
            let _ = writeln!(c, "{} Tj", lit(bytes));
        }
        c.push_str("ET\n");
    }

    /// The lines of `text` for an element, recording characters that cannot be shown. When there are any, the
    /// element carries the real text as its ActualText.
    fn prepare(&mut self, elem: usize, text: &str, st: Style, width: f64) -> Vec<Line> {
        let mut words: Vec<Word> = Vec::new();
        let mut cur: Option<Word> = None;
        let mut pending: Option<Font> = None;
        let mut bad = false;
        for (f, s) in segs(text, st.font) {
            for ch in s.chars() {
                if ch == ' ' || ch == '\t' || ch == '\n' || ch == '\r' {
                    if let Some(w) = cur.take() {
                        words.push(w);
                    }
                    pending = Some(f);
                    continue;
                }
                if (ch as u32) < 0x20 || (0x7F..0xA0).contains(&(ch as u32)) {
                    continue;
                }
                let b = match win_ansi(ch) {
                    Some(b) => b,
                    None => {
                        self.unsupported.insert(ch);
                        bad = true;
                        b'?'
                    }
                };
                let w = cur.get_or_insert_with(|| Word {
                    parts: Vec::new(),
                    units: 0,
                    space: if words.is_empty() { None } else { pending },
                });
                pending = None;
                match w.parts.last_mut() {
                    Some((lf, bytes)) if *lf == f => bytes.push(b),
                    _ => w.parts.push((f, vec![b])),
                }
                w.units += f.advance(b);
            }
        }
        if let Some(w) = cur.take() {
            words.push(w);
        }
        if bad {
            self.elems[elem].actual = Some(plain(text));
        }
        wrap(words, st.size, width)
    }

    /// Draws lines as the element's marked content, moving to a new page between lines when needed.
    fn draw(&mut self, elem: usize, lines: &[Line], st: Style, x: f64) -> Vec<LineBox> {
        let mut boxes = Vec::new();
        if lines.is_empty() {
            return boxes;
        }
        self.mc_begin(elem);
        for line in lines {
            if !self.fits(st.lead) {
                self.mc_end();
                self.new_page();
                self.mc_begin(elem);
            }
            let top = self.y;
            self.put_line(line, x, top - st.ascent(), st.size);
            boxes.push(LineBox { page: self.cur(), x0: x, y0: top - st.lead, x1: x + line.width, y1: top });
            self.y -= st.lead;
        }
        self.mc_end();
        boxes
    }

    /// A block of text across the full width. `before` is left out at the top of a page; `keep` is space that must
    /// follow the first lines on the same page (for headings and captions).
    fn block(&mut self, elem: usize, text: &str, st: Style, before: f64, after: f64, keep: f64) -> Vec<LineBox> {
        let lines = self.prepare(elem, text, st, WIDTH);
        if self.y < TOP - 0.001 {
            self.y -= before;
        }
        self.need(lines.len().min(2) as f64 * st.lead + keep);
        let boxes = self.draw(elem, &lines, st, LEFT);
        self.y -= after;
        boxes
    }

    fn para(&mut self, parent: usize, text: &str) {
        let p = self.elem("P", Some(parent), None);
        self.block(p, text, BODY, 0.0, 5.0, 0.0);
    }

    fn row(&mut self, cells: &[(Vec<Line>, usize)], widths: &[f64], h: f64, st: Style, shade: bool, artifact: bool) {
        let top = self.y;
        let mut rects = String::new();
        let mut x = LEFT;
        for w in widths {
            let _ = writeln!(rects, "{} {} {} {} re", num(x), num(top - h), num(*w), num(h));
            x += w;
        }
        let c = self.out();
        c.push_str("/Artifact <</Type /Layout>> BDC\nq\n");
        if shade {
            c.push_str("0.92 g\n");
            c.push_str(&rects);
            c.push_str("f\n");
        }
        c.push_str("0.5 w\n0.55 G\n");
        c.push_str(&rects);
        c.push_str("S\nQ\nEMC\n");
        let mut x = LEFT;
        for (k, (lines, e)) in cells.iter().enumerate() {
            self.y = top - PAD;
            if !lines.is_empty() {
                if artifact {
                    self.out().push_str("/Artifact BMC\n");
                    for line in lines {
                        let base = self.y - st.ascent();
                        self.put_line(line, x + PAD, base, st.size);
                        self.y -= st.lead;
                    }
                    self.out().push_str("EMC\n");
                } else {
                    self.draw(*e, lines, st, x + PAD);
                }
            }
            x += widths[k];
        }
        self.y = top - h;
    }

    /// A table with a caption and a header row; the header row is drawn again, as an artifact, on each new page, and
    /// a row is never split across pages.
    fn table(&mut self, parent: usize, caption: &str, head: &[&str], rows: &[Vec<String>], widths: &[f64]) {
        let t = self.elem("Table", Some(parent), None);
        let cap = self.elem("Caption", Some(t), None);
        let thead = self.elem("THead", Some(t), None);
        let htr = self.elem("TR", Some(thead), None);
        let mut hcells = Vec::new();
        for (k, h) in head.iter().enumerate() {
            let e = self.elem("TH", Some(htr), Some(SCOPE_COL));
            let lines = self.prepare(e, h, HEAD_CELL, widths[k] - 2.0 * PAD);
            hcells.push((lines, e));
        }
        let tbody = self.elem("TBody", Some(t), None);
        let mut body = Vec::new();
        for r in rows {
            let tr = self.elem("TR", Some(tbody), None);
            let mut cells = Vec::new();
            for (k, c) in r.iter().enumerate() {
                let e = if k == 0 { self.elem("TH", Some(tr), Some(SCOPE_ROW)) } else { self.elem("TD", Some(tr), None) };
                let lines = self.prepare(e, c, BODY, widths[k] - 2.0 * PAD);
                cells.push((lines, e));
            }
            body.push(cells);
        }
        let row_h = |cells: &Vec<(Vec<Line>, usize)>| 2.0 * PAD + cells.iter().map(|c| c.0.len().max(1)).max().unwrap_or(1) as f64 * BODY.lead;
        let cap_lines = self.prepare(cap, caption, CAPTION, WIDTH);
        let hh = row_h(&hcells);
        let first = body.first().map(row_h).unwrap_or(0.0);
        if self.y < TOP - 0.001 {
            self.y -= 6.0;
        }
        self.need(cap_lines.len() as f64 * CAPTION.lead + 3.0 + hh + first);
        self.draw(cap, &cap_lines, CAPTION, LEFT);
        self.y -= 3.0;
        self.row(&hcells, widths, hh, HEAD_CELL, true, false);
        for cells in &body {
            let h = row_h(cells);
            if !self.fits(h) {
                self.new_page();
                self.row(&hcells, widths, hh, HEAD_CELL, true, true);
            }
            self.row(cells, widths, h, BODY, false, false);
        }
        self.y -= 10.0;
    }

    fn list(&mut self, parent: usize, items: &[String]) {
        let l = self.elem("L", Some(parent), Some("/O /List /ListNumbering /Disc"));
        for it in items {
            let li = self.elem("LI", Some(l), None);
            let lbl = self.elem("Lbl", Some(li), None);
            let lbody = self.elem("LBody", Some(li), None);
            let lines = self.prepare(lbody, it, BODY, WIDTH - INDENT);
            self.need(lines.len().min(2) as f64 * BODY.lead);
            let mut bullet = Line::default();
            bullet.push(Font::Regular, 0x95, BODY.size);
            let base = self.y - BODY.ascent();
            self.mc_begin(lbl);
            self.put_line(&bullet, LEFT + 6.0, base, BODY.size);
            self.mc_end();
            self.draw(lbody, &lines, BODY, LEFT + INDENT);
            self.y -= 3.0;
        }
        self.y -= 3.0;
    }
}

/// A number for a content stream or dictionary: at most two decimals, no trailing zeros.
fn num(x: f64) -> String {
    let s = format!("{:.2}", (x * 100.0).round() / 100.0);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() {
        "0".to_string()
    } else {
        s.to_string()
    }
}

/// A literal string of encoded bytes, with bytes outside printable ASCII written as octal escapes.
fn lit(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() + 2);
    s.push('(');
    for &b in bytes {
        match b {
            b'(' | b')' | b'\\' => {
                s.push('\\');
                s.push(b as char);
            }
            0x20..=0x7E => s.push(b as char),
            _ => {
                let _ = write!(s, "\\{:03o}", b);
            }
        }
    }
    s.push(')');
    s
}

/// A text string for a dictionary: literal when it is printable ASCII, otherwise UTF-16 with a byte order mark.
fn text_string(s: &str) -> String {
    if s.chars().all(|c| (' '..='~').contains(&c)) {
        lit(s.as_bytes())
    } else {
        let mut h = String::from("<FEFF");
        for u in s.encode_utf16() {
            let _ = write!(h, "{:04X}", u);
        }
        h.push('>');
        h
    }
}

fn xml(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            c if (c as u32) < 0x20 => {}
            c => o.push(c),
        }
    }
    o
}

/// `2026-12-08T10:00:00Z` as a PDF date, `D:20261208100000Z`.
fn pdf_date(iso: &str) -> String {
    let digits: String = iso.chars().filter(|c| c.is_ascii_digit()).take(14).collect();
    format!("D:{}Z", digits)
}

fn fnv(data: &[u8], seed: u64) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64 ^ seed;
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

fn stream(dict_extra: &str, data: &[u8]) -> Vec<u8> {
    let mut o = format!("<< /Length {}{} >>\nstream\n", data.len(), dict_extra).into_bytes();
    o.extend_from_slice(data);
    o.extend_from_slice(b"\nendstream");
    o
}

/// The codebook as a tagged PDF. `created` is an ISO 8601 UTC timestamp such as `2026-12-08T10:00:00Z`.
pub fn pdf(cb: &Codebook, created: &str) -> PdfOut {
    let mut l = Layout { pages: Vec::new(), elems: Vec::new(), annots: Vec::new(), y: TOP, unsupported: BTreeSet::new(), dests: Vec::new() };
    l.new_page();
    let doc = l.elem("Document", None, None);

    let h1 = l.elem("H1", Some(doc), None);
    l.block(h1, &cb.title, H1, 0.0, 8.0, 20.0);
    l.dests.push((0, TOP));
    l.para(doc, &summary_line(cb));
    l.y -= 4.0;

    // The list of variables, each a link to its section.
    let toc_head = l.elem("H2", Some(doc), None);
    l.block(toc_head, "Variables", H2, 10.0, 5.0, 2.0 * BODY.lead);
    let toc = l.elem("TOC", Some(doc), None);
    let mut toc_links = Vec::new();
    for (i, e) in cb.entries.iter().enumerate() {
        let toci = l.elem("TOCI", Some(toc), None);
        let link = l.elem("Link", Some(toci), None);
        let text = heading(e);
        let lines = l.prepare(link, &text, BODY, WIDTH);
        l.need(lines.len().min(2) as f64 * BODY.lead);
        let boxes = l.draw(link, &lines, BODY, LEFT);
        l.y -= 2.0;
        toc_links.push((link, i + 1, plain(&text), boxes));
    }
    l.y -= 6.0;

    for e in &cb.entries {
        let sect = l.elem("Sect", Some(doc), None);
        let h = l.elem("H2", Some(sect), None);
        let boxes = l.block(h, &heading(e), H2, 14.0, 4.0, 3.0 * BODY.lead);
        l.dests.push(boxes.first().map(|b| (b.page, b.y1)).unwrap_or((l.cur(), l.y)));
        l.para(sect, &entry_meta(e));
        l.para(sect, &counts_line(e));
        if !e.missing.is_empty() {
            l.para(sect, &format!("Missing values: {}.", e.missing));
        }
        if !e.scale.is_empty() {
            l.para(sect, &format!("Scale: {}.", e.scale));
        }
        if !e.options.is_empty() {
            let mut rows: Vec<Vec<String>> = e
                .options
                .iter()
                .map(|o| vec![o.value.clone(), o.label.clone(), o.count.to_string(), pct(o.percent), if o.missing { "declared missing".into() } else { String::new() }])
                .collect();
            if e.blank > 0 {
                rows.push(vec!["(blank)".into(), "No value".into(), e.blank.to_string(), pct(100.0 * e.blank as f64 / e.rows.max(1) as f64), "system missing".into()]);
            }
            l.table(sect, &format!("Response options of {}", e.name), &["Value", "Label", "Count", "Percent of rows", "Missing"], &rows, &[60.0, 188.0, 55.0, 75.0, 90.0]);
        }
        if !e.stats.is_empty() {
            let rows: Vec<Vec<String>> = e.stats.iter().map(|(k, v)| vec![k.clone(), v.clone()]).collect();
            l.table(sect, &format!("Summary statistics of {} (valid values only)", e.name), &["Statistic", "Value"], &rows, &[180.0, 120.0]);
        }
        if !e.explanation.is_empty() {
            let h3 = l.elem("H3", Some(sect), None);
            l.block(h3, "How it was made", H3, 6.0, 4.0, 2.0 * BODY.lead);
            l.list(sect, &e.explanation);
        }
        for n in &e.notes {
            l.para(sect, &format!("Note: {}", n));
        }
        l.y -= 6.0;
    }

    // Links from the list of variables to the sections.
    for (link, dest, text, boxes) in toc_links {
        for b in boxes {
            let k = l.annots.len();
            l.annots.push(Annot { page: b.page, rect: [b.x0, b.y0 + 1.0, b.x1, b.y1 - 1.0], dest, elem: link, contents: text.clone() });
            l.pages[b.page].annots.push(k);
            l.elems[link].kids.push(Kid::Annot(k));
        }
    }

    // Page numbers.
    let n_pages = l.pages.len();
    for i in 0..n_pages {
        let mut line = Line::default();
        for b in format!("Page {} of {}", i + 1, n_pages).bytes() {
            line.push(Font::Regular, b, FOOTER_SIZE);
        }
        let x = (PAGE_W - line.width) / 2.0;
        let c = &mut l.pages[i].content;
        c.push_str("/Artifact <</Type /Pagination /Subtype /Footer>> BDC\n");
        let _ = writeln!(c, "BT\n1 0 0 1 {} {} Tm\n/F1 {} Tf\n{} Tj\nET", num(x), num(40.0), num(FOOTER_SIZE), lit(&line.runs[0].1));
        c.push_str("EMC\n");
    }

    let bytes = write(cb, created, &l);
    PdfOut { bytes, unsupported: l.unsupported.into_iter().collect() }
}

fn widths_array(f: Font) -> String {
    let mut s = String::from("[");
    for code in 32u16..=255 {
        if code > 32 {
            s.push(if (code - 32) % 16 == 0 { '\n' } else { ' ' });
        }
        let _ = write!(s, "{}", f.advance(code as u8));
    }
    s.push(']');
    s
}

fn xmp(title: &str, created: &str) -> String {
    format!(
        "<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n<rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\">\n<dc:format>application/pdf</dc:format>\n<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{t}</rdf:li></rdf:Alt></dc:title>\n<dc:language><rdf:Bag><rdf:li>en</rdf:li></rdf:Bag></dc:language>\n<xmp:CreateDate>{d}</xmp:CreateDate>\n<xmp:ModifyDate>{d}</xmp:ModifyDate>\n<xmp:MetadataDate>{d}</xmp:MetadataDate>\n<xmp:CreatorTool>Prism Codebook</xmp:CreatorTool>\n<pdf:Producer>Prism Codebook</pdf:Producer>\n</rdf:Description>\n</rdf:RDF>\n</x:xmpmeta>\n<?xpacket end=\"w\"?>",
        t = xml(title),
        d = xml(created)
    )
}

/// Serialises the laid-out document. Object numbers: 1 catalog, 2 page tree, 3 structure tree root, 4 outline root,
/// 5 metadata, 6 document information, 7 to 9 fonts, 10 to 12 font descriptors, then pages with their content
/// streams, link annotations, structure elements and bookmarks.
fn write(cb: &Codebook, created: &str, l: &Layout) -> Vec<u8> {
    let np = l.pages.len();
    let page_obj = |i: usize| 13 + 2 * i;
    let first_annot = 13 + 2 * np;
    let first_elem = first_annot + l.annots.len();
    let first_outline = first_elem + l.elems.len();
    let n_entries = cb.entries.len();
    let total = first_outline + 1 + n_entries - 1;
    let dest = |k: usize| {
        let (p, y) = l.dests[k];
        format!("[{} 0 R /XYZ {} {} null]", page_obj(p), num(LEFT), num(y))
    };

    let mut objs: Vec<Vec<u8>> = vec![Vec::new(); total];
    let mut set = |n: usize, body: Vec<u8>| objs[n - 1] = body;

    set(
        1,
        "<< /Type /Catalog /Pages 2 0 R /StructTreeRoot 3 0 R /MarkInfo << /Marked true >> /Lang (en) /ViewerPreferences << /DisplayDocTitle true >> /Outlines 4 0 R /PageMode /UseOutlines /Metadata 5 0 R >>"
            .to_string()
            .into_bytes(),
    );
    let kids: Vec<String> = (0..np).map(|i| format!("{} 0 R", page_obj(i))).collect();
    set(2, format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), np).into_bytes());

    // Structure tree root and parent tree: page i maps its MCIDs to elements; annotation k has key np + k.
    let mut nums = String::new();
    for (i, p) in l.pages.iter().enumerate() {
        let refs: Vec<String> = p.mcids.iter().map(|e| format!("{} 0 R", first_elem + e)).collect();
        let _ = writeln!(nums, "{} [{}]", i, refs.join(" "));
    }
    for (k, a) in l.annots.iter().enumerate() {
        let _ = writeln!(nums, "{} {} 0 R", np + k, first_elem + a.elem);
    }
    set(
        3,
        format!(
            "<< /Type /StructTreeRoot /K [{} 0 R] /ParentTree << /Nums [\n{}] >> /ParentTreeNextKey {} >>",
            first_elem,
            nums,
            np + l.annots.len()
        )
        .into_bytes(),
    );

    if n_entries == 0 {
        set(4, format!("<< /Type /Outlines /First {0} 0 R /Last {0} 0 R /Count 1 >>", first_outline).into_bytes());
    } else {
        set(4, format!("<< /Type /Outlines /First {0} 0 R /Last {0} 0 R /Count {1} >>", first_outline, 1 + n_entries).into_bytes());
    }
    set(5, stream(" /Type /Metadata /Subtype /XML", xmp(&cb.title, created).as_bytes()));
    let date = pdf_date(created);
    set(
        6,
        format!("<< /Title {} /Producer (Prism Codebook) /Creator (Prism Codebook) /CreationDate ({d}) /ModDate ({d}) >>", text_string(&cb.title), d = date).into_bytes(),
    );

    let fonts = [
        (Font::Regular, "Helvetica", 32, "[-166 -225 1000 931]", 718, -207, 718, 88),
        (Font::Bold, "Helvetica-Bold", 32, "[-170 -228 1003 962]", 718, -207, 718, 140),
        (Font::Mono, "Courier", 33, "[-23 -250 715 805]", 629, -157, 562, 51),
    ];
    for (k, (f, name, flags, bbox, ascent, descent, cap, stem)) in fonts.iter().enumerate() {
        set(
            7 + k,
            format!(
                "<< /Type /Font /Subtype /Type1 /BaseFont /{} /Encoding /WinAnsiEncoding /FirstChar 32 /LastChar 255 /Widths {} /FontDescriptor {} 0 R >>",
                name,
                widths_array(*f),
                10 + k
            )
            .into_bytes(),
        );
        set(
            10 + k,
            format!(
                "<< /Type /FontDescriptor /FontName /{} /Flags {} /FontBBox {} /ItalicAngle 0 /Ascent {} /Descent {} /CapHeight {} /StemV {} >>",
                name, flags, bbox, ascent, descent, cap, stem
            )
            .into_bytes(),
        );
    }

    for (i, p) in l.pages.iter().enumerate() {
        let annots = if p.annots.is_empty() {
            String::new()
        } else {
            let refs: Vec<String> = p.annots.iter().map(|k| format!("{} 0 R", first_annot + k)).collect();
            format!(" /Annots [{}]", refs.join(" "))
        };
        set(
            page_obj(i),
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /Font << /F1 7 0 R /F2 8 0 R /F3 9 0 R >> /ProcSet [/PDF /Text] >> /Contents {} 0 R /StructParents {} /Tabs /S{} >>",
                num(PAGE_W),
                num(PAGE_H),
                page_obj(i) + 1,
                i,
                annots
            )
            .into_bytes(),
        );
        set(page_obj(i) + 1, stream("", p.content.as_bytes()));
    }

    for (k, a) in l.annots.iter().enumerate() {
        set(
            first_annot + k,
            format!(
                "<< /Type /Annot /Subtype /Link /Rect [{} {} {} {}] /Border [0 0 0] /F 4 /P {} 0 R /Contents {} /Dest {} /StructParent {} >>",
                num(a.rect[0]),
                num(a.rect[1]),
                num(a.rect[2]),
                num(a.rect[3]),
                page_obj(a.page),
                text_string(&a.contents),
                dest(a.dest),
                np + k
            )
            .into_bytes(),
        );
    }

    for (k, e) in l.elems.iter().enumerate() {
        let pg = e.kids.iter().find_map(|kid| match kid {
            Kid::Mc { page, .. } => Some(*page),
            Kid::Annot(a) => Some(l.annots[*a].page),
            Kid::Elem(_) => None,
        });
        let mut s = format!("<< /Type /StructElem /S /{}", e.tag);
        match e.parent {
            Some(p) => {
                let _ = write!(s, " /P {} 0 R", first_elem + p);
            }
            None => s.push_str(" /P 3 0 R"),
        }
        if let Some(p) = pg {
            let _ = write!(s, " /Pg {} 0 R", page_obj(p));
        }
        if !e.kids.is_empty() {
            let parts: Vec<String> = e
                .kids
                .iter()
                .map(|kid| match kid {
                    Kid::Elem(x) => format!("{} 0 R", first_elem + x),
                    Kid::Mc { page, mcid } if Some(*page) == pg => mcid.to_string(),
                    Kid::Mc { page, mcid } => format!("<< /Type /MCR /Pg {} 0 R /MCID {} >>", page_obj(*page), mcid),
                    Kid::Annot(a) => format!("<< /Type /OBJR /Obj {} 0 R /Pg {} 0 R >>", first_annot + a, page_obj(l.annots[*a].page)),
                })
                .collect();
            let _ = write!(s, " /K [{}]", parts.join(" "));
        }
        if let Some(a) = e.attrs {
            let _ = write!(s, " /A << {} >>", a);
        }
        if let Some(t) = &e.actual {
            let _ = write!(s, " /ActualText {}", text_string(t));
        }
        s.push_str(" >>");
        set(first_elem + k, s.into_bytes());
    }

    // Bookmarks: the title, with one child per variable.
    let mut top = format!("<< /Title {} /Parent 4 0 R /Dest {}", text_string(&cb.title), dest(0));
    if n_entries > 0 {
        let _ = write!(top, " /First {} 0 R /Last {} 0 R /Count {}", first_outline + 1, first_outline + n_entries, n_entries);
    }
    top.push_str(" >>");
    set(first_outline, top.into_bytes());
    for (i, e) in cb.entries.iter().enumerate() {
        let mut s = format!("<< /Title {} /Parent {} 0 R /Dest {}", text_string(&plain(&heading(e))), first_outline, dest(i + 1));
        if i > 0 {
            let _ = write!(s, " /Prev {} 0 R", first_outline + i);
        }
        if i + 1 < n_entries {
            let _ = write!(s, " /Next {} 0 R", first_outline + i + 2);
        }
        s.push_str(" >>");
        set(first_outline + 1 + i, s.into_bytes());
    }

    let mut out: Vec<u8> = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::with_capacity(total);
    for (k, body) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", k + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let id = format!("{:016x}{:016x}", fnv(&out, 0), fnv(&out, 0x9E37_79B9_7F4A_7C15));
    let xref = out.len();
    let mut x = format!("xref\n0 {}\n0000000000 65535 f \n", total + 1);
    for o in &offsets {
        let _ = write!(x, "{:010} 00000 n \n", o);
    }
    let _ = write!(x, "trailer\n<< /Size {} /Root 1 0 R /Info 6 0 R /ID [<{id}> <{id}>] >>\nstartxref\n{}\n%%EOF\n", total + 1, xref, id = id);
    out.extend_from_slice(x.as_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codebook::{Entry, OptionRow};
    use crate::export::Provenance;

    fn entry(i: usize, n_options: usize) -> Entry {
        let options = (0..n_options)
            .map(|k| OptionRow {
                value: (k + 1).to_string(),
                label: if k % 7 == 3 { format!("Option {} with a longer label that has to wrap inside its table cell", k + 1) } else { format!("Option {}", k + 1) },
                count: k * 3 + 1,
                percent: (k * 3 + 1) as f64 / 2.0,
                missing: k + 1 == n_options && n_options > 3,
            })
            .collect();
        Entry {
            id: format!("v{}", i),
            name: format!("q{}", i),
            label: format!("Question number {}", i),
            original_name: format!("Q{}", i),
            kind: "ordinal numeric".into(),
            origin: "source file".into(),
            missing: if n_options > 3 { "99 means \u{201C}Prefer not to answer\u{201D}".into() } else { String::new() },
            scale: String::new(),
            options,
            blank: i % 3,
            rows: 200,
            valid: 190,
            distinct: n_options,
            stats: vec![("Valid values".into(), "190".into()), ("Mean".into(), "3.2".into()), ("Median".into(), "3".into())],
            explanation: vec![format!("Read from the column `Q{}` of the source file.", i), "Renamed to a shorter name \u{2026} for analysis.".into()],
            notes: if i % 4 == 0 { vec![format!("Reverse-scored with `6 - q{}`.", i)] } else { Vec::new() },
        }
    }

    fn codebook(n: usize) -> Codebook {
        Codebook {
            title: "Staff survey codebook".into(),
            provenance: Provenance { source_file: "wave1.csv".into(), source_sha256: "ab12".into(), source_bytes: 10, imported: "2026-12-08".into(), recipe_version: 3 },
            rows: 200,
            entries: (1..=n).map(|i| entry(i, if i % 5 == 0 { 28 } else { 5 })).collect(),
        }
    }

    fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
        hay.windows(needle.len()).position(|w| w == needle)
    }

    #[test]
    fn xref_offsets_point_at_their_objects() {
        let out = pdf(&codebook(12), "2026-12-08T10:00:00Z");
        let b = &out.bytes;
        assert!(b.starts_with(b"%PDF-1.7\n"));
        let tail = String::from_utf8_lossy(&b[b.len() - 40..]).to_string();
        let sx: usize = tail.split("startxref\n").nth(1).unwrap().lines().next().unwrap().trim().parse().unwrap();
        assert!(b[sx..].starts_with(b"xref\n0 "));
        let xref = String::from_utf8_lossy(&b[sx..]).to_string();
        let mut lines = xref.lines().skip(1);
        let count: usize = lines.next().unwrap().split(' ').nth(1).unwrap().parse().unwrap();
        assert!(count > 20);
        assert_eq!(lines.next().unwrap(), "0000000000 65535 f ");
        for n in 1..count {
            let line = lines.next().unwrap();
            assert_eq!(line.len(), 19, "entry lines are 20 bytes with the end of line");
            let off: usize = line[..10].parse().unwrap();
            let want = format!("{} 0 obj\n", n);
            assert!(b[off..].starts_with(want.as_bytes()), "object {} at {}", n, off);
        }
        assert!(lines.next().unwrap().starts_with("trailer"));
    }

    #[test]
    fn tagged_with_structure_and_metadata() {
        let cb = codebook(30);
        let out = pdf(&cb, "2026-12-08T10:00:00Z");
        let b = &out.bytes;
        for want in [
            &b"/StructTreeRoot 3 0 R"[..],
            b"/MarkInfo << /Marked true >>",
            b"/Lang (en)",
            b"/DisplayDocTitle true",
            b"/S /TOCI",
            b"/S /THead",
            b"/Scope /Column",
            b"/Scope /Row",
            b"/S /LBody",
            b"/Type /OBJR",
            b"/ParentTreeNextKey",
            b"<dc:title>",
            b"/Artifact <</Type /Pagination /Subtype /Footer>> BDC",
            b"/CreationDate (D:20261208100000Z)",
        ] {
            assert!(find(b, want).is_some(), "missing {}", String::from_utf8_lossy(want));
        }
        for e in &cb.entries {
            let h = lit(heading(e).as_bytes());
            assert!(find(b, format!("{} Tj", h).as_bytes()).is_some(), "heading {}", heading(e));
            assert!(find(b, format!("/Title {}", h).as_bytes()).is_some(), "bookmark {}", heading(e));
        }
        assert!(find(b, b"(\\(blank\\)) Tj").is_some());
        // Code is set in Courier without its backticks.
        assert!(find(b, b"/F3 10 Tf\n(Q1) Tj").is_some());
        assert!(find(b, b"`").is_none());
        // Pages break inside the long tables, so some header rows are repeated as artifacts.
        assert!(find(b, b"/Artifact BMC").is_some());
        assert!(out.unsupported.is_empty(), "curly quotes and the ellipsis are in WinAnsi: {:?}", out.unsupported);
        assert!(find(b, b"\\223Prefer not to answer\\224").is_some());
    }

    #[test]
    fn the_same_every_time() {
        let cb = codebook(8);
        assert_eq!(pdf(&cb, "2026-12-08T10:00:00Z"), pdf(&cb, "2026-12-08T10:00:00Z"));
        assert_ne!(pdf(&cb, "2026-12-08T10:00:00Z").bytes, pdf(&cb, "2026-12-09T10:00:00Z").bytes);
    }

    #[test]
    fn characters_outside_winansi_are_reported() {
        let mut cb = codebook(2);
        cb.entries[0].label = "Score \u{2265} 3 (\u{03B1} scale) \u{2265}".into();
        let out = pdf(&cb, "2026-12-08T10:00:00Z");
        assert_eq!(out.unsupported, vec!['\u{03B1}', '\u{2265}']);
        assert!(find(&out.bytes, b"(q1: Question number 1) Tj").is_none());
        assert!(find(&out.bytes, b"(q1: Score ? 3 \\(? scale\\) ?) Tj").is_some());
        assert!(find(&out.bytes, b"/ActualText <FEFF").is_some(), "the real text is kept for assistive technology");
    }

    #[test]
    fn winansi_mapping_and_wrapping() {
        assert_eq!(win_ansi('A'), Some(0x41));
        assert_eq!(win_ansi('\u{20AC}'), Some(0x80));
        assert_eq!(win_ansi('\u{2013}'), Some(0x96));
        assert_eq!(win_ansi('\u{2026}'), Some(0x85));
        assert_eq!(win_ansi('\u{0178}'), Some(0x9F));
        assert_eq!(win_ansi('\u{00E9}'), Some(0xE9));
        assert_eq!(win_ansi('\u{0081}'), None);
        assert_eq!(win_ansi('\u{4E2D}'), None);
        assert_eq!(Font::Regular.advance(b'A'), 667);
        assert_eq!(Font::Bold.advance(b'i'), 278);
        let w = |s: &str| Word { parts: vec![(Font::Regular, s.as_bytes().to_vec())], units: s.bytes().map(|b| Font::Regular.advance(b)).sum(), space: Some(Font::Regular) };
        let lines = wrap(vec![w("aaaa"), w("bbbb"), w("cccc")], 10.0, 50.0);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].runs[0].1, b"aaaa bbbb".to_vec());
        assert!(lines.iter().all(|l| l.width <= 50.0));
        let long = wrap(vec![w("xxxxxxxxxxxxxxxxxxxx")], 10.0, 30.0);
        assert!(long.len() > 1 && long.iter().all(|l| l.width <= 30.0));
    }

    /// Writes a sample to the path in `PRISMCODEBOOK_PDF_SAMPLE`, for checking with a PDF validator.
    #[test]
    fn sample_for_validation() {
        let Ok(path) = std::env::var("PRISMCODEBOOK_PDF_SAMPLE") else { return };
        let mut cb = codebook(30);
        cb.title = "Staff survey 2026: codebook".into();
        cb.entries[2].label = "Score \u{2265} 3".into();
        let out = pdf(&cb, "2026-12-08T10:00:00Z");
        std::fs::write(&path, &out.bytes).unwrap();
        eprintln!("wrote {} ({} bytes); unsupported {:?}", path, out.bytes.len(), out.unsupported);
    }
}
