#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Candidate 8 (path A, the mip chain on the PowerVR transfer queue): the
go/no-go verdict from a gl_test console log of case 252 (tqprobe).

The rule is "The go/no-go rule for the board run" in
docs/notes/pvr-tq-mipmap.md (written before any run; this script only
applies it). With R = render_us and Q = tq_us, the medians gl_test prints in

    tq-probe: render_us=<median> tq_us=<median> n=<N> verdict=<PASS|FAIL>

a line counts only if verdict=PASS, tq_us is a number and n >= 20, else the
verdict is inconclusive. rho = Q / R; the predicted saving a frame is
G = 43 x c x (1 - rho), c = 0.35 ms (case 219) unless --c says otherwise.
  go       rho <= 0.5
  no-go    rho > 2/3, or Q >= R at any distance
  no-go    0.5 < rho <= 2/3 ("no-go for now", the rule's wording)

gl_test case 252 also prints one line per timing round

    tq-round: <i> tq_us=<n> render_us=<n>

When they are present their median and IQR are reported beside the verdict;
a log without them keeps its verdict unchanged.

Usage: am62p-tq-verdict.py [--c MS] LOG
Exit 0 for go / no-go, 1 for inconclusive, 2 for a usage error.
"""
import re
import statistics
import sys

KICKS = 43
C_MS = 0.35
MIN_N = 20

LINE = re.compile(r"\btq-probe: render_us=(\d+) tq_us=(\d+|none) n=(\d+) verdict=(PASS|FAIL)\b")
ROUND = re.compile(r"\btq-round: \d+ tq_us=(\d+) render_us=(\d+)\b")
SKIP = re.compile(r"case 252 tqprobe: SKIP")


def spread(vals):
    if len(vals) < 4:
        return "n/a"
    q = statistics.quantiles(vals, n=4, method="inclusive")
    return "median %.0f us, IQR %.0f us (%d rounds)" % (statistics.median(vals), q[2] - q[0], len(vals))


def verdict(text, c_ms):
    lines = text.splitlines()
    found = [m for m in map(LINE.search, lines) if m]
    if not found:
        why = "case 252 was skipped (CONFIG_GL_TEST_PVR_TQ off)" if any(SKIP.search(x) for x in lines) \
            else "no 'tq-probe:' line in the log (case 252 did not run)"
        return "inconclusive", why
    m = found[-1]
    r, q, n, v = int(m[1]), m[2], int(m[3]), m[4]
    rounds = [(int(x[2]), int(x[1])) for x in map(ROUND.search, lines) if x]  # (render, tq)
    extra = ""
    if rounds:
        extra = "; render " + spread([a for a, _ in rounds]) + "; tq " + spread([b for _, b in rounds])
    if v != "PASS":
        return "inconclusive", "verdict=FAIL (the TQ result differs from the render's, or no TQ job ran)" + extra
    if q == "none":
        return "inconclusive", "tq_us=none" + extra
    if n < MIN_N:
        return "inconclusive", "n=%d is under %d rounds" % (n, MIN_N) + extra
    if r == 0:
        return "inconclusive", "render_us=0" + extra
    q = int(q)
    rho = q / r
    g = KICKS * c_ms * (1 - rho)
    facts = "R=%d us Q=%d us rho=%.3f G=%.1f ms a frame (c=%.2f ms)%s" % (r, q, rho, g, c_ms, extra)
    if q >= r:
        return "no-go", "Q >= R, a TQ job costs at least the render kick: " + facts
    if rho <= 0.5:
        return "go", "rho <= 0.5: " + facts
    if rho > 2 / 3:
        return "no-go", "rho > 2/3: " + facts
    return "no-go", "0.5 < rho <= 2/3, no-go for now: " + facts


def main(argv):
    c_ms = C_MS
    args = argv[1:]
    if len(args) >= 2 and args[0] == "--c":
        try:
            c_ms = float(args[1])
        except ValueError:
            args = []
        args = args[2:] if args else []
    if len(args) != 1:
        print(__doc__.split("Usage:")[1].strip().splitlines()[0], file=sys.stderr)
        return 2
    try:
        with open(args[0], encoding="utf-8", errors="replace") as f:
            text = f.read()
    except OSError as e:
        print("am62p-tq-verdict: %s" % e, file=sys.stderr)
        return 2
    word, why = verdict(text, c_ms)
    print("tq-verdict: %s: %s" % (word, why))
    return 1 if word == "inconclusive" else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
