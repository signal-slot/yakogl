#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Check the AM62P and Pi 4 family tables of docs/es3-cts-failures.md against the triage totals.

  check-gles3-failures-doc.py [--write] [--pi4] [DOC.md NOTPASS.tsv FAMILIES.txt]

With no arguments the AM62P and then the Pi 4 section are checked with the
defaults below (paths from the repo root this script sits in; the exit code is
the larger of the two). With --pi4 and no files only the Pi 4 section
('## Pi 4 (V3D) failures by cause family', docs/es3/pi4-gles3-notpass.tsv,
tools/cts/pi4-gles3-families.txt) is checked. With three files the AM62P
heading is used, or the Pi 4 heading with --pi4; the table shape is the same.

--write first brings the table to the triage totals, then checks it: each
family row's Count becomes the triage count, a row of a family with no rows is
removed, and the 'total' row's count becomes the TSV row count. Nothing else
in DOC.md changes. A change of the TSV is one command away from a table that
agrees; what a person still writes is the prose of a row (Sites, Issue), so a
family with rows and no table row stays an error after --write.

DOC.md   docs/es3-cts-failures.md
NOTPASS.tsv  docs/es3/am62p-gles3-notpass.tsv
FAMILIES.txt tools/cts/am62p-gles3-families.txt

Format of the section. A heading line exactly

    ## AM62P failures by cause family

(the section runs to the next '## ' heading) holds one pipe table with the
header "| Family | Count | Sites | Issue |" and one row per family:

    | Family | Count | Sites | Issue |
    |---|---:|---|---|
    | `RC1-int-mix` | 12 | `src/pvr/backend.rs:1234`, `src/gl/draw.rs:88` | #1301 |
    | #1285-watchdog | 1,024 | `src/pvr/texture.rs:77` | #1285 |

Family is the family id as in the TSV's 4th column (backticks optional).
Count is a decimal number (a thousands comma is allowed). Sites and Issue are
free text but must not be empty: Sites needs at least one file:line site
(path.ext:NNN), Issue at least one #NNN. A 'total' row (Family 'total') is optional;
when present its count must equal the TSV row count.

