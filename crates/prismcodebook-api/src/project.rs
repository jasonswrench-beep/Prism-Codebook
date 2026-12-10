//! The project folder. Everything about a study lives in one folder the user can open and inspect:
//!
//! ```text
//! <project>/
//!   project.json               name, sources with their hashes, the active source
//!   source/<file>              each source file (one per wave) and each file to merge, stored read-only and never
//!                              changed
//!   recipe.json                the current recipe
//!   recipe-versions/           every recipe version (recipe-v0001.json, ...)
//!   replays/                   one report per replay (Markdown and JSON)
//!   exports/                   outputs written by "Export all"
//! ```

use prismcodebook_core::recipe::Recipe;
use prismcodebook_core::table::SourceFormat;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub const PROJECT_FORMAT: &str = "prism-codebook-project";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceEntry {
    pub id: String,
    /// Path inside the project folder, with forward slashes.
    pub file: String,
    pub original_path: String,
    pub sha256: String,
    pub bytes: u64,
    pub imported: String,
    pub format: SourceFormat,
    /// For a wave: the name shown for it ("Wave 1" when not given).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// For a wave other than the active one: the recipe version that cleans it. The active source follows the current
    /// recipe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recipe_version: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectFile {
    pub format: String,
    pub format_version: u32,
    pub name: String,
    pub created: String,
    pub sources: Vec<SourceEntry>,
    pub active_source: String,
    /// Other files whose columns merge steps bring in (`m1`, `m2`, ...).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merge_files: Vec<MergeFile>,
    /// A font installed on the computer for the PDF codebook; the standard fonts when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdf_font: Option<crate::fonts::FontChoice>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeFile {
    #[serde(flatten)]
    pub entry: SourceEntry,
    /// The worksheet read, for a workbook.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let d = Sha256::digest(bytes);
    let mut s = String::with_capacity(64);
    for b in d.iter() {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

pub fn write_text(path: &Path, text: &str) -> Result<(), String> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| format!("the folder {} could not be made: {}", p.display(), e))?;
    }
    // Write beside and rename, so a failure never leaves half a file.
    let tmp = path.with_extension("tmp-write");
    std::fs::write(&tmp, text).map_err(|e| format!("{} could not be written: {}", path.display(), e))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("{} could not be written: {}", path.display(), e))
}

pub fn write_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| format!("the folder {} could not be made: {}", p.display(), e))?;
    }
    let tmp = path.with_extension("tmp-write");
    std::fs::write(&tmp, bytes).map_err(|e| format!("{} could not be written: {}", path.display(), e))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("{} could not be written: {}", path.display(), e))
}

pub struct Project {
    pub folder: PathBuf,
    pub file: ProjectFile,
    pub recipe: Recipe,
}

impl Project {
    pub fn source(&self) -> &SourceEntry {
        self.file.sources.iter().find(|s| s.id == self.file.active_source).unwrap_or(&self.file.sources[0])
    }

    pub fn source_path(&self, s: &SourceEntry) -> PathBuf {
        self.folder.join(s.file.replace('/', std::path::MAIN_SEPARATOR_STR))
    }

    /// Reads a source, checking that its bytes still match the stored hash.
    pub fn wave_bytes(&self, s: &SourceEntry) -> Result<Vec<u8>, String> {
        let p = self.source_path(s);
        let b = std::fs::read(&p).map_err(|e| format!("the stored source {} could not be read: {}", p.display(), e))?;
        if sha256_hex(&b) != s.sha256 {
            return Err(format!("the stored source {} no longer matches its hash: it was changed outside Prism Codebook. Restore it from the original file ({}) to go on.", s.file, s.original_path));
        }
        Ok(b)
    }

    pub fn has_version(&self, v: u32) -> bool {
        v == self.recipe.version || self.folder.join("recipe-versions").join(format!("recipe-v{:04}.json", v)).exists()
    }

    /// A stored recipe version.
    pub fn recipe_version(&self, v: u32) -> Result<Recipe, String> {
        if v == self.recipe.version {
            return Ok(self.recipe.clone());
        }
        let p = self.folder.join("recipe-versions").join(format!("recipe-v{:04}.json", v));
        let t = std::fs::read_to_string(&p).map_err(|e| format!("recipe version {} could not be read ({}): {}", v, p.display(), e))?;
        Recipe::from_json(&t)
    }

