# Prism Codebook

The quantitative data-preparation tool of the Prism suite. It imports a raw data file, documents every variable, applies cleaning and scoring steps without touching the original, and exports a clean dataset, a portable dictionary and a recipe that repeats every step. The design is the Prism Codebook Expanded Specification (Jason's file, 2026-12-07); anything not in it is agreed with Jason first. Build decisions are in `docs/DECISIONS.md`.

## Rules

- Real study data is never committed, bundled in an installer or shared as sample data. Tests use the synthetic files in `tests/fixtures`.
- Commit as `jasonswrench-beep <324576087+jasonswrench-beep@users.noreply.github.com>`. It is set in this repository's git config (`user.name`, `user.email`); check it with `git config user.name` and `git config user.email` before every commit.
- No `Co-Authored-By` lines and no "Generated with Claude Code" lines, ever: not in commit messages, tag messages, pull requests or release notes.
- Commit everything and tag that commit before building any installer, so each release tag points at the exact commit the build came from.
- No em dashes in prose written for this project.
- Repository text names no commercial products and makes no comparisons with products on the market (naming file formats such as SPSS, Excel and Stata is fine).
- Permissive dependency licences only (MIT, BSD, Apache 2.0, ISC, Zlib); list them in `THIRD-PARTY.md` (`python tools/third_party.py` writes and checks it). The five MPL-2.0 crates Tauri needs for the window (cssparser, cssparser-macros, dtoa-short, selectors, option-ext) are accepted unchanged, as in the sibling Prism tools. Any other new MPL or copyleft dependency is asked about first.
- No network use. Everything runs on the user's computer.
- Anything that needs running is a double-clickable script.
- When a decision could reasonably go either way, ask rather than pick silently.

## Working

- `cargo test --workspace` for the engine; `npm run build` in `app/ui` for the interface.
- The window and the tests share one command layer, `crates/prismcodebook-api`.
- Engine crates: `prismcodebook-core` (model, steps, recipe, replay, profile, outputs), `prismcodebook-io` (CSV, Excel, SPSS and Stata readers and writers), `prismcodebook-api` (commands and project folders), `prismcodebook-cli`.
