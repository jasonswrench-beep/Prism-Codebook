//! The formula language for computed variables and flag rules.
//!
//! A formula refers to variables by name as the user types it. Before it is stored in the recipe it is *bound*: each
//! name becomes the variable's stable ID, written `{v12}`, so a recipe survives a later rename. It is shown to the user
//! with the current names again.
//!
//! Missing values: a variable that is system missing or holds a declared missing code reads as *missing*. Arithmetic
//! and comparisons with a missing operand are missing; `and` and `or` follow three-valued logic (`false and missing`
//! is false, `true or missing` is true). `value(x)` reads the stored value even when it is a declared missing code, so
//! a rule can say `value(q1) = 99`.
//!
//! Operators: `+ - * / % ^`, `= == != <> < <= > >=`, `and or not` (also `&& || !`). Text in double or single quotes.
//! Names with spaces or symbols go in backticks. Functions: mean, sum, min, max, nvalid, abs, sqrt, ln, log10, exp,
//! round(x[, digits]), floor, ceil, trunc, if(test, then, else), missing(x), value(x), len(text), contains(text, part),
//! lower(text), upper(text).

use crate::model::{CellRef, Dataset};

#[derive(Debug, Clone, PartialEq)]
pub enum Val {
    Miss,
    Num(f64),
    Text(String),
}