    /// Reads the active source, checking that its bytes still match the stored hash.
    pub fn source_bytes(&self) -> Result<Vec<u8>, String> {
        let s = self.source();
        let p = self.source_path(s);
        let b = std::fs::read(&p).map_err(|e| format!("the stored source {} could not be read: {}", p.display(), e))?;
        let h = sha256_hex(&b);
        if h != s.sha256 {
            return Err(format!("the stored source {} no longer matches its hash: it was changed outside Prism Codebook. Restore it from the original file ({}) to go on.", s.file, s.original_path));
        }
        Ok(b)
    }

    /// Reads a file to merge, checking that its bytes still match the stored hash.
    pub fn merge_file_bytes(&self, m: &MergeFile) -> Result<Vec<u8>, String> {
        let p = self.source_path(&m.entry);
        let b = std::fs::read(&p).map_err(|e| format!("the stored file to merge {} could not be read: {}", p.display(), e))?;
        if sha256_hex(&b) != m.entry.sha256 {
            return Err(format!("the stored file to merge {} no longer matches its hash: it was changed outside Prism Codebook. Restore it from the original file ({}) to go on.", m.entry.file, m.entry.original_path));
        }
        Ok(b)
    }

    pub fn save(&self) -> Result<(), String> {
        let pj = serde_json::to_string_pretty(&self.file).expect("project serializes") + "\n";
        write_text(&self.folder.join("project.json"), &pj)?;
        self.save_recipe()
    }

    pub fn save_recipe(&self) -> Result<(), String> {
        let txt = self.recipe.to_json();
        write_text(&self.folder.join("recipe.json"), &txt)?;
        write_text(&self.folder.join("recipe-versions").join(format!("recipe-v{:04}.json", self.recipe.version)), &txt)
    }

    pub fn open(folder: &Path) -> Result<Project, String> {
        let pj = std::fs::read_to_string(folder.join("project.json")).map_err(|_| format!("{} is not a Prism Codebook project folder (it has no project.json)", folder.display()))?;
        let file: ProjectFile = serde_json::from_str(&pj).map_err(|e| format!("project.json could not be read: {}", e))?;
        if file.format != PROJECT_FORMAT {
            return Err("project.json is not a Prism Codebook project".into());
        }
        if file.sources.is_empty() {
            return Err("the project has no source file".into());
        }
        let rj = std::fs::read_to_string(folder.join("recipe.json")).map_err(|e| format!("recipe.json could not be read: {}", e))?;
        let recipe = Recipe::from_json(&rj)?;
        Ok(Project { folder: folder.to_path_buf(), file, recipe })
    }

    /// Copies a source file into the project, read-only, and returns its entry.
    pub fn store_source(folder: &Path, original: &Path, id: &str, format: SourceFormat, now: &str) -> Result<(SourceEntry, Vec<u8>), String> {
        let bytes = std::fs::read(original).map_err(|e| format!("{} could not be read: {}", original.display(), e))?;
        let fname = original.file_name().and_then(|f| f.to_str()).unwrap_or("source").to_string();
        let dir = folder.join("source");
        std::fs::create_dir_all(&dir).map_err(|e| format!("the source folder could not be made: {}", e))?;
        let mut name = fname.clone();
        let mut i = 2;
        while dir.join(&name).exists() {
            let p = Path::new(&fname);
            let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("source");
            name = match p.extension().and_then(|e| e.to_str()) {
                Some(e) => format!("{}-{}.{}", stem, i, e),
                None => format!("{}-{}", stem, i),
            };
            i += 1;
        }
        let dest = dir.join(&name);
        std::fs::write(&dest, &bytes).map_err(|e| format!("the source could not be stored: {}", e))?;
        let mut perm = std::fs::metadata(&dest).map_err(|e| e.to_string())?.permissions();
        perm.set_readonly(true);
        let _ = std::fs::set_permissions(&dest, perm);
        let entry = SourceEntry {
            id: id.to_string(),
            file: format!("source/{}", name),
            original_path: original.display().to_string(),
            sha256: sha256_hex(&bytes),
            bytes: bytes.len() as u64,
            imported: now.to_string(),
            format,
            label: None,
            recipe_version: None,
        };
        Ok((entry, bytes))
    }
}

/// Current time in UTC as ISO 8601 (`2026-12-07T21:30:00Z`). `PRISMCODEBOOK_NOW` fixes it, for tests.
pub fn now() -> String {
    if let Ok(v) = std::env::var("PRISMCODEBOOK_NOW") {
        if !v.is_empty() {
            return v;
        }
    }
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", y, m, d, rem / 3600, (rem / 60) % 60, rem % 60)
}
