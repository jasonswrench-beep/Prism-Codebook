//! The codebook: one entry per variable with its response options, missing codes, how it was made or scored, and
//! summary statistics, as an accessible web page and as a Word document.
//!
//! The Word document is written directly (a zip of the OOXML parts), with real headings, table header rows that
//! repeat on each page, a document title and language, so it reads well with a screen reader.

use crate::export::{dictionary, esc, esc_code, explain, html_page, missing_text, origin_text, scale_text, Provenance};
use crate::model::*;
use crate::profile::{profile_var, VarProfile};
use serde::Serialize;
use std::fmt::Write;

/// One response option row: a value with its label, how often it occurs, and whether it counts as missing.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionRow {
    pub value: String,
    pub label: String,
    pub count: usize,
    pub percent: f64,
    pub missing: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub label: String,
    pub original_name: String,
    pub kind: String,
    pub origin: String,
    pub missing: String,
    pub scale: String,
    /// Listed when the variable has value labels or few distinct values.
    pub options: Vec<OptionRow>,
    /// Rows with no value at all.
    pub blank: usize,
    /// Why rows are blank, where a reason is known, with counts.
    pub blank_reasons: Vec<(String, usize)>,
    pub rows: usize,
    pub valid: usize,
    pub distinct: usize,
    pub stats: Vec<(String, String)>,
    pub explanation: Vec<String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Codebook {
    pub title: String,
    pub provenance: Provenance,
    pub rows: usize,
    pub entries: Vec<Entry>,
}

/// A statistic shown with at most three decimals, without trailing zeros.
fn stat(x: f64) -> String {
    let r = (x * 1000.0).round() / 1000.0;
    fmt_num(if r == 0.0 { 0.0 } else { r })
}

/// Value labels and observed values together, in value order, with counts.
fn options(v: &Variable, p: &VarProfile) -> Vec<OptionRow> {
    let few = p.distinct <= 20 && !p.freqs_truncated && v.role != Role::Identifier;
    if v.value_labels.is_empty() && !(few && v.level != Level::Scale) {
        return Vec::new();
    }
    let mut rows: Vec<OptionRow> = Vec::new();
    for l in &v.value_labels {
        let value = l.value.display();
        let missing = match &l.value {
            Scalar::Num(x) => v.missing.declares_num(*x),
            Scalar::Text(t) => v.missing.declares_text(t),
        };
        rows.push(OptionRow { value, label: l.label.clone(), count: 0, percent: 0.0, missing });
    }
    for f in &p.freqs {
        match rows.iter_mut().find(|r| r.value == f.value) {
            Some(r) => r.count = f.count,
            None => rows.push(OptionRow {
                value: f.value.clone(),
                label: f.label.clone().unwrap_or_default(),
                count: f.count,
                percent: 0.0,
                missing: f.kind == CellKind::DeclaredMissing,
            }),
        }
    }
    for r in &mut rows {
        r.percent = if p.rows == 0 { 0.0 } else { 100.0 * r.count as f64 / p.rows as f64 };
    }
    rows.sort_by(|a, b| match (a.value.parse::<f64>(), b.value.parse::<f64>()) {
        (Ok(x), Ok(y)) => x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal),
        (Ok(_), Err(_)) => std::cmp::Ordering::Less,
        (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
        _ => a.value.cmp(&b.value),
    });
    rows
}

pub fn build(ds: &Dataset, prov: &Provenance, title: &str) -> Codebook {
    let dict = dictionary(ds, prov);
    let entries = ds
        .columns
        .iter()
        .zip(dict.variables.iter())
        .map(|(c, d)| {
            let v = &c.var;
            let p = profile_var(ds, c);
            let mut stats = Vec::new();
            if let Some(s) = &p.summary {
                stats.push(("Valid values".to_string(), s.n.to_string()));
                stats.push(("Mean".to_string(), stat(s.mean)));
                if let Some(sd) = s.sd {
                    stats.push(("Standard deviation".to_string(), stat(sd)));
                }
                stats.push(("Minimum".to_string(), stat(s.min)));
                stats.push(("First quartile".to_string(), stat(s.q1)));
                stats.push(("Median".to_string(), stat(s.median)));
                stats.push(("Third quartile".to_string(), stat(s.q3)));
                stats.push(("Maximum".to_string(), stat(s.max)));
            }
            let mut kind = format!("{} {}", v.level.word(), v.var_type.word());
            if v.role == Role::Identifier {
                kind.push_str(", respondent identifier");
            }
            Entry {
                id: v.id.clone(),
                name: v.name.clone(),
                label: v.label.clone(),
                original_name: v.original_name.clone(),
                kind,
                origin: origin_text(&v.origin),
                missing: missing_text(&v.missing),
                scale: scale_text(&v.scale),
                options: options(v, &p),
                blank: p.system_missing,
                blank_reasons: p.missing_reasons.clone(),
                rows: p.rows,
                valid: p.valid,
                distinct: p.distinct,
                stats,
                explanation: explain(v),
                notes: d.notes.clone(),
            }
        })
        .collect();
    Codebook { title: title.to_string(), provenance: prov.clone(), rows: ds.n_rows(), entries }
}

