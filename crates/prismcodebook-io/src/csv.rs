//! CSV and delimited text: encoding and delimiter detection, a quoted-field parser, and the multi-header survey layout
//! (a row of names, a row of question text, and a row of import IDs before the data).

use prismcodebook_core::table::{HeaderRows, RawColumn, RawTable};

#[derive(Debug, Clone, PartialEq)]
pub struct CsvOptions {
    /// `None` detects it.
    pub delimiter: Option<char>,
    /// `None` detects it: a byte order mark, else UTF-8 when the bytes are valid UTF-8, else Windows-1252.
    pub encoding: Option<String>,
    /// The row holding the names, counted from 1.
    pub header_row: usize,
    /// Which rows under the names are not data. `None` recognizes only the layout with a row of import IDs, as recipes
    /// made before the choice existed expect.
    pub header_rows: Option<HeaderRows>,
}

impl Default for CsvOptions {
    fn default() -> Self {
        CsvOptions { delimiter: None, encoding: None, header_row: 1, header_rows: None }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CsvRead {
    pub table: RawTable,
    pub delimiter: char,
    pub encoding: String,
    pub multi_header: bool,
}

/// Decodes bytes to text, returning the text and the encoding name used.
pub fn decode(bytes: &[u8], forced: Option<&str>) -> Result<(String, String), String> {
    if let Some(name) = forced {
        let enc = encoding_rs::Encoding::for_label(name.as_bytes()).ok_or_else(|| format!("`{}` is not an encoding Prism Codebook knows", name))?;
        let (text, _, bad) = enc.decode(bytes);
        if bad {
            return Err(format!("the file has bytes that are not valid {}", enc.name()));
        }
        return Ok((text.into_owned(), enc.name().to_string()));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8(rest.to_vec()).map(|s| (s, "UTF-8".into())).map_err(|_| "the file says it is UTF-8 and has invalid bytes".into());
    }
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        let enc = if bytes[0] == 0xFF { encoding_rs::UTF_16LE } else { encoding_rs::UTF_16BE };
        let (text, _, _) = enc.decode(bytes);
        return Ok((text.into_owned(), enc.name().to_string()));
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => Ok((s.to_string(), "UTF-8".into())),
        Err(_) => {
            let (text, _, _) = encoding_rs::WINDOWS_1252.decode(bytes);
            Ok((text.into_owned(), "windows-1252".into()))
        }
    }
}

/// Splits text into records of fields. Quotes follow the usual rules: a field in double quotes may hold delimiters,
/// line breaks and doubled quotes.
pub fn parse(text: &str, delim: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_q = false;
    let mut at_start = true;
    let mut chars = text.chars().peekable();
    let mut any = false;
    while let Some(c) = chars.next() {
        any = true;
        if in_q {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    in_q = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        if c == '"' && at_start {
            in_q = true;
            at_start = false;
        } else if c == delim {
            row.push(std::mem::take(&mut field));
            at_start = true;
        } else if c == '\r' || c == '\n' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut field));
            rows.push(std::mem::take(&mut row));
            at_start = true;
            any = false;
        } else {
            field.push(c);
            at_start = false;
        }
    }
    if any || !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// Picks the delimiter that splits the first lines into the same number of fields, more than one.
pub fn detect_delimiter(text: &str) -> char {
    let sample: String = text.chars().take(64 * 1024).collect();
    let mut best = (',', 0usize, false);
    for d in [',', ';', '\t', '|'] {
        let rows = parse(&sample, d);
        let rows: Vec<&Vec<String>> = rows.iter().take(30).filter(|r| !(r.len() == 1 && r[0].is_empty())).collect();
        if rows.is_empty() {
            continue;
        }
        let n = rows[0].len();
        let consistent = rows.iter().all(|r| r.len() == n);
        if n > 1 && (consistent && !best.2 || (consistent == best.2 && n > best.1)) {
            best = (d, n, consistent);
        }
    }
    best.0
}

fn is_import_id_row(row: &[String]) -> bool {
    let filled: Vec<&String> = row.iter().filter(|c| !c.trim().is_empty()).collect();
    !filled.is_empty() && filled.iter().filter(|c| c.trim_start().starts_with("{\"ImportId\"") || c.trim_start().starts_with("{'ImportId'")).count() * 2 > filled.len()
}

