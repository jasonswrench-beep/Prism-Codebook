# Prism Codebook

The quantitative data-preparation tool of the Prism suite. It imports a raw data file, documents every variable, applies cleaning and scoring steps without touching the original, and exports a clean dataset, a portable dictionary and a recipe that repeats every step on the next wave.

Everything runs on your computer. Nothing is sent anywhere.

## What it does

- **Imports** CSV (any common separator and encoding, including exports with a name row, a question-text row and an import-ID row), Excel workbooks, SPSS `.sav` and `.zsav` files, and Stata `.dta` files (formats 113 to 115 and 117 to 119).
- **Keeps the original.** The source file is copied into the project, made read-only and identified by its SHA-256. Every change is a step in the recipe; nothing is deleted silently (rows are flagged first and excluded in a separate step).
- **Documents every variable**: ID, original name, name, label, type, measurement level, value labels, missing codes and their meanings, scale membership, notes, and a plain-language account of what was done to it.
- **Steps**: set missing values, mark skipped questions with the reason they are blank, rename, relabel, value labels, measurement level, scale membership, convert between text and numbers, recode, reverse code, scale scores with a minimum number of answered items, computed variables, standardizing and centering, flagging rows by rule, excluding flagged rows, splitting multiple-response answers, stacking repeated variables into rows and back, and merging columns from another file on a key (every row is kept and rows without a match are flagged). Each step can be previewed before it is applied.
- **Changes steps afterwards.** A step can be edited or moved where it stands, with a preview of what that does to the final data, and any change to the recipe can be undone and redone. The history keeps all of it.
- **Shares recipes between projects.** A new project can start from another project's recipe, and an open project can take chosen steps from another project's recipe: variables are matched by original name or by the person's choice, each step is checked first, and a step that cannot run here is left out with the reason.
- **Dictionary templates.** One table sets the label, measurement level, value labels and missing codes of many variables at once (`trust_*` names every trust item), and another project's dictionary can be used the same way. The template becomes ordinary steps in one recipe version, and the current dictionary can be saved as a template to edit or reuse.
- **Links Prism Survey scales.** A `.pscale` file saved by Prism Survey brings its response labels, scale and subscale membership, reversed items and scoring into the recipe as ordinary steps, after the person checks which column holds each item.
- **Makes shareable copies.** Chosen variables are removed or masked (codes for identifiers, top coding, bands, rounding, shorter dates, blanking rare values) in a separate folder, as CSV and optionally SPSS, Excel, Stata or R (`.rds`), with an explicit masking record, while the project stays untouched. A disclosure review lists remaining identifiers, quasi-identifiers and the rows whose combination of them is rare, and open-text answers for a person to read. It does not certify that data are de-identified.
- **Profiles** the data: counts, frequencies and summary statistics for each variable, missing values by variable and by respondent, missingness patterns, values outside the declared options, identical rows and repeated identifiers.
- **Exports** a canonical CSV (the same source and recipe always give the same bytes) with a sidecar dictionary, SPSS, Stata and Excel files (after listing anything the format cannot hold), the dictionary as JSON, CSV or an accessible web page, a cleaning report for a methods appendix, a codebook (web page, Word and tagged PDF, in the standard fonts or a font installed on your computer), the recipe and an R script that repeats it.
- **Keeps every wave.** Each replayed wave stays in the project with the recipe version that cleaned it, so a change made for wave 2 never changes wave 1 unless you bring it up to date after seeing what changed. The Waves tab shows the waves side by side by variable ID (counts, missing values, means and the share of each answer) and writes one file with every wave and a `wave` variable.
- **Replays** the recipe on a new wave. A step whose inputs changed (a column missing or renamed, a type changed, a response scale that is no longer the same) stops the replay and says why. Each decision is recorded in a new recipe version.

## Using it

The [user guide](docs/USER-GUIDE.md) explains every screen and step, and starts with a ten-minute exercise on made-up data.

| Script | What it does |
|---|---|
| `RUN PRISM CODEBOOK.bat` | Starts the window from the source. The first start compiles it, which takes a few minutes. |
| `TEST PRISM CODEBOOK.bat` | Runs the engine's tests, the interface's type check and build, and the licence check. |
| `BUILD PRISM CODEBOOK INSTALLER.bat` | Builds the Windows installer from a commit tagged with the version (`v0.1.1`), with nothing uncommitted. |
| `mac/Open Prism Codebook.command` | The Mac version of the first: double-click in the Finder. |
| `mac/Test Prism Codebook.command` | The Mac version of the second, which also builds the window. |

Building needs Rust (1.92 or later) and Node.js. Signed installers for Windows and for Macs with Apple silicon are on the repository's Releases page. The Mac installer is built on a hosted Mac but has not yet been tried on a Mac; see `mac/README.md`.

The command-line tool can replay a recipe without the window:

```
prismcodebook replay --recipe recipe.json --source wave2.csv --out wave2-project --csv wave2-clean.csv
```

## Layout

| Folder | Contents |
|---|---|
| `crates/prismcodebook-core` | The data model, steps, recipe and replay, profiles, exports and reports |
| `crates/prismcodebook-io` | CSV, Excel, SPSS and Stata readers and writers |
| `crates/prismcodebook-api` | The command layer the window and the tests share, and project folders ([docs/API.md](docs/API.md)) |
| `crates/prismcodebook-cli` | The `prismcodebook` command-line tool |
| `app/ui` | The interface (React and TypeScript) |
| `app/src-tauri` | The desktop window |
| `tests/fixtures` | Synthetic test files, written by `tools/make_fixtures.py` (and the Stata files by `tools/make_stata_fixtures.do`). No real study data is ever committed. |
| `docs` | The [user guide](docs/USER-GUIDE.md), [decisions made while building](docs/DECISIONS.md) and the command reference |

## Licence

Apache License 2.0. See [LICENSE](LICENSE), [NOTICE](NOTICE) and [THIRD-PARTY.md](THIRD-PARTY.md).
