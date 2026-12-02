#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Mechanical check of the Armadillo-X2 support gate (issue #23138).

usage: check-x2-signoff.py [RESULTS.md [STATUS.md]]   (default: this directory's)

The X2 leaves WIP only when RESULTS.md holds the X2's OWN rows, booted by
U-Boot from the eMMC (`uboot-mmc`), all from one origin/main commit:
  tree     the whole dEQP-GLES2 tree, 0 failures
  glmark2  glmark2-es2 800x600, 33 scenes and a score
  gl_test  gl_test, verdict done / all cases passed
  commit   one main commit common to the three rows
  status   STATUS.md summarises them (X2, uboot-mmc, that commit, the three)
  kexec    no kexec-dev X2 row anywhere in RESULTS.md

Row convention (what the X2 row writers must produce): a line of RESULTS.md
whose first table cell starts with "Armadillo-X2" or "X2" (or that cites
`records/x2/`), naming `uboot-mmc`, the commit as "main `<hex>`" (or in the
`records/x2/<name>-<hex>` path), and the kind's keyword (dEQP-GLES2, glmark2,
gl_test).  One line may carry several kinds (the common-set table does).
Lines saying "measured on the Armadillo-X2" are the i.MX8MP stand-in rows:
they are neither counted nor flagged.  Exit 0 only on PASS.
"""
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
STANDIN = re.compile(r"measured on the Armadillo-X2", re.I)
OWN_CELL = re.compile(r"^\s*\|\s*\**(Armadillo[- ]X2|X2)\b", re.I)
OWN_REC = re.compile(r"records/x2/")
COMMIT = re.compile(r"\bmain\s+`?([0-9a-f]{7,40})\b|records/x2/[^\s`|)]*?-([0-9a-f]{7,40})\b")
NONZERO_FAIL = re.compile(r"(?<![\w.])([1-9]\d*)\s+(?:failed|failures?)\b", re.I)


def read(path):
    with open(path, encoding="utf-8") as f:
        return f.read().splitlines()


def is_own(line):
    return not STANDIN.search(line) and bool(OWN_CELL.match(line) or OWN_REC.search(line))


def commit_of(line):
    m = COMMIT.search(line)
    return (m.group(1) or m.group(2)) if m else None


def same(a, b):
    return a.startswith(b) or b.startswith(a)


def kinds(line):
    """Kinds this own line satisfies."""
    out = set()
    if "uboot-mmc" not in line or commit_of(line) is None:
        return out
    if "dEQP-GLES2" in line and not NONZERO_FAIL.search(line) and (
            re.search(r"\*\*0\*\*|\b0 (?:failed|failures?)\b", line)):
        out.add("tree")
    if "glmark2" in line and "33 scenes" in line and (
            re.search(r"score\s+[1-9]\d*", line) or re.search(r"(?<![\w.])[1-9]\d*,\s*33 scenes", line)):
        out.add("glmark2")
    if "gl_test" in line and re.search(r"verdict=done|\bPASS\b|(\d+) of \1\b|\b(\d+)/\2\b", line):
        out.add("gl_test")
    return out


def main(argv):
    results = argv[1] if len(argv) > 1 else os.path.join(HERE, "RESULTS.md")
    status = argv[2] if len(argv) > 2 else os.path.join(HERE, "STATUS.md")
    rl, sl = read(results), read(status)
    commits = {"tree": [], "glmark2": [], "gl_test": []}
    for line in rl:
        if is_own(line):
            for k in kinds(line):
                commits[k].append(commit_of(line))
    res = []
    for k in ("tree", "glmark2", "gl_test"):
        res.append((k, bool(commits[k]),
                    "found %d row(s)" % len(commits[k]) if commits[k] else "no X2 own uboot-mmc row"))
    common = None
    if all(commits.values()):
        for c in commits["tree"]:
            if all(any(same(c, d) for d in commits[k]) for k in ("glmark2", "gl_test")):
                common = c
                break
    res.append(("one commit", common is not None,
                "main %s" % common if common else "the three rows share no commit"
                if all(commits.values()) else "needs the three rows first"))
    sline = [l for l in sl if not STANDIN.search(l) and re.search(r"\bX2\b|Armadillo", l)
             and "uboot-mmc" in l and common and common[:7] in l]
    stext = "\n".join(sline)
    sok = bool(sline) and all(w in stext for w in ("dEQP", "glmark2", "gl_test"))
    res.append(("STATUS", sok, "summarised" if sok else
                "STATUS.md has no X2 uboot-mmc summary naming the commit, dEQP, glmark2 and gl_test"))
    bad = [i + 1 for i, l in enumerate(rl) if "kexec-dev" in l and is_own(l)]
    res.append(("no kexec-dev X2 row", not bad,
                "none" if not bad else "RESULTS.md line(s) " + ",".join(map(str, bad))))
    for label, ok, why in res:
        print("x2-signoff: %-20s %s (%s)" % (label, "ok" if ok else "missing", why))
    passed = all(ok for _, ok, _ in res)
    print("x2-signoff: PASS" if passed else "x2-signoff: FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
