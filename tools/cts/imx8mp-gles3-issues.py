#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""One issue draft per cause from the i.MX8MP dEQP-GLES3 board vs HOST-ONLY comparison.

  imx8mp-gles3-issues.py COMPARE.tsv [--causes FILE] [--commit SHA8] [--examples N] [--verdict board-only] [--strict]
                         [--slices DIR...]

COMPARE.tsv is `imx8mp-gles3-compare.py --tsv`: one line per board not-pass case,
'verdict<TAB>cause<TAB>eNN<TAB>outcome<TAB>case'. --causes is imx8mp-gles3-causes.tsv ('id<TAB>glob<TAB>title',
default: next to this script). Prints markdown, one block per cause with cases of --verdict (default
board-only), the largest first: proposed title, case count, table entries, example cases, campaign commit and
a Reproduce line. A cause id ending in '-no-record' or starting with 'unexplained-' only fits an entry
without a board record: each such cause with cases prints a stderr WARNING (exit status stays 0; --strict
makes it 1). --slices names the slice directories (tools/cts/log/*-imx8mp-gles3-*, or a board.sh record)
the TSV came from; merge.py's board_of() tells the board of each. When one is an Armadillo-X2 slice
(three-word records, begun '-' allowed; `board.sh x2` lines; a README naming the Armadillo-X2) every draft says
`measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2` and names the 8-hex commit and
the slice directories as the records. Without --slices, or with Verdin slices only, the text is unchanged.
Event ids (a 'hang', 'wdog1' or 'abort' word, words split at '-', as in imx8mp-gles3-causes.py: gc-gpu-hang-*,
gc-hang-*, gc-wdog1-*, gc-abort-*) name a run that ends without a result, so their draft is titled by the event
(GPU hang, WDOG1 reset, abort) and its body also names every glob of the id in the map, the Vivante back-end area
(the src/vivante, driver and docs/notes references of its map titles, else a placeholder), the console scan's last
case and the record (the slice directories with an Armadillo-X2 --slices, else a placeholder) and the campaign
commit (--commit, else a placeholder). --events also drafts every event id of the map that has no case in the TSV
(a predicted hang, or one whose cases went to another id), its table entries (entry NN the NN-th non-comment
line from 0: every entry with a glob that matches one of the id's globs as a name, or the other way round) taken
from --table, else from tools/cts/imx8mp-gles3-tree.txt as --commit has it, else (no --commit) as the one commit
the --slices directories name has it, else (they name none or several) from the working tree's. When git cannot
give the commit's table, the working tree's is used and stderr says so.
Nothing but the TSV's case names, entry ids and outcomes and the map's globs and titles is printed (no address).
"""
import argparse
import fnmatch
import importlib.util
import os
import re
import sys

EVENT_KINDS = (("wdog1", "WDOG1 reset"), ("hang", "GPU hang"), ("abort", "abort"))
AREA_REF = re.compile(r"(?:src/vivante|driver|docs/notes)/[A-Za-z0-9_./:-]*[A-Za-z0-9]")


def event_kind(cause):
    words = cause.lower().split("-")
    for w, kind in EVENT_KINDS:
        if w in words:
            return kind
    return None


def globs_meet(a, b):
    return fnmatch.fnmatchcase(a, b) or fnmatch.fnmatchcase(b, a)


def table_entries(rows, globs):
    ents = []
    for i, row in enumerate(rows):
        if any(globs_meet(g, t) for g in globs for t in row.strip().split(",")):
            ents.append("e%d" % i)
    return ents


def load_merge(here):
    spec = importlib.util.spec_from_file_location("imx8mp_gles3_merge", os.path.join(here, "imx8mp-gles3-merge.py"))
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


def entry_table(m, table, commit, dirs):
    """The table's entries: --table, else --commit's, else the --slices' commit's (merge's resolve_table)."""
    if table is not None:
        return m.load_table(table)
    if not commit:
        rows, note = m.resolve_table(None, dirs)
        if note and note.startswith("table: the working tree"):
            print("imx8mp-gles3-issues: %s" % note, file=sys.stderr)
        return rows
    text = m.commit_file(commit, m.TABLE_NAME)
    if text is None:
        print("imx8mp-gles3-issues: table: the working tree's tools/cts/%s (commit %s of --commit is not "
              "available here)" % (m.TABLE_NAME, commit[:8]), file=sys.stderr)
        return m.load_table(os.path.join(m.HERE, m.TABLE_NAME))
    return m.table_lines(text.splitlines())


BOARD_NAME = {"x2": "Armadillo-X2", "verdin": "Verdin i.MX8MP"}


def entries_of(d):
    """Entry ids ('e12') a slice directory recorded: results.tsv rows that are not dash placeholders."""
    ents = set()
    try:
        with open(os.path.join(d, "results.tsv"), encoding="utf-8", errors="replace") as f:
            for ln in f:
                p = ln.rstrip("\n").split("\t")
                if ln.startswith("#") or len(p) < 8 or all(x == "-" for x in p[2:8]) or not p[0].isdigit():
                    continue
                ents.add("e%s" % int(p[0]))
    except OSError:
        pass
    return ents


def board_label(ents, entry_boards, boards):
    """'the Verdin i.MX8MP (e3, e7) and the Armadillo-X2 (e52)': the board of each entry's slice."""
    by = {}
    for e in ents:
        bs = entry_boards.get(e) or (set(boards) if len(set(boards)) == 1 else {None})
        for b in bs:
            by.setdefault(b, []).append(e)
    parts = []
    for b in sorted(by, key=lambda b: (b is None, b != "verdin", b or "")):
        es = ", ".join(sorted(by[b], key=lambda e: int(e[1:]) if e[1:].isdigit() else 1 << 30))
        parts.append("the %s (%s)" % (BOARD_NAME[b], es) if b else "a board not named by --slices (%s)" % es)
    return " and ".join(parts)


def main():
    here = os.path.dirname(os.path.abspath(__file__))
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("tsv")
    ap.add_argument("--causes", default=os.path.join(here, "imx8mp-gles3-causes.tsv"))
    ap.add_argument("--commit", default="")
    ap.add_argument("--examples", type=int, default=5)
    ap.add_argument("--verdict", default="board-only")
    ap.add_argument("--strict", action="store_true", help="exit 1 if a no-record/unexplained cause has cases")
    ap.add_argument("--slices", nargs="+", default=[], metavar="DIR", help="slice directories the TSV came from")
    ap.add_argument("--events", action="store_true", help="also draft the map's event ids that have no case")
    ap.add_argument("--table", help="--events' entry table (default: the campaign commit's)")
    a = ap.parse_args()

    boards = {}
    if a.slices:
        board_of = load_merge(here).board_of
        boards = {d: board_of(d) for d in a.slices}
    x2 = "x2" in boards.values()
    entry_boards = {}
    for d, b in boards.items():
        for e in entries_of(d):
            entry_boards.setdefault(e, set()).add(b)
    records = ", ".join(os.path.basename(d.rstrip("/")) for d in a.slices) if x2 else ""
    if x2 and not (len(a.commit) >= 8 and all(c in "0123456789abcdef" for c in a.commit.lower())):
        print("imx8mp-gles3-issues: an Armadillo-X2 draft needs --commit with the 8-hex campaign commit",
              file=sys.stderr)
        return 2

    titles = {}
    globs = {}
    all_titles = {}
    try:
        with open(a.causes, encoding="utf-8") as f:
            for ln in f:
                p = ln.rstrip("\n").split("\t")
                if len(p) >= 3 and p[0] and not p[0].startswith("#"):
                    titles.setdefault(p[0], p[2])
                    globs.setdefault(p[0], [])
                    if p[1] not in globs[p[0]]:
                        globs[p[0]].append(p[1])
                    all_titles.setdefault(p[0], []).append(p[2])
    except OSError as e:
        print("imx8mp-gles3-issues: cannot read causes: %s" % e.strerror, file=sys.stderr)
        return 2

    groups = {}
    try:
        with open(a.tsv, encoding="utf-8") as f:
            for n, ln in enumerate(f, 1):
                ln = ln.rstrip("\n")
                if not ln or ln.startswith("#"):
                    continue
                p = ln.split("\t")
                if len(p) < 5:
                    print("imx8mp-gles3-issues: line %d: expected 5 tab-separated fields" % n, file=sys.stderr)
                    return 2
                if p[0] != a.verdict:
                    continue
                groups.setdefault(p[1], []).append((p[2], p[3], p[4]))
    except OSError as e:
        print("imx8mp-gles3-issues: cannot read input: %s" % e.strerror, file=sys.stderr)
        return 2

    def eidx(e):
        return (0, int(e[1:]), "") if e[1:].isdigit() else (1, 0, e)

    placeholder = sorted(c for c in groups if c.endswith("-no-record") or c.startswith("unexplained-"))
    for c in placeholder:
        print("imx8mp-gles3-issues: WARNING: cause %s has %d case(s): triage must give these cases a real cause"
              % (c, len(groups[c])), file=sys.stderr)

    commit = a.commit or "not given"
    order = sorted(groups, key=lambda c: (-len(groups[c]), c))
    ent_of = {}
    if a.events:
        extra = [c for c in globs if event_kind(c) and c not in groups]
        try:
            table = entry_table(load_merge(here), a.table, a.commit, a.slices) if extra else []
            ent_of = {c: table_entries(table, globs[c]) for c in extra}
        except OSError as e:
            print("imx8mp-gles3-issues: cannot read table: %s" % e.strerror, file=sys.stderr)
            return 2
        order += extra
    for cause in order:
        rows = groups.get(cause, [])
        title = titles.get(cause, "unclassified failures" if cause == "unclassified" else cause)
        ents = sorted({r[0] for r in rows}, key=eidx) if rows else ent_of[cause]
        kind = event_kind(cause)
        if kind:
            short = ", ".join(g.replace("dEQP-GLES3.functional.", "") for g in globs.get(cause, [cause]))
            tail = ("%d dEQP-GLES3 cases without a result on the board" % len(rows) if rows
                    else "predicted, not yet measured")
            print("## GC7000UL: %s in %s: %s" % (kind, short, tail))
            print()
            print("- Cause id: %s" % cause)
            print("- Event: %s" % kind)
            print("- Cause: %s" % title)
            for g in globs.get(cause, []):
                print("- Glob: `%s`" % g)
            refs = []
            for t in all_titles.get(cause, []):
                for r in AREA_REF.findall(t):
                    if r not in refs:
                        refs.append(r)
            print("- Vivante back-end area: %s" % (", ".join(refs) if refs else
                  "src/vivante, file not named in the cause map: <area from the record's last case>"))
            print("- Last case: <the case the console scan (imx8mp-console-scan) names last>")
        else:
            print("## GC7000UL: %s: %d dEQP-GLES3 cases fail on the board only" % (title, len(rows)))
            print()
            print("- Cause id: %s" % cause)
        if rows:
            print("- Verdict: %s" % a.verdict)
        print("- Cases: %d" % len(rows))
        print("- Table entries: %s" % (", ".join(ents) or "none of the table matches"))
        if a.examples > 0 and rows:
            print("- Examples:")
            for e, o, c in sorted(rows, key=lambda r: (eidx(r[0]), r[2]))[:a.examples]:
                print("  - `%s` (%s, %s)" % (c, e, o))
        if x2:
            print("- Board: measured on %s (i.MX 8M Plus, GC7000UL) with tools/board.sh"
                  % board_label(ents, entry_boards, boards.values()))
            print("- Campaign commit: %s" % commit[:8])
            print("- Records: %s" % records)
        elif kind:
            print("- Campaign commit: %s" % (a.commit or "<campaign commit, 8 hex>"))
            print("- Records: <slice directory tools/cts/log/2026-11-16-imx8mp-gles3-<sha8>-rowsAA-BB and its "
                  "README marker line; board record records/imx8mp/<YYYYMMDD-HHMM>-<name>-<sha8>/>")
        else:
            print("- Campaign commit: %s" % commit)
        print("- Reproduce: docs/es3/board-recipe-imx8mp.md ('Running a GLES3 slice session'), "
              "the table entries above")
        print()
    return 1 if a.strict and placeholder else 0


if __name__ == "__main__":
    sys.exit(main())
