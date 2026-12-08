# Prism Codebook: graphics and interface brief

Written 2026-12-08 for the designer of the graphics. The proposal made from it was adopted the same day with app-icon direction 02, Graphite tile (decision 63 in `docs/DECISIONS.md`; the proposal's notes are in `design-specification.md` beside this file).

## About the program

Prism Codebook needs a final app icon, a set of about 30 small interface icons and a proposed look for its main screens. It is a desktop program for Windows and Mac in the Prism suite of research tools. Researchers use it to prepare survey data before analysis: it imports a raw data file (CSV, Excel, SPSS or Stata), documents every variable, applies cleaning and scoring steps without changing the original file, and exports a clean dataset, a data dictionary and a recipe that repeats every step on the next wave of data.

The users are graduate students, faculty and research staff. They work for hours in dense tables and care about trust and clarity more than decoration. The tone should be calm, precise and academic, never playful or sales-like.

It runs fully offline, so every graphic ships inside the program. Nothing may be loaded from the web.

## Deliverables

| Item | Format | Sizes | Notes |
| --- | --- | --- | --- |
| App icon | SVG master, plus PNG | 1024, 512, 256, 128, 64, 48, 32, 16 px | Square canvas; must read clearly at 16 px. The build tools make the Windows .ico and Mac .icns from the 1024 px PNG. |
| App icon, small-size version | SVG | 16 and 32 px | A simplified drawing if the full icon turns to mush at small sizes. |
| Interface icons (list below) | One SVG per icon | 16 px grid, also clear at 20 and 24 px | Single colour drawn with `currentColor`, so the program can tint them for light and dark modes. Outline style, 1.5 px stroke, rounded joins. |
| Variable type badges | SVG | 16 px | Three small badges: number, text, date (see the icon list). |
| Empty-state illustrations | SVG | About 240 x 160 px | Optional. Two or three simple line drawings for the start screen and empty lists. |
| Screen mock-ups | PNG | 1440 x 900 px, light and dark | The screens listed below. |

Please name files in lowercase with hyphens, matching the names in the icon table (for example `step-recode.svg`). SVGs must be plain: no embedded fonts, no raster images inside, no scripts, no external links.

## App icon

The icon should show an open codebook whose right-hand page is a small data grid, drawn with the Prism suite's gradients. The current placeholder already uses that idea; the final version should keep it and refine it.

- **Placeholder today:** two open book pages outlined in the cool gradient, three text lines on the left page in the warm gradient, and a grid of six rounded cells on the right page, one cell in the cool gradient. It is outlines only, on a transparent background.
- **Cool gradient (suite colour, top-left to bottom-right):** #04F3EC, #00B8FF, #285BFC, #713CF5, #EF00D9.
- **Warm gradient (accent):** #FFF36E, #FFC235, #FF8B62, #E72DF2.
- **Family look:** the other Prism tools (survey builder, reference manager, statistics, transcription, qualitative analysis) share these gradients on simple line drawings. Codebook should sit beside them as a sibling, not stand apart.
- **Must work** on white and on dark grey (#17191D) backgrounds, in the Windows taskbar at 16 to 32 px and in the Mac Dock at 128 px and up. A rounded-square tile behind the drawing is fine if it helps the icon read on both backgrounds.
- **Avoid:** text or letters in the icon, a spreadsheet look that could pass for another company's product, 3D effects and photographic detail.

Please offer two or three directions before refining one.

## Interface icons

The program needs these 34 icons. Every icon appears next to a text label and is never the only way to tell what something does, so clarity matters more than cleverness.

| File name | Where it is used | What it should suggest |
| --- | --- | --- |
| `tab-data` | Data tab | A grid of rows and columns |
| `tab-recipe` | Recipe tab (the list of steps) | A numbered list or a recipe card |
| `tab-profile` | Profile tab (statistics for each variable) | A small bar chart |
| `tab-waves` | Waves tab (several data collections over time) | Stacked layers or three repeated pages |
| `tab-export` | Export tab | An arrow leaving a box |
| `tab-share` | Share tab (a masked copy safe to share) | A document with a shield or blurred lines |
| `tab-replay` | Replay tab (run the recipe on a new file) | A circular arrow over a page |
| `type-number` | Badge for a numeric variable (shows "#" today) | A hash mark or 1-2-3 |
| `type-text` | Badge for a text variable (shows "A" today) | A letter shape or text lines |
| `type-date` | Badge for a date variable (shows "D" today) | A small calendar |
| `project-new` | Start screen: new project from a data file | A page with a plus |
| `project-open` | Start screen: open a project | An open folder |
| `file-add` | Add a file to merge | A page with a plus and a link |
| `source-locked` | The original file is stored read-only | A page with a lock |
| `step-missing` | Set missing values | An empty cell with a dot or a dash |
| `step-reverse` | Reverse code | Two opposing arrows |
| `step-score` | Scale score | A sum sign over items |
| `step-recode` | Recode values | One value turning into another (arrow between two boxes) |
| `step-compute` | Compute a variable | A function sign, f(x) |
| `step-flag` | Flag rows by rule and the three quality flags | A small flag |
| `step-exclude` | Exclude flagged rows | A row with a minus or a strike |
| `step-stack` | Stack and unstack (reshape) | Columns turning into rows |
| `step-merge` | Merge columns from another file | Two tables joining |
| `step-label` | Rename, relabel, value labels | A tag or label |
| `step-convert` | Convert between number and text | Two-way arrow between "#" and "A" |
| `preview` | Preview a step (changes nothing) | An eye |
| `apply` | Apply a step | A check mark in a circle |
| `remove` | Remove a step | A trash can or a minus |
| `template` | Dictionary template (describe many variables at once) | A stencil or a page with a dashed grid |
| `adopt` | Take steps from another project | Steps moving from one page to another |
| `compare` | Compare waves | Two columns side by side with a balance |
| `status-ok` | Success message | A check mark |
| `status-warn` | Warning, such as unmatched rows | A triangle with "!" |
| `status-error` | A step that cannot be applied | A circle with "x" |

## Screens to mock up

The main window has a fixed layout that the mock-ups should keep: a header bar, a row of tabs, a variable list on the left, a data grid in the centre with a step builder above it, and a details panel for the selected variable on the right.

1. **Start screen.** Program name, one line on what it does, three buttons (new project from a data file, open a project, replay a recipe on a new file) and the note "Everything stays on this computer."
2. **Import screen.** A summary of the file (rows, columns, separator, encoding), then a table of columns where the user confirms each one's type, level and identifier role, with a short reason per column (such as "Values have leading zeros, so they are kept as text identifiers").
3. **Data tab, the main working screen.**
   - Header: project name, file name, row and variable counts, recipe version, and buttons for Replay, Open and New.
   - Left: a search box and a list of 15 to 500 variables, each with a tick box and a type badge.
   - Centre top: the step builder, with a step-type menu, a variable picker, the step's fields, and Preview and Apply buttons. After a preview it shows a summary, counts and a before-and-after table.
   - Centre: the data grid, which must handle 500 columns and 100,000 rows. Declared missing codes (such as 99) have an amber cell background; empty (system-missing) cells have a grey background. A legend at the bottom explains both.
   - Right: the selected variable's ID, names, type, missing values and history, then a small frequency bar chart.
4. **Recipe tab.** A numbered list of steps, each with a one-line plain-language summary and an optional note, plus version history.
5. **Profile tab.** Counts, mean, SD, range and quality warnings for every variable, as compact tables with small charts.
6. **Waves tab.** A list of data waves and a comparison table with one row per variable and one column group per wave.
7. **Export and Share tabs.** Choices of output (clean dataset, dictionary, codebook, R script, SPSS, Excel and Stata files), and the masking options for a shareable copy.

Please show the Data tab in both light and dark mode. The others can be light only.

Screenshots of the current screens are available on request; they work but have had no visual design yet.

## Suggestions for the look

The aim is a quiet, dense working tool: the data is the hero, and the Prism gradients appear only in small accents. These are suggestions, so propose something better where you see it.

- **Keep the gradients small.** Use them in the icon, a thin line under the header or the active tab, and the start screen. Never put them behind text or across tables.
- **Start from the current colours.** Today the program uses one accent blue (#3B4FC4 light, #8D9BFF dark), white and #F6F7F9 panels, #1B1F24 text and #D4D8DE lines. Dark mode uses #17191D and #20232A. Please propose a refined palette with values for both modes.
- **Keep the status colours distinct.** Amber is for declared missing values and warnings, grey for empty cells, red for errors and green for success. They must stay tellable apart for people with colour blindness, so pair each colour with an icon or text.
- **Use the system fonts.** That means Segoe UI on Windows and San Francisco on Mac, with a monospaced font for variable names and formulas. No fonts may be downloaded. If you suggest a bundled font, it must be under the Apache 2.0 or SIL Open Font licence.
- **Plan for dense tables.** The base size is 14 px, and grid rows are about 24 px tall. Show how numbers align right, text aligns left, and how headers stay readable with 500 columns.
- **Meet WCAG 2.2 AA.** Text contrast must be at least 4.5:1, with a clearly visible keyboard focus ring on every control. Every action must also work by keyboard, and every chart needs a text alternative.
- **Keep the tone calm.** No illustrations of people, mascots, confetti or marketing phrasing. Messages are plain sentences such as "179 of 200 rows found a match."
- **Show these states:** a step preview (before-and-after table), a step that cannot be applied (red message with the reason), a warning (amber) and an empty list.

## Rules for all graphics

All graphics must be original work that can ship under the program's Apache 2.0 licence.

- **No borrowed artwork.** Do not trace or imitate any other company's logo, icons or screens. Do not use icons from a commercial icon set unless its licence is MIT, Apache 2.0, ISC or SIL Open Font.
- **No product names or comparisons.** The graphics and mock-ups must not name or show other software products. File-format names such as SPSS, Excel, Stata and CSV are fine.
- **No real data.** Mock-up tables use made-up survey data: IDs such as 0001, items such as trust_1 to trust_5, sat_1 to sat_4, age and gender, and values from 1 to 5 with 99 for "Prefer not to answer".
- **No em dashes** in any text in the mock-ups.
- **Hand over editable sources.** Every icon and illustration comes as a clean SVG, and colours are listed as hex values.
