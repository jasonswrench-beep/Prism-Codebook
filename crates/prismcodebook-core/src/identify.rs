//! Possible identifiers: values and column names that may identify a person, found so a researcher can review them
//! before data are shared. Finding nothing does not mean the data are de-identified, and every finding is a
//! possibility for a person to check, never a verdict.

use crate::model::*;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IdKind {
    Email,
    Phone,
    IpAddress,
    WebAddress,
    StreetAddress,
    Postcode,
    Coordinates,
    PersonName,
    DateOfBirth,
    /// Health, social security, national insurance, passport and similar numbers, found by the column's name.
    IdNumber,
    /// The column's name suggests personal information, whatever its values.
    ColumnName,
}

impl IdKind {
    pub fn word(&self) -> &'static str {
        match self {
            IdKind::Email => "email addresses",
            IdKind::Phone => "phone numbers",
            IdKind::IpAddress => "IP addresses",
            IdKind::WebAddress => "web addresses",
            IdKind::StreetAddress => "street addresses",
            IdKind::Postcode => "postcodes",
            IdKind::Coordinates => "map coordinates",
            IdKind::PersonName => "names of people",
            IdKind::DateOfBirth => "dates of birth",
            IdKind::IdNumber => "identification numbers, such as health or social security numbers",
            IdKind::ColumnName => "a name that suggests personal information",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Example {
    /// Source row number.
    pub row: usize,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub var: String,
    pub name: String,
    pub kind: IdKind,
    /// Rows with at least one match (0 for a finding from the column name alone).
    pub rows: usize,
    pub examples: Vec<Example>,
    pub reason: String,
}

struct Patterns {
    email: Regex,
    web: Regex,
    ipv4: Regex,
    ipv6: Regex,
    phone: Regex,
    street: Regex,
    postcode_uk: Regex,
    postcode_ca: Regex,
    zip: Regex,
    name_intro: Regex,
    name_title: Regex,
    coords: Regex,
}

fn patterns() -> &'static Patterns {
    static P: OnceLock<Patterns> = OnceLock::new();
    P.get_or_init(|| Patterns {
        email: Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}").unwrap(),
        web: Regex::new(r"(?i)\b(?:https?://|www\.)[^\s<>]+").unwrap(),
        ipv4: Regex::new(r"\b(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\b").unwrap(),
        ipv6: Regex::new(r"\b(?:[0-9A-Fa-f]{1,4}:){7}[0-9A-Fa-f]{1,4}\b|\b(?:[0-9A-Fa-f]{1,4}:){1,6}:[0-9A-Fa-f]{1,4}\b").unwrap(),
        phone: Regex::new(r"(?:\+\d{1,3}[\s.-]?)?(?:\(\d{2,5}\)[\s.-]?|\b\d{2,5}[\s.-])\d{3,4}[\s.-]?\d{3,4}\b|\+\d{9,14}\b").unwrap(),
        street: Regex::new(r"\b\d{1,5}\s+(?:[A-Z][A-Za-z]+\s+){1,3}(?:Street|St|Avenue|Ave|Road|Rd|Lane|Ln|Drive|Dr|Boulevard|Blvd|Court|Ct|Way|Place|Pl|Crescent|Terrace|Close)\b\.?").unwrap(),
        postcode_uk: Regex::new(r"\b[A-Z]{1,2}\d[A-Z\d]?\s?\d[ABD-HJLNP-UW-Z]{2}\b").unwrap(),
        postcode_ca: Regex::new(r"\b[ABCEGHJ-NPRSTVXY]\d[ABCEGHJ-NPRSTV-Z]\s?\d[ABCEGHJ-NPRSTV-Z]\d\b").unwrap(),
        zip: Regex::new(r"^\d{5}(?:-\d{4})?$").unwrap(),
        name_intro: Regex::new(r"(?i:\bmy name is|\bi am|\bi'm|\bthis is|\bcall me|\bregards,?|\bthanks,|\bsincerely,?|\bcheers,)\s+([A-Z][a-z]+(?:\s+[A-Z][a-z]+)?)").unwrap(),
        name_title: Regex::new(r"\b(?:Mr|Mrs|Ms|Miss|Mx|Dr|Prof)\.?\s+[A-Z][a-z]+(?:\s+[A-Z][a-z]+)?").unwrap(),
        coords: Regex::new(r"-?\d{1,3}\.\d{3,}\s*,\s*-?\d{1,3}\.\d{3,}").unwrap(),
    })
}

/// Words that follow "I am" or "this is" without being names, so "I am Happy" is not reported.
const NOT_NAMES: &[&str] = &[
    "Happy", "Very", "Not", "So", "Satisfied", "Unsatisfied", "Glad", "Sorry", "Sure", "Unsure", "Ok", "Okay", "Good", "Fine", "Great",
    "Pleased", "Disappointed", "Thankful", "Grateful", "Concerned", "Worried", "Unhappy", "Really", "Just", "Still", "Always", "Never",
    "The", "A", "An", "It", "This", "That", "All", "Overall", "Hope", "Looking", "Thank", "Thanks", "Regards", "Best",
];

