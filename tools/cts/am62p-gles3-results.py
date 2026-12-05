#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Compute the AM62P ES 3.0 whole-tree counts of RESULTS.md from the not-pass TSV.

  python3 -I tools/cts/am62p-gles3-results.py [--tsv docs/es3/am62p-gles3-notpass.tsv]
      [--tree tools/cts/am62p-gles3-tree.txt] [--mustpass FILE]
      [--expect-total 42810] [--commit SHA] [--markdown] | --self-test

It writes nothing: the 'ES 3.0: dEQP-GLES3 (stage 4)' rows of tools/cts/RESULTS.md
and the summary of tools/cts/STATUS.md are edited by hand from this output (the
results-update item), never by a script here.

Inputs and their formats (all read, none written):
  NOTPASS.tsv  docs/es3/am62p-gles3-notpass.tsv, the every-mustpass-case-that-is-
               not-Pass list gles3-notpass.py writes. Comment lines ('#') hold
               the header: '# rows A-B: build <sha>, run <date>' names the build
               and the board date of the tree rows A..B (counted from 0 over the
               tree's rows; a row re-split after the run counts once, its parts
               'Na, Nb, ...' follow it), and the data lines are
               '<outcome>\\t<case>[\\t<message>[\\t<family>]]' with the outcome one
               of Fail, NotSupported, QualityWarning, NoResult.
  TREE.txt     tools/cts/am62p-gles3-tree.txt, the image rows (one
               CONFIG_DEQP_CASE line per image), read as check-gles3-tree.py
               reads them: its line count is the image count and each of its
               row regexes says which mustpass cases the image ran.
  MUSTPASS     tools/cts/gles3-mustpass.txt, one case name per line; its count
               is the total the five counts must add up to (42,810 at
               VK-GL-CTS 93bca01, counted and not hard-coded; --expect-total
               says which number the sum is checked against).

