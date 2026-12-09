#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Rebuild each run's console.txt of an Armadillo-X2 tree record from ONE
continuous capture of the lease's console.

  tools/cts/x2-console-split.py [--stamp HH:MM:SS] <capture> <record-dir>

Why: a lent task machine gets the X2 console only through the lease's console
tool; the runner's own console.txt of an entry can then hold parts of its
neighbours (the file it reads lags behind the board). The one continuous
capture does not. This tool cuts it at the jump lines (the kernel's "sysrq:
Trigger a crash" line, one per entry), from one jump line to the next (the
last to the end), matches the segments to the run directories of <record-dir>
by selector ("deqp: selector N" in the segment, "sel=N" in the run's
meta.txt) and writes each run's console.txt in the form board.sh's
x2_console_log_read writes ("HH:MM:SS line", CRs removed; the stamp is the
time of this run of the tool, or --stamp).

It refuses, writing nothing, when: the capture has no jump line; the number
of segments differs from the number of run directories; a segment has no
"deqp: selector N" or one that no run has (or two runs share); a run has no
sel= in its meta.txt; or a segment's selector is not its run's (runs are
taken in directory-name order, which is time order). meta.txt, snvs.txt and
kexec.log are not touched. One verdict line per run goes to stdout; exit 0
when every run is written, 1 on a refusal, 2 on a usage error.
"""
import argparse
import os
import re
import sys
import time

JUMP = b'sysrq: Trigger a crash'
SEL = re.compile(rb'deqp: selector (\d+)\b')


def split(data):
    """The segments: from each jump line's start to the next one's."""
    starts = []
    pos = 0
    while True:
        i = data.find(JUMP, pos)
        if i < 0:
            break
        starts.append(data.rfind(b'\n', 0, i) + 1)
        pos = data.find(b'\n', i) + 1 or len(data)
        if pos >= len(data):
            break
    ends = starts[1:] + [len(data)]
    return [data[a:b] for a, b in zip(starts, ends)]


def runs_of(rec):
    out = []
    for name in sorted(os.listdir(rec)):
        meta = os.path.join(rec, name, 'meta.txt')
        if not os.path.isfile(meta):
            continue
        sel = None
        with open(meta, errors='replace') as f:
            for line in f:
                if line.startswith('sel='):
                    sel = line[4:].strip()
        out.append((name, sel))
    return out


def render(seg, stamp):
    text = seg.replace(b'\r', b'')
    lines = text.split(b'\n')
    if lines and lines[-1] == b'':
        lines.pop()
    st = stamp.encode() + b' '
    return b''.join(st + ln + b'\n' for ln in lines), len(lines)


def main(argv):
    ap = argparse.ArgumentParser(
        description=__doc__.split('\n\n')[0] + '\n\nSee the header of this file.',
        formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('capture', help='the one continuous console capture')
    ap.add_argument('record_dir', help='directory of the tree record (run directories with meta.txt)')
    ap.add_argument('--stamp', default=time.strftime('%H:%M:%S'),
                    help='the HH:MM:SS written before each line (default: now)')
    a = ap.parse_args(argv)
    if not re.fullmatch(r'\d\d:\d\d:\d\d', a.stamp):
        ap.error('--stamp is HH:MM:SS')
    try:
        data = open(a.capture, 'rb').read()
        runs = runs_of(a.record_dir)
    except OSError as e:
        print('x2-console-split: %s' % e, file=sys.stderr)
        return 2

    def refuse(msg):
        print('x2-console-split: REFUSED: %s; nothing written' % msg, file=sys.stderr)
        return 1

    segs = split(data)
    if not segs:
        return refuse('no "sysrq: Trigger a crash" jump line in the capture')
    if len(segs) != len(runs):
        return refuse('%d jump(s) in the capture, %d run directories' % (len(segs), len(runs)))
    sels = [s for _, s in runs]
    if any(s is None for s in sels):
        return refuse('run %s has no sel= in its meta.txt' % runs[sels.index(None)][0])
    if len(set(sels)) != len(sels):
        return refuse('two run directories share a selector')
    bysel = {}
    for i, seg in enumerate(segs):
        m = SEL.search(seg)
        if not m:
            return refuse('segment %d has no "deqp: selector N" line' % i)
        n = m.group(1).decode()
        if n not in sels:
            return refuse('segment %d has selector %s, no run has it' % (i, n))
        if n in bysel:
            return refuse('selector %s appears in two segments' % n)
        bysel[n] = seg
    for (name, sel) in runs:
        if sel not in bysel:
            return refuse('run %s: no segment has its selector %s' % (name, sel))
    pairs = [(name, sel, segs[i]) for i, (name, sel) in enumerate(runs)]
    for name, sel, seg in pairs:
        if bysel[sel] is not seg:
            return refuse('run %s (selector %s) is not in the segment at its position' % (name, sel))
    for name, sel, seg in pairs:
        body, n = render(seg, a.stamp)
        with open(os.path.join(a.record_dir, name, 'console.txt'), 'wb') as f:
            f.write(body)
        print('x2-console-split %s selector %s: ok, %d lines' % (name, sel, n))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
