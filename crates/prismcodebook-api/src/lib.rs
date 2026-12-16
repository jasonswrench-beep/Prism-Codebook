//! The command layer. The window calls `Api::call(cmd, args)` with JSON and gets JSON back; the tests and the command
//! line call the same function, so what ships is what was tested. See docs/API.md for each command.
//!
//!   import.preview { path, delimiter?, encoding?, sheet?, headerRow?, headerRows? } -> ImportPreview
//!   project.create { folder, name, path, delimiter?, encoding?, sheet?, headerRow?, headerRows?, columns? } -> State
//!   project.open { folder }                                                 -> State
//!   project.close                                                           -> null
//!   project.state                                                           -> State
//!   data.page { start, count, columns? }                                    -> Page
//!   variable.profile { id }                                                 -> VarProfile
//!   profile.file                                                            -> FileProfile
//!   formula.check { text }                                                  -> { bound, display }
//!   step.preview { step }                                                   -> Preview
//!   step.apply { step, note? }                                              -> { outcome, state }
//!   step.remove { id }                                                      -> State
//!   step.note { id, note }                                                  -> State
//!   export.csv { path }                                                     -> { files }
//!   export.dictionary { path, format: json|csv|html }                       -> { files }
//!   export.report { path, format: md|html }                                 -> { files }
//!   export.spss { path, confirm? }                                          -> { files } or { needsConfirm, losses }
//!   export.stata { path, confirm? }                                         -> { files } or { needsConfirm, losses }
//!   export.xlsx { path, confirm? }                                          -> { files } or { needsConfirm, losses }
//!   export.lossCheck { format: csv-plain|spss|stata|xlsx }                  -> { losses }
//!   export.all                                                              -> { files, warnings }
//!   replay.start { path, recipePath? }                                      -> ReplayState
//!   replay.decide { decisions }                                             -> ReplayState
//!   replay.accept { folder?, name? }                                        -> State
//!   replay.cancel                                                           -> null
//!   recipe.export { path }                                                  -> { files }
//!   scale.read { path, stem? }                                              -> ScaleRead
//!   scale.plan { path, mapping, options? }                                  -> Plan
//!   scale.apply { path, mapping, options? }                                 -> { added, notes, state }
//!   recipe.adoptPlan { path, mapping?, steps? }                             -> { from, plan }
//!   recipe.adopt { path, mapping?, steps? }                                 -> { from, plan, state }
//!   waves.list {}                                                           -> { waves, recipeVersion }
//!   waves.label { id, label }                                               -> the same as waves.list
//!   waves.compare {}                                                        -> waves::Comparison
//!   waves.changes { id }                                                    -> { changes }
//!   waves.update { id }                                                     -> the same as waves.list
//!   waves.combine { path, confirm? }                                        -> { needsConfirm, notes } or { files, rows, notes }
//!   template.write { path }                                                 -> { files }
//!   template.plan { path, sheet? }                                          -> template::Plan
//!   template.apply { path, sheet? }                                         -> { added, notes, state }
//!   share.suggest { k? }                                                    -> { suggestions, disclosure, k }
//!   share.preview { spec, quasi?, k? }                                      -> { record, disclosure }
//!   share.export { spec, name, quasi?, k?, formats?, confirm? }                                 -> { folder, files, linkFile? }
//!   fonts.list                                                              -> [Family]
//!   codebook.setFont { family?, mono? }                                     -> State
//!   merge.addFile { path, sheet? }                                          -> { file, state }
//!   merge.files                                                             -> [MergeFileInfo]
//!   merge.check { step }                                                    -> MergeCheck

pub mod fonts;
pub mod project;
pub mod round_trip;

use prismcodebook_core::export::{self, Provenance};
use prismcodebook_core::formula;
use prismcodebook_core::model::*;
use prismcodebook_core::profile;
use prismcodebook_core::pscale;
use prismcodebook_core::share;
use prismcodebook_core::recipe::{self, cell_text, describe_step, Decisions, Recipe, Run};
use prismcodebook_core::report::{self, ReplayReport};
use prismcodebook_core::revise;
use prismcodebook_core::steps::{describe_missing, StepKind};
use prismcodebook_core::adopt;
use prismcodebook_core::template;
use prismcodebook_core::waves;
use prismcodebook_core::table::{self, ImportSpec, RawTable, SourceFormat, SourceVar};
use prismcodebook_io::{self as io, ReadOptions};
use project::{now, write_bytes, write_text, MergeFile, Project, ProjectFile, SourceEntry, PROJECT_FORMAT};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ApiError {
    pub code: String,
    pub message: String,
}

impl ApiError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        ApiError { code: code.to_string(), message: message.into() }
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ApiError {}

impl From<String> for ApiError {
    fn from(s: String) -> Self {
        ApiError::new("failed", s)
    }
}

type R<T> = Result<T, ApiError>;

struct Loaded {
    project: Project,
    raw: RawTable,
    ds: Dataset,
    run: Run,
    /// Earlier waves' cleaned data by (source, recipe version), kept until the data next change, so the Waves tab
    /// does not read and clean each file again every time it is looked at.
    waves: std::cell::RefCell<std::collections::BTreeMap<(String, u32), std::sync::Arc<(Dataset, Run)>>>,
}

/// A wave's cleaned data: the open project's own for the active wave, or an earlier wave's.
enum WaveData<'a> {
    Active(&'a Dataset, &'a Run),
    Other(std::sync::Arc<(Dataset, Run)>),
}

impl WaveData<'_> {
    fn ds(&self) -> &Dataset {
        match self {
            WaveData::Active(d, _) => d,
            WaveData::Other(x) => &x.0,
        }
    }
    fn run(&self) -> &Run {
        match self {
            WaveData::Active(_, r) => r,
            WaveData::Other(x) => &x.1,
        }
    }
}

struct ReplaySession {
    path: PathBuf,
    format: SourceFormat,
    raw: RawTable,
    recipe: Recipe,
    decisions: Decisions,
    ds: Dataset,
    run: Run,
    updated: Recipe,
    from_project: bool,
}

#[derive(Default)]
pub struct Api {
    loaded: Option<Loaded>,
    replay: Option<ReplaySession>,
}

fn s_arg<'a>(a: &'a Value, k: &str) -> R<&'a str> {
    a.get(k).and_then(|v| v.as_str()).ok_or_else(|| ApiError::new("args", format!("`{}` is required", k)))
}

fn opt_s(a: &Value, k: &str) -> Option<String> {
    a.get(k).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(|s| s.to_string())
}

