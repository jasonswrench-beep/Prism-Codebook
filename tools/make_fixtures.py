"""Writes the synthetic test files in tests/fixtures. Every value is made up from a fixed seed, so the files are the
same each time this runs and hold no real study data.

    python tools/make_fixtures.py

Files:
    wave1.csv               200 respondents: ID (with leading zeros), duration, age, gender, five trust items and four
                            satisfaction items scored 1 to 5 with 99 for "prefer not to answer", an attention check,
                            a contact field, a multiple-response channel question and a comment.
    wave2.csv               the same layout, new respondents.
    wave2_scale7.csv        wave 2 with trust_2 asked on a 1 to 7 scale.
    wave2_renamed.csv       wave 2 with trust_4 renamed to trust4.
    multiheader.csv         a small file in the multi-header survey layout (names, question text, import IDs).
    roundtrip.csv           40 rows of awkward values for the round trips through every export format: IDs with
                            leading zeros, ISO dates, a declared missing range, 99 codes, text in several scripts with
                            quotes, commas and line breaks, and numbers that need every digit.
"""

import os
import random

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "tests", "fixtures")

TRUST = ["trust_1", "trust_2", "trust_3", "trust_4", "trust_5"]
SAT = ["sat_1", "sat_2", "sat_3", "sat_4"]
HEADER = ["RespondentID", "duration_sec", "age", "gender"] + TRUST + SAT + ["attn_check", "contact", "channels", "comment"]
CHANNELS = ["email", "phone", "text", "post"]
COMMENTS = ["", "", "", "Fine overall", "The survey was long", "More training, please", "No comment", "Great team, \"mostly\"", "Too many meetings, not enough time"]


def item(rng, lean, top=5):
    if rng.random() < 0.05:
        return "99"
    if rng.random() < 0.03:
        return ""
    v = round(rng.gauss(lean, 1.0))
    return str(min(top, max(1, v)))


def rows(seed, n, first_id, scale7=False):
    rng = random.Random(seed)
    out = []
    for i in range(n):
        rid = "%04d" % (first_id + i)
        lean = rng.choice([2, 3, 4])
        dur = rng.randint(60, 1500)
        straight = rng.random() < 0.04
        r = {
            "RespondentID": rid,
            "duration_sec": str(dur),
            "age": str(rng.randint(18, 70)) if rng.random() > 0.04 else "",
            "gender": rng.choice(["1", "2", "2", "1", "3", "9"]),
        }
        for k in TRUST:
            r[k] = str(lean) if straight else item(rng, lean)
        if scale7:
            v = r["trust_2"]
            if v not in ("", "99"):
                r["trust_2"] = str(min(7, max(1, int(v) + rng.choice([0, 1, 2]))))
        for k in SAT:
            r[k] = str(lean) if straight else item(rng, lean)
        r["attn_check"] = "4" if rng.random() > 0.06 else str(rng.choice([1, 2, 3, 5]))
        r["contact"] = ("person%d@example.org" % (first_id + i)) if rng.random() < 0.05 else ""
        r["channels"] = ";".join(sorted(rng.sample(CHANNELS, rng.randint(0, 3)), key=CHANNELS.index))
        r["comment"] = rng.choice(COMMENTS)
        out.append(r)
    return out


def field(s):
    if any(c in s for c in ',"\n\r'):
        return '"' + s.replace('"', '""') + '"'
    return s


def write(name, header, data):
    with open(os.path.join(OUT, name), "w", encoding="utf-8", newline="\n") as f:
        f.write(",".join(field(h) for h in header) + "\n")
        for r in data:
            f.write(",".join(field(r[h]) for h in header) + "\n")


def roundtrip():
    rng = random.Random(2026)
    notes = ["", "café au lait", "naïve – résumé", "日本語のメモ", "Привет", 'He said "yes", then left', "line one\nline two", "a, b; c", "  padded  "]
    nums = ["0.1", "-2.5", "123456789.125", "0.000001", "1e-10", "-0", "3", "7.25"]
    out = []
    for i in range(40):
        y, m, d = 2025 + i % 2, 1 + i % 12, 1 + (i * 7) % 28
        q = lambda: rng.choice(["1", "2", "3", "4", "5", "5", "4", "99", ""])
        out.append({
            "id": "%04d" % (i * 3 + 7),
            "visit": "" if i % 13 == 5 else "%04d-%02d-%02d" % (y, m, d),
            "age": "" if i % 11 == 3 else str(rng.randint(18, 80)),
            "income": rng.choice(["", "999", "950", str(rng.randint(20, 200) * 1000)]),
            "q1": q(), "q2": q(), "q3": q(),
            "city": rng.choice(["Ottawa", "Montréal", "Québec", "n/a", ""]),
            "note": notes[i % len(notes)],
            "exact": nums[i % len(nums)],
            "channels": ";".join(sorted(rng.sample(CHANNELS, rng.randint(0, 3)))),
        })
    return out


def main():
    os.makedirs(OUT, exist_ok=True)
    w1 = rows(1, 200, 1)
    # Respondent 0017 is the acceptance test's respondent: a known pattern with a reverse-coded 1 and a 99.
    r17 = w1[16]
    r17.update({"trust_1": "4", "trust_2": "1", "trust_3": "4", "trust_4": "2", "trust_5": "99", "duration_sec": "300"})
    # A repeated respondent ID and an exact duplicate row, for the profile.
    w1[40]["RespondentID"] = w1[39]["RespondentID"]
    w1[121] = dict(w1[120])
    write("wave1.csv", HEADER, w1)
    w2 = rows(2, 150, 1001)
    write("wave2.csv", HEADER, w2)
    write("wave2_scale7.csv", HEADER, rows(2, 150, 1001, scale7=True))
    renamed = ["trust4" if h == "trust_4" else h for h in HEADER]
    with open(os.path.join(OUT, "wave2_renamed.csv"), "w", encoding="utf-8", newline="\n") as f:
        f.write(",".join(renamed) + "\n")
        for r in w2:
            f.write(",".join(field(r[h]) for h in HEADER) + "\n")
    write("roundtrip.csv", ["id", "visit", "age", "income", "q1", "q2", "q3", "city", "note", "exact", "channels"], roundtrip())
    mh = [
        ["ResponseId", "Q1", "Q2_1", "Q2_2", "Q3"],
        ["Response ID", "How satisfied are you with your team?", "Trust - My manager", "Trust - My coworkers", "Age, in years"],
        ['{"ImportId":"_recordId"}', '{"ImportId":"QID1"}', '{"ImportId":"QID2_1"}', '{"ImportId":"QID2_2"}', '{"ImportId":"QID3_TEXT"}'],
        ["R_0001", "4", "5", "3", "34"],
        ["R_0002", "2", "", "4", "51"],
        ["R_0003", "5", "4", "4", ""],
    ]
    with open(os.path.join(OUT, "multiheader.csv"), "w", encoding="utf-8", newline="\n") as f:
        for r in mh:
            f.write(",".join(field(c) for c in r) + "\n")


if __name__ == "__main__":
    main()

