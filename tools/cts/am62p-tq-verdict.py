#!/usr/bin/env python3 -I
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Candidate 8's go/no-go verdict from a gl_test case 252 console log.

Usage: am62p-tq-verdict.py <console log>

The rule is the one in docs/notes/pvr-tq-mipmap.md, "The go/no-go rule for
the board run". It reads the one line case 252 prints (driver/tools/pvrlab/
gl_test.c):

    tq-probe: render_us=<median> tq_us=<median|none> n=<N> verdict=<PASS|FAIL>

and, with rho = tq_us / render_us (exact integer arithmetic):

  - the line counts only if verdict=PASS, tq_us is a number and n >= 20,
    otherwise: inconclusive (no verdict, fix the case and run once more);
  - go at rho <= 1/2; no-go at rho > 2/3 (Q >= R included); between: no-go
    for now.

gl_test prints the medians of the rounds and not the rounds, so this tool
has no median or IQR to compute; it does not change the rule. Prints one
line starting 'tq-verdict: go|no-go|inconclusive'. Exit 0 for go and
no-go, 1 for inconclusive, 2 for a usage or read error.
"""
import re
import sys

LINE = re.compile(r"\btq-probe: render_us=(\d+) tq_us=(\d+|none) n=(\d+) verdict=(PASS|FAIL)\b")
MIN_N = 20
COST_MS = 43 * 0.35  # the whole prize: 43 mip kicks a frame at c = 0.35 ms


def verdict(text):
    lines = [m for m in map(LINE.search, text.splitlines()) if m]
    if not lines:
        return "inconclusive", "no tq-probe line (case 252 did not run or was skipped)"
    # the last line is the run's record
    r, q, n, v = lines[-1].groups()
    if v != "PASS":
        return "inconclusive", "verdict=FAIL (the TQ result differs, or no TQ job ran)"
    if q == "none":
        return "inconclusive", "tq_us=none"
    r, q, n = int(r), int(q), int(n)
    if n < MIN_N:
        return "inconclusive", "n=%d is below %d" % (n, MIN_N)
    if r == 0:
        return "inconclusive", "render_us=0"
    rho = q / r
    g = COST_MS * (1 - rho)
    what = "rho=%.3f (tq_us=%d render_us=%d n=%d), predicted saving %.1f ms a frame" % (rho, q, r, n, g)
    if 2 * q <= r:
        return "go", what + ": rho <= 1/2"
    if 3 * q > 2 * r:
        return "no-go", what + ": rho > 2/3"
    return "no-go", what + ": 1/2 < rho <= 2/3, no-go for now"


def main(argv):
    if len(argv) != 2:
        print("usage: am62p-tq-verdict.py <console log>", file=sys.stderr)
        return 2
    try:
        with open(argv[1], encoding="utf-8", errors="replace") as f:
            text = f.read()
    except OSError as e:
        print("am62p-tq-verdict: %s" % e, file=sys.stderr)
        return 2
    word, why = verdict(text)
    print("tq-verdict: %s: %s" % (word, why))
    return 1 if word == "inconclusive" else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
