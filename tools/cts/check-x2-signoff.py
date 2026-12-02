#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Mechanical check of the Armadillo-X2 support-gate rows (issue #23138).

    tools/cts/check-x2-signoff.py [RESULTS.md [STATUS.md]]

Defaults are this directory's RESULTS.md and STATUS.md. The X2 leaves WIP
only when RESULTS.md holds the X2's own rows, booted by U-Boot from the eMMC
(`uboot-mmc`), all from one origin/main commit. One line per condition:

  tree      the whole dEQP-GLES2 tree, 0 failures
  glmark2   glmark2-es2 800x600, 33 scenes and a score
  gl_test   gl_test, every case passed (N of N) or verdict=done
  commit    one main commit shared by the three rows
  STATUS    a STATUS.md line names the X2, that commit, dEQP-GLES2, glmark2
            and gl_test
  kexec     no kexec-dev X2 row in RESULTS.md

then 'x2-signoff: PASS' or 'x2-signoff: FAIL'. Exit 0 on PASS, 1 on FAIL, 2
on an unreadable file.

What a row writer must produce (the convention this check reads):
- An own X2 row is a table line of RESULTS.md whose first cell starts with
  `Armadillo-X2`, or any line citing `records/x2/`. Lines saying "measured on
  the Armadillo-X2" are the i.MX8MP stand-in rows (the X2 measuring for the
  Verdin i.MX8MP): neither counted nor flagged.
- The row names `uboot-mmc` and its commit as "main `<hex>`" or in the cited
  `records/x2/<name>-<hex>/` path (the first one on the line is the row's).
- tree: the row is in a section whose `##` heading names dEQP-GLES2 (not
  GLES3) or itself says dEQP-GLES2; with a table header holding a `Fail`
  column, that cell must be 0, else the line must say "0 failed" / "0
  failures" / `**0**` and name no non-zero failure count.
- glmark2: a `glmark2-es2` table column or a line saying glmark2; the cell
  says "33 scenes" and has a score ("score N" or "N, 33 scenes").
- gl_test: a `gl_test` table column or a line saying gl_test; "N of N",
  "N/N" or verdict=done, and no non-zero failure count in that cell.
One line may carry several kinds (the common-set table puts glmark2 and
gl_test in one row).
"""
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
STANDIN = re.compile(r"measured on the Armadillo-X2", re.I)
OWN_CELL = re.compile(r"^\*{0,2}Armadillo-X2\b")
OWN_REC = re.compile(r"records/x2/")
COMMIT = re.compile(r"\bmain\s+`([0-9a-f]{7,40})`|records/x2/[^\s`|)]*?-([0-9a-f]{7,40})(?![0-9a-z])")
NONZERO_FAIL = re.compile(r"(?<![\w.,])([1-9][\d,]*)\s+(?:failed|failures?|fail)\b", re.I)
ZERO_FAIL = re.compile(r"\*\*0\*\*|(?<![\w.,])0\s+(?:failed|failures?)\b", re.I)
SCORE = re.compile(r"\bscore\s+[1-9]\d*|(?<![\w.,])[1-9]\d*,\s*33 scenes")
ALL_PASSED = re.compile(r"(?<![\w.,])(\d+) of \1(?!\d)|(?<![\w.,])(\d+)/\2(?!\d)|verdict=done")


def cells(line):
    s = line.strip()
    if not s.startswith("|"):
        return None
    return [c.strip() for c in s.strip("|").split("|")]


def is_own(line):
    if STANDIN.search(line):
        return False
    c = cells(line)
    return bool((c and OWN_CELL.match(c[0])) or OWN_REC.search(line))


def commit_of(line):
    m = COMMIT.search(line)
    return (m.group(1) or m.group(2)) if m else None


def col(header, row, name):
    """The row's cell under the first header column whose name contains `name`."""
    if not header or not row:
        return None
    for i, h in enumerate(header):
        if name.lower() in h.lower() and i < len(row):
            return row[i]
    return None


def kinds(line, header, section):
    out = set()
    if "uboot-mmc" not in line or commit_of(line) is None:
        return out
    row = cells(line)
    gles2 = "dEQP-GLES2" in line or ("dEQP-GLES2" in section and "GLES3" not in section)
    if gles2:
        fail = col(header, row, "Fail")
        if fail is not None:
            ok = fail.replace("*", "").strip() == "0"
        else:
            ok = bool(ZERO_FAIL.search(line)) and not NONZERO_FAIL.search(line)
        if ok:
            out.add("tree")
    gm = col(header, row, "glmark2")
    if gm is None and "glmark2" in line:
        gm = line
    if gm and "33 scenes" in gm and SCORE.search(gm):
        out.add("glmark2")
    gt = col(header, row, "gl_test")
    if gt is None and "gl_test" in line:
        gt = line
    if gt and ALL_PASSED.search(gt) and not NONZERO_FAIL.search(gt):
        out.add("gl_test")
    return out


def same(a, b):
    return a.startswith(b) or b.startswith(a)


def check(rl, sl):
    found = {"tree": [], "glmark2": [], "gl_test": []}
    kexec = []
    section, header, prev = "", None, None
    for n, line in enumerate(rl, 1):
        if line.startswith("## "):
            section, header = line, None
        c = cells(line)
        if c is None:
            header = None
        elif set("".join(c)) <= set("-: ") and prev is not None:
            header = prev
        if is_own(line):
            if "kexec-dev" in line:
                kexec.append(n)
            else:
                for k in kinds(line, header, section):
                    found[k].append(commit_of(line))
        prev = c
    res = []
    for k in ("tree", "glmark2", "gl_test"):
        res.append((k, bool(found[k]), "%d own uboot-mmc row(s)" % len(found[k]) if found[k]
                    else "no own X2 uboot-mmc row"))
    common = None
    if all(found.values()):
        for c in found["tree"]:
            if all(any(same(c, d) for d in found[k]) for k in ("glmark2", "gl_test")):
                common = c
                break
        why = "main %s" % common if common else "the rows share no main commit"
    else:
        why = "needs the three rows"
    res.append(("one commit", common is not None, why))
    sok = False
    if common:
        for line in sl:
            if (not STANDIN.search(line) and "kexec" not in line
                    and re.search(r"Armadillo-X2|\bX2\b", line) and common[:8] in line
                    and all(w in line for w in ("dEQP-GLES2", "glmark2", "gl_test"))):
                sok = True
                break
    res.append(("STATUS", sok, "summarised" if sok else
                "no STATUS.md line naming the X2, the commit, dEQP-GLES2, glmark2 and gl_test"))
    res.append(("no kexec-dev X2 row", not kexec,
                "none" if not kexec else "RESULTS.md line(s) " + ", ".join(map(str, kexec))))
    return res


def main(argv):
    if len(argv) > 3 or any(a.startswith("-") for a in argv[1:]):
        sys.stderr.write(__doc__)
        return 2
    results = argv[1] if len(argv) > 1 else os.path.join(HERE, "RESULTS.md")
    status = argv[2] if len(argv) > 2 else os.path.join(HERE, "STATUS.md")
    try:
        with open(results, encoding="utf-8") as f:
            rl = f.read().splitlines()
        with open(status, encoding="utf-8") as f:
            sl = f.read().splitlines()
    except OSError as e:
        print("x2-signoff: cannot read %s" % e)
        print("x2-signoff: FAIL")
        return 2
    res = check(rl, sl)
    for label, ok, why in res:
        print("x2-signoff: %-20s %s (%s)" % (label, "ok" if ok else "missing", why))
    passed = all(ok for _, ok, _ in res)
    print("x2-signoff: PASS" if passed else "x2-signoff: FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
