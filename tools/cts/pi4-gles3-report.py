#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Draft the Pi 4 dEQP-GLES3 results lines from the session directories.

  pi4-gles3-report.py [--table T] [--mustpass M] [--date YYYY-MM-DD] [--commit SHA]
                      [--root R] [--apply R] <session dir>...
  pi4-gles3-report.py --fold-sublabels [--mustpass M] <session dir>...
  pi4-gles3-report.py --self-test

The session directories are what the board sessions write,
tools/cts/log/<date>-pi4-gles3-<sha8>-rowsAA-BB/ (README.md with a 'commit' line,
<LABEL>.console.txt and <LABEL>.tally.txt per image). Runs check-pi4-gles3-log.py
(completeness, one commit) and gles3-notpass.py --pi4 (the not-pass rows) as
subprocesses, reads the per-image totals from the tally files and prints, to stdout,
four headed blocks: the RESULTS.md entry, the STATUS.md line (Japanese), the ROADMAP
stage 4 Pi 4 line and the text of the status comment for GitHub issue #2. It edits
no file. When the completeness check fails the drafts are still printed, marked
PARTIAL, the problems are named and the exit status is 1.

After the drafts a block "anchors" names, for RESULTS.md, STATUS.md and ROADMAP.md of
the tree R (default: this checkout), the current Pi 4 ES 3.0 text each draft
replaces, found by matching in the file, with its line number. --apply R rewrites
exactly those texts in R. It writes nothing and exits 1 when an anchor is missing or
matches more than once, or when the drafts are PARTIAL.

Mixed-commit tree. Without --mixed-commit all sessions must name one commit (the
behaviour above, unchanged). A tree whose labels are recorded at two or more commits
(for example the rows of b1b5b845 plus a later re-run of the labels that aborted) is
accepted only when stated: --mixed-commit SHA, once per commit, full 40-digit sha. Then
  - every session's README 'commit' line must be one of the stated commits, and every
    stated commit must be named by a session;
  - the sessions are in ORDER OF THE ARGUMENTS, earliest first: a label with a tally
    in more than one session is taken from the LAST session that has it (the older
    record is superseded, whatever commit it is at, and is listed in the drafts);
    a record whose label is not in the table but has re-split sub-labels in it is
    superseded too (as check-pi4-gles3-log.py reports);
  - every label of the table must end with exactly one record, complete or a refused
    one-case image; a label with none is missing, one whose last record is aborted
    is aborted: both make the drafts PARTIAL (exit 1);
  - only the resolved records are counted; 'without a result' is the mustpass cases of
    a label's case filters minus its tally total;
  - the drafts name each commit and the labels recorded at it (the commit with the
    most labels as 'all the other labels').
Fold mode (--fold-sublabels). pi4-gles3-tree.txt splits aborted labels into sub-labels
(S03a -> S03a1.., T17a -> T17aaaa, ...), so a parent's record and its sub-labels'
records overlap. This mode works on case names, not labels: it reads every
<LABEL>.console.txt of the session directories (in the ORDER OF THE ARGUMENTS, earliest
first; inside one directory by label name), and a case's result is the one of the newest
record that holds the case name. Each case of the mustpass list is then counted exactly
once; the 'none' cases of an aborted parent that a later sub-label ran are therefore
dropped (superseded), cases held by more than one record are listed as duplicates, and
names no mustpass line has are listed and not counted. QualityWarning and
CompatibilityWarning fall in 'other'. It prints the per-family and TOTAL figure and a
check line: the sum of the columns must equal the mustpass count (42,810 for
gles3-mustpass.txt, the default of --mustpass; NOT pi4-gles3-tree.txt, which is the
label/image table and is refused here as a mustpass). No commit is checked and no
draft is written; exit 1 when the check fails. The command for the whole tree:
  python3 -I tools/cts/pi4-gles3-report.py --fold-sublabels <session dirs, earliest first>
