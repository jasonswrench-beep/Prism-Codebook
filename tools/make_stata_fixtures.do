* Makes the synthetic Stata fixtures in tests/fixtures from tests/fixtures/wave1.csv (made by make_fixtures.py).
* Every value is made up; no real study data. Run from the tools folder:
*
*     cd <repository>/tools
*     do make_stata_fixtures.do
*
* or in batch: StataSE-64.exe /e do make_stata_fixtures.do (with tools as the working directory).
*
* Files:
*     wave1_118.dta   format 118 (Stata 14 and later)
*     wave1_117.dta   format 117 (saveold, version 13)
*     wave1_115.dta   format 115 (saveold, version 12)
*
* Each holds wave 1 with value labels on the trust and satisfaction items (including labels for .a and .b), a few
* extended missing values (.a "Refused", .b "Don't know"), variable labels, a long text in a strL, a %td date, a %tc
* date-time, a %tm month and a float.

version 19
set more off
import delimited using "../tests/fixtures/wave1.csv", stringcols(1) varnames(1) case(preserve) encoding("utf-8") clear

label define agree 1 "Strongly disagree" 2 "Disagree" 3 "Neither" 4 "Agree" 5 "Strongly agree" .a "Refused" .b "Don't know"
label values trust_1 trust_2 trust_3 trust_4 trust_5 sat_1 sat_2 sat_3 sat_4 agree
label variable RespondentID "Respondent identifier"
label variable trust_1 "I trust my team"
label variable sat_1 "Satisfied with my work"

* Extended missing values in a few cells.
replace trust_1 = .a in 3
replace trust_3 = .a in 7
replace sat_2 = .b in 5
replace age = .b in 10

* A long text kept in a strL (215 characters, so the format 115 copy, which has no strL, holds it whole).
generate strL note = ""
replace note = "Synthetic long answer. " + "This sentence is repeated to make a long text. " * 4 + "End." in 1
replace note = "Short note." in 2
recast strL note

* Dates: a %td date, a %tc date-time and a %tm month.
generate startdate = mdy(3, 1, 2026) + mod(_n, 30)
format startdate %td
replace startdate = .a in 4
generate double submitted = clock("2026-03-01 09:30:15", "YMDhms") + _n * 61000
format submitted %tc
generate month = ym(2026, 3)
format month %tm
generate float weight = 1 + _n / 8

label data "Synthetic wave 1 for Prism Codebook tests"
compress
recast strL note
save "../tests/fixtures/wave1_118.dta", replace
saveold "../tests/fixtures/wave1_117.dta", version(13) replace
* Format 115 has no strL: the note becomes a str244, which holds it whole.
preserve
recast str244 note
saveold "../tests/fixtures/wave1_115.dta", version(12) replace
restore
describe
