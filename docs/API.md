# Command layer

The window, the development bridge and the tests all call one function: `Api::call(cmd, args)` in `crates/prismcodebook-api`, with a JSON object in and JSON out. An error comes back as `{ "code": "...", "message": "..." }`, where the message is a plain sentence the interface can show as it is.

At most one project is open at a time. Commands that need one fail with code `project` when none is open.

## Import and projects

| Command | Arguments | Returns |
|---|---|---|
| `import.preview` | `path` (CSV, Excel, SPSS or Stata); optional `sheet`, `headerRow`, `headerRows` (CSV: `detect`, the default, `names`, `namesLabels` or `namesLabelsIds`), `delimiter`, `encoding` | How the file was read, each column's guessed type, level and role with the reason, and the first values |
| `project.create` | `folder` (new or empty), `path` (the data file), `spec` (the import settings as confirmed), optional `name` | The project state. The source is copied into `source/`, made read-only, and its SHA-256 recorded |
| `project.open` | `folder` | The project state. The source's hash is checked first; a changed source stops with an error |
| `project.close` | none | `{}` |
| `project.state` | none | `{ "open": false }` or the full state: name, rows, variables, recipe with steps and history |

## Data and profile

| Command | Arguments | Returns |
|---|---|---|
| `data.page` | `start`, `count` (at most 2000), optional `columns` (variable IDs) | Rows with each cell's text and kind (valid, declared missing, system missing) |
| `variable.profile` | `id` | Counts, frequencies, summary statistics (R defaults), values outside the declared options, and a text alternative for the chart |
| `profile.file` | none | Missing values per variable and per row, the most common missingness patterns, identical rows, repeated identifiers, and possible identifiers (emails, phone numbers, IP and web addresses, locations, names in free text, and columns whose names suggest them) |
| `formula.check` | `text` | Whether a compute formula reads, with the variables it uses |

## Steps

| Command | Arguments | Returns |
|---|---|---|
| `step.preview` | `step` (a step kind with its settings) | What the step would change: a summary, counts and a sample of values before and after. Nothing is changed |
| `step.apply` | `step`, optional `note` | The new state. The step is added to the recipe and a new recipe version is saved in `recipe-versions/` |
| `step.open` | `id` | A step for editing: `{ id, title, step, note, status, variables, rows }`, with names in its formula and the variables and rows as they are just before it runs |
| `step.preview` with `id` | `id`, `step`, optional `note` | The preview of an edited step where it stands, with `effect`: how the final data change once every later step has run again (`rowsBefore`, `rowsAfter`, `rowsLeftOut`, `rowsBroughtIn`, `changed` with values by variable, `added`, `removed`, `described`). Not `ok` when a later step could no longer run |
| `step.edit` | `id`, `step`, optional `note` | Changes the step where it stands and returns `{ effect, state }`. Refused when the kind differs, nothing changed, or a later step could no longer run. A skipped step runs again. Variables it still creates keep their IDs |
| `step.move` | `id`, `to` (the new place, from 0), optional `confirm` | Refused, with the step and the reason, when the steps cannot run in that order. When the final data would change, returns `{ needsConfirm, effect }` and moves only with `confirm`. Otherwise `{ effect, state }` |
| `recipe.undo`, `recipe.redo` | none | Brings back the steps of the version before the last change, or of the change last undone, as a new version: `{ summary, state }`. The state's `recipe.undo` and `recipe.redo` hold the change each would act on, or null. Decisions made when a new file was accepted are not undone |
| `step.remove` | `id` | The new state. A step that a later step needs (a variable it creates or a value it sets) cannot be removed: the recipe is run without it first, and if a later step would stop, the removal is refused with the reason |
| `step.note` | `id`, `note` | The new state |

Step kinds: `setMissing`, `markSkipped`, `rename`, `relabel`, `setValueLabels`, `setNote`, `setLevel`, `setScale`, `toNumeric`, `toText`, `recode`, `reverseCode`, `scaleScore`, `compute`, `standardize`, `flag`, `flagSpeed`, `flagStraightline`, `flagAttention`, `excludeFlagged`, `splitMultiple`, `stack`, `unstack`, `merge`. The fields of each are in `crates/prismcodebook-core/src/steps.rs`.

A preview also returns `rowsAfter`, the number of rows after the step, which differs from before for `stack`, `unstack`, `excludeFlagged` and a `merge` that repeats rows.

## Files to merge

