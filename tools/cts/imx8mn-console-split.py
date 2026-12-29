#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gate-row: row: tools   imx8mn-console-split self-test
# gate-row: run: python3 -I tools/cts/imx8mn-console-split.py --self-test
"""Split ONE continuous i.MX 8M Nano console capture into per-entry files.

  tools/cts/imx8mn-console-split.py [--count N] <capture> <out-dir>
  tools/cts/imx8mn-console-split.py --self-test

A whole dEQP-GLES2 tree runs in the entries of tools/cts/imx8mp-full-tree.txt,
one boot each; the image takes its entry from the selector and prints
"deqp: selector N". On the i.MX8MN (standalone boot by U-Boot, no ssh, no
kexec) the console is one stream: an entry ends with "sample done (<rc>):
resetting the SoC", then U-Boot's banner and boot.scr's lines, then the next
image. This tool cuts the stream at each "sample: build tree=" line; a part
runs to its "sample done" line (inclusive), so U-Boot's noise between boots
is dropped, or, for a part with no such line, to the next part or the end of
the capture. The selector is the "deqp: selector N" line of the part (or,
if the image printed it before the build line, the last one after the
previous part). Each entry is written as <out-dir>/eNN.console.txt (NN the
selector, two digits at least), CRs removed, the form slices.py cases reads.

It reports instead of guessing: an entry that is missing (with --count N,
0..N-1 must all be there; without, 0..highest seen), a part without a
selector, an entry that is cut short (no "sample done" or no "deqp: summary:"
line) and an entry that ran twice with no complete run or with several
differing complete runs (the last is kept, and said). An entry that ran twice
with one complete run keeps the complete one. Entries with a problem are not
written; the complete ones are. Exit 0 when every entry is written with
nothing to report, 1 when anything was reported, 2 on a usage error.
"""
import argparse
import os
import re
import sys

BUILD = b'sample: build tree='
DONE = b'sample done'
SUMMARY = b'deqp: summary:'
SEL = re.compile(rb'deqp: selector (\d+)\b')


def parts(data):
    """[(selector or None, bytes, done, summary)] in capture order."""
    data = data.replace(b'\r', b'')
    lines = data.split(b'\n')
    starts = [i for i, ln in enumerate(lines) if BUILD in ln]
    out = []
    prev_end = 0
    for k, a in enumerate(starts):
        limit = starts[k + 1] if k + 1 < len(starts) else len(lines)
        b = limit
        done = False
        for j in range(a, limit):
            if DONE in lines[j]:
                b = j + 1
                done = True
                break
        seg = lines[a:b]
        sel = None
        for ln in seg:
            m = SEL.search(ln)
            if m:
                sel = int(m.group(1))
                break
        if sel is None:  # printed before the build line: take the last one
            for ln in lines[prev_end:a]:
                m = SEL.search(ln)
                if m:
                    sel = int(m.group(1))
        body = b''.join(ln + b'\n' for ln in seg)
        out.append((sel, body, done, any(SUMMARY in ln for ln in seg)))
        prev_end = b
    return out


def run(capture, outdir, count, say=print):
    data = open(capture, 'rb').read()
    ps = parts(data)
    problems = []
    by = {}
    for i, (sel, body, done, summ) in enumerate(ps):
        if sel is None:
            problems.append('part %d (the %d-th "%s") has no "deqp: selector N" line'
                            % (i, i + 1, BUILD.decode()))
            continue
        by.setdefault(sel, []).append((body, done and summ, done, summ))
    if count is not None:
        want = list(range(count))
        for s in by:
            if s >= count:
                problems.append('entry %d is beyond --count %d' % (s, count))
    else:
        want = list(range(max(by) + 1)) if by else []
    written = 0
    os.makedirs(outdir, exist_ok=True)
    for s in sorted(set(want) | set(by)):
        runs = by.get(s)
        if not runs:
            problems.append('entry %d is missing' % s)
            continue
        full = [r for r in runs if r[1]]
        if not full:
            r = runs[-1]
            why = ('no "sample done" line' if not r[2] else 'no "deqp: summary:" line')
            problems.append('entry %d is cut short (%s)%s' % (
                s, why, ', ran %d times' % len(runs) if len(runs) > 1 else ''))
            continue
        if len(runs) > 1:
            problems.append('entry %d ran %d times; kept %s complete run'
                            % (s, len(runs), 'the last' if len(full) > 1 else 'its'))
        body = full[-1][0]
        with open(os.path.join(outdir, 'e%02d.console.txt' % s), 'wb') as f:
            f.write(body)
        written += 1
        say('imx8mn-console-split: e%02d.console.txt: %d lines'
            % (s, body.count(b'\n')))
    for p in problems:
        print('imx8mn-console-split: %s' % p, file=sys.stderr)
    # a kept complete run of a repeated entry is a report, not a failure
    bad = [p for p in problems if 'kept' not in p]
    return 1 if bad or (problems and not written) else (1 if problems else 0)


