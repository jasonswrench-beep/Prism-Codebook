# Decisions made while building

Choices made in the build that the specification left open, with the reason. Anything here can be changed on Jason's word.

## Answered by Jason (2026-12-07)

1. **Stack.** As in Prism Survey: a Rust workspace for the engine, a separate Tauri workspace for the window (`app/src-tauri`), a React and TypeScript page (`app/ui`), and double-clickable `.bat` scripts. The window and the tests call one command layer, `prismcodebook-api`.
2. **SPSS files.** Our own reader and writer in Rust, following the published file layout. Nothing outside the project is needed to read or write `.sav` and `.zsav`.
3. **Canonical CSV.** System missing is an empty field. Declared codes such as 99 stay in the data as they are; the sidecar dictionary (`<name>.dictionary.json`) says which codes are missing and what they mean.
4. **Git.** Work is committed and pushed to `main`.
5. **Replay reports** are saved with the project, in `replays/`.
6. **A project is a folder:** `project.json`, `source/` (the original, read-only, with its SHA-256 in `project.json`), `recipe.json`, `recipe-versions/recipe-v0001.json` onward, `replays/` and `exports/`.
7. **Numbers are written in their shortest exact form**: the shortest decimal that reads back as the same number, so 0.1 stays 0.1 and a computed 2.8 is written 2.8. Minus zero is written 0.
8. **After Phase 1, Phase 2 in the specification's order:** quality flags, identifier detection, R export, SPSS export with labels, and the HTML codebook.

## Build choices

9. **Replay stops at the first step that cannot be trusted.** Later steps show as "not run" until that step is decided (map a column, update the settings, or skip with a reason). Each decision is recorded in the new recipe version, so the next wave replays without asking again.
10. **A schema check before every step.** Each step stores what it expects of its inputs (the variable, its type, and for scale steps the valid range). On replay a missing column, a changed type or values outside the expected scale stop the step, with expected and found side by side.
11. **Columns are matched by original name, then by recorded aliases.** A renamed column is never matched by position or by guess; the replay lists candidates and the researcher maps it. The mapping becomes an alias in the new recipe version.
12. **Stable variable IDs.** Source columns are `v1`, `v2` and so on in file order at first import; a variable a step creates is `<step>.<k>` (such as `s3.1`). Renaming changes the name, never the ID, so later steps keep working.
13. **Identifiers are kept as text.** A column whose values have leading zeros, or whose name reads as an identifier (ID, RespondentID, ResponseId and similar), imports as text with the role identifier, so 0017 is never turned into 17.
14. **Dates are a hint, not a guess.** A column is read as a date only when the source says so (an SPSS date format, an Excel date cell) or the researcher picks Date. Dates are stored and written as ISO 8601 (YYYY-MM-DD).
15. **Statistics follow R's defaults:** sample standard deviation, quantiles of type 7, and compensated summation so long columns add up exactly. R is not installed on the build computer, so the acceptance test compares against an independent computation in the test; a script to compare with R directly is listed in `TESTING-TODO.md`.
16. **Scale scores** use only valid answers: declared missing codes and blanks do not count. With fewer answered items than the minimum, the score is system missing, and the count of such rows is reported.
17. **Rounding** in compute formulas is half away from zero (2.5 becomes 3), the rule most researchers expect; the function is `round(x, digits)`.
18. **Removing a step** is refused when a later step needs it; the recipe is run without the step first and the reason is shown.
19. **Formats that lose information** (SPSS, Excel) list exactly what is lost or changed before anything is written, and write only after the researcher confirms. SPSS keeps scale membership, reversed items, scale ranges and missing-code meanings in custom variable attributes, so a file written here and read back keeps them.
20. **Text read with a guessed encoding.** A file without a byte order mark is read as UTF-8 when it is valid UTF-8, and otherwise as windows-1252; the import screen shows the encoding used and lets the researcher pick another.
21. **Multi-header exports** (a name row, a question-text row, then an import-ID row) are recognised: the first row gives names, the second gives labels, and the third is skipped.
22. **Icon.** `assets/PrismCodebook-Icon.svg` is a placeholder in the Prism colours until Jason supplies the product icon; the window's icons in `app/src-tauri/icons` are generated from it.
23. **Development bridge.** `prismcodebook serve` (built only with `--features dev-server`, listening on 127.0.0.1:4893) lets the screens be tried in a browser through the Vite proxy. The shipped window does not use it, and nothing else listens on a network.

## Phase 2 (2026-12-08)

