#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Draft the i.MX8MP dEQP-GLES3 result from the tree slice records.

Runs imx8mp-gles3-merge.py --check as a subprocess, takes the per-entry totals from its Merge class and prints, to stdout, two headed
blocks: the result (a board paragraph and a five-column table, for the commit message that adds the slices)
and the text of the status comment for GitHub issue #24. It edits no file: no document keeps a copy of the
result (the slices are the record; tools/cts/slices.py prints it). When --check fails (missing entries, reset
verdicts, several commits) the drafts are still printed, marked PARTIAL, the problems are named, and the
exit status is 1.

The drafts count mustpass cases only, with merge's record rule (one record per entry: the first input whose
row is real; an entry in two inputs is a --check problem). A record can begin cases outside the mustpass
list (an entry's wildcards select them too) or begin a case twice; those are left out of every number, so
"begun" is capped per entry at its mustpass cases and the five-number row (Pass, Fail, NotSupported,
Other, No result) sums to the mustpass count. An entry whose slice cases.tsv has a status for each of its
mustpass cases takes its split from there (merge's Merge.slice_counts, the same split merge --totals prints and
merge --notpass lists case by case); any other entry from its tally (see mustpass_counts). They are named in a note, and they
never make the drafts PARTIAL: a campaign is complete when every entry has a record with a clean verdict
(merge --check), whatever its records begin beyond the mustpass list.

  imx8mp-gles3-report.py [--table T] [--mustpass M] [--date YYYY-MM-DD] [--names] [--campaign SHA8|all]
                         [--causes MAP] <slice dir>...

--causes: the cause map handed to merge --check (its done_with_resets causes and accepted-shortfall rows);
default: merge's own default, tools/cts/imx8mp-gles3-causes.tsv.

--campaign: only the slices of this commit are read; the others are left out, one stderr line each. Default: the
commit declared in tools/cts/imx8mp-gles3-campaign.txt beside this script (the one place the campaign commit is
written down); an input list with no slice of it is an error (exit 2). 'all' (or no declaration file) reads every
slice given, and slices of several commits are then refused as mixed (PARTIAL, exit 1).

--names (opt-in; without it the output is unchanged) adds, after everything else, a block "names": per slice
directory and per entry the record's verdict counts (Pass, Fail, NotSupported, other) and the cases that are not
Pass, one per line with their status, for the #24 status comments and the not-pass list (see names_block). The
exit status does not change with it.

The reset sentence follows the verdict lines of the slices that hold the records (imx8mp-gles3-merge.py's
docstring has the values). A table entry that ended short of its mustpass count and that --causes declares as an
accepted-shortfall of the campaign commit is named on its own with its cause id (accepted_shortfalls): an early end
is neither a reset nor a hang, so it is left out of that number, unless its record also shows a GPU recovery, a
reset or a watchdog stop. When every entry run says resets=absent and no README has a Recovery line it reads as
for the Verdin records. Otherwise it gives the entries whose count was read as 0, the entries that recovered and
how often, the unread ones and the ones with no reset field, each as its own number (reset_counts).

The board: when every slice is an Armadillo-X2 slice (merge's board_of), each of the four drafts says "measured on
the Armadillo-X2 (i.MX 8M Plus, GC7000UL)"; a mix of X2 and
Verdin slices names both with the entries each measured (read from the records: the entries whose record lies in
a slice of that board, e.g. "entries 0-50 on the Verdin iMX8M Plus, 13-15 and 51-132 on the Armadillo-X2"), and the
result and #24 drafts list each slice's board. An X2 slice is a full record, never PARTIAL for being X2; PARTIAL
stays for real gaps (entries without a record). Verdin only: as before.
"""
import argparse
import datetime
import importlib.util
import os
import re
import subprocess
import sys
import textwrap

HERE = os.path.dirname(os.path.abspath(__file__))
CAMPAIGN_FILE = os.path.join(HERE, 'imx8mp-gles3-campaign.txt')
MERGE = os.path.join(HERE, 'imx8mp-gles3-merge.py')
HEX40 = re.compile(r'\b[0-9a-f]{40}\b')
HEXREF = re.compile(r'(?i)(?:main|commit)\W+`?([0-9a-f]{8,40})\b')


def declared_campaign(path=CAMPAIGN_FILE):
    """The campaign commit declared in imx8mp-gles3-campaign.txt: its first line that is not a comment or blank;
    None when there is no such file."""
    try:
        lines = open(path).read().splitlines()
    except FileNotFoundError:
        return None
    for l in lines:
        l = l.strip()
        if l and not l.startswith('#'):
            return l
    return None


def merge(mode, args):
    cmd = [sys.executable, MERGE, '--mustpass', args.mustpass, mode, *args.dirs]
    if args.table is not None:
        cmd[2:2] = ['--table', args.table]
    if args.causes is not None:
        cmd[2:2] = ['--causes', args.causes]
    p = subprocess.run(cmd, capture_output=True, text=True)
    return p.returncode, p.stdout, p.stderr


def commit_of(d):
    """The commit a slice names: a README's 40-hex, else main/commit <hex>, else the directory's -<hex> suffix."""
    for name in sorted(os.listdir(d)):
        if name.lower().startswith('readme'):
            txt = open(os.path.join(d, name), errors='replace').read()
            m = HEX40.search(txt)
            if m:
                return m.group(0)
            m = HEXREF.search(txt)
            if m:
                return m.group(1).lower()
    m = re.search(r'-([0-9a-f]{8,40})$', os.path.basename(os.path.normpath(d)))
    return m.group(1) if m else None


X2_LONG = 'Armadillo-X2 (i.MX 8M Plus, GC7000UL)'


def board_of(d):
    """'x2' or 'verdin': the board a slice was measured on (imx8mp-gles3-merge.py's board_of)."""
    return load_merge().board_of(d)


def expand(c):
    """A short hash as the full one when this checkout knows it."""
    if len(c) == 40:
        return c
    try:
        r = subprocess.run(['git', '-C', HERE, 'rev-parse', '--verify', '--quiet', c + '^{commit}'],
                           capture_output=True, text=True)
        if r.returncode == 0 and re.fullmatch(r'[0-9a-f]{40}', r.stdout.strip()):
            return r.stdout.strip()
    except OSError:
        pass
    return c


_MERGE_MOD = []


def load_merge():
    if _MERGE_MOD:
        return _MERGE_MOD[0]
    spec = importlib.util.spec_from_file_location('imx8mp_gles3_merge', MERGE)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    _MERGE_MOD.append(mod)
    return mod


def mustpass_counts(c, rec):
    """[mustpass, begun, pass, fail, ns, other, none] of one entry over its mustpass cases only, and the
    number of record cases left out.

    Rule (the drafts count mustpass cases only): a record's pass + fail + n.s. + other above the entry's
    mustpass cases m are cases outside the mustpass list (a wildcard of the entry selects them too) or
    cases begun twice. They are taken off so that the five numbers (pass, fail, n.s., other, none) sum
    to m: first the Fail names the record lists outside the mustpass list (merge's `outside`: neither a
    mustpass case nor an unresolved CRC), then Pass, then NotSupported, then Other. A record keeps only
    counts for the other cases (a Fail it does not name may be either), so which of them were out of the
    list cannot be told; Pass first because a wildcard's extra cases are mostly cases of a passing group. begun is
    capped at m. merge's none (m minus the four, at least 0) is then exactly m minus the four."""
    m, b, p, f, s, o, _ = c
    x = max(0, p + f + s + o - m)
    out = x
    k = min(x, f, rec.get('outside', 0))
    f, x = f - k, x - k
    k = min(x, p); p, x = p - k, x - k
    k = min(x, s); s, x = s - k, x - k
    k = min(x, o); o, x = o - k, x - k
    return [m, min(m, b), p, f, s, o, m - p - f - s - o], out


def totals(args):
    """Per-entry rows [i, mustpass, begun, pass, fail, ns, other, none] over mustpass cases only (no-record
    entries: begun 0, none = mustpass), their sum, the raw record sum (merge --totals' total row), the
    no-record tuple (count, entries, span, mustpass cases), the entries per board and per entry with a record
    (its slice's name, its verdict line as merge reads it, (verdict, resets, rc), or None)."""
    mod = load_merge()
    table = mod.resolve_table(args.table, args.dirs)[0]
    per = mod.entry_cases(table, args.mustpass)
    mg = mod.Merge(table, per, args.dirs)
    rows, raw = [], [0] * 7
    for i in range(len(table)):
        c = mg.counts(i)
        if c is None:
            k = len(per[i])
            rows.append([i, k, 0, 0, 0, 0, 0, k])
            raw = [a + b for a, b in zip(raw, (k, 0, 0, 0, 0, 0, k))]
            continue
        raw = [a + b for a, b in zip(raw, c)]
        sc = mg.slice_counts(i, c)
        if sc is not None:
            # The slice's cases.tsv has a status for each mustpass case (merge --totals and --notpass read the
            # same split): no guess from the tally; begun is the mustpass cases with a result.
            m_, _, p, f, s, o, none = sc
            rows.append([i, m_, m_ - none, p, f, s, o, none])
            continue
        rows.append([i] + mustpass_counts(c, mg.rec[i])[0])
    tot = [sum(r[k] for r in rows) for k in range(1, 8)]
    missing = [i for i in range(len(table)) if mg.counts(i) is None]
    miss = (len(missing), len(table), mod.span(missing).replace(',', ', '), sum(len(per[i]) for i in missing))
    # The entries each board measured: the board of the slice that holds the entry's record (a no-record
    # entry belongs to no board).
    boards = {}
    for i in range(len(table)):
        r = mg.rec.get(i)
        if r is not None and r.get('tally') is not None and r.get('dir') is not None:
            boards.setdefault(board_of(r['dir']), []).append(i)
    lines = {i: (os.path.basename(os.path.normpath(r['dir'])), mg.verdicts.get(r['dir'], {}).get(i))
             for i, r in mg.rec.items() if r.get('tally') is not None}
    return rows, tot, raw, miss, {b: mod.span(e).replace(',', ', ') for b, e in boards.items()}, lines


# A README names an event on a line that begins with its marker and names the entries: "Reset: e03 ended on WDOG1",
# "- WDOG1 e03 ...", "Recovery e23: ...", "Hang: e50 ...", "Watchdog reset e03, e04 ...". Prose that merely mentions the watchdog (the
# slice READMEs explain WDOG1 at length, "Resets and reboots outside the rows") is not an event.
EVENT_RX = re.compile(r'^\s*(?:[-*]\s+)?(?:\*\*)?(?P<k>(?:WDOG\d*|watchdog)(?:\s+resets?)?|resets?|recover(?:y|ies)|hangs?|NO FINISH)\b(?:\*\*)?\s*[:\-,]?\s',
                      re.I)
ENTRY_RX = re.compile(r'\be(\d+)\b|\bentr(?:y|ies)\s+(\d+)', re.I)
RECOVERIES_RX = re.compile(r'\b(\d+)\s+GPU\s+recover', re.I)


def fault_events(dirs, rows, recovered=None):
    """(resets, hangs, shortfall entries) the slice records carry. The README lines that begin with a marker (WDOG1, watchdog reset, reset, recovery, NO FINISH: a reset; hang: a hang) and
    name an entry (`e12`, `entry 12`), as the slice READMEs write them by hand; one event per line. Prose and the
    `board.sh <board> e<NN> ... resets=` verdict lines are not events. And the shortfall: a table entry with a
    record that begun fewer cases than its mustpass count (merge's stderr WARNING ... (shortfall)). A
    shortfall entry no README line names counts as one hang or reset of unknown kind (a hang ends the entry
    at the last case begun, a WDOG1 reset likewise: the records do not tell them apart).

    With a list as `recovered`, a recovery line is no stop (a GPU recovery, after which the entry goes on): it is
    appended there as (slice, entries, the count of its `N GPU recover...`, else None), not to resets."""
    resets, hangs, named = [], [], set()
    for d in dirs:
        try:
            names = sorted(f for f in os.listdir(d) if f.lower().startswith('readme'))
        except OSError:
            continue
        for name in names:
            for l in open(os.path.join(d, name), errors='replace').read().splitlines():
                m = EVENT_RX.match(l)
                es = {int(x) for t in ENTRY_RX.findall(l) for x in t if x}
                if not m or not es:
                    continue
                kind, slice_name = m.group('k').lower(), os.path.basename(os.path.normpath(d))
                if recovered is not None and kind.startswith('recover'):
                    c = RECOVERIES_RX.search(l)
                    recovered.append((slice_name, sorted(es), int(c.group(1)) if c else None))
                    continue
                (hangs if kind.startswith('hang') else resets).append((slice_name, sorted(es)))
                named |= es
    short = [r[0] for r in rows if r[2] < r[1] and (r[2] or sum(r[3:7]))]   # no-record entries (all zero) are not shortfalls
    short = sorted(set(short))
    return resets, hangs, short, sorted(set(short) - named)


def reset_counts(lines, recovered):
    """What the records say about resets, or None when every entry run says resets=absent and no README line is a
    Recovery (the sentence is then the one for the Verdin records). lines: {entry: (slice name, (verdict, resets,
    rc) or None)} of the entries with a record; recovered: fault_events' Recovery lines, which count for an entry
    when they are in the slice that holds its record, or when it has none. Each entry is in one group: recovered
    (a Recovery line, verdict done_with_resets or a count above 0), count read as 0, unread, or no reset field
    (resets=absent, or no verdict line). Only a number is a measurement."""
    said = {}     # entry -> the count its Recovery line gives, or None
    for name, es, count in recovered:
        for e in es:
            if (e not in lines or lines[e][0] == name) and said.get(e) is None:
                said[e] = count
    if not said and all(v is not None and v[1] == 'absent' for _, v in lines.values()):
        return None
    zero, unread, absent, rec = [], [], [], {}
    for e in sorted(set(lines) | set(said)):
        v = lines[e][1] if e in lines else None
        verdict, resets = (v[0], v[1]) if v else (None, 'absent')
        number = int(resets) if resets.isdigit() else None
        if e in said or number or verdict == 'done_with_resets':
            rec[e] = number or said.get(e)
        elif number == 0:
            zero.append(e)
        elif resets == 'absent':
            absent.append(e)
        else:
            unread.append(e)
    return zero, rec, unread, absent


def accepted_shortfalls(args, commit, short, unnamed, lines, recovered):
    """{entry: (cause id, alone)} of the entries begun short (fault_events' `short`) that --causes declares as an
    accepted shortfall of `commit` (merge's reader of those rows). `alone`: the record shows no reset of any
    kind, so the early end is no reset or hang: no README line names the entry (it is in `unnamed`), it has no
    GPU recovery (`recovered`, reset_counts' group) and its verdict line reads as merge accepts it."""
    if not commit:
        return {}
    mod = load_merge()
    path = args.causes if args.causes is not None else os.path.join(HERE, 'imx8mp-gles3-causes.tsv')
    declared = mod.shortfalls_of(mod.load_shortfalls(path, []), commit)   # merge --check reports the malformed rows
    out = {}
    for e in sorted(set(short) & set(declared)):
        v = lines[e][1] if e in lines else None
        clean = v is not None and v[0] == mod.SHORTFALL_VERDICT and v[1] in ('absent', '0')
        out[e] = (declared[e][0], clean and e in unnamed and e not in recovered)
    return out


def entries_of(es):
    return '%d entr%s' % (len(es), 'y' if len(es) == 1 else 'ies')


def reset_clauses(zero, rec, unread, absent):
    """reset_counts' groups as the clauses of the reset sentence; an empty group is not named."""
    out = []
    if zero:
        out.append('reset count read as 0 in %s' % entries_of(zero))
    if rec:
        known = [c for c in rec.values() if c]
        total = '%d in all' % sum(known) if len(known) == len(rec) else \
            'at least %d in all' % sum(known) if known else 'not counted'
        out.append('GPU recoveries in %s, %s (%s)' % (entries_of(rec), total, ', '.join(
            'e%d %s' % (e, c if c else 'not counted') for e, c in sorted(rec.items()))))
    if unread:
        out.append('reset count unread, not a measured 0, in %s (%s)' % (entries_of(unread), mod_span(unread)))
    if absent:
        out.append('no reset field, not a measured 0, in %s (%s)' % (entries_of(absent), mod_span(absent)))
    return '; '.join(out)


REFUSED_RX = re.compile(r'\bboard\.sh\s+\S+\s+[A-Za-z_-]*(\d+)\s+rc=(\S+)\s+verdict=refused\b')


def refused_rows(dirs):
    """{entry: (slice, cause)} of the entries a board.sh x2 kexec jump refused (README / INDEX verdict line
    `... rc=3 verdict=refused`; the cause from a `refused=` line of a README or meta.txt, else None). A refusal is
    not a WDOG1 reset or a hang: the jump never ran, the entry has no record and is no pass."""
    out = {}
    for d in dirs:
        try:
            names = sorted(os.listdir(d))
        except OSError:
            continue
        cause, found = None, []
        for name in names:
            low = name.lower()
            if not (low.startswith('readme') or name.upper().startswith('INDEX') or low == 'meta.txt'):
                continue
            for l in open(os.path.join(d, name), errors='replace').read().splitlines():
                m = REFUSED_RX.search(l)
                if m:
                    found.append(int(m.group(1)))
                m = re.match(r'\s*refused=(.+)$', l)
                if m and cause is None:
                    cause = m.group(1).strip()
        for e in found:
            out.setdefault(e, (os.path.basename(os.path.normpath(d)), cause))
    return out


def mod_span(entries):
    return load_merge().span(entries).replace(',', ', ')


def rel(d):
    """A slice directory as the texts name it: its path when it is in this tree's tools/cts/log/, else
    (a copy elsewhere, in the tree or not: a scratch directory) as tools/cts/log/<name>, the place the
    texts cite, never an absolute path of this machine. So the texts do not depend on where the
    slices were read from (a self-test's scratch directory may be anywhere, inside the checkout too)."""
    root = os.path.dirname(os.path.dirname(HERE))
    r = os.path.relpath(os.path.abspath(d), root).rstrip('/')
    if r.startswith('tools/cts/log/'):
        return r
    name = os.path.basename(os.path.normpath(d))
    return ('tools/cts/log/' + name) if re.search(r'-imx8mp-gles3-.*-rows', name) else name


def slice_order(d):
    """Sort key of a slice directory: its first table row as a number (rows14-16 before rows108-122), then the name."""
    name = os.path.basename(os.path.normpath(d))
    m = re.search(r'-rows(\d+)', name)
    return (int(m.group(1)) if m else 10 ** 9, name)


def and_join(span):
    """'13-15, 51-132' as '13-15 and 51-132', '1, 5, 9' as '1, 5 and 9'."""
    parts = span.split(', ')
    return parts[0] if len(parts) == 1 else ', '.join(parts[:-1]) + ' and ' + parts[-1]


def n(x):
    return f'{x:,}'


def wrap(text, width=80, indent=''):
    """Markdown prose wrapped as the target files are (no break inside a path or a hyphenated word)."""
    return textwrap.fill(text, width=width, subsequent_indent=indent, break_long_words=False,
                         break_on_hyphens=False)


def nice(problem):
    """A merge problem with the drafts' number format (42,810; spans '13-15, 51-132')."""
    m = re.match(r'no record: (\d+) of (\d+) entries \(([^)]*)\), (\d+) mustpass cases$', problem)
    if m:
        return 'no record: %s of %s entries (%s), %s mustpass cases' % (
            m.group(1), m.group(2), m.group(3).replace(',', ', '), n(int(m.group(4))))
    return problem


NAMES_HEAD = '--- names (--names: per slice and entry, the record\'s verdict counts and the cases that are not Pass) ---'


def names_block(args):
    """--names: the lines of the per-slice block. Each slice directory as given is read on its own (merge's
    read_rows on its results.tsv, read_statuses on its cases.tsv and consoles), so a slice shows its own rows even
    when merge gives an entry's record to another input. Per entry with a row (all-'-' rows are skipped):

      e<i>: Pass p, Fail f, NotSupported s, other o (begun b, no result r); not Pass n, named k[, U unnamed]
        <Status> <case>

    The counts are the record's own (results.tsv, not capped at the mustpass list; '-' prints as '-'). The names
    are the record's failing names (Fail unless a console of the slice gives another status), then the mustpass
    cases of the entry the slice's consoles or cases.tsv give a status other than Pass. A CRC group the pages could
    not tell apart prints once as 'Fail one of: a, b'; an unresolved CRC as 'Fail <crc:..> (unresolved)'; a name
    outside the entry's mustpass cases is marked '(outside the mustpass list)'. 'unnamed' is not Pass minus the
    named lines: cases the record only counts (a NotSupported, or Fails beyond the 240-name cap)."""
    mod = load_merge()
    table = mod.resolve_table(args.table, args.dirs)[0]
    per = mod.entry_cases(table, args.mustpass)
    lines = [NAMES_HEAD]
    for d in sorted(args.dirs, key=slice_order):
        c = commit_of(d) if os.path.isdir(d) else None
        path = mod.find_results(d) if os.path.isdir(d) else None
        lines.append('%s/ (%s, commit %s):' % (
            rel(d), X2_LONG if board_of(d) == 'x2' else 'Verdin iMX8M Plus', c[:8] if c else 'not named'))
        if not path:
            lines.append('  no results.tsv')
            continue
        statuses = mod.read_statuses(d)
        shown_rows = 0
        for idx, filt, tally, names, raw, groups in mod.read_rows(path):
            if not 0 <= idx < len(table) or filt != table[idx]:
                lines.append('  e%d: row does not match the table, left out' % idx)
                continue
            if tally is None and not names and all(x == '-' for x in raw):
                continue
            shown_rows += 1
            must = per[idx]
            mset, order = set(must), {nm: k for k, nm in enumerate(must)}
            out, listed = [], set()
            for g in groups:
                g = [nm for k, nm in enumerate(g) if nm not in g[:k]]
                if len(g) > 1:
                    if tuple(g) in listed:
                        continue
                    listed.add(tuple(g))
                    out.append('Fail one of: %s' % ', '.join(g))
                    continue
                nm = g[0]
                if nm in listed:
                    continue
                listed.add(nm)
                if nm.startswith(('crc:', 'PAGE')):
                    out.append('Fail %s (unresolved)' % nm)
                elif nm in mset:
                    st = statuses.get(nm)
                    out.append('%s %s' % (st if st and st != 'Pass' else 'Fail', nm))
                else:
                    out.append('Fail %s (outside the mustpass list)' % nm)
            extra = sorted((nm for nm, st in statuses.items() if nm in mset and st != 'Pass' and nm not in listed),
                           key=order.get)
            out += ['%s %s' % (statuses[nm], nm) for nm in extra]
            if tally is None:
                cnt = ['-' if x is None else str(x) for x in (mod.parse_int(v) for v in raw)]
                b, p, f, s, o, r = cnt
                lines.append('  e%d: Pass %s, Fail %s, NotSupported %s, other %s (begun %s, no result %s); no usable '
                             'tally, named %d' % (idx, p, f, s, o, b, r, len(out)))
            else:
                b, p, f, s, o, r = tally
                r = '-' if mod.parse_int(raw[5]) is None else str(r)
                np_ = f + s + o
                lines.append('  e%d: Pass %d, Fail %d, NotSupported %d, other %d (begun %d, no result %s); not Pass %d, '
                             'named %d%s' % (idx, p, f, s, o, b, r, np_, len(out),
                                             ', %d unnamed' % (np_ - len(out)) if np_ > len(out) else ''))
            lines += ['    ' + l for l in out]
        if not shown_rows:
            lines.append('  no entry row')
    return lines


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('--table', help="default: the table of the commit the slices name (merge's rule)")
    ap.add_argument('--mustpass', default=os.path.join(HERE, 'gles3-mustpass.txt'))
    ap.add_argument('--date', default=datetime.date.today().isoformat(), help='date of the drafts (default: today)')
    ap.add_argument('--names', action='store_true',
                    help='after the default output, per slice and entry the verdict counts and the cases that are not Pass')
    ap.add_argument('--campaign', metavar='SHA8|all', default=None,
                    help='use only the slices of this commit (8+ hex digits); default: the commit declared in '
                    'tools/cts/imx8mp-gles3-campaign.txt; all: every slice given (several commits are refused)')
    ap.add_argument('--causes', default=None,
                    help="the cause map merge --check reads (default: merge's, tools/cts/imx8mp-gles3-causes.tsv)")
    ap.add_argument('dirs', nargs='+', help='slice record directories (tools/cts/log/*-imx8mp-gles3-*/)')
    args = ap.parse_args()
    mod = load_merge()
    declared = args.campaign is None
    if declared:
        args.campaign = declared_campaign()
    elif args.campaign == 'all':
        args.campaign = None
    args.dirs, msgs, err = mod.select_campaign(args.dirs, args.campaign)
    if err:
        if declared:
            err += ' (the campaign declared in tools/cts/imx8mp-gles3-campaign.txt; --campaign SHA8 or all reads others)'
        print('error:', err, file=sys.stderr)
        return 2
    for l in msgs:
        print(l, file=sys.stderr)
    note = mod.resolve_table(args.table, args.dirs)[1]
    if note:
        print(note, file=sys.stderr)

    rc_c, out_c, err_c = merge('--check', args)
    problems = [nice(l[5:].strip()) for l in out_c.splitlines() if l.startswith('FAIL:')]
    if rc_c not in (0, 1):
        problems.append('merge --check could not run: %s' % (err_c.strip() or out_c.strip() or 'exit %d' % rc_c))
    try:
        rows, tot, raw, miss, board_span, verdict_lines = totals(args)
    except (OSError, ValueError) as e:
        problems.append('totals could not be read: %s' % e)
        rows, tot, raw, miss, board_span, verdict_lines = [], [0] * 7, [0] * 7, (0, 0, 'none', 0), {}, {}
    mp, begun, npass, nfail, nns, nother, nnone = tot
    # Completeness is judged on mustpass cases only: merge --check (every entry has a record with a clean
    # verdict, one record per entry, one commit). Cases the records begin outside the mustpass list never
    # make the drafts PARTIAL; mustpass_counts leaves them out of every number, so the row sums to mp.
    out_of_list = sum(raw[2:6]) - sum(tot[2:6])
    if npass + nfail + nns + nother + nnone != mp:
        problems.append('the five numbers sum to %s, not to the %s mustpass cases' % (
            n(npass + nfail + nns + nother + nnone), n(mp)))
    ok = rc_c == 0 and not problems

    commits, uncommitted = [], 0
    for d in args.dirs:
        c = commit_of(d) if os.path.isdir(d) else None
        uncommitted += not c
        if c and not any(c[:8] == x[:8] for x in commits):
            commits.append(c)
    full = [expand(c) for c in commits]
    # The command the drafts hand their reader: held to the campaign's commit when every slice names that one
    # commit and all 40 digits are known, so that it does not answer with a view mixed from other commits.
    one = len(full) == 1 and not uncommitted and len(full[0]) == 40
    state_cmd = '`tools/cts/slices.py state --board imx8mp,x2 --set gles3%s --cases`' % (
        ' --commit %s' % full[0] if one else '')
    full_txt = ' and '.join('`%s`' % c for c in full) or 'an unnamed commit'
    results_commit = ' and '.join('`%s` (`%s`; origin/main' % (c[:8], c) for c in full[:1])
    if len(full) > 1:
        results_commit += '; also %s' % ' and '.join('`%s`' % c for c in full[1:])
    results_commit = results_commit or 'an unnamed commit (origin/main'

    n_entries = miss[1] or 133
    run_n = n_entries - miss[0]
    if miss[0]:
        entries_txt = '%d of %d entries run (no record: %s)' % (run_n, n_entries, miss[2])
    else:
        entries_txt = '%d of %d entries run' % (run_n, n_entries)
    shown = sorted(args.dirs, key=slice_order)   # display only: merge keeps the order given (the first real row of an entry claims it)
    dirs_txt = ', '.join('`%s/`' % rel(d) for d in shown)
    partial = '' if ok else 'PARTIAL: '
    refused = refused_rows(args.dirs)
    bad_verdict = any('verdict' in p and 'verdict=refused' not in p for p in problems)
    ev_recovered = []
    ev_resets, ev_hangs, ev_short, ev_unnamed = fault_events(args.dirs, rows, ev_recovered)
    counts = reset_counts(verdict_lines, ev_recovered)
    accepted = accepted_shortfalls(args, commits[0] if commits else None, ev_short, ev_unnamed, verdict_lines,
                                   counts[1] if counts else {})
    alone = {e for e, (_, a) in accepted.items() if a}
    ev_short = [e for e in ev_short if e not in alone]
    ev_unnamed = [e for e in ev_unnamed if e not in alone]
    n_res, n_hang = len(ev_resets), len(ev_hangs) + len(ev_unnamed)
    n_ev = n_res + n_hang
    ev_parts = []
    if ev_resets:
        ev_parts.append('%d reset line%s' % (n_res, '' if n_res == 1 else 's'))
    if ev_hangs:
        ev_parts.append('%d hang line%s' % (len(ev_hangs), '' if len(ev_hangs) == 1 else 's'))
    if ev_unnamed:
        ev_parts.append('%d shortfall entr%s no README line names (%s)' % (
            len(ev_unnamed), 'y' if len(ev_unnamed) == 1 else 'ies', mod_span(ev_unnamed)))
    # "every entry run is `verdict=done`" only when the records say so
    others = ['e%d %s' % (e, v[0]) for e, (_, v) in sorted(verdict_lines.items()) if v and v[0] != 'done']
    done_txt = ('verdicts other than done: %s' % ', '.join(others) if others else
                'every entry run is `verdict=done`')
    ev_txt = ('%d resets or hangs counted from the records (%s; entries begun short: %s)' % (
        n_ev, ', '.join(ev_parts), mod_span(ev_short) if ev_short else 'none')) if n_ev else ''
    if bad_verdict:
        reset_txt = 'reset verdicts NOT CLEAN, see the problems'
        if counts:
            reset_txt = '; '.join(x for x in (reset_txt, ev_txt, reset_clauses(*counts)) if x)
    elif counts is None:
        reset_txt = ('%s; %s' % (ev_txt, done_txt) if n_ev else
                     '0 resets (%s, `resets=absent`)' % done_txt)
    elif not n_ev and not any(counts[1:]):
        reset_txt = '0 resets (%s, %s)' % (done_txt, reset_clauses(*counts))
    else:
        reset_txt = '; '.join(x for x in (ev_txt, reset_clauses(*counts), done_txt) if x)
    if alone:
        reset_txt += '; accepted shortfall, not a reset or hang and not counted: %s' % ', '.join(
            'e%d (%s)' % (e, accepted[e][0]) for e in sorted(alone))
    if set(accepted) - alone:
        reset_txt += '; accepted shortfall whose record shows a reset, hang or recovery too: %s' % ', '.join(
            'e%d (%s)' % (e, accepted[e][0]) for e in sorted(set(accepted) - alone))
    if refused and not bad_verdict:
        reset_txt += '; refused, not a reset or hang and not counted: %s' % '; '.join(
            'e%d%s' % (e, ' (%s)' % c if c else '') for e, (_, c) in sorted(refused.items()))
    five = tuple(n(x) for x in (npass, nfail, nns, nother, nnone))

    # The board each slice was measured on. Verdin only: every draft is as before. All Armadillo-X2: each draft
    # says so (owner, 2026-11-27: the Verdin is off the farm, the X2 has the same i.MX 8M Plus and GC7000UL).
    boards = {d: board_of(d) for d in args.dirs}
    all_x2 = bool(boards) and set(boards.values()) == {'x2'}
    mixed = not all_x2 and 'x2' in boards.values()
    board_en = (', measured on the %s' % X2_LONG if all_x2 else
                ', measured on the Verdin iMX8M Plus and the Armadillo-X2' if mixed else '')
    if mixed and len(board_span) == 2:
        # Both boards hold records: name each board with the entries it measured, read from the records
        # (the slice that holds an entry's record, and that slice's README for the board), never fixed.
        order = sorted(board_span, key=lambda b: int(re.match(r'\d+', board_span[b]).group(0)))
        name = {'x2': 'the Armadillo-X2', 'verdin': 'the Verdin iMX8M Plus'}
        ranges = ['%s on %s' % (and_join(board_span[b]), name[b]) for b in order]
        board_en = ', measured on entries ' + ', '.join(ranges)
    print('=== imx8mp-gles3-report: i.MX8MP dEQP-GLES3 drafts (%s) ===' % args.date)
    if not ok:
        reason = 'merge --check failed (exit %d)' % rc_c if rc_c else 'the merge totals are inconsistent'
        print('*** PARTIAL: %s; these drafts are not final ***' % reason)
        for p in problems:
            print('  problem: %s' % p)
    if out_of_list:
        print('note: mustpass cases only: %s results the records give beyond their entries\' mustpass cases '
              '(cases outside the mustpass list, cases begun twice; records begin %s cases in all) are not '
              'counted' % (n(out_of_list), n(raw[1])))
    print()
    print('--- result (i.MX8MP, whole tree; for the commit message) ---')
    # A board paragraph: bold board name, the commit short and full, the table and recipe, the date, then
    # the five-column table and "- " bullets wrapped at 80 columns.
    results_txt = wrap('%s**i.MX8MP, whole tree** on %s; `tools/cts/imx8mp-gles3-tree.txt`, %d entries; '
                       'recipe `docs/es3/board-recipe-imx8mp.md`)%s, %s: %s, %s mustpass cases (each counted '
                       'once, %s begun):' % (partial, results_commit, n_entries, board_en, args.date, entries_txt,
                                             n(mp), n(begun)))
    results_txt += '\n\n| Pass | Fail | NotSupported | Other | No result |\n|---:|---:|---:|---:|---:|\n'
    results_txt += '| %s | %s | %s | %s | %s |\n' % five
    bullets = ['Other is every status but Pass, Fail and NotSupported (QualityWarning, ResourceError, '
               'Crash, ...); No result is a mustpass case that never began or gave no result.']
    if out_of_list:
        bullets.append('Mustpass cases only: %s results the records give beyond their entries\' mustpass '
                       'cases (cases a wildcard selects outside the mustpass list, cases begun twice) are '
                       'not counted, so the five numbers sum to %s.' % (n(out_of_list), n(mp)))
    bullets.append('Records: %s; %s.' % (dirs_txt, reset_txt))
    if mixed:
        bullets.append('Boards: %s.' % '; '.join('`%s/`: %s' % (rel(d), X2_LONG if boards[d] == 'x2' else 'Verdin iMX8M Plus')
                                               for d in shown))
    bullets.append('Every case the records name as not Pass: %s.' % state_cmd)
    bullets += ['PARTIAL, not final: %s.' % p for p in problems]
    results_txt += '\n' + '\n'.join(wrap('- ' + b, indent='  ') for b in bullets)
    print(results_txt)
    print()
    print('--- GitHub issue #24 comment ---')
    print('%s**i.MX8MP dEQP-GLES3, %s**' % (partial, args.date))
    print()
    print('- Commit: %s.' % full_txt)
    if all_x2:
        print('- Board: measured on the %s.' % X2_LONG)
    elif mixed:
        print('- Boards: %s.' % '; '.join('`%s/`: %s' % (rel(d), X2_LONG if boards[d] == 'x2' else 'Verdin iMX8M Plus')
                                        for d in shown))
    print('- Entries: %s.' % entries_txt)
    print('- Records: %s.' % dirs_txt)
    print('- Resets: %s.' % reset_txt)
    print('- Totals over the %s mustpass cases (%s begun): %s Pass / %s Fail / %s NotSupported / %s other / '
          '%s without a result.' % (n(mp), n(begun), *five))
    if out_of_list:
        print('- Not counted: %s results beyond the entries\' mustpass cases (outside the mustpass list or '
              'begun twice).' % n(out_of_list))
    left = []
    if miss[0]:
        left.append('entries %s (%s mustpass cases) have no record' % (miss[2], n(miss[3])))
    left += [p for p in problems if not p.startswith('no record:')]
    if refused:
        left.append('refused kexec jump%s, with its cause for the close: %s' % (
            '' if len(refused) == 1 else 's', ', '.join('e%d' % e for e in sorted(refused))))
    left.append('triage of the not-pass groups into issues (%s)' % state_cmd)
    print('- Remains: %s.' % '; '.join(left))

    print_names(args)
    return 0 if ok else 1


def print_names(args):
    """With --names, the names block after everything the default prints (which stays byte for byte as it is)."""
    if args.names:
        print()
        print('\n'.join(names_block(args)))


if __name__ == '__main__':
    sys.exit(main())