/// Column names that suggest personal information, with the kind they suggest.
pub fn name_hint(name: &str) -> Option<(IdKind, &'static str)> {
    let n: String = name.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    let has = |w: &str| n.contains(w);
    let id_number = ["nhsnumber", "nhsno", "socialsecurity", "nationalinsurance", "passport", "medicalrecord", "hospitalnumber", "healthcard", "medicare", "medicaid", "taxid", "driverslicen", "driverlicen", "drivinglicen"];
    if id_number.iter().any(|w| has(w)) || ["nhs", "ssn", "nino", "mrn", "sin"].contains(&n.as_str()) || n.starts_with("ssn") || n.ends_with("ssn") {
        Some((IdKind::IdNumber, "identification numbers"))
    } else if has("email") || has("mail") && has("address") {
        Some((IdKind::Email, "email"))
    } else if has("phone") || has("mobile") || has("cell") && has("number") || n == "tel" || has("telephone") {
        Some((IdKind::Phone, "phone"))
    } else if n == "ip" || has("ipaddress") || has("ipaddr") {
        Some((IdKind::IpAddress, "IP address"))
    } else if has("latitude") || has("longitude") || n == "lat" || n == "lon" || n == "lng" || n == "long" {
        Some((IdKind::Coordinates, "map coordinates"))
    } else if has("zip") || has("postcode") || has("postal") {
        Some((IdKind::Postcode, "postcode"))
    } else if has("street") || has("address") {
        Some((IdKind::StreetAddress, "address"))
    } else if has("birth") || n == "dob" {
        Some((IdKind::DateOfBirth, "date of birth"))
    } else if n == "name" || has("firstname") || has("lastname") || has("surname") || has("fullname") || has("givenname") || has("familyname") || has("recipientname") || has("participantname") {
        Some((IdKind::PersonName, "a person's name"))
    } else {
        None
    }
}

/// Finds possible identifiers in every variable of the dataset.
pub fn find(ds: &Dataset) -> Vec<Finding> {
    let p = patterns();
    let mut out = Vec::new();
    for col in &ds.columns {
        let v = &col.var;
        let mut found: Vec<Finding> = Vec::new();
        let mut add = |kind: IdKind, row: usize, text: &str, reason: &str| {
            let f = match found.iter_mut().find(|f| f.kind == kind) {
                Some(f) => f,
                None => {
                    found.push(Finding { var: v.id.clone(), name: v.name.clone(), kind, rows: 0, examples: Vec::new(), reason: reason.to_string() });
                    found.last_mut().unwrap()
                }
            };
            f.rows += 1;
            if f.examples.len() < 3 {
                f.examples.push(Example { row, text: text.chars().take(80).collect() });
            }
        };
        let hint = name_hint(&v.name).or_else(|| if v.original_name != v.name { name_hint(&v.original_name) } else { None });
        for r in 0..ds.n_rows() {
            let row = ds.rows.get(r).copied().unwrap_or(r + 1);
            match col.data.get(r) {
                CellRef::Text(t) if !t.trim().is_empty() => {
                    let t = t.trim();
                    if let Some(m) = p.email.find(t) {
                        add(IdKind::Email, row, m.as_str(), "values look like email addresses");
                    }
                    if let Some(m) = p.web.find(t) {
                        add(IdKind::WebAddress, row, m.as_str(), "values contain web addresses, which can point to a person's page");
                    }
                    if let Some(m) = p.ipv4.find(t).or_else(|| p.ipv6.find(t)) {
                        add(IdKind::IpAddress, row, m.as_str(), "values look like IP addresses");
                    }
                    if v.role != Role::Identifier {
                        if let Some(m) = p.phone.find(t) {
                            let digits = m.as_str().chars().filter(|c| c.is_ascii_digit()).count();
                            if (9..=15).contains(&digits) && !p.ipv4.is_match(m.as_str()) {
                                add(IdKind::Phone, row, m.as_str(), "values look like phone numbers");
                            }
                        }
                    }
                    if let Some(m) = p.street.find(t) {
                        add(IdKind::StreetAddress, row, m.as_str(), "values look like street addresses");
                    }
                    if let Some(m) = p.postcode_uk.find(t).or_else(|| p.postcode_ca.find(t)) {
                        add(IdKind::Postcode, row, m.as_str(), "values look like postcodes");
                    } else if matches!(hint, Some((IdKind::Postcode, _))) && p.zip.is_match(t) {
                        add(IdKind::Postcode, row, t, "values look like ZIP codes");
                    }
                    if let Some(m) = p.coords.find(t) {
                        add(IdKind::Coordinates, row, m.as_str(), "values look like latitude and longitude");
                    }
                    let intro = p.name_intro.captures_iter(t).find(|c| {
                        let first = c[1].split_whitespace().next().unwrap_or("");
                        !NOT_NAMES.contains(&first)
                    });
                    if let Some(c) = intro {
                        add(IdKind::PersonName, row, c.get(0).unwrap().as_str(), "free text where someone gives a name");
                    } else if let Some(m) = p.name_title.find(t) {
                        add(IdKind::PersonName, row, m.as_str(), "free text that names a person with a title");
                    }
                }
                CellRef::Num(x) if v.role != Role::Identifier && !v.missing.declares_num(x) => {
                    // Long whole numbers in a numeric column can be phone numbers.
                    if x.fract() == 0.0 && x.abs() >= 1e8 && x.abs() < 1e15 && !matches!(hint, Some((IdKind::Coordinates, _))) {
                        add(IdKind::Phone, row, &fmt_num(x), "long whole numbers that could be phone numbers");
                    }
                }
                _ => {}
            }
        }
        // A long-number finding is kept only when most valid values are such numbers, so counts and sums are not reported.
        let valid = (0..ds.n_rows()).filter(|&r| col.kind(r) == CellKind::Valid).count();
        if v.var_type == VarType::Numeric {
            found.retain(|f| f.kind != IdKind::Phone || f.rows * 2 > valid);
        }
        // An identification number written in groups of digits is not a phone number.
        if matches!(hint, Some((IdKind::IdNumber, _))) {
            found.retain(|f| f.kind != IdKind::Phone);
        }
        if let Some((kind, what)) = hint {
            if !found.iter().any(|f| f.kind == kind) && valid > 0 {
                found.push(Finding {
                    var: v.id.clone(),
                    name: v.name.clone(),
                    kind: IdKind::ColumnName,
                    rows: valid,
                    examples: Vec::new(),
                    reason: format!("the column's name suggests it holds {}", what),
                });
            }
        }
        out.extend(found);
    }
    out
}

