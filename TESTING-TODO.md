# Testing still to do

Checks that the automatic tests do not cover, for Jason or a later session.

## Needs a person

- [ ] Start the window with `RUN PRISM CODEBOOK.bat` and walk through import, a few steps, export and a replay with the files in `tests/fixtures`. The screens were tried in a browser through the development bridge; the window itself was compiled but not yet opened.
- [ ] Use every screen with the keyboard only, and with NVDA: the import table, the variable list, the grid (arrow keys, Home, End, Page Up and Page Down), the step builder, the replay decisions and the loss confirmation.
- [ ] Check the dictionary web page, the cleaning report and the PDF codebook (headings, tables, bookmarks and the linked list of variables) with a screen reader.
- [ ] Open an SPSS file written here in SPSS: labels, missing codes and ranges, measurement levels, dates and the custom attributes.
- [ ] Open an Excel file written here: the Data, Variables and Value labels sheets.
- [ ] Make a shareable copy from a realistic synthetic file with addresses, dates of birth and free text, and read the masking record and disclosure review as a data steward would: are the suggestions sensible, is anything missed, and is the wording clear?
- [ ] Stack, unstack and merge on the screens: the step builder's three forms were type-checked and built but not yet used in the window or the browser. Try a merge with a second key, a merge file in Excel, and stacking two groups at once.
- [ ] Link a real scale saved by Prism Survey (not only the synthetic `tests/fixtures/trust.pscale`), including one with a recode table, a semantic differential and items only suggested for reversal, and check the plan against the scale's published scoring.

## Needs software not on the build computer

- [x] Run the exported R script with R 4.6.1 (`PRISMCODEBOOK_RSCRIPT` set to its `Rscript.exe`, since R is not on the path): `r_export_repeats_every_step` and `merge_stack_and_unstack_keep_every_row_accounted_for` both compare every value with the canonical CSV and pass.
- [ ] Compare profile statistics and scale scores with R directly (the acceptance test uses an independent computation instead). A script would read the canonical CSV and the sidecar dictionary, set the declared codes to NA, and compare mean, sd, quantile type 7 and the scale scores.
- [ ] Read `.sav` files written by other programs beyond the reference files already tried, especially files with very long strings, multiple-response sets and `.zsav` compression. Set `PRISMCODEBOOK_EXTERNAL_SAV` to a folder of them and run `cargo test -p prismcodebook-io -- --ignored`.

## Larger files

- [ ] Import and scroll a file of 100,000 rows and 500 columns; time the import, a step preview and the canonical CSV export.
  - Timed from the command line on a synthetic 100 MB CSV of that size (release build, this PC): preview 7.4 s, creating the project 15.2 s, opening it 6.6 s. Inside the import, parsing takes 1.5 s, guessing the column types 0.65 s, building the dataset 0.25 s and writing the canonical CSV 1.0 s. `cargo run --release -p prismcodebook-io --example time_read -- <file.csv>` prints these stages for any CSV.
  - Still to do by hand: scrolling in the window, and a step preview on a file this size.
