//! File formats for Prism Codebook: readers that turn a file into a raw table, and writers for the clean dataset.
//! CSV, Excel, SPSS and Stata are read; SPSS, Excel and Stata are written.

pub mod csv;
pub mod excel;
pub mod rds;
pub mod spss;
pub mod stata;
pub mod xlsx;

use prismcodebook_core::table::{HeaderRows, ImportSpec, RawTable, SourceFormat};
use std::path::Path;

/// Settings a reader needs, apart from the column choices.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReadOptions {
    pub delimiter: Option<char>,
    pub encoding: Option<String>,
    pub sheet: Option<String>,
    pub header_row: Option<usize>,
    /// The rows under the names that are not data (CSV); see [`ImportSpec::header_rows`].
    pub header_rows: Option<HeaderRows>,
}

impl ReadOptions {
    pub fn from_spec(spec: &ImportSpec) -> Self {
        ReadOptions { delimiter: spec.delimiter, encoding: spec.encoding.clone(), sheet: spec.sheet.clone(), header_row: Some(spec.header_row), header_rows: spec.header_rows }
    }
}

/// What the reader found, besides the table: the settings it detected, to store in the import settings.
#[derive(Debug, Clone, PartialEq)]
pub struct Read {
    pub table: RawTable,
    pub format: SourceFormat,
    pub delimiter: Option<char>,
    pub encoding: Option<String>,
    pub sheet: Option<String>,
    pub sheets: Vec<String>,
    pub multi_header: bool,
}

pub fn detect_format(path: &Path) -> Result<SourceFormat, String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "csv" | "txt" | "tsv" | "tab" | "dat" => Ok(SourceFormat::Csv),
        "xlsx" | "xlsm" | "xls" | "xlsb" | "ods" => Ok(SourceFormat::Excel),
        "sav" | "zsav" => Ok(SourceFormat::Spss),
        "dta" => Ok(SourceFormat::Stata),
        _ => {
            // Look inside.
            let mut head = [0u8; 11];
            use std::io::Read as _;
            if let Ok(mut f) = std::fs::File::open(path) {
                let _ = f.read(&mut head);
            }
            if head.starts_with(b"$FL2") || head.starts_with(b"$FL3") {
                Ok(SourceFormat::Spss)
            } else if &head == b"<stata_dta>" || (matches!(head[0], 113..=115) && matches!(head[1], 1 | 2) && head[2] == 1) {
                Ok(SourceFormat::Stata)
            } else if head.starts_with(b"PK") {
                Ok(SourceFormat::Excel)
            } else {
                Ok(SourceFormat::Csv)
            }
        }
    }
}

/// Reads a source file with the given options.
pub fn read(path: &Path, format: SourceFormat, opts: &ReadOptions) -> Result<Read, String> {
    match format {
        SourceFormat::Csv => {
            let bytes = std::fs::read(path).map_err(|e| format!("the file could not be read: {}", e))?;
            let o = csv::CsvOptions { delimiter: opts.delimiter, encoding: opts.encoding.clone(), header_row: opts.header_row.unwrap_or(1), header_rows: opts.header_rows };
            let r = csv::read_bytes(&bytes, &o)?;
            Ok(Read { table: r.table, format, delimiter: Some(r.delimiter), encoding: Some(r.encoding), sheet: None, sheets: vec![], multi_header: r.multi_header })
        }
        SourceFormat::Excel => {
            let sheets = excel::sheet_names(path)?;
            let (table, sheet) = excel::read(path, opts.sheet.as_deref(), opts.header_row.unwrap_or(1))?;
            Ok(Read { table, format, delimiter: None, encoding: None, sheet: Some(sheet), sheets, multi_header: false })
        }
        SourceFormat::Spss => Ok(Read { table: spss::read(path)?, format, delimiter: None, encoding: None, sheet: None, sheets: vec![], multi_header: false }),
        SourceFormat::Stata => Ok(Read { table: stata::read(path)?, format, delimiter: None, encoding: None, sheet: None, sheets: vec![], multi_header: false }),
        SourceFormat::PrismSurvey => Err("Prism Survey exports arrive in a later build".into()),
    }
}
