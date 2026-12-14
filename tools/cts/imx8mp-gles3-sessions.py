#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Plan the i.MX8MP dEQP-GLES3 board sessions: cases and estimated board seconds per table entry, a watchdog-risk flag, row ranges.

  imx8mp-gles3-sessions.py [--table T] [--mustpass M] [--record DIR] [--margin 0.8] [--window 600] [--scale 1.0]
                           [--sessions N | --session-budget SECONDS] [--overhead SECONDS]
                           [--board-slices GLOB] [--no-board-rates] [--group-rates] [--pages] [--page-seconds 91.8]
                           [--rows A..B] [--gles2] [--x2 [--x2-commit HASH8] [--x2-month YYYY-MM]
                           [--x2-headroom 1.5] [--x2-setup 600]]

No option: one TSV row per table entry: index, cases (mustpass cases the entry matches), estimated seconds,
rate source, risk (RISK when the estimate exceeds margin x window), first pattern. Lines starting with '#'
document the model and the sources of every rate. --sessions N or --session-budget S: instead print
contiguous row ranges (start..end inclusive, covering every entry once) with each range's estimated total;
--sessions minimises the largest total, --session-budget fills each range up to S seconds. --overhead adds a
fixed per-entry boot/reboot cost to the totals (default 0).

--rows A..B (inclusive, 0-based table entry indices, the TSV index column; 'N' is A..B with A=B=N) restricts the
per-entry output to those entries and --sessions/--session-budget to ranges within them (a slice's rowsN-M is
--rows N-1..M-1, see docs/es3/board-recipe-imx8mp.md). Counts and rates are computed over the whole table first, so
an entry's numbers do not depend on --rows. A bad spec or one outside the table exits 2 with a message.

