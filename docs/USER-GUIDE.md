# Prism Codebook user guide

Prism Codebook prepares survey and other quantitative data for analysis. You bring in a raw data file, describe its variables, and apply cleaning and scoring steps. The program keeps the original file unchanged, records every step in a **recipe**, and can run the same recipe on the next wave of data. You take out a clean dataset, a codebook and a record of how each value came about.

This guide follows the program as it is today. What is not there yet is listed at the end.

An illustrated version, with a picture of each screen, is in [`docs/illustrated-guide`](illustrated-guide/README.md): the [User Guide](illustrated-guide/Prism%20Codebook%20User%20Guide.pdf) and a one-page-per-task [Quick Start](illustrated-guide/Prism%20Codebook%20Quick%20Start.pdf).

## Contents

1. [Before you start](#before-you-start)
2. [A first project, step by step](#a-first-project-step-by-step)
3. [Importing a data file](#importing-a-data-file)
4. [The Data tab](#the-data-tab)
5. [Adding a step](#adding-a-step)
6. [Every step and what it does](#every-step-and-what-it-does)
7. [Missing values](#missing-values)
8. [Rules and formulas](#rules-and-formulas)
9. [The Recipe tab](#the-recipe-tab)
10. [Describing many variables at once](#describing-many-variables-at-once)
11. [Using a Prism Survey scale](#using-a-prism-survey-scale)
12. [Using steps from another project](#using-steps-from-another-project)
13. [The Profile tab](#the-profile-tab)
14. [Replaying the recipe on a new file](#replaying-the-recipe-on-a-new-file)
15. [Comparing waves](#comparing-waves)
16. [Exporting](#exporting)
17. [Making a shareable copy](#making-a-shareable-copy)
18. [The keyboard](#the-keyboard)
19. [When something stops](#when-something-stops)
20. [What is not there yet](#what-is-not-there-yet)

## Before you start

- **Starting the program.** If you have the Windows installer, run it, then open Prism Codebook from the Start menu. It installs for your Windows account only and needs no administrator. Without the installer, double-click `RUN PRISM CODEBOOK.bat` in the source folder. That needs Rust and Node.js, and the first start takes a few minutes.
- **A project is a folder.** It holds a copy of your data file, the recipe with all its earlier versions, and your exports. To move or back up a project, copy the whole folder.
- **The original is never changed.** The program copies your file into the project and makes the copy read-only. Each time the project opens, it checks that this copy is still the same.
- **There is no Save button.** A step is saved when you apply it. **Undo** at the top takes back the last change, even after you close the project and open it again.
- **Everything stays on your computer.** The program sends nothing anywhere.

A few words used throughout:

| Word | Meaning |
|---|---|
| Step | One recorded change, such as reversing three items |
| Recipe | All the steps in order. Each change to it makes a new version |
| Wave | One data file cleaned by the recipe, such as this year's survey |
| Declared missing | A code in the data that stands for no answer, such as 99 |
| System missing | A cell with no value at all, shown as ∅ |

## A first project, step by step

This exercise uses two made-up survey files that come with the source, `wave1.csv` and `wave2_renamed.csv` in `tests/fixtures`. They hold no real people. It takes about ten minutes.

**Make the project**

1. On the start screen choose **New project from a data file** and pick `wave1.csv`. The program finds 200 rows and 17 columns.
2. Look at the table of variables. `RespondentID` is kept as text because its values start with zeros (0001).
3. Type `Practice survey` as the name, choose a new or empty folder, and choose **Create project**.

**Say that 99 means no answer**

4. On the Data tab, find **Add a step** and choose **Set missing values**.
5. Tick `trust_1` to `trust_5` and `sat_1` to `sat_4`.
6. In **Missing codes** type `99 = Prefer not to answer`.
7. Choose **Preview**. It says that 92 values now count as declared missing, in 76 rows. Nothing has changed yet.
8. Choose **Apply step s1**.

**Label the answers**

9. Choose **Set value labels**, tick the same nine variables, and type `1 = Strongly disagree; 2 = Disagree; 3 = Neither; 4 = Agree; 5 = Strongly agree`. Preview and apply.

**Reverse the negatively worded items**

10. Choose **Reverse code** and tick only `trust_2`, `trust_4` and `sat_3`. The scale minimum and maximum should read 1 and 5.
11. Preview. It says that 400 values change and shows examples. Apply.

**Make a score**

12. Choose **Scale score** and tick the five trust items. Name it `trust`, label it `Trust (mean)`, and set **Fewest answered items** to 4.
13. Preview. It says that 14 rows answered too few items and get no score. Apply.

**Find and leave out very fast respondents**

14. Choose **Flag rows by rule**. Name the flag `speeder` and type the rule `duration_sec < 120`. The preview says that 7 rows are flagged and none is removed. Apply.
15. Choose **Exclude flagged rows** and pick `speeder`. The preview says that 200 rows become 193. Apply.

**Check and export**

16. Open the **Profile** tab. It reports one pair of identical rows, two repeated respondent IDs, and email addresses in `contact`.
17. Open the **Export** tab and choose **Export selected**. The data, its dictionary, a PDF codebook and the recipe are written to the project's `exports` folder.

**Run the same steps on the next wave**

18. Choose **Replay on a new wave** at the top and pick `wave2_renamed.csv`. The replay stops, because this file has no column called `trust_4`.
19. Under **Columns**, choose `trust4 (closest name)`. Every step now runs, and the result has 142 rows.
20. Choose **Accept: make this file the active source**. The **Waves** tab now shows both waves side by side.

## Importing a data file

Choose **New project from a data file** on the start screen, or **New** at the top of an open project.

**Files it reads:** CSV and other separated text (`.csv`, `.tsv`, `.txt`), Excel and OpenDocument workbooks (`.xlsx`, `.xls`, `.xlsm`, `.ods`), SPSS (`.sav`, `.zsav`) and Stata (`.dta`).

**How the file is read.** The program works out the separator, the character encoding and the row that holds the names. If names or accented letters look wrong, change these settings and choose **Read again**. Survey systems often put the question text, and sometimes a row of import IDs, under the names. The program looks for those rows and makes the question text into labels; **Rows above the data** changes what it found. For a workbook, choose the sheet. SPSS and Stata files need none of this.

**Confirm each variable.** Check the table before you go on:

- **Type** is Numeric, Text or Date. For a date, choose the format it is written in. Check this with care: 03/04/2026 can be March or April.
- **Level** is Nominal (categories), Ordinal (ordered categories) or Scale (amounts).
- **Identifier** marks a variable that names a respondent.
- **Reason** says why the program made its choice.

Then give the project a name and a new or empty folder, and choose **Create project**.

## The Data tab

This tab has the list of variables, the data, and the step builder.

- **Find a variable** with the filter box above the list.
- **Tick variables** in the list to use them in the next step. With none ticked, the step uses the variable you selected.
- **Select a variable** to see its description, what was done to it, and its counts and statistics.
- **In the data**, declared missing codes are marked, and ∅ is a cell with no value. Rest the pointer on ∅ to see the reason it is blank, if one is recorded.
- **Hide the step builder** gives the data more room.

You cannot type into the cells. Every change is a step, so that it can be explained and repeated.

## Adding a step

1. Choose a step under **Add a step**.
2. Tick the variables and fill in the settings.
3. If you like, write why in **Note for the recipe**. The note appears in the cleaning report.
4. Choose **Preview**. It shows how many rows and values change, examples of before and after, and any warnings. The data have not changed.
5. Choose **Apply step**. The step is added to the end of the recipe. You can [move it or change it](#the-recipe-tab) later.

If you change a setting after the preview, preview again before applying.

In lists such as value labels, a semicolon separates one entry from the next. To use a semicolon inside a label, write `\;`.

## Every step and what it does

### Answers and missing values

| Step | What it does |
|---|---|
| Set missing values | Says which codes, or which range of codes, stand for no answer |
| Mark skipped questions | Records why cells are blank, such as "Not asked: not employed" |
| Recode values | Changes values by rules, in place or into a new variable |
| Reverse code | Turns a response scale around, so that 1 becomes 5 |

**Recode rules** are written `1,2 -> 1; 3 -> 2; 4-5 -> 3`. Use `sysmis -> 0` to give blank cells a value. Say whether values that no rule matches are kept or become system missing. The choice to write into a new variable keeps the original answers beside the recoded ones.

**Reverse code** needs the lowest and highest value the scale *allows*, which may be wider than the values people chose. Missing values are left as they are.

### New variables

| Step | What it does |
|---|---|
| Scale score | The mean or sum of several items |
| Compute a variable | A formula, such as `mean(q1, q2, q3)` |
| Standardize or center | A z-score, or the value minus the mean |
| Split multiple response | Turns a "choose all that apply" answer into one yes or no variable per option |

**Scale score.** **Fewest answered items** decides who gets a score. With 4 of 5, a respondent who skipped one item is scored on the other four, and one who skipped two gets no score. The setting starts at all items. Take care with sums: someone who skipped an item gets a lower sum for that reason alone.

**Split multiple response** works on answers stored in one cell, such as `email;phone`. List the options in the order you want the new variables.

### Checking respondents

| Step | What it does |
|---|---|
| Flag rows by rule | Marks rows where a rule is true |
| Flag fast completion | Marks rows faster than a number of seconds, or than a fraction of the median time |
| Flag identical answers | Marks rows that gave the same answer to every chosen item |
| Flag failed attention check | Marks rows that did not give a correct answer |
| Exclude flagged rows | Leaves out the rows a flag marks |

A flag never removes anyone. It adds a variable that is 1 for marked rows. Look at those rows first, then use **Exclude flagged rows** if you decide to leave them out. The original file keeps every row. To do both at once, tick **Then exclude the flagged rows, as a second step** before you apply the flag.

A fraction of the median is worked out again for each new wave. A number of seconds stays the same.

### Shape and other files

| Step | What it does |
|---|---|
| Stack repeated variables into rows | Turns `sat_1`, `sat_2`, `sat_3` into three rows per respondent |
| Unstack rows into variables | Turns several rows per respondent into one |
| Merge columns from another file | Brings in columns by matching one or two keys, such as a respondent ID |

**Merge** keeps every row of your data. Rows with no match are flagged in `no_match`. If a key appears twice in the other file, the step stops unless you choose to repeat the row for each match.

**Unstack** leaves out variables that are neither identifiers nor carried. The preview names them.

### Descriptions

| Step | What it does |
|---|---|
| Set value labels | Gives values their meaning: `1 = Low; 2 = High`. Replaces the labels already there |
| Set scale membership | Records which scale an item belongs to and its lowest and highest response |
| Rename | Changes a variable's name. Earlier and later steps keep working |
| Relabel | Changes a variable's description |
| Write a note | Adds notes to a variable for the dictionary and the codebook. Each line is a note of its own, and an empty box removes them |
| Set measurement level | Nominal, ordinal or scale |
| Convert text to numeric | Reads text as numbers. It can stop at values that are not numbers, or make them system missing |
| Convert numeric to text | Writes numbers as text |

## Missing values

Prism Codebook keeps two kinds apart.

**Declared missing** is an answer that counts as no answer, such as 99 for "Prefer not to answer". Use **Set missing values**. The 99 stays in the data, with its meaning, and is left out of every score and statistic. If you do not declare it, 99 is averaged as a number.

**System missing** is a blank cell. Blanks are also left out of calculations. To record why they are blank, use **Mark skipped questions**:

- Give the reason, such as `Not asked: not employed`.
- Choose **Blanks in rows where a rule is true** and write the rule, such as `employed == 2`. Or choose **Every blank that has no reason yet**.
- Start with the specific rule and finish with the general one. A blank that has a reason keeps it.

This step changes no answers. If someone answered a question the rule says they skipped, the preview tells you. A row where the rule cannot be decided, because the answer it depends on is itself missing, is not marked.

The reasons appear in the data, the profile and the codebook. Exported data files show these cells as blank, without the reason.

## Rules and formulas

Rules (for flags and skipped questions) and formulas (for **Compute a variable**) use the same language.

| You want | You write |
|---|---|
| Arithmetic | `+ - * / ^` |
| Comparison | `==`, `!=`, `<`, `<=`, `>`, `>=` |
| Combining | `and`, `or`, `not`, with brackets: `age >= 18 and (region == 1 or region == 2)` |
| Text | `country == "Canada"` |
| A name with spaces | `` `Duration in seconds` < 120 `` |
| Across items | `mean(q1, q2, q3)`, also `sum`, `min`, `max` |
| How many were answered | `nvalid(q1, q2, q3)` |
| A choice | `if(age >= 18, 1, 0)` |
| Is it missing | `missing(age)` |
| A declared code itself | `value(q1) == 99` |
| Numbers | `round(x, 2)`, `floor`, `ceil`, `trunc`, `abs`, `sqrt`, `ln`, `log10`, `exp` |
| Words in text | `contains(comment, "refund")`, `len`, `lower`, `upper` |

Arithmetic or a comparison with a missing value gives a missing result. This is why `q1 == 99` finds nothing once 99 is declared missing, and why `value(q1) == 99` is there.

## The Recipe tab

This tab lists every step in order, with its settings, its result, your note and the date. Below the steps is the history of versions.

Steps run from top to bottom, so the order matters. For example, reversing must come before a score that uses the reversed items. A step keeps its number (s1, s2 and so on) wherever you move it, and a number is never used twice.

**Changing a step.** Choose **Change step**. The settings open where the step stands, with the variables as they were at that point. Make your change and choose **Preview**. It shows what the step now does and, under **The final data**, what changes once all the later steps have run again. Then choose **Save the change**. If a later step could not run any more, the program says which one, and nothing changes. You cannot turn a step into another kind of step. Remove it and add the other kind.

**Moving a step.** Choose **Move up** or **Move down**, or **Move to…** to pick a place. If the new order cannot work, such as leaving out flagged rows before the flag exists, the program says why. If the move would change the data, it shows how first, and you choose **Move it anyway** or **Leave it where it is**.

**Removing a step.** **Remove step** takes it out and runs the rest again. If a later step needs it, the program refuses and says which: remove the later step first.

**Notes.** **Add note** or **Edit note** explains a step.

**Undo and redo.** These buttons are at the top of every tab. They work on any change to the recipe: adding, changing, moving or removing a step, notes, templates and scales. The history keeps both the change and the undo, so the record stays complete. Undo does not touch files you exported, and it does not take back the decisions you made when you accepted a new wave.

## Describing many variables at once

Use a **dictionary template** when you have dozens of variables to label. It is a table you fill in with a spreadsheet program.

1. On the Recipe tab choose **Save the current dictionary as a template…**. You get a CSV with one row per variable.
2. Fill in the columns you need: New name, Label, Level, Value labels, Missing values.
3. Choose **Use a template…** and pick the file. The program lists the steps it would add and anything that does not fit.
4. Choose **Add these steps**.

How to write the cells:

- Value labels: `1 = Low; 5 = High`
- Missing values: `99 = Prefer not to answer; 900 to 999`
- An empty cell leaves that part as it is. `none` clears value labels or missing values.
- A name with `*` stands for many variables: `trust_*` is every variable whose name starts with `trust_`.

You can also choose a dictionary (`.json`) or an Excel file that another Prism Codebook project exported.

## Using a Prism Survey scale

If the scale was made in Prism Survey, its `.pscale` file already knows the wording, labels, reversed items and scoring.

1. On the Recipe tab choose **Link a scale…** and pick the file.
2. Check which column holds each item. Compare the wording, not only the number.
3. Choose whether reversed items go into new variables (named with `_r`) or change the items themselves.
4. Choose whether to add scores, and what percentage of a score's items must be answered. If the scale file says how many, that is filled in for you.
5. Read **What will be added**, then choose **Add these steps**.

If your data file was already reversed by the survey system, do not reverse it again.

## Using steps from another project

On the Recipe tab, under **Steps from another project**, choose **From a project…** or **From a recipe file…**.

Variables are matched by their original names. If one has another name here, choose it from the list. Each step is checked first, and a step that cannot run on your data is left out with the reason. Untick any you do not want, then choose the **Add** button.

## The Profile tab

The profile looks for things to check before you analyse or share. It changes nothing.

- Valid, missing and empty values for every variable, with means and ranges
- How many values each respondent is missing, and which variables tend to be missing together
- Values outside the response options you labelled, which are often typing errors or undeclared missing codes
- Identical rows and repeated respondent IDs
- Columns that may identify people, such as email addresses

The search for identifiers looks for common patterns. Finding nothing does not mean the data are anonymous.

## Replaying the recipe on a new file

A replay runs your recipe on another file with the same questions.

- **The next wave of this project:** choose **Replay on a new wave** at the top.
- **A new project from an existing recipe:** choose **Replay a recipe on a new file** on the start screen, or **Use a recipe from another project** on the Replay tab.

The replay stops when a step no longer fits, and shows what it expected and what it found:

| What happened | What to do |
|---|---|
| A column is missing or renamed | Choose the right column under **Columns**. The program suggests the closest name and never picks for you |
| A response scale changed, such as 1 to 5 becoming 1 to 7 | For reverse coding, enter the new minimum and maximum and choose **Update the step**. Only the items named in the stop move to the new scale; the step's other items stay on their own scale, and the screen says which is which |
| The step does not apply to this file | Write the reason and choose **Skip this step** |

If an item moved to a different response scale, think about whether its scores can still be compared with earlier waves. Updating the step reverses the item correctly, but it does not make the two scales equal. If an update puts an item on a new scale although all its values still fit the old one, the replay warns you, because reversing that item on the wrong scale would change every one of its values.

Nothing is kept until you choose **Accept**. Your decisions then become a new recipe version, and a report is saved in the project's `replays` folder. **Cancel the replay** leaves the project as it was.

## Comparing waves

The Waves tab lists every file in the project.

- **Each wave keeps the recipe version that cleaned it.** A change made for wave 2 does not change wave 1.
- **What changed since?** shows how the recipe has moved on since an earlier wave. You can then choose **Clean it with the current recipe** or keep the older version.
- **Rename** gives a wave a name, such as "Spring 2026".
- **The waves side by side** shows counts, means and shares for each variable, and marks variables whose definition differs.
- **Write one file with every wave…** stacks the waves into one CSV, with a variable that says which wave each row is from.

## Exporting

Tick what you need on the Export tab and choose **Export selected**.

| Choose | When you want |
|---|---|
| CSV and its dictionary | A file any program can read, and that can be checked byte for byte later |
| Excel, SPSS, Stata or R data | To analyse in that program |
| Codebook (PDF, Word or web page) | A document for readers: every variable, its answers and its counts |
| Data dictionary (table, `.json` or web page) | The variable descriptions on their own |
| Cleaning report | A step by step account for a methods section or appendix |
| Recipe | To repeat the steps on another file |
| R script | To repeat the steps in R without Prism Codebook |

- Files go to the project's `exports` folder unless you choose another. **A file of the same name is replaced.**
- Some formats cannot hold everything. The program lists what would be lost before it writes, and you choose **Write it anyway** or **Cancel**.
- If the PDF codebook has letters the standard font cannot show, choose a font from your computer on this tab.

## Making a shareable copy

The Share tab writes a separate copy with identifying details removed or masked. Your project stays as it is.

1. **Go through each variable.** The program suggests a choice and says why. Change it wherever you know better.

   | Choice | What it does |
   |---|---|
   | Keep | Leaves it as it is |
   | Remove | Leaves the variable out |
   | Replace with codes | Gives each identifier a code |
   | Top code, Bottom code | Limits very high or very low values |
   | Bands | Groups numbers, such as ages in tens |
   | Round | Rounds to the nearest 5, 10 and so on |
   | Shorten the date | Keeps the year, or the year and month |
   | Blank rare values | Blanks values held by only a few rows |

2. **Tick the quasi-identifiers.** These are details that do not name anyone alone but may do so together, such as age, postcode and job.
3. **Read the disclosure review.** It counts rows whose combination of these details is rare or unique, and lists open-text answers that someone should read. A missing value counts as a value of its own, and the review says how many combinations hold one.
4. **Choose Save the shareable copy.** The copy goes into the project's `shares` folder with a record of the masking and the review. You can add SPSS, Excel, Stata or R files.

If identifiers were replaced with codes, the list that links codes to people is saved separately in the project's `private` folder. **Never send that file, or the whole project folder, with the copy.**

Masking lowers the risk that someone is recognised. It does not remove it, and the review does not certify that data are anonymous. Follow the rules of your ethics board and of the place you are sending the data.

## The keyboard

| Where | Keys |
|---|---|
| Between tabs | Left and Right arrows, with a tab in focus |
| In the data | Arrows, Page Up, Page Down, Home, End, Ctrl+Home, Ctrl+End |
| Undo | Ctrl+Z. While you type in a box, it undoes your typing instead |
| Redo | Ctrl+Y or Ctrl+Shift+Z |
| Everywhere else | Tab to move, Space or Enter to choose |

**Dark mode** is a switch at the top. The program remembers it.

## When something stops

| What you see | What it means |
|---|---|
| "This step cannot be applied" | The settings do not fit the data. The message says why, and nothing has changed |
| **Apply step** is greyed out | Choose **Preview** first |
| A score is blank for many rows | They answered fewer items than **Fewest answered items** |
| A mean is far too high | A code such as 99 is probably not declared missing |
| A rule flags no one | It may compare with a declared missing code. Use `value(x)` |
| A step cannot be removed, changed or moved | A later step needs it as it is. The message names that step |
| "A replay of this recipe is in progress" | Accept or cancel the replay on the Replay tab, then change the recipe |
| The project will not open because its source changed | The copy in the `source` folder was altered. Restore it from a backup |

## What is not there yet

- A tested Mac version. The Mac installer is signed and notarized but has not yet been tried on a Mac.
- Formulas and formatting from Excel workbooks are not kept. Only the values are read.
- Stata files from Stata 7 and earlier are not read.
- Names of people inside open-text answers are found only in some sentences. Read open text yourself before you share it.