/// Whether the first of `rows` (the rows under the names) is question text and not an answer: it fills nearly every
/// column with different words, over at least two columns whose other values are all numbers or dates.
fn is_question_row(rows: &[Vec<String>], ncols: usize) -> bool {
    if rows.len() < 3 {
        return false;
    }
    let cell = |r: usize, c: usize| rows[r].get(c).map(|s| s.trim()).unwrap_or("");
    let filled: Vec<&str> = (0..ncols).map(|c| cell(0, c)).filter(|s| !s.is_empty()).collect();
    if filled.len() * 10 < ncols * 8 || !filled.iter().any(|s| s.contains(' ')) {
        return false;
    }
    let distinct: std::collections::HashSet<&str> = filled.iter().copied().collect();
    if distinct.len() * 10 < filled.len() * 8 {
        return false;
    }
    let wordless = |s: &str| !s.chars().any(|ch| ch.is_alphabetic());
    let (mut numeric, mut worded) = (0, 0);
    for c in 0..ncols {
        let mut vals = (1..rows.len().min(500)).map(|r| cell(r, c)).filter(|s| !s.is_empty()).peekable();
        if vals.peek().is_some() && vals.all(wordless) {
            numeric += 1;
            worded += !wordless(cell(0, c)) as usize;
        }
    }
    numeric >= 2 && worded * 10 >= numeric * 8
}

/// Reads CSV bytes into a raw table of text columns.
pub fn read_bytes(bytes: &[u8], opts: &CsvOptions) -> Result<CsvRead, String> {
    let (text, encoding) = decode(bytes, opts.encoding.as_deref())?;
    let delimiter = opts.delimiter.unwrap_or_else(|| detect_delimiter(&text));
    let mut rows = parse(&text, delimiter);
    // Drop trailing empty lines.
    while rows.last().map(|r| r.iter().all(|c| c.is_empty())).unwrap_or(false) {
        rows.pop();
    }
    if opts.header_row == 0 || opts.header_row > rows.len() {
        return Err(format!("the file has {} rows, so row {} cannot hold the names", rows.len(), opts.header_row));
    }
    let mut notes = Vec::new();
    if opts.header_row > 1 {
        notes.push(format!("The first {} row{} before the names were skipped.", opts.header_row - 1, if opts.header_row == 2 { "" } else { "s" }));
    }
    let header = rows[opts.header_row - 1].clone();
    let mut data_start = opts.header_row;
    let mut labels: Vec<String> = vec![String::new(); header.len()];
    let has_ids = rows.len() > opts.header_row + 1 && is_import_id_row(&rows[opts.header_row + 1]);
    let extra = match opts.header_rows {
        Some(HeaderRows::Names) => 0,
        Some(HeaderRows::NamesLabels) => 1,
        Some(HeaderRows::NamesLabelsIds) => 2,
        Some(HeaderRows::Detect) if !has_ids && is_question_row(&rows[opts.header_row..], header.len()) => 1,
        None | Some(HeaderRows::Detect) => 2 * has_ids as usize,
    };
    let multi = extra > 0;
    if multi {
        if rows.len() < opts.header_row + extra {
            return Err(format!("the file has {} rows, too few for the {} rows said to be above the data", rows.len(), opts.header_row + extra));
        }
        labels = rows[opts.header_row].clone();
        labels.resize(header.len(), String::new());
        data_start = opts.header_row + extra;
        notes.push(match (extra, opts.header_rows) {
            (2, None | Some(HeaderRows::Detect)) => "Recognized the multi-header survey layout: the row of question text became variable labels, and it and the row of import IDs were removed from the data.".into(),
            (2, _) => "The row of question text became variable labels, and it and the row of import IDs were removed from the data.".into(),
            (_, Some(HeaderRows::Detect)) => "The row under the names looks like question text, so it became variable labels and was removed from the data. If it is a row of answers, choose \"Names only\" and read the file again.".into(),
            _ => "The row of question text became variable labels and was removed from the data.".into(),
        });
    }
    let ncols = header.len();
    let data = rows.split_off(data_start.min(rows.len()));
    let n_data = data.len();
    let mut long_rows = 0;
    let mut short_rows = 0;
    let mut cols: Vec<Vec<Option<String>>> = vec![Vec::with_capacity(n_data); ncols];
    for r in data {
        if r.len() > ncols {
            long_rows += 1;
        } else if r.len() < ncols && !(r.len() == 1 && r[0].is_empty()) {
            short_rows += 1;
        }
        let mut fields = r.into_iter();
        for col in cols.iter_mut() {
            let v = fields.next().unwrap_or_default();
            col.push(if v.is_empty() { None } else { Some(v) });
        }
    }
    if long_rows > 0 {
        notes.push(format!("{} row{} had more fields than there are names; the extra fields were not read.", long_rows, if long_rows == 1 { "" } else { "s" }));
    }
    if short_rows > 0 {
        notes.push(format!("{} row{} had fewer fields than there are names; the missing fields are blank.", short_rows, if short_rows == 1 { "" } else { "s" }));
    }
    let names = unique_names(&header, &mut notes);
    let columns = names
        .into_iter()
        .zip(cols)
        .zip(labels)
        .map(|((n, v), l)| {
            let mut c = RawColumn::text(&n, v);
            c.label = l.trim().to_string();
            c
        })
        .collect();
    Ok(CsvRead { table: RawTable { columns, n_rows: n_data, notes, header_extra: extra, ..Default::default() }, delimiter, encoding, multi_header: multi })
}