check-pi4-gles3-log.py is run once per commit group (its missing/aborted/duplicate
findings are resolved here instead); gles3-notpass.py --pi4 is not run in this mode.
"""
import argparse
import datetime
import importlib.util
import os
import re
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
CHECK = os.path.join(HERE, 'check-pi4-gles3-log.py')
NOTPASS = os.path.join(HERE, 'gles3-notpass.py')
SCAN = os.path.join(HERE, 'pi4-console-scan.py')
SCAN_ROW = re.compile(r'^(\S+)\s+start .*?\brun\s+(\?|[\d.]+ s\+?)\s+cases\s+(\d+)\s+recoveries\s+(\d+)\s+'
                      r'job timeouts\s+(\d+)\s+hung\s+(-|job \d+)\s+MMU faults\s+(\d+)\s+slow\s+(\d+)\s+'
                      r'resets\s+(\d+)\s+faults\s+(\d+)\s+(.*)$')
SUPERSEDED = re.compile(r'^info: superseded by re-split: (\S+) ->')
COMMIT_LINE = re.compile(r'^commit:?[ \t]+`?([0-9a-f]{7,40})\b', re.M | re.I)
HEX40 = re.compile(r'\b[0-9a-f]{40}\b')
TOTAL_ROW = re.compile(r'^TOTAL\s+(\d+)\s+(\d+)\s+(\d+)\s+(\d+)\s*$', re.M)
RECOVERIES = re.compile(r'(\d+) GPU recover', re.I)
PRIVATE = re.compile(r'/(?:home|Users)/[^\s:\'")]*|/dev/tty\S*')


def n(x):
    return f'{x:,}'


def scrub(text, dirs):
    """No absolute worker path in any output: session paths relative, the rest masked."""
    for d in dirs:
        text = text.replace(os.path.abspath(d), rel(d)).replace(os.path.realpath(d), rel(d))
    return PRIVATE.sub('<path>', text)


def rel(d):
    """A session directory as 'tools/cts/log/...' (relative to the repository root) or its basename."""
    r = os.path.relpath(os.path.abspath(d), ROOT)
    return r.rstrip('/') if not r.startswith('..') else os.path.basename(os.path.normpath(d))


def read(path):
    with open(path, encoding='utf-8', errors='replace') as f:
        return f.read()


def labels_of(table):
    out = []
    for line in read(table).splitlines():
        m = re.match(r'#\s*image\s+([^\s:]+)\s*:', line)
        if m and m.group(1) not in out:
            out.append(m.group(1))
    return out


def mustpass_count(path):
    return sum(1 for l in read(path).splitlines() if l.strip() and not l.startswith('#'))


def commit_of(d):
    """The commit a session names: a README 'commit' line, else a 40-hex in it, else the -<hex> suffix."""
    readme = os.path.join(d, 'README.md')
    if os.path.isfile(readme):
        txt = read(readme)
        m = COMMIT_LINE.search(txt)
        if m:
            return m.group(1).lower()
        m = HEX40.search(txt)
        if m:
            return m.group(0)
    m = re.search(r'-([0-9a-f]{8})-rows', os.path.basename(os.path.normpath(d)))
    return m.group(1) if m else None


def board_of(d):
    """'reterminal' for a <date>-reterminal-pi4-gles3-<sha8>-rowsAA-BB directory, else 'pi4'."""
    return 'reterminal' if re.search(r'-reterminal-pi4-gles3-', os.path.basename(os.path.normpath(d))) else 'pi4'


def board_notes(dirs):
    """(English, Japanese) texts naming the board when any directory is a reTerminal one; None for Pi 4 only."""
    by = {'reterminal': [], 'pi4': []}
    for d in dirs:
        m = re.search(r'-rows(\d+)-(\d+)/?$', os.path.basename(os.path.normpath(d)))
        by[board_of(d)].append('%s-%s' % m.groups() if m else os.path.basename(os.path.normpath(d)))
    if not by['reterminal']:
        return None
    names = {'reterminal': 'the reTerminal (CM4)', 'pi4': 'the Pi 4'}
    if not by['pi4']:
        return ('All rows measured on the reTerminal (CM4) (a Compute Module 4, the same BCM2711 / V3D 4.2 as the Pi 4), '
                'not on the Pi 4 board.', 'reTerminal (CM4) 上で')
    en = 'Measured on two boards: ' + '; '.join(
        'rows %s measured on %s' % (', '.join(by[b]), names[b]) for b in ('reterminal', 'pi4') if by[b]) + '.'
    ja = '（' + '、'.join('行 %s は %s' % (', '.join(by[b]), 'reTerminal (CM4)' if b == 'reterminal' else 'Pi 4')
                         for b in ('reterminal', 'pi4') if by[b]) + '）'
    return en, ja


def expand(c):
    """A short hash as the full one when this checkout knows it."""
    if c and len(c) < 40:
        r = subprocess.run(['git', '-C', HERE, 'rev-parse', '--verify', '--quiet', c + '^{commit}'],
                           capture_output=True, text=True)
        if r.returncode == 0 and re.fullmatch(r'[0-9a-f]{40}', r.stdout.strip()):
            return r.stdout.strip()
    return c


def run(cmd):
    p = subprocess.run([sys.executable, '-I'] + cmd, capture_output=True, text=True)
    return p.returncode, p.stdout, p.stderr


def read_tallies(dirs):
    """{label: (pass, fail, ns, other)} from the <LABEL>.tally.txt TOTAL rows; and the labels without a TOTAL row."""
    res, bad = {}, []
    for d in dirs:
        if not os.path.isdir(d):
            continue
        for fn in sorted(os.listdir(d)):
            if fn.endswith('.tally.txt'):
                lab = fn[:-len('.tally.txt')]
                m = TOTAL_ROW.search(read(os.path.join(d, fn)))
                if m:
                    res[lab] = tuple(int(x) for x in m.groups())
                else:
                    bad.append(lab)
    return res, bad


def console_figures(dirs, superseded):
    """Run times, GPU recoveries, hangs, resets, unfinished images from pi4-console-scan.py.

    Returns (figures dict, problem or None). One row per label (the last one wins); labels in
    `superseded` (a later re-split replaced them) are left out of every figure.
    """
    consoles = [d for d in dirs if os.path.isdir(d) and any(f.endswith('.console.txt') for f in os.listdir(d))]
    if not consoles:
        return None, None
    rc, o, e = run([SCAN, '-q'] + consoles)
    if rc not in (0, 1):
        return None, 'pi4-console-scan.py could not run: %s' % (e.strip() or o.strip() or 'exit %d' % rc)
    rows = {}
    for l in o.splitlines():
        m = SCAN_ROW.match(l)
        if m:
            rows[m.group(1)] = m.groups()
    f = dict(images=0, secs=0.0, secs_unknown=0, partial_secs=0, rec=0, hang=0, wdog=0, unfinished=0,
             rec_l=[], hang_l=[], wdog_l=[], unf_l=[], skipped=sorted(l for l in rows if l in superseded))
    for lab, (_, run_t, _, rec, _, hung, _, _, resets, _, end) in rows.items():
        if lab in superseded:
            continue
        f['images'] += 1
        if run_t == '?':
            f['secs_unknown'] += 1
        else:
            f['secs'] += float(run_t.rstrip('s+ '))
            f['partial_secs'] += run_t.endswith('+')
        if int(rec):
            f['rec'] += int(rec)
            f['rec_l'].append(lab)
        if hung != '-':
            f['hang'] += 1
            f['hang_l'].append(lab)
        if int(resets):
            f['wdog'] += int(resets)
            f['wdog_l'].append(lab)
        if end.startswith('!! NO FINISH'):
            f['unfinished'] += 1
            f['unf_l'].append(lab)
    return f, None


def hms(sec):
    sec = int(round(sec))
    return '%d h %02d min' % (sec // 3600, sec % 3600 // 60) if sec >= 3600 else '%d min %02d s' % (sec // 60, sec % 60)


def figures_text(f, ja=False):
    """The run-time / recovery / hang / reset totals as one sentence (English, or Japanese for STATUS.md)."""
    if f is None:
        return '実行時間・復旧・ハングはコンソール記録なし' if ja else 'run times, recoveries and hangs: no console records'
    named = sorted(set(f['rec_l'] + f['hang_l'] + f['wdog_l'] + f['unf_l']))
    labs = ' '.join(named) if named else ('なし' if ja else 'none')
    extra = ''
    if f['secs_unknown'] or f['partial_secs']:
        extra = ('（時間不明 %d・途中 %d）' if ja else ' (%d without a time, %d partial)') % (f['secs_unknown'], f['partial_secs'])
    if ja:
        return ('実行時間の合計 %s%s、GPU 復旧 %d、ハング %d、ウォッチドッグ/リセット %d、未完了 %d（該当: %s）' % (
            hms(f['secs']), extra, f['rec'], f['hang'], f['wdog'], f['unfinished'], labs))
    return ('summed run times %s%s, GPU recoveries %d, hangs %d, watchdog resets %d, unfinished images %d (images with any: %s)' % (
        hms(f['secs']), extra, f['rec'], f['hang'], f['wdog'], f['unfinished'], labs))


def recoveries(dirs):
    tot, seen = 0, False
    for d in dirs:
        r = os.path.join(d, 'README.md')
        if os.path.isfile(r):
            for m in RECOVERIES.finditer(read(r)):
                tot, seen = tot + int(m.group(1)), True
                break
    return tot if seen else None


# (file under the repo root, regex of the current Pi 4 text, what it is). Matched in the file, not by line number.
ANCHORS = [
    # RESULTS.md: the entry pi4-results2 wrote ("**Pi 4, whole tree**"), what this tool drafts (same lead, "PARTIAL: "
    # when incomplete) and the older "first nine images" form; each runs to the next blank line
    ('tools/cts/RESULTS.md',
     re.compile(r'^(?:PARTIAL: )?\*\*Pi 4, (?:whole tree|first nine images)\*\*.*?(?=\n\n|\Z)', re.M | re.S),
     'RESULTS.md Pi 4 ES 3.0 entry'),
    # STATUS.md: one sentence, from "Pi 4 は" to the full stop followed by "i.MX8MP", white space or the end;
    # full stops inside its parentheses are followed by more text and do not end it
    ('tools/cts/STATUS.md',
     re.compile(r'Pi 4 は(?:全ツリー（|（途中、記録が不完全）|全 \d+ 画像| 91 画像のうち 9 画像だけ)[^\n]*?。(?=i\.MX8MP|\s|$)'),
     'STATUS.md Pi 4 sentence'),
    # ROADMAP.md: the stage 4 bullet and its indented continuation lines
    ('ROADMAP.md',
     re.compile(r'^- Raspberry Pi 4: (?:the whole tree|9 of its 91 images|(?:PARTIAL: )?\d+ of \d+ images)'
                r'[^\n]*(?:\n  [^\n]*)*', re.M),
     'ROADMAP.md stage 4 Pi 4 bullet'),
]


def find_anchors(root, repl):
    """[(label, path, text, match-or-None, problem-or-None, replacement)] for the three docs under root."""
    res = []
    for (rel_path, rx, label), new in zip(ANCHORS, repl):
        try:
            text = open(os.path.join(root, rel_path), encoding='utf-8', newline='').read()
        except OSError as e:
            res.append((label, rel_path, None, None, 'cannot read %s: %s' % (rel_path, e.strerror), new))
            continue
        ms = list(rx.finditer(text))
        if len(ms) != 1:
            res.append((label, rel_path, text, None, 'anchor %s in %s: %s' % (
                'missing' if not ms else 'matches %d times' % len(ms), rel_path, rx.pattern), new))
        else:
            res.append((label, rel_path, text, ms[0], None, new))
    return res


def load(name):
    """A sibling tool as a module (not modified, imported for its helpers)."""
    spec = importlib.util.spec_from_file_location(name.replace('-', '_'), os.path.join(HERE, name + '.py'))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def mixed_resolve(args, problems):
    """Resolve the labels of a mixed-commit tree. Returns a dict, problems get the findings.

    keys: commits (stated, full), group (label -> commit of its record), tallies, none_by, aborted,
    superseded (parent labels re-split), replaced [(label, older commit, newer commit, newer dir)], dirs_of.
    """
    check = load('check-pi4-gles3-log')
    uart = load('deqp-uart-tally')
    stated = []
    for c in args.mixed_commit:
        c = c.lower()
        if not re.fullmatch(r'[0-9a-f]{40}', c):
            problems.append('--mixed-commit %s is not a full 40-digit sha' % c)
        elif c not in stated:
            stated.append(c)
    counts = {}
    labels = check.labels_of(args.table, counts)
    dirs = [d for d in args.dirs if os.path.isdir(d)]
    for d in args.dirs:
        if not os.path.isdir(d):
            problems.append('%s: no such session directory' % d)
    dir_commit = {}
    for d in dirs:
        c = commit_of(d)
        c = expand(c) if c else None
        hit = [s for s in stated if c and (s.startswith(c) or c.startswith(s))]
        if not c:
            problems.append('%s: no commit named (README.md "commit" line)' % rel(d))
        elif not hit:
            problems.append('%s names commit %s, not one of the --mixed-commit commits' % (rel(d), c[:8]))
        else:
            dir_commit[d] = hit[0]
    for s in stated:
        if s not in dir_commit.values():
            problems.append('--mixed-commit %s: no session directory names it' % s[:8])
    # per commit group: completeness findings other than the per-label ones, which are resolved below
    superseded = set()
    for s in stated:
        group = [d for d in dirs if dir_commit.get(d) == s]
        if not group:
            continue
        rc, o, e = run([CHECK, '--commit', s, '--tree', args.table] + group)
        for l in o.splitlines():
            m = SUPERSEDED.match(l)
            if m:
                superseded.add(m.group(1))
            if l.startswith('FAIL:'):
                p = l[5:].strip()
                if re.match(r'(missing \(\d+\):|aborted, no complete deqp summary|.*: tallies in \d+ directories)', p):
                    continue
                problems.append(p)
        if rc not in (0, 1):
            problems.append('check-pi4-gles3-log.py could not run: %s' % (e.strip() or 'exit %d' % rc))
    # label -> records in argument order; the last wins
    where = {}
    for d in dirs:
        if d not in dir_commit:
            continue
        for fn in sorted(os.listdir(d)):
            if fn.endswith('.tally.txt'):
                where.setdefault(fn[:-len('.tally.txt')], []).append((d, os.path.join(d, fn)))
    tallies, group, aborted, replaced, missing = {}, {}, [], [], []
    for lab in labels:
        recs = where.get(lab, [])
        if not recs:
            missing.append(lab)
            continue
        d, path = recs[-1]
        for od, _ in recs[:-1]:
            replaced.append((lab, dir_commit[od], dir_commit[d], d))
        group[lab] = dir_commit[d]
        m = TOTAL_ROW.search(read(path))
        if m:
            tallies[lab] = tuple(int(x) for x in m.groups())
        else:
            problems.append('%s.tally.txt has no TOTAL row' % lab)
        if not (check.complete(path) or (counts.get(lab) == 1 and check.refused_one_case(path))):
            aborted.append(lab)
    if missing:
        problems.append('missing (%d): %s' % (len(missing), ' '.join(missing)))
    if aborted:
        problems.append('aborted, no complete deqp summary (%d): %s' % (len(aborted), ' '.join(aborted)))
    extra = sorted(l for l in where if l not in labels and l not in superseded)
    if extra:
        problems.append('tallies not in the tree: %s' % ' '.join(extra))
    # cases without a result: the mustpass cases of the label's filters minus what its tally holds
    filters, label = {}, None
    for line in read(args.table).splitlines():
        line = line.strip()
        m = re.match(r'# image (\S+):', line)
        if m:
            label = m.group(1)
        elif line and not line.startswith('#') and label:
            filters[label] = line.split(',')
            label = None
    cases = [l for l in read(args.mustpass).splitlines() if l.strip() and not l.startswith('#')]
    none_by = {}
    for lab in tallies:
        rx = uart.filter_regex(filters.get(lab, []))
        inside = sum(1 for c in cases if rx and rx.match(c))
        none_by[lab] = max(0, inside - sum(tallies[lab]))
    return dict(commits=stated, group=group, tallies=tallies, none_by=none_by, aborted=aborted,
                superseded=superseded, replaced=replaced, labels=labels)


def groups_of(mixed):
    """[(commit, [labels recorded at it])] in the order of the stated commits, labels in the table's order."""
    return [(c, [l for l in mixed['labels'] if mixed['group'].get(l) == c]) for c in mixed['commits']]


