#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The one check of the committed table against the committed mustpass list
# (exit 0; no count pinned). imx8mp-gles3-gen-selftest.sh checks the table
# is the generator's output; the self-tests of this checker use frozen copies.
# gate-row: row: tools   imx8mp-gles3-tree.txt selects every gles3-mustpass.txt case once (check-imx8mp-gles3-tree.py)
# gate-row: run: python3 -I tools/cts/check-imx8mp-gles3-tree.py -q
# gate-row: rowkey: key_python_row tools/cts/check-imx8mp-gles3-tree.py tools/cts/imx8mp-gles3-tree.txt tools/cts/gles3-mustpass.txt
# gate-row: reads: tools/cts/check-imx8mp-gles3-tree.py tools/cts/imx8mp-gles3-tree.txt tools/cts/gles3-mustpass.txt
"""Check a dEQP table file (one CONFIG_DEQP_CASE_TABLE entry per line) against a mustpass list.

  check-imx8mp-gles3-tree.py [--table tools/cts/imx8mp-gles3-tree.txt] [--mustpass tools/cts/gles3-mustpass.txt]

Every mustpass case must match exactly one entry (dEQP's filter: comma-separated patterns, '*' matches any
run of characters, the match is on the whole case name); an entry is at most 2035 characters (arg[2048] of
driver/samples/zephyr/deqp/src/main.cpp) and there are at most 256 entries (the selector is 8 bits).
Prints one line per entry (index, length, mustpass cases) and the verdict; exit 0 only if all hold.
"""
import argparse, bisect, os, re, sys

MAX_LEN, MAX_ENTRIES = 2035, 256

def main():
    here = os.path.dirname(os.path.abspath(__file__))
    ap = argparse.ArgumentParser()
    ap.add_argument('--table', default=os.path.join(here, 'imx8mp-gles3-tree.txt'))
    ap.add_argument('--mustpass', default=os.path.join(here, 'gles3-mustpass.txt'))
    ap.add_argument('-q', '--quiet', action='store_true', help='no per-entry lines')
    a = ap.parse_args()
    cases = [l.strip() for l in open(a.mustpass) if l.strip() and not l.startswith('#')]
    entries = [l.rstrip('\n') for l in open(a.table) if l.strip() and not l.lstrip().startswith('#')]
    bad = []
    pats = []  # (entry index, text before the first '*', regex)
    for i, e in enumerate(entries):
        if len(e) > MAX_LEN:
            bad.append('entry %d is %d characters (max %d)' % (i, len(e), MAX_LEN))
        for p in e.split(','):
            if not p:
                bad.append('entry %d has an empty pattern' % i)
                continue
            pats.append((i, p.split('*')[0], re.compile('^' + '.*'.join(re.escape(x) for x in p.split('*')) + '$')))
    if len(entries) > MAX_ENTRIES:
        bad.append('%d entries (max %d)' % (len(entries), MAX_ENTRIES))
    per = [0] * len(entries)
    unmatched, multi = [], []
    # A pattern is tried only on the cases that begin with its text before the
    # first '*', found by bisection in the sorted list (each pattern on each
    # case cost 9 s for the 133 entries and 42,810 cases).
    order = sorted(range(len(cases)), key=cases.__getitem__)
    keys = [cases[k] for k in order]
    hits = [set() for _ in cases]
    for i, lit, r in pats:
        j = bisect.bisect_left(keys, lit)
        while j < len(keys) and keys[j].startswith(lit):
            if r.match(keys[j]):
                hits[order[j]].add(i)
            j += 1
    for c, hit in zip(cases, hits):
        if not hit:
            unmatched.append(c)
        elif len(hit) > 1:
            multi.append((c, sorted(hit)))
        else:
            per[hit.pop()] += 1
    if not a.quiet:
        for i, e in enumerate(entries):
            print('entry %3d  %4d chars  %5d cases  %s' % (i, len(e), per[i], e.split(',')[0]))
    for c in unmatched[:10]:
        bad.append('not matched: ' + c)
    for c, h in multi[:10]:
        bad.append('matched by entries %s: %s' % (h, c))
    if unmatched: bad.append('%d mustpass cases matched by no entry' % len(unmatched))
    if multi: bad.append('%d mustpass cases matched by more than one entry' % len(multi))
    print('mustpass %d, entries %d (max %d), longest entry %d chars (max %d), largest entry %d cases, matched exactly once %d'
          % (len(cases), len(entries), MAX_ENTRIES, max(map(len, entries), default=0), MAX_LEN,
             max(per, default=0), sum(per)))
    for b in bad:
        print('FAIL:', b)
    print('OK' if not bad else 'FAILED')
    return 1 if bad else 0

if __name__ == '__main__':
    sys.exit(main())
