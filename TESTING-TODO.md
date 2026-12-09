# Testing still to do

Checks that the automatic tests do not cover, for Jason or a later session.

## Needs a person

- [ ] Start the window with `RUN PRISM CODEBOOK.bat` and walk through import, a few steps, export and a replay with the files in `tests/fixtures`. The screens were tried in a browser through the development bridge; the window itself was compiled but not yet opened.
- [ ] Use every screen with the keyboard only, and with NVDA: the import table, the variable list, the grid (arrow keys, Home, End, Page Up and Page Down), the step builder, the replay decisions and the loss confirmation.
- [ ] Check the dictionary web page, the cleaning report and the PDF codebook (headings, tables, bookmarks and the linked list of variables) with a screen reader.
- [ ] Open an SPSS file written here in SPSS: labels, missing codes and ranges, measurement levels, dates and the custom attributes. R's haven package, which reads SPSS files with its own code, already gives back every value, label, value label, declared code and range of the round-trip test file (`cargo test -p prismcodebook-api --test round_trips`, 2026-12-08).
- [x] Open a Stata file written here in Stata (Stata 19 SE, 2026-12-08): `describe`, `label list`, `codebook`, `char list` and `tabulate` show the types, labels, `.a` codes and characteristics (with `prismcodebook_scales` and `prismcodebook_reversed`, rerun the same day after scale membership was added), and `export delimited` gives the canonical CSV's values. Repeat with `PRISMCODEBOOK_STATA` set to the Stata executable and `cargo test -p prismcodebook-api stata_opens -- --ignored`. Rerun on 2026-12-08 (passes), and the round-trip test file opened in Stata 19 SE the same day: `export delimited` gives every value of the canonical CSV, trailing spaces and line breaks included, with 99 and 999 as `.a`.
- [ ] Open a Stata file written here in Stata 14 to 18, which read format 118 too.
- [ ] Open an Excel file written here: the Data, Variables and Value labels sheets. R's readxl reads the Data sheet with the same values as the canonical CSV, and Prism Codebook reads all three sheets back (2026-12-08).
- [ ] Make a shareable copy from a realistic synthetic file with addresses, dates of birth and free text, and read the masking record and disclosure review as a data steward would: are the suggestions sensible, is anything missed, and is the wording clear?
- [ ] Stack, unstack and merge on the screens. Tried in a browser through the development bridge (2026-12-08) on `wave1.csv`: a merge of a synthetic site file on RespondentID (179 rows matched, 21 flagged, 3 keys in the file matched no row), stacking two groups at once (trust and sat, 200 rows became 800, values checked against the file) and an unstack, which rightly refused because the test file repeats a respondent's whole row. This found and fixed three faults: the unstack form ignored the index values it showed until they were typed again, the header said "800 of 200 rows" after stacking, and a reshape's preview said "0 rows affected, 0 values changed". Still to try: a merge with a second key, a merge file in Excel, and an unstack that runs.
- [ ] Waves on the screen with realistic waves: tried in a browser through the development bridge (2026-12-08) with wave 1 and the 1 to 7 wave 2: the list, "What changed since?", the comparison table and the combined file. Still to try: renaming a wave, bringing a wave up to date, a combined file that needs confirming, and the comparison table with a few hundred variables.
- [ ] Take steps from another project on the screen (Recipe tab; the plan and its reasons were seen in a browser on 2026-12-08): from a project folder and from a recipe file, with a variable to choose, a step unticked and a step left out. The commands are covered by the acceptance test, which also checks that the values equal a replay of the same recipe.
- [ ] Use a dictionary template on the screen (Recipe tab). Tried in a browser through the development bridge (2026-12-08): a CSV template with a `*` row, a rename and a part that does not fit showed its plan and added 7 steps as one recipe version. Still to try: save the current dictionary as a template, edit it in a spreadsheet with a `*` row and a few renames, read it back as CSV and as Excel, and use another project's dictionary `.json`. The commands are covered by the acceptance test.
- [ ] Link a real scale saved by Prism Survey (not only the synthetic `tests/fixtures/trust.pscale`), including one with a recode table, a semantic differential and items only suggested for reversal, and check the plan against the scale's published scoring.

- [ ] Look at the new app icon (direction 02, Graphite tile) in the Windows taskbar, the Start menu and the installer at 16, 24, 32 and 48 px, and check the new colours and icons on every screen in light and dark mode. The Data and Recipe tabs and the start screen were checked in a browser on 2026-12-08; after the change to the suite's colours (decision 64), the import screen and every tab were checked in a browser the same day (Export in light and dark mode), but not yet in the window. Try Export selected in the window, where the folder is chosen with the system dialog.