def replaced_txt(mixed):
    seen, out = set(), []
    for lab, old, new, _ in mixed['replaced']:
        if lab not in seen:
            seen.add(lab)
            out.append('%s (%s%s)' % (lab, old[:8], '' if old == new else ' -> ' + new[:8]))
    out += ['%s (re-split)' % p for p in sorted(mixed['superseded'])]
    return ', '.join(out)


def mixed_texts(mixed):
    """(on_full, short for STATUS, short for ROADMAP, issue commit line) naming every commit and its labels."""
    gs = groups_of(mixed)
    most = max(range(len(gs)), key=lambda i: len(gs[i][1])) if gs else 0

    def part(i, c, labs, ja=False):
        if i == most and len(gs) > 1:
            return ('その他の %d ラベル' if ja else 'the other %d labels') % len(labs)
        if len(gs) == 1:
            return ('全 %d ラベル' if ja else 'all %d labels') % len(labs)
        return ('%d ラベル: %s' if ja else '%d labels: %s') % (len(labs), ' '.join(labs) or '-')
    full = ' and '.join('`%s` (%s)' % (c, part(i, c, l)) for i, (c, l) in enumerate(gs))
    ja = ' と '.join('%s（%s）' % (c[:8], part(i, c, l, True)) for i, (c, l) in enumerate(gs))
    md = ' and '.join('`%s` (%s)' % (c[:8], part(i, c, l)) for i, (c, l) in enumerate(gs))
    line = 'Commits (mixed-commit tree, a later session supersedes an earlier record of the same label): ' + '; '.join(
        '`%s`: %s' % (c, part(i, c, l)) for i, (c, l) in enumerate(gs)) + '.'
    return full, ja, md, line