impl Val {
    fn truth(&self) -> Option<bool> {
        match self {
            Val::Miss => None,
            Val::Num(n) => Some(*n != 0.0),
            Val::Text(t) => Some(!t.is_empty()),
        }
    }
    fn from_bool(b: Option<bool>) -> Val {
        match b {
            None => Val::Miss,
            Some(true) => Val::Num(1.0),
            Some(false) => Val::Num(0.0),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Str(String),
    Ident(String),
    /// A name in backticks.
    Quoted(String),
    /// A bound reference `{id}`.
    Id(String),
    Op(&'static str),
    LParen,
    RParen,
    Comma,
}

#[derive(Debug, Clone)]
struct Spanned {
    tok: Tok,
    start: usize,
    end: usize,
}

fn tokenize(src: &str) -> Result<Vec<Spanned>, String> {
    let b: Vec<char> = src.chars().collect();
    // Byte offsets for each char index, so spans slice the original string.
    let mut offs = Vec::with_capacity(b.len() + 1);
    let mut o = 0;
    for c in &b {
        offs.push(o);
        o += c.len_utf8();
    }
    offs.push(o);
    let mut i = 0;
    let mut out = Vec::new();
    while i < b.len() {
        let c = b[i];
        let start = i;
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        let tok = if c.is_ascii_digit() || (c == '.' && i + 1 < b.len() && b[i + 1].is_ascii_digit()) {
            let mut j = i;
            while j < b.len() && (b[j].is_ascii_digit() || b[j] == '.') {
                j += 1;
            }
            if j < b.len() && (b[j] == 'e' || b[j] == 'E') {
                let mut k = j + 1;
                if k < b.len() && (b[k] == '+' || b[k] == '-') {
                    k += 1;
                }
                if k < b.len() && b[k].is_ascii_digit() {
                    j = k;
                    while j < b.len() && b[j].is_ascii_digit() {
                        j += 1;
                    }
                }
            }
            let s: String = b[i..j].iter().collect();
            i = j;
            Tok::Num(s.parse::<f64>().map_err(|_| format!("`{}` is not a number", s))?)
        } else if c == '"' || c == '\'' {
            let q = c;
            let mut j = i + 1;
            let mut s = String::new();
            loop {
                if j >= b.len() {
                    return Err("a piece of text is missing its closing quote".into());
                }
                if b[j] == q {
                    if j + 1 < b.len() && b[j + 1] == q {
                        s.push(q);
                        j += 2;
                        continue;
                    }
                    break;
                }
                s.push(b[j]);
                j += 1;
            }
            i = j + 1;
            Tok::Str(s)
        } else if c == '`' {
            let mut j = i + 1;
            let mut s = String::new();
            while j < b.len() && b[j] != '`' {
                s.push(b[j]);
                j += 1;
            }
            if j >= b.len() {
                return Err("a name in backticks is missing its closing backtick".into());
            }
            i = j + 1;
            Tok::Quoted(s)
        } else if c == '{' {
            let mut j = i + 1;
            let mut s = String::new();
            while j < b.len() && b[j] != '}' {
                s.push(b[j]);
                j += 1;
            }
            if j >= b.len() {
                return Err("a variable reference is missing its closing brace".into());
            }
            i = j + 1;
            Tok::Id(s)
        } else if c.is_alphabetic() || c == '_' || c == '@' || c == '#' || c == '$' {
            let mut j = i;
            while j < b.len() && (b[j].is_alphanumeric() || matches!(b[j], '_' | '.' | '@' | '#' | '$')) {
                j += 1;
            }
            // A trailing dot belongs to no name.
            while j > i + 1 && b[j - 1] == '.' {
                j -= 1;
            }
            let s: String = b[i..j].iter().collect();
            i = j;
            Tok::Ident(s)
        } else {
            let two: String = b[i..(i + 2).min(b.len())].iter().collect();
            let op2 = ["==", "!=", "<>", "<=", ">=", "&&", "||"].iter().find(|o| **o == two);
            if let Some(o) = op2 {
                i += 2;
                Tok::Op(o)
            } else {
                i += 1;
                match c {
                    '(' => Tok::LParen,
                    ')' => Tok::RParen,
                    ',' => Tok::Comma,
                    '+' => Tok::Op("+"),
                    '-' => Tok::Op("-"),
                    '*' => Tok::Op("*"),
                    '/' => Tok::Op("/"),
                    '%' => Tok::Op("%"),
                    '^' => Tok::Op("^"),
                    '=' => Tok::Op("="),
                    '<' => Tok::Op("<"),
                    '>' => Tok::Op(">"),
                    '!' => Tok::Op("!"),
                    _ => return Err(format!("`{}` cannot be used in a formula", c)),
                }
            }
        };
        out.push(Spanned { tok, start: offs[start], end: offs[i] });
    }
    Ok(out)
}

const FUNCS: &[&str] = &[
    "mean", "sum", "min", "max", "nvalid", "abs", "sqrt", "ln", "log10", "exp", "round", "floor", "ceil", "trunc", "if",
    "missing", "value", "len", "contains", "lower", "upper",
];
const WORDS: &[&str] = &["and", "or", "not"];

fn is_plain_name(s: &str) -> bool {
    let mut cs = s.chars();
    match cs.next() {
        Some(c) if c.is_alphabetic() || c == '_' || c == '@' || c == '#' || c == '$' => {}
        _ => return false,
    }
    s.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '@' | '#' | '$'))
        && !s.ends_with('.')
        && !WORDS.contains(&s.to_ascii_lowercase().as_str())
}

/// Replaces each variable name in `src` with its `{id}`. Names are matched exactly first, then without regard to case.
pub fn bind(src: &str, ds: &Dataset) -> Result<String, String> {
    let toks = tokenize(src)?;
    let mut out = String::new();
    let mut last = 0;
    for (k, t) in toks.iter().enumerate() {
        let name = match &t.tok {
            Tok::Ident(s) => {
                let next_is_paren = matches!(toks.get(k + 1).map(|n| &n.tok), Some(Tok::LParen));
                if next_is_paren || WORDS.contains(&s.to_ascii_lowercase().as_str()) {
                    continue;
                }
                s.clone()
            }
            Tok::Quoted(s) => s.clone(),
            Tok::Id(id) => {
                if ds.col(id).is_none() {
                    return Err(format!("the formula refers to variable ID {{{}}}, which is not in the data", id));
                }
                continue;
            }
            _ => continue,
        };
        let col = ds
            .columns
            .iter()
            .find(|c| c.var.name == name)
            .or_else(|| ds.columns.iter().find(|c| c.var.name.eq_ignore_ascii_case(&name)))
            .ok_or_else(|| format!("there is no variable named `{}`", name))?;
        out.push_str(&src[last..t.start]);
        out.push('{');
        out.push_str(&col.var.id);
        out.push('}');
        last = t.end;
    }
    out.push_str(&src[last..]);
    // Parse once to report syntax errors at binding time.
    compile(&out, ds)?;
    Ok(out)
}

/// Shows a bound formula with the variables' current names.
pub fn display(bound: &str, ds: &Dataset) -> String {
    let toks = match tokenize(bound) {
        Ok(t) => t,
        Err(_) => return bound.to_string(),
    };
    let mut out = String::new();
    let mut last = 0;
    for t in &toks {
        if let Tok::Id(id) = &t.tok {
            out.push_str(&bound[last..t.start]);
            match ds.col(id) {
                Some(c) if is_plain_name(&c.var.name) => out.push_str(&c.var.name),
                Some(c) => {
                    out.push('`');
                    out.push_str(&c.var.name);
                    out.push('`');
                }
                None => out.push_str(&format!("{{{}}}", id)),
            }
            last = t.end;
        }
    }
    out.push_str(&bound[last..]);
    out
}

/// A bound formula with each `{id}` replaced by `{f(id)}`; everything else is kept as written.
pub fn remap(bound: &str, f: &dyn Fn(&str) -> String) -> String {
    let toks = match tokenize(bound) {
        Ok(t) => t,
        Err(_) => return bound.to_string(),
    };
    let mut out = String::new();
    let mut last = 0;
    for t in &toks {
        if let Tok::Id(id) = &t.tok {
            out.push_str(&bound[last..t.start]);
            out.push('{');
            out.push_str(&f(id));
            out.push('}');
            last = t.end;
        }
    }
    out.push_str(&bound[last..]);
    out
}

/// The variable IDs a bound formula refers to, in order of first use.
pub fn references(bound: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Ok(toks) = tokenize(bound) {
        for t in toks {
            if let Tok::Id(id) = t.tok {
                if !out.contains(&id) {
                    out.push(id);
                }
            }
        }
    }
    out
}

#[derive(Debug, Clone)]
pub enum Expr {
    Num(f64),
    Str(String),
    Var(usize),
    Neg(Box<Expr>),
    Not(Box<Expr>),
    Bin(&'static str, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}

struct Parser<'a> {
    toks: Vec<Tok>,
    pos: usize,
    ds: &'a Dataset,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }
    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        self.pos += 1;
        t
    }
    /// `and`, `or` and `not` are never functions, so a bracket may follow them: `a and (b or c)`, `not (a)`.
    fn is_word(&self, w: &str) -> bool {
        matches!(self.peek(), Some(Tok::Ident(s)) if s.eq_ignore_ascii_case(w))
    }
    fn is_op(&self, o: &str) -> bool {
        matches!(self.peek(), Some(Tok::Op(x)) if *x == o)
    }
    fn or(&mut self) -> Result<Expr, String> {
        let mut l = self.and()?;
        while self.is_word("or") || self.is_op("||") {
            self.next();
            let r = self.and()?;
            l = Expr::Bin("or", Box::new(l), Box::new(r));
        }
        Ok(l)
    }
    fn and(&mut self) -> Result<Expr, String> {
        let mut l = self.not()?;
        while self.is_word("and") || self.is_op("&&") {
            self.next();
            let r = self.not()?;
            l = Expr::Bin("and", Box::new(l), Box::new(r));
        }
        Ok(l)
    }
    fn not(&mut self) -> Result<Expr, String> {
        if self.is_word("not") || self.is_op("!") {
            self.next();
            return Ok(Expr::Not(Box::new(self.not()?)));
        }
        self.cmp()
    }
    fn cmp(&mut self) -> Result<Expr, String> {
        let l = self.add()?;
        for (o, norm) in [("=", "="), ("==", "="), ("!=", "!="), ("<>", "!="), ("<=", "<="), (">=", ">="), ("<", "<"), (">", ">")] {
            if self.is_op(o) {
                self.next();
                let r = self.add()?;
                return Ok(Expr::Bin(norm, Box::new(l), Box::new(r)));
            }
        }
        Ok(l)
    }
    fn add(&mut self) -> Result<Expr, String> {
        let mut l = self.mul()?;
        loop {
            let o = if self.is_op("+") {
                "+"
            } else if self.is_op("-") {
                "-"
            } else {
                break;
            };
            self.next();
            let r = self.mul()?;
            l = Expr::Bin(o, Box::new(l), Box::new(r));
        }
        Ok(l)
    }
    fn mul(&mut self) -> Result<Expr, String> {
        let mut l = self.unary()?;
        loop {
            let o = if self.is_op("*") {
                "*"
            } else if self.is_op("/") {
                "/"
            } else if self.is_op("%") {
                "%"
            } else {
                break;
            };
            self.next();
            let r = self.unary()?;
            l = Expr::Bin(o, Box::new(l), Box::new(r));
        }
        Ok(l)
    }
    fn unary(&mut self) -> Result<Expr, String> {
        if self.is_op("-") {
            self.next();
            return Ok(Expr::Neg(Box::new(self.unary()?)));
        }
        if self.is_op("+") {
            self.next();
            return self.unary();
        }
        let base = self.primary()?;
        if self.is_op("^") {
            self.next();
            let e = self.unary()?;
            return Ok(Expr::Bin("^", Box::new(base), Box::new(e)));
        }
        Ok(base)
    }
    fn primary(&mut self) -> Result<Expr, String> {
        match self.next() {
            Some(Tok::Num(n)) => Ok(Expr::Num(n)),
            Some(Tok::Str(s)) => Ok(Expr::Str(s)),
            Some(Tok::Id(id)) => {
                let i = self.ds.index_of(&id).ok_or_else(|| format!("variable ID {{{}}} is not in the data", id))?;
                Ok(Expr::Var(i))
            }
            Some(Tok::Quoted(name)) => Err(format!("`{}` must be bound to a variable before use", name)),
            Some(Tok::Ident(name)) => {
                if matches!(self.peek(), Some(Tok::LParen)) {
                    self.next();
                    let f = name.to_ascii_lowercase();
                    if !FUNCS.contains(&f.as_str()) {
                        return Err(format!("`{}` is not a function a formula can use", name));
                    }
                    let mut args = Vec::new();
                    if !matches!(self.peek(), Some(Tok::RParen)) {
                        loop {
                            args.push(self.or()?);
                            match self.next() {
                                Some(Tok::Comma) => continue,
                                Some(Tok::RParen) => break,
                                _ => return Err(format!("`{}(` is missing its closing parenthesis", name)),
                            }
                        }
                    } else {
                        self.next();
                    }
                    check_arity(&f, args.len())?;
                    if f == "value" && !matches!(args[0], Expr::Var(_)) {
                        return Err("value() takes a variable".into());
                    }
                    Ok(Expr::Call(f, args))
                } else {
                    Err(format!("there is no variable named `{}`", name))
                }
            }
            Some(Tok::LParen) => {
                let e = self.or()?;
                match self.next() {
                    Some(Tok::RParen) => Ok(e),
                    _ => Err("a parenthesis is not closed".into()),
                }
            }
            Some(t) => Err(format!("the formula has `{}` where a value was expected", tok_text(&t))),
            None => Err("the formula ends where a value was expected".into()),
        }
    }
}

fn tok_text(t: &Tok) -> String {
    match t {
        Tok::Op(o) => o.to_string(),
        Tok::RParen => ")".into(),
        Tok::LParen => "(".into(),
        Tok::Comma => ",".into(),
        Tok::Num(n) => n.to_string(),
        Tok::Str(s) => format!("\"{}\"", s),
        Tok::Ident(s) | Tok::Quoted(s) => s.clone(),
        Tok::Id(s) => format!("{{{}}}", s),
    }
}

fn check_arity(f: &str, n: usize) -> Result<(), String> {
    let ok = match f {
        "mean" | "sum" | "min" | "max" | "nvalid" => n >= 1,
        "round" => n == 1 || n == 2,
        "if" => n == 3,
        "contains" => n == 2,
        _ => n == 1,
    };
    if ok {
        Ok(())
    } else {
        Err(format!("{}() was given {} argument{}", f, n, if n == 1 { "" } else { "s" }))
    }
}

/// Parses a bound formula against the dataset.
pub fn compile(bound: &str, ds: &Dataset) -> Result<Expr, String> {
    let toks: Vec<Tok> = tokenize(bound)?.into_iter().map(|s| s.tok).collect();
    if toks.is_empty() {
        return Err("the formula is empty".into());
    }
    let mut p = Parser { toks, pos: 0, ds };
    let e = p.or()?;
    if p.pos < p.toks.len() {
        return Err(format!("the formula has `{}` where it should end", tok_text(&p.toks[p.pos])));
    }
    Ok(e)
}

fn read(ds: &Dataset, i: usize, row: usize, raw: bool) -> Val {
    let col = &ds.columns[i];
    match col.data.get(row) {
        CellRef::Sys => Val::Miss,
        CellRef::Num(v) => {
            if !raw && col.var.missing.declares_num(v) {
                Val::Miss
            } else {
                Val::Num(v)
            }
        }
        CellRef::Text(t) => {
            if !raw && col.var.missing.declares_text(t) {
                Val::Miss
            } else {
                Val::Text(t.to_string())
            }
        }
    }
}

fn num(v: &Val) -> Option<f64> {
    match v {
        Val::Num(n) => Some(*n),
        Val::Text(t) => t.trim().parse::<f64>().ok(),
        Val::Miss => None,
    }
}

fn finite(x: f64) -> Val {
    if x.is_finite() {
        Val::Num(x)
    } else {
        Val::Miss
    }
}

/// Evaluates a compiled formula for one row.
pub fn eval(e: &Expr, ds: &Dataset, row: usize) -> Val {
    match e {
        Expr::Num(n) => Val::Num(*n),
        Expr::Str(s) => Val::Text(s.clone()),
        Expr::Var(i) => read(ds, *i, row, false),
        Expr::Neg(x) => match num(&eval(x, ds, row)) {
            Some(n) => Val::Num(-n),
            None => Val::Miss,
        },
        Expr::Not(x) => Val::from_bool(eval(x, ds, row).truth().map(|b| !b)),
        Expr::Bin(op, a, b) => {
            if *op == "and" {
                let l = eval(a, ds, row).truth();
                if l == Some(false) {
                    return Val::Num(0.0);
                }
                let r = eval(b, ds, row).truth();
                return Val::from_bool(match (l, r) {
                    (_, Some(false)) => Some(false),
                    (Some(true), Some(true)) => Some(true),
                    _ => None,
                });
            }
            if *op == "or" {
                let l = eval(a, ds, row).truth();
                if l == Some(true) {
                    return Val::Num(1.0);
                }
                let r = eval(b, ds, row).truth();
                return Val::from_bool(match (l, r) {
                    (_, Some(true)) => Some(true),
                    (Some(false), Some(false)) => Some(false),
                    _ => None,
                });
            }
            let l = eval(a, ds, row);
            let r = eval(b, ds, row);
            if l == Val::Miss || r == Val::Miss {
                return Val::Miss;
            }
            match *op {
                "=" | "!=" | "<" | "<=" | ">" | ">=" => {
                    let ord = match (&l, &r) {
                        (Val::Text(x), Val::Text(y)) => x.cmp(y),
                        _ => match (num(&l), num(&r)) {
                            (Some(x), Some(y)) => match x.partial_cmp(&y) {
                                Some(o) => o,
                                None => return Val::Miss,
                            },
                            _ => {
                                // Text that is not a number compared with a number: only (in)equality is meaningful.
                                return match *op {
                                    "=" => Val::Num(0.0),
                                    "!=" => Val::Num(1.0),
                                    _ => Val::Miss,
                                };
                            }
                        },
                    };
                    use std::cmp::Ordering::*;
                    let b = match *op {
                        "=" => ord == Equal,
                        "!=" => ord != Equal,
                        "<" => ord == Less,
                        "<=" => ord != Greater,
                        ">" => ord == Greater,
                        _ => ord != Less,
                    };
                    Val::from_bool(Some(b))
                }
                _ => {
                    let (x, y) = match (num(&l), num(&r)) {
                        (Some(x), Some(y)) => (x, y),
                        _ => return Val::Miss,
                    };
                    match *op {
                        "+" => finite(x + y),
                        "-" => finite(x - y),
                        "*" => finite(x * y),
                        "/" => {
                            if y == 0.0 {
                                Val::Miss
                            } else {
                                finite(x / y)
                            }
                        }
                        "%" => {
                            if y == 0.0 {
                                Val::Miss
                            } else {
                                finite(x.rem_euclid(y))
                            }
                        }
                        _ => finite(x.powf(y)),
                    }
                }
            }
        }
        Expr::Call(f, args) => call(f, args, ds, row),
    }
}

fn call(f: &str, args: &[Expr], ds: &Dataset, row: usize) -> Val {
    match f {
        "mean" | "sum" | "min" | "max" | "nvalid" => {
            let xs: Vec<f64> = args.iter().filter_map(|a| num(&eval(a, ds, row))).collect();
            if f == "nvalid" {
                return Val::Num(xs.len() as f64);
            }
            if xs.is_empty() {
                return Val::Miss;
            }
            match f {
                "mean" => finite(sum_exact(&xs) / xs.len() as f64),
                "sum" => finite(sum_exact(&xs)),
                "min" => Val::Num(xs.iter().cloned().fold(f64::INFINITY, f64::min)),
                _ => Val::Num(xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max)),
            }
        }
        "if" => match eval(&args[0], ds, row).truth() {
            None => Val::Miss,
            Some(true) => eval(&args[1], ds, row),
            Some(false) => eval(&args[2], ds, row),
        },
        "missing" => Val::Num(if eval(&args[0], ds, row) == Val::Miss { 1.0 } else { 0.0 }),
        "value" => match &args[0] {
            Expr::Var(i) => read(ds, *i, row, true),
            _ => Val::Miss,
        },
        "len" | "lower" | "upper" => match eval(&args[0], ds, row) {
            Val::Miss => Val::Miss,
            v => {
                let s = match v {
                    Val::Text(t) => t,
                    Val::Num(n) => crate::model::fmt_num(n),
                    Val::Miss => unreachable!(),
                };
                match f {
                    "len" => Val::Num(s.chars().count() as f64),
                    "lower" => Val::Text(s.to_lowercase()),
                    _ => Val::Text(s.to_uppercase()),
                }
            }
        },
        "contains" => match (eval(&args[0], ds, row), eval(&args[1], ds, row)) {
            (Val::Text(a), Val::Text(b)) => Val::from_bool(Some(a.to_lowercase().contains(&b.to_lowercase()))),
            (Val::Miss, _) | (_, Val::Miss) => Val::Miss,
            (a, b) => {
                let s = |v: Val| match v {
                    Val::Text(t) => t,
                    Val::Num(n) => crate::model::fmt_num(n),
                    Val::Miss => String::new(),
                };
                Val::from_bool(Some(s(a).contains(&s(b))))
            }
        },
        "round" => {
            let x = match num(&eval(&args[0], ds, row)) {
                Some(x) => x,
                None => return Val::Miss,
            };
            let d = if args.len() == 2 { num(&eval(&args[1], ds, row)).unwrap_or(0.0) } else { 0.0 };
            finite(round_half_away(x, d as i32))
        }
        _ => {
            let x = match num(&eval(&args[0], ds, row)) {
                Some(x) => x,
                None => return Val::Miss,
            };
            finite(match f {
                "abs" => x.abs(),
                "sqrt" => {
                    if x < 0.0 {
                        return Val::Miss;
                    }
                    x.sqrt()
                }
                "ln" => {
                    if x <= 0.0 {
                        return Val::Miss;
                    }
                    x.ln()
                }
                "log10" => {
                    if x <= 0.0 {
                        return Val::Miss;
                    }
                    x.log10()
                }
                "exp" => x.exp(),
                "floor" => x.floor(),
                "ceil" => x.ceil(),
                _ => x.trunc(),
            })
        }
    }
}