def entry(sel, rc=0, summary=True, done=True, pre=b''):
    t = pre + b'I: sample: build tree=/x\r\ndeqp: selector %d\r\n' % sel
    t += b'case a Pass\r\ncase b Pass\r\n'
    if summary:
        t += b'deqp: summary: pass=2 fail=0\r\n'
    if done:
        t += b'I: sample done (%d): resetting the SoC\r\n' % rc
    return t


NOISE = (b'\r\nU-Boot SPL 2024.04\r\nDDR training\r\n\r\nU-Boot 2024.04\r\n'
         b'Hit any key to stop autoboot:  0\r\n## Executing script at 43500000\r\n'
         b'boot.scr: loading Image\r\n')


def selftest():
    import tempfile
    fails = 0

    def check(name, cond):
        nonlocal fails
        print('  %s    %s' % ('ok  ' if cond else 'FAIL', name))
        fails += 0 if cond else 1

    def go(cap, count=None):
        with tempfile.TemporaryDirectory() as d:
            c = os.path.join(d, 'cap')
            with open(c, 'wb') as f:
                f.write(cap)
            o = os.path.join(d, 'out')
            so, se = sys.stdout, sys.stderr
            sys.stdout = sys.stderr = open(os.devnull, 'w')
            try:
                rc = run(c, o, count, say=lambda *_: None)
            finally:
                sys.stdout, sys.stderr = so, se
            files = {n: open(os.path.join(o, n), 'rb').read()
                     for n in sorted(os.listdir(o))} if os.path.isdir(o) else {}
            return rc, files

    boot0 = b'ROM\r\nU-Boot banner\r\n'
    good = boot0 + entry(0) + NOISE + entry(1) + NOISE + entry(2) + NOISE
    rc, f = go(good)
    check('three entries split, rc 0', rc == 0 and sorted(f) ==
          ['e00.console.txt', 'e01.console.txt', 'e02.console.txt'])
    e1 = f.get('e01.console.txt', b'')
    check('e01 is its part only: build line to sample done, no CR',
          e1.startswith(b'I: sample: build tree=') and e1.endswith(b'resetting the SoC\n')
          and b'\r' not in e1 and b'deqp: selector 1\n' in e1)
    check('no U-Boot noise in any file',
          not any(b'U-Boot' in v or b'boot.scr' in v for v in f.values()))
    rc, f = go(boot0 + entry(0) + NOISE + entry(2) + NOISE)
    check('missing entry reported, not made up',
          rc == 1 and sorted(f) == ['e00.console.txt', 'e02.console.txt'])
    rc, f = go(boot0 + entry(0) + NOISE + entry(1, summary=False) + NOISE
               + entry(2, summary=False, done=False))
    check('cut-short entries (summary missing, EOF) reported, not written',
          rc == 1 and sorted(f) == ['e00.console.txt'])
    rc, f = go(boot0 + entry(0) + NOISE + entry(1, summary=False) + NOISE
               + entry(1) + NOISE + entry(2) + NOISE)
    check('entry run twice keeps the complete run',
          rc == 1 and b'deqp: summary:' in f.get('e01.console.txt', b'')
          and sorted(f) == ['e00.console.txt', 'e01.console.txt', 'e02.console.txt'])
    rc, f = go(good, count=4)
    check('--count makes a missing last entry a report', rc == 1 and len(f) == 3)
    rc, f = go(boot0 + b'I: sample: build tree=/x\r\ncase a Pass\r\n')
    check('a part with no selector reported', rc == 1 and not f)
    print('imx8mn-console-split self-test: %s' % ('FAILED' if fails else 'ok'))
    return 1 if fails else 0


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__.split('\n\n')[0])
    ap.add_argument('--self-test', action='store_true')
    ap.add_argument('--count', type=int, help='the entries 0..COUNT-1 must all be present')
    ap.add_argument('capture', nargs='?')
    ap.add_argument('out_dir', nargs='?')
    a = ap.parse_args(argv)
    if a.self_test:
        return selftest()
    if not a.capture or not a.out_dir:
        ap.error('capture and out-dir are required')
    try:
        return run(a.capture, a.out_dir, a.count)
    except OSError as e:
        print('imx8mn-console-split: %s' % e, file=sys.stderr)
        return 2


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