def report(args, out):
    dirs = args.dirs
    problems = []
    commits = []
    mixed = None
    if args.mixed_commit:
        if args.commit:
            problems.append('--commit and --mixed-commit together')
        mixed = mixed_resolve(args, problems)
        sha = mixed['commits'][0] if mixed['commits'] else None
    else:
        for d in dirs:
            c = commit_of(d) if os.path.isdir(d) else None
            if c and not any(c.startswith(x) or x.startswith(c) for x in commits):
                commits.append(c)
        if args.commit:
            sha = args.commit.lower()
        else:
            sha = expand(commits[0]) if commits else None
        if len(commits) > 1:
            problems.append('the session directories name different commits: %s' % ', '.join(c[:8] for c in commits))

    labels = labels_of(args.table)
    mustpass = mustpass_count(args.mustpass)

    ok = True
    aborted = []
    superseded = set()
    if mixed:
        aborted = mixed['aborted']
        superseded = set(mixed['superseded'])
    elif sha and re.fullmatch(r'[0-9a-f]{40}', sha):
        rc, o, e = run([CHECK, '--commit', sha, '--tree', args.table] + dirs)
        for l in o.splitlines():
            m = SUPERSEDED.match(l)
            if m:
                superseded.add(m.group(1))
            if l.startswith('FAIL:'):
                p = l[5:].strip()
                problems.append(p)
                m = re.match(r'aborted, no complete deqp summary \(\d+\): (.*)', p)
                if m:
                    aborted += m.group(1).split()
        if rc not in (0, 1):
            problems.append('check-pi4-gles3-log.py could not run: %s' % (e.strip() or 'exit %d' % rc))
        elif rc == 1 and not any(l.startswith('FAIL:') for l in o.splitlines()):
            problems.append('check-pi4-gles3-log.py failed: %s' % (e.strip() or o.strip()))
    else:
        problems.append('no full 40-digit commit sha known (README.md "commit" line, or --commit)')

    none_by = {}
    if mixed:
        tallies, none_by = mixed['tallies'], mixed['none_by']
    else:
        tallies, no_total = read_tallies(dirs)
        for lab in no_total:
            problems.append('%s.tally.txt has no TOTAL row' % lab)

        rc, o, e = run([NOTPASS, '--pi4', '--mustpass', args.mustpass, '--tree', args.table] + dirs)
        if rc != 0:
            problems.append('gles3-notpass.py --pi4 could not run: %s' % (e.strip() or o.strip() or 'exit %d' % rc))
        else:
            # a console gles3-notpass.py skipped (its label is gone from the tree, every case it ran is
            # counted under a label of the tree) is not counted here either: each case once
            for l in e.splitlines():
                m = re.match(r'gles3-notpass: note: (\S+) \(.*\) is skipped', l)
                if m:
                    tallies.pop(m.group(1), None)
                    superseded.add(m.group(1))
            for l in o.splitlines():
                m = re.match(r'(\S+)\.console\.txt:NoResult ', l)
                if m:
                    none_by[m.group(1)] = none_by.get(m.group(1), 0) + 1

    figs, fprob = console_figures(dirs, superseded)
    if fprob:
        problems.append(fprob)
    ok = not problems
    npass = sum(t[0] for t in tallies.values())
    nfail = sum(t[1] for t in tallies.values())
    nns = sum(t[2] for t in tallies.values())
    nother = sum(t[3] for t in tallies.values())
    nnone = sum(none_by.values())
    in_run = npass + nfail + nns + nother + nnone
    run_labels = [l for l in labels if l in tallies]
    img_run, img_all = len(run_labels), len(labels)
    not_run = mustpass - in_run
    aborted = [l for l in labels if l in aborted]
    rec = recoveries(dirs)
    rec_txt = 'GPU recoveries: %s' % ('%d' % rec if rec is not None else 'not stated in the READMEs')
    fig_en, fig_ja = figures_text(figs), figures_text(figs, ja=True)
    if figs and figs['skipped']:
        fig_en += '; superseded by a re-split and not counted: %s' % ' '.join(figs['skipped'])
    full = sha or 'an unnamed commit'
    short = full[:8]
    dirs_txt = ', '.join('`%s/`' % rel(d) for d in dirs)
    partial = '' if ok else 'PARTIAL: '
    five = tuple(n(x) for x in (npass, nfail, nns, nother, nnone))
    ab_txt = ('%d aborted (%s)' % (len(aborted), ' '.join(aborted))) if aborted else 'none aborted'
    ab_ja = ('%d 画像が途中で止まった（%s）' % (len(aborted), ' '.join(aborted))) if aborted else '途中で止まった画像なし'
    imgs = '%d of %d images' % (img_run, img_all)

    on_full, short_ja, short_md, commit_line = '`%s`' % full, short, '`%s`' % short, 'Commit: `%s`.' % full
    if mixed:
        on_full, short_ja, short_md, commit_line = mixed_texts(mixed)
    P = lambda s='': print(scrub(s, dirs), file=out)
    P('=== pi4-gles3-report: Pi 4 dEQP-GLES3 drafts (%s) ===' % args.date)
    if not ok:
        P('*** PARTIAL: the completeness check failed; these drafts are not final ***')
        for p in problems:
            P('  problem: %s' % p)
    P()
    P('--- RESULTS.md (ES 3.0 section, replaces the Pi 4 entry "**Pi 4, first nine images**") ---')
    results_txt = (
        '%s**Pi 4, whole tree** on %s (origin/main, tryboot, console through the UART bridge in `$BOARD_UART`;\n'
        '`tools/cts/pi4-gles3-tree.txt`, %d images; recipe `docs/es3/board-recipe-pi4.md`), %s: %s run, %s '
        'mustpass cases of %s in them, %s pass / %s fail / %s NotSupported / %s other / %s without a result, %s; %s. '
        'Records: %s. Every case that is not Pass: `docs/es3/pi4-gles3-fails.tsv`.' % (
            partial, on_full, img_all, args.date, imgs, n(in_run), n(mustpass), *five, ab_txt, rec_txt, dirs_txt))
    bn = board_notes(dirs)
    if bn:
        results_txt += ' ' + bn[0]
    results_txt += ' Console scan (`tools/cts/pi4-console-scan.py`): %s.' % fig_en
    if mixed and mixed['replaced']:
        results_txt += ' Superseded records (the later session replaces the earlier): %s.' % replaced_txt(mixed)
    if not_run:
        results_txt += ' %s mustpass cases are in images not run.' % n(not_run)
    for p in problems:
        results_txt += '\n- PARTIAL, not final: %s.' % p
    P(results_txt)
    P()
    P('--- STATUS.md (Japanese, current state only) ---')
    status_txt = ('Pi 4 は%s全 %d 画像のうち %d 画像を %s（%s）で%s実行し（全ツリー）、これらの画像の必須 %s 件中 合格 %s / 失敗 %s / 未対応 %s / その他 %s / 結果なし %s、%s、'
                  '%s（失敗の一覧は docs/es3/pi4-gles3-fails.tsv）。' % (
                      '（途中、記録が不完全）' if not ok else '', img_all, img_run, short_ja, args.date, bn[1] if bn else '', n(in_run), *five, ab_ja,
                      'GPU 復旧 %d' % rec if rec is not None else 'GPU 復旧は README に記載なし'))
    status_txt += fig_ja + '。'
    P(status_txt)
    P()
    P('--- ROADMAP.md (stage 4, Raspberry Pi 4 line) ---')
    roadmap_txt = ('- Raspberry Pi 4: %s%s of the dEQP-GLES3 tree at %s (%s): %s mustpass cases, %s Pass / %s Fail / '
                   '%s NotSupported / %s other / %s without a result, %s (#2).' % (
                       partial, imgs, short_md, args.date, n(in_run), *five, ab_txt))
    P(roadmap_txt)
    P()
    P('--- GitHub issue #2 comment ---')
    P('%s**Pi 4 dEQP-GLES3, %s**' % (partial, args.date))
    P()
    P('- %s' % commit_line)
    P('- Images run: %s (table `tools/cts/pi4-gles3-tree.txt`); %s.' % (imgs, ab_txt))
    P('- Records: %s.' % dirs_txt)
    if bn:
        P('- Board: %s' % bn[0])
    P('- %s.' % rec_txt)
    P('- Console scan: %s.' % fig_en)
    P('- Totals (mustpass %s; %s in the images run): %s Pass / %s Fail / %s NotSupported / %s other / %s without a result.'
      % (n(mustpass), n(in_run), *five))
    if mixed and mixed['replaced']:
        P('- Superseded records (the later session replaces the earlier): %s.' % replaced_txt(mixed))
    left = [p for p in problems]
    left.append('triage of the not-pass groups into issues (`docs/es3/pi4-gles3-fails.tsv`)')
    P('- Remains: %s.' % '; '.join(left))

    repl = [results_txt, status_txt, roadmap_txt]
    root = args.apply or args.root
    anchors = find_anchors(root, repl)
    P()
    P('--- anchors (the current text each draft replaces, matched in the file; tree %s) ---'
      % ('given by --apply' if args.apply else 'this checkout' if root == ROOT else 'given by --root'))
    for label, path, text, m, prob, new in anchors:
        if prob:
            P('%s: %s' % (label, prob))
            continue
        P('%s: %s line %d, replaces' % (label, path, text.count('\n', 0, m.start()) + 1))
        for l in m.group(0).split('\n'):
            P('  - %s' % l)
        P('  with the %s draft above' % path.rsplit('/', 1)[-1])
    if args.apply:
        bad = [a[4] for a in anchors if a[4]]
        if not ok:
            bad.append('the drafts are PARTIAL')
        if bad:
            P('--apply: refused, nothing written: %s' % '; '.join(bad))
            return 1
        for label, path, text, m, prob, new in anchors:
            with open(os.path.join(args.apply, path), 'w', encoding='utf-8', newline='') as f:
                f.write(text[:m.start()] + new + text[m.end():])
        P('--apply: rewrote %s' % ', '.join(a[1] for a in anchors))
    return 0 if ok else 1


