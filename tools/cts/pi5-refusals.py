#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""pi5-refusals.py - name the refusals of a Pi 5 dEQP run: expected, new, missing.

    python3 -I tools/cts/pi5-refusals.py [--families FILE] LABEL=FILE...

LABEL is the image label of tools/cts/pi5-full-tree.txt (SMALL, D, T1, ...)
and FILE a record's refusal lines in the form cts-refusals.py's work reads:
"<case><TAB><reason>" per line (refusals.tsv; a header "case<TAB>refusal" is
skipped). A line without a TAB that holds "draw refused: <reason>" (the
product's log line, src/v3d/table71.rs REFUSAL_PREFIX) counts as a refusal of
no known case. pi5-family-refusals.txt says what is expected.

Per image it prints the refusals by family (expected), the new causes (text
matches no family, or a family's text on a case outside its cases) and the
expected cases or counts that did not appear. Exit 0 when nothing is new and
nothing is missing, 1 otherwise, 2 on a usage or file error.
"""
import argparse
import fnmatch
import os
import sys

PREFIX = 'draw refused: '


def die(msg):
    print(f'pi5-refusals: {msg}', file=sys.stderr)
    sys.exit(2)


def load_families(path):
    fams = []
    for n, line in enumerate(open(path, encoding='utf-8'), 1):
        if line.startswith('#') or not line.strip():
            continue
        f = line.rstrip('\n').split('\t')
        if len(f) != 4:
            die(f'{path}:{n}: want 4 TAB fields, got {len(f)}')
        fams.append({'image': f[0], 'family': f[1], 'text': f[2], 'cases': f[3]})
    return fams


def load_record(path):
    rows = []
    for line in open(path, encoding='utf-8', errors='replace'):
        line = line.rstrip('\n')
        if '\t' in line:
            case, reason = line.split('\t', 1)
            if case == 'case':
                continue
            rows.append((case, reason))
        elif PREFIX in line:
            rows.append(('?', line.split(PREFIX, 1)[1]))
    return rows


def case_ok(fam, case):
    c = fam['cases']
    if c == '*' or c.isdigit():
        return True
    if case == '?':
        return True
    return any(fnmatch.fnmatchcase(case, g) for g in c.split(','))


def analyse(label, rows, fams):
    mine = [f for f in fams if fnmatch.fnmatchcase(label, f['image'])]
    seen = {id(f): set() for f in mine}
    new = []
    for case, reason in rows:
        fam = next((f for f in mine if f['text'] in reason and case_ok(f, case)), None)
        if fam is None:
            new.append((case, reason))
        else:
            seen[id(fam)].add(case)
    return mine, seen, new


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--families', default=os.path.join(os.path.dirname(os.path.abspath(__file__)),
                                                      'pi5-family-refusals.txt'))
    ap.add_argument('records', nargs='+', metavar='LABEL=FILE')
    a = ap.parse_args()
    try:
        fams = load_families(a.families)
    except OSError as e:
        die(str(e))
    bad = False
    for spec in a.records:
        label, eq, path = spec.partition('=')
        if not eq or not label:
            die(f'{spec}: want LABEL=FILE')
        try:
            rows = load_record(path)
        except OSError as e:
            die(str(e))
        mine, seen, new = analyse(label, rows, fams)
        print(f'image {label}: {len(rows)} refusal(s)')
        missing = []
        for f in mine:
            got = seen[id(f)]
            n = len(got)
            if f['cases'] == '*':
                print(f'  expected  {f["family"]}: {n} case(s) (any case)')
            elif f['cases'].isdigit():
                want = int(f['cases'])
                print(f'  expected  {f["family"]}: {n} of {want} case(s)')
                if n != want:
                    missing.append(f'{f["family"]}: {want} expected, {n} seen')
            else:
                want = f['cases'].split(',')
                print(f'  expected  {f["family"]}: {n} case(s) of {len(want)} glob(s)')
                for g in want:
                    if not any(fnmatch.fnmatchcase(c, g) for c in got):
                        missing.append(f'{f["family"]}: {g}')
        for case, reason in new:
            print(f'  NEW       {case}\t{reason}')
        for m in missing:
            print(f'  MISSING   {m} (expected, did not appear)')
        if new or missing:
            bad = True
    sys.exit(1 if bad else 0)


if __name__ == '__main__':
    main()
