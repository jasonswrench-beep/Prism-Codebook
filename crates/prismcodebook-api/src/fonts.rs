//! Fonts installed on this computer that the PDF codebook can embed. Nothing ships with Prism Codebook: the person
//! picks a family they already have, and its own licence bits decide whether it may be embedded.

use prismcodebook_core::pdf::{embed_problem, FontFile, PdfFonts};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The PDF fonts chosen for a project, by family name. Saved in project.json.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FontChoice {
    /// The family for body text and headings.
    pub family: String,
    /// A monospaced family for code (variable names); the body family when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mono: Option<String>,
}

#[derive(Debug, Clone)]
struct Face {
    path: PathBuf,
    index: u32,
    weight: u16,
    italic: bool,
    monospaced: bool,
    problem: Option<String>,
}

/// A family as offered to the person.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Family {
    pub family: String,
    pub monospaced: bool,
    pub has_bold: bool,
    /// Why it cannot be used, when it cannot.
    pub problem: Option<String>,
}

fn font_dirs() -> Vec<PathBuf> {
    let mut d = Vec::new();
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    if let Some(w) = env("WINDIR") {
        d.push(Path::new(&w).join("Fonts"));
    }
    if let Some(l) = env("LOCALAPPDATA") {
        d.push(Path::new(&l).join("Microsoft").join("Windows").join("Fonts"));
    }
    for p in ["/Library/Fonts", "/System/Library/Fonts", "/usr/share/fonts", "/usr/local/share/fonts"] {
        d.push(PathBuf::from(p));
    }
    if let Some(h) = env("HOME") {
        for p in ["Library/Fonts", ".local/share/fonts", ".fonts"] {
            d.push(Path::new(&h).join(p));
        }
    }
    d
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if depth < 4 {
                walk(&p, depth + 1, out);
            }
        } else if matches!(p.extension().and_then(|x| x.to_str()).map(|x| x.to_ascii_lowercase()).as_deref(), Some("ttf" | "otf" | "ttc")) {
            out.push(p);
        }
    }
}

fn name(face: &ttf_parser::Face, ids: &[u16]) -> Option<String> {
    for id in ids {
        let n = face.names().into_iter().filter(|n| n.name_id == *id).find_map(|n| n.to_string());
        if let Some(n) = n.filter(|n| !n.trim().is_empty()) {
            return Some(n.trim().to_string());
        }
    }
    None
}

/// Every face of every font file found, by family.
fn scan() -> BTreeMap<String, Vec<Face>> {
    let mut files = Vec::new();
    for d in font_dirs() {
        walk(&d, 0, &mut files);
    }
    files.sort();
    files.dedup();
    let mut fams: BTreeMap<String, Vec<Face>> = BTreeMap::new();
    for path in files {
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let n = ttf_parser::fonts_in_collection(&bytes).unwrap_or(1);
        for index in 0..n {
            let Ok(face) = ttf_parser::Face::parse(&bytes, index) else { continue };
            let Some(family) = name(&face, &[ttf_parser::name_id::TYPOGRAPHIC_FAMILY, ttf_parser::name_id::FAMILY]) else { continue };
            fams.entry(family).or_default().push(Face {
                path: path.clone(),
                index,
                weight: face.weight().to_number(),
                italic: face.is_italic() || face.is_oblique(),
                monospaced: face.is_monospaced(),
                problem: embed_problem(&bytes, index),
            });
        }
    }
    fams
}

fn pick(faces: &[Face], want: u16, min: u16) -> Option<&Face> {
    faces.iter().filter(|f| !f.italic && f.weight >= min).min_by_key(|f| ((f.weight as i32 - want as i32).abs(), f.path.clone(), f.index))
}

/// The font families installed on this computer, with whether each can be embedded.
pub fn families() -> Vec<Family> {
    scan()
        .into_iter()
        .filter_map(|(family, faces)| {
            let regular = pick(&faces, 400, 0)?;
            let bold = pick(&faces, 700, 600).filter(|b| b.weight > regular.weight);
            Some(Family { family, monospaced: regular.monospaced, has_bold: bold.is_some(), problem: regular.problem.clone().or_else(|| bold.and_then(|b| b.problem.clone())) })
        })
        .collect()
}

fn load(f: &Face) -> Result<FontFile, String> {
    let bytes = std::fs::read(&f.path).map_err(|e| format!("{} could not be read: {}", f.path.display(), e))?;
    Ok(FontFile { bytes: Arc::new(bytes), index: f.index })
}

/// The font files for a choice, or the reason they cannot be used on this computer.
pub fn resolve(choice: &FontChoice) -> Result<PdfFonts, String> {
    let fams = scan();
    let get = |fam: &str| fams.iter().find(|(k, _)| k.eq_ignore_ascii_case(fam.trim())).map(|(_, v)| v.as_slice()).ok_or_else(|| format!("the font {} is not installed on this computer", fam.trim()));
    let faces = get(&choice.family)?;
    let regular = pick(faces, 400, 0).ok_or_else(|| format!("the font {} has no upright style", choice.family))?;
    if let Some(p) = &regular.problem {
        return Err(format!("the font {} cannot be used: {}", choice.family, p));
    }
    let bold = pick(faces, 700, 600).filter(|b| b.weight > regular.weight && b.problem.is_none());
    let mono = match &choice.mono {
        Some(m) if !m.trim().is_empty() => {
            let mf = get(m)?;
            let f = pick(mf, 400, 0).ok_or_else(|| format!("the font {} has no upright style", m))?;
            if let Some(p) = &f.problem {
                return Err(format!("the font {} cannot be used: {}", m, p));
            }
            Some(load(f)?)
        }
        _ => None,
    };
    Ok(PdfFonts { regular: Some(load(regular)?), bold: bold.map(load).transpose()?, mono })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families_found_here_can_be_resolved() {
        let fams = families();
        let Some(f) = fams.iter().find(|f| f.problem.is_none() && f.has_bold) else {
            eprintln!("no usable font installed; skipped");
            return;
        };
        let pf = resolve(&FontChoice { family: f.family.to_uppercase(), mono: None }).unwrap();
        assert!(pf.regular.is_some() && pf.bold.is_some());
        assert!(resolve(&FontChoice { family: "No Such Font 12345".into(), mono: None }).unwrap_err().contains("not installed"));
    }
}