pub(crate) fn pct(x: f64) -> String {
    format!("{:.1}%", x)
}

pub(crate) fn heading(e: &Entry) -> String {
    if e.label.is_empty() {
        e.name.clone()
    } else {
        format!("{}: {}", e.name, e.label)
    }
}

pub(crate) fn summary_line(cb: &Codebook) -> String {
    let p = &cb.provenance;
    format!(
        "{} rows and {} variables, from the source file {} (SHA-256 {}) with recipe version {}.",
        cb.rows,
        cb.entries.len(),
        p.source_file,
        p.source_sha256,
        p.recipe_version
    )
}

pub(crate) fn entry_meta(e: &Entry) -> String {
    let mut s = format!("Variable {}, {}, from the {}", e.id, e.kind, e.origin);
    if e.original_name != e.name {
        s.push_str(&format!("; original name {}", e.original_name));
    }
    s.push('.');
    s
}

pub(crate) fn counts_line(e: &Entry) -> String {
    let mut s = format!(
        "{} of {} rows have a valid value; {} {} blank (system missing). {} distinct value{}.",
        e.valid,
        e.rows,
        e.blank,
        if e.blank == 1 { "is" } else { "are" },
        e.distinct,
        if e.distinct == 1 { "" } else { "s" }
    );
    if !e.blank_reasons.is_empty() {
        let known: usize = e.blank_reasons.iter().map(|x| x.1).sum();
        let mut parts: Vec<String> = e.blank_reasons.iter().map(|(why, n)| format!("{} ({})", why, n)).collect();
        if known < e.blank {
            parts.push(format!("no reason recorded ({})", e.blank - known));
        }
        s.push_str(&format!(" Why rows are blank: {}.", parts.join("; ")));
    }
    s
}

/// The codebook as an accessible web page.
pub fn html(cb: &Codebook) -> String {
    let mut b = String::new();
    let _ = writeln!(b, "<h1>{}</h1>", esc(&cb.title));
    let _ = writeln!(b, "<p class=\"meta\">{}</p>", esc(&summary_line(cb)));
    b.push_str("<nav aria-labelledby=\"toc\"><h2 id=\"toc\">Variables</h2>\n<ol>\n");
    for e in &cb.entries {
        let _ = writeln!(b, "<li><a href=\"#cb-{}\">{}</a></li>", esc(&e.id), esc(&heading(e)));
    }
    b.push_str("</ol>\n</nav>\n");
    for e in &cb.entries {
        let _ = writeln!(b, "<section aria-labelledby=\"cb-{0}\">\n<h2 id=\"cb-{0}\">{1}</h2>", esc(&e.id), esc(&heading(e)));
        let _ = writeln!(b, "<p class=\"meta\">{}</p>", esc(&entry_meta(e)));
        let _ = writeln!(b, "<p>{}</p>", esc(&counts_line(e)));
        if !e.missing.is_empty() {
            let _ = writeln!(b, "<p>Missing values: {}.</p>", esc(&e.missing));
        }
        if !e.scale.is_empty() {
            let _ = writeln!(b, "<p>Scale: {}.</p>", esc(&e.scale));
        }
        if !e.options.is_empty() {
            let _ = writeln!(b, "<table>\n<caption>Response options of {}</caption>\n<thead><tr><th scope=\"col\">Value</th><th scope=\"col\">Label</th><th scope=\"col\">Count</th><th scope=\"col\">Percent of rows</th><th scope=\"col\">Missing</th></tr></thead>\n<tbody>", esc(&e.name));
            for o in &e.options {
                let _ = writeln!(
                    b,
                    "<tr><th scope=\"row\">{}</th><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                    esc(&o.value),
                    esc(&o.label),
                    o.count,
                    pct(o.percent),
                    if o.missing { "declared missing" } else { "" }
                );
            }
            if e.blank > 0 {
                let _ = writeln!(b, "<tr><th scope=\"row\">(blank)</th><td>No value</td><td>{}</td><td>{}</td><td>system missing</td></tr>", e.blank, pct(100.0 * e.blank as f64 / e.rows.max(1) as f64));
            }
            b.push_str("</tbody>\n</table>\n");
        }
        if !e.stats.is_empty() {
            let _ = writeln!(b, "<table>\n<caption>Summary statistics of {} (valid values only)</caption>\n<tbody>", esc(&e.name));
            for (k, v) in &e.stats {
                let _ = writeln!(b, "<tr><th scope=\"row\">{}</th><td>{}</td></tr>", esc(k), esc(v));
            }
            b.push_str("</tbody>\n</table>\n");
        }
        if !e.explanation.is_empty() {
            let _ = writeln!(b, "<h3>How it was made</h3>\n<ul>");
            for x in &e.explanation {
                let _ = writeln!(b, "<li>{}</li>", esc_code(x));
            }
            b.push_str("</ul>\n");
        }
        for n in &e.notes {
            let _ = writeln!(b, "<p>Note: {}</p>", esc_code(n));
        }
        b.push_str("</section>\n");
    }
    html_page(&cb.title, &b)
}