/// Makes names usable: blank names become `column_N`, repeats get `_2`, `_3`.
pub fn unique_names(header: &[String], notes: &mut Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (k, h) in header.iter().enumerate() {
        let base = if h.trim().is_empty() {
            notes.push(format!("Column {} had no name and was called column_{}.", k + 1, k + 1));
            format!("column_{}", k + 1)
        } else {
            h.trim().to_string()
        };
        let mut name = base.clone();
        let mut i = 2;
        while out.iter().any(|o| o.eq_ignore_ascii_case(&name)) {
            name = format!("{}_{}", base, i);
            i += 1;
        }
        if name != base {
            notes.push(format!("A second column named `{}` was called `{}`.", base, name));
        }
        out.push(name);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_quotes_and_line_breaks() {
        let rows = parse("a,b\r\n\"x, y\",\"he said \"\"hi\"\"\nthere\"\n", ',');
        assert_eq!(rows, vec![vec!["a", "b"], vec!["x, y", "he said \"hi\"\nthere"]]);
    }

    #[test]
    fn detects_delimiters_and_encodings() {
        assert_eq!(detect_delimiter("a;b;c\n1;2;3\n"), ';');
        assert_eq!(detect_delimiter("a\tb\n1\t2\n"), '\t');
        assert_eq!(detect_delimiter("a,b\n\"1;2\",3\n"), ',');
        let (t, e) = decode(&[0xEF, 0xBB, 0xBF, b'a'], None).unwrap();
        assert_eq!((t.as_str(), e.as_str()), ("a", "UTF-8"));
        let (t, e) = decode(&[b'c', b'a', b'f', 0xE9], None).unwrap();
        assert_eq!((t.as_str(), e.as_str()), ("caf\u{e9}", "windows-1252"));
    }

    #[test]
    fn multi_header_layout() {
        let src = "ResponseId,Q1,Q2\nResponse ID,How satisfied are you?,\"Age, in years\"\n{\"ImportId\":\"_recordId\"},{\"ImportId\":\"QID1\"},{\"ImportId\":\"QID2\"}\nR_1,4,30\nR_2,,41\n";
        let r = read_bytes(src.as_bytes(), &CsvOptions::default()).unwrap();
        assert!(r.multi_header);
        assert_eq!(r.table.n_rows, 2);
        assert_eq!(r.table.columns[1].name, "Q1");
        assert_eq!(r.table.columns[1].label, "How satisfied are you?");
        assert_eq!(r.table.columns[2].label, "Age, in years");
        assert_eq!(r.table.columns[1].data.get(1), prismcodebook_core::CellRef::Sys);
    }

    #[test]
    fn question_text_without_import_ids() {
        let read = |src: &str, h| read_bytes(src.as_bytes(), &CsvOptions { header_rows: h, ..Default::default() }).unwrap();
        let src = "id,q1,q2,city\nResponse ID,How satisfied are you?,\"Age, in years\",Where do you live?\nR_1,4,30,Leeds\nR_2,,41,York\n";
        let r = read(src, Some(HeaderRows::Detect));
        assert_eq!((r.table.n_rows, r.table.header_extra, r.multi_header), (2, 1, true));
        assert_eq!(r.table.columns[2].label, "Age, in years");
        // Recipes from before the choice read the file as they always did, and the person can say otherwise.
        assert_eq!(read(src, None).table.n_rows, 3);
        assert_eq!(read(src, Some(HeaderRows::Names)).table.n_rows, 3);
        // An ordinary file, and one whose first answer is a missing word, keep every row.
        assert_eq!(read("id,q1,q2\nR_1,4,30\nR_2,3,41\nR_3,2,22\n", Some(HeaderRows::Detect)).table.n_rows, 3);
        assert_eq!(read("id,q1,q2\nno one,NA,NA\nR_2,3,41\nR_3,2,22\n", Some(HeaderRows::Detect)).table.n_rows, 3);
        assert_eq!(read("a,b\nA,B\nid1,id2\n1,2\n", Some(HeaderRows::NamesLabelsIds)).table.n_rows, 1);
    }

    #[test]
    fn keeps_leading_zeros_as_text() {
        let r = read_bytes(b"id,q\n0017,1\n", &CsvOptions::default()).unwrap();
        assert_eq!(r.table.columns[0].data.get(0), prismcodebook_core::CellRef::Text("0017"));
    }
}