| Command | Arguments | Returns |
|---|---|---|
| `merge.addFile` | `path`, optional `sheet` | Copies the file into the project's `source/` folder, read-only, with its SHA-256. Returns `{ file, state }`, where `file` is `{ id, file, originalPath, sheet, rows, columns }` and each column has its name, guessed type, date format hint, label and a sample of values |
| `merge.files` | none | The files the project holds, in the same form |
| `merge.check` | `step` (a `merge` step) | `{ rows, fileRows, matchedRows, unmatchedRows, unmatchedExamples, repeatedKeys, extraRows, fileUnmatchedKeys, fileUnmatchedExamples }`. Nothing is changed |

A `merge` step is `{ file, fileName, keys: [{ var, column }], columns: [{ column, name, label, varType, dateFormat }], flagName, allowRepeats }`. A `stack` step is `{ groups: [{ name, label, vars }], indexName, indexLabel, indexValues }`, and an `unstack` step is `{ ids, index, levels, values, carry }`.

## Prism Survey scales

| Command | Arguments | Returns |
|---|---|---|
| `scale.read` | `path` (a `.pscale` file), optional `stem` | The scale's title, response points, subscales and items, with a suggested column for each item (the numeric column whose label is the item's wording, otherwise the column named with a stem and the item number, such as `trust_2`), the stems that fit every item (the one the scale names first), the share of items a score needs (`shareAnswered`), and the plan for the suggested columns |
| `scale.plan` | `path`, `mapping` (`[{ item, var }]`, var as a variable ID), optional `options` | The steps that would be added, each in plain language, and notes (items without a column, reversals only suggested in Prism Survey). Nothing is changed |
| `recipe.adoptPlan` | `path` (another project's folder, its `project.json`, or a recipe file), optional `mapping` (`{ idThere: idHere }`) and `steps` (the other recipe's step IDs to use; all when absent) | `{ from, plan }`: each source variable of the other recipe with the variable it matches here (by original name, a confirmed alias, or the mapping) and whether a chosen step reads it; and each of its steps with its description and outcome: `added` (with its new ID), `notChosen`, `skippedThere`, `leftOut` (with the reason) or `stopped` (with the differences from what it expected). Nothing is changed |
| `recipe.adopt` | the same as `recipe.adoptPlan` | Adds the steps whose outcome is `added`, as one new recipe version; each carries a note naming its step and the recipe it came from, followed by its own note. Refused when no chosen step can run. Returns `{ from, plan, state }` |
| `waves.list` | none | `{ waves, recipeVersion }`: each wave (a source of the project) with its `id`, `label`, `file`, `imported`, `active`, the recipe version that cleans it, whether that is the current recipe, its rows, and `stoppedAt` when its recipe no longer runs on it |
| `waves.label` | `id`, `label` | Names a wave ("Wave 2" until named); names are unique. Returns the same as `waves.list` |
| `waves.compare` | none | `{ waves, variables }`: one row per variable ID, in the latest wave's order (a variable only earlier waves have follows the variable it followed there), with each wave's name for it, valid, declared-missing and system-missing counts, mean, SD, minimum and maximum of numbers, the share of each value for variables with value labels or at most ten values, and the differences in name, type, label, value labels and missing values between waves |
| `waves.changes` | `id` | `{ changes }`: how the current recipe differs from the version that cleans the wave (steps added, removed, changed or now skipped, columns newly matched) |
| `waves.update` | `id` | Cleans the wave with the current recipe from now on; refused, with the step and the reason, when the current recipe does not run on its file. Returns the same as `waves.list` |
| `waves.combine` | `path`, optional `confirm` | Every wave stacked into one canonical CSV with a first variable `wave` holding the wave's name, and its dictionary beside it. Variables are matched by ID and take the description of the latest wave that has them; a variable whose type differs between waves is written as text. When some waves lack a variable or descriptions differ, returns `{ needsConfirm, notes }` and writes only with `confirm`. Otherwise `{ files, rows, notes }` |
| `template.write` | `path` | Writes a dictionary template filled in from the current data: a CSV with the columns Name, New name, Label, Level, Value labels and Missing values, one row per variable |
| `template.plan` | `path` (a CSV or Excel table, or a dictionary `.json` or Excel workbook exported by Prism Codebook), optional `sheet` | `{ steps, matched, unmatched, unchanged, notMentioned, notes }`: the steps that would be added, which variables each row names, rows that name none, variables already as the template says, how many variables it does not mention, and cells or parts that do not fit and are left out. Nothing is changed |
| `template.apply` | the same as `template.plan` | Adds every step of the plan, or none, as one new recipe version; each step carries a note naming the template. Refused when the template changes nothing. Returns `{ added, notes, state }` |
| `scale.apply` | the same as `scale.plan` | Adds every step, or none: they run on a copy first. The steps share one new recipe version, and each carries a note naming the scale and its file. Returns `{ added, notes, state }` |