Totals come from gles3-triage.py's own functions: a row's family is its 4th
column, or, when that is empty, the first matching rule of FAMILIES.txt
(family_of). Exit 0 when the table matches. Exit 1 listing every difference:
a family with rows but no table row, a table row naming a family with no
rows, a count that differs, an empty Sites or Issue, a duplicate row, or a
table sum that differs from the TSV row count. Exit 2 when the section or
its table is absent, or an input cannot be read.
"""
import collections
import importlib.util
import os
import re
import sys

def load_triage():
    here = os.path.dirname(os.path.abspath(__file__))
    spec = importlib.util.spec_from_file_location(
        "gles3_triage", os.path.join(here, "gles3-triage.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def section(doc, heading):
    out, on = [], False
    with open(doc, encoding="utf-8") as f:
        lines = f.read().split("\n")
    for ln in lines:
        if ln.rstrip() == heading:
            on = True
            continue
        if on and ln.startswith("## "):
            break
        if on:
            out.append(ln)
    return out if on else None


def table_rows(sec):
    """[(family, count_text, sites, issue)] of the data rows; None if no table."""
    rows, header = [], False
    for ln in sec:
        s = ln.strip()
        if not s.startswith("|"):
            continue
        cells = [c.strip() for c in s.strip("|").split("|")]
        if not header:
            if [c.lower() for c in cells[:4]] == ["family", "count", "sites", "issue"]:
                header = True
            continue
        if all(re.fullmatch(r":?-+:?", c) for c in cells if c):
            continue
        if len(cells) != 4:
            rows.append((cells[0] if cells else "", "?", "", "?cells"))
            continue
        rows.append(tuple(cells))
    return rows if header else None


SITE_RE = re.compile(r"[\w./+-]+\.\w+:\d+")
ISSUE_RE = re.compile(r"#\d+")


def write_counts(doc, want, total, heading):
    """Rewrite the Count cells of the section's table in DOC.md from `want`
    ({family: rows}) and `total`; drop the rows of families with no rows.
    Returns (counts changed, rows removed)."""
    with open(doc, encoding="utf-8") as f:
        lines = f.read().split("\n")
    out, on, header, changed, removed = [], False, False, 0, 0
    for ln in lines:
        if ln.rstrip() == heading:
            on = True
        elif on and ln.startswith("## "):
            on = False
        s = ln.strip()
        if not (on and s.startswith("|")):
            out.append(ln)
            continue
        cells = s.strip("|").split("|")
        names = [c.strip() for c in cells]
        if not header:
            header = [c.lower() for c in names[:4]] == ["family", "count", "sites", "issue"]
            out.append(ln)
            continue
        if len(cells) != 4 or all(re.fullmatch(r":?-+:?", c) for c in names if c):
            out.append(ln)
            continue
        famid = names[0].strip("`").strip()
        if famid.lower() == "total":
            n = total
        elif famid in want:
            n = want[famid]
        else:
            removed += 1
            continue
        text = f"{n:,}"
        if names[1] != text:
            cells[1] = f" {text} "
            ln = ln[:len(ln) - len(ln.lstrip())] + "|" + "|".join(cells) + "|"
            changed += 1
        out.append(ln)
    if changed or removed:
        with open(doc, "w", encoding="utf-8") as f:
            f.write("\n".join(out))
    return changed, removed


SECTIONS = {
    "am62p": ("## AM62P failures by cause family",
              "docs/es3/am62p-gles3-notpass.tsv", "tools/cts/am62p-gles3-families.txt"),
    "pi4": ("## Pi 4 (V3D) failures by cause family",
            "docs/es3/pi4-gles3-notpass.tsv", "tools/cts/pi4-gles3-families.txt"),
}


def check(heading, doc, tsv, fam, write):
    try:
        tri = load_triage()
        sec = section(doc, heading)
        rules = tri.parse_families(fam)
        rows = tri.parse_notpass(tsv)
    except OSError as e:
        print(f"check-gles3-failures-doc: {e}", file=sys.stderr)
        return 2
    if sec is None:
        print(f"check-gles3-failures-doc: {doc}: section '{heading}' is absent",
              file=sys.stderr)
        return 2
    table = table_rows(sec)
    if table is None:
        print(f"check-gles3-failures-doc: {doc}: section '{heading}' has no "
              "'| Family | Count | Sites | Issue |' table", file=sys.stderr)
        return 2

    want = collections.Counter(r[3] or tri.family_of(rules, r[1], r[2]) for r in rows)
    if write:
        changed, removed = write_counts(doc, want, len(rows), heading)
        print(f"check-gles3-failures-doc: --write: {changed} count(s) changed, "
              f"{removed} row(s) of families with no rows removed")
        table = table_rows(section(doc, heading))
    errs, seen, total_row, got_sum = [], set(), None, 0
    for famid, cnt, sites, issue in table:
        famid = famid.strip("`").strip()
        if issue == "?cells":
            errs.append(f"row '{famid}': needs 4 cells (family, count, sites, issue)")
            continue
        if famid in seen:
            errs.append(f"family '{famid}' appears twice in the table")
            continue
        seen.add(famid)
        if not re.fullmatch(r"\d{1,3}(,\d{3})+|\d+", cnt.strip()):
            errs.append(f"family '{famid}': count '{cnt}' is not a number")
            continue
        n = int(cnt.replace(",", ""))
        if famid.lower() == "total":
            total_row = n
            continue
        got_sum += n
        if famid not in want:
            errs.append(f"table row '{famid}' names a family with no rows in {tsv}")
        elif want[famid] != n:
            errs.append(f"family '{famid}': table says {n}, triage counts {want[famid]}")
        if not SITE_RE.search(sites):
            errs.append(f"family '{famid}': Sites '{sites}' has no file:line site")
        if not ISSUE_RE.search(issue):
            errs.append(f"family '{famid}': Issue '{issue}' has no #NNN")
    for famid in sorted(want):
        if famid not in seen:
            errs.append(f"family '{famid}' ({want[famid]} rows) is missing from the table")
    if got_sum != len(rows):
        errs.append(f"table sums to {got_sum}, {tsv} has {len(rows)} rows")
    if total_row is not None and total_row != len(rows):
        errs.append(f"total row says {total_row}, {tsv} has {len(rows)} rows")
    if errs:
        for e in errs:
            print(f"check-gles3-failures-doc: {e}", file=sys.stderr)
        if not write and any("table says" in e or "no rows in" in e or "table sums" in e
                             or "total row says" in e for e in errs):
            print("check-gles3-failures-doc: `tools/cts/check-gles3-failures-doc.py --write` "
                  "brings the counts and the total to the TSV and removes the rows of "
                  "families with no rows", file=sys.stderr)
        return 1
    print(f"check-gles3-failures-doc: ok, {len(want)} families, {len(rows)} rows")
    return 0


def main():
    root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    args = sys.argv[1:]
    write = bool(args) and args[0] == "--write"
    if write:
        args = args[1:]
    which = "am62p"
    if args and args[0] == "--pi4":
        which = "pi4"
        args = args[1:]
    if not args:
        doc = os.path.join(root, "docs/es3-cts-failures.md")
        names = list(SECTIONS) if which == "am62p" else ["pi4"]
        rc = 0
        for name in names:
            heading, tsv, fam = SECTIONS[name]
            rc = max(rc, check(heading, doc, os.path.join(root, tsv),
                               os.path.join(root, fam), write))
        return rc
    if len(args) != 3:
        print("usage: check-gles3-failures-doc.py [--write] [--pi4] [DOC.md NOTPASS.tsv FAMILIES.txt]",
              file=sys.stderr)
        return 2
    return check(SECTIONS[which][0], args[0], args[1], args[2], write)


if __name__ == "__main__":
    sys.exit(main())