CASE_NAME = re.compile(r'^dEQP-GLES3\.[^\s*,]+$')


def fold_report(args, out):
    """The whole-tree figure with every case counted once, the newest record holding it deciding."""
    uart = load('deqp-uart-tally')
    names = [l.strip() for l in read(args.mustpass).splitlines() if l.strip() and not l.startswith('#')]
    badl = [l for l in names if not CASE_NAME.match(l)]
    if not names or badl:
        print('pi4-gles3-report: --mustpass %s is not a list of case names (first bad line: %s); '
              'the default is gles3-mustpass.txt' % (os.path.basename(args.mustpass), badl[0][:60] if badl else 'empty'),
              file=sys.stderr)
        return 2
    must = set(names)
    seen = {}      # case -> (status, record)
    held = {}      # case -> [records holding it, in order]
    recs = []
    for d in args.dirs:
        if not os.path.isdir(d):
            print('pi4-gles3-report: %s: no such session directory' % d, file=sys.stderr)
            return 2
        for fn in sorted(os.listdir(d)):
            if fn.endswith('.console.txt'):
                lab = fn[:-len('.console.txt')]
                got = uart.scan(read(os.path.join(d, fn)))['got']
                rec = '%s/%s' % (os.path.basename(os.path.normpath(d)), lab)
                recs.append((lab, rec, got))
                for c, st in got.items():
                    held.setdefault(c, []).append(rec)
                    seen[c] = (st, rec)
    labs = {r[0] for r in recs}

    def parent(lab):
        ps = [l for l in labs if l != lab and lab.startswith(l)]
        return max(ps, key=len) if ps else lab

    def kind(c):
        s = seen[c][0] if c in seen else None
        return 'none' if s is None else {'Pass': 'pass', 'Fail': 'fail', 'NotSupported': 'ns'}.get(s, 'other')
    cols = ['pass', 'fail', 'ns', 'other', 'none']
    fam = {}
    for c in names:
        p = c.split('.')
        g = fam.setdefault('info' if p[1] == 'info' else p[2] if len(p) > 3 else c, dict.fromkeys(cols, 0))
        g[kind(c)] += 1
    tot = {k: sum(g[k] for g in fam.values()) for k in cols}
    total = sum(tot.values())
    dup = sorted(c for c, r in held.items() if len(r) > 1 and c in must)
    outside = sorted(c for c in held if c not in must)
    # records' own share: the cases each record decides, under its parent label
    won = {}
    for c in names:
        if c in seen:
            won.setdefault(seen[c][1], 0)
            won[seen[c][1]] += 1
    P = lambda s='': print(s, file=out)
    P('=== pi4-gles3-report --fold-sublabels: %d records in %d session directories ===' % (len(recs), len(args.dirs)))
    P('%-34s %-8s %7s %7s' % ('record', 'parent', 'cases', 'counted'))
    for lab, rec, got in recs:
        P('%-34s %-8s %7d %7d' % (rec, parent(lab), len(got), won.get(rec, 0)))
    P()
    P('%-28s %7s %6s %6s %6s %6s' % (('family',) + tuple(cols)))
    for g in sorted(fam):
        P('%-28s %7d %6d %6d %6d %6d' % ((g,) + tuple(fam[g][k] for k in cols)))
    P('%-28s %7d %6d %6d %6d %6d' % (('TOTAL',) + tuple(tot[k] for k in cols)))
    P()
    P('superseded: %d case results of older records replaced by a newer record holding the same case; %d cases '
      'held by more than one record%s' % (sum(len(held[c]) - 1 for c in dup), len(dup),
                                          (' (first: %s)' % dup[0]) if dup else ''))
    for c in dup[:20]:
        P('  duplicate %s: %s -> %s' % (c, ' '.join(held[c][:-1]), held[c][-1]))
    if len(dup) > 20:
        P('  ... %d more' % (len(dup) - 20))
    P('outside the mustpass list, not counted: %d%s' % (len(outside), (' (first: %s)' % outside[0]) if outside else ''))
    ok = total == len(names) and len(set(names)) == len(names)
    P('mustpass %s names: %s' % (n(len(names)), 'OK' if ok else 'FAIL (duplicate names in the list)'))
    P('check: sum %s == mustpass %s%s: %s' % (n(total), n(len(names)),
      '' if len(names) == 42810 else ' (not the 42,810 of gles3-mustpass.txt)', 'OK' if ok else 'FAIL'))
    P('whole tree: %s pass / %s fail / %s NotSupported / %s other / %s without a result, of %s'
      % (*(n(tot[k]) for k in cols), n(total)))
    return 0 if ok else 1


