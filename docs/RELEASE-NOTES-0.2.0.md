# Prism Codebook 0.2.0

Prism Codebook cleans and documents survey data, and keeps every step so it can be repeated. 0.2.0 reads question text in more survey exports, adds notes to variables, and fixes what turned up while the program was used to write a book.

## Check in projects you have

- **Question text counted as a respondent.** 0.1.2 and earlier recognized the row of question text under the names only when a row of import IDs followed it. Without the import IDs, the question text was read as the first respondent, and columns of numbers could be read as text. A project made that way still reads its file as before, so if its first row is question text, import the file again.

## New in 0.2.0

- **Rows above the data.** The program now finds question text without import IDs and makes it into labels. You can also say which rows are above the data when you import a CSV file.
- **Write a note.** A new step that adds notes to a variable, for the dictionary and the codebook. It changes no value.
- **Exclude flagged rows straight away.** Every flag can add the exclusion as a second step, so either can still be changed or undone alone.
- **Scales from Prism Survey 1.2.0.** The names of the items' columns, and how many items must be answered for a score, are read from the scale file. You can change both.

## Fixed in 0.2.0

- **Share.** Answers to a scale are no longer suggested as details that could identify someone because of their wording ("I feel at home on this team"), once the scale is linked or its items have the same response labels. The disclosure review says how many combinations hold a missing value, and what a count of complete rows gives. The suggestions are a starting point, so check them against what you know about the people in your data.
- **Exports to SPSS and Stata** no longer warn about notes, variable IDs and explanations, which the dictionary beside the file keeps.
- **Previews and cutoffs** show at most 4 decimals for most numbers. The data keep every digit.
- **The message after writing a shareable copy** no longer breaks into columns.

## Sharing projects with earlier versions

Projects you have open as before. A project or recipe that uses **Write a note**, has question text without import IDs, or names its rows above the data cannot be opened in 0.1.2 or earlier, which say to update Prism Codebook. All others still can.