Output. Pass is counted nowhere: the TSV holds every case that is not Pass, so
Pass = total - (the TSV's rows) and the five add up to the total by
construction. What the sum check proves is that the total is the number
expected; what keeps that a true statement about the board is the rest — a
case listed twice, a case that is not in the mustpass list, a case no image of
the tree ran and more non-Pass rows than mustpass cases are each an error, not
a warning. The outcome rows are counted as the TSV has them (gles3-notpass.py's
norm() already folded CompatibilityWarning into QualityWarning and the raw
error words into Fail).

The whole-tree build is the build of the TSV header that covers the most tree
rows, the same rule gles3-status-section.py's and check-gles3-notpass-run.py's
use: the per-row reruns on other builds do not decide it. --commit overrides it.
Every header range whose build is another one is a rerun and is printed with
its own commit, the rows it covers and how many TSV rows fall in it; the rows
the header names no build for are listed too.

Exit 0 when there is no problem, 1 when the five counts do not add up to
--expect-total or a TSV row names a tree row that does not exist (the problems
are printed, one per line), 2 when an input cannot be read or the TSV header is
malformed. --markdown prints only the RESULTS.md table row
'| Pass | Fail | NotSupported | QualityWarning | No result |', and still exits
with the code the checks gave.
"""
import argparse
import collections
import importlib.util
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
EXPECT_TOTAL = 42810
COLS = ['Pass', 'Fail', 'NotSupported', 'QualityWarning', 'No result']


def load(name):
    spec = importlib.util.spec_from_file_location(name.replace('-', '_'),
                                                  os.path.join(HERE, name + '.py'))
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


def read(path):
    with open(path, encoding='utf-8') as f:
        return f.read()


def head_lines(tsv):
    """The '#' comment lines of a not-pass TSV, as gles3-notpass.py reads them."""
    return [l for l in tsv.splitlines() if l.startswith('#')]


def tree_rows(tree_text, tool):
    """[regex per image row] of a tree table's text, as check-gles3-tree.py
    builds it: a row's regex matches exactly the cases its image ran."""
    return [tool.row_regex(filt) for _lab, _note, filt in tool.read_table(tree_text)]


def case_rows(regexes, order):
    """({case: tree row}, [problems]) of the TSV's rows (line, case) against
    the tree. A case no image ran, or one two images both ran, names no tree
    row: the tree gives every mustpass case to exactly one image."""
    owner, problems = {}, []
    for n, case in order:
        hit = [i for i, rx in enumerate(regexes) if rx.match(case)]
        if len(hit) == 1:
            owner[case] = hit[0]
        elif not hit:
            problems.append('line %d: %s matches no image of the tree' % (n, case))
        else:
            problems.append('line %d: %s matches images %d and %d' % (n, case, hit[0], hit[1]))
    return owner, problems


def ranges_of(tsv, ntree, notpass):
    """([(lo, hi, sha, date)], bases, nbase): the header's row ranges in base
    rows and the base row of every tree row, as check-gles3-notpass-run.py
    reads them (a re-split row counts once, its parts follow it)."""
    head = head_lines(tsv)
    resplit = notpass.header_resplits(head)
    bases, nbase = notpass.row_bases(ntree, resplit)
    return notpass.header_ranges(head, nbase), bases, nbase


def whole_tree_build(ranges):
    """(sha, rows, date) of the build covering the most tree rows; a tie in
    rows goes to the newer run, then to the sha (the rule of
    gles3-status-section.py's whole_tree_build)."""
    rows = collections.Counter()
    for lo, hi, sha, _date, _rs in ranges:
        rows[sha] += hi - lo + 1
    _lo, _hi, sha, date, _rs = max(ranges, key=lambda r: (rows[r[2]], r[3], r[2]))
    return sha, rows[sha], date


def compute(tsv, tree, mustpass, expect=EXPECT_TOTAL, commit=None):
    """The whole result as a dict; every complaint is in res['problems']."""
    rs = load('gles3-results-section')
    notpass = load('gles3-notpass')
    tool = load('check-gles3-tree')

    counts, _noresult, _header, _ranges = rs.parse(tsv)
    regexes = tree_rows(tree, tool)
    ntree = len(regexes)
    total = len(rs.lines_of(mustpass))
    problems = []

    if total != expect:
        problems.append('the mustpass list has %s cases, expected %s'
                        % (rs.num(total), rs.num(expect)))

    seen, order = {}, []
    for k, line in enumerate(tsv.splitlines(), 1):
        if not line.strip() or line.startswith('#'):
            continue
        case = line.split('\t')[1].strip() if len(line.split('\t')) > 1 else ''
        if not case:
            problems.append('line %d has no case name' % k)
            continue
        if case in seen:
            problems.append('line %d: %s is listed twice (first on line %d)' % (k, case, seen[case]))
            continue
        seen[case] = k
        order.append((k, case))
    owner, bad = case_rows(regexes, order)
    problems.extend(bad)

    listed = set(rs.lines_of(mustpass))
    outside = [c for _k, c in order if c not in listed]
    if outside:
        problems.append('%d TSV cases are not in the mustpass list, first: %s'
                        % (len(outside), outside[0]))

    rest = sum(counts.values())
    if rest > total:
        problems.append('%s non-Pass rows exceed the %s mustpass cases'
                        % (rs.num(rest), rs.num(total)))

    try:
        ranges, bases, nbase = ranges_of(tsv, ntree, notpass)
    except notpass.NotpassError as e:
        raise ValueError('the TSV header: %s' % e)
    if not ranges:
        problems.append('the TSV header names no build (no "# rows A-B: build X, run Y" line)')

    build_of = {}
    for lo, hi, sha, date, _rs in ranges:
        for r in range(lo, hi + 1):
            build_of[r] = (sha, date)

    main_sha, main_rows, main_date = (commit, ntree, None) if commit else \
        ((None, 0, None) if not ranges else whole_tree_build(ranges))

    per_case = collections.Counter()
    unnamed = collections.Counter()
    for _k, case in order:
        row = owner.get(case)
        base = bases[row] if row is not None else None
        if base is None:
            continue
        if build_of.get(base, (None,))[0] != main_sha:
            per_case[base] += 1
        if base not in build_of:
            unnamed[base] += 1

    reruns = []
    for lo, hi, sha, date, _rs in ranges:
        if sha == main_sha:
            continue
        reruns.append((lo, hi, sha, date,
                       sum(1 for b in bases if lo <= b <= hi),
                       sum(per_case.get(b, 0) for b in range(lo, hi + 1))))
    unnamed_rows = [r for r in range(nbase) if r not in build_of]

    nums = [total - rest] + [counts[k] for k in rs.OUTCOMES]
    if sum(nums) != expect:
        problems.append('the five counts add up to %s, expected %s'
                        % (rs.num(sum(nums)), rs.num(expect)))

    return {
        'total': total, 'expect': expect, 'images': ntree, 'rest': rest,
        'counts': counts, 'nums': nums, 'pass': total - rest,
        'commit': main_sha, 'commit_rows': main_rows, 'commit_date': main_date,
        'ranges': ranges, 'reruns': reruns, 'unnamed': unnamed_rows,
        'unnamed_cases': sum(unnamed.values()), 'cases': len(order),
        'problems': problems, 'num': rs.num,
    }


def spans(rows):
    """[48, 49] -> '48, 49'; [1, 2, 3] -> '1-3'; [] -> '-'."""
    out, run = [], []

    def flush():
        if run:
            out.append('%d' % run[0] if len(run) == 1 else '%d-%d' % (run[0], run[-1]))

    for r in sorted(set(rows)):
        if run and r == run[-1] + 1:
            run.append(r)
        else:
            flush()
            run = [r]
    flush()
    return ', '.join(out) or '-'


def plural(n, word):
    return '%s %s%s' % (n, word, '' if n == 1 else 's')


def line(label, value):
    return '%-18s %9s' % (label, value)


def render(res):
    n = res['num']
    out = [line('mustpass', '%s cases' % n(res['total'])),
           line('images', n(res['images'])),
           line('whole-tree build', '%s%s' % (
               res['commit'] or '?',
               '  (%s of %s rows, run %s)' % (n(res['commit_rows']), n(res['images']),
                                              res['commit_date']) if res['commit_date'] else '')),
           line('not-pass rows', n(res['rest'])),
           '']
    for col, val in zip(COLS, res['nums']):
        out.append(line(col, n(val)))
    total = sum(res['nums'])
    out.append('%-18s %9s   = %s expected: %s'
               % ('sum', n(total), n(res['expect']),
                  'ok' if total == res['expect'] else 'MISMATCH'))
    if res['reruns']:
        out.append('')
        out.append('rerun rows (the TSV header names another build for them):')
        for lo, hi, sha, date, nrows, ncase in res['reruns']:
            out.append('  rows %-10s %s  run %-10s %9s (%s)'
                       % (spans(range(lo, hi + 1)), sha, date, n(ncase),
                          plural(nrows, 'row')))
    if res['unnamed']:
        out.append('')
        out.append('tree rows the TSV header names no build for: %s (%s fall there)'
                   % (spans(res['unnamed']), plural(n(res['unnamed_cases']), 'TSV row')))
    return '\n'.join(out) + '\n'


def render_markdown(res):
    return '| ' + ' | '.join(res['num'](v) for v in res['nums']) + ' |\n'


# ---------------------------------------------------------------------------
# --self-test: an inline fixture of three images, five cases and four
# not-pass rows, checked through the same compute() the tool runs.
# ---------------------------------------------------------------------------
FIX_TSV = """# SPDX-License-Identifier: Apache-2.0
# dEQP-GLES3 on a fixture board: every case that is not Pass.
# rows 0-1: build aaaa1111, run 2026-01-02
# rows 2-2: build bbbb2222, run 2026-01-03
Fail\tdEQP-GLES3.functional.a.1\tboom at es3fTests.cpp:1\tRC1-int-mix
QualityWarning\tdEQP-GLES3.functional.b.1\ttolerance\tlegit-qw
NotSupported\tdEQP-GLES3.functional.c.1\tno extension\tlegit-notsupported
NoResult\tdEQP-GLES3.functional.d.1\twatchdog\t#1285-watchdog
"""
FIX_TREE = """# a fixture tree of three images
dEQP-GLES3.functional.a.*
dEQP-GLES3.functional.b.*,dEQP-GLES3.functional.c.*
dEQP-GLES3.functional.d.*
"""
FIX_MUSTPASS = "\n".join([
    'dEQP-GLES3.functional.a.1', 'dEQP-GLES3.functional.b.1',
    'dEQP-GLES3.functional.c.1', 'dEQP-GLES3.functional.d.1',
    'dEQP-GLES3.functional.d.2']) + "\n"


def self_test():
    """(ok, [lines]): the fixture, and the ways it must not pass."""
    bad = []

    def want(cond, what):
        if not cond:
            bad.append(what)

    res = compute(FIX_TSV, FIX_TREE, FIX_MUSTPASS, expect=5)
    want(res['nums'] == [1, 1, 1, 1, 1], 'the fixture counts are wrong: %s' % res['nums'])
    want(sum(res['nums']) == 5 and not res['problems'],
         'the fixture must be clean, got %s' % res['problems'])
    want(res['images'] == 3, 'the fixture has 3 images, got %d' % res['images'])
    want(res['total'] == 5, 'the fixture mustpass has 5 cases, got %d' % res['total'])
    want(res['commit'] == 'aaaa1111' and res['commit_rows'] == 2
         and res['commit_date'] == '2026-01-02',
         'the whole-tree build must be aaaa1111 of 2 rows, got %r' % (res['commit'],))
    want([(r[0], r[1], r[2]) for r in res['reruns']] == [(2, 2, 'bbbb2222')],
         'the only rerun must be row 2 on bbbb2222, got %s' % (res['reruns'],))
    want(res['reruns'][0][5] == 1, 'row 2 holds the 1 NoResult case')
    want(not res['unnamed'], 'the fixture header names every row')
    want(render_markdown(res) == '| 1 | 1 | 1 | 1 | 1 |\n',
         'the markdown row is wrong: %r' % render_markdown(res))

    # a case no image of the tree ran names a tree row that does not exist
    tsv = FIX_TSV + 'Fail\tdEQP-GLES3.functional.zzz.1\tboom\tRC1-int-mix\n'
    r = compute(tsv, FIX_TREE, FIX_MUSTPASS.replace('d.2', 'zzz.1'), expect=5)
    want(any('matches no image of the tree' in p for p in r['problems']),
         'a case outside the tree must be a problem, got %s' % r['problems'])
    want(not any('not in the mustpass list' in p for p in r['problems']),
         'the case is in the fixture mustpass, so only the tree is at fault')

    # a case listed twice is named as such; the counts are the line counts
    tsv = FIX_TSV + 'Fail\tdEQP-GLES3.functional.a.1\tboom\tRC1-int-mix\n'
    r = compute(tsv, FIX_TREE, FIX_MUSTPASS, expect=5)
    want(any('listed twice' in p for p in r['problems']),
         'a duplicate case must be a problem, got %s' % r['problems'])
    want(r['rest'] == 5 and r['pass'] == 0,
         'the counts stay the line counts: %s' % (r['nums'],))

    # a mustpass list whose count is not the expected total
    r = compute(FIX_TSV, FIX_TREE, FIX_MUSTPASS, expect=6)
    want(any('expected 6' in p and 'add up' in p for p in r['problems']),
         'a wrong --expect-total must fail the sum, got %s' % r['problems'])

    # more non-Pass rows than mustpass cases
    tsv = FIX_TSV + '\n'.join('Fail\tdEQP-GLES3.functional.a.%d\tm\tF' % i for i in range(2, 6)) + '\n'
    r = compute(tsv, FIX_TREE, FIX_MUSTPASS, expect=5)
    want(any('exceed' in p for p in r['problems']),
         'more non-Pass rows than cases must fail, got %s' % r['problems'])

    # --commit names the whole-tree build; the other ranges are reruns of it
    r = compute(FIX_TSV, FIX_TREE, FIX_MUSTPASS, expect=5, commit='bbbb2222')
    want(r['commit'] == 'bbbb2222' and r['commit_rows'] == 3,
         '--commit names the build, got %r' % (r['commit'],))
    want([(x[0], x[1], x[2]) for x in r['reruns']] == [(0, 1, 'aaaa1111')],
         'the other build is the rerun, got %r' % (r['reruns'],))

    # a re-split row counts once in the header and twice in the tree
    t = FIX_TREE + 'dEQP-GLES3.functional.d.1x*\n'
    r = compute(FIX_TSV.replace('# rows 2-2:', '# rows 2-2 (2 re-split as 2a-2b):'), t,
                FIX_MUSTPASS, expect=5)
    want(not any('names no build' in p for p in r['problems']),
         'a re-split row is named once, got %s' % r['problems'])

    return (not bad), bad


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('--tsv', default=os.path.join(ROOT, 'docs/es3/am62p-gles3-notpass.tsv'))
    ap.add_argument('--tree', default=os.path.join(HERE, 'am62p-gles3-tree.txt'))
    ap.add_argument('--mustpass', default=os.path.join(HERE, 'gles3-mustpass.txt'))
    ap.add_argument('--expect-total', type=int, default=EXPECT_TOTAL)
    ap.add_argument('--commit', help='name the whole-tree build instead of reading it '
                                     'from the TSV header')
    ap.add_argument('--markdown', action='store_true',
                    help='print only the RESULTS.md table row')
    ap.add_argument('--self-test', action='store_true', help='run the inline fixture')
    a = ap.parse_args(argv)

    if a.self_test:
        ok, bad = self_test()
        for line in bad:
            print('am62p-gles3-results: ' + line, file=sys.stderr)
        print('am62p-gles3-results: self-test %s' % ('ok' if ok else 'FAILED'))
        return 0 if ok else 1

    try:
        tsv, tree, mustpass = read(a.tsv), read(a.tree), read(a.mustpass)
    except OSError as e:
        print('am62p-gles3-results: %s' % e, file=sys.stderr)
        return 2
    try:
        res = compute(tsv, tree, mustpass, a.expect_total, a.commit)
    except ValueError as e:
        print('am62p-gles3-results: %s' % e, file=sys.stderr)
        return 2

    sys.stdout.write(render_markdown(res) if a.markdown else render(res))
    for p in res['problems']:
        print('am62p-gles3-results: ' + p, file=sys.stderr)
    return 1 if res['problems'] else 0


if __name__ == '__main__':
    sys.exit(main())