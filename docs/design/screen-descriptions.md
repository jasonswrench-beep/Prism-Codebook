# Screen descriptions

These are text alternatives for the static visual proposals. Interactive behaviour remains to be implemented.

## Start

File: `start-light.png`

Three local actions: create a project from a data file, open a project, or replay a recipe. The empty recent-project list explains what to do next. The privacy note says that everything stays on this computer.

## Import

File: `import-light.png`

A 200-row, 15-column CSV is read with comma separators and UTF-8 encoding. The table exposes type, measurement level, identifier role and the reason for each inference. Leading zeros keep respondent_id as text.

## Data: preview, light

File: `data-preview-light.png`

The workspace has a variable navigator on the left, a step builder and data grid in the centre, and variable details on the right. Reverse-code preview shows 190 valid source values; six declared missing codes and four empty cells become ten empty derived cells. The source is retained. The focus ring is visible on Preview.

## Data: preview, dark

File: `data-preview-dark.png`

The same layout and data use a graphite background and pale blue accent. Amber declared codes and grey empty cells retain symbols and text. The selected variable, action button and focus ring remain distinguishable.

## Data: blocking error

File: `data-error-light.png`

The proposed output name trust_3 conflicts with an existing variable. The output field and message use red plus an error symbol. The message asks for a new name, Apply is disabled, and the data and recipe remain unchanged.

## Data: merge warning

File: `data-warning-light.png`

A separate merge preview reports 179 matches among 200 source rows. Twenty-one rows would have empty values in the added columns. All original rows are retained, and the message recommends reviewing unmatched IDs.

## Recipe

File: `recipe-light.png`

Three numbered steps declare missing codes, reverse trust_3 and compute trust_mean. Each has a summary and note. The score requires four of five valid responses. Version history shows v2 through v4.

## Recipe: empty list

File: `recipe-empty-light.png`

The centre shows an original line drawing, No steps yet, and a labelled action leading to Data. This is the imported v1 state. No missing codes are declared yet, so 99 is still a valid raw value in the frequency table.

## Profile

File: `profile-light.png`

All 17 variables appear in the compact table. Numeric variables show valid, declared-missing and empty counts, mean, sample SD, range and a small distribution. Text and date variables use n/a for numeric statistics and expose a table alternative. Three quality checks cover missing codes, short completion times and repeated patterns.

## Waves

File: `waves-light.png`

Wave 1 contains 200 rows and Wave 2 contains 198. Comparison columns show types and levels side by side. Two warnings identify a different level for trust_3 and an absent sat_4. Comparison does not alter data.

## Export

File: `export-light.png`

Select CSV, Excel, SPSS or Stata data outputs and dictionary, codebook, recipe or R-script outputs. The example selects four files for 200 rows, 17 variables and recipe v4. A local destination is explicit.

## Share

File: `share-light.png`

A separate masked copy replaces respondent IDs, bands ages, reduces date precision and excludes gender. Three preview rows show the effect. The interface asks users to review small groups and unusual combinations before sharing. No file is transmitted.

## Replay

File: `replay-light.png`

The saved three-step recipe is ready, but a new input file has not been chosen. An original line illustration and labelled button invite the user to choose a file. Run recipe remains disabled until compatibility checks can run.

## Frequency charts

For trust_3 after declaration of missing codes: 1 = 20; 2 = 45; 3 = 43; 4 = 59; 5 = 23. There are 190 valid responses, six declared codes and four empty cells. All variable frequencies are available in `source/frequency-tables.csv`.