// ---- Word ---------------------------------------------------------------------------------------------------------

fn x(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            c if (c as u32) < 0x20 && c != '\t' && c != '\n' && c != '\r' => {}
            c => o.push(c),
        }
    }
    o
}

/// Runs for text in which `name` marks code: those parts are set in a monospace font.
fn runs(s: &str) -> String {
    let mut out = String::new();
    for (k, part) in s.split('`').enumerate() {
        if part.is_empty() {
            continue;
        }
        if k % 2 == 1 {
            let _ = write!(out, "<w:r><w:rPr><w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r>", x(part));
        } else {
            let _ = write!(out, "<w:r><w:t xml:space=\"preserve\">{}</w:t></w:r>", x(part));
        }
    }
    out
}

fn para(style: Option<&str>, text: &str) -> String {
    let ppr = style.map(|s| format!("<w:pPr><w:pStyle w:val=\"{}\"/></w:pPr>", s)).unwrap_or_default();
    format!("<w:p>{}{}</w:p>", ppr, runs(text))
}

fn cell(text: &str, header: bool, width: u32) -> String {
    let r = if header { format!("<w:r><w:rPr><w:b/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r>", x(text)) } else { runs(text) };
    format!("<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/></w:tcPr><w:p>{}</w:p></w:tc>", width, r)
}

/// A table with a header row that repeats on each page. `widths` are in twentieths of a point.
fn table(caption: &str, head: &[&str], rows: &[Vec<String>], widths: &[u32]) -> String {
    let mut t = String::new();
    t.push_str(&para(Some("Caption"), caption));
    let _ = write!(
        t,
        "<w:tbl><w:tblPr><w:tblStyle w:val=\"TableGrid\"/><w:tblW w:w=\"0\" w:type=\"auto\"/><w:tblCaption w:val=\"{}\"/><w:tblLook w:firstRow=\"1\" w:lastRow=\"0\" w:firstColumn=\"1\" w:lastColumn=\"0\" w:noHBand=\"1\" w:noVBand=\"1\"/></w:tblPr><w:tblGrid>",
        x(caption)
    );
    for w in widths {
        let _ = write!(t, "<w:gridCol w:w=\"{}\"/>", w);
    }
    t.push_str("</w:tblGrid>");
    if !head.is_empty() {
        t.push_str("<w:tr><w:trPr><w:tblHeader/><w:cantSplit/></w:trPr>");
        for (k, h) in head.iter().enumerate() {
            t.push_str(&cell(h, true, widths[k]));
        }
        t.push_str("</w:tr>");
    }
    for r in rows {
        t.push_str("<w:tr><w:trPr><w:cantSplit/></w:trPr>");
        for (k, c) in r.iter().enumerate() {
            t.push_str(&cell(c, head.is_empty() && k == 0, widths[k]));
        }
        t.push_str("</w:tr>");
    }
    t.push_str("</w:tbl>");
    t.push_str(&para(None, ""));
    t
}

