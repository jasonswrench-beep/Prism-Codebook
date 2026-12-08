# Testing still to do

Checks that the automatic tests do not cover, for Jason or a later session.

## Needs a person

- [ ] Start the window with `RUN PRISM CODEBOOK.bat` and walk through import, a few steps, export and a replay with the files in `tests/fixtures`. The screens were tried in a browser through the development bridge; the window itself was compiled but not yet opened.
- [ ] Use every screen with the keyboard only, and with NVDA: the import table, the variable list, the grid (arrow keys, Home, End, Page Up and Page Down), the step builder, the replay decisions and the loss confirmation.
- [ ] Check the dictionary web page, the cleaning report and the PDF codebook (headings, tables, bookmarks and the linked list of variables) with a screen reader.
- [ ] Open an SPSS file written here in SPSS: labels, missing codes and ranges, measurement levels, dates and the custom attributes.
- [x] Open a Stata file written here in Stata (Stata 19 SE, 2026-12-08): `describe`, `label list`, `codebook`, `char list` and `tabulate` show the types, labels, `.a` codes and characteristics, and `export delimited` gives the canonical CSV's values. Repeat with `PRISMCODEBOOK_STATA` set to the Stata executable and `cargo test -p prismcodebook-api stata_opens -- --ignored`.
- [ ] Open a Stata file written here in Stata 14 to 18, which read format 118 too.
- [ ] Open an Excel file written here: the Data, Variables and Value labels sheets.
- [ ] Link a real scale saved by Prism Survey (not only the synthetic `tests/fixtures/trust.pscale`), including one with a recode table, a semantic differential and items only suggested for reversal, and check the plan against the scale's published scoring.

## Needs software not on the build computer

- [ ] Install R and run `cargo test -p prismcodebook-api r_export`: with `Rscript` on the path the test runs the exported R script on the synthetic survey and compares every value with the canonical CSV.
- [ ] Compare profile statistics and scale scores with R directly (the acceptance test uses an independent computation instead). A script would read the canonical CSV and the sidecar dictionary, set the declared codes to NA, and compare mean, sd, quantile type 7 and the scale scores.
- [ ] Install R and the haven package and run `cargo test -p prismcodebook-api stata_round_trip`: the R export of a project made from a `.dta` file reads it with `haven::read_dta`, puts the declared codes back from `.a`, and must give the canonical CSV's values.
- [ ] Read `.dta` files written by programs other than Stata, real files written on a big-endian computer (only synthetic ones were tried), files with more than 32,767 variables (format 119), and files with `%tC` date-times.
- [ ] Read `.sav` files written by other programs beyond the reference files already tried, especially files with very long strings, multiple-response sets and `.zsav` compression. Set `PRISMCODEBOOK_EXTERNAL_SAV` to a folder of them and run `cargo test -p prismcodebook-io -- --ignored`.

## Larger files

- [ ] Import and scroll a file of 100,000 rows and 500 columns; time the import, a step preview and the canonical CSV export.
  - Timed from the command line on a synthetic 100 MB CSV of that size (release build, this PC): preview 7.4 s, creating the project 15.2 s, opening it 6.6 s. Inside the import, parsing takes 1.5 s, guessing the column types 0.65 s, building the dataset 0.25 s and writing the canonical CSV 1.0 s. `cargo run --release -p prismcodebook-io --example time_read -- <file.csv>` prints these stages for any CSV.
  - Still to do by hand: scrolling in the window, and a step preview on a file this size.