fn read_opts(a: &Value) -> ReadOptions {
    ReadOptions {
        delimiter: opt_s(a, "delimiter").and_then(|d| if d == "\\t" || d == "tab" { Some('\t') } else { d.chars().next() }),
        encoding: opt_s(a, "encoding"),
        sheet: opt_s(a, "sheet"),
        header_row: a.get("headerRow").and_then(|v| v.as_u64()).map(|v| v as usize),
        header_rows: Some(a.get("headerRows").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or(table::HeaderRows::Detect)),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ColumnChoice {
    name: String,
    var_type: VarType,
    #[serde(default)]
    role: Role,
    #[serde(default)]
    level: Option<Level>,
    #[serde(default)]
    date_format: Option<String>,
}

impl Api {
    pub fn new() -> Self {
        Api::default()
    }

    pub fn call(&mut self, cmd: &str, args: Value) -> R<Value> {
        let a = if args.is_null() { json!({}) } else { args };
        // Accepting a replay replaces the recipe with the one the replay started from, so a change made meanwhile
        // would be lost.
        if CHANGES_RECIPE.contains(&cmd) && self.replay.as_ref().is_some_and(|r| r.from_project) {
            return Err(ApiError::new("replay", "a replay of this recipe is in progress; accept or cancel it on the Replay tab before changing the recipe"));
        }
        match cmd {
            "import.preview" => self.import_preview(&a),
            "project.create" => self.project_create(&a),
            "project.open" => {
                let folder = PathBuf::from(s_arg(&a, "folder")?);
                self.open(&folder)?;
                self.state()
            }
            "project.close" => {
                self.loaded = None;
                self.replay = None;
                Ok(Value::Null)
            }
            "project.state" => self.state(),
            "data.page" => self.page(&a),
            "variable.profile" => {
                let l = self.l()?;
                let id = s_arg(&a, "id")?;
                let c = l.ds.col(id).ok_or_else(|| ApiError::new("args", format!("there is no variable {}", id)))?;
                Ok(serde_json::to_value(profile::profile_var(&l.ds, c)).unwrap())
            }
            "profile.file" => Ok(serde_json::to_value(profile::profile(&self.l()?.ds)).unwrap()),
            "formula.check" => {
                let l = self.l()?;
                let b = formula::bind(s_arg(&a, "text")?, &l.ds).map_err(|e| ApiError::new("formula", e))?;
                Ok(json!({ "bound": b, "display": formula::display(&b, &l.ds) }))
            }
            "step.open" => self.step_open(&a),
            "step.edit" => self.step_edit(&a),
            "step.move" => self.step_move(&a),
            "recipe.undo" => self.restore(recipe::Change::Undo),
            "recipe.redo" => self.restore(recipe::Change::Redo),
            "step.preview" if opt_s(&a, "id").is_some() => self.step_preview_edit(&a),
            "step.preview" => {
                let kind = self.step_from(&a)?;
                let l = self.l()?;
                let p = recipe::preview(&l.ds, &kind, &l.project.recipe.next_step_id());
                Ok(serde_json::to_value(p).unwrap())
            }
            "step.apply" => self.step_apply(&a),
            "step.remove" => {
                let id = s_arg(&a, "id")?.to_string();
                let l = self.loaded.as_mut().ok_or_else(no_project)?;
                let r = revise::remove_step(&l.project.recipe, &l.raw, &id, &now()).map_err(|e| ApiError::new("step", e))?;
                l.project.recipe = r;
                l.project.save_recipe()?;
                self.rerun()?;
                self.state()
            }
            "step.note" => {
                let id = s_arg(&a, "id")?.to_string();
                let note = opt_s(&a, "note");
                let l = self.loaded.as_mut().ok_or_else(no_project)?;
                recipe::set_note(&mut l.project.recipe, &id, note, &now()).map_err(|e| ApiError::new("step", e))?;
                l.project.save_recipe()?;
                self.rerun()?;
                self.state()
            }
            "export.csv" => self.export_csv(Path::new(s_arg(&a, "path")?)),
            "export.dictionary" => self.export_dictionary(Path::new(s_arg(&a, "path")?), opt_s(&a, "format").as_deref().unwrap_or("json")),
            "export.report" => self.export_report(Path::new(s_arg(&a, "path")?), opt_s(&a, "format").as_deref().unwrap_or("html")),
            "export.spss" => self.export_spss(Path::new(s_arg(&a, "path")?), a.get("confirm").and_then(|v| v.as_bool()).unwrap_or(false)),
            "export.stata" => self.export_stata(Path::new(s_arg(&a, "path")?), a.get("confirm").and_then(|v| v.as_bool()).unwrap_or(false)),
            "export.rds" => self.export_rds(Path::new(s_arg(&a, "path")?), a.get("confirm").and_then(|v| v.as_bool()).unwrap_or(false)),
            "export.xlsx" => self.export_xlsx(Path::new(s_arg(&a, "path")?), a.get("confirm").and_then(|v| v.as_bool()).unwrap_or(false)),
            "export.lossCheck" => {
                let l = self.l()?;
                let losses = match s_arg(&a, "format")? {
                    "spss" => io::spss::write(&l.ds, "", ("", "")).losses,
                    "stata" => stata_warnings(&io::stata::write(&l.ds, &l.project.file.name, "")),
                    "xlsx" => io::xlsx::write(&l.ds, &self.provenance()?)?.losses,
                    "csv-plain" => plain_csv_losses(&l.ds),
                    _ => vec![],
                };
                Ok(json!({ "losses": losses }))
            }
            "export.all" => self.export_all(),
            "recipe.export" => {
                let l = self.l()?;
                let p = PathBuf::from(s_arg(&a, "path")?);
                write_text(&p, &l.project.recipe.to_json())?;
                Ok(json!({ "files": [p.display().to_string()] }))
            }
            "export.r" => self.export_r(Path::new(s_arg(&a, "path")?)),
            "export.codebook" => self.export_codebook(Path::new(s_arg(&a, "path")?), opt_s(&a, "format").as_deref().unwrap_or("html")),
            "replay.start" => self.replay_start(&a),
            "replay.decide" => {
                let d: Decisions = serde_json::from_value(a.get("decisions").cloned().unwrap_or(json!({}))).map_err(|e| ApiError::new("args", format!("the decisions could not be read: {}", e)))?;
                let s = self.replay.as_mut().ok_or_else(|| ApiError::new("replay", "no replay is in progress"))?;
                s.decisions = d;
                let (ds, run, updated) = recipe::run(&s.recipe, &s.raw, &s.decisions);
                s.ds = ds;
                s.run = run;
                s.updated = updated;
                self.replay_state()
            }
            "replay.accept" => self.replay_accept(&a),
            "replay.cancel" => {
                self.replay = None;
                Ok(Value::Null)
            }
            "replay.state" => self.replay_state(),
            "scale.read" => self.scale_read(&a),
            "scale.plan" => {
                let (scale, mapping, opts) = self.scale_args(&a)?;
                let plan = pscale::plan(&scale, &self.l()?.ds, &mapping, &opts).map_err(|e| ApiError::new("scale", e))?;
                Ok(serde_json::to_value(plan).unwrap())
            }
            "scale.apply" => self.scale_apply(&a),
            "template.write" => {
                let path = PathBuf::from(s_arg(&a, "path")?);
                write_text(&path, &template::write_csv(&self.l()?.ds))?;
                Ok(json!({ "files": [path.display().to_string()] }))
            }
            "template.plan" => {
                let (t, _) = self.read_template(&a)?;
                Ok(serde_json::to_value(template::plan(&t, &self.l()?.ds)).unwrap())
            }
            "template.apply" => self.template_apply(&a),
            "recipe.adoptPlan" => {
                let (other, from) = read_other_recipe(&a)?;
                let l = self.l()?;
                let (mapping, chosen) = adopt_args(&a);
                let out = adopt::adopt(&other, &l.project.recipe, &l.ds, &mapping, chosen.as_deref(), &|_| String::new(), &now());
                Ok(json!({ "from": from, "plan": out.plan }))
            }
            "recipe.adopt" => self.recipe_adopt(&a),
            "waves.list" => self.waves_list(),
            "waves.label" => {
                let id = s_arg(&a, "id")?.to_string();
                let label = s_arg(&a, "label")?.trim().to_string();
                let l = self.loaded.as_mut().ok_or_else(no_project)?;
                if label.is_empty() {
                    return Err(ApiError::new("args", "a wave needs a name"));
                }
                if l.project.file.sources.iter().any(|s| s.id != id && wave_label(&l.project, s).eq_ignore_ascii_case(&label)) {
                    return Err(ApiError::new("args", format!("another wave is already called \"{}\"", label)));
                }
                let s = l.project.file.sources.iter_mut().find(|s| s.id == id).ok_or_else(|| ApiError::new("args", format!("the project has no wave {}", id)))?;
                s.label = Some(label);
                l.project.save()?;
                self.waves_list()
            }
            "waves.compare" => {
                let data = self.waves_data()?;
                let waves: Vec<waves::Wave> = data.iter().map(|(id, label, ds, _)| waves::Wave { id: id.clone(), label: label.clone(), ds: ds.ds() }).collect();
                Ok(serde_json::to_value(waves::compare(&waves)).unwrap())
            }
            "waves.changes" => {
                let id = s_arg(&a, "id")?;
                let l = self.l()?;
                let src = l.project.file.sources.iter().find(|s| s.id == id).ok_or_else(|| ApiError::new("args", format!("the project has no wave {}", id)))?;
                let changes = match src.recipe_version {
                    Some(v) if src.id != l.project.file.active_source && v != l.project.recipe.version => waves::recipe_changes(&l.project.recipe_version(v)?, &l.project.recipe, &l.ds),
                    _ => Vec::new(),
                };
                Ok(json!({ "changes": changes }))
            }
            "waves.update" => self.waves_update(&a),
            "waves.combine" => self.waves_combine(&a),
            "share.suggest" => {
                let ds = &self.l()?.ds;
                let k = a.get("k").and_then(|v| v.as_u64()).unwrap_or(share::DEFAULT_K as u64) as usize;
                let suggestions = share::suggest(ds);
                let quasi: Vec<String> = suggestions.iter().filter(|s| s.quasi).map(|s| s.var.clone()).collect();
                Ok(json!({ "suggestions": suggestions, "disclosure": share::disclosure(ds, Some(&quasi), k), "k": k }))
            }
            "share.preview" => {
                let (copy, record, _, quasi, k) = self.share_copy(&a)?;
                Ok(json!({ "record": record, "disclosure": share::disclosure(&copy, Some(&quasi), k) }))
            }
            "share.export" => self.share_export(&a),
            "fonts.list" => Ok(serde_json::to_value(fonts::families()).unwrap()),
            "codebook.setFont" => {
                let family = opt_s(&a, "family").filter(|f| !f.trim().is_empty());
                let mono = opt_s(&a, "mono").filter(|f| !f.trim().is_empty());
                let choice = family.map(|family| fonts::FontChoice { family, mono });
                // Refuse a font that cannot be used here, so the choice saved is one that works.
                if let Some(c) = &choice {
                    fonts::resolve(c).map_err(|e| ApiError::new("font", e))?;
                }
                let l = self.loaded.as_mut().ok_or_else(no_project)?;
                l.project.file.pdf_font = choice;
                l.project.save()?;
                self.state()
            }
            "merge.addFile" => self.merge_add_file(&a),
            "merge.files" => {
                let l = self.l()?;
                Ok(json!(l.project.file.merge_files.iter().map(|m| merge_file_info(m, l.raw.lookups.get(&m.entry.id))).collect::<Vec<_>>()))
            }
            "merge.check" => {
                let kind = self.step_from(&a)?;
                let l = self.l()?;
                match &kind {
                    StepKind::Merge { file, file_name, keys, columns, flag_name, .. } => Ok(serde_json::to_value(prismcodebook_core::reshape::merge_check(file, file_name, keys, columns, flag_name, &l.ds).map_err(|e| ApiError::new("step", e))?).unwrap()),
                    _ => Err(ApiError::new("args", "merge.check takes a merge step")),
                }
            }
            _ => Err(ApiError::new("unknown", format!("there is no command `{}`", cmd))),
        }
    }

    fn l(&self) -> R<&Loaded> {
        self.loaded.as_ref().ok_or_else(no_project)
    }

    fn step_from(&self, a: &Value) -> R<StepKind> {
        self.step_for(a, &self.l()?.ds)
    }

    /// The step in the arguments, with the names in its formula bound to the variables of `ds`.
    fn step_for(&self, a: &Value, ds: &Dataset) -> R<StepKind> {
        let mut kind: StepKind = serde_json::from_value(a.get("step").cloned().unwrap_or(Value::Null)).map_err(|e| ApiError::new("args", format!("the step could not be read: {}", e)))?;
        match &mut kind {
            StepKind::Compute { formula: f, .. } | StepKind::Flag { rule: f, .. } => {
                *f = formula::bind(f, ds).map_err(|e| ApiError::new("formula", e))?;
            }
            StepKind::MarkSkipped { rule, .. } if !rule.trim().is_empty() => {
                *rule = formula::bind(rule.trim(), ds).map_err(|e| ApiError::new("formula", e))?;
            }
            _ => {}
        }
        Ok(kind)
    }

    fn open(&mut self, folder: &Path) -> R<()> {
        let project = Project::open(folder)?;
        project.source_bytes()?;
        let src = project.source().clone();
        let read = io::read(&project.source_path(&src), src.format, &ReadOptions::from_spec(&project.recipe.import))?;
        self.open_with(project, read.table)
    }

    /// Opens a project whose source has just been read (a new project reuses the table it was made from).
    fn open_with(&mut self, project: Project, mut raw: RawTable) -> R<()> {
        raw.lookups = std::sync::Arc::new(merge_tables(&project)?);
        let (ds, run, _) = recipe::run(&project.recipe, &raw, &Decisions::default());
        drop_later(self.loaded.replace(Loaded { project, raw, ds, run, waves: Default::default() }));
        self.replay = None;
        Ok(())
    }

    fn rerun(&mut self) -> R<()> {
        let l = self.loaded.as_mut().ok_or_else(no_project)?;
        let (ds, run, _) = recipe::run(&l.project.recipe, &l.raw, &Decisions::default());
        drop_later(std::mem::replace(&mut l.ds, ds));
        l.run = run;
        drop_later(std::mem::take(l.waves.get_mut()));
        Ok(())
    }

    fn read_scale(&self, a: &Value) -> R<(pscale::ScaleFile, String)> {
        let path = PathBuf::from(s_arg(a, "path")?);
        let text = std::fs::read_to_string(&path).map_err(|e| ApiError::new("io", format!("{} could not be read: {}", path.display(), e)))?;
        let scale = pscale::parse(&text).map_err(|e| ApiError::new("scale", e))?;
        let file = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        Ok((scale, file))
    }

    /// The scale, the item-to-variable mapping (`[{ item, var }]`) and the options of a scale command.
    fn scale_args(&self, a: &Value) -> R<(pscale::ScaleFile, Vec<(u32, String)>, pscale::Options)> {
        let (scale, _) = self.read_scale(a)?;
        let mut mapping = Vec::new();
        for m in a.get("mapping").and_then(|m| m.as_array()).cloned().unwrap_or_default() {
            let item = m.get("item").and_then(|x| x.as_u64()).ok_or_else(|| ApiError::new("args", "each mapping entry needs an item number"))?;
            match m.get("var").and_then(|x| x.as_str()) {
                Some(v) if !v.is_empty() => mapping.push((item as u32, v.to_string())),
                _ => {}
            }
        }
        let opts: pscale::Options = match a.get("options") {
            Some(o) if !o.is_null() => serde_json::from_value(o.clone()).map_err(|e| ApiError::new("args", format!("the options could not be read: {}", e)))?,
            _ => pscale::Options::default(),
        };
        Ok((scale, mapping, opts))
    }

    fn scale_read(&self, a: &Value) -> R<Value> {
        let (scale, file) = self.read_scale(a)?;
        let ds = &self.l()?.ds;
        let stems = pscale::stems(&scale, ds);
        let stem = opt_s(a, "stem");
        let matches = pscale::suggest(&scale, ds, stem.as_deref());
        let mapping: Vec<(u32, String)> = matches.iter().filter_map(|m| m.var.clone().map(|v| (m.number, v))).collect();
        let plan = if mapping.is_empty() { None } else { pscale::plan(&scale, ds, &mapping, &pscale::Options::default()).ok() };
        let subscales: Vec<Value> = scale.subscales.iter().map(|s| json!({ "name": s.name, "items": s.items.resolve(scale.items.iter().map(|i| i.number).max().unwrap_or(0)) })).collect();
        Ok(json!({
            "file": file,
            "title": scale.title,
            "shortName": scale.short_name,
            "points": scale.response.points,
            "min": scale.response.lowest(),
            "max": scale.response.highest(),
            "labels": scale.response.labels,
            "subscales": subscales,
            "items": matches,
            "stems": stems,
            "shareAnswered": scale.share_answered(),
            "plan": plan,
        }))
    }

    /// Adds every step of the scale's plan, or none: the steps run on a copy first, and the project changes only when
    /// they all succeed.
    fn scale_apply(&mut self, a: &Value) -> R<Value> {
        let (scale, mapping, opts) = self.scale_args(a)?;
        let (_, file) = self.read_scale(a)?;
        let l = self.loaded.as_mut().ok_or_else(no_project)?;
        let plan = pscale::plan(&scale, &l.ds, &mapping, &opts).map_err(|e| ApiError::new("scale", e))?;
        let mut recipe = l.project.recipe.clone();
        let mut ds = l.ds.clone();
        let note = format!("From the Prism Survey scale \"{}\" ({}).", scale.title, file);
        let mut added = Vec::new();
        let stamp = now();
        for (k, p) in plan.steps.iter().enumerate() {
            let kind = pscale::bind_names(&p.kind, &ds).map_err(|e| ApiError::new("scale", format!("step {} of {} ({}): {}", k + 1, plan.steps.len(), p.text, e)))?;
            let out = recipe::add_step(&mut recipe, &mut ds, kind, Some(note.clone()), &stamp)
                .map_err(|e| ApiError::new("scale", format!("nothing was added, because step {} of {} could not run ({}): {}", k + 1, plan.steps.len(), p.text, e)))?;
            added.push(out.summary);
        }
        // One scale is one change to the recipe: its steps share one new version.
        let base = l.project.recipe.version;
        if recipe.version > base + 1 {
            let first = recipe.steps[l.project.recipe.steps.len()].id.clone();
            let last = recipe.steps.last().map(|s| s.id.clone()).unwrap_or_default();
            recipe.history.retain(|h| h.version <= base);
            recipe.version = base + 1;
            recipe.history.push(recipe::VersionEntry {
                version: base + 1,
                date: stamp.clone(),
                summary: format!("Added steps {} to {} from the Prism Survey scale \"{}\": {}", first, last, scale.title, plan.steps.iter().map(|p| p.text.trim_end_matches('.').to_string()).collect::<Vec<_>>().join("; ")),
                change: None,
            });
        }
        l.project.recipe = recipe;
        l.project.save_recipe()?;
        self.rerun()?;
        Ok(json!({ "added": added, "notes": plan.notes, "state": self.state()? }))
    }

    /// A dictionary template: a table (CSV or Excel, first sheet unless `sheet` is given) or a dictionary exported by
    /// Prism Codebook (`.json`).
    fn read_template(&self, a: &Value) -> R<(template::Template, String)> {
        let path = PathBuf::from(s_arg(a, "path")?);
        let file = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let bad = |e: String| ApiError::new("template", format!("{} could not be used as a template: {}", file, e));
        let t = if ext == "json" {
            let text = std::fs::read_to_string(&path).map_err(|e| ApiError::new("io", format!("{} could not be read: {}", path.display(), e)))?;
            template::from_dictionary(&text).map_err(bad)?
        } else {
            let rows = match io::detect_format(&path)? {
                SourceFormat::Csv => {
                    let bytes = std::fs::read(&path).map_err(|e| ApiError::new("io", format!("{} could not be read: {}", path.display(), e)))?;
                    let (text, _) = io::csv::decode(&bytes, None).map_err(bad)?;
                    io::csv::parse(&text, io::csv::detect_delimiter(&text))
                }
                SourceFormat::Excel => {
                    let rows = |sheet: Option<String>| -> R<Vec<Vec<String>>> {
                        let read = io::read(&path, SourceFormat::Excel, &ReadOptions { sheet, header_row: Some(1), ..Default::default() })?;
                        let t = &read.table;
                        let mut rows = vec![t.columns.iter().map(|c| c.name.clone()).collect::<Vec<_>>()];
                        for r in 0..t.n_rows {
                            rows.push(
                                t.columns
                                    .iter()
                                    .map(|c| match &c.data {
                                        ColumnData::Num(v) => v.get(r).filter(|x| !x.is_nan()).map(|x| fmt_num(*x)).unwrap_or_default(),
                                        ColumnData::Text(v) => v.get(r).cloned().flatten().unwrap_or_default(),
                                    })
                                    .collect(),
                            );
                        }
                        Ok(rows)
                    };
                    let first = rows(opt_s(a, "sheet"))?;
                    // A workbook exported by Prism Codebook opens at its data, and its Variables and Value labels
                    // sheets describe every variable: it is used like the dictionary it was exported with.
                    if opt_s(a, "sheet").is_none() && template::from_rows(&first).is_err() {
                        if let Some(t) = exported_workbook_template(&path) {
                            return Ok((t, file));
                        }
                    }
                    first
                }
                _ => return Err(bad("a template is a CSV or Excel table, or a dictionary (.json) or workbook exported by Prism Codebook".into())),
            };
            template::from_rows(&rows).map_err(bad)?
        };
        Ok((t, file))
    }

    /// One wave's cleaned data: the active source's is the current data; another wave's is its recipe version run on
    /// its file. Also returns the recipe version used and how the run went.
    fn wave_run(&self, src: &SourceEntry, version: Option<u32>) -> R<(WaveData<'_>, u32)> {
        let l = self.l()?;
        let current = l.project.recipe.version;
        if src.id == l.project.file.active_source && version.unwrap_or(current) == current {
            return Ok((WaveData::Active(&l.ds, &l.run), current));
        }
        let v = version.or(src.recipe_version).unwrap_or(current);
        let key = (src.id.clone(), v);
        if let Some(x) = l.waves.borrow().get(&key) {
            return Ok((WaveData::Other(x.clone()), v));
        }
        let recipe = l.project.recipe_version(v)?;
        l.project.wave_bytes(src)?;
        let mut read = io::read(&l.project.source_path(src), src.format, &ReadOptions::from_spec(&recipe.import))?;
        read.table.lookups = l.raw.lookups.clone();
        let (ds, run, _) = recipe::run(&recipe, &read.table, &Decisions::default());
        drop_later(read);
        let x = std::sync::Arc::new((ds, run));
        l.waves.borrow_mut().insert(key, x.clone());
        Ok((WaveData::Other(x), v))
    }

    /// Every wave's cleaned data, in the order the waves were added: (id, label, data, recipe version).
    fn waves_data(&self) -> R<Vec<(String, String, WaveData<'_>, u32)>> {
        let l = self.l()?;
        let mut out = Vec::new();
        for s in &l.project.file.sources {
            let (ds, v) = self.wave_run(s, None)?;
            if let Some(step) = &ds.run().stopped_at {
                return Err(ApiError::new("waves", format!("{} does not run with recipe version {}: it stops at step {}", wave_label(&l.project, s), v, step)));
            }
            out.push((s.id.clone(), wave_label(&l.project, s), ds, v));
        }
        Ok(out)
    }

    fn waves_list(&self) -> R<Value> {
        let l = self.l()?;
        let mut out = Vec::new();
        for s in &l.project.file.sources {
            let active = s.id == l.project.file.active_source;
            let (rows, stopped, v) = match self.wave_run(s, None) {
                Ok((w, v)) => (Some(w.ds().n_rows()), w.run().stopped_at.clone(), Some(v)),
                Err(e) => (None, Some(e.message), None),
            };
            out.push(json!({
                "id": s.id,
                "label": wave_label(&l.project, s),
                "file": s.file.rsplit('/').next().unwrap_or(&s.file),
                "sha256": s.sha256,
                "imported": s.imported,
                "active": active,
                "recipeVersion": v,
                "current": active || v == Some(l.project.recipe.version),
                "rows": rows,
                "stoppedAt": stopped,
            }));
        }
        Ok(json!({ "waves": out, "recipeVersion": l.project.recipe.version }))
    }

    /// Cleans a wave with the current recipe from now on. Refused when the current recipe does not run on it.
    fn waves_update(&mut self, a: &Value) -> R<Value> {
        let id = s_arg(a, "id")?.to_string();
        let (src, current) = {
            let l = self.l()?;
            let s = l.project.file.sources.iter().find(|s| s.id == id).cloned().ok_or_else(|| ApiError::new("args", format!("the project has no wave {}", id)))?;
            (s, l.project.recipe.version)
        };
        let label = wave_label(&self.l()?.project, &src);
        let (w, _) = self.wave_run(&src, Some(current))?;
        let run = w.run().clone();
        drop(w);
        if let Some(step) = run.stopped_at {
            let why = run
                .steps
                .iter()
                .find(|s| s.step == step)
                .map(|s| match &s.result {
                    recipe::StepResult::Stopped { diffs } => diffs.iter().map(|d| format!("{}: expected {}, found {}", d.what, d.expected, d.found)).collect::<Vec<_>>().join("; "),
                    recipe::StepResult::Failed { error } => error.clone(),
                    _ => String::new(),
                })
                .unwrap_or_default();
            return Err(ApiError::new("waves", format!("{} keeps recipe version {}: the current recipe stops at step {} ({})", label, src.recipe_version.unwrap_or(current), step, why)));
        }
        let l = self.loaded.as_mut().ok_or_else(no_project)?;
        if let Some(s) = l.project.file.sources.iter_mut().find(|s| s.id == id) {
            s.recipe_version = Some(current);
        }
        l.project.save()?;
        self.waves_list()
    }

    /// Writes every wave stacked into one canonical CSV with a `wave` variable, and its dictionary beside it. What the
    /// person should know (variables some waves lack, descriptions that differ) is returned first, and the files are
    /// written only with `confirm`.
    fn waves_combine(&mut self, a: &Value) -> R<Value> {
        let path = PathBuf::from(s_arg(a, "path")?);
        let data = self.waves_data()?;
        let waves: Vec<waves::Wave> = data.iter().map(|(id, label, ds, _)| waves::Wave { id: id.clone(), label: label.clone(), ds: ds.ds() }).collect();
        let (all, notes) = waves::combine(&waves);
        if !notes.is_empty() && !a.get("confirm").and_then(|v| v.as_bool()).unwrap_or(false) {
            return Ok(json!({ "needsConfirm": true, "notes": notes }));
        }
        write_text(&path, &export::canonical_csv(&all))?;
        let l = self.l()?;
        let used: Vec<String> = data.iter().map(|(_, label, _, v)| format!("{} (recipe version {})", label, v)).collect();
        let prov = Provenance { source_file: format!("{} combined: {}", l.project.file.name, used.join(", ")), source_sha256: String::new(), source_bytes: 0, imported: now(), recipe_version: l.project.recipe.version };
        let side = sidecar(&path);
        write_text(&side, &export::dictionary_json(&export::dictionary(&all, &prov)))?;
        Ok(json!({ "files": [path.display().to_string(), side.display().to_string()], "rows": all.n_rows(), "notes": notes }))
    }

    /// Adds the steps of another recipe that can run here, as one new recipe version.
    fn recipe_adopt(&mut self, a: &Value) -> R<Value> {
        let (other, from) = read_other_recipe(a)?;
        let (mapping, chosen) = adopt_args(a);
        let l = self.loaded.as_mut().ok_or_else(no_project)?;
        let stamp = now();
        let note = |step: &str| format!("From step {} of {}.", step, from);
        let mut out = adopt::adopt(&other, &l.project.recipe, &l.ds, &mapping, chosen.as_deref(), &note, &stamp);
        if out.plan.added() == 0 {
            return Err(ApiError::new("adopt", "none of the chosen steps can run in this project; the plan says why"));
        }
        let base = l.project.recipe.version;
        let first = out.recipe.steps[l.project.recipe.steps.len()].id.clone();
        let last = out.recipe.steps.last().map(|s| s.id.clone()).unwrap_or_default();
        out.recipe.history.retain(|h| h.version <= base);
        out.recipe.version = base + 1;
        let span = if first == last { format!("step {}", first) } else { format!("steps {} to {}", first, last) };
        out.recipe.history.push(recipe::VersionEntry { version: base + 1, date: stamp, summary: format!("Added {} from {}", span, from), change: None });
        l.project.recipe = out.recipe;
        l.project.save_recipe()?;
        self.rerun()?;
        Ok(json!({ "from": from, "plan": out.plan, "state": self.state()? }))
    }

    /// Adds every step of the template's plan, or none, as one new recipe version.
    fn template_apply(&mut self, a: &Value) -> R<Value> {
        let (t, file) = self.read_template(a)?;
        let l = self.loaded.as_mut().ok_or_else(no_project)?;
        let plan = template::plan(&t, &l.ds);
        if plan.steps.is_empty() {
            return Err(ApiError::new("template", format!("{} changes nothing in the data", file)));
        }
        let mut recipe = l.project.recipe.clone();
        let mut ds = l.ds.clone();
        let note = format!("From the dictionary template {}.", file);
        let stamp = now();
        let mut added = Vec::new();
        for (k, p) in plan.steps.iter().enumerate() {
            let out = recipe::add_step(&mut recipe, &mut ds, p.kind.clone(), Some(note.clone()), &stamp)
                .map_err(|e| ApiError::new("template", format!("nothing was added, because step {} of {} could not run ({}): {}", k + 1, plan.steps.len(), p.text, e)))?;
            added.push(out.summary);
        }
        let base = l.project.recipe.version;
        if recipe.version > base + 1 {
            let first = recipe.steps[l.project.recipe.steps.len()].id.clone();
            let last = recipe.steps.last().map(|s| s.id.clone()).unwrap_or_default();
            recipe.history.retain(|h| h.version <= base);
            recipe.version = base + 1;
            recipe.history.push(recipe::VersionEntry {
                version: base + 1,
                date: stamp.clone(),
                summary: format!("Added steps {} to {} from the dictionary template {}", first, last, file),
                change: None,
            });
        }
        l.project.recipe = recipe;
        l.project.save_recipe()?;
        self.rerun()?;
        Ok(json!({ "added": added, "notes": plan.notes, "state": self.state()? }))
    }

    /// The project's private key for codes that replace identifiers, made the first time it is needed. It stays in
    /// the project's `private` folder and is never part of a shareable copy.
    fn share_key(&self) -> R<Vec<u8>> {
        let l = self.l()?;
        let path = l.project.folder.join("private").join("share-key.txt");
        if let Ok(t) = std::fs::read_to_string(&path) {
            let t = t.trim();
            if t.len() == 64 && t.chars().all(|c| c.is_ascii_hexdigit()) {
                return Ok((0..32).map(|i| u8::from_str_radix(&t[2 * i..2 * i + 2], 16).unwrap()).collect());
            }
            return Err(ApiError::new("share", format!("{} is not a key this version can read; move it aside to make a new one (codes will then differ from earlier copies)", path.display())));
        }
        let key = fresh_key();
        write_text(&path, &key.iter().map(|b| format!("{:02x}", b)).collect::<String>())?;
        Ok(key)
    }

    /// The shareable copy for a request, with its masking record, link list, quasi-identifiers and k.
    fn share_copy(&self, a: &Value) -> R<(Dataset, share::MaskRecord, Vec<share::Link>, Vec<String>, usize)> {
        let spec: share::ShareSpec = serde_json::from_value(a.get("spec").cloned().unwrap_or(json!({}))).map_err(|e| ApiError::new("args", format!("the sharing settings could not be read: {}", e)))?;
        let k = a.get("k").and_then(|v| v.as_u64()).unwrap_or(share::DEFAULT_K as u64) as usize;
        let key = self.share_key()?;
        let ds = &self.l()?.ds;
        let (copy, record, links) = share::apply(ds, &spec, &key).map_err(|e| ApiError::new("share", e))?;
        let quasi: Vec<String> = match a.get("quasi").and_then(|q| q.as_array()) {
            Some(q) => q.iter().filter_map(|x| x.as_str().map(String::from)).filter(|id| copy.col(id).is_some()).collect(),
            None => copy.columns.iter().filter(|c| share::quasi_reason(&copy, c).is_some()).map(|c| c.var.id.clone()).collect(),
        };
        Ok((copy, record, links, quasi, k))
    }

    fn share_export(&self, a: &Value) -> R<Value> {
        let raw_name = opt_s(a, "name").unwrap_or_else(|| "shareable".into());
        let name: String = raw_name.trim().chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
        if name.is_empty() {
            return Err(ApiError::new("args", "the copy needs a name"));
        }
        let (copy, record, links, quasi, k) = self.share_copy(a)?;
        let l = self.l()?;
        let folder = l.project.folder.join("shares").join(&name);
        if folder.exists() {
            return Err(ApiError::new("share", format!("a shareable copy named {} already exists; choose another name", name)));
        }
        let stamp = now();
        // The data in the other formats asked for, with what each cannot hold; nothing is written until the person
        // has seen those losses and confirmed.
        let formats: Vec<String> = a.get("formats").and_then(|f| f.as_array()).map(|f| f.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        let mut extra: Vec<(&str, Vec<u8>)> = Vec::new();
        let mut losses = serde_json::Map::new();
        for f in &formats {
            let (file, bytes, warn) = match f.as_str() {
                "spss" => {
                    let created = spss_stamp(&stamp);
                    let out = io::spss::write(&copy, &l.project.file.name, (&created.0, &created.1));
                    let mut w = out.losses.clone();
                    w.extend(out.renamed.iter().map(|(a, b)| format!("`{}` will be named `{}` to meet SPSS naming rules.", a, b)));
                    ("data.sav", out.bytes, w)
                }
                "stata" => {
                    let out = io::stata::write(&copy, &l.project.file.name, &stata_stamp(&stamp));
                    let w = stata_warnings(&out);
                    ("data.dta", out.bytes, w)
                }
                "xlsx" | "excel" => {
                    let out = io::xlsx::write(&copy, &self.provenance()?)?;
                    ("data.xlsx", out.bytes, out.losses)
                }
                "rds" | "r" => {
                    let out = io::rds::write(&copy);
                    ("data.rds", out.bytes, out.losses)
                }
                other => return Err(ApiError::new("args", format!("`{}` is not a format for a shareable copy (spss, xlsx, stata, rds)", other))),
            };
            if !warn.is_empty() {
                losses.insert(f.clone(), json!(warn));
            }
            extra.push((file, bytes));
        }
        if !losses.is_empty() && !a.get("confirm").and_then(|v| v.as_bool()).unwrap_or(false) {
            return Ok(json!({ "needsConfirm": true, "losses": losses }));
        }
        let prov = self.provenance()?;
        let src = share::ShareSource { project: l.project.file.name.clone(), source_file: prov.source_file.clone(), source_sha256: prov.source_sha256.clone(), recipe_version: prov.recipe_version, created: stamp.clone() };
        let mut files = Vec::new();
        for (file, bytes) in &extra {
            let p = folder.join(file);
            write_bytes(&p, bytes)?;
            files.push(p.display().to_string());
        }
        let mut put = |file: &str, text: &str| -> R<()> {
            let p = folder.join(file);
            write_text(&p, text)?;
            files.push(p.display().to_string());
            Ok(())
        };
        put("data.csv", &export::canonical_csv(&copy))?;
        put("data.dictionary.json", &export::dictionary_json(&export::dictionary(&copy, &prov)))?;
        put("masking-record.md", &share::record_md(&record, &src))?;
        put("masking-record.html", &share::record_html(&record, &src))?;
        let d = share::disclosure(&copy, Some(&quasi), k);
        let title = format!("Disclosure review of the shareable copy {}", name);
        put("disclosure-report.md", &share::disclosure_md(&d, &title))?;
        put("disclosure-report.html", &share::disclosure_html(&d, &title))?;
        put("share-settings.json", &serde_json::to_string_pretty(&json!({ "spec": a.get("spec"), "quasi": quasi, "k": k, "formats": formats, "losses": losses, "created": stamp, "recipeVersion": prov.recipe_version })).unwrap())?;
        let link_file = if links.is_empty() {
            None
        } else {
            let p = l.project.folder.join("private").join(format!("links-{}.csv", name));
            let mut t = String::from("variable,value,code\n");
            for x in &links {
                t.push_str(&format!("{},{},{}\n", csv_cell(&x.var), csv_cell(&x.value), csv_cell(&x.code)));
            }
            write_text(&p, &t)?;
            Some(p.display().to_string())
        };
        Ok(json!({ "folder": folder.display().to_string(), "files": files, "linkFile": link_file, "losses": losses }))
    }

    fn import_preview(&self, a: &Value) -> R<Value> {
        let path = PathBuf::from(s_arg(a, "path")?);
        let format = io::detect_format(&path)?;
        let opts = read_opts(a);
        let read = io::read(&path, format, &opts)?;
        let guesses = table::guess_columns(&read.table);
        let n = read.table.n_rows.min(20);
        let sample: Vec<Vec<String>> = (0..n).map(|r| read.table.columns.iter().map(|c| cell_text(c.data.get(r))).collect()).collect();
        let cols: Vec<Value> = guesses
            .iter()
            .zip(read.table.columns.iter())
            .map(|(g, c)| {
                let mut v = serde_json::to_value(g).unwrap();
                v["label"] = json!(c.label);
                v["valueLabels"] = json!(c.value_labels.len());
                v["missing"] = json!(describe_missing(&c.missing));
                v
            })
            .collect();
        let out = json!({
            "path": path.display().to_string(),
            "format": format,
            "delimiter": read.delimiter.map(|d| d.to_string()),
            "encoding": read.encoding,
            "sheet": read.sheet,
            "sheets": read.sheets,
            "multiHeader": read.multi_header,
            "headerRows": opts.header_rows,
            "rows": read.table.n_rows,
            "notes": read.table.notes,
            "columns": cols,
            "sample": sample,
        });
        // A large table takes seconds to free, so the answer does not wait for it.
        drop_later(read);
        Ok(out)
    }

    fn project_create(&mut self, a: &Value) -> R<Value> {
        let folder = PathBuf::from(s_arg(a, "folder")?);
        let name = opt_s(a, "name").unwrap_or_else(|| folder.file_name().and_then(|f| f.to_str()).unwrap_or("Codebook project").to_string());
        let path = PathBuf::from(s_arg(a, "path")?);
        if folder.join("project.json").exists() {
            return Err(ApiError::new("exists", format!("{} already holds a project; open it instead", folder.display())));
        }
        if folder.exists() && std::fs::read_dir(&folder).map(|mut d| d.next().is_some()).unwrap_or(false) {
            return Err(ApiError::new("exists", format!("{} is not empty; choose a new or empty folder for the project", folder.display())));
        }
        let format = io::detect_format(&path)?;
        let opts = read_opts(a);
        let read = io::read(&path, format, &opts)?;
        let guesses = table::guess_columns(&read.table);
        let mut spec = table::spec_from_guesses(format, &guesses);
        spec.delimiter = read.delimiter;
        spec.encoding = read.encoding.clone();
        spec.sheet = read.sheet.clone();
        spec.header_row = opts.header_row.unwrap_or(1);
        if matches!(format, SourceFormat::Csv) {
            spec.header_rows = opts.header_rows;
        }
        if let Some(cs) = a.get("columns") {
            let choices: Vec<ColumnChoice> = serde_json::from_value(cs.clone()).map_err(|e| ApiError::new("args", format!("the column choices could not be read: {}", e)))?;
            apply_choices(&mut spec, &choices)?;
        }
        let ts = now();
        std::fs::create_dir_all(&folder).map_err(|e| ApiError::new("io", format!("the folder could not be made: {}", e)))?;
        let (entry, _) = Project::store_source(&folder, &path, "src1", format, &ts)?;
        let mut recipe = Recipe::new(spec, &ts);
        recipe.read_with(&read.table);
        let project = Project {
            folder: folder.clone(),
            file: ProjectFile { format: PROJECT_FORMAT.into(), format_version: 1, name, created: ts.clone(), sources: vec![entry], active_source: "src1".into(), merge_files: vec![], pdf_font: None },
            recipe,
        };
        project.save()?;
        self.open_with(project, read.table)?;
        self.state()
    }

    fn step_apply(&mut self, a: &Value) -> R<Value> {
        let kind = self.step_from(a)?;
        let note = opt_s(a, "note");
        let l = self.loaded.as_mut().ok_or_else(no_project)?;
        let outcome = recipe::add_step(&mut l.project.recipe, &mut l.ds, kind, note, &now()).map_err(|e| ApiError::new("step", e))?;
        l.project.save_recipe()?;
        self.rerun()?;
        Ok(json!({ "outcome": outcome, "state": self.state()? }))
    }

    /// A step as it can be edited: its settings with names in its formula, and the variables as they are just before
    /// it runs.
    fn step_open(&self, a: &Value) -> R<Value> {
        let id = s_arg(a, "id")?;
        let l = self.l()?;
        let before = revise::before(&l.project.recipe, &l.raw, id).map_err(|e| ApiError::new("step", e))?;
        let st = l.project.recipe.steps.iter().find(|s| s.id == id).ok_or_else(|| ApiError::new("step", format!("there is no step {}", id)))?;
        let mut kind = st.kind.clone();
        if let StepKind::Compute { formula: f, .. } | StepKind::Flag { rule: f, .. } | StepKind::MarkSkipped { rule: f, .. } = &mut kind {
            *f = formula::display(f, &before);
        }
        Ok(json!({ "id": st.id, "title": st.kind.type_name(), "step": kind, "note": st.note, "status": st.status, "variables": variables_json(&before), "rows": before.n_rows() }))
    }

    fn revise_edit(&self, a: &Value) -> R<(Dataset, StepKind, Result<revise::Revised, String>)> {
        let id = s_arg(a, "id")?;
        let l = self.l()?;
        let before = revise::before(&l.project.recipe, &l.raw, id).map_err(|e| ApiError::new("step", e))?;
        let kind = self.step_for(a, &before)?;
        let r = revise::edit_step(&l.project.recipe, &l.raw, id, kind.clone(), opt_s(a, "note"), &now());
        Ok((before, kind, r))
    }

    /// What an edited step would do where it stands, and how the final data would change once the later steps have
    /// run again.
    fn step_preview_edit(&self, a: &Value) -> R<Value> {
        let (before, kind, r) = self.revise_edit(a)?;
        let mut p = recipe::preview(&before, &kind, s_arg(a, "id")?);
        let mut effect = None;
        match r {
            Ok(r) => effect = Some(revise::effect(&self.l()?.ds, &r.ds)),
            Err(e) if p.ok => {
                p.ok = false;
                p.error = Some(e);
            }
            Err(_) => {}
        }
        let mut v = serde_json::to_value(p).unwrap();
        v["effect"] = json!(effect);
        Ok(v)
    }

    fn step_edit(&mut self, a: &Value) -> R<Value> {
        let (_, _, r) = self.revise_edit(a)?;
        let r = r.map_err(|e| ApiError::new("step", e))?;
        let effect = revise::effect(&self.l()?.ds, &r.ds);
        self.keep(r)?;
        Ok(json!({ "effect": effect, "state": self.state()? }))
    }

    /// Moves a step. When the final data would change, says how and changes nothing until called with `confirm`.
    fn step_move(&mut self, a: &Value) -> R<Value> {
        let to = a.get("to").and_then(|v| v.as_u64()).ok_or_else(|| ApiError::new("args", "`to` is required"))? as usize;
        let l = self.l()?;
        let r = revise::move_step(&l.project.recipe, &l.raw, s_arg(a, "id")?, to, &now()).map_err(|e| ApiError::new("step", e))?;
        let effect = revise::effect(&l.ds, &r.ds);
        if !effect.is_empty() && !a.get("confirm").and_then(|v| v.as_bool()).unwrap_or(false) {
            return Ok(json!({ "needsConfirm": true, "effect": effect }));
        }
        self.keep(r)?;
        Ok(json!({ "effect": effect, "state": self.state()? }))
    }

    /// The change that can be undone or redone, when the version it brings back is stored in this project (a project
    /// started from another recipe has only its own versions).
    fn target(&self, change: recipe::Change) -> Option<revise::Target> {
        let p = &self.loaded.as_ref()?.project;
        let t = match change {
            recipe::Change::Undo => revise::undo_target(&p.recipe),
            recipe::Change::Redo => revise::redo_target(&p.recipe),
        }?;
        p.has_version(t.restore).then_some(t)
    }

    fn restore(&mut self, change: recipe::Change) -> R<Value> {
        let l = self.l()?;
        let t = self.target(change).ok_or_else(|| ApiError::new("undo", if change == recipe::Change::Undo { "there is nothing to undo" } else { "there is nothing to redo" }))?;
        let stored = l.project.recipe_version(t.restore)?;
        let r = revise::restore(&l.project.recipe, &l.raw, &stored, &t, change, &now()).map_err(|e| ApiError::new("undo", e))?;
        let summary = r.recipe.history.last().map(|h| h.summary.clone()).unwrap_or_default();
        self.keep(r)?;
        Ok(json!({ "summary": summary, "state": self.state()? }))
    }

    /// Saves a changed recipe and takes over the data it gave.
    fn keep(&mut self, r: revise::Revised) -> R<()> {
        let l = self.loaded.as_mut().ok_or_else(no_project)?;
        let old = std::mem::replace(&mut l.project.recipe, r.recipe);
        if let Err(e) = l.project.save_recipe() {
            l.project.recipe = old;
            return Err(e.into());
        }
        drop_later(std::mem::replace(&mut l.ds, r.ds));
        l.run = r.run;
        drop_later(std::mem::take(l.waves.get_mut()));
        Ok(())
    }

    fn provenance(&self) -> R<Provenance> {
        let l = self.l()?;
        let s = l.project.source();
        Ok(Provenance { source_file: s.file.trim_start_matches("source/").to_string(), source_sha256: s.sha256.clone(), source_bytes: s.bytes, imported: s.imported.clone(), recipe_version: l.project.recipe.version })
    }

    pub fn state(&self) -> R<Value> {
        let l = match &self.loaded {
            None => return Ok(json!({ "open": false })),
            Some(l) => l,
        };
        let p = &l.project;
        let change = |c| self.target(c).and_then(|t| p.recipe.history.iter().find(|h| h.version == t.change)).map(|h| h.summary.clone());
        let steps: Vec<Value> = p
            .recipe
            .steps
            .iter()
            .map(|s| {
                let log = l.run.steps.iter().find(|x| x.step == s.id);
                json!({
                    "id": s.id,
                    "title": s.kind.type_name(),
                    "description": describe_step(&s.kind, &l.ds),
                    "note": s.note,
                    "applied": s.applied,
                    "status": s.status,
                    "result": log.map(|x| serde_json::to_value(&x.result).unwrap()),
                    "step": serde_json::to_value(&s.kind).unwrap(),
                })
            })
            .collect();
        Ok(json!({
            "open": true,
            "name": p.file.name,
            "pdfFont": p.file.pdf_font,
            "folder": p.folder.display().to_string(),
            "source": p.source(),
            "sources": p.file.sources,
            "rows": l.ds.n_rows(),
            "sourceRows": l.raw.n_rows,
            "recipe": { "version": p.recipe.version, "created": p.recipe.created, "steps": steps, "history": p.recipe.history, "nextStep": p.recipe.next_step_id(), "import": p.recipe.import, "undo": change(recipe::Change::Undo), "redo": change(recipe::Change::Redo) },
            "variables": variables_json(&l.ds),
            "run": l.run,
            "replay": self.replay.is_some(),
        }))
    }

    fn page(&self, a: &Value) -> R<Value> {
        let l = self.l()?;
        let start = a.get("start").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        let count = a.get("count").and_then(|v| v.as_u64()).unwrap_or(100).min(2000) as usize;
        let ids: Option<Vec<String>> = a.get("columns").and_then(|v| serde_json::from_value(v.clone()).ok());
        let cols: Vec<&Column> = match &ids {
            Some(ids) => ids.iter().filter_map(|id| l.ds.col(id)).collect(),
            None => l.ds.columns.iter().collect(),
        };
        let end = (start + count).min(l.ds.n_rows());
        let mut rows = Vec::with_capacity(end.saturating_sub(start));
        for r in start..end {
            let cells: Vec<Value> = cols
                .iter()
                .map(|c| {
                    let k = c.kind(r);
                    let t = cell_text(c.data.get(r));
                    match k {
                        CellKind::Valid => json!(t),
                        CellKind::DeclaredMissing => json!({ "v": t, "k": "d" }),
                        CellKind::SystemMissing => match c.sys_reasons.get(&r) {
                            Some(reason) => json!({ "v": "", "k": "s", "r": reason }),
                            None => Value::Null,
                        },
                    }
                })
                .collect();
            rows.push(json!({ "row": l.ds.rows[r], "cells": cells }));
        }
        Ok(json!({ "start": start, "total": l.ds.n_rows(), "columns": cols.iter().map(|c| c.var.id.clone()).collect::<Vec<_>>(), "rows": rows }))
    }

    fn export_csv(&self, path: &Path) -> R<Value> {
        let l = self.l()?;
        write_text(path, &export::canonical_csv(&l.ds))?;
        let side = sidecar(path);
        let d = export::dictionary(&l.ds, &self.provenance()?);
        write_text(&side, &export::dictionary_json(&d))?;
        Ok(json!({ "files": [path.display().to_string(), side.display().to_string()] }))
    }

    fn export_dictionary(&self, path: &Path, fmt: &str) -> R<Value> {
        let l = self.l()?;
        let d = export::dictionary(&l.ds, &self.provenance()?);
        let text = match fmt {
            "json" => export::dictionary_json(&d),
            "csv" => export::dictionary_table_csv(&d),
            "html" => export::dictionary_html(&d, &format!("{}: dictionary", l.project.file.name)),
            other => return Err(ApiError::new("args", format!("`{}` is not a dictionary format (json, csv, html)", other))),
        };
        write_text(path, &text)?;
        Ok(json!({ "files": [path.display().to_string()] }))
    }

    fn report_md(&self) -> R<String> {
        let l = self.l()?;
        Ok(report::cleaning_report_md(&l.project.recipe, &l.run, &l.ds, &self.provenance()?, &format!("{}: cleaning report", l.project.file.name)))
    }

    fn export_report(&self, path: &Path, fmt: &str) -> R<Value> {
        let l = self.l()?;
        let md = self.report_md()?;
        let text = match fmt {
            "md" | "markdown" => md,
            "html" => report::md_to_html(&md, &format!("{}: cleaning report", l.project.file.name)),
            other => return Err(ApiError::new("args", format!("`{}` is not a report format (md, html)", other))),
        };
        write_text(path, &text)?;
        Ok(json!({ "files": [path.display().to_string()] }))
    }

    fn export_spss(&self, path: &Path, confirm: bool) -> R<Value> {
        let l = self.l()?;
        let ts = now();
        let created = spss_stamp(&ts);
        let out = io::spss::write(&l.ds, &l.project.file.name, (&created.0, &created.1));
        let mut warn = out.losses.clone();
        for (a, b) in &out.renamed {
            warn.push(format!("`{}` will be named `{}` to meet SPSS naming rules.", a, b));
        }
        if !warn.is_empty() && !confirm {
            return Ok(json!({ "needsConfirm": true, "losses": warn }));
        }
        write_bytes(path, &out.bytes)?;
        let side = sidecar(path);
        write_text(&side, &export::dictionary_json(&export::dictionary(&l.ds, &self.provenance()?)))?;
        Ok(json!({ "files": [path.display().to_string(), side.display().to_string()], "losses": warn }))
    }

    fn export_stata(&self, path: &Path, confirm: bool) -> R<Value> {
        let l = self.l()?;
        let out = io::stata::write(&l.ds, &l.project.file.name, &stata_stamp(&now()));
        let warn = stata_warnings(&out);
        if !warn.is_empty() && !confirm {
            return Ok(json!({ "needsConfirm": true, "losses": warn }));
        }
        write_bytes(path, &out.bytes)?;
        let side = sidecar(path);
        write_text(&side, &export::dictionary_json(&export::dictionary(&l.ds, &self.provenance()?)))?;
        Ok(json!({ "files": [path.display().to_string(), side.display().to_string()], "losses": warn }))
    }

    fn export_xlsx(&self, path: &Path, confirm: bool) -> R<Value> {
        let out = io::xlsx::write(&self.l()?.ds, &self.provenance()?)?;
        if !out.losses.is_empty() && !confirm {
            return Ok(json!({ "needsConfirm": true, "losses": out.losses }));
        }
        write_bytes(path, &out.bytes)?;
        Ok(json!({ "files": [path.display().to_string()], "losses": out.losses }))
    }

    /// The clean dataset as an R data file (`.rds`), with labels and declared codes as R's haven package expects them.
    fn export_rds(&self, path: &Path, confirm: bool) -> R<Value> {
        let out = io::rds::write(&self.l()?.ds);
        if !out.losses.is_empty() && !confirm {
            return Ok(json!({ "needsConfirm": true, "losses": out.losses }));
        }
        write_bytes(path, &out.bytes)?;
        let side = sidecar(path);
        write_text(&side, &export::dictionary_json(&export::dictionary(&self.l()?.ds, &self.provenance()?)))?;
        Ok(json!({ "files": [path.display().to_string(), side.display().to_string()], "losses": out.losses }))
    }

    /// The recipe as an R script that reads the project's source file from the folder the script is saved in.
    fn export_r(&self, path: &Path) -> R<Value> {
        let l = self.l()?;
        let src = l.project.source();
        let file_name = src.file.rsplit('/').next().unwrap_or(&src.file).to_string();
        let script = prismcodebook_core::rcode::r_script(&l.project.recipe, &l.raw, &file_name, &now()).map_err(|e| ApiError::new("export", e))?;
        write_text(path, &script)?;
        Ok(json!({ "files": [path.display().to_string()] }))
    }

    /// The codebook: one entry per variable with response options, missing codes, scoring and statistics.
    fn export_codebook(&self, path: &Path, fmt: &str) -> R<Value> {
        let l = self.l()?;
        let cb = prismcodebook_core::codebook::build(&l.ds, &self.provenance()?, &format!("{}: codebook", l.project.file.name));
        match fmt {
            "html" => write_text(path, &prismcodebook_core::codebook::html(&cb))?,
            "docx" | "word" => write_bytes(path, &prismcodebook_core::codebook::docx(&cb, &now()))?,
            "pdf" => {
                let mut warnings: Vec<String> = Vec::new();
                // The chosen font, when it is installed here; otherwise the standard fonts, with a warning.
                let pf = match &l.project.file.pdf_font {
                    None => prismcodebook_core::pdf::PdfFonts::default(),
                    Some(c) => fonts::resolve(c).unwrap_or_else(|e| {
                        warnings.push(format!("The PDF uses the standard fonts: {}.", e));
                        Default::default()
                    }),
                };
                let out = prismcodebook_core::pdf::pdf_with(&cb, &now(), &pf).map_err(|e| ApiError::new("font", e))?;
                write_bytes(path, &out.bytes)?;
                if !out.unsupported.is_empty() {
                    let chars: String = out.unsupported.iter().map(|c| format!("{} (U+{:04X})", c, *c as u32)).collect::<Vec<_>>().join(", ");
                    warnings.push(format!(
                        "The PDF's font cannot show {}; {} printed as a question mark, and screen readers still read the right text. {}The web page and the Word document show every character.",
                        chars,
                        if out.unsupported.len() == 1 { "it is" } else { "they are" },
                        if pf.regular.is_none() { "Choosing a font installed on this computer for the PDF may show them. " } else { "" }
                    ));
                }
                if !warnings.is_empty() {
                    return Ok(json!({ "files": [path.display().to_string()], "warnings": warnings }));
                }
            }
            other => return Err(ApiError::new("args", format!("`{}` is not a codebook format (html, docx, pdf)", other))),
        }
        Ok(json!({ "files": [path.display().to_string()] }))
    }

    fn export_all(&self) -> R<Value> {
        let l = self.l()?;
        let dir = l.project.folder.join("exports");
        let mut files: Vec<String> = Vec::new();
        let mut warnings: Vec<String> = Vec::new();
        let mut add = |v: Value| {
            if let Some(a) = v.get("files").and_then(|f| f.as_array()) {
                for f in a {
                    files.push(f.as_str().unwrap_or_default().to_string());
                }
            }
            if let Some(a) = v.get("warnings").and_then(|f| f.as_array()) {
                warnings.extend(a.iter().filter_map(|w| w.as_str().map(String::from)));
            }
        };
        add(self.export_csv(&dir.join("clean.csv"))?);
        add(self.export_dictionary(&dir.join("dictionary.csv"), "csv")?);
        add(self.export_dictionary(&dir.join("dictionary.html"), "html")?);
        add(self.export_report(&dir.join("cleaning-report.md"), "md")?);
        add(self.export_report(&dir.join("cleaning-report.html"), "html")?);
        add(self.export_r(&dir.join("recipe.R"))?);
        add(self.export_codebook(&dir.join("codebook.html"), "html")?);
        add(self.export_codebook(&dir.join("codebook.docx"), "docx")?);
        add(self.export_codebook(&dir.join("codebook.pdf"), "pdf")?);
        let rp = dir.join("recipe.json");
        write_text(&rp, &l.project.recipe.to_json())?;
        files.push(rp.display().to_string());
        Ok(json!({ "files": files, "warnings": warnings }))
    }

    /// Copies a file into the project so merge steps can bring in its columns. The file is stored read-only, like the
    /// source, and its hash is checked each time the project opens.
    fn merge_add_file(&mut self, a: &Value) -> R<Value> {
        let path = PathBuf::from(s_arg(a, "path")?);
        let format = io::detect_format(&path)?;
        let sheet = opt_s(a, "sheet");
        // Read it first, so a file that cannot be read is never stored.
        let read = io::read(&path, format, &ReadOptions { sheet: sheet.clone(), ..Default::default() })?;
        let l = self.loaded.as_mut().ok_or_else(no_project)?;
        let id = format!("m{}", l.project.file.merge_files.len() + 1);
        let (entry, _) = Project::store_source(&l.project.folder, &path, &id, format, &now())?;
        let m = MergeFile { entry, sheet: read.sheet.clone().or(sheet) };
        let info = merge_file_info(&m, Some(&read.table));
        l.project.file.merge_files.push(m);
        l.project.save()?;
        let mut lookups = (*l.raw.lookups).clone();
        lookups.insert(id, read.table);
        l.raw.lookups = std::sync::Arc::new(lookups);
        self.rerun()?;
        Ok(json!({ "file": info, "state": self.state()? }))
    }

    fn replay_start(&mut self, a: &Value) -> R<Value> {
        let path = PathBuf::from(s_arg(a, "path")?);
        let (recipe, from_project) = match opt_s(a, "recipePath") {
            Some(rp) => (Recipe::from_json(&std::fs::read_to_string(&rp).map_err(|e| ApiError::new("io", format!("the recipe could not be read: {}", e)))?)?, false),
            None => (self.l()?.project.recipe.clone(), true),
        };
        let format = io::detect_format(&path)?;
        // The new wave is read with the recipe's header row and sheet; delimiter and encoding are detected again.
        let opts = ReadOptions { delimiter: None, encoding: None, sheet: recipe.import.sheet.clone(), header_row: Some(recipe.import.header_row), header_rows: recipe.import.header_rows };
        let mut read = io::read(&path, format, &opts).or_else(|e| if opts.sheet.is_some() { io::read(&path, format, &ReadOptions { sheet: None, ..opts.clone() }) } else { Err(e) })?;
        // A new wave merges the same files the project holds.
        if from_project {
            read.table.lookups = self.l()?.raw.lookups.clone();
        }
        let (ds, run, updated) = recipe::run(&recipe, &read.table, &Decisions::default());
        self.replay = Some(ReplaySession { path, format, raw: read.table, recipe, decisions: Decisions::default(), ds, run, updated, from_project });
        self.replay_state()
    }

    fn replay_state(&self) -> R<Value> {
        let s = self.replay.as_ref().ok_or_else(|| ApiError::new("replay", "no replay is in progress"))?;
        // The updated recipe holds each step as decided for this wave, so the view shows the settings that ran.
        let steps: Vec<Value> = s
            .updated
            .steps
            .iter()
            .map(|st| {
                let log = s.run.steps.iter().find(|x| x.step == st.id);
                json!({
                    "id": st.id, "title": st.kind.type_name(), "description": describe_step(&st.kind, &s.ds),
                    "step": serde_json::to_value(&st.kind).unwrap(), "expects": st.expects,
                    "log": log,
                })
            })
            .collect();
        let columns: Vec<String> = s.raw.columns.iter().map(|c| c.name.clone()).collect();
        Ok(json!({
            "path": s.path.display().to_string(),
            "recipeVersion": s.recipe.version,
            "complete": s.run.complete(),
            "stoppedAt": s.run.stopped_at,
            "run": s.run,
            "steps": steps,
            "decisions": s.decisions,
            "columns": columns,
            "rows": s.ds.n_rows(),
            "fromProject": s.from_project,
        }))
    }

    fn replay_accept(&mut self, a: &Value) -> R<Value> {
        let s = self.replay.as_ref().ok_or_else(|| ApiError::new("replay", "no replay is in progress"))?;
        if !s.run.complete() {
            return Err(ApiError::new("replay", format!("the replay stopped at step {}; map the column, update the step or skip it first", s.run.stopped_at.clone().unwrap_or_default())));
        }
        let ts = now();
        let mut updated = s.updated.clone();
        recipe::record_decisions(&mut updated, s.recipe.version, &s.decisions, &ts, &s.ds);
        updated.read_with(&s.raw);
        let mut rep = ReplayReport {
            date: ts.clone(),
            source_file: s.path.file_name().and_then(|f| f.to_str()).unwrap_or("").to_string(),
            source_sha256: String::new(),
            recipe_version_in: s.recipe.version,
            recipe_version_out: updated.version,
            complete: true,
            run: s.run.clone(),
            decisions: s.decisions.clone(),
        };
        let path = s.path.clone();
        let format = s.format;
        let from_project = s.from_project;
        let folder = if from_project {
            self.l()?.project.folder.clone()
        } else {
            let f = PathBuf::from(s_arg(a, "folder")?);
            if f.join("project.json").exists() || (f.exists() && std::fs::read_dir(&f).map(|mut d| d.next().is_some()).unwrap_or(false)) {
                return Err(ApiError::new("exists", format!("{} is not empty; choose a new or empty folder for the project", f.display())));
            }
            std::fs::create_dir_all(&f).map_err(|e| ApiError::new("io", format!("the folder could not be made: {}", e)))?;
            f
        };
        let mut project = if from_project {
            let l = self.loaded.take().unwrap();
            l.project
        } else {
            let name = opt_s(a, "name").unwrap_or_else(|| folder.file_name().and_then(|f| f.to_str()).unwrap_or("Codebook project").to_string());
            Project { folder: folder.clone(), file: ProjectFile { format: PROJECT_FORMAT.into(), format_version: 1, name, created: ts.clone(), sources: vec![], active_source: String::new(), merge_files: vec![], pdf_font: None }, recipe: updated.clone() }
        };
        let id = format!("src{}", project.file.sources.len() + 1);
        // The wave that was active keeps the recipe version that cleaned it, so later changes made for the new wave do
        // not change its data unless the person chooses to bring it up to date.
        let active = project.file.active_source.clone();
        if let Some(prev) = project.file.sources.iter_mut().find(|s| s.id == active) {
            if prev.recipe_version.is_none() {
                prev.recipe_version = Some(rep.recipe_version_in);
            }
        }
        let (entry, _): (SourceEntry, _) = Project::store_source(&folder, &path, &id, format, &ts)?;
        rep.source_sha256 = entry.sha256.clone();
        project.file.sources.push(entry);
        project.file.active_source = id;
        project.recipe = updated;
        project.save()?;
        let md = report::replay_report_md(&rep, &project.recipe, &self.replay.as_ref().unwrap().ds);
        let stamp = ts.replace([':', '-'], "").replace('T', "-").trim_end_matches('Z').to_string();
        let base = folder.join("replays").join(format!("replay-{}-v{}", stamp, rep.recipe_version_in));
        write_text(&base.with_extension("md"), &md)?;
        write_text(&base.with_extension("json"), &(serde_json::to_string_pretty(&rep).unwrap() + "\n"))?;
        self.replay = None;
        self.open(&folder)?;
        self.state()
    }
}

/// The commands that make a new version of the open project's recipe.
const CHANGES_RECIPE: &[&str] = &["step.apply", "step.edit", "step.move", "step.remove", "step.note", "recipe.undo", "recipe.redo", "recipe.adopt", "template.apply", "scale.apply"];

fn variables_json(ds: &Dataset) -> Vec<Value> {
    ds.columns
        .iter()
        .map(|c| {
            let v = &c.var;
            json!({
                "id": v.id, "name": v.name, "originalName": v.original_name, "label": v.label,
                "type": v.var_type, "level": v.level, "role": v.role, "origin": v.origin,
                "valueLabels": v.value_labels, "missing": v.missing, "missingText": describe_missing(&v.missing),
                "scale": v.scale, "notes": v.notes, "explanation": export::explain(v),
            })
        })
        .collect()
}

/// Reads every file to merge that the project holds, by its ID.
fn merge_tables(project: &Project) -> R<std::collections::BTreeMap<String, RawTable>> {
    let mut out = std::collections::BTreeMap::new();
    for m in &project.file.merge_files {
        project.merge_file_bytes(m)?;
        let read = io::read(&project.source_path(&m.entry), m.entry.format, &ReadOptions { sheet: m.sheet.clone(), ..Default::default() })?;
        out.insert(m.entry.id.clone(), read.table);
    }
    Ok(out)
}

fn merge_file_info(m: &MergeFile, t: Option<&RawTable>) -> Value {
    let cols: Vec<Value> = t
        .map(|t| {
            table::guess_columns(t)
                .iter()
                .zip(t.columns.iter())
                .map(|(g, c)| json!({ "name": c.name, "type": g.var_type, "dateHint": g.date_format_hint, "label": c.label, "sample": (0..t.n_rows.min(5)).map(|r| cell_text(c.data.get(r))).collect::<Vec<_>>() }))
                .collect()
        })
        .unwrap_or_default();
    json!({
        "id": m.entry.id,
        "file": m.entry.file.trim_start_matches("source/"),
        "originalPath": m.entry.original_path,
        "sheet": m.sheet,
        "rows": t.map(|t| t.n_rows).unwrap_or(0),
        "columns": cols,
    })
}

fn apply_choices(spec: &mut ImportSpec, choices: &[ColumnChoice]) -> R<()> {
    for ch in choices {
        let sv: &mut SourceVar = spec.columns.iter_mut().find(|c| c.original_name == ch.name).ok_or_else(|| ApiError::new("args", format!("the file has no column `{}`", ch.name)))?;
        sv.var_type = ch.var_type;
        sv.role = ch.role;
        if ch.level.is_some() {
            sv.level = ch.level;
        }
        if ch.var_type == VarType::Date {
            let f = ch.date_format.clone().ok_or_else(|| ApiError::new("args", format!("confirm the date format for `{}`", ch.name)))?;
            sv.date_format = Some(f);
        } else {
            sv.date_format = None;
        }
    }
    Ok(())
}

fn csv_cell(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// 32 bytes no one can guess, from the operating system's per-process hash seeds, the time and the process ID.
fn fresh_key() -> Vec<u8> {
    use sha2::{Digest, Sha256};
    use std::hash::{BuildHasher, Hasher};
    let mut h = Sha256::new();
    for i in 0..16u64 {
        let mut x = std::collections::hash_map::RandomState::new().build_hasher();
        x.write_u64(i);
        h.update(x.finish().to_le_bytes());
    }
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    h.update(t.to_le_bytes());
    h.update(std::process::id().to_le_bytes());
    h.finalize().to_vec()
}

fn sidecar(path: &Path) -> PathBuf {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("data");
    path.with_file_name(format!("{}.dictionary.json", stem))
}

fn no_project() -> ApiError {
    ApiError::new("noproject", "open or create a project first")
}

/// What a CSV without its sidecar dictionary cannot say.
fn plain_csv_losses(ds: &Dataset) -> Vec<String> {
    let mut out = Vec::new();
    let decl: Vec<String> = ds.columns.iter().filter(|c| !c.var.missing.codes.is_empty() || c.var.missing.range.is_some()).map(|c| format!("`{}` ({})", c.var.name, describe_missing(&c.var.missing))).collect();
    if !decl.is_empty() {
        out.push(format!("A CSV file cannot mark declared missing codes; they will read as ordinary values: {}.", decl.join(", ")));
    }
    if ds.columns.iter().any(|c| !c.var.value_labels.is_empty()) {
        out.push("Value labels will not be in the file.".into());
    }
    if ds.columns.iter().any(|c| c.var.missing.blank == BlankRule::Valid) {
        out.push("Blank cells cannot show whether they are system missing or a valid empty answer.".into());
    }
    out
}

/// What a Stata file loses, with the names changed to meet Stata's rules.
fn stata_warnings(out: &io::stata::StataWrite) -> Vec<String> {
    let mut warn = out.losses.clone();
    for (a, b) in &out.renamed {
        warn.push(format!("`{}` will be named `{}` to meet Stata naming rules.", a, b));
    }
    warn
}

/// A Stata file's time stamp, `dd Mon yyyy hh:mm`, from an ISO time.
fn stata_stamp(iso: &str) -> String {
    let (d, t) = spss_stamp(iso);
    format!("{} {} {}", d.get(..6).unwrap_or(""), iso.get(..4).unwrap_or("2000"), t.get(..5).unwrap_or("00:00"))
}

#[cfg(test)]
#[test]
fn stata_time_stamp() {
    assert_eq!(stata_stamp("2026-12-08T09:05:31Z"), "08 Dec 2026 09:05");
}

fn spss_stamp(iso: &str) -> (String, String) {
    let months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let y = iso.get(2..4).unwrap_or("00");
    let m: usize = iso.get(5..7).and_then(|s| s.parse().ok()).unwrap_or(1);
    let d = iso.get(8..10).unwrap_or("01");
    let t = iso.get(11..19).unwrap_or("00:00:00");
    (format!("{} {} {}", d, months[(m.max(1) - 1).min(11)], y), t.to_string())
}

/// Another project's recipe: `path` is a recipe file, a project folder or its `project.json`. Also returns how to name
/// it in notes: the project's name, or the file's name, with the recipe's version.
fn read_other_recipe(a: &Value) -> R<(Recipe, String)> {
    let path = PathBuf::from(s_arg(a, "path")?);
    let folder = if path.is_dir() {
        Some(path.clone())
    } else if path.file_name().map(|f| f == "project.json").unwrap_or(false) {
        path.parent().map(|p| p.to_path_buf())
    } else {
        None
    };
    let (file, from) = match &folder {
        Some(f) => {
            let name = std::fs::read_to_string(f.join("project.json"))
                .ok()
                .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                .and_then(|v| v.get("name").and_then(|n| n.as_str()).map(|s| s.to_string()))
                .ok_or_else(|| ApiError::new("io", format!("{} is not a Prism Codebook project folder", f.display())))?;
            (f.join("recipe.json"), format!("the recipe of the project \"{}\"", name))
        }
        None => (path.clone(), format!("the recipe file {}", path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default())),
    };
    let text = std::fs::read_to_string(&file).map_err(|e| ApiError::new("io", format!("{} could not be read: {}", file.display(), e)))?;
    let r = Recipe::from_json(&text).map_err(|e| ApiError::new("recipe", e))?;
    let from = format!("{} (version {})", from, r.version);
    Ok((r, from))
}

/// The dictionary of a workbook Prism Codebook exported, read back from its Variables and Value labels sheets, as a
/// template that says everything about each variable, as its dictionary file would. None for any other workbook.
fn exported_workbook_template(path: &Path) -> Option<template::Template> {
    let vars = io::read(path, SourceFormat::Excel, &ReadOptions { sheet: Some("Variables".into()), header_row: Some(1), ..Default::default() }).ok()?.table;
    let col = |h: &str| vars.columns.iter().find(|c| c.name == h);
    let (names, originals) = (col("Name")?, col("Original name")?);
    col("ID")?;
    let text = |c: &prismcodebook_core::table::RawColumn, r: usize| match &c.data {
        ColumnData::Text(v) => v.get(r).cloned().flatten().unwrap_or_default(),
        ColumnData::Num(v) => v.get(r).filter(|x| !x.is_nan()).map(|x| fmt_num(*x)).unwrap_or_default(),
    };
    let original: std::collections::HashMap<String, String> = (0..vars.n_rows).map(|r| (text(names, r), text(originals, r))).collect();
    let data = io::read(path, SourceFormat::Excel, &ReadOptions { header_row: Some(1), ..Default::default() }).ok()?.table;
    let entries = data
        .columns
        .iter()
        .filter(|c| original.contains_key(&c.name))
        .map(|c| template::Entry {
            place: format!("`{}`", c.name),
            name: c.name.clone(),
            original_name: original.get(&c.name).filter(|o| **o != c.name && !o.is_empty()).cloned(),
            new_name: Some(c.name.clone()),
            label: Some(c.label.clone()),
            level: c.level,
            value_labels: Some(c.value_labels.clone()),
            missing: Some(c.missing.clone()),
        })
        .collect::<Vec<_>>();
    if entries.is_empty() {
        return None;
    }
    Some(template::Template { kind: "dictionary".into(), entries, problems: Vec::new() })
}

/// `mapping` (`{ otherId: idHere }`) and `steps` (the other recipe's step IDs to use; all when absent).
fn adopt_args(a: &Value) -> (std::collections::BTreeMap<String, String>, Option<Vec<String>>) {
    let mapping = a
        .get("mapping")
        .and_then(|m| m.as_object())
        .map(|m| m.iter().filter_map(|(k, v)| v.as_str().filter(|s| !s.is_empty()).map(|s| (k.clone(), s.to_string()))).collect())
        .unwrap_or_default();
    let chosen = a.get("steps").and_then(|s| s.as_array()).map(|s| s.iter().filter_map(|x| x.as_str().map(|x| x.to_string())).collect());
    (mapping, chosen)
}

/// The name shown for a wave: its label, or "Wave n" by its place in the project.
fn wave_label(p: &Project, s: &SourceEntry) -> String {
    s.label.clone().unwrap_or_else(|| format!("Wave {}", p.file.sources.iter().position(|x| x.id == s.id).map(|k| k + 1).unwrap_or(1)))
}

/// Frees a value on another thread: a table of a few hundred thousand rows takes seconds to free, and nothing waits
/// for it.
fn drop_later<T: Send + 'static>(value: T) {
    let _ = std::thread::Builder::new().name("free".into()).spawn(move || drop(value));
}