fn document_xml(cb: &Codebook) -> String {
    let mut b = String::new();
    b.push_str(&para(Some("Title"), &cb.title));
    b.push_str(&para(None, &summary_line(cb)));
    for e in &cb.entries {
        b.push_str(&para(Some("Heading1"), &heading(e)));
        b.push_str(&para(None, &entry_meta(e)));
        b.push_str(&para(None, &counts_line(e)));
        if !e.missing.is_empty() {
            b.push_str(&para(None, &format!("Missing values: {}.", e.missing)));
        }
        if !e.scale.is_empty() {
            b.push_str(&para(None, &format!("Scale: {}.", e.scale)));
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
            b.push_str(&table(&format!("Response options of {}", e.name), &["Value", "Label", "Count", "Percent of rows", "Missing"], &rows, &[1200, 3800, 1100, 1500, 1800]));
        }
        if !e.stats.is_empty() {
            let rows: Vec<Vec<String>> = e.stats.iter().map(|(k, v)| vec![k.clone(), v.clone()]).collect();
            b.push_str(&table(&format!("Summary statistics of {} (valid values only)", e.name), &["Statistic", "Value"], &rows, &[3600, 2400]));
        }
        if !e.explanation.is_empty() {
            b.push_str(&para(Some("Heading2"), "How it was made"));
            for t in &e.explanation {
                b.push_str(&para(Some("ListBullet"), t));
            }
        }
        for n in &e.notes {
            b.push_str(&para(None, &format!("Note: {}", n)));
        }
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>{}<w:sectPr><w:pgSz w:w=\"12240\" w:h=\"15840\"/><w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"720\" w:footer=\"720\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>",
        b
    )
}

const STYLES_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="Calibri" w:cs="Calibri"/><w:sz w:val="22"/><w:szCs w:val="22"/><w:lang w:val="en-US"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="120" w:line="264" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style><w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:spacing w:after="240"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:sz w:val="40"/><w:szCs w:val="40"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="360" w:after="120"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:sz w:val="30"/><w:szCs w:val="30"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="200" w:after="80"/><w:outlineLvl w:val="1"/></w:pPr><w:rPr><w:b/><w:sz w:val="24"/><w:szCs w:val="24"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Caption"><w:name w:val="caption"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="120" w:after="60"/></w:pPr><w:rPr><w:b/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="ListBullet"><w:name w:val="List Bullet"/><w:basedOn w:val="Normal"/><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr><w:ind w:left="360" w:hanging="360"/></w:pPr></w:style><w:style w:type="table" w:styleId="TableGrid"><w:name w:val="Table Grid"/><w:tblPr><w:tblBorders><w:top w:val="single" w:sz="4" w:space="0" w:color="808080"/><w:left w:val="single" w:sz="4" w:space="0" w:color="808080"/><w:bottom w:val="single" w:sz="4" w:space="0" w:color="808080"/><w:right w:val="single" w:sz="4" w:space="0" w:color="808080"/><w:insideH w:val="single" w:sz="4" w:space="0" w:color="808080"/><w:insideV w:val="single" w:sz="4" w:space="0" w:color="808080"/></w:tblBorders><w:tblCellMar><w:left w:w="100" w:type="dxa"/><w:right w:w="100" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style></w:styles>"#;

const NUMBERING_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="bullet"/><w:lvlText w:val="&#8226;"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="360" w:hanging="360"/></w:pPr></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num></w:numbering>"#;

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/><Override PartName="/word/settings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/></Types>"#;

const ROOT_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/></Relationships>"#;

const DOC_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings" Target="settings.xml"/></Relationships>"#;

const SETTINGS_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:defaultTabStop w:val="720"/><w:themeFontLang w:val="en-US"/></w:settings>"#;