Options: `reverseInto` (`newVariables`, the default, or `inPlace`), `suffix` (default `_r`), `includeSuggested` (default false), `scores` (default true), `minAnswered` (the share of a score's items that must be answered, above 0 and at most 1; default 1, every item), `scoreNames` (names for the scores by subscale name, and `total`).

## Shareable copies

| Command | Arguments | Returns |
|---|---|---|
| `share.suggest` | optional `k` | A suggested choice for every variable with the reason, which variables look like quasi-identifiers, and the disclosure review of the data as they are |
| `share.preview` | `spec`, optional `quasi` (variable IDs), optional `k` (default 5) | The masking record and the disclosure review of the copy. Nothing is written |
| `share.export` | `spec`, `name`, optional `quasi`, `k`, `formats` (any of `spss`, `xlsx`, `stata`, `rds`), `confirm` | Writes `shares/<name>/` (data.csv, data.dictionary.json, masking-record.md and .html, disclosure-report.md and .html, share-settings.json) and, when identifiers were replaced, `private/links-<name>.csv`. With `formats`, also data.sav, data.xlsx, data.dta or data.rds; when a format cannot hold everything, returns `{ needsConfirm, losses }` by format and writes nothing until called again with `confirm`. Refused when a copy of that name exists. Returns `{ folder, files, linkFile }` |

`spec` is `{ masks: [{ var, action, ... }], shuffleRows }`. Actions: `keep`, `remove`, `pseudonymize`, `topCode { at }`, `bottomCode { at }`, `band { width, start }`, `round { to }`, `dateTo { unit: year|month }`, `suppressRare { min }`. Variables not listed are kept.

## Exports

| Command | Arguments | Returns |
|---|---|---|
| `export.csv` | `path` | Writes the canonical CSV and `<name>.dictionary.json` beside it |
| `export.dictionary` | `path`, `format` (`json`, `csv` or `html`) | Writes the dictionary |
| `export.report` | `path`, `format` (`html` or `md`) | Writes the cleaning report |
| `export.spss`, `export.stata`, `export.xlsx`, `export.rds` | `path`, `confirm` | Without `confirm: true`, returns `needsConfirm` with the list of what the format loses (and the names changed to meet its rules) and writes nothing. SPSS, Stata and R also write `<name>.dictionary.json` beside the file, and keep scale membership, reversed items and scale ranges in the file itself (SPSS custom attributes, Stata characteristics), so they come back when it is read |
| `export.lossCheck` | `format` (`spss`, `stata`, `xlsx` or `csv-plain`) | The list of losses only |
| `export.all` | none | Writes CSV, dictionary (JSON, CSV, HTML), codebook (HTML, Word, PDF), report (HTML, Markdown), recipe and R script into `exports/` |
| `export.codebook` | `path`, `format` (`html`, `docx` or `pdf`) | Writes the codebook: one entry per variable with response options and counts, missing codes, how it was made, and summary statistics. For a PDF, `warnings` names any character the PDF's font cannot show |
| `fonts.list` | none | The font families installed on this computer: `{ family, monospaced, hasBold, problem }`, where `problem` says why a family cannot be embedded (its licence bits, PostScript outlines) |
| `codebook.setFont` | optional `family`, optional `mono` | Saves the PDF codebook's font in project.json and returns the state; without `family`, back to the standard fonts. A family that is not installed or cannot be embedded is refused |
| `recipe.export` | `path` | Writes the current recipe |
| `export.r` | `path` | Writes the recipe as an R script that reads the source file from its own folder and writes `clean-from-r.csv` |

## Replay

| Command | Arguments | Returns |
|---|---|---|
| `replay.start` | `path` (the new file); `recipePath` when no project is open, otherwise the open project's recipe is used | The replay state |
| `replay.decide` | `decisions`: `mappings` (column to variable ID), `skips` (step ID with a reason), `updates` (step ID with new settings) | The replay state after running again with these decisions |
| `replay.state` | none | Each step with its result (`reproduced`, `stopped`, `skipped`, `failed`, `notRun`), what changed for a stopped step, unmatched columns with candidates, and whether the run is complete |
| `replay.accept` | `folder` when no project is open | Refused unless every step ran. Makes the new file the project's source, saves the decided recipe as a new version and the replay report in `replays/` |
| `replay.cancel` | none | `{}` |
