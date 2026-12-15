//! The recipe as an R script, so the cleaning can be reproduced outside Prism Codebook.
//!
//! The script reads the source file, gives each column its stable variable ID, and repeats every active step with
//! small helper functions that follow the engine's rules: declared missing codes stay in the data and are left out of
//! calculations, comparisons with a missing value are missing, and a scale score needs its fewest answered items.
//! It uses base R; an SPSS or Stata source needs the haven package and an Excel source the readxl package.
//!
//! The script is a convenience. Prism Codebook's own canonical CSV stays the reference: R writes numbers with 15
//! significant digits, so the R output can differ from it in the last digit.

use crate::formula::{self, Expr};
use crate::model::*;
use crate::recipe::{Recipe, StepStatus};
use crate::steps::{self, Otherwise, RecodeFrom, RecodeTo, ScoreMethod, StandardizeMethod, StepKind};
use crate::table::{build_dataset, RawTable, SourceFormat};

/// An R string literal.
fn q(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// An R number literal that reads back as the same double.
fn n(x: f64) -> String {
    if x.is_nan() {
        "NA_real_".into()
    } else if x.is_infinite() {
        if x > 0.0 { "Inf".into() } else { "-Inf".into() }
    } else {
        // The shortest form that reads back as the same double, which R also reads exactly.
        fmt_num(x)
    }
}

fn lit(s: &Scalar) -> String {
    match s {
        Scalar::Num(x) => n(*x),
        Scalar::Text(t) => q(t),
    }
}

/// A comment line, with line breaks in user text flattened.
fn comment(s: &str) -> String {
    format!("# {}", s.replace(['\r', '\n'], " "))
}

fn col(id: &str) -> String {
    format!("d[[{}]]", q(id))
}

/// Which rows of `x` (a column of the given type) match any of the values, following [`Scalar::matches`].
fn match_values(x: &str, numeric: bool, values: &[Scalar]) -> String {
    let mut parts = Vec::new();
    if numeric {
        let nums: Vec<String> = values.iter().filter_map(|v| v.as_f64()).map(n).collect();
        if !nums.is_empty() {
            parts.push(format!("{} %in% c({})", x, nums.join(", ")));
        }
    } else {
        let texts: Vec<String> = values.iter().filter_map(|v| if let Scalar::Text(t) = v { Some(q(t)) } else { None }).collect();
        let nums: Vec<String> = values.iter().filter_map(|v| if let Scalar::Num(x) = v { Some(n(*x)) } else { None }).collect();
        if !texts.is_empty() {
            parts.push(format!("{} %in% c({})", x, texts.join(", ")));
        }
        if !nums.is_empty() {
            parts.push(format!("pc_num({}) %in% c({})", x, nums.join(", ")));
        }
    }
    if parts.is_empty() {
        format!("rep(FALSE, length({}))", x)
    } else {
        parts.join(" | ")
    }
}

/// Translates a compiled formula into a vectorised R expression over the data frame `d`.
fn expr(e: &Expr, ds: &Dataset) -> String {
    match e {
        Expr::Num(x) => n(*x),
        Expr::Str(s) => q(s),
        Expr::Var(i) => format!("pc_valid({})", q(&ds.columns[*i].var.id)),
        Expr::Neg(x) => format!("(-pc_num({}))", expr(x, ds)),
        Expr::Not(x) => format!("pc_bool(!pc_truth({}))", expr(x, ds)),
        Expr::Bin(op, a, b) => {
            let (l, r) = (expr(a, ds), expr(b, ds));
            match *op {
                "and" => format!("pc_bool(pc_truth({}) & pc_truth({}))", l, r),
                "or" => format!("pc_bool(pc_truth({}) | pc_truth({}))", l, r),
                "=" | "!=" | "<" | "<=" | ">" | ">=" => format!("pc_cmp({}, {}, {})", l, r, q(op)),
                other => format!("pc_arith({}, {}, {})", l, r, q(other)),
            }
        }
        Expr::Call(f, args) => {
            let a: Vec<String> = args.iter().map(|x| expr(x, ds)).collect();
            match f.as_str() {
                "mean" | "sum" | "min" | "max" | "nvalid" => format!("pc_rows({}, {})", q(f), a.join(", ")),
                "if" => format!("pc_if({}, {}, {})", a[0], a[1], a[2]),
                "missing" => format!("as.numeric(is.na({}))", a[0]),
                "value" => match &args[0] {
                    Expr::Var(i) => col(&ds.columns[*i].var.id),
                    _ => "NA".into(),
                },
                "len" => format!("pc_len({})", a[0]),
                "lower" => format!("pc_lower({})", a[0]),
                "upper" => format!("pc_upper({})", a[0]),
                "contains" => format!("pc_contains({}, {})", a[0], a[1]),
                "round" => format!("pc_round({}, {})", a[0], a.get(1).cloned().unwrap_or_else(|| "0".into())),
                "ln" => format!("pc_math(log, {})", a[0]),
                "ceil" => format!("pc_math(ceiling, {})", a[0]),
                other => format!("pc_math({}, {})", other, a[0]),
            }
        }
    }
}

const PRELUDE: &str = r#"# ---- Helpers that follow Prism Codebook's rules ------------------------------------------------------------
# Declared missing values by variable ID. They stay in the data and are left out of calculations.
pc_missing <- list()
pc_is_decl <- function(id, x) {
  m <- pc_missing[[id]]
  out <- rep(FALSE, length(x))
  if (is.null(m)) return(out)
  if (length(m$codes)) out <- out | (x %in% m$codes)
  if (!is.null(m$range)) {
    v <- suppressWarnings(as.numeric(x))
    out <- out | (!is.na(v) & v >= m$range[1] & v <= m$range[2])
  }
  out & !is.na(x)
}
# A variable with its declared missing values set to NA, for calculations.
pc_valid <- function(id) { x <- d[[id]]; x[pc_is_decl(id, x)] <- NA; x }
pc_num <- function(x) if (is.character(x)) suppressWarnings(as.numeric(trimws(x))) else as.numeric(x)
pc_fin <- function(x) { x[!is.finite(x)] <- NA; x }
pc_truth <- function(x) if (is.character(x)) nzchar(x) else x != 0
pc_bool <- function(b) as.numeric(b)
pc_n <- function(x) rep_len(x, nrow(d))
pc_str <- function(x) if (is.character(x)) x else ifelse(is.na(x), NA, as.character(x))
# Text is compared character by character (code points), as Prism Codebook does, whatever the locale.
pc_less <- function(a, b) mapply(function(p, q) {
  if (is.na(p) || is.na(q)) return(NA)
  x <- utf8ToInt(p); y <- utf8ToInt(q); k <- min(length(x), length(y))
  i <- which(x[seq_len(k)] != y[seq_len(k)])
  if (length(i)) x[i[1]] < y[i[1]] else length(x) < length(y)
}, a, b, USE.NAMES = FALSE)
pc_cmp <- function(a, b, op) {
  a <- pc_n(a); b <- pc_n(b)
  miss <- is.na(a) | is.na(b)
  bad <- rep(FALSE, length(a))
  if (is.character(a) && is.character(b)) {
    o <- ifelse(a == b, 0, ifelse(pc_less(a, b), -1, 1))
  } else {
    x <- pc_num(a); y <- pc_num(b)
    bad <- !miss & (is.na(x) | is.na(y))  # text that is not a number, compared with a number
    o <- sign(x - y)
  }
  r <- as.numeric(switch(op, "=" = o == 0, "!=" = o != 0, "<" = o < 0, "<=" = o <= 0, ">" = o > 0, ">=" = o >= 0))
  r[bad] <- if (op == "=") 0 else if (op == "!=") 1 else NA
  r[miss] <- NA
  r
}
pc_arith <- function(a, b, op) {
  x <- pc_n(pc_num(a)); y <- pc_n(pc_num(b))
  r <- switch(op, "+" = x + y, "-" = x - y, "*" = x * y,
              "/" = ifelse(y == 0, NA, x / y), "%" = ifelse(y == 0, NA, x %% abs(y)), "^" = x ^ y)
  r[is.na(x) | is.na(y)] <- NA
  pc_fin(r)
}
pc_rows <- function(f, ...) {
  m <- do.call(cbind, lapply(list(...), function(v) pc_n(pc_num(v))))
  k <- rowSums(!is.na(m))
  s <- rowSums(m, na.rm = TRUE)
  r <- switch(f, nvalid = as.numeric(k), sum = s, mean = s / k,
              min = suppressWarnings(apply(m, 1, min, na.rm = TRUE)),
              max = suppressWarnings(apply(m, 1, max, na.rm = TRUE)))
  if (f != "nvalid") r[k == 0] <- NA
  r
}
pc_if <- function(test, yes, no) { t <- pc_truth(pc_n(test)); ifelse(t, pc_n(yes), pc_n(no)) }
pc_len <- function(x) ifelse(is.na(x), NA, nchar(pc_str(x)))
pc_lower <- function(x) tolower(pc_str(x))
pc_upper <- function(x) toupper(pc_str(x))
pc_contains <- function(a, b) {
  a <- pc_n(pc_str(a)); b <- pc_n(pc_str(b))
  r <- as.numeric(mapply(function(p, q) grepl(tolower(q), tolower(p), fixed = TRUE), a, b, USE.NAMES = FALSE))
  r[is.na(a) | is.na(b)] <- NA
  r
}
# Rounds half away from zero, so 2.5 becomes 3 and 2.675 becomes 2.68.
pc_round <- function(x, digits = 0) {
  x <- pc_num(x); p <- 10 ^ digits
  pc_fin(sign(x) * floor(round(abs(x) * p, 9) + 0.5) / p)
}
pc_math <- function(f, x) pc_fin(suppressWarnings(f(pc_num(x))))
pc_score <- function(items, method, min_answered) {
  m <- do.call(cbind, lapply(items, pc_valid))
  k <- rowSums(!is.na(m)); s <- rowSums(m, na.rm = TRUE)
  r <- if (method == "mean") s / k else s
  r[k < min_answered] <- NA
  r
}
# The text a cell matches on: numbers in their shortest form, blanks as NA.
pc_key <- function(x) { x <- pc_str(x); x[!is.na(x) & x == ""] <- NA; x }
pc_file_key <- function(x, numeric) {
  x <- trimws(pc_str(x)); x[!is.na(x) & x == ""] <- NA
  if (numeric) { v <- suppressWarnings(as.numeric(x)); x <- ifelse(is.finite(v), as.character(v), x) }
  x
}
pc_join_keys <- function(parts) { k <- do.call(paste, c(parts, sep = "\r")); k[Reduce(`|`, lapply(parts, is.na))] <- NA; k }
# Another file of the project, read with its first row as the names.
pc_read_other <- function(path) {
  ext <- tolower(tools::file_ext(path))
  if (ext %in% c("xlsx", "xls")) return(as.data.frame(readxl::read_excel(path)))
  if (ext == "sav") return(as.data.frame(haven::zap_labels(haven::read_sav(path, user_na = TRUE))))
  if (ext == "dta") return(as.data.frame(haven::zap_labels(haven::read_dta(path))))
  read.csv(path, sep = if (ext == "tsv") "\t" else ",", colClasses = "character", na.strings = character(0),
           check.names = FALSE, fileEncoding = "UTF-8-BOM")
}
pc_column <- function(raw, names) {
  for (nm in names) if (nm %in% colnames(raw)) return(raw[[nm]])
  stop("the source has no column ", paste(names, collapse = " or "), call. = FALSE)
}
pc_text <- function(x) {
  if (inherits(x, "Date") || inherits(x, "POSIXt")) x <- format(x, "%Y-%m-%d")
  if (!is.character(x)) x <- ifelse(is.na(x), NA, as.character(x))
  x[!is.na(x) & x == ""] <- NA
  x
}
pc_date <- function(x, format) {
  if (inherits(x, "Date") || inherits(x, "POSIXt")) return(format(x, "%Y-%m-%d"))
  x <- trimws(sub("[ T][0:.]*$", "", pc_text(x)))
  format(as.Date(x, format = format), "%Y-%m-%d")
}
"#;

/// The R form of a date format such as `MM/DD/YYYY`.
fn r_date_format(f: &str) -> String {
    f.replace("YYYY", "%Y").replace("MM", "%m").replace("DD", "%d")
}

fn missing_list(m: &MissingDecl) -> String {
    let codes: Vec<String> = m.codes.iter().map(|c| lit(&c.value)).collect();
    let mut parts = vec![format!("codes = c({})", codes.join(", "))];
    if let Some((lo, hi)) = m.range {
        parts.push(format!("range = c({}, {})", n(lo), n(hi)));
    }
    format!("list({})", parts.join(", "))
}

/// Writes the R script for the recipe, run against the given source table.
pub fn r_script(recipe: &Recipe, raw: &RawTable, source_file: &str, created: &str) -> Result<String, String> {
    let (mut ds, _) = build_dataset(raw, &recipe.import, &[]);
    let mut o: Vec<String> = Vec::new();
    o.push(format!("# Prism Codebook recipe, version {}, as R code. Written {}.", recipe.version, created));
    o.push("#".into());
    o.push("# This script repeats the cleaning recorded in the recipe. Set `src` to the source file and run it; it writes".into());
    o.push("# clean-from-r.csv beside the source. Prism Codebook's canonical CSV stays the reference: R writes numbers with".into());
    o.push("# 15 significant digits, so the last digit can differ.".into());
    o.push("#".into());
    o.push("# Columns are known by their stable variable IDs (v1, v2, ... for source columns, s3.1 for the first variable".into());
    o.push("# step s3 creates) until the end, where they get their final names.".into());
    o.push(String::new());
    o.push(PRELUDE.trim_end().to_string());
    o.push(String::new());
    o.push("# ---- Read the source ------------------------------------------------------------------------------------".into());
    o.push(format!("src <- {}", q(source_file)));
    let spec = &recipe.import;
    match spec.format {
        SourceFormat::Csv | SourceFormat::PrismSurvey => {
            let sep = spec.delimiter.unwrap_or(',');
            let enc = match spec.encoding.as_deref() {
                None | Some("UTF-8") | Some("utf-8") => "UTF-8-BOM".to_string(),
                Some(e) => e.to_string(),
            };
            o.push(format!(
                "lines <- read.csv(src, header = FALSE, sep = {}, quote = \"\\\"\", colClasses = \"character\", na.strings = character(0),\n                  check.names = FALSE, comment.char = \"\", fileEncoding = {}, strip.white = FALSE)",
                q(&sep.to_string()),
                q(&enc)
            ));
            o.push(format!("header_row <- {}", spec.header_row));
            o.push("first <- header_row + 1".into());
            use crate::table::HeaderRows;
            match (spec.header_rows, raw.header_extra) {
                (Some(HeaderRows::Names), _) => {}
                (Some(HeaderRows::NamesLabelsIds), _) => o.push("first <- header_row + 3  # skip the question text and the import IDs under the names".into()),
                (_, 1) => o.push("first <- header_row + 2  # skip the question text under the names".into()),
                _ => {
                    o.push("# A survey export with a question-text row and an import-ID row under the names: skip both.".into());
                    o.push("if (nrow(lines) >= header_row + 2 && grepl('^\\\\{\"ImportId', lines[header_row + 2, 1])) first <- header_row + 3".into());
                }
            }
            o.push("raw <- lines[seq.int(first, length.out = max(0, nrow(lines) - first + 1)), , drop = FALSE]".into());
            o.push("colnames(raw) <- as.character(lines[header_row, ])".into());
        }
        SourceFormat::Excel => {
            o.push("# Needs the readxl package: install.packages(\"readxl\")".into());
            o.push(format!(
                "raw <- as.data.frame(readxl::read_excel(src, sheet = {}, skip = {}, col_names = TRUE, col_types = NULL))",
                spec.sheet.as_deref().map(q).unwrap_or_else(|| "1".into()),
                spec.header_row.saturating_sub(1)
            ));
        }
        SourceFormat::Spss => {
            o.push("# Needs the haven package: install.packages(\"haven\"). User-missing values are kept as values.".into());
            o.push("raw <- as.data.frame(haven::zap_labels(haven::read_sav(src, user_na = TRUE)))".into());
        }
        SourceFormat::Stata => {
            o.push("# Needs the haven package: install.packages(\"haven\").".into());
            o.push("raw <- haven::read_dta(src)".into());
            let tagged: Vec<&crate::table::RawColumn> = raw.columns.iter().filter(|c| !c.extended_codes.is_empty()).collect();
            if !tagged.is_empty() {
                o.push("# Codes declared missing were stored as extended missing values (.a, .b, ...); put the codes back, as".into());
                o.push("# Prism Codebook does when it reads the file.".into());
                o.push("pc_untag <- function(x, codes) { for (k in names(codes)) x[haven::is_tagged_na(x, k)] <- codes[[k]]; x }".into());
                for c in tagged {
                    let codes: Vec<String> = c.extended_codes.iter().map(|(k, x)| format!("{} = {}", k, n(*x))).collect();
                    o.push(format!("raw[[{}]] <- pc_untag(raw[[{}]], c({}))", q(&c.name), q(&c.name), codes.join(", ")));
                }
            }
            o.push("raw <- as.data.frame(haven::zap_labels(raw))".into());
            o.push("# Date-times (%tc) are text, as Prism Codebook reads them.".into());
            o.push("raw[] <- lapply(raw, function(x) if (inherits(x, \"POSIXct\")) format(x, \"%Y-%m-%d %H:%M:%S\", tz = \"UTC\") else x)".into());
        }
    }
    o.push(String::new());
    o.push("# Each column under its variable ID, read as the recipe says.".into());
    o.push("d <- data.frame(row.names = seq_len(nrow(raw)))".into());
    let mut names_line = Vec::new();
    for c in &ds.columns {
        let v = &c.var;
        let sv = spec.columns.iter().find(|s| s.id == v.id);
        let mut look = vec![q(&v.original_name)];
        if let Some(sv) = sv {
            look.extend(sv.aliases.iter().map(|a| q(a)));
        }
        let get = format!("pc_column(raw, c({}))", look.join(", "));
        let conv = match v.var_type {
            VarType::Numeric => format!("pc_num({})", get),
            VarType::Text => format!("pc_text({})", get),
            VarType::Date => format!("pc_date({}, {})", get, q(&r_date_format(sv.and_then(|s| s.date_format.as_deref()).unwrap_or("YYYY-MM-DD")))),
        };
        o.push(format!("{} <- {}", col(&v.id), conv));
        names_line.push(format!("{} = {}", q(&v.id), q(&v.name)));
    }
    o.push(format!("pc_name <- c({})", names_line.join(", ")));
    for c in &ds.columns {
        if !c.var.missing.codes.is_empty() || c.var.missing.range.is_some() {
            o.push(format!("pc_missing[[{}]] <- {}  # declared in the source file", q(&c.var.id), missing_list(&c.var.missing)));
        }
    }
    o.push(String::new());
    o.push("# ---- Steps ----------------------------------------------------------------------------------------------".into());

    for st in &recipe.steps {
        o.push(String::new());
        let title = format!("Step {}: {}", st.id, st.kind.type_name());
        if let StepStatus::Skipped { reason } = &st.status {
            o.push(comment(&format!("{} (skipped: {})", title, reason)));
            continue;
        }
        o.push(comment(&format!("{}. {}", title, crate::recipe::describe_step(&st.kind, &ds).replace('`', ""))));
        if let Some(note) = &st.note {
            if !note.trim().is_empty() {
                o.push(comment(&format!("Note: {}", note.trim())));
            }
        }
        let creates = &st.creates;
        let new_id = |k: usize| -> Result<String, String> { creates.get(k).cloned().ok_or_else(|| format!("step {} does not list the variables it creates", st.id)) };
        match &st.kind {
            StepKind::SetMissing { vars, codes, range, blank } => {
                for id in vars {
                    let c = ds.col(id).ok_or_else(|| format!("variable {} is not in the data at step {}", id, st.id))?;
                    let numeric = c.var.var_type == VarType::Numeric;
                    let cs: Vec<String> = codes
                        .iter()
                        .map(|m| if numeric { m.value.as_f64().map(n).unwrap_or_else(|| lit(&m.value)) } else { q(&m.value.display()) })
                        .collect();
                    let mut parts = vec![format!("codes = c({})", cs.join(", "))];
                    if let Some((lo, hi)) = range {
                        parts.push(format!("range = c({}, {})", n(*lo), n(*hi)));
                    }
                    o.push(format!("pc_missing[[{}]] <- list({})", q(id), parts.join(", ")));
                    if !numeric {
                        match blank {
                            BlankRule::Valid => o.push(format!("{} <- ifelse(is.na({}), \"\", {})  # a blank is a valid, empty answer", col(id), col(id), col(id))),
                            BlankRule::SystemMissing => o.push(format!("{}[{} %in% \"\"] <- NA", col(id), col(id))),
                        }
                    }
                }
            }
            StepKind::Rename { var, name } => o.push(format!("pc_name[{}] <- {}", q(var), q(name.trim()))),
            StepKind::Relabel { .. } | StepKind::SetNote { .. } | StepKind::SetValueLabels { .. } | StepKind::SetLevel { .. } | StepKind::SetScale { .. } | StepKind::MarkSkipped { .. } => {
                o.push("# Documentation only: the values do not change.".into());
            }
            StepKind::ToNumeric { var, .. } => {
                o.push(format!("{} <- pc_num({})", col(var), col(var)));
                o.push(format!("if (!is.null(pc_missing[[{0}]])) pc_missing[[{0}]]$codes <- suppressWarnings(as.numeric(pc_missing[[{0}]]$codes[!is.na(suppressWarnings(as.numeric(pc_missing[[{0}]]$codes)))]))", q(var)));
            }
            StepKind::ToText { var } => {
                o.push(format!("{} <- pc_str({})", col(var), col(var)));
                o.push(format!("if (!is.null(pc_missing[[{0}]])) pc_missing[[{0}]] <- list(codes = as.character(pc_missing[[{0}]]$codes))", q(var)));
            }
            StepKind::Recode { var, rules, otherwise, into, .. } => {
                let c = ds.col(var).ok_or_else(|| format!("variable {} is not in the data at step {}", var, st.id))?;
                let numeric = c.var.var_type == VarType::Numeric;
                o.push(format!("x <- {}", col(var)));
                o.push(match otherwise {
                    Otherwise::Copy => "out <- x".into(),
                    Otherwise::SystemMissing => "out <- x; out[] <- NA".into(),
                });
                o.push("done <- rep(FALSE, length(x))".into());
                for rule in rules {
                    let cond = match &rule.from {
                        RecodeFrom::SystemMissing => "is.na(x)".to_string(),
                        RecodeFrom::Values { values } => format!("({})", match_values("x", numeric, values)),
                        RecodeFrom::Range { lo, hi } => format!("(!is.na(x) & x >= {} & x <= {})", n(*lo), n(*hi)),
                    };
                    let to = match &rule.to {
                        RecodeTo::SystemMissing => "NA".to_string(),
                        RecodeTo::Value { value } => {
                            if numeric {
                                value.as_f64().map(n).ok_or_else(|| format!("step {} recodes a numeric variable to text", st.id))?
                            } else {
                                q(&value.display())
                            }
                        }
                    };
                    o.push(format!("hit <- !done & {}; out[hit] <- {}; done <- done | hit", cond, to));
                }
                match into {
                    Some(_) => {
                        let id = new_id(0)?;
                        o.push(format!("{} <- out", col(&id)));
                        o.push(format!("pc_missing[[{}]] <- pc_missing[[{}]]", q(&id), q(var)));
                    }
                    None => o.push(format!("{} <- out", col(var))),
                }
            }
            StepKind::ReverseCode { vars, min, max, into_suffix, scales } => {
                for (k, id) in vars.iter().enumerate() {
                    let (min, max) = steps::item_scale(scales, id, *min, *max);
                    let (min, max) = (&min, &max);
                    let name = ds.col(id).map(|c| c.var.name.clone()).unwrap_or_else(|| id.clone());
                    o.push(format!("x <- {}; ok <- !is.na(x) & !pc_is_decl({}, x)", col(id), q(id)));
                    o.push(format!(
                        "if (any(x[ok] < {lo} | x[ok] > {hi})) stop({}, call. = FALSE)",
                        q(&format!("{} has valid values outside the {} to {} scale; the recipe stops here, as Prism Codebook does", name, fmt_num(*min), fmt_num(*max))),
                        lo = n(*min),
                        hi = n(*max)
                    ));
                    o.push(format!("x[ok] <- {} - x[ok]", n(min + max)));
                    match into_suffix {
                        Some(_) => {
                            let nid = new_id(k)?;
                            o.push(format!("{} <- x", col(&nid)));
                            o.push(format!("pc_missing[[{}]] <- pc_missing[[{}]]", q(&nid), q(id)));
                        }
                        None => o.push(format!("{} <- x", col(id))),
                    }
                }
            }
            StepKind::ScaleScore { items, method, min_answered, .. } => {
                let ids: Vec<String> = items.iter().map(|i| q(i)).collect();
                o.push(format!(
                    "{} <- pc_score(c({}), {}, {})",
                    col(&new_id(0)?),
                    ids.join(", "),
                    q(match method {
                        ScoreMethod::Mean => "mean",
                        ScoreMethod::Sum => "sum",
                    }),
                    min_answered
                ));
            }
            StepKind::Compute { formula: f, .. } => {
                let e = formula::compile(f, &ds)?;
                o.push(format!("{} <- pc_n({})", col(&new_id(0)?), expr(&e, &ds)));
            }
            StepKind::Standardize { var, method, .. } => {
                o.push(format!("x <- pc_valid({})", q(var)));
                o.push(match method {
                    StandardizeMethod::Z => format!("{} <- (x - mean(x, na.rm = TRUE)) / sd(x, na.rm = TRUE)", col(&new_id(0)?)),
                    StandardizeMethod::Center => format!("{} <- x - mean(x, na.rm = TRUE)", col(&new_id(0)?)),
                });
            }
            StepKind::Flag { rule, .. } => {
                let e = formula::compile(rule, &ds)?;
                o.push(format!("f <- pc_truth(pc_n({}))", expr(&e, &ds)));
                o.push(format!("{} <- ifelse(is.na(f), 0, as.numeric(f))  # a rule that cannot be decided does not flag", col(&new_id(0)?)));
            }
            StepKind::FlagSpeed { var, below_seconds, below_median_fraction, .. } => {
                o.push(format!("x <- pc_valid({})", q(var)));
                match (below_seconds, below_median_fraction) {
                    (Some(s), _) => o.push(format!("cutoff <- {}", n(*s))),
                    (_, Some(f)) => o.push(format!("cutoff <- median(x, na.rm = TRUE) * {}  # the median of this file", n(*f))),
                    _ => return Err(format!("step {} has no cutoff", st.id)),
                }
                o.push(format!("{} <- as.numeric(!is.na(x) & x < cutoff)", col(&new_id(0)?)));
            }
            StepKind::FlagStraightline { items, min_answered, .. } => {
                let ids: Vec<String> = items.iter().map(|i| q(i)).collect();
                o.push(format!("m <- do.call(cbind, lapply(c({}), pc_valid))", ids.join(", ")));
                o.push("same <- apply(m, 1, function(r) { r <- r[!is.na(r)]; length(r) > 0 && all(r == r[1]) })".into());
                o.push(format!("{} <- as.numeric(rowSums(!is.na(m)) >= {} & same)", col(&new_id(0)?), min_answered));
            }
            StepKind::FlagAttention { var, correct, missing_fails, .. } => {
                let c = ds.col(var).ok_or_else(|| format!("variable {} is not in the data at step {}", var, st.id))?;
                let numeric = c.var.var_type == VarType::Numeric;
                o.push(format!("x <- {}; answered <- !is.na(x) & !pc_is_decl({}, x)", col(var), q(var)));
                o.push(format!("ok <- {}", match_values("x", numeric, correct)));
                o.push(format!("{} <- as.numeric(ifelse(answered, !ok, {}))", col(&new_id(0)?), if *missing_fails { "TRUE" } else { "FALSE" }));
            }
            StepKind::ExcludeFlagged { flag } => {
                o.push(format!("d <- d[!(pc_valid({}) %in% 1), , drop = FALSE]  # the source keeps every row", q(flag)));
            }
            StepKind::Stack { groups, index_values, .. } => {
                let k = index_values.len();
                let all: Vec<String> = groups.iter().flat_map(|g| g.vars.iter().map(|v| q(v))).collect();
                o.push(format!("pc_k <- {}; pc_r <- rep(seq_len(nrow(d)), each = pc_k)", k));
                o.push("pc_o <- as.vector(t(matrix(seq_len(nrow(d) * pc_k), nrow = nrow(d))))  # row by row, position by position".into());
                o.push(format!("nd <- d[pc_r, setdiff(names(d), c({})), drop = FALSE]", all.join(", ")));
                let iv: Vec<String> = index_values.iter().map(lit).collect();
                o.push(format!("nd[[{}]] <- rep(c({}), times = nrow(d))", q(&new_id(0)?), iv.join(", ")));
                for (gi, g) in groups.iter().enumerate() {
                    let vs: Vec<String> = g.vars.iter().map(|v| q(v)).collect();
                    o.push(format!("nd[[{}]] <- do.call(c, unname(as.list(d[c({})])))[pc_o]", q(&new_id(gi + 1)?), vs.join(", ")));
                    o.push(format!("pc_missing[[{}]] <- pc_missing[[{}]]", q(&new_id(gi + 1)?), q(&g.vars[0])));
                }
                o.push("rownames(nd) <- NULL; d <- nd".into());
            }
            StepKind::Unstack { ids, index, levels, values, carry } => {
                let idq: Vec<String> = ids.iter().map(|v| format!("pc_key({})", col(v))).collect();
                o.push(format!("pc_g <- do.call(paste, c(list({}), sep = \"\\r\"))", idq.join(", ")));
                o.push("pc_first <- !duplicated(pc_g); pc_g <- match(pc_g, pc_g[pc_first])".into());
                o.push(format!("pc_lv <- pc_key({})", col(index)));
                let keep: Vec<String> = ids.iter().chain(carry).map(|v| q(v)).collect();
                o.push(format!("nd <- d[pc_first, c({}), drop = FALSE]", keep.join(", ")));
                let mut k = 0;
                for v in values {
                    for l in levels {
                        let id = new_id(k)?;
                        o.push(format!("x <- {}[rep(NA_integer_, nrow(nd))]; s <- pc_lv %in% {}; x[pc_g[s]] <- {}[s]; nd[[{}]] <- x", col(v), q(&l.display()), col(v), q(&id)));
                        o.push(format!("pc_missing[[{}]] <- pc_missing[[{}]]", q(&id), q(v)));
                        k += 1;
                    }
                }
                o.push("rownames(nd) <- NULL; d <- nd".into());
            }
            StepKind::Merge { file_name, keys, columns, allow_repeats, .. } => {
                o.push(format!("# The file to merge sits beside the source file.{}", if *allow_repeats { " Rows whose key appears more than once in it are repeated." } else { "" }));
                o.push(format!("mf <- pc_read_other(file.path(dirname(src), {}))", q(file_name)));
                let dk: Vec<String> = keys.iter().map(|k| format!("pc_key(pc_valid({}))", q(&k.var))).collect();
                let fk: Vec<String> = keys
                    .iter()
                    .map(|k| {
                        let numeric = ds.col(&k.var).is_some_and(|c| c.var.var_type == VarType::Numeric);
                        format!("pc_file_key(pc_column(mf, {}), {})", q(&k.column), if numeric { "TRUE" } else { "FALSE" })
                    })
                    .collect();
                o.push(format!("pc_dk <- pc_join_keys(list({}))", dk.join(", ")));
                o.push(format!("pc_fk <- pc_join_keys(list({}))", fk.join(", ")));
                o.push("pc_ix <- split(seq_along(pc_fk), factor(pc_fk, levels = unique(pc_fk[!is.na(pc_fk)])))".into());
                o.push("pc_m <- lapply(pc_dk, function(k) if (is.na(k) || is.null(pc_ix[[k]])) NA_integer_ else pc_ix[[k]])".into());
                o.push("pc_pick <- unlist(pc_m); d <- d[rep(seq_along(pc_m), lengths(pc_m)), , drop = FALSE]; rownames(d) <- NULL".into());
                for (k, mc) in columns.iter().enumerate() {
                    let get = format!("pc_column(mf, {})", q(&mc.column));
                    let conv = match mc.var_type {
                        VarType::Numeric => format!("pc_num({})", get),
                        VarType::Text => format!("pc_text({})", get),
                        VarType::Date => format!("pc_date({}, {})", get, q(&r_date_format(mc.date_format.as_deref().unwrap_or("YYYY-MM-DD")))),
                    };
                    o.push(format!("{} <- {}[pc_pick]", col(&new_id(k)?), conv));
                }
                o.push(format!("{} <- as.numeric(is.na(pc_pick))", col(&new_id(columns.len())?)));
            }
            StepKind::SplitMultiple { var, separator, options, .. } => {
                o.push(format!("x <- {}; skip <- is.na(x) | pc_is_decl({}, x)", col(var), q(var)));
                o.push(format!("parts <- lapply(strsplit(pc_str(x), {}, fixed = TRUE), trimws)", q(separator)));
                for (k, opt) in options.iter().enumerate() {
                    o.push(format!("{} <- ifelse(skip, NA, as.numeric(vapply(parts, function(p) {} %in% p, logical(1))))", col(&new_id(k)?), q(opt)));
                }
            }
        }
        // Advance the dataset so later steps see the variables as they are after this one.
        if !matches!(st.status, StepStatus::Skipped { .. }) {
            steps::apply(&st.kind, &st.id, &st.creates, &mut ds).map_err(|e| format!("step {} could not be run: {}", st.id, e))?;
        }
    }
    o.push(String::new());
    o.push("# ---- Write the result -----------------------------------------------------------------------------------".into());
    // The final names of every variable, renames and created variables included.
    let all: Vec<String> = ds.columns.iter().map(|c| format!("{} = {}", q(&c.var.id), q(&c.var.name))).collect();
    o.push(format!("pc_name <- c({})", all.join(", ")));
    o.push("names(d) <- unname(pc_name[names(d)])".into());
    // A binary connection, so a line break inside a text value is written as it is on Windows too.
    o.push("con <- file(file.path(dirname(src), \"clean-from-r.csv\"), open = \"wb\", encoding = \"UTF-8\")".into());
    o.push("write.csv(d, con, row.names = FALSE, na = \"\")".into());
    o.push("close(con)".into());
    let mut s = o.join("\n");
    s.push('\n');
    Ok(s)
}
