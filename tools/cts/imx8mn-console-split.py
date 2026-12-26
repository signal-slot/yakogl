#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Cut ONE continuous console capture of an i.MX 8M Nano multi-boot tree run
into one eNN.console.txt per table entry.

  tools/cts/imx8mn-console-split.py (--count N | --table FILE) <capture> <outdir>

A whole dEQP-GLES2 tree runs in one boot per table entry (the image picks the
entry from the selector and prints "deqp: selector N"). Between entries the
console carries the image's "sample done (<rc>): resetting the SoC", U-Boot's
banner and boot.scr's own lines. An entry's part is what slices.py cases reads:
from the line holding "sample: build tree=" to the line holding "sample done"
(both included); a part that meets the next "sample: build tree=" first, or the
end of the capture, ends there. CRs are removed; lines are otherwise as captured.

The entry of a part is its first "deqp: selector N". A part is complete when it
has a "deqp: summary:" line. --table FILE counts the non-comment, non-blank
lines (tools/cts/imx8mp-full-tree.txt); --count N gives the number directly.

Reported, never guessed: an entry with no part (missing), a part without a
selector, a selector >= the count, an entry whose parts are all cut short (no
"deqp: summary:"). An entry that ran twice keeps its last complete part (a note
names it). Complete entries are written to <outdir>/eNN.console.txt (NN
two-digit, the entry number); exit 0 when all N are complete, 1 otherwise,
2 on a usage or read error.
"""
import argparse
import os
import re
import sys

BUILD = re.compile(rb'sample: build tree=')
DONE = re.compile(rb'sample done')
SEL = re.compile(rb'deqp: selector (\d+)\b')
SUMMARY = re.compile(rb'deqp: summary:')


def parts(data):
    """[(lines)] one per 'sample: build tree=' line; each ends at 'sample done'
    (included) or before the next build line or at the end."""
    out, cur = [], None
    for ln in data.replace(b'\r', b'').split(b'\n'):
        if BUILD.search(ln):
            if cur is not None:
                out.append(cur)
            cur = [ln]
        elif cur is not None:
            cur.append(ln)
            if DONE.search(ln):
                out.append(cur)
                cur = None
    if cur is not None:
        out.append(cur)
    return out


def split(data, count):
    """(chosen {entry: lines}, notes, problems)"""
    runs, notes, problems = {}, [], []
    for i, p in enumerate(parts(data)):
        text = b'\n'.join(p)
        m = SEL.search(text)
        if not m:
            problems.append('part %d (capture order) has no "deqp: selector N"' % i)
            continue
        n = int(m.group(1))
        if n >= count:
            problems.append('part %d has selector %d, the table has %d entries' % (i, n, count))
            continue
        runs.setdefault(n, []).append((i, p, bool(SUMMARY.search(text))))
    chosen = {}
    for n in range(count):
        rs = runs.get(n, [])
        if not rs:
            problems.append('entry %02d: missing (no part with selector %d)' % (n, n))
            continue
        good = [r for r in rs if r[2]]
        if not good:
            problems.append('entry %02d: cut short in all %d part(s) (no "deqp: summary:")' % (n, len(rs)))
            continue
        if len(rs) > 1:
            notes.append('entry %02d: ran %d times, kept the complete part %d' % (n, len(rs), good[-1][0]))
        chosen[n] = good[-1][1]
    return chosen, notes, problems


def table_count(path):
    with open(path, errors='replace') as f:
        return sum(1 for ln in f if ln.strip() and not ln.lstrip().startswith('#'))


def main(argv):
    ap = argparse.ArgumentParser(
        description=__doc__.split('\n\n')[0] + '\n\nSee the header of this file.',
        formatter_class=argparse.RawDescriptionHelpFormatter)
    g = ap.add_mutually_exclusive_group(required=True)
    g.add_argument('--count', type=int, help='number of table entries')
    g.add_argument('--table', help='table file whose non-comment lines are the entries')
    ap.add_argument('capture')
    ap.add_argument('outdir')
    a = ap.parse_args(argv)
    try:
        count = a.count if a.count is not None else table_count(a.table)
        with open(a.capture, 'rb') as f:
            data = f.read()
    except OSError as e:
        print('imx8mn-console-split: %s' % e, file=sys.stderr)
        return 2
    if count < 1:
        print('imx8mn-console-split: the table has no entry', file=sys.stderr)
        return 2
    chosen, notes, problems = split(data, count)
    os.makedirs(a.outdir, exist_ok=True)
    for n, lines in sorted(chosen.items()):
        body = b'\n'.join(lines).rstrip(b'\n') + b'\n'
        with open(os.path.join(a.outdir, 'e%02d.console.txt' % n), 'wb') as f:
            f.write(body)
        print('imx8mn-console-split e%02d: ok, %d lines' % (n, len(lines)))
    for s in notes:
        print('imx8mn-console-split: note: %s' % s)
    for s in problems:
        print('imx8mn-console-split: PROBLEM: %s' % s, file=sys.stderr)
    return 1 if problems else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