fn core_xml(title: &str, created: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><dc:title>{}</dc:title><dc:language>en-US</dc:language><dc:creator>Prism Codebook</dc:creator><dcterms:created xsi:type=\"dcterms:W3CDTF\">{}</dcterms:created></cp:coreProperties>",
        x(title),
        x(created)
    )
}

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *t = c;
    }
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c = table[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

/// A zip archive of stored (uncompressed) files, with a fixed date so the same input gives the same bytes.
pub fn zip_store(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    let (time, date) = (0u16, (2020 - 1980) << 9 | 1 << 5 | 1);
    for (name, data) in files {
        let offset = out.len() as u32;
        let crc = crc32(data);
        let size = data.len() as u32;
        let local = |v: &mut Vec<u8>| {
            v.extend_from_slice(&20u16.to_le_bytes()); // version needed
            v.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 names
            v.extend_from_slice(&0u16.to_le_bytes()); // stored
            v.extend_from_slice(&time.to_le_bytes());
            v.extend_from_slice(&(date as u16).to_le_bytes());
            v.extend_from_slice(&crc.to_le_bytes());
            v.extend_from_slice(&size.to_le_bytes());
            v.extend_from_slice(&size.to_le_bytes());
            v.extend_from_slice(&(name.len() as u16).to_le_bytes());
            v.extend_from_slice(&0u16.to_le_bytes());
        };
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        local(&mut out);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // made by
        local(&mut central);
        central.extend_from_slice(&0u16.to_le_bytes()); // comment
        central.extend_from_slice(&0u16.to_le_bytes()); // disk
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attributes
        central.extend_from_slice(&0u32.to_le_bytes()); // external attributes
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// The codebook as a Word document (.docx).
pub fn docx(cb: &Codebook, created: &str) -> Vec<u8> {
    zip_store(&[
        ("[Content_Types].xml", CONTENT_TYPES.as_bytes().to_vec()),
        ("_rels/.rels", ROOT_RELS.as_bytes().to_vec()),
        ("docProps/core.xml", core_xml(&cb.title, created).into_bytes()),
        ("word/_rels/document.xml.rels", DOC_RELS.as_bytes().to_vec()),
        ("word/document.xml", document_xml(cb).into_bytes()),
        ("word/styles.xml", STYLES_XML.as_bytes().to_vec()),
        ("word/numbering.xml", NUMBERING_XML.as_bytes().to_vec()),
        ("word/settings.xml", SETTINGS_XML.as_bytes().to_vec()),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn sample() -> Dataset {
        let mut q = Variable::new("v1", "trust_1", VarType::Numeric, Origin::Source);
        q.label = "I trust my manager".into();
        q.level = Level::Ordinal;
        q.missing.codes.push(MissingCode { value: Scalar::Num(99.0), meaning: Some("Prefer not to answer".into()) });
        q.value_labels = vec![
            ValueLabel { value: Scalar::Num(1.0), label: "Strongly disagree".into() },
            ValueLabel { value: Scalar::Num(5.0), label: "Strongly agree".into() },
            ValueLabel { value: Scalar::Num(99.0), label: "Prefer not to answer".into() },
        ];
        let c = Variable::new("v2", "comment", VarType::Text, Origin::Source);
        Dataset {
            columns: vec![
                Column { var: q, data: ColumnData::Num(vec![1.0, 5.0, 99.0, f64::NAN, 3.0]), sys_reasons: BTreeMap::new() },
                Column { var: c, data: ColumnData::Text(vec![Some("a < b & c".into()), None, None, None, None]), sys_reasons: BTreeMap::new() },
            ],
            rows: vec![1, 2, 3, 4, 5],
            lookups: Default::default(),
        }
    }

    fn prov() -> Provenance {
        Provenance { source_file: "s.csv".into(), source_sha256: "abc".into(), source_bytes: 1, imported: "2026-12-08".into(), recipe_version: 2 }
    }

    #[test]
    fn options_join_labels_and_counts() {
        let cb = build(&sample(), &prov(), "Codebook");
        let e = &cb.entries[0];
        let vals: Vec<(&str, usize, bool)> = e.options.iter().map(|o| (o.value.as_str(), o.count, o.missing)).collect();
        assert_eq!(vals, vec![("1", 1, false), ("3", 1, false), ("5", 1, false), ("99", 1, true)]);
        assert_eq!(e.blank, 1);
        assert!(e.stats.iter().any(|(k, v)| k == "Mean" && v == "3"), "mean of 1, 5 and 3 leaves out 99: {:?}", e.stats);
        let h = html(&cb);
        assert!(h.contains("<caption>Response options of trust_1</caption>"));
        assert!(!h.contains("a < b"), "text is escaped");
    }

    #[test]
    fn docx_is_a_valid_zip_and_the_same_every_time() {
        let cb = build(&sample(), &prov(), "Codebook & more");
        let a = docx(&cb, "2026-12-08T00:00:00Z");
        let b = docx(&cb, "2026-12-08T00:00:00Z");
        assert_eq!(a, b);
        assert_eq!(&a[..4], b"PK\x03\x04");
        assert_eq!(&a[a.len() - 22..a.len() - 18], b"PK\x05\x06");
        let doc = document_xml(&cb);
        assert!(doc.contains("<w:pStyle w:val=\"Heading1\"/>"));
        assert!(doc.contains("<w:tblHeader/>"));
        assert!(doc.contains("Codebook &amp; more"));
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }
}