/// One plain-language line per finding, for the profile and the dictionary.
pub fn describe(f: &Finding) -> String {
    if f.kind == IdKind::ColumnName {
        format!("`{}`: {} ({} row{} with a value).", f.name, f.reason, f.rows, if f.rows == 1 { "" } else { "s" })
    } else {
        format!("`{}`: possible {} in {} row{} ({}).", f.name, f.kind.word(), f.rows, if f.rows == 1 { "" } else { "s" }, f.reason)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ds(cols: &[(&str, &[&str])]) -> Dataset {
        let mut columns = Vec::new();
        for (i, (name, vals)) in cols.iter().enumerate() {
            let mut v = Variable::new(&format!("v{}", i + 1), name, VarType::Text, Origin::Source);
            v.original_name = name.to_string();
            columns.push(Column { var: v, data: ColumnData::Text(vals.iter().map(|s| if s.is_empty() { None } else { Some(s.to_string()) }).collect()), sys_reasons: Default::default() });
        }
        let n = cols[0].1.len();
        Dataset { columns, rows: (1..=n).collect(), ..Default::default() }
    }

    fn kinds(d: &Dataset, var: &str) -> Vec<IdKind> {
        find(d).into_iter().filter(|f| f.name == var).map(|f| f.kind).collect()
    }

    #[test]
    fn finds_contact_details_in_values() {
        let d = ds(&[
            ("contact", &["sam.lee@example.org", "", "call 555-123-4567", "+44 20 7946 0958", "10.0.0.12"]),
            ("comment", &["My name is Jordan Avery and I live at 42 Elm Street", "I am happy with it", "Ask Dr. Patel", "See www.example.org/me", "M5V 2T6 office"]),
        ]);
        let c = kinds(&d, "contact");
        assert!(c.contains(&IdKind::Email));
        assert!(c.contains(&IdKind::Phone));
        assert!(c.contains(&IdKind::IpAddress));
        let m = kinds(&d, "comment");
        assert!(m.contains(&IdKind::PersonName));
        assert!(m.contains(&IdKind::StreetAddress));
        assert!(m.contains(&IdKind::WebAddress));
        assert!(m.contains(&IdKind::Postcode));
        let names = find(&d).into_iter().find(|f| f.name == "comment" && f.kind == IdKind::PersonName).unwrap();
        assert_eq!(names.rows, 2, "\"I am happy\" is not a name; Jordan Avery and Dr. Patel are");
    }

    #[test]
    fn column_names_and_quiet_columns() {
        let d = ds(&[("IPAddress", &["", "x"]), ("q1_text", &["Fine overall", "Too many meetings, not enough time"]), ("RecipientFirstName", &["A", "B"])]);
        let f = find(&d);
        assert!(f.iter().any(|x| x.name == "IPAddress" && x.kind == IdKind::ColumnName));
        assert!(f.iter().any(|x| x.name == "RecipientFirstName" && x.kind == IdKind::ColumnName));
        assert!(!f.iter().any(|x| x.name == "q1_text"), "{:?}", f);
    }

    #[test]
    fn dates_and_ids_are_not_phone_numbers() {
        let d = ds(&[("when", &["2024-03-15", "15.03.2024", "0017", "3.5"])]);
        assert!(find(&d).is_empty(), "{:?}", find(&d));
    }
}