/// Rounds half away from zero at `d` decimals, working from the shortest decimal form so 2.675 rounds to 2.68.
pub fn round_half_away(x: f64, d: i32) -> f64 {
    if d < 0 || d > 15 {
        let p = 10f64.powi(d);
        return (x * p).round() / p;
    }
    let s = format!("{}", x.abs());
    let (int, frac) = match s.split_once('.') {
        Some((a, b)) => (a.to_string(), b.to_string()),
        None => (s.clone(), String::new()),
    };
    let d = d as usize;
    if frac.len() <= d {
        return x;
    }
    let keep = format!("{}.{}", int, &frac[..d]);
    let mut v: f64 = keep.parse().unwrap_or(x.abs());
    if frac.as_bytes()[d] >= b'5' {
        let step = 10f64.powi(-(d as i32));
        v = format!("{:.*}", d, v + step).parse().unwrap_or(v + step);
    }
    if x < 0.0 {
        -v
    } else {
        v
    }
}

/// Sums in source order with compensated (Neumaier) summation, so results do not depend on rounding drift.
pub fn sum_exact(xs: &[f64]) -> f64 {
    let mut s = 0.0f64;
    let mut c = 0.0f64;
    for &x in xs {
        let t = s + x;
        if s.abs() >= x.abs() {
            c += (s - t) + x;
        } else {
            c += (x - t) + s;
        }
        s = t;
    }
    s + c
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;
    use std::collections::BTreeMap;

    fn ds() -> Dataset {
        let mut a = Variable::new("v1", "q1", VarType::Numeric, Origin::Source);
        a.missing.codes.push(MissingCode { value: Scalar::Num(99.0), meaning: None });
        let b = Variable::new("v2", "q 2", VarType::Numeric, Origin::Source);
        let c = Variable::new("v3", "name", VarType::Text, Origin::Source);
        Dataset {
            columns: vec![
                Column { var: a, data: ColumnData::Num(vec![1.0, 99.0, f64::NAN]), sys_reasons: BTreeMap::new() },
                Column { var: b, data: ColumnData::Num(vec![2.0, 4.0, 6.0]), sys_reasons: BTreeMap::new() },
                Column {
                    var: c,
                    data: ColumnData::Text(vec![Some("Ann".into()), None, Some("bo".into())]),
                    sys_reasons: BTreeMap::new(),
                },
            ],
            rows: vec![1, 2, 3],
            lookups: Default::default(),
        }
    }

    fn run(src: &str, row: usize) -> Val {
        let d = ds();
        let b = bind(src, &d).unwrap();
        eval(&compile(&b, &d).unwrap(), &d, row)
    }

    #[test]
    fn a_bracket_may_follow_and_or_and_not() {
        // Row 0 has q1 = 1 and `q 2` = 2.
        assert_eq!(run("q1 = 1 and (`q 2` = 5 or `q 2` = 2)", 0), Val::Num(1.0));
        assert_eq!(run("q1 = 1 and(`q 2` = 5 or `q 2` = 6)", 0), Val::Num(0.0));
        assert_eq!(run("q1 = 2 or (`q 2` = 2)", 0), Val::Num(1.0));
        assert_eq!(run("not (q1 = 1)", 0), Val::Num(0.0));
        assert_eq!(run("NOT(q1 = 2) AND (`q 2` < 3)", 0), Val::Num(1.0));
        // Brackets change the result: without them, `and` binds first.
        assert_eq!(run("`q 2` = 2 or q1 = 1 and q1 = 2", 0), Val::Num(1.0));
        assert_eq!(run("(`q 2` = 2 or q1 = 1) and (q1 = 2)", 0), Val::Num(0.0));
        // A missing answer stays undecided inside `not`.
        assert_eq!(run("not (q1 = 1)", 1), Val::Miss);
        assert!(bind("nand(q1)", &ds()).is_err());
    }

    #[test]
    fn binds_names_to_ids_and_back() {
        let d = ds();
        let b = bind("q1 + `q 2` * 2", &d).unwrap();
        assert_eq!(b, "{v1} + {v2} * 2");
        assert_eq!(display(&b, &d), "q1 + `q 2` * 2");
        assert_eq!(references(&b), vec!["v1", "v2"]);
        assert!(bind("nope + 1", &d).is_err());
        assert!(bind("q1 +", &d).is_err());
    }

    #[test]
    fn missing_rules() {
        assert_eq!(run("q1 + `q 2`", 0), Val::Num(3.0));
        assert_eq!(run("q1 + `q 2`", 1), Val::Miss); // 99 declared missing
        assert_eq!(run("value(q1) = 99", 1), Val::Num(1.0));
        assert_eq!(run("mean(q1, `q 2`)", 1), Val::Num(4.0));
        assert_eq!(run("missing(q1)", 2), Val::Num(1.0));
        assert_eq!(run("q1 > 0 or `q 2` > 5", 2), Val::Num(1.0));
        assert_eq!(run("q1 > 0 and `q 2` > 5", 2), Val::Miss);
        assert_eq!(run("q1 > 5 and `q 2` > 5", 0), Val::Num(0.0));
        assert_eq!(run("name = \"Ann\"", 0), Val::Num(1.0));
        assert_eq!(run("upper(name)", 2), Val::Text("BO".into()));
        assert_eq!(run("`q 2` / 0", 0), Val::Miss);
        assert_eq!(run("if(`q 2` > 3, 1, 0)", 1), Val::Num(1.0));
        assert_eq!(run("-2 ^ 2", 0), Val::Num(-4.0));
    }

    #[test]
    fn rounding() {
        assert_eq!(round_half_away(2.675, 2), 2.68);
        assert_eq!(round_half_away(-2.5, 0), -3.0);
        assert_eq!(round_half_away(1.005, 2), 1.01);
        assert_eq!(round_half_away(3.14159, 3), 3.142);
    }
}
