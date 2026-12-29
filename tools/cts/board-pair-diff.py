#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""board-pair-diff.py - per-case diff of two boards' slice views.

Usage:
  tools/cts/board-pair-diff.py --a BOARD --b BOARD --set SET
      [--variant-a V] [--variant-b V]
      [--commit-a SHA] [--commit-b SHA]
      [--slice-a DIR]... [--slice-b DIR]... [--log DIR] [--mustpass FILE]
      [--triples | --tsv]

Each board's view is what `slices.py state` reads: the newest slice that
names a case gives its status (slices.py's own load, ordered, current and
groups, imported, not copied). A variant is `slices.py`'s: without
--variant-a/--variant-b the default image (no variant= key) is read; give
--variant-a oldwalks for the slices of the old walks' image (the opt-in
measurement image since the shader NIR path became the default of every
Mali build), or --variant-a snir for the slices of the shader NIR image
from when that path was opt-in. The cases are those of
--mustpass (for --set gles2 tools/cts/gles2-mustpass.txt when it is not
given; for another set every case either board names).

--commit-a/--commit-b (a sha prefix, matched against each slice's commit=)
restrict that board's view to its slices of that commit, so older slices of
the board do not change the view. A commit with no slice for the board is an
error (exit 1). Without them every slice of the board is read.

--slice-a/--slice-b (repeatable; a slice directory name or a path, only its
last component is compared) restrict that board's view to the named slices,
combined with --commit-* and the variant by intersection. A name that is
not one of the board's slices is an error (exit 1).

A case a board's view does not name is `Pass` when that board's slices list
only their not-pass cases (listed=notpass or mixed), `Missing` when they
list every case (the case had no result).

Output (stdout), only the cases whose status differs:
  default / --tsv  case TAB a_status TAB b_status TAB a_message TAB
                   b_message TAB a_commit8 TAB b_commit8 (a header line
                   starts with '#'; '-' for no message or commit)
  --triples        case TAB b_status TAB a_status: the input of
                   imx95-g310-cause.py (T6 first, the G310 board second),
                   so `board-pair-diff.py --a ok3572 --b t6 --set gles2
                   --triples | imx95-g310-cause.py` chains.
A summary (cases compared, differences, the most common status pairs) goes
to stderr.

Exit 0: done. 1: a slice is malformed or a view is empty (nothing to
compare). 2: usage.
"""
import argparse
import importlib.util
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))


def load_slices():
    spec = importlib.util.spec_from_file_location("slices", os.path.join(HERE, "slices.py"))
    mod = importlib.util.module_from_spec(spec)
    sys.modules["slices"] = mod
    spec.loader.exec_module(mod)
    return mod


def view(sl, slices, times, board, set_, variant, commit="", names=()):
    """-> ({case: (status, message, commit)}, listed) of one board's variant;
    commit (a prefix) keeps only that board's slices of that commit; names
    keeps only the board's slices of those directory names"""
    if names:
        want = {os.path.basename(n.rstrip("/")) for n in names}
        have = {s.name for s in slices if s.board == board and s.set == set_}
        for n in sorted(want - have):
            sl.die("no slice %s of board %s, set %s" % (n, board, set_), 1)
        slices = [s for s in slices if s.board != board or s.name in want]
    if commit:
        slices = [s for s in slices if s.board != board or s.commit.startswith(commit)]
        if not any(s.board == board and s.set == set_ for s in slices):
            sl.die("no slice of board %s, set %s at commit %s" % (board, set_, commit), 1)
    g = sl.groups(slices, {board}, set_, variant, times)
    key = [k for k in g if k[2] == variant]
    if not key:
        sl.die("no slice with cases for board %s, set %s, variant %r" % (board, set_, variant), 1)
    ss = g[key[0]]
    state = sl.current(ss, times)
    return {c: (st, sl.one_line(det), s.commit[:8]) for c, (st, _, det, s) in state.items()}, key[0][3]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--a", required=True)
    ap.add_argument("--b", required=True)
    ap.add_argument("--set", required=True)
    ap.add_argument("--variant-a", default="")
    ap.add_argument("--variant-b", default="")
    ap.add_argument("--commit-a", default="")
    ap.add_argument("--commit-b", default="")
    ap.add_argument("--slice-a", action="append", default=[])
    ap.add_argument("--slice-b", action="append", default=[])
    ap.add_argument("--log")
    ap.add_argument("--mustpass")
    out = ap.add_mutually_exclusive_group()
    out.add_argument("--triples", action="store_true")
    out.add_argument("--tsv", action="store_true")
    a = ap.parse_args()
    sl = load_slices()
    log = a.log or sl.LOG
    mp = a.mustpass
    if mp is None and a.set == "gles2":
        mp = os.path.join(HERE, "gles2-mustpass.txt")
    slices = sl.load(log)
    times = sl.commit_times({s.commit for s in slices})
    va, la = view(sl, slices, times, a.a, a.set, a.variant_a, a.commit_a, a.slice_a)
    vb, lb = view(sl, slices, times, a.b, a.set, a.variant_b, a.commit_b, a.slice_b)
    cases = sl.read_mustpass(mp) if mp else set(va) | set(vb)
    miss = lambda listed: "Missing" if listed == "all" else "Pass"
    rows, pairs = [], {}
    for c in sorted(cases):
        sa, ma, ca = va.get(c, (miss(la), "", ""))
        sb, mb, cb = vb.get(c, (miss(lb), "", ""))
        if sa == sb:
            continue
        pairs[(sa, sb)] = pairs.get((sa, sb), 0) + 1
        rows.append((c, sa, sb, ma or "-", mb or "-", ca or "-", cb or "-"))
    if a.triples:
        for r in rows:
            print("%s\t%s\t%s" % (r[0], r[2], r[1]))
    else:
        print("# case\t%s_status\t%s_status\t%s_message\t%s_message\t%s_commit\t%s_commit" % ((a.a, a.b) * 3))
        for r in rows:
            print("\t".join(r))
    print("board-pair-diff: %s (%s) vs %s (%s), set %s: %d cases compared, %d differ" %
          (a.a, a.variant_a or "default", a.b, a.variant_b or "default", a.set, len(cases), len(rows)),
          file=sys.stderr)
    for (sa, sb), n in sorted(pairs.items(), key=lambda x: (-x[1], x[0]))[:10]:
        print("  %s -> %s: %d" % (sa, sb, n), file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
