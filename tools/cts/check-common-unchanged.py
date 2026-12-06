#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Is the ES 2.0 common set on the AM62P unchanged against an earlier record?

    tools/cts/check-common-unchanged.py <new: stage output | record dir> <baseline: stage output | record dir>
    tools/cts/check-common-unchanged.py --board <board> ...   (default am62p)

Each input is either the saved output of `tools/cts/board-stage.sh am62p common`
(its common-tally lines: the verdict line `GM glmark2 rc=0 verdict=done ...`,
`    glmark2 score N; scenes ran R, failed F, unsupported U; ...`,
`GT gl_test rc=0 verdict=done ...`, `    gl_test passed P of T ...; failing: ...`.
common-tally.py prints a verdict line as "<tree row label> <run name> rc=...",
and tools/board.sh tree names a run after its row label, so the board's common
rows carry the label doubled (`GM GM rc=0 verdict=done ...`, `GT GT ...`); a run
named by its tool carries it once (`GM glmark2 ...`, `GT gl_test ...`). Both
forms name the same fields and both are read.)
or the record directory records/<board>/common-<sha8> (tools/cts/common-tally.py
is run over it; CHECK_COMMON_TALLY names another tally program). The
baseline is the board's earlier common record (or its saved stage output):
its tally gives the scenes ran, gl_test passed of run and the gl_test failed
count the new run is held to.

Exit 0: no difference. Exit 1: every difference listed (a missing verdict, a
verdict other than done, glmark2 failed above 0 or fewer scenes than the
baseline, a gl_test failing case beyond the baseline's count, passed/run off
the baseline). Exit 2: an input could not be read, or the baseline has no
glmark2 or gl_test tally line. Scores are not compared (a
frame rate is a measurement, not a verdict).
"""
import os
import re
import subprocess
import sys


def die(msg):
    print("check-common-unchanged: " + msg, file=sys.stderr)
    sys.exit(2)


def baseline(text, src):
    """(scenes, passed, run, gt_failed) from the baseline record's tally lines."""
    m = re.search(r"^\s+glmark2 score \S+; scenes ran (\d+),", text, re.M)
    g = re.search(r"^\s+gl_test passed (\d+) of (\d+)\b[^\n]*?failing: ([^\n]*)", text, re.M)
    if not (m and g):
        die("the baseline %s has no 'glmark2 score ...; scenes ran N' or no "
            "'gl_test passed P of T ... failing: ...' line" % src)
    p, t = int(g.group(1)), int(g.group(2))
    return int(m.group(1)), p, t, max(len(failing_cases(g.group(3).strip())), t - p)


def failing_cases(fl):
    """The case numbers of a tally's 'failing: ...' text ('none' is no case)."""
    return [] if fl.startswith("none") else re.findall(r"\d+", fl.split(" [")[0].split(", then")[0])


def read_text(src, board):
    if os.path.isdir(src):
        tally = os.environ.get("CHECK_COMMON_TALLY") or os.path.join(os.path.dirname(os.path.abspath(__file__)), "common-tally.py")
        p = subprocess.run([sys.executable, "-I", tally, board, src], capture_output=True, text=True)
        return p.stdout + p.stderr
    try:
        return open(src, encoding="utf-8", errors="replace").read()
    except OSError as e:
        die("cannot read %s: %s" % (src, e))


def check(text, base):
    scenes0, passed0, run0, gtfail0 = base
    diffs = []
    verdicts = {}
    # A verdict line reads "<tree row label> <run name> rc=... verdict=...". On a
    # common-tree row the row label (GM / GT) and the run name are the same word
    # (board.sh tree names the run after its row), so a board run doubles the label:
    # 'GM GM rc=0 verdict=done ...', 'GT GT ...'; a run named by its tool carries it
    # once: 'GM glmark2 ...', 'GT gl_test ...'. The backreference accepts each label
    # doubled, and the tool name keeps the single form.
    for m in re.finditer(r"^(GM|GT)\s+(glmark2|gl_test|\1)\b.*?\bverdict=(\w+)", text, re.M):
        verdicts[m.group(1)] = m.group(3)
    for lab, name in (("GM", "glmark2"), ("GT", "gl_test")):
        v = verdicts.get(lab)
        if v is None:
            diffs.append("missing verdict: no '%s %s ... verdict=' or '%s %s ... verdict=' line"
                         % (lab, name, lab, lab))
        elif v != "done":
            diffs.append("%s %s verdict=%s, not done" % (lab, name, v))
    m = re.search(r"^\s+glmark2 score (\S+); scenes ran (\d+), failed (\d+), unsupported (\d+)", text, re.M)
    if not m:
        diffs.append("missing verdict: no 'glmark2 score ...; scenes ran ..., failed ...' line")
    else:
        ran, failed, unsup = int(m.group(2)), int(m.group(3)), int(m.group(4))
        if failed > 0:
            diffs.append("glmark2 failed %d scenes (must be 0)" % failed)
        if unsup > 0:
            diffs.append("glmark2 unsupported %d scenes (must be 0)" % unsup)
        if ran < scenes0:
            diffs.append("glmark2 ran %d scenes, the baseline %d" % (ran, scenes0))
    m = re.search(r"^\s+gl_test passed (\d+) of (\d+)\b[^\n]*?failing: ([^\n]*)", text, re.M)
    if not m:
        diffs.append("missing verdict: no 'gl_test passed P of T ... failing: ...' line")
    else:
        p, t, fl = int(m.group(1)), int(m.group(2)), m.group(3).strip()
        cases = failing_cases(fl)
        nfail = max(len(cases), t - p)
        if nfail > gtfail0:
            diffs.append("gl_test new failing case(s): %s (%d failed, the baseline %d)" % (",".join(cases) or "unnamed", nfail, gtfail0))
        if t < run0:
            diffs.append("gl_test ran %d cases, the baseline %d" % (t, run0))
        if p < passed0 and nfail <= gtfail0:
            diffs.append("gl_test passed %d of %d, the baseline %d of %d" % (p, t, passed0, run0))
    return diffs


def main(argv):
    board = "am62p"
    args = []
    i = 0
    while i < len(argv):
        if argv[i] == "--board" and i + 1 < len(argv):
            board = argv[i + 1]
            i += 2
        else:
            args.append(argv[i])
            i += 1
    if len(args) != 2 or args[0] in ("-h", "--help"):
        print(__doc__)
        return 2
    base = baseline(read_text(args[1], board), args[1])
    diffs = check(read_text(args[0], board), base)
    if diffs:
        print("check-common-unchanged: %d difference(s) from the %s baseline %s:" % (len(diffs), board, args[1]))
        for d in diffs:
            print("  - " + d)
        return 1
    print("check-common-unchanged: ok (%s: glmark2 0 failed, %d scenes; gl_test %d of %d)" % (board, base[0], base[1], base[2]))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