## Needs a Mac

- [ ] Double-click `mac/Test Prism Codebook.command` on a Mac: the engine's tests, the interface build, the window's build and the licence list.
- [ ] Double-click `mac/Open Prism Codebook.command` and walk through import, steps, export, a replay and the Waves tab; check that the file pickers, the font list for the PDF codebook (Mac font folders) and the PDF itself work.
- [ ] Add the four signing secrets to this repository and run the Mac installer workflow (Actions, Mac installer, Run workflow) from a release tag; open the `.dmg` on a Mac that has never seen the program.

## Needs software not on the build computer

- [x] Run the exported R script with R 4.6.1 (`PRISMCODEBOOK_RSCRIPT` set to its `Rscript.exe`, since R is not on the path): `r_export_repeats_every_step` and `merge_stack_and_unstack_keep_every_row_accounted_for` both compare every value with the canonical CSV and pass.
- [x] Compare profile statistics and scale scores with R directly (R 4.6.1, 2026-12-08): `profile_counts_and_scale_scores_match_r` runs an R script written by hand on the synthetic survey and finds 197 numbers (valid, declared-missing and system-missing counts, mean, SD, type 7 quartiles, minimum, maximum and frequencies) and every row of both scale scores, including rows with too few answered items, equal to within 1e-12.
- [x] Run the R export of a project made from a `.dta` file (`stata_round_trip`, R 4.6.1 with haven 2.5.5): it reads the file with `haven::read_dta`, puts the declared codes back from `.a`, and gives the canonical CSV's values.
- [ ] Read `.dta` files written by programs other than Stata, real files written on a big-endian computer (only synthetic ones were tried), files with more than 32,767 variables (format 119), and files with `%tC` date-times.
- [ ] Read `.sav` files written by other programs beyond the reference files already tried, especially files with very long strings, multiple-response sets and `.zsav` compression. Set `PRISMCODEBOOK_EXTERNAL_SAV` to a folder of them and run `cargo test -p prismcodebook-io -- --ignored`.

## Larger files

- [ ] Import and scroll a file of 100,000 rows and 500 columns; time the import, a step preview and the canonical CSV export.
  - Timed from the command line on a synthetic 100 MB CSV of that size (release build, this PC): preview 7.4 s, creating the project 15.2 s, opening it 6.6 s. Inside the import, parsing takes 1.5 s, guessing the column types 0.65 s, building the dataset 0.25 s and writing the canonical CSV 1.0 s. `cargo run --release -p prismcodebook-io --example time_read -- <file.csv>` prints these stages for any CSV.
  - Timed again through the command layer on 2026-12-08 after three speed-ups (a new project reuses the table it was made from instead of reading the file twice; a large table is freed in the background; the file profile summarizes variables on every core and finds duplicate rows by hashing): the import preview 3.1 s, creating the project 3.7 s, a page of the grid 0.01 s, previewing a step 0.3 s and applying it 0.5 s (missing codes on 20 variables, a scale score of 10 items, a flag by rule), the profile of one variable 0.01 s, the file profile 1.3 s (was 5.9 s) and the canonical CSV 1.1 s. `cargo run --release -p prismcodebook-api --example time_steps -- <data file> <new folder>` repeats these.
  - Still to do by hand: scrolling in the window on a file this size.

## Prism Statistics

- [ ] Prism Codebook's files read in Prism Statistics. Checked on 2026-12-08 with its engine as changed that day (its readers now know Prism Codebook's files), reading the round-trip test file's exports. Every file opens with all rows and variables, and the numbers and dates are right.
  - CSV with its dictionary beside it, and Excel: everything is kept. Identifiers stay text (`0007`), text keeps its spaces, and labels, levels, value labels and missing codes and ranges come across; the workbook opens at its Data sheet without asking which sheet.
  - Stata: the codes written as `.a` come back as the numbers they stand for, declared missing and labelled. The missing range (900 to 998 on `income`) is not there, as the export's list of losses says.
  - SPSS: everything is kept except the trailing spaces the export's losses name.
  - A missing code on a text variable (`n/a` on `city`): Prism Statistics declares missing values on numbers only, so from 2026-12-09 it makes the cells holding the code empty (missing), and its opening message names the code and counts the cells (Jason, 2026-12-09: blank them). It has asked for text missing codes in the shared project format.
  - Still to check by hand: opening each file in the Prism Statistics window.