def self_test():
    fails = []
    cases = []

    def expect(name, cond, detail=''):
        cases.append(name)
        print('%s %s%s' % ('ok  ' if cond else 'FAIL', name, '' if cond else ' ' + detail))
        if not cond:
            fails.append(name)

    sha = 'a' * 40
    me = os.path.abspath(__file__)

    def rep(td, *extra):
        p = subprocess.run([sys.executable, '-I', me, '--table', os.path.join(td, 'tree.txt'),
                            '--mustpass', os.path.join(td, 'mustpass.txt'), '--date', '2026-11-08',
                            '--root', os.path.join(td, 'docs')] + list(extra),
                           capture_output=True, text=True)
        return p.returncode, p.stdout + p.stderr

    with tempfile.TemporaryDirectory() as td:
        with open(os.path.join(td, 'tree.txt'), 'w') as f:
            f.write('# image A1: a\ndEQP-GLES3.a.*\n# image B1: b\ndEQP-GLES3.b.*\n# image C1: c\ndEQP-GLES3.c.*\n')
        with open(os.path.join(td, 'mustpass.txt'), 'w') as f:
            f.write('\n'.join(['dEQP-GLES3.a.pass', 'dEQP-GLES3.a.fail', 'dEQP-GLES3.b.zeta', 'dEQP-GLES3.b.alpha',
                               'dEQP-GLES3.c.unsupported', 'dEQP-GLES3.c.pass']) + '\n')

        def session(name, labels, consoles, readme_extra=''):
            d = os.path.join(td, name)
            os.makedirs(d)
            with open(os.path.join(d, 'README.md'), 'w') as f:
                f.write('# synthetic\n\ncommit: %s\n%s' % (sha, readme_extra))
            for lab in labels:
                with open(os.path.join(d, lab + '.console.txt'), 'w') as f:
                    f.write(consoles[lab])
                tot = {'A1': (1, 1, 0, 0), 'B1': (0, 1, 0, 1), 'C1': (1, 0, 1, 0)}[lab]
                with open(os.path.join(d, lab + '.tally.txt'), 'w') as f:
                    f.write('%s.console.txt: deqp: done: complete=1 | deqp: summary: 2 cases begun, 2 with a result, 0 without\n'
                            'group pass fail n/s other\nTOTAL %d %d %d %d\n' % ((lab,) + tot))
            return d

        con = {
            'A1': 'deqp: Pass dEQP-GLES3.a.pass\ndeqp: Fail dEQP-GLES3.a.fail\ndeqp: summary: 2 cases begun, 2 with a result, 0 without\n',
            'B1': 'deqp: Fail dEQP-GLES3.b.zeta\ndeqp: Crash dEQP-GLES3.b.alpha\ndeqp: summary: 2 cases begun, 2 with a result, 0 without\n',
            'C1': 'deqp: NotSupported dEQP-GLES3.c.unsupported\ndeqp: Pass dEQP-GLES3.c.pass\ndeqp: summary: 2 cases begun, 2 with a result, 0 without\n',
        }
        # run time, recovery, hang and reset figures: synthetic consoles in the style of pi4-console-scan.py
        def rec_block(ms):
            return ('v3d_deqp DONE: build %s, filter x\n  2 cases in %d ms, record at %d s after boot, reset at ~250 s\n'
                    'v3d_deqp: build %s DONE: 2 cases, 2 with a result\n' % ('a' * 40, ms, ms // 1000, 'a' * 40))

        run_hdr = ('deqp: case filter \'dEQP-GLES3.x.*\'\n')
        con['A1'] = ('*** Booting Zephyr OS build x ***\n' + run_hdr
                     + 'osal(v3d): job 4: GPU reset (recovery 1)\n' + con['A1']
                     + rec_block(90000))
        con['B1'] = ('*** Booting Zephyr OS build x ***\n' + run_hdr + con['B1']
                     + rec_block(30000))
        con['C1'] = ('*** Booting Zephyr OS build x ***\n' + run_hdr + con['C1']
                     + rec_block(15000))
        s1 = session('s1-rows0-1', ['A1', 'B1'], con, '2 GPU recoveries\n')
        s2 = session('s2-rows2-2', ['C1'], con)

        docs = os.path.join(td, 'docs')
        os.makedirs(os.path.join(docs, 'tools', 'cts'))
        pi4_results = '**Pi 4, first nine images** on `925dbca9` (old\ntext): 9 of 91 images.'
        pi4_status = 'Pi 4 は 91 画像のうち 9 画像だけ（925dbca9）で、4,917 件中 3,943 合格（失敗の一覧は x）。'
        pi4_road = '- Raspberry Pi 4: 9 of its 91 images at `925dbca9`: 4,917\n  cases.\n  more.\n- i.MX8MP: next'
        files = {
            'tools/cts/RESULTS.md': 'head\n\n%s\n\n**next entry**\n' % pi4_results,
            'tools/cts/STATUS.md': 'x ES 3.0。 %s 残り。\n' % pi4_status,
            'ROADMAP.md': '## stage 4\n%s\n' % pi4_road,
        }

        def write_docs(over=None):
            for p, t in files.items():
                with open(os.path.join(docs, p), 'w', encoding='utf-8', newline='') as f:
                    f.write((over or {}).get(p, t))

        write_docs()
        rc, out = rep(td, s1, s2)
        expect('complete record: exit 0', rc == 0, out)
        expect('totals: 6 mustpass, 2 pass / 2 fail / 1 NotSupported / 1 other / 0 without',
               'mustpass 6' in out and '2 Pass / 2 Fail / 1 NotSupported / 1 other / 0 without a result' in out, out)
        expect('commit, images run, recoveries and the four blocks named',
               sha in out and '3 of 3 images' in out and 'GPU recoveries: 2' in out and 'PARTIAL' not in out
               and all(h in out for h in ('--- RESULTS.md', '--- STATUS.md', '--- ROADMAP.md', '--- GitHub issue #2', '--- anchors')), out)
        expect('anchors found with their line numbers',
               'RESULTS.md Pi 4 ES 3.0 entry: tools/cts/RESULTS.md line 3' in out
               and 'ROADMAP.md stage 4 Pi 4 bullet: ROADMAP.md line 2' in out, out)
        figs, prob = console_figures([s1, s2], set())
        expect('scan figures: three images, 135 s, one recovery in A1',
               figs is not None and figs['images'] == 3 and figs['unfinished'] == 0 and figs['hang'] == 0
               and figs['rec'] == 1 and figs['rec_l'] == ['A1'] and figs['secs'] == 135.0
               and figs['secs_unknown'] == 0, repr((figs, prob)))
        expect('scan figures in the RESULTS, STATUS and issue drafts',
               out.count('GPU recoveries 1,') >= 2 and '実行時間の合計' in out and 'GPU 復旧 2' in out
               and 'hangs 0, watchdog resets 0, unfinished images 0 (images with any: A1)' in out
               and 'Console scan:' in out, out)
        figs, prob = console_figures([s1, s2], {'A1'})
        expect('a superseded label is not counted', figs['images'] == 2 and figs['secs'] == 45.0 and figs['rec'] == 0 and figs['skipped'] == ['A1'], repr(figs))
        # a record whose label the tree no longer has (B1 re-split into B1a, B1b) counts no case twice
        fx = os.path.join(HERE, 'testdata', 'pi4-gles3-report')
        p = subprocess.run([sys.executable, '-I', me, '--table', os.path.join(fx, 'tree.txt'),
                            '--mustpass', os.path.join(fx, 'mustpass.txt'), '--date', '2026-11-08',
                            '--root', os.path.join(td, 'docs'), os.path.join(fx, 's1'), os.path.join(fx, 's2')],
                           capture_output=True, text=True)
        out = p.stdout + p.stderr
        expect('superseded tally: each mustpass case counted once, 4 of 4, the old B1 record not added',
               p.returncode == 0 and '4 mustpass cases of 4 in them' in out
               and '2 pass / 1 fail / 0 NotSupported / 1 other / 0 without a result' in out and 'PARTIAL' not in out, out)
        expect('no absolute path in the output', td not in out and '/home/' not in out, out)

        # the board: Pi 4 dirs unchanged, reTerminal dirs named, a mix says which rows came from which board
        rc, pi_out = rep(td, s1, s2)
        sr1 = session('2026-12-04-reterminal-pi4-gles3-aaaaaaaa-rows0-1', ['A1', 'B1'], con, '2 GPU recoveries\n')
        sr2 = session('2026-12-04-reterminal-pi4-gles3-aaaaaaaa-rows2-2', ['C1'], con)
        sp2 = session('2026-12-04-pi4-gles3-aaaaaaaa-rows2-2', ['C1'], con)
        rc, out = rep(td, sr1, sr2)
        expect('reTerminal dirs: exit 0, board named in RESULTS, STATUS and issue drafts',
               rc == 0 and out.count('measured on the reTerminal (CM4)') >= 2 and 'reTerminal (CM4) 上で実行し' in out
               and 'Pi 4 は全 3 画像のうち 3 画像' in out and 'PARTIAL' not in out, out)
        expect('Pi 4 dirs: no board text', 'reTerminal' not in pi_out, pi_out)
        rc, out = rep(td, sr1, sp2)
        expect('mixed Pi 4 and reTerminal dirs: rows per board',
               rc == 0 and 'rows 0-1 measured on the reTerminal (CM4); rows 2-2 measured on the Pi 4' in out
               and '行 0-1 は reTerminal (CM4)、行 2-2 は Pi 4' in out and 'All rows measured' not in out, out)

        os.remove(os.path.join(s2, 'C1.tally.txt'))
        rc, out = rep(td, s1, s2)
        expect('missing tally: PARTIAL, exit 1, names the label',
               rc == 1 and 'PARTIAL' in out and 'missing (1): C1' in out and '--- GitHub issue #2' in out, out)
        rc, out = rep(td, '--apply', docs, s1, s2)
        expect('--apply on PARTIAL drafts is refused', rc == 1 and 'refused' in out, out)
        with open(os.path.join(s2, 'C1.tally.txt'), 'w') as f:
            f.write('C1.console.txt: deqp: done: complete=1 | deqp: summary: 2 cases begun, 2 with a result, 0 without\n'
                    'TOTAL 1 0 1 0\n')

        rc, out = rep(td, '--apply', docs, s1, s2)
        new = {p: open(os.path.join(docs, p), encoding='utf-8').read() for p in files}
        expect('--apply: exit 0, one replacement in each of the three docs',
               rc == 0 and all('925dbca9' not in t for t in new.values())
               and new['tools/cts/RESULTS.md'].count('**Pi 4, whole tree**') == 1
               and new['tools/cts/RESULTS.md'].endswith('\n\n**next entry**\n')
               and new['tools/cts/STATUS.md'].count('Pi 4 は全 3 画像のうち 3 画像') == 1
               and new['tools/cts/STATUS.md'].endswith('。 残り。\n')
               and new['ROADMAP.md'].count('- Raspberry Pi 4: 3 of 3 images') == 1
               and new['ROADMAP.md'].endswith('(#2).\n- i.MX8MP: next\n'), out + repr(new))

        # the current form (pi4-results2): anchors found once, --apply replaces, a second --apply changes nothing
        cur = {
            'tools/cts/RESULTS.md': 'head\n\n**Pi 4, whole tree** on `b1b5b845` (x;\n`tools/cts/pi4-gles3-tree.txt`, 114 rows),\n'
                                    '2026-11-23: 114 of 114 images run. Records:\n`a/`\n(S32c re-split).\n\n**next entry**\n',
            'tools/cts/STATUS.md': 'ES 3.0。Pi 4 は全ツリー（114 行）を b1b5b845（2026-11-23）で実行し、結果なし 1,979（止まった 9 画像。再実行が残る。'
                                   '失敗の一覧は docs/es3/pi4-gles3-fails.tsv）。i.MX8MP はまだボードで走らせていない。\n',
            'ROADMAP.md': '## stage 4\n- Raspberry Pi 4: the whole tree (114 rows, the 91 images re-split where dEQP\n'
                          '  aborted) at `b1b5b845` (2026-11-23): 42,810 cases\n  (#1261).\n- i.MX8MP: next\n',
        }
        write_docs(cur)
        rc, out = rep(td, s1, s2)
        expect('current-form anchors: each found once',
               rc == 0 and 'RESULTS.md Pi 4 ES 3.0 entry: tools/cts/RESULTS.md line 3' in out
               and 'STATUS.md Pi 4 sentence: tools/cts/STATUS.md line 1' in out
               and 'ROADMAP.md stage 4 Pi 4 bullet: ROADMAP.md line 2' in out, out)
        rc, out = rep(td, '--apply', docs, s1, s2)
        once = {p: open(os.path.join(docs, p), encoding='utf-8').read() for p in cur}
        expect('current-form --apply replaces exactly the three entries',
               rc == 0 and all('b1b5b845' not in t for t in once.values())
               and once['tools/cts/RESULTS.md'].endswith('\n\n**next entry**\n')
               and once['tools/cts/STATUS.md'].startswith('ES 3.0。Pi 4 は全 3 画像のうち 3 画像')
               and once['tools/cts/STATUS.md'].endswith('。i.MX8MP はまだボードで走らせていない。\n')
               and once['ROADMAP.md'].endswith('(#2).\n- i.MX8MP: next\n'), out + repr(once))
        rc, out = rep(td, '--apply', docs, s1, s2)
        twice = {p: open(os.path.join(docs, p), encoding='utf-8').read() for p in cur}
        expect('a second --apply changes nothing', rc == 0 and twice == once, out)

        doubled = dict(files)
        doubled['ROADMAP.md'] = files['ROADMAP.md'] + pi4_road + '\n'
        write_docs(doubled)
        rc, out = rep(td, '--apply', docs, s1, s2)
        same = all(open(os.path.join(docs, p), encoding='utf-8').read() == doubled[p] for p in files)
        expect('--apply: a doubled anchor is refused and nothing is written',
               rc == 1 and 'matches 2 times' in out and same, out)

    # mixed-commit tree: two commits, two rounds at the newer one (--mixed-commit)
    sha_b = 'b' * 40
    sha_c = 'c' * 40
    with tempfile.TemporaryDirectory() as td:
        with open(os.path.join(td, 'tree.txt'), 'w') as f:
            f.write('# image A1: a\ndEQP-GLES3.a.*\n# image B1: b\ndEQP-GLES3.b.*\n# image C1: c\ndEQP-GLES3.c.*\n'
                    '# image D1a: d1\ndEQP-GLES3.d.one,dEQP-GLES3.d.two\n# image D1b: d2\ndEQP-GLES3.d.three\n')
        with open(os.path.join(td, 'mustpass.txt'), 'w') as f:
            f.write('\n'.join('dEQP-GLES3.%s' % c for c in ('a.1', 'a.2', 'b.1', 'b.2', 'c.1', 'c.2', 'd.one', 'd.two', 'd.three')) + '\n')
        full_ok = 'deqp: done: complete=1 | deqp: summary: %d cases begun, %d with a result, 0 without\n'
        stopped = 'deqp: done: complete=0 | deqp: summary: %d cases begun, %d with a result, 0 without\n'

        def msession(name, commit, entries):
            """entries: {label: ((pass, fail, ns, other), complete)}"""
            d = os.path.join(td, name)
            os.makedirs(d)
            with open(os.path.join(d, 'README.md'), 'w') as f:
                f.write('# synthetic\n\ncommit: %s\n' % commit)
            for lab, (tot, comp) in entries.items():
                k = sum(tot)
                with open(os.path.join(d, lab + '.console.txt'), 'w') as f:
                    f.write('*** Booting Zephyr OS build x ***\ndeqp: case filter \'x\'\n' + (full_ok if comp else stopped) % (k, k))
                with open(os.path.join(d, lab + '.tally.txt'), 'w') as f:
                    f.write('%s.console.txt: %s' % (lab, (full_ok if comp else stopped) % (k, k)))
                    f.write('TOTAL %d %d %d %d\n' % tot)
            return d

        # b1b5-like old session: A1 B1 complete; C1 aborted after one case; D1 (parent of D1a, D1b) aborted
        old = msession('old-rows0-1', sha, {'A1': ((1, 1, 0, 0), True), 'B1': ((0, 1, 0, 1), True),
                                           'C1': ((1, 0, 0, 0), False), 'D1': ((0, 0, 0, 1), False)})
        r1 = msession('new-round1', sha_b, {'C1': ((1, 1, 0, 0), True), 'D1a': ((1, 1, 0, 0), True),
                                            'D1b': ((0, 0, 0, 1), False)})
        r2 = msession('new-round2', sha_b, {'D1b': ((0, 0, 1, 0), True)})
        mx = ['--mixed-commit', sha, '--mixed-commit', sha_b]
        rc, out = rep(td, *(mx + [old, r1, r2]))
        expect('mixed: two commits, two rounds, a later session supersedes aborted C1 and D1b: exit 0', rc == 0, out)
        expect('mixed: totals 9 mustpass, 3 pass / 4 fail / 1 NotSupported / 1 other / 0 without',
               'mustpass 9' in out and '3 Pass / 4 Fail / 1 NotSupported / 1 other / 0 without a result' in out
               and '5 of 5 images' in out and 'PARTIAL' not in out and 'none aborted' in out, out)
        expect('mixed: both commits and their labels named',
               sha in out and sha_b in out and '2 labels: A1 B1' in out and 'the other 3 labels' in out, out)
        expect('mixed: superseded records listed',
               'C1 (aaaaaaaa -> bbbbbbbb)' in out and 'D1b (bbbbbbbb)' in out and 'D1 (re-split)' in out, out)
        expect('mixed: STATUS draft in Japanese names both commits',
               'aaaaaaaa（2 ラベル: A1 B1） と bbbbbbbb（その他の 3 ラベル）' in out, out)
        expect('mixed: no absolute path in the output', td not in out and '/home/' not in out, out)
        rc, out = rep(td, *(mx + [old, r2, r1]))
        expect('mixed: the order of the arguments decides: round 1 last leaves D1b aborted, PARTIAL, exit 1',
               rc == 1 and 'PARTIAL' in out and 'aborted, no complete deqp summary (1): D1b' in out, out)
        rc, out = rep(td, old, r1, r2)
        expect('without --mixed-commit two commits stay PARTIAL', rc == 1 and 'name different commits' in out, out)
        rc, out = rep(td, *(mx + [old, r1]))
        expect('mixed: a label with an aborted last record only (D1b) is PARTIAL, not missing',
               rc == 1 and 'aborted, no complete deqp summary (1): D1b' in out and 'missing' not in out, out)
        rc, out = rep(td, *(mx + [old]))
        expect('mixed: a stated commit no session names, labels missing: PARTIAL',
               rc == 1 and 'no session directory names it' in out and 'missing (' in out, out)
        rc, out = rep(td, '--mixed-commit', sha, old, r1, r2)
        expect('mixed: a session at a commit that was not stated is a problem',
               rc == 1 and 'not one of the --mixed-commit commits' in out, out)
        rc, out = rep(td, *(mx + ['--commit', sha, old, r1, r2]))
        expect('mixed: --commit together with --mixed-commit is refused', rc == 1 and '--commit and --mixed-commit' in out, out)
        rc, out = rep(td, *(['--mixed-commit', sha, '--mixed-commit', sha_b[:8]] + [old, r1, r2]))
        expect('mixed: a short sha is refused', rc == 1 and 'not a full 40-digit sha' in out, out)

    # fold mode: a parent label that aborted plus two sub-labels that covered the rest, each case once
    with tempfile.TemporaryDirectory() as td:
        names = ['dEQP-GLES3.shaders.p.%d' % i for i in range(1, 7)] + ['dEQP-GLES3.texture.t.1', 'dEQP-GLES3.texture.t.2']
        with open(os.path.join(td, 'mustpass.txt'), 'w') as f:
            f.write('\n'.join(names) + '\n')

        def fsession(name, entries):
            d = os.path.join(td, name)
            os.makedirs(d)
            for lab, lines in entries.items():
                with open(os.path.join(d, lab + '.console.txt'), 'w') as f:
                    f.write(''.join('deqp: %s %s\n' % l for l in lines))
            return d
        P_ = lambda i: ('Pass', 'dEQP-GLES3.shaders.p.%d' % i)
        old = fsession('old', {'S1': [P_(1), P_(2), ('ResourceError', 'dEQP-GLES3.shaders.p.3')],
                               'T1': [('Pass', 'dEQP-GLES3.texture.t.1'), ('NotSupported', 'dEQP-GLES3.texture.t.2')]})
        new = fsession('new', {'S1a': [('Fail', 'dEQP-GLES3.shaders.p.3'), P_(4)],
                               'S1b': [P_(5), P_(6), ('QualityWarning', 'dEQP-GLES3.shaders.p.2')]})

        def frep(*dirs, mp='mustpass.txt'):
            p = subprocess.run([sys.executable, '-I', me, '--fold-sublabels', '--mustpass', os.path.join(td, mp)]
                               + list(dirs), capture_output=True, text=True)
            return p.returncode, p.stdout + p.stderr
        rc, out = frep(old, new)
        expect('fold: parent S1 aborted, S1a and S1b ran the rest: each case once, 8 of 8, exit 0',
               rc == 0 and 'check: sum 8 == mustpass 8 (not the 42,810 of gles3-mustpass.txt): OK' in out
               and '4 pass / 1 fail / 1 NotSupported / 2 other / 0 without a result, of 8' not in out
               and '4 pass / 1 fail / 1 NotSupported / 1 other / 1 without' not in out, out)
        expect('fold: the newest record decides (p.2 QualityWarning -> other, p.3 Fail replaces ResourceError), one duplicate each',
               '5 pass / 1 fail / 1 NotSupported / 1 other / 0 without a result, of 8' in out
               and 'duplicate dEQP-GLES3.shaders.p.2: old/S1 -> new/S1b' in out
               and 'duplicate dEQP-GLES3.shaders.p.3: old/S1 -> new/S1a' in out
               and '2 cases held by more than one record' in out, out)
        expect('fold: sub-labels listed under their parent label', 'new/S1a' in out and ' S1 ' in out, out)
        rc, out = frep(old)
        expect('fold: the parent alone leaves the unrun cases without a result, sum still 8',
               rc == 0 and '1 other / 3 without a result, of 8' in out and 'check: sum 8 == mustpass 8' in out, out)
        with open(os.path.join(td, 'tree.txt'), 'w') as f:
            f.write('# image S1: x\ndEQP-GLES3.shaders.*,dEQP-GLES3.texture.*\n')
        rc, out = frep(old, new, mp='tree.txt')
        expect('fold: a table file given as --mustpass is refused', rc == 2 and 'not a list of case names' in out, out)

    print('pi4-gles3-report self-test: %d of %d cases ok' % (len(cases) - len(fails), len(cases)))
    return 1 if fails else 0


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('--table', default=os.path.join(HERE, 'pi4-gles3-tree.txt'))
    ap.add_argument('--mustpass', default=os.path.join(HERE, 'gles3-mustpass.txt'))
    ap.add_argument('--date', default=datetime.date.today().isoformat(), help='date of the drafts (default: today)')
    ap.add_argument('--commit', help='full sha of the record (default: from the session READMEs)')
    ap.add_argument('--mixed-commit', action='append', default=[], metavar='SHA',
                    help='accept a tree recorded at several commits: give each full sha once; the sessions are in '
                         'argument order, a later one supersedes an earlier record of a label (see the module doc)')
    ap.add_argument('--root', default=ROOT, help='tree whose docs the anchors are read from')
    ap.add_argument('--apply', metavar='ROOT', help='rewrite the anchored texts in the tree ROOT (all or nothing)')
    ap.add_argument('--fold-sublabels', action='store_true',
                    help='count every mustpass case once over the console records of all the sessions, the newest '
                         'record holding it deciding (re-split sub-labels under their parent; see the module doc)')
    ap.add_argument('--self-test', action='store_true')
    ap.add_argument('dirs', nargs='*', help='session directories (tools/cts/log/*-pi4-gles3-*/)')
    args = ap.parse_args()
    if args.self_test:
        return self_test()
    if not args.dirs:
        ap.error('at least one session directory is required')
    if args.fold_sublabels:
        return fold_report(args, sys.stdout)
    return report(args, sys.stdout)


if __name__ == '__main__':
    sys.exit(main())