--gles2 plans the ES 2.0 regression session (imx8mp-es2-regress.py: the 29 rows of imx8mp-full-tree.txt against
gles2-mustpass.txt): the default --table and --mustpass become those two files, names are dEQP-GLES2.*, and the
GLES3 board slices and the Pi 4 record are not used (their groups are other tests). Rates come from the --gles2-results
file per entry when its header has a seconds or ms column (source 'imx8mp-gles2:<file>'; the committed baseline has
none today), else they are assumed (marked 'assumed', half of 600 s over the group's table budget, as for GLES3).
The 29 rows are the whole table: '--gles2 --rows 0..28' equals '--gles2'.

--x2 lists the Armadillo-X2 sessions still to run at the campaign commit (X2_SLICES: entries 13-15, rows14-16, and
the eleven slices rows52-57 ... rows129-133; the rest of the campaign, entries 0-12 and 16-50, is recorded on the
Verdin). One TSV row per slice: slice directory name ('<month>-imx8mp-gles3-x2-<hex8>-rows<AA>-<BB>', the name
imx8mp-gles3-slice.py gives an X2 slice), rows, entry range, cases (from the table), the estimate (the entries'
est_seconds: the recorded Verdin per-case rates of their group, '--no-board-rates' drops them), the expected
failure-name page seconds (as --pages), the budget and the board.sh command line with the board name x2. The budget
is (estimate + pages) x --x2-headroom (default 1.5) + --x2-setup (default 600 s: staging, kexec boots, tally),
rounded up to 5 minutes; 'risky' names the entries over margin x window. Entries 58-66 (rows59-67, hangs), ubo and
transform_feedback carry the recipe's advice in the 'advice' column. The ranges are fixed; --rows, --sessions and
--session-budget do not apply with --x2 (exit 2). The existing invocations are unchanged.

Per entry first: an entry with its own committed measured time (back_after of its verdict line in the slices
below) is estimated as exactly that time, rate_source 'entry:<board>:rows<AA>-<BB>'; entries without one use the
per-group rates below. The rate_source column names the source of every estimate.

Rate order, per dEQP group (group_key): 1. measured on the GC7000UL (rate_source 'imx8mp:<slice>' for a Verdin
slice, 'x2:<slice>' for an Armadillo-X2 one), 2. Pi 4, 3. assumed. The GC7000UL rate comes from the committed
slices (--board-slices, default log/*-imx8mp-gles3-*-rows*, slices of any campaign commit, on either board): the
'back_after=Ns' of an entry's 'board.sh imx8mp eNN ... verdict=done' line (the Verdin i.MX8MP) or 'board.sh x2
eNN ...' line (the Armadillo-X2, same i.MX 8M Plus and GC7000UL) in the slice's verdicts.txt (the first line of
each entry; the e<NN>-p<page> lines are not entries), divided over the entry's mustpass cases. A slice directory
is named '<date>-imx8mp-gles3-[x2-]<hex8>-rows<AA>[-<BB>]' or '<date>-x2-gles3-<hex8>-rows<AA>[-<BB>]' (a one-commit X2
campaign slice: no verdicts.txt and no results.tsv; the same verbatim 'board.sh x2 eNN' lines are read from its README.md
and the counts from tally-results.tsv; verdicts.txt and results.tsv win when present) (date YYYY-MM or YYYY-MM-DD; the name carries the
campaign commit; 'x2-' is the form imx8mp-gles3-slice.py gives an Armadillo-X2 slice) and the rate source names
the board each entry was measured on: 'imx8mp:rows<AA>-<BB>' or 'x2:rows<AA>-<BB>' (a group pooled from both
boards names the board per slice). Slices naming more than one commit are refused with exit 2 and a message,
never mixed (imx8mp-gles3-merge.py --check refuses them the same way): pass an explicit --board-slices glob for
one commit when the default reaches two campaigns (--x2 narrows the default to --x2-commit's slices itself); Verdin and Armadillo-X2 slices of one commit are not mixed
that way (merge --check accepts them together too). A matched directory whose name does not follow this pattern
is skipped with a note. Entries whose cases are all of one group are pooled per group (sum of seconds / sum of
cases); entries of mixed groups give every group still without a rate their pooled per-case rate. back_after is
reboot to ssh and so INCLUDES the per-entry boot (Linux's 19-37 s plus the Zephyr boot, about 45-50 s); on a
'board.sh x2' line it is the crash-route kexec jump to ssh answering in the new Linux (the wait for Linux is
bounded by 1500 s) and it carries the boot the same way; either way the failure-name pages are not in it: the
measured rate already carries the boot, so with a measured rate do not also pass --overhead for boot (the
estimate of an entry of few cases is high, of many cases about right). --scale does not apply to measured rates.
--no-board-rates drops this step (the Pi 4 model as before). A refused X2 jump ('rc=3 verdict=refused', board.sh
wrote jump=refused and no t_reboot) did not run: it gives no rate and no fail fraction and is named on a '# note:'
line. A done line without a numeric back_after reads the slice's optional eNN.meta.txt (a return seen only over
ssh, 'ping n/a' in its timeline: 'ssh back <n>s', else t_back - t_reboot, else lost=), as imx8mp-gles3-times.py does.

--pages adds the page cost to every estimate: a failing entry is run again once per page of 6 failing-case CRCs
(imx8mp-gles3-board.sh), each page boot costing --page-seconds (default 91.8, the mean page time of the three
slices). Expected pages of an entry = ceil(cases x the group's measured fail fraction / 6), the fraction from the
slice's results.tsv (failed + noresult over begun — an Armadillo-X2 three-word row writes '-' in begun and
noresult, so begun is derived from the passed/failed/notsup/other counts as imx8mp-gles3-merge.py derives it —
pure entries pooled per group); a group without a measured fail fraction gets 0 pages. Without --pages no page
time is in the numbers.

Model: seconds = sum over the entry's cases of a seconds-per-case rate by group. Measured rate: the Pi 4
GLES3 record (log/2026-10-31-pi4-gles3-a, cycles.txt: cases and run ms per image, images = rows 9-20 of
pi4-gles3-tree.txt), times --scale (the GC7000UL/V3D ratio is unmeasured; the GC7000UL GLES2 results carry
no times). Assumed rate (marked 'assumed'): the table header's figures: AM62P texture.filtering.3d 22 s a case,
shaders 0.3 s (2,000 per window); otherwise half of window/budget of the group's table budget.
Matching is dEQP's filter as in check-imx8mp-gles3-tree.py (whole name, '*' any run, comma-separated); that
checker has no importable function, so its one-line pattern rule is repeated in compile_entry().
"""
import argparse, math, os, re, sys

HERE = os.path.dirname(os.path.abspath(__file__))
PI4_LABELS = 'FO2 FO3 FO4 FO5 FO6 FR1 FR2 LT M1 PR R1 SQ'.split()
PI4_FIRST_ROW = 9

# board slice directory name '<date>-imx8mp-gles3-[x2-]<hex8>-rows<AA>-<BB>' (date YYYY-MM or YYYY-MM-DD;
# the optional 'x2-' is the name imx8mp-gles3-slice.py gives an Armadillo-X2 slice)
# groups: 1 date, 2 board tag 'x2-' (empty for the Verdin), 3 campaign commit (8 hex), 4 'AA-BB'
# The one-commit X2 campaign slices (imx8mp-gles3-slice.py --campaign) are '<date>-x2-gles3-<hex8>-rows<NN>[-<MM>]' and,
# once renamed, '<date>-imx8mp-gles3-x2-<hex8>-rows<NN>[-<MM>]'; a single-row slice has no '-<MM>'.
SLICE_NAME = re.compile(r'(\d{4}-\d{2}(?:-\d{2})?)-(?:imx8mp-gles3-(x2-)?|x2-gles3-)([0-9a-f]{8})-rows(\d+(?:-\d+)?)$')


def slice_file(d, *names):
    """the first of names that exists in slice directory d (verdicts.txt, else the campaign writer's README.md
    whose verbatim 'board.sh x2 eNN ...' lines carry back_after; results.tsv, else tally-results.tsv), or None"""
    for n in names:
        p = os.path.join(d, n)
        if os.path.exists(p):
            return p
    return None

# an entry's verdict line: 'board.sh imx8mp e<NN> ... verdict=done ... back_after=<n>s' (the Verdin i.MX8MP) or
# 'board.sh x2 e<NN> ...' (the Armadillo-X2; board.sh's X2 targets are x2, x2-console, x2-display, as in
# imx8mp-gles3-merge.py's board_of). An e<NN>-p<page> page line does not match: the digits are followed by '-'.
# Groups: 1 board name, 2 entry index, 3 verdict word, 4 the rest of the line (back_after=<n>s, or '?s' when the
# run wrote no t_back or t_reboot).
VERDICT_LINE = re.compile(r'^board\.sh (imx8mp\S*|x2\S*) e(\d+) .*?\bverdict=(\S+)(.*)$')
BACK_AFTER = re.compile(r'\bback_after=(\d+)s')


def meta_time(p):
    """seconds of a return from a board.sh meta.txt (the optional eNN.meta.txt of a slice directory), or None.

    A refused jump (jump=refused, or refused_rc without t_reboot) and a run that did not come back (no back=1)
    have no time. A return seen only over ssh ('ping n/a' in the timeline, lost=<t> and back=1) is an ordinary
    return timed from the fields it has: 'ssh back <n>s' of the timeline, else t_back - t_reboot, else lost=
    (the ping loss, a lower bound); the ping fields are never needed. The same rule as imx8mp-gles3-times.py."""
    if not os.path.isfile(p):
        return None
    kv = {}
    for l in open(p, errors='replace'):
        k, _, v = l.rstrip('\n').partition('=')
        kv[k] = v
    if kv.get('jump', '').startswith('refused') or ('refused_rc' in kv and 't_reboot' not in kv) or kv.get('back') != '1':
        return None
    m = re.search(r'\bssh back (\d+)s', kv.get('timeline', ''))
    if m:
        return int(m.group(1))
    if kv.get('t_back', '').isdigit() and kv.get('t_reboot', '').isdigit():
        return int(kv['t_back']) - int(kv['t_reboot'])
    return int(kv['lost']) if kv.get('lost', '').isdigit() else None


def board_tag(name):
    """the board a verdict line came from, as a rate source names it: 'x2' for the Armadillo-X2 (same i.MX 8M
    Plus and GC7000UL; board.sh's first argument x2, x2-console, x2-display), 'imx8mp' for the Verdin i.MX8MP"""
    return 'x2' if name.startswith('x2') else 'imx8mp'


def num(x):
    """a results.tsv column as an int, None for '-' (the three-word record that only 'board.sh x2 tree' writes)"""
    return int(x) if x.isdigit() else None


def rate_label(comps):
    """the rate source label of a pooled group from its (slice, board) components: a group measured on one board
    names the board once ('imx8mp:rows00-02+rows03-04', 'x2:rows14-16'); a group pooled from both boards names
    the board per slice ('imx8mp:rows00-13+x2:rows14-16')"""
    boards = {bd for _, bd in comps}
    if len(boards) == 1:
        return next(iter(boards)) + ':' + '+'.join(sl for sl, _ in comps)
    return '+'.join('%s:%s' % (bd, sl) for sl, bd in comps)

# (prefix after "dEQP-GLES3.", seconds per case, why): first match wins; the rest is budget-derived
ASSUMED = [
    ('functional.texture.filtering.3d', 22.0, 'AM62P 19-25 s a case (table header)'),
    ('functional.shaders', 0.3, 'AM62P 2,000 shader cases per 600 s (table header)'),
]
# (prefix, cases per entry) as in imx8mp-gles3-gen.py BUDGET / DEFAULT
BUDGET = [('functional.texture.filtering.3d', 20), ('functional.texture.size', 30),
          ('functional.texture.format', 40), ('functional.texture.shadow', 80), ('functional.texture', 150),
          ('functional.fbo', 400), ('functional.fragment_out', 400), ('functional.fragment_ops', 500),
          ('functional.transform_feedback', 300), ('functional.ubo', 600),
          ('functional.shaders.random', 600), ('functional.shaders', 1000)]
DEFAULT_BUDGET = 800


def compile_entry(e):
    """dEQP filter -> list of regexes (same rule as check-imx8mp-gles3-tree.py)"""
    return [re.compile('^' + '.*'.join(re.escape(x) for x in p.split('*')) + '$') for p in e.split(',') if p]


def read_table(path):
    return [l.rstrip('\n') for l in open(path) if l.strip() and not l.lstrip().startswith('#')]


def read_cases(path):
    return [l.strip() for l in open(path) if l.strip() and not l.startswith('#')]


def prefix_hit(n, p):
    return n == p or n.startswith(p + '.')


def group_key(name):
    p = name.split('.', 1)[1]
    if prefix_hit(p, 'functional.fragment_ops.blend'):
        return 'functional.fragment_ops.blend'
    q = p.split('.')
    return '.'.join(q[:2]) if q[0] == 'functional' and len(q) > 1 else q[0]


def assumed_rate(name):
    n = name.split('.', 1)[1]
    for p, r, why in ASSUMED:
        if prefix_hit(n, p):
            return r, 'assumed:%s' % why.split(' (')[0]
    b = DEFAULT_BUDGET
    for p, v in BUDGET:
        if prefix_hit(n, p):
            b = v
            break
    return 0.5 * 600.0 / b, 'assumed:half of 600 s/%d' % b


def pi4_rates(rec, cases, pi4_table):
    """group key -> (s/case, source) from the Pi 4 record, and notes"""
    cyc = os.path.join(rec, 'cycles.txt')
    if not os.path.exists(cyc) or not os.path.exists(pi4_table):
        return {}, ['Pi 4 record not found (%s): every rate is assumed' % rec]
    imgs, lab = {}, None
    for l in open(cyc):
        m = re.match(r'^(\w+) sha256=', l)
        if m:
            lab = m.group(1)
            continue
        m = re.match(r'^\s+(\d+) cases in (\d+) ms', l)
        if m and lab:
            imgs[lab] = (int(m.group(1)), int(m.group(2)))
    rows = read_table(pi4_table)
    pats = {}
    for i, lab in enumerate(PI4_LABELS):
        if lab in imgs and PI4_FIRST_ROW + i < len(rows):
            pats[lab] = compile_entry(rows[PI4_FIRST_ROW + i])
    keys = {lab: set() for lab in pats}
    for c in cases:
        for lab, rs in pats.items():
            if any(r.match(c) for r in rs):
                keys[lab].add(group_key(c))
    out = {}
    # pass 1: images of a single group, pooled; pass 2: mixed images for groups still without a rate
    pool = {}
    for lab, ks in keys.items():
        if len(ks) == 1:
            pool.setdefault(next(iter(ks)), []).append(lab)
    for k, labs in pool.items():
        cs = sum(imgs[l][0] for l in labs)
        ms = sum(imgs[l][1] for l in labs)
        out[k] = (ms / 1000.0 / cs, 'pi4:' + '+'.join(labs))
    for lab, ks in keys.items():
        if len(ks) > 1:
            for k in sorted(ks):
                if k not in out:
                    out[k] = (imgs[lab][1] / 1000.0 / imgs[lab][0], 'pi4:' + lab)
    return out, []


def board_rates(glob_pat, entry_groups):
    """group key -> (s/case, source), group key -> fail fraction, notes, entry index -> (seconds, source) from the
    committed board slices (the entry's own measured time; main prefers it to the group rate).
    entry_groups: index -> {group: cases}
    Slices are named '<date>-imx8mp-gles3-[x2-]<hex8>-rows<AA>-<BB>' (any campaign commit, the Verdin or the
    Armadillo-X2); each entry's board comes from its verdict line ('board.sh imx8mp' or 'board.sh x2') and the
    rate source labels it 'imx8mp:rows<AA>-<BB>' or 'x2:rows<AA>-<BB>' (rate_label names the board per slice
    when a group is pooled from both). Slices naming more than one commit raise ValueError (two builds' rates
    must not be pooled, as imx8mp-gles3-merge.py --check refuses them; Verdin and X2 slices of one commit are
    accepted the same way merge --check accepts them); a matched directory whose name does not follow the
    pattern is skipped with a note."""
    import glob
    sec, fail = {}, {}   # entry index -> (back_after, slice, board tag); entry index -> (fails, begun)
    notes = []
    dirs, commits = [], {}   # (dir, 'rowsAA-BB'); commit -> [slice names]
    for d in sorted(glob.glob(glob_pat)):
        if not slice_file(d, 'verdicts.txt', 'README.md'):
            continue
        m = SLICE_NAME.search(os.path.basename(d))
        if not m:
            notes.append('skipped %s: the name is not <date>-imx8mp-gles3-[x2-]<hex8>-rows<AA>-<BB>' % os.path.basename(d))
            continue
        dirs.append((d, 'rows' + m.group(4)))
        commits.setdefault(m.group(3), []).append(os.path.basename(d))
    if len(commits) > 1:
        raise ValueError('the board slices under %s name %d campaign commits: %s; pass --board-slices with a glob '
                         'naming the slices of one commit (imx8mp-gles3-merge.py --check refuses mixed commits too)'
                         % (glob_pat, len(commits),
                            '; '.join('%s: %s' % (c, ' '.join(ds)) for c, ds in sorted(commits.items()))))
    for d, sl in dirs:
        mine = set()
        v = slice_file(d, 'verdicts.txt', 'README.md')
        refused = set()
        for l in open(v):
            m = VERDICT_LINE.match(l)
            if not m or int(m.group(2)) in sec:
                continue
            i = int(m.group(2))
            if m.group(3) == 'refused':
                # a refused jump (rc=3 verdict=refused): the board was not rebooted and nothing ran, so the entry
                # has no rate and no fail fraction (neither a pass nor a crash); a later line of it may still count
                refused.add(i)
                continue
            if not m.group(3).startswith('done'):
                continue   # lost, not_back, failed, ...: no time sample
            b = BACK_AFTER.search(m.group(4))
            t = int(b.group(1)) if b else meta_time(os.path.join(d, 'e%02d.meta.txt' % i))
            if t is None:
                continue
            sec[i] = (t, sl, board_tag(m.group(1)))
            mine.add(i)
        for i in sorted(refused - mine):
            notes.append('%s: e%02d refused (verdict=refused, the board was not rebooted): no measured rate'
                         % (os.path.basename(d), i))
        r = slice_file(d, 'results.tsv', 'tally-results.tsv')
        if r:
            for l in open(r):
                f = l.rstrip('\n').split('\t')
                if len(f) >= 8 and f[0].isdigit() and int(f[0]) in mine:
                    vals = [num(x) for x in f[2:8]]   # begun, passed, failed, notsup, other, noresult
                    # an Armadillo-X2 three-word row writes '-' in begun and noresult: derive begun from the
                    # counts, as imx8mp-gles3-merge.py does
                    begun = vals[0] if vals[0] is not None else sum(v for v in vals[1:5] if v is not None)
                    if begun:   # an all-'-' row (nothing recorded) has no fraction to pool
                        fail[int(f[0])] = ((vals[2] or 0) + (vals[5] or 0), begun)
    if not sec:
        return {}, {}, notes + ['no board slice with verdicts.txt or a README.md of verdict lines under %s: no measured rates' % glob_pat], {}
    pool, fpool = {}, {}
    for i, (t, sl, bd) in sec.items():
        g = entry_groups.get(i, {})
        if len(g) == 1:
            k = next(iter(g))
            a = pool.setdefault(k, [0, 0, []])
            a[0] += t
            a[1] += g[k]
            if (sl, bd) not in a[2]:
                a[2].append((sl, bd))
            if i in fail:
                b = fpool.setdefault(k, [0, 0])
                b[0] += fail[i][0]
                b[1] += fail[i][1]
    rates = {k: (t / c, rate_label(sls)) for k, (t, c, sls) in pool.items() if c}
    for i, (t, sl, bd) in sorted(sec.items()):   # mixed entries: groups without a rate share the entry's per-case time
        g = entry_groups.get(i, {})
        if len(g) > 1:
            for k in sorted(g):
                if k not in rates:
                    rates[k] = (t / sum(g.values()), bd + ':' + sl)
    own = {i: (t, 'entry:%s:%s' % (bd, sl)) for i, (t, sl, bd) in sec.items()}
    return rates, {k: f / b for k, (f, b) in fpool.items() if b}, notes, own


def gles2_times(results):
    """entry index -> seconds from a seconds or ms column of the GLES2 results file; {} when it has none"""
    if not os.path.exists(results):
        return {}
    lines = open(results).read().splitlines()
    if not lines:
        return {}
    hdr = [h.strip().lower() for h in lines[0].lstrip('# ').split('\t')]
    col, div = None, 1.0
    for j, h in enumerate(hdr):
        if 'second' in h or h in ('sec', 's', 'time'):
            col, div = j, 1.0
            break
        if h == 'ms' or h.endswith('_ms') or 'millisecond' in h:
            col, div = j, 1000.0
            break
    if col is None:
        return {}
    out = {}
    for l in lines[1:]:
        f = l.split('\t')
        if len(f) > col and f[0].isdigit():
            try:
                out[int(f[0])] = float(f[col]) / div
            except ValueError:
                pass
    return out


def parse_rows(spec, n):
    m = re.match(r'^(\d+)(?:\.\.(\d+))?$', spec)
    if not m:
        raise ValueError('bad --rows %r: expected A..B or N (0-based entry indices)' % spec)
    lo = int(m.group(1))
    hi = int(m.group(2)) if m.group(2) is not None else lo
    if lo > hi:
        raise ValueError('bad --rows %r: start above end' % spec)
    if hi >= n:
        raise ValueError('bad --rows %r: the table has entries 0..%d' % (spec, n - 1))
    return lo, hi


def time_column_note(results):
    if not os.path.exists(results):
        return 'GC7000UL GLES2 results: file not found'
    hdr = open(results).readline().lower()
    if re.search(r'second|time|\bms\b', hdr):
        return 'GC7000UL GLES2 results carry a time column, but this script does not read it yet'
    return 'GC7000UL GLES2 results (%s) carry no times: not used' % os.path.basename(results)


def split_budget(sec, budget):
    r, s, acc = [], 0, 0.0
    for i, x in enumerate(sec):
        if acc and acc + x > budget:
            r.append((s, i - 1))
            s, acc = i, 0.0
        acc += x
    r.append((s, len(sec) - 1))
    return r


def split_min_max(sec, n):
    """contiguous partition of sec into n ranges (fewer if n > len) minimising the largest sum"""
    n = max(1, min(n, len(sec)))
    lo, hi = max(sec), sum(sec)
    for _ in range(100):
        mid = (lo + hi) / 2
        if len(split_budget(sec, mid)) <= n:
            hi = mid
        else:
            lo = mid
    r = split_budget(sec, hi)
    while len(r) < n:   # split the largest multi-entry range so that exactly n come out
        cand = [k for k, (s, e) in enumerate(r) if e > s]
        if not cand:
            break
        j = max(cand, key=lambda k: sum(sec[r[k][0]:r[k][1] + 1]))
        s, e = r[j]
        best = min(range(s, e), key=lambda c: max(sum(sec[s:c + 1]), sum(sec[c + 1:e + 1])))
        r[j:j + 1] = [(s, best), (best + 1, e)]
    return r

# The Armadillo-X2 sessions of the 9bc82915 campaign still to run: (rows lo, hi as the slice name's rowsAA-BB, the
# 1-based table rows; entries lo-1..hi-1, TREE_ROWS), recipe advice (docs/es3/board-recipe-imx8mp.md)
X2_SLICES = [
    (14, 16, 'blend entries 13-15'),
    (52, 57, '-'),
    (58, 61, 'RISK: run entry 57 alone first (no hang expected), 58-60 split; a WDOG1 end is a time overrun'),
    (62, 67, 'RISK: entries 58-66 may end in a WDOG1 reset; filtering.3d about 22 s a case; run split'),
    (68, 75, '-'),
    (76, 83, '-'),
    (84, 94, '-'),
    (95, 107, 'entry 95 (basic_teximage3d) RUN_BOUND=800; a hang there points to native 3D mip addressing'),
    (108, 117, '-'),
    (118, 122, 'transform_feedback: normal entries, no hang expected; a failure may be the varying packing limit'),
    (123, 128, 'ubo: normal entries about 255 s planned; on a hang compare the last case with the uniform block size limit'),
    (129, 133, '-'),
]


def x2_sessions(a, entries, cnt, sec, egroups, failfrac, out):
    """print the X2_SLICES listing (see the module docstring); return 0"""
    h8, month = a.x2_commit, a.x2_month
    out.write('# Armadillo-X2 sessions (board name x2, same i.MX 8M Plus and GC7000UL): campaign commit %s, %d slices, '
              'one session holds the board at a time\n' % (h8, len(X2_SLICES)))
    out.write('# budget = (estimate + expected page seconds) x %g + %g s setup, rounded up to 300 s; estimate from the '
              'rates above (recorded Verdin per-case times where the group has one, else Pi 4 or assumed)\n'
              % (a.x2_headroom, a.x2_setup))
    out.write('slice\trows\tentries\tcases\test_seconds\tpage_seconds\tbudget_seconds\trisky_entries\tboard_sh\tadvice\n')
    tc = ts = tb = 0
    for lo, hi, advice in X2_SLICES:
        e0, e1 = lo - 1, hi - 1
        c = sum(cnt[e0:e1 + 1])
        est = sum(sec[e0:e1 + 1])
        exp = [sum(n * failfrac.get(k, 0.0) for k, n in egroups[i].items()) for i in range(e0, e1 + 1)]
        pages = sum((int(-(-x // 6)) if x > 0 else 0) for x in exp) * a.page_seconds
        budget = math.ceil(((est + pages) * a.x2_headroom + a.x2_setup) / 300.0) * 300
        risky = [str(i) for i in range(e0, e1 + 1) if sec[i] > a.margin * a.window]
        name = '%s-imx8mp-gles3-x2-%s-rows%02d-%02d' % (month, h8, lo, hi)
        cmd = ('TREE_ROWS=%d-%d tools/board.sh x2 tree tools/cts/imx8mp-gles3-tree.txt records/x2/es3-%s-rows%02d-%02d'
               % (e0, e1, h8, lo, hi))
        out.write('%s\trows%02d-%02d\t%d..%d\t%d\t%.0f\t%.0f\t%d\t%s\t%s\t%s\n'
                  % (name, lo, hi, e0, e1, c, est, pages, budget, ','.join(risky) or '-', cmd, advice))
        tc, ts, tb = tc + c, ts + est, tb + budget
    out.write('# total: %d cases, %.0f s estimated, %d s budgeted\n' % (tc, ts, tb))
    return 0


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('--table', default=None, help='default imx8mp-gles3-tree.txt (imx8mp-full-tree.txt with --gles2)')
    ap.add_argument('--mustpass', default=None, help='default gles3-mustpass.txt (gles2-mustpass.txt with --gles2)')
    ap.add_argument('--record', default=os.path.join(HERE, 'log', '2026-10-31-pi4-gles3-a'))
    ap.add_argument('--pi4-table', default=os.path.join(HERE, 'pi4-gles3-tree.txt'))
    ap.add_argument('--gles2-results', default=os.path.join(HERE, 'log', '2026-10-03-imx8mp-gles2-29460f96', 'results.tsv'))
    ap.add_argument('--board-slices', default=None,
                    help='(default log/*-imx8mp-gles3-*-rows*; with --x2 only the slices of --x2-commit) '
                         'glob of the committed board slice directories (verdicts.txt, results.tsv) for the measured '
                         'rates; slices of any campaign commit and of either GC7000UL board (board.sh imx8mp or '
                         'board.sh x2), but more than one commit among them is refused')
    ap.add_argument('--no-board-rates', action='store_true', help='ignore the board slices (Pi 4 and assumed rates only)')
    ap.add_argument('--pages', action='store_true', help='add the expected failure-name page cost to every estimate')
    ap.add_argument('--page-seconds', type=float, default=91.8, help='seconds per page boot (default 91.8, the measured mean)')
    ap.add_argument('--margin', type=float, default=0.8, help='risk when the estimate exceeds margin x window (default 0.8)')
    ap.add_argument('--window', type=float, default=600.0, help='WDOG1 window in seconds (default 600)')
    ap.add_argument('--scale', type=float, default=1.0, help='multiplier on the measured Pi 4 rates (GC7000UL/V3D ratio, unmeasured; default 1)')
    ap.add_argument('--overhead', type=float, default=0.0, help='fixed seconds per entry added to range totals (default 0)')
    ap.add_argument('--rows', help='only table entries A..B (inclusive, 0-based): the per-entry list and the session ranges')
    ap.add_argument('--gles2', action='store_true', help='plan the ES 2.0 regression session (29-row full tree, GLES2 mustpass)')
    ap.add_argument('--group-rates', action='store_true', help='ignore the entries\' own measured times: use the pooled per-group rates only')
    ap.add_argument('--x2', action='store_true', help='list the Armadillo-X2 sessions still to run, with time budgets')
    ap.add_argument('--x2-commit', default='9bc82915', help='campaign commit in the X2 slice names (default 9bc82915)')
    ap.add_argument('--x2-month', default='2026-11', help='date part of the X2 slice names (default 2026-11)')
    ap.add_argument('--x2-headroom', type=float, default=1.5, help='budget multiplier on estimate + pages (default 1.5)')
    ap.add_argument('--x2-setup', type=float, default=600.0, help='fixed seconds added to every X2 budget (default 600)')
    g = ap.add_mutually_exclusive_group()
    g.add_argument('--sessions', type=int, help='print N contiguous row ranges with balanced totals')
    g.add_argument('--session-budget', type=float, help='print row ranges filled up to this many seconds')
    a = ap.parse_args()
    if a.board_slices is None:
        # --x2 plans one campaign (--x2-commit); the tree also holds the slices of earlier campaign commits, which
        # board_rates would refuse as a mix
        a.board_slices = os.path.join(HERE, 'log', '*-imx8mp-gles3-*%s-rows*' % (a.x2_commit if a.x2 else ''))

    if a.x2 and (a.gles2 or a.rows is not None or a.sessions or a.session_budget):
        print('error: --x2 does not combine with --gles2, --rows, --sessions or --session-budget', file=sys.stderr)
        return 2
    if a.table is None:
        a.table = os.path.join(HERE, 'imx8mp-full-tree.txt' if a.gles2 else 'imx8mp-gles3-tree.txt')
    if a.mustpass is None:
        a.mustpass = os.path.join(HERE, 'gles2-mustpass.txt' if a.gles2 else 'gles3-mustpass.txt')
    cases = read_cases(a.mustpass)
    entries = read_table(a.table)
    pats = [compile_entry(e) for e in entries]
    hdr = ''.join(l for l in open(a.table) if l.startswith('#'))
    m = re.search(r'\((\d+) cases\)', hdr)
    declared = int(m.group(1)) if m else None
    n = len(entries)
    lo, hi = 0, n - 1
    if a.rows is not None:
        try:
            lo, hi = parse_rows(a.rows, n)
        except ValueError as ex:
            print('error:', ex, file=sys.stderr)
            return 2
    if a.gles2:
        measured, notes = {}, []
        times = gles2_times(a.gles2_results)
        a.no_board_rates = True
    else:
        measured, notes = pi4_rates(a.record, cases, a.pi4_table)
        notes.append(time_column_note(a.gles2_results))
        times = {}
    cnt, sec, srcs = [0] * n, [0.0] * n, [dict() for _ in range(n)]
    problems = []
    hits = []   # (case, entry)
    egroups = [dict() for _ in range(n)]
    for c in cases:
        hit = [i for i, rs in enumerate(pats) if any(r.match(c) for r in rs)]
        if len(hit) != 1:
            problems.append('%s matched by %d entries' % (c, len(hit)))
            continue
        hits.append((c, hit[0]))
        k = group_key(c)
        egroups[hit[0]][k] = egroups[hit[0]].get(k, 0) + 1
    board, failfrac, own = {}, {}, {}
    if not a.no_board_rates:
        try:
            board, failfrac, bn, own = board_rates(a.board_slices, dict(enumerate(egroups)))
        except ValueError as ex:
            print('error:', ex, file=sys.stderr)
            return 2
        notes.extend(bn)
    for c, i in hits:
        k = group_key(c)
        if a.gles2 and i in times and egroups[i]:
            rate, src = times[i] / sum(egroups[i].values()), 'imx8mp-gles2:' + os.path.basename(a.gles2_results)
        elif k in board:
            rate, src = board[k]
        elif k in measured:
            rate, src = measured[k][0] * a.scale, measured[k][1]
        else:
            rate, src = assumed_rate(c)
        cnt[i] += 1
        sec[i] += rate
        srcs[i][src] = srcs[i].get(src, 0) + 1
    # an entry with its own committed measured time uses it whole (the group rate is a model and over-estimates
    # entries of many cheap cases); the source says 'entry:<board>:rows<AA>-<BB>'
    for i, (t, lab) in ({} if a.group_rates else own).items():
        if i < n and cnt[i]:
            sec[i] = float(t)
            srcs[i] = {lab: cnt[i]}
    if a.pages:
        for i in range(n):
            exp = sum(c * failfrac.get(k, 0.0) for k, c in egroups[i].items())
            sec[i] += (int(-(-exp // 6)) if exp > 0 else 0) * a.page_seconds
    if declared is not None and sum(cnt) != declared:
        problems.append('cases sum %d, the table header says %d' % (sum(cnt), declared))
    for p in problems[:10]:
        print('WARNING:', p, file=sys.stderr)

    def srctext(i):
        multi = len(srcs[i]) > 1
        return ';'.join(('%s x%d' % (s, k)) if multi else s
                        for s, k in sorted(srcs[i].items(), key=lambda t: -t[1])) or '-'

    out = sys.stdout
    out.write('# i.MX8MP dEQP-GLES%d sessions: %d entries, %d mustpass cases, window %g s, risk above %g%% (%g s)\n'
              % (2 if a.gles2 else 3, n, sum(cnt), a.window, a.margin * 100, a.margin * a.window))
    if a.rows is not None:
        out.write('# rows %d..%d of %d entries: %d cases, %.0f s estimated\n'
                  % (lo, hi, n, sum(cnt[lo:hi + 1]), sum(sec[lo:hi + 1])))
    if a.gles2:
        out.write('# ES 2.0 regression session: table %s, mustpass %s; GLES3 board and Pi 4 rates not used; %s\n'
                  % (os.path.basename(a.table), os.path.basename(a.mustpass),
                     'rates from the times of %s, else assumed' % os.path.basename(a.gles2_results) if times
                     else 'no times in %s: every rate assumed' % os.path.basename(a.gles2_results)))
    else:
        out.write('# rates: GC7000UL board slices %s where measured, else Pi 4 record %s (x%g scale), else assumed from the table header\n'
                  % ('(none)' if not board else os.path.relpath(a.board_slices, HERE), os.path.relpath(a.record, HERE), a.scale))
    for k, (r, s_) in sorted(board.items()):
        out.write('# rate %s = %.4f s/case (%s, includes the entry boot)\n' % (k, r, s_))
    if a.pages:
        out.write('# pages: %g s per page of 6 failing cases; fail fraction per group: %s\n'
                  % (a.page_seconds, ', '.join('%s %.4f' % t for t in sorted(failfrac.items())) or 'none measured'))
    for k, (r, s_) in sorted(measured.items()):
        if k not in board:
            out.write('# rate %s = %.4f s/case (%s)\n' % (k, r * a.scale, s_))
    for p, r, why in ASSUMED:
        out.write('# rate %s = %.2f s/case (assumed: %s)\n' % (p, r, why))
    out.write('# other unmeasured groups: assumed 0.5 x 600 s / budget s/case (budgets of imx8mp-gles3-gen.py)\n')
    for t in notes:
        out.write('# note: %s\n' % t)
    if a.x2:
        if n != 133:
            print('error: --x2 plans the 133-entry table, this one has %d' % n, file=sys.stderr)
            return 2
        return x2_sessions(a, entries, cnt, sec, egroups, failfrac, out) or (1 if problems else 0)
    if a.sessions or a.session_budget:
        tot = [s + a.overhead for s in sec][lo:hi + 1]
        rng = split_min_max(tot, a.sessions) if a.sessions else split_budget(tot, a.session_budget)
        rng = [(s + lo, e + lo) for s, e in rng]
        tot = [0.0] * lo + tot
        out.write('session\tstart\tend\tentries\tcases\test_seconds\trisky_entries\n')
        for k, (s, e) in enumerate(rng):
            risky = [str(i) for i in range(s, e + 1) if sec[i] > a.margin * a.window]
            out.write('%d\t%d\t%d\t%d\t%d\t%.0f\t%s\n' % (k, s, e, e - s + 1, sum(cnt[s:e + 1]), sum(tot[s:e + 1]),
                                                           ','.join(risky) or '-'))
        return 1 if problems else 0
    out.write('index\tcases\test_seconds\trate_source\trisk\tfirst_pattern\n')
    for i, e in enumerate(entries):
        if not lo <= i <= hi:
            continue
        out.write('%d\t%d\t%.1f\t%s\t%s\t%s\n' % (i, cnt[i], sec[i], srctext(i),
                                                  'RISK' if sec[i] > a.margin * a.window else '-', e.split(',')[0]))
    return 1 if problems else 0


if __name__ == '__main__':
    sys.exit(main())