24. **Quality flags are steps.** Fast completion, identical answers across items and failed attention checks are each a recipe step that adds a 0/1 flag variable labelled "Not flagged" and "Flagged", so they replay on the next wave and can be excluded later with "Exclude flagged rows". Impossible combinations use "Flag rows by rule" with a formula, such as `age < 18 & employed == 1`.
25. **Fast completion** takes its cutoff either in seconds or as a fraction of the median duration. A fraction is applied to each file's own median, and the step's summary gives the median and the cutoff used, so a replay shows what changed.
26. **Identical answers** count only valid answers: declared missing codes and blanks are not answers, and a row needs at least the chosen number of answered items to be flagged.
27. **Attention checks** take one or more correct answers. A missing answer is not flagged unless the researcher says it counts as failing.
28. **Possible identifiers** are searched for in every profile: email addresses, phone numbers, IP and web addresses, street addresses, postcodes, map coordinates, names in free text ("my name is", "regards", titles such as Dr.), and column names that suggest personal information (email, phone, IP address, latitude, ZIP, address, date of birth, first or last name). The list is for a person to review. The interface says it is a search for common patterns and not a check that the data are de-identified. The matching uses the `regex` crate (MIT or Apache 2.0).
29. **R export.** The recipe is written as a base R script. It reads the source, keeps each column under its variable ID until the end, and repeats each step with small helper functions (`pc_valid`, `pc_score`, `pc_cmp` and others) that follow the engine's rules: declared codes stay in the data and are left out of calculations, a comparison with a missing value is missing, text is compared by code point whatever the locale, rounding is half away from zero, and a reverse-coding step stops when a valid value lies outside the scale. Steps that only document (labels, levels, scales) are comments. An SPSS source needs the haven package and an Excel source the readxl package. R writes numbers with 15 significant digits, so its CSV can differ from the canonical CSV in the last digit; the canonical CSV stays the reference.
30. **How the R export is tested.** R is not on the build computer. The test checks that every step has its section, that the key lines are as expected, and that brackets and quotes balance. When `Rscript` is on the path (or `PRISMCODEBOOK_RSCRIPT` names it), the same test runs the script on the synthetic survey and compares every value with the canonical CSV.
31. **Codebook.** One entry per variable: what it is, how many rows have a valid value, its missing declarations and scale, a table of response options (value labels and observed values together, with counts, percent of rows and which count as missing) when it has labels or at most 20 distinct values, summary statistics of valid values for numbers, and how it was made in plain language. The web page has a list of variables, headings and table captions; the Word version is written directly (no other program is needed) with real heading styles, table header rows that repeat on each page, table titles and a document title. Word on the build computer opens it and reports the headings, the repeating header rows and the table titles.

32. **The Prism Survey link (Jason, 2026-12-08: both).** Prism Codebook reads the scale definitions Prism Survey saves now (`.pscale`, format version 1; a newer version is refused whole) and will read the Prism Survey data format when it exists. A scale is brought in as ordinary steps, so it shows in the recipe, replays on the next wave and exports to R: value labels from the response points, membership of the scale and of each subscale, reverse coding of the confirmed reversed items (with the scale's own recode table when it has one), and the subscale and total scores with the scale's sum or mean.
33. **Matching items to columns** is suggested and then checked by the person: a numeric column whose label is the item's wording comes first, then a column named with a common stem and the item number (`trust_2`, `trust2`, `trust.2`). A stem that matches the scale's short name is preferred when several fit.
34. **Defaults for a linked scale.** Reversed items are written into new variables ending `_r`, so the answers as given stay in the data; changing the items in place is an option. Items Prism Survey only suggested reversing are not reversed unless the person says so, and the plan names them. A score needs every one of its items answered unless the person sets a smaller share; the count is rounded up, so 80% of 5 items is 4. The steps run on a copy first and are added together, as one recipe version, or not at all.
35. **The PDF codebook (Jason, 2026-12-08).** Prism Codebook writes the accessible PDF itself: a tagged PDF with a structure tree, headings, lists, tables with header cells, a table of contents with links, bookmarks, a document title and language. It uses the standard Helvetica and Courier fonts, which are not embedded; see the question below.

## Questions for Jason

- **A font for the PDF codebook.** Without an embedded font the PDF shows only the characters of the Western European character set; other characters (Greek, Cyrillic, most symbols) print as a question mark, and the export says which ones. Strict PDF/UA conformance also requires embedded fonts. The choices are: (a) embed a font under the SIL Open Font License, as PDF Remediator does with Noto Sans (the licence allows bundling; it is not on this project's list of permissive licences, so it needs your approval); (b) embed a font already installed on the user's computer at export time (no font ships, but the output then depends on the computer); or (c) keep the standard fonts.

## Known limits

- Excel files are read; Excel is written as a dataset with Variables and Value labels sheets, but formulas and formatting in a source workbook are not kept.
- SPSS files from a big-endian computer are read; files are always written little-endian.
- Names in free text are found only where a sentence introduces them or a title precedes them; a name standing alone ("Thanks, Jordan" is found, "Jordan was helpful" is not) needs a person's eye.
