#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Merge i.MX8MP dEQP-GLES3 tree records into a not-pass list and totals.

  imx8mp-gles3-merge.py [--table T] [--mustpass M] (--notpass | --totals | --check [--partial]) DIR...
  imx8mp-gles3-merge.py --selftest        (synthetic records under $TMPDIR)

Each DIR is a `tools/board.sh imx8mp tree` record (results.tsv: index, filter, begun, passed, failed, notsup,
other, noresult, failing names; rows.md; docs/es3/board-recipe-imx8mp.md sections 3-4) or a committed slice
under tools/cts/log/*-imx8mp-gles3-*/ (a results.tsv, or one *results.tsv, plus a README naming the
origin/main commit). The commit is the first 40-hex string of the README, else the hash after "main" or
"commit" in it, else the 8-hex tail of a directory named es3-<hash>. Two commits agree when one is a prefix
of the other (8 characters at least).

An Armadillo-X2 tree (`tools/board.sh x2 tree`, three-word records) writes '-' in begun (w3 is not stored) and in
noresult: '-' is unknown, not zero. Its begun is derived as passed+failed+notsup+other (+noresult when a number);
nothing is derived for w3. A row with '-' in passed..other, or in every field, is a no-record entry.
Every mode names the board when an input is an Armadillo-X2 slice (board.sh x2 verdict lines in its README, else
three-word rows, else a README line naming the Armadillo-X2; board_of): all X2, the line `measured on the
Armadillo-X2 (i.MX 8M Plus, GC7000UL)` (--notpass: as a `# ` comment after the first; --check: before the
`checked ...` line; --totals: last); mixed, `boards: <dir>: <board>; ...`. A Verdin-only merge prints no such line.

The table (tools/cts/imx8mp-gles3-tree.txt) and the mustpass list give each entry's cases, matched as
tools/cts/check-imx8mp-gles3-tree.py does (dEQP's filter: comma-separated patterns, '*' = any run, whole name).
An image holds the table of the commit it was built from. Without --table, when the inputs name one commit,
the table is that commit's (`git show <commit>:tools/cts/imx8mp-gles3-tree.txt` in this script's repository),
else, when git cannot give it (shallow clone, no git, unknown commit), the working tree's. One `table: ...`
line says which (--check: stdout; --notpass, --totals: stderr). --table wins and prints no such line.

What a slice's slice.txt says about other slices (tools/cts/log/README.md) holds in every mode:

  variant=<word>    the run is not the default build: the slice is left out of the campaign, before its commit is
                    looked at, with one `variant <word>: ignoring <dir>` line on stderr. When every input is a
                    variant nothing is left to judge: an error (exit 2).
  replaces=<dir>,.. for an entry both this slice and a slice it names have a row for, this slice gives the entry and
                    the named one's row is not read; the named slice keeps its other entries. Only a slice named
                    directly is replaced. Slices that replace each other in a circle are refused.

An entry recorded in parts: two or more inputs whose filters are not the table's are taken together as one entry when
the mustpass cases they select are disjoint and are together exactly the entry's. Counts, GPU recoveries and not-pass
lists are summed; each part keeps its own verdict line, reset rule and cases without a result, so a case one part began
outside the mustpass never hides one another part lacks. The entry is refused, and has no record, when a part is
missing or has no usable tally (the message names the filter patterns no input has), two parts share a case, a part
selects or names a case that is not its own, or one input alone has a filter that is not the table's. A part beside an
input with the whole entry is refused too, unless replaces= takes one of them out. --check prints one `info:` line per
entry made of parts and per slice that replaces another.

--notpass  `e<i>:<status> <case>` per mustpass case that is not Pass: NotSupported, QualityWarning,
           CompatibilityWarning, ResourceError, InternalError, Crash, Timeout or Fail, and `e<i>:NoResult
           <case>` for every case of an entry whose row has no usable record. results.tsv names only the
           failing cases (Fail), so the other statuses come from the per-case sources kept in the record's
           own directory: its cases.tsv (`<case><TAB><Status>`; not one in the slice format, which
           tools/cts/slices.py writes from this same record), then its consoles (`*console.txt` at the top,
           `<run>/console.txt` below; lines `deqp: <Status> <case>`, optionally behind an `HH:MM:SS ` or epoch
           time stamp, as driver/samples/zephyr/deqp/src/deqp_log.c prints them). The last line for a case
           wins; only mustpass cases of an entry whose record is in that directory count. A source status
           replaces a results.tsv Fail; a Fail no source names stays Fail. Each row also gets a
           `# e<i>: unresolved N ...` comment with the cases nothing places (mustpass - pass - named fails -
           cases a source names; non-mustpass cases a wildcard also begins can hide some).
--totals   per entry and overall: mustpass, begun, pass, fail, n.s., other, none (mustpass minus the
           others, at least 0), then the entries with no usable record. An entry whose slice cases.tsv covers
           it (Merge.slice_counts) takes its split from there, the per-case statuses --notpass lists, so both
           modes and imx8mp-gles3-report.py give one figure; otherwise from the record's tally.
--check    exit 1 when two inputs cover the same entry (no parts, no replaces=), the inputs name different commits
           (or none), a row does not fit the table (index, filter), or a case is listed twice. The other modes print the same
           problems on stderr and go on.
           A record, or a part of one, that has fewer mustpass cases with a result than it selects is a shortfall
           (Merge.part_begun): counted from the slice's cases.tsv where it lists the entry's cases (a NoResult line and,
           unless listed=notpass, an absent case have none), else from the tally's begun, which also counts the cases
           outside the mustpass that the filter began. Every mode warns `WARNING: eNN: begun N of M mustpass
           (shortfall)` on stderr; --check also fails one that no accepted-shortfall row (below) declares. Also exit 1 when an entry has no record ('no record: N of M entries
           (span)'; --partial allows it, for one slice alone), when a slice README has no verdict lines, or
           when an entry's `board.sh <board> e<NN> rc=.. verdict=.. resets=..` line is not verdict=done with
           resets absent or 0 (done_with_resets, done_lossy, done_stopped, died_after=..., ...).
           resets=unread is never 0: board.sh x2 prints it when no console covered the run (the X2's records
           carry no reset field, so its GC7000UL recoveries are counted from the console only); the entry
           fails --check ('resets unread') until a run with its console counts them.
           verdict=done_with_resets (rc=4) is accepted only for a GPU recovery that is read and listed: the
           count is a number read from the console, every case of the entry has a result (none = 0) and
           --causes (imx8mp-gles3-causes.tsv) has a row that maps the entry to a cause id (an id with a
           'hang', 'wdog1' or 'recover' word whose glob and one of the entry's globs match one another). The
           FAIL line names what is missing. --totals and --notpass print `# eNN: GPU recovered N times ...`
           for every such entry, so the figure stays honest.
           An entry whose record is complete but ended short of its mustpass for a named, deterministic cause
           (verdict=done_stopped, resets absent or 0, cases without a result) passes only when --causes declares
           it in an `accepted-shortfall<TAB>eNN<TAB><family><TAB><sha8><TAB><reason; issue>` row whose sha8 is
           the campaign commit (a row of another commit does not apply; an entry may have one row per commit,
           a second row of the same entry and commit is refused). --check prints `accepted shortfall: eNN
           (<family>): ...` for it and the OK line names it. A declared entry without a record, with a clean
           done (the row is stale) or with another verdict fails; so does a malformed declaration row.
           A row whose fields are all '-' (board.sh tally's row for an entry a TREE_ROWS slice did not run)
           claims nothing when another input has a real row; with none it is a no-record entry.
"""
import argparse, bisect, contextlib, fnmatch, io, os, re, shutil, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
TABLE_NAME = 'imx8mp-gles3-tree.txt'


def pattern_regexes(entry):
    return [re.compile('^' + '.*'.join(re.escape(x) for x in p.split('*')) + '$') for p in entry.split(',') if p]


def table_lines(lines):
    return [l.rstrip('\n') for l in lines if l.strip() and not l.lstrip().startswith('#')]


def load_table(path):
    return table_lines(open(path))


def commit_file(commit, name):
    """The text of the file `name` beside this script as `commit` has it, or None when git cannot give it."""
    env = {k: v for k, v in os.environ.items() if k not in ('GIT_DIR', 'GIT_WORK_TREE')}
    try:
        p = subprocess.run(['git', '-C', HERE, 'show', '%s:./%s' % (commit, name)], capture_output=True, env=env)
    except OSError:
        return None
    return p.stdout.decode('utf-8', 'replace') if p.returncode == 0 else None


def resolve_table(path, dirs):
    """(table entries, line that says which table, or None). `path` (--table) wins. Without it the table is
    that of the one commit the slices name; with none or several (--check refuses those) the working tree's."""
    if path:
        return load_table(path), None
    here = os.path.join(HERE, TABLE_NAME)
    named = [c for c in (find_commit(d) for d in dirs if os.path.isdir(d)) if c]
    if not named or not all(same_commit(named[0], c) for c in named):
        return load_table(here), None
    commit = max(named, key=len)
    text = commit_file(commit, TABLE_NAME)
    if text is None:
        table = load_table(here)
        return table, ('table: the working tree\'s tools/cts/%s, %d entries (commit %s of the slices is not '
                       'available here)' % (TABLE_NAME, len(table), commit[:8]))
    table = table_lines(text.splitlines())
    return table, 'table: tools/cts/%s of commit %s, %d entries (the commit the slices name)' % (
        TABLE_NAME, commit[:8], len(table))


def entry_cases(table, mustpass_path):
    """Per entry, its mustpass cases in mustpass order (a case matching several entries goes to each)."""
    return select_cases(table, [l.strip() for l in open(mustpass_path) if l.strip() and not l.startswith('#')])


def select_cases(filters, cases):
    """Per filter, the cases it selects, in the order of `cases`."""
    # A pattern is tried only on the cases that begin with its text before
    # the first '*', found by bisection in the sorted list (each pattern on
    # each case cost 10 s for the 133 entries and 42,810 cases).
    order = sorted(range(len(cases)), key=cases.__getitem__)
    keys = [cases[k] for k in order]
    per = []
    for e in filters:
        hits = set()
        for p, r in zip([p for p in e.split(',') if p], pattern_regexes(e)):
            lit = p.split('*')[0]
            j = bisect.bisect_left(keys, lit)
            while j < len(keys) and keys[j].startswith(lit):
                if r.match(keys[j]):
                    hits.add(order[j])
                j += 1
        per.append([cases[k] for k in sorted(hits)])
    return per


def slice_keys(d):
    """{key: value} of a slice directory's slice.txt, {} without one."""
    path = os.path.join(d, 'slice.txt')
    if not os.path.isfile(path):
        return {}
    lines = (l.strip() for l in open(path, encoding='utf-8', errors='replace'))
    return dict(l.split('=', 1) for l in lines if '=' in l and not l.startswith('#'))


def slice_name(d):
    return os.path.basename(os.path.abspath(d))


def find_commit(d):
    for name in sorted(os.listdir(d)):
        if name.lower().startswith('readme'):
            txt = open(os.path.join(d, name), errors='replace').read()
            m = re.search(r'\b[0-9a-f]{40}\b', txt)
            if m:
                return m.group(0)
            m = re.search(r'(?i)(?:main|commit)\W+`?([0-9a-f]{8,40})\b', txt)
            if m:
                return m.group(1).lower()
    m = re.search(r'-([0-9a-f]{8,40})$', os.path.basename(os.path.normpath(d)))
    return m.group(1) if m else None


X2_NAME = 'Armadillo-X2'
X2_LONG = 'Armadillo-X2 (i.MX 8M Plus, GC7000UL)'


def board_of(d):
    """'x2' or 'verdin': the board a slice was measured on. First from the records: a README's
    `board.sh <board> e<NN> rc=..` lines (x2 for the Armadillo-X2), else results.tsv rows with '-' in begun
    (a three-word record, which only `board.sh x2 tree` writes); then a README line containing
    'Armadillo-X2'. Anything else is the Verdin."""
    if not os.path.isdir(d):
        return 'verdin'
    boards, dash, rows, readmes = set(), 0, 0, []
    for name in sorted(os.listdir(d)):
        path = os.path.join(d, name)
        if name.lower().startswith('readme'):
            txt = open(path, errors='replace').read()
            readmes.append(txt)
            boards.update(m.group(1).lower() for m in re.finditer(
                r'\bboard\.sh\s+(\S+)\s+[A-Za-z_-]*\d+\s+rc=', txt))
        elif name == 'results.tsv':
            for l in open(path, errors='replace'):
                f = l.rstrip('\n').split('\t')
                if l.startswith('#') or len(f) < 8 or all(x == '-' for x in f[2:8]):
                    continue
                rows += 1
                dash += f[2] == '-'
    if any(b.startswith('x2') for b in boards):      # x2, x2-console, x2-display
        return 'x2'
    if any(re.search(r'measured on the\s+' + X2_NAME, t) for t in readmes):
        return 'x2'          # the README states it outright, whatever name the runner gave the board
    if rows and dash == rows:
        return 'x2'
    if boards:
        return 'verdin'
    if any(X2_NAME in t for t in readmes):
        return 'x2'
    return 'verdin'


def board_label(dirs, rec=None):
    """The line that names the board the inputs were measured on, or None when no input is an Armadillo-X2
    slice (a Verdin-only merge prints exactly what it printed before). Directories by their last component.
    With rec (Merge.rec), a mixed merge also names the entries each slice contributed."""
    boards = [(os.path.basename(os.path.normpath(d)), board_of(d)) for d in dirs]
    if not any(b == 'x2' for _, b in boards):
        return None
    if all(b == 'x2' for _, b in boards):
        return 'measured on the %s' % X2_LONG
    def ents(d):
        ids = [i for i, r in (rec or {}).items() if r.get('tally') is not None and any(p['dir'] == d for p in r['parts'])]
        return ' (entries %s)' % span(ids) if ids else ''
    return 'boards: %s' % '; '.join('%s: %s%s' % (n, X2_LONG if b == 'x2' else 'Verdin iMX8M Plus', ents(d))
                                    for (n, b), d in zip(boards, dirs))


def same_commit(a, b):
    n = min(len(a), len(b))
    return n >= 8 and a[:n] == b[:n]


def find_results(d):
    p = os.path.join(d, 'results.tsv')
    if os.path.isfile(p):
        return p
    found = sorted(f for f in os.listdir(d) if f.endswith('results.tsv'))
    return os.path.join(d, found[0]) if len(found) == 1 else None


def select_campaign(dirs, campaign=None):
    """(kept dirs, messages, error). Slices naming more than one commit (or any commit other than `campaign`)
    are cut to the commit `campaign` (a prefix of 8+ hex digits). Slices of other commits are left out, one
    message each. Slices naming no commit are kept (the check reports them). No `campaign`: no commit is left out,
    so slices of several commits are still refused as mixed (the acceptance script's c1 relies on that).
    A slice with variant= in its slice.txt is left out first, whatever its commit, one message each."""
    msgs, default = [], []
    for d in dirs:
        word = slice_keys(d).get('variant')
        if word:
            msgs.append('variant %s: ignoring %s (not the default build)' % (word, d))
        else:
            default.append(d)
    if dirs and not default:
        return dirs, msgs, 'every input is a variant, nothing is left of the campaign: %s' % '; '.join(msgs)
    dirs = default
    commit = {d: (find_commit(d) if os.path.isdir(d) else None) for d in dirs}
    reps = []
    for c in commit.values():
        if c and not any(same_commit(c, r) for r in reps):
            reps.append(c)
    if campaign is not None:
        campaign = campaign.lower()
        if len(campaign) < 8 or not re.fullmatch(r'[0-9a-f]+', campaign):
            return dirs, msgs, '--campaign needs 8 or more hex digits, got %s' % campaign
        if not any(same_commit(campaign, r) for r in reps):
            return dirs, msgs, '--campaign %s matches no input (commits: %s)' % (campaign, ', '.join(r[:8] for r in reps) or 'none')
        chosen = campaign
    else:
        return dirs, msgs, None
    kept = []
    for d in dirs:
        c = commit[d]
        if c and not same_commit(c, chosen):
            msgs.append('campaign %s: ignoring %s (commit %s)' % (chosen[:8], d, c[:8]))
        else:
            kept.append(d)
    return kept, msgs, None


def parse_int(s):
    return int(s) if re.fullmatch(r'\d+', s) else None


def collision_groups(field):
    """Failing names of a results.tsv cell. `a,b` is one CRC the pages could not tell apart (board.sh prints the
    candidates comma-joined). When the same k-name group is listed k times in the cell, every candidate failed
    once (one page per case): the group counts once. Fewer repeats leave it ambiguous and a longer run is a
    real duplicate; both are left as listed."""
    parts = [[n for n in part.split(',') if n] for part in field.split(';')]
    parts = [g for g in parts if g]
    groups = {}
    for g in parts:
        if len(g) > 1:
            groups[tuple(g)] = groups.get(tuple(g), 0) + 1
    out, kept = [], set()
    for g in parts:
        t = tuple(g)
        if len(g) > 1 and groups[t] == len(g):
            if t in kept:
                continue
            kept.add(t)
        out.append(g)
    return out


def collision_names(field):
    """The flat candidate list of collision_groups."""
    return [n for g in collision_groups(field) for n in g]


def failure_units(groups, must):
    """How many failures a cell's groups stand for in the mustpass set: a name counts once however often it is
    listed, and a CRC group of k candidates is one failure (not k)."""
    singles, multi = set(), 0
    for g in groups:
        c = [n for n in g if n in must]
        if len(g) == 1 and c:
            singles.add(c[0])
        elif len(g) > 1 and c:
            multi += 1
    return len(singles) + multi


def read_corrections(path):
    """{(entry, token as recorded): corrected token} of the crc-resolved.tsv next to results.tsv, if any: the
    CRC names re-resolved against the entry's full filter (board.sh resolved them against its mustpass cases
    only). Columns: entry, token, corrected token (comma-joined candidates of one CRC)."""
    fix = {}
    p = os.path.join(os.path.dirname(path), 'crc-resolved.tsv')
    if os.path.isfile(p):
        for l in open(p):
            f = l.rstrip('\n').split('\t')
            if len(f) == 3 and not l.startswith('#') and parse_int(f[0]) is not None:
                fix[(int(f[0]), f[1])] = f[2]
    return fix


def read_rows(path, problems=None):
    """[(index, filter, [begun, passed, failed, notsup, other, noresult] or None, [names])]"""
    rows = []
    fix = read_corrections(path)
    used = set()
    for l in open(path):
        l = l.rstrip('\n')
        if not l.strip() or l.startswith('#'):
            continue
        f = l.split('\t')
        f += ['-'] * (9 - len(f))
        idx = parse_int(f[0])
        if idx is None:
            continue
        nums = [parse_int(x) for x in f[2:8]]
        # An Armadillo-X2 row (three-word record) has '-' in begun: unknown, never zero. Its begun is then
        # derived from the cells that are numbers; a '-' in passed..other leaves the row without a usable tally.
        # Only the begun cell is derived: the record's missing w3 word is never reconstructed or printed.
        tally = None if any(n is None for n in nums[1:5]) else [n or 0 for n in nums]
        if tally is not None and nums[0] is None:
            tally[0] = sum(tally[1:6])
        cell = f[8]
        if fix and cell not in ("-", ""):
            toks = cell.split(';')
            for k, t in enumerate(toks):
                if (idx, t) in fix:
                    used.add((idx, t))
                    toks[k] = fix[(idx, t)]
            cell = ';'.join(toks)
        groups = [] if cell in ("-", "") else collision_groups(cell)
        names = [n for g in groups for n in g]
        rows.append((idx, f[1], tally, names, f[2:8], groups))
    if problems is not None:
        for k in sorted(set(fix) - used):
            problems.append('%s: crc-resolved.tsv line for entry %d names no token "%s" of results.tsv' % (
                os.path.dirname(path), k[0], k[1]))
    return rows


class Merge:
    def __init__(self, table, per, dirs, causes=(), declared=None):
        self.table, self.per = table, per
        self.declared_all = dict(declared or {})   # (entry, sha8) -> (family, sha8, reason) of accepted-shortfall rows
        self.declared = {}     # the declarations of the campaign commit (set once the commits are read)
        self.accepted = {}     # entry -> (family, verdict, rc, reason) of an accepted shortfall
        self.causes = list(causes)   # (cause id, glob) of the event ids of the cause map
        self.recoveries = {}   # entry -> (resets, cause ids, rc) of a done_with_resets entry with a counted reset
        self.problems = []
        self.commits = []      # (dir, commit)
        self.rec = {}          # entry -> dict
        self.info = []         # per-row comments
        self.statuses = {}     # dir -> read_statuses(dir)
        self.slice_status = {} # dir -> read_slice_cases(dir)
        self.claims = {}       # entry -> [(dir, filter, tally, names, groups)] of the rows that ran, in input order
        self.replaced = {}     # (replacing dir, replaced dir) -> [entries]
        self.dash = {}         # entry -> dir of an all-'-' row (board.sh tally's row for an entry not run)
        self.verdicts = {}     # dir -> {entry: (verdict, resets, rc)} from its README / INDEX verdict lines
        for d in dirs:
            self.add(d)
        for i in sorted(self.claims):
            self.settle(i, self.claims[i])
        known = [c for _, c in self.commits if c]
        for d, c in self.commits:
            if not c:
                self.problems.append('%s names no commit' % d)
        for d, c in self.commits:
            if c and known and not same_commit(known[0], c):
                self.problems.append('different commits: %s (%s) and %s (%s)' % (self.commits[0][0], known[0], d, c))
        for i, d in sorted(self.dash.items()):
            if i not in self.rec:      # no input has a real row: a no-record entry
                self.rec[i] = self.entry([self.part(i, self.per[i], (d, self.table[i], None, [], []))])
        if known:
            self.declared = shortfalls_of(self.declared_all, known[0])
        self.check_verdicts()
        self.listed = {}
        for i in sorted(self.rec):
            r = self.rec[i]
            seen = set()
            for n in r['names']:
                if n in seen or n in self.listed:
                    self.problems.append('case listed twice: %s (e%d%s)' % (
                        n, i, '' if n in seen else ', also e%d' % self.listed[n]))
                seen.add(n)
                self.listed.setdefault(n, i)

    def add(self, d):
        if not os.path.isdir(d):
            self.problems.append('%s: not a directory' % d)
            return
        self.commits.append((d, find_commit(d)))
        path = find_results(d)
        if not path:
            self.problems.append('%s: no results.tsv' % d)
            return
        for idx, filt, tally, names, raw, groups in read_rows(path, self.problems):
            if not 0 <= idx < len(self.table):
                self.problems.append('%s: entry %d is not in the table (%d entries)' % (d, idx, len(self.table)))
                continue
            if tally is None and not names and not any(x != '-' for x in raw):
                # a row the slice did not run claims nothing, so its filter is not compared: a slice from
                # before an entry was re-split stays readable for its other rows
                self.dash.setdefault(idx, d)
                continue
            self.claims.setdefault(idx, []).append((d, filt, tally, names, groups))

    def settle(self, i, claims):
        """Give entry i its record from the inputs that have a row for it, or a problem that says why not."""
        after = {}             # dir -> the dirs among the claims its slice.txt replaces
        for d in {c[0] for c in claims}:
            named = {x.strip() for x in slice_keys(d).get('replaces', '').split(',')}
            after[d] = {c[0] for c in claims if slice_name(c[0]) in named}
        for d in after:
            seen, todo = set(), list(after[d])
            while todo:
                x = todo.pop()
                if x not in seen:
                    seen.add(x)
                    todo.extend(after[x])
            if d in seen:
                self.problems.append('entry %d: replaces= forms a cycle among %s' % (i, ' and '.join(
                    sorted(seen))))
                return
        for d in after:
            for x in after[d]:
                self.replaced.setdefault((d, x), []).append(i)
        gone = set().union(*after.values())
        claims = [c for c in claims if c[0] not in gone]
        whole = [c for c in claims if c[1] == self.table[i]]
        if not whole:
            self.settle_parts(i, claims)
            return
        first = whole[0]
        for c in claims:
            if c is first:
                continue
            if c[1] == self.table[i]:
                self.problems.append('entry %d is in both %s and %s' % (i, first[0], c[0]))
            else:
                self.problems.append('%s: entry %d filter differs from the table, and %s has the whole entry'
                                     % (c[0], i, first[0]))
        self.rec[i] = self.entry([self.part(i, self.per[i], first)])

    def settle_parts(self, i, claims):
        """Entry i from inputs none of which has the table's filter: they must be its complete, disjoint parts."""
        differs = '%s: entry %d filter differs from the table: '
        before = len(self.problems)
        every = list(dict.fromkeys(c for cases in self.per for c in cases))
        must = set(self.per[i])
        patterns = [p for p in self.table[i].split(',') if p]
        selected = select_cases([c[1] for c in claims], every)
        for (d, filt, tally, names, groups), sel in zip(claims, selected):
            foreign = [c for c in sel if c not in must]
            if foreign:
                self.problems.append((differs + 'it selects %d case(s) of other entries (first: %s)')
                                     % (d, i, len(foreign), foreign[0]))
            own = [p for p in filt.split(',') if p]
            idle = [p for p, hit in zip(own, select_cases(own, every)) if not hit and p not in patterns]
            if idle or not sel:
                self.problems.append((differs + 'no case of the entry matches %s') % (d, i, ', '.join(idle) or filt))
            if tally is None:
                self.problems.append((differs + 'this part has no usable record') % (d, i))
            for g in groups:
                if len(g) == 1 and g[0] in must and g[0] not in sel:
                    self.problems.append((differs + 'its record names %s, which its own filter does not select')
                                         % (d, i, g[0]))
        for k, a in enumerate(claims):
            for j in range(k + 1, len(claims)):
                both = set(selected[j])
                both = [c for c in selected[k] if c in both]
                if both:
                    self.problems.append('entry %d is in both %s and %s: the parts overlap in %d case(s) (first: %s)'
                                         % (i, a[0], claims[j][0], len(both), both[0]))
        dirs = ' and '.join(c[0] for c in claims)
        got = set().union(*selected)
        lost = [c for c in self.per[i] if c not in got]
        if lost:
            pats = [p for p, hit in zip(patterns, select_cases(patterns, lost)) if hit]
            self.problems.append((differs + 'missing part: no input has %d of the entry\'s %d mustpass cases: %s%s '
                                  '(first: %s)') % (dirs, i, len(lost), len(self.per[i]), ', '.join(pats[:3]),
                                                    ' and %d more patterns' % (len(pats) - 3) if len(pats) > 3 else '',
                                                    lost[0]))
        elif len(claims) == 1:
            self.problems.append((differs + 'one input alone must have the table\'s filter') % (dirs, i))
        if len(self.problems) == before:
            self.rec[i] = self.entry([self.part(i, sel, c) for c, sel in zip(claims, selected)])

    @staticmethod
    def part(i, cases, claim):
        """The record of one input for entry i, over `cases`, the mustpass cases its filter selects."""
        d, _, tally, names, groups = claim
        must = set(cases)
        outside, crc = 0, 0
        for g in groups:     # a CRC group with a mustpass candidate is placed; one without is outside
            if any(n in must for n in g):
                continue
            if g[0].startswith('crc:') or g[0].startswith('PAGE'):
                crc += 1
            else:
                outside += 1
        return dict(entry=i, dir=d, cases=cases, tally=tally, names=[n for n in names if n in must], outside=outside,
                    crc=crc, outnames=[n for n in names if n not in must and not n.startswith(('crc:', 'PAGE'))],
                    units=failure_units(groups, must))

    @staticmethod
    def entry(parts):
        """The record of an entry: the sums over its parts (one, or several in disjoint filters). `dir` is the first
        part's; what depends on the directory (verdicts, per-case sources) goes through `parts`."""
        def total(key):
            return [x for p in parts for x in p[key]]
        tallies = [p['tally'] for p in parts]
        return dict(parts=parts, dir=parts[0]['dir'], names=total('names'), outnames=total('outnames'),
                    tally=None if None in tallies else [sum(x) for x in zip(*tallies)],
                    outside=sum(p['outside'] for p in parts), crc=sum(p['crc'] for p in parts),
                    units=sum(p['units'] for p in parts))

    def read_verdicts(self, d):
        """{entry: (verdict, resets, rc)} from the `board.sh <board> e<NN> rc=.. verdict=.. resets=..` lines."""
        out = {}
        for name in sorted(os.listdir(d)):
            if not (name.lower().startswith('readme') or name.upper().startswith('INDEX')):
                continue
            for l in open(os.path.join(d, name), errors='replace'):
                m = re.search(r'\bboard\.sh\s+\S+\s+[A-Za-z_-]*(\d+)\s+rc=(\S+)\s+verdict=(\S+)', l)
                if not m:
                    continue
                r = re.search(r'\bresets=(\S+)', l)
                out[int(m.group(1))] = (m.group(3), r.group(1) if r else 'absent', m.group(2))
        return out

    def check_verdicts(self):
        for i in sorted(self.rec):
            if self.rec[i]['tally'] is None:
                continue
            clean = [self.check_verdict(i, p) for p in self.rec[i]['parts']]
            if i in self.declared and all(clean):
                self.problems.append('e%d: accepted shortfall declared (%s) but the record is a clean done: the '
                                     'accepted-shortfall row of the cause map is stale (%s)' % (
                                         i, self.declared[i][0], ' and '.join(p['dir'] for p in self.rec[i]['parts'])))

    def check_verdict(self, i, part):
        """Judge the verdict line of one part of entry i; True for a clean done."""
        d = part['dir']
        if d not in self.verdicts:
            self.verdicts[d] = self.read_verdicts(d)
            if not self.verdicts[d]:
                self.problems.append('%s: no verdict lines (board.sh imx8mp e<NN> rc=.. verdict=.. resets=..) '
                                     'in its README' % d)
        v = self.verdicts[d]
        if not v:
            return False
        if i not in v:
            self.problems.append('e%d: no verdict line in %s' % (i, d))
            return False
        verdict, resets, rc = v[i]
        if resets == 'unread':
            # board.sh x2 without a console that covered the run: the recoveries were not read,
            # so the entry's 0-reset status is not measured (never taken as 0)
            self.problems.append('e%d: verdict=%s resets=unread rc=%s: resets unread (no console read), '
                                 'not a measured 0 (%s)' % (i, verdict, rc, d))
            return False
        if verdict == 'done_with_resets':
            self.check_recovery(i, part, verdict, resets, rc)
            return False
        if verdict == 'done' and resets in ('absent', '0') and rc == '0':
            return True
        if i in self.declared:
            self.check_shortfall(i, part, verdict, resets, rc)
        else:
            self.problems.append('e%d: verdict=%s resets=%s rc=%s is not a clean done (%s)' % (i, verdict, resets, rc, d))
        return False

    def check_shortfall(self, i, part, verdict, resets, rc):
        """A declared entry passes only as a complete record that stopped short: verdict=done_stopped, resets
        absent or 0, and cases of its mustpass without a result."""
        family, _, reason = self.declared[i]
        missing = []
        if verdict != SHORTFALL_VERDICT:
            missing.append('verdict is not %s' % SHORTFALL_VERDICT)
        if resets not in ('absent', '0'):
            missing.append('resets is not 0')
        if self.part_counts(part)[6] == 0 and self.part_begun(part) >= len(part['cases']):
            missing.append('no case of the mustpass is without a result')
        if missing:
            self.problems.append('e%d: verdict=%s resets=%s rc=%s is not a clean done and not the accepted shortfall '
                                 'declared (%s): %s (%s)' % (i, verdict, resets, rc, family, '; '.join(missing), part['dir']))
            return
        self.accepted[i] = (family, verdict, rc, reason)

    def check_shortfalls(self):
        """--check: a shortfall that the campaign commit's accepted-shortfall rows do not declare is a problem."""
        for i, b, n, d in self.begun_short():
            if i not in self.declared:
                self.problems.append('e%d: begun %d of %d mustpass%s: a shortfall that no %s row declares' % (
                    i, b, n, ' in the part %s' % d if d else '', SHORTFALL_ID))

    def check_declared(self):
        """--check without --partial: every declaration of the campaign commit names an entry with a record."""
        for i in sorted(self.declared):
            if self.counts(i) is None:
                self.problems.append('e%d: accepted shortfall declared (%s) but no input has a record for it'
                                     % (i, self.declared[i][0]))

    def shortfall_notes(self, out, prefix='# '):
        for i in sorted(self.accepted):
            family, verdict, rc, reason = self.accepted[i]
            out.write('%saccepted shortfall: e%d (%s): verdict=%s rc=%s, declared in the cause map: %s\n'
                      % (prefix, i, family, verdict, rc, reason))

    def entry_causes(self, i):
        """The event cause ids of the map (a hang, wdog1 or recover word in the id) that fit entry i."""
        out = []
        for cid, glob in self.causes:
            if not set(cid.split('-')) & EVENT_WORDS or cid in out:
                continue
            if any(fnmatch.fnmatchcase(glob, g) or fnmatch.fnmatchcase(g, glob) for g in self.table[i].split(',') if g):
                out.append(cid)
        return out

    def check_recovery(self, i, part, verdict, resets, rc):
        """A done_with_resets entry passes only with a read count, rc=4, every case with a result and a listed cause."""
        missing = []
        n = int(resets) if resets.isdigit() else None
        if n is None:
            missing.append('the reset count is not a number read from the console')
        if rc != DONE_WITH_RESETS_RC:
            missing.append('rc is not %s' % DONE_WITH_RESETS_RC)
        none = self.part_counts(part)[6]
        if none != 0:
            missing.append('not every case has a result (none=%s)' % none)
        ids = self.entry_causes(i)
        if not ids:
            missing.append('no row of the cause map names a cause id for e%d' % i)
        if n is not None:
            self.recoveries[i] = (n + self.recoveries.get(i, (0,))[0], ids, rc)     # summed over the parts
        if missing:
            self.problems.append('e%d: verdict=%s resets=%s rc=%s is not a clean done and not an accepted recovery: %s (%s)'
                                 % (i, verdict, resets, rc, '; '.join(missing), part['dir']))

    def recovery_notes(self, out):
        for i in sorted(self.recoveries):
            n, ids, rc = self.recoveries[i]
            out.write('# e%d: GPU recovered %d times during the run (verdict done_with_resets rc=%s), cause %s\n'
                      % (i, n, rc, ', '.join(ids) if ids else 'not listed'))

    def counts(self, i):
        """(mustpass, begun, pass, fail, ns, other, none) of an entry, or None without a record."""
        r = self.rec.get(i)
        if r is None or r['tally'] is None:
            return None
        return self.add_up(self.part_counts(p) for p in r['parts'])

    @staticmethod
    def add_up(rows):
        return tuple(sum(x) for x in zip(*rows))

    @staticmethod
    def part_counts(part):
        """counts() of one part, which has a usable tally."""
        m = len(part['cases'])
        b, p, f, s, o, _ = part['tally']
        return m, b, p, f, s, o, max(0, m - p - f - s - o)

    def mustpass_counts(self, i):
        """counts() with the cases the mustpass lacks taken out, for --totals only (--notpass keeps counts()).
        An entry that began more cases than its mustpass has (a filter-only case such as uniform_api.random.23)
        is complete; a named extra counts as one of the fails, the others as passes (the record says no more)."""
        c = self.counts(i)
        sc = self.slice_counts(i, c)
        if sc is not None:
            return sc
        if c is None:
            return c
        return self.add_up(self.part_mustpass_counts(p) for p in self.rec[i]['parts'])

    def part_mustpass_counts(self, part):
        m, b, p, f, s, o, none = self.part_counts(part)
        if b <= m:
            return m, b, p, f, s, o, none
        extra = b - m
        xf = min(extra, f, len(part['outnames']))
        f -= xf
        p = max(0, p - (extra - xf))
        return m, b, p, f, s, o, max(0, m - p - f - s - o)

    def slice_counts(self, i, c):
        """counts() of entry i taken from the cases.tsv of the entry's slice (tools/cts/slices.py cases wrote it
        from the same record), or None when the slice has no cases.tsv in that format or the cases.tsv does not
        cover the entry. It covers the entry when the entry was read from a console (an eNN.console.txt beside
        it), or when the cases.tsv lists every case (`listed=all`) and has a line for each mustpass case of the
        entry (a slice that keeps only cases.tsv, as the 5b091df8 X2 slices do). Only the entry's mustpass cases
        count, so a row whose filter began cases outside the mustpass (its tally counts them) needs no guess
        about which of them failed; this is the split --notpass lists case by case, so both give one figure.
        A slice with `listed=notpass` names only the cases that are not Pass: the
        cases it began and does not name passed. Fail is Fail; NotSupported is n.s.; NoResult is none (the
        case has no result); every other status is other. An entry in parts needs all of them covered."""
        if c is None:
            return None
        rows = [self.part_slice_counts(p) for p in self.rec[i]['parts']]
        return None if None in rows else self.add_up(rows)

    def part_slice_counts(self, part):
        i, d, cases = part['entry'], part['dir'], part['cases']
        got = self.slice_cases(d)
        if got is None:
            return None
        listed, st = got
        if not os.path.isfile(os.path.join(d, 'e%d.console.txt' % i)):
            if listed != 'all' or not cases or any(case not in st for case in cases):
                return None
        m, b = self.part_counts(part)[:2]
        cnt = {'Pass': 0, 'Fail': 0, 'NotSupported': 0, 'other': 0}
        for case in cases:
            s = st.get(case)
            if s is not None and s != 'NoResult':
                cnt[s if s in cnt else 'other'] += 1
        f, s, o = cnt['Fail'], cnt['NotSupported'], cnt['other']
        if listed == 'notpass':
            p = max(0, min(b, m) - f - s - o)
        else:
            p = cnt['Pass']
        return m, b, p, f, s, o, max(0, m - p - f - s - o)

    def slice_cases(self, d):
        """read_slice_cases(d), read once."""
        if d not in self.slice_status:
            self.slice_status[d] = read_slice_cases(d)
        return self.slice_status[d]

    def part_begun(self, part):
        """How many mustpass cases of a part (with a usable tally) began. A slice cases.tsv that lists every case
        (listed=all) and has any of the part's says which have a result; a case outside the mustpass never stands
        in for one of them. Otherwise only the tally's begun is known, which counts those too; a listed=notpass
        cases.tsv leaves the passed cases out, so its NoResult lines only lower that figure."""
        cases, b = part['cases'], part['tally'][0]
        got = self.slice_cases(part['dir'])
        if got is None:
            return b
        listed, st = got
        if listed == 'notpass':
            return min(b, len(cases) - sum(st.get(c) == 'NoResult' for c in cases))
        if not any(c in st for c in cases):
            return b
        return sum(st.get(c, 'NoResult') != 'NoResult' for c in cases)

    def extras(self):
        """[(entry, extra count, names)] of entries that began more cases than their mustpass has."""
        out = []
        for i in sorted(self.rec):
            if self.counts(i) is not None:
                n = sum(max(0, p['tally'][0] - len(p['cases'])) for p in self.rec[i]['parts'])
                if n:
                    out.append((i, n, self.rec[i]['outnames']))
        return out

    def begun_short(self):
        """[(entry, begun, mustpass, dir of the part or None)] of the records that began (part_begun) fewer cases
        than they have, each part of an entry on its own."""
        short = [(i, self.part_begun(p), len(p['cases']), p['dir'] if len(r['parts']) > 1 else None)
                 for i, r in sorted(self.rec.items()) if r['tally'] is not None for p in r['parts']]
        return [x for x in short if x[1] < x[2]]

    def input_notes(self):
        """The lines that say which slices replace others and which entries are made of parts."""
        out = ['%s replaces %s for entries %s' % (a, b, span(ids)) for (a, b), ids in sorted(self.replaced.items())]
        for i, r in sorted(self.rec.items()):
            if len(r['parts']) > 1:
                out.append('e%d is recorded in %d parts, together its %d mustpass cases: %s' % (
                    i, len(r['parts']), len(self.per[i]),
                    ' + '.join('%s (%d)' % (p['dir'], len(p['cases'])) for p in r['parts'])))
        return out


EVENT_WORDS = {'hang', 'wdog1', 'recover'}   # words of a cause id that mark an event (a GPU recovery, a reset)
DONE_WITH_RESETS_RC = '4'                    # board.sh's rc for verdict=done_with_resets
SHORTFALL_VERDICT = 'done_stopped'           # board.sh's verdict for a dEQP session that stopped before the end
SHORTFALL_ID = 'accepted-shortfall'          # cause-map id of a declared shortfall row


def load_shortfalls(path, problems):
    """{(entry, sha8): (family, sha8, reason)} of the accepted-shortfall rows of an imx8mp-gles3-causes.tsv
    ('accepted-shortfall<TAB>eNN<TAB>family<TAB>sha8<TAB>reason'); a malformed row is a problem, as is a second
    row of one entry and commit (sha8s of which one is a prefix of the other)."""
    out = {}
    if not (path and os.path.isfile(path)):
        return out
    for n, l in enumerate(open(path, encoding='utf-8', errors='replace'), 1):
        f = l.rstrip('\n').split('\t')
        if l.startswith('#') or f[0] != SHORTFALL_ID:
            continue
        m = re.fullmatch(r'e(\d+)', f[1]) if len(f) > 1 else None
        if len(f) != 5 or not m or not f[2] or not re.fullmatch(r'[0-9a-f]{8,40}', f[3]) or not f[4].strip():
            problems.append('%s:%d: an %s row is %s<TAB>eNN<TAB>family<TAB>sha8<TAB>reason' % (
                path, n, SHORTFALL_ID, SHORTFALL_ID))
            continue
        i = int(m.group(1))
        if any(j == i and same_commit(f[3], sha) for j, sha in out):
            problems.append('%s:%d: e%d is declared twice for commit %s' % (path, n, i, f[3]))
            continue
        out[i, f[3]] = (f[2], f[3], f[4].strip())
    return out


def shortfalls_of(rows, commit):
    """{entry: (family, sha8, reason)} of load_shortfalls rows that are of `commit`."""
    return {i: v for (i, sha), v in rows.items() if same_commit(sha, commit)}


def load_causes(path):
    """[(cause id, glob)] of an imx8mp-gles3-causes.tsv ('id<TAB>glob<TAB>title'); [] when the file is absent."""
    out = []
    if path and os.path.isfile(path):
        for l in open(path, encoding='utf-8', errors='replace'):
            f = l.rstrip('\n').split('\t')
            if len(f) >= 2 and f[0] and f[1] and not l.startswith('#'):
                out.append((f[0], f[1]))
    return out


STATUSES = ('Pass', 'Fail', 'NotSupported', 'QualityWarning', 'CompatibilityWarning', 'ResourceError',
            'InternalError', 'Crash', 'Timeout', 'NoResult')
CONSOLE_LINE = re.compile(r'^(?:(?:\d{2}:\d{2}:\d{2}|\d+(?:\.\d+)?)\s+)?deqp: (\w+) (dEQP-\S+)\s*$')


def read_statuses(d):
    """{case: Status} of a slice directory: cases.tsv, then its consoles (the last line for a case wins).
    A cases.tsv in the slice format (its header `case<TAB>status<TAB>value<TAB>detail`) is the fallback: a
    slice whose consoles are not in the tree (the 5b091df8 X2 slices keep only cases.tsv, meta and the tally)
    has its per-case statuses nowhere else. The map is by case name, so a console line for the same case
    (read after it) wins and nothing is counted twice."""
    out = {}
    tsv = os.path.join(d, 'cases.tsv')
    lines = open(tsv, errors='replace').read().splitlines() if os.path.isfile(tsv) else []
    if 'case\tstatus\tvalue\tdetail' not in lines:
        for l in lines:
            f = l.rstrip('\n').split('\t')
            if len(f) >= 2 and f[1] in STATUSES and f[0].startswith('dEQP-'):
                out[f[0]] = f[1]
    else:
        got = read_slice_cases(d)
        if got is not None:
            out.update(got[1])
    files = [os.path.join(d, n) for n in sorted(os.listdir(d)) if n.endswith('console.txt')]
    for n in sorted(os.listdir(d)):
        c = os.path.join(d, n, 'console.txt')
        if os.path.isdir(os.path.join(d, n)) and os.path.isfile(c):
            files.append(c)
    for path in files:
        for l in open(path, errors='replace'):
            m = CONSOLE_LINE.match(l.rstrip('\r\n'))
            if m and m.group(1) in STATUSES:
                out[m.group(2)] = m.group(1)
    return out


def read_slice_cases(d):
    """(listed, {case: Status}) of a slice directory's cases.tsv in the slice format (its header
    `case<TAB>status<TAB>value<TAB>detail`), listed being `all` or `notpass` as slice.txt says; None without one."""
    tsv = os.path.join(d, 'cases.tsv')
    if not os.path.isfile(tsv):
        return None
    lines = open(tsv, errors='replace').read().splitlines()
    if 'case\tstatus\tvalue\tdetail' not in lines:
        return None
    listed = 'all'
    sl = os.path.join(d, 'slice.txt')
    if os.path.isfile(sl):
        for l in open(sl, errors='replace'):
            if l.strip() == 'listed=notpass':
                listed = 'notpass'
    out = {}
    for l in lines:
        f = l.split('\t')
        if len(f) >= 2 and f[1] in STATUSES and f[0].startswith('dEQP-'):
            out[f[0]] = f[1]
    return listed, out


def sourced(m, i):
    """{case: Status} the record's own directory names for the mustpass cases of entry i."""
    r = m.rec.get(i)
    if r is None or r['tally'] is None:
        return {}
    return {c: s for p in r['parts'] for c, s in part_sourced(m, p).items()}


def part_sourced(m, part):
    d = part['dir']
    if d not in m.statuses:
        m.statuses[d] = read_statuses(d)
    must = set(part['cases'])
    return {c: s for c, s in m.statuses[d].items() if c in must}


def unresolved_cases(m, part):
    """How many cases of a part nothing places: neither passed, nor a named fail, nor a case a source names."""
    named = set(part['names'])
    extra = len(named) - part['units']
    named |= {n for n, st in part_sourced(m, part).items() if st != 'Pass'}
    return max(0, len(part['cases']) - part['tally'][1] - (len(named) - extra))


def span(ids):
    ids, out, k = sorted(ids), [], 0
    while k < len(ids):
        j = k
        while j + 1 < len(ids) and ids[j + 1] == ids[j] + 1:
            j += 1
        out.append(str(ids[k]) if j == k else '%d-%d' % (ids[k], ids[j]))
        k = j + 1
    return ','.join(out) or 'none'


def do_notpass(m, out, skip_noresult=False):
    commits = sorted({c for _, c in m.commits if c})
    out.write('# i.MX8MP dEQP-GLES3 at %s: every case that is not Pass, per entry of tools/cts/imx8mp-gles3-tree.txt\n'
              % (' and '.join(commits) or 'an unnamed commit'))
    label = board_label([d for d, _ in m.commits], m.rec)
    if label:
        out.write('# %s\n' % label)
    out.write('# rows: e<i>:<status> <case>, in entry then mustpass order (NoResult = the entry has no usable record; '
              'a record names only the failing cases, so n.s./other/none cases show in the unresolved counts)\n')
    run = [i for i in sorted(m.rec) if m.counts(i) is not None]
    out.write('# entries run (%d of %d): %s\n' % (len(run), len(m.table), span(run)))
    norec = [i for i in range(len(m.table)) if m.counts(i) is None]
    if norec:
        out.write('# entries without a record (%d): %s%s\n' % (len(norec), span(norec),
                  '; their NoResult rows are left out (--skip-noresult)' if skip_noresult else ''))
    for i in sorted(m.rec):
        r = m.rec[i]
        c = m.counts(i)
        if c is None:
            out.write('# e%d: no usable record, %d mustpass cases without a result\n' % (i, len(m.per[i])))
            if not skip_noresult:
                for case in m.per[i]:
                    out.write('e%d:NoResult %s\n' % (i, case))
            continue
        mp, b, p, f, s, o, _ = c
        src = sourced(m, i)
        fails = set(r['names'])
        shown = {n: 'Fail' for n in fails if n not in src}
        shown.update((n, st) for n, st in src.items() if st != 'Pass')
        # Each name once, and an ambiguous CRC group (a,b: one failure, k candidates) is one failure, not k.
        extra = len(fails) - r['units']
        nfail = len(fails) - extra
        unresolved = sum(unresolved_cases(m, part) for part in r['parts'])
        short = any(part['tally'][0] < len(part['cases']) for part in r['parts'])
        if unresolved or r['crc'] or r['outside'] or f != nfail or extra or short:
            out.write('# e%d: unresolved %d (mustpass %d, begun %d, pass %d, fail %d of which %d named, n.s. %d, other %d%s%s%s%s)\n'
                      % (i, unresolved, mp, b, p, f, nfail, s, o,
                         ', %d of the names are not counted Fail: the record also names n.s./other cases '
                         '(shown as Fail unless a console says otherwise)' % (nfail - f)
                         if f < nfail <= f + s + o else
                         ', %d names more than fails, not explained by n.s./other' % (nfail - f) if nfail > f else '',
                         ', %d more candidate names of ambiguous crc groups listed as Fail, each group counted once' % extra
                         if extra else '',
                         ', %d names unresolved crc' % r['crc'] if r['crc'] else '',
                         ', %d names outside the mustpass' % r['outside'] if r['outside'] else ''))
        if r.get('outnames'):
            out.write('# e%d: cases outside the mustpass that the record names (the entry\'s filter begins them; a name in a '
                      'crc group with a mustpass case is a candidate): %s\n' % (i, ', '.join(r['outnames'])))
        order = {n: k for k, n in enumerate(m.per[i])}
        for n in sorted(shown, key=order.get):
            out.write('e%d:%s %s\n' % (i, shown[n], n))


def do_totals(m, out):
    out.write('%-6s %8s %8s %8s %8s %8s %8s %8s\n' % ('entry', 'mustpass', 'begun', 'pass', 'fail', 'n.s.', 'other', 'none'))
    tot = [0] * 7
    for i in sorted(m.rec):
        c = m.mustpass_counts(i)
        if c is None:
            c = (len(m.per[i]), 0, 0, 0, 0, 0, len(m.per[i]))
        out.write('e%-5d %8d %8d %8d %8d %8d %8d %8d\n' % ((i,) + c))
        tot = [a + b for a, b in zip(tot, c)]
    out.write('%-6s %8d %8d %8d %8d %8d %8d %8d\n' % (('total',) + tuple(tot)))
    missing = [i for i in range(len(m.table)) if m.counts(i) is None]
    out.write('no record: %d of %d entries (%s), %d mustpass cases\n' % (
        len(missing), len(m.table), span(missing), sum(len(m.per[i]) for i in missing)))
    label = board_label([d for d, _ in m.commits], m.rec)
    if label:
        out.write('%s\n' % label)


def run(argv, out=None):
    out = out or sys.stdout
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('--table', help='default: the table of the commit the slices name')
    ap.add_argument('--mustpass', default=os.path.join(HERE, 'gles3-mustpass.txt'))
    g = ap.add_mutually_exclusive_group(required=True)
    g.add_argument('--notpass', action='store_true')
    g.add_argument('--totals', action='store_true')
    g.add_argument('--check', action='store_true')
    ap.add_argument('--causes', default=os.path.join(HERE, 'imx8mp-gles3-causes.tsv'),
                    help='--check: the cause map that lists the cause of a done_with_resets entry and the '
                    'accepted-shortfall rows')
    ap.add_argument('--skip-noresult', action='store_true',
                    help='--notpass: leave out the e<i>:NoResult rows of entries without a usable record (interim views)')
    ap.add_argument('--partial', action='store_true', help='--check: allow entries no input has a record for')
    ap.add_argument('--campaign', metavar='SHA8', help='use only the slices of this commit (8+ hex digits); without it '
                    'slices of several commits are refused')
    ap.add_argument('dirs', nargs='+')
    a = ap.parse_args(argv)
    a.dirs, msgs, err = select_campaign(a.dirs, a.campaign)
    if err:
        print('error:', err, file=sys.stderr)
        return 2
    for l in msgs:
        print(l, file=sys.stderr)
    table, note = resolve_table(a.table, a.dirs)
    if note:
        print(note, file=sys.stdout if a.check else sys.stderr)
    decl_problems = []
    declared = load_shortfalls(a.causes, decl_problems)
    m = Merge(table, entry_cases(table, a.mustpass), a.dirs, load_causes(a.causes), declared)
    m.problems[:0] = decl_problems
    shortfalls = ['WARNING: e%d: begun %d of %d mustpass (shortfall)%s' % (i, b, n, ' in the part %s' % d if d else '')
                  for i, b, n, d in m.begun_short()]
    if a.check:
        missing = [i for i in range(len(table)) if m.counts(i) is None]
        if missing and not a.partial:
            m.problems.append('no record: %d of %d entries (%s), %d mustpass cases' % (
                len(missing), len(table), span(missing), sum(len(m.per[i]) for i in missing)))
        m.check_shortfalls()
        if not a.partial:
            m.check_declared()
        for p in m.problems:
            print('FAIL:', p)
        label = board_label([d for d, _ in m.commits], m.rec)
        if label:
            print(label)
        m.recovery_notes(sys.stdout)
        m.shortfall_notes(sys.stdout, prefix='')
        acc = ''
        if m.accepted:
            acc = ' (%d accepted shortfall%s: %s)' % (len(m.accepted), '' if len(m.accepted) == 1 else 's', ', '.join(
                'e%d %s' % (i, m.accepted[i][0]) for i in sorted(m.accepted)))
        none = '; %d of %d entries have none' % (len(missing), len(table)) if a.partial else ''
        print('checked %d inputs, %d entries with a record: %s%s%s' % (
            len(a.dirs), len(table) - len(missing), 'FAILED' if m.problems else 'OK', acc, none))
        for l in m.input_notes():
            print('info:', l)
        for i, n, names in m.extras():
            print('info: e%d began %d case(s) above its %d mustpass (filter-only, counted complete, outside the '
                  'mustpass totals)%s' % (i, n, len(m.per[i]), ': ' + ', '.join(names) if names else ''))
        for w in shortfalls:
            print(w, file=sys.stderr)
        return 1 if m.problems else 0
    for p in m.problems:
        print('warning:', p, file=sys.stderr)
    for w in shortfalls:
        print(w, file=sys.stderr)
    if a.notpass:
        do_notpass(m, out, a.skip_noresult)
    else:
        do_totals(m, out)
    m.recovery_notes(out)
    m.shortfall_notes(out)
    return 0


# ---- self-test --------------------------------------------------------------------------------

def selftest():
    base = os.environ.get('TMPDIR')
    if not base or not os.path.isdir(base):
        print('selftest: set TMPDIR to a directory (synthetic records are never written to /tmp)', file=sys.stderr)
        return 2
    root = tempfile.mkdtemp(prefix='imx8mp-merge-', dir=base)
    fails = []

    def expect(what, ok):
        if not ok:
            fails.append(what)
        print('%-4s %s' % ('ok' if ok else 'FAIL', what))

    def slice_(name, commit, rows, verdicts=None, lines=True, board='imx8mp'):
        d = os.path.join(root, name)
        os.makedirs(d)
        with open(os.path.join(d, 'README.md'), 'w') as f:
            f.write('# slice at origin/main %s\n' % commit)
            for r in rows if lines else []:
                if any(x != '-' for x in r[2:9]):
                    v, rs = (verdicts or {}).get(r[0], ('done', 'absent'))
                    f.write('board.sh %s e%02d rc=%d verdict=%s boot=uboot-mmc row boot_verdict=cycled '
                            'result=record:DEQP resets=%s record=x back_after=1s\n' % (board, r[0], 0 if v == 'done' else 4, v, rs))
        with open(os.path.join(d, 'results.tsv'), 'w') as f:
            f.write('# index\tfilter\tbegun\tpassed\tfailed\tnotsup\tother\tnoresult\tfailing names\n')
            for r in rows:
                f.write('\t'.join(str(x) for x in r) + '\n')
        return d

    def call(*argv):
        buf, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stderr(err), contextlib.redirect_stdout(buf):
            rc = run(list(argv), buf)
        return rc, buf.getvalue(), err.getvalue()

    try:
        table = os.path.join(root, 'table.txt')
        must = os.path.join(root, 'mustpass.txt')
        entries = ['dEQP-GLES3.a.*', 'dEQP-GLES3.b.*,dEQP-GLES3.c.x', 'dEQP-GLES3.d.*', 'dEQP-GLES3.e.*']
        open(table, 'w').write('# synthetic\n' + '\n'.join(entries) + '\n')
        cases = (['dEQP-GLES3.a.%d' % k for k in range(4)] + ['dEQP-GLES3.b.%d' % k for k in range(3)] +
                 ['dEQP-GLES3.c.x'] + ['dEQP-GLES3.d.%d' % k for k in range(5)] + ['dEQP-GLES3.e.0'])
        open(must, 'w').write('# synthetic\n' + '\n'.join(cases) + '\n')
        c1, c2 = 'a' * 40, 'b' * 40
        A_rows = [
            (0, entries[0], 4, 4, 0, 0, 0, 0, '-'),                                    # all pass
            (1, entries[1], 4, 1, 1, 1, 0, 1, 'dEQP-GLES3.b.1;dEQP-GLES3.nonmust.z'),  # failing names
        ]
        B_rows = [
            (2, entries[2], 3, 3, 0, 0, 0, 0, '-'),                                    # ended early: 3 of 5 begun
            (3, entries[3], '-', '-', '-', '-', '-', '-', '-'),                        # no usable record
        ]
        F_rows = [(3, entries[3], 1, 1, 0, 0, 0, 0, '-')]
        A = slice_('a', c1, A_rows)
        B = slice_('b', c1[:8], B_rows)
        whole2 = (2, entries[2], 5, 5, 0, 0, 0, 0, '-')
        BW = slice_('b-whole', c1[:8], [whole2, B_rows[1]])                           # B with entry 2 complete
        F = slice_('f', c1, F_rows)                                                    # entry 3, a real row
        # board.sh tally form: a row for every entry, '-' fields for the ones the slice did not run
        def dash(i):
            return (i, entries[i], '-', '-', '-', '-', '-', '-', '-')
        BA = slice_('board-a', c1, [A_rows[0], A_rows[1], dash(2), dash(3)])
        BB = slice_('board-b', c1, [dash(0), dash(1), whole2, F_rows[0]])
        RS = slice_('resets', c1, A_rows, {1: ('done_with_resets', '2')})
        DA = slice_('died', c1, A_rows, {1: ('died_after=gpu_init_done', 'absent')})
        NV = slice_('noverdict', c1, A_rows, lines=False)
        R0 = slice_('resets0', c1, A_rows, {1: ('done', '0')})
        # board.sh x2: a run without a console says resets=unread, one with its console a count
        XU = slice_('x2-unread', c1, A_rows, {1: ('done', 'unread')}, board='x2')
        X0 = slice_('x2-counted0', c1, A_rows, {1: ('done', '0')}, board='x2')
        XR = slice_('x2-counted', c1, A_rows, {1: ('done_with_resets', '27')}, board='x2')
        # a slice made with an older table: entry 1 had another filter then
        old = 'dEQP-GLES3.b.*'
        OD = slice_('oldtable-dash', c1, [A_rows[0], (1, old) + dash(1)[2:], whole2, F_rows[0]])
        OR = slice_('oldtable-run', c1, [A_rows[0], (1, old) + A_rows[1][2:]])
        D = slice_('dup', c1, [(1, entries[1], 4, 4, 0, 0, 0, 0, '-')])               # entry 1 again
        X = slice_('mixed', c2, [(2, entries[2], 5, 5, 0, 0, 0, 0, '-')])             # other commit
        base_args = ['--table', table, '--mustpass', must]
        table_l = load_table(table)

        # accepted-shortfall rows are keyed by entry and commit
        def shortfall_rows(name, *shas):
            p = os.path.join(root, name)
            with open(p, 'w') as fh:
                fh.write(''.join('accepted-shortfall\te1\tfam-%d\t%s\treason\n' % (k, s) for k, s in enumerate(shas)))
            probs = []
            return load_shortfalls(p, probs), probs
        rows, probs = shortfall_rows('two.tsv', c1[:8], c2[:8])
        expect('shortfall rows: two commits of one entry are both kept, each applying to its own commit',
               not probs and shortfalls_of(rows, c1)[1][0] == 'fam-0' and shortfalls_of(rows, c2)[1][0] == 'fam-1')
        for name, shas in (('rep.tsv', (c1[:8], c1[:8])), ('rep40.tsv', (c1[:8], c1))):
            rows, probs = shortfall_rows(name, *shas)
            expect('shortfall rows: a repeat of one entry and commit (%s) is refused' % name,
                   len(rows) == 1 and len(probs) == 1 and 'e1 is declared twice for commit' in probs[0])

        rc, out, _ = call(*base_args, '--check', '--partial', A, BW)
        expect('check --partial accepts disjoint slices of one commit (full and 8-char hash)', rc == 0)
        rc, out, _ = call(*base_args, '--check', A, BW, F)
        expect('check accepts the complete set (every entry recorded)', rc == 0)
        rc, out, _ = call(*base_args, '--check', A, B)
        expect('check fails when entries are missing, naming them',
               rc == 1 and 'no record: 1 of 4 entries (3), 1 mustpass' in out)
        rc, out, _ = call(*base_args, '--check', A)
        expect('check fails on a single slice, naming the range', rc == 1 and 'no record: 2 of 4 entries (2-3)' in out)
        rc, out, _ = call(*base_args, '--check', '--partial', A)
        expect('check --partial accepts one slice alone', rc == 0)
        rc, out, _ = call(*base_args, '--check', BA, BB)
        expect('check accepts two board-form slices (dash rows claim nothing)', rc == 0)
        rc, out, _ = call(*base_args, '--check', '--partial', BA)
        expect('check --partial accepts one board-form slice alone', rc == 0)
        rc, out, _ = call(*base_args, '--check', BA)
        expect('a dash row is a missing entry when no input has a real row',
               rc == 1 and 'no record: 2 of 4 entries (2-3)' in out)
        rc, out, _ = call(*base_args, '--notpass', BA)
        expect('notpass: a dash-only entry is NoResult', 'e3:NoResult dEQP-GLES3.e.0' in out)
        rc, out, _ = call(*base_args, '--check', R0, BW, F)
        expect('check accepts resets=0', rc == 0)
        rc, out, _ = call(*base_args, '--check', '--partial', RS)
        expect('check fails on done_with_resets, naming entry and verdict',
               rc == 1 and 'e1: verdict=done_with_resets resets=2' in out)
        rc, out, _ = call(*base_args, '--check', '--partial', XU)
        expect('check fails on an x2 entry without a console (resets=unread is not 0-reset), naming it',
               rc == 1 and 'e1: verdict=done resets=unread rc=0: resets unread' in out)
        rc, out, _ = call(*base_args, '--check', '--partial', X0)
        expect('check accepts an x2 entry whose console counted 0 recoveries', rc == 0)
        rc, out, _ = call(*base_args, '--check', '--partial', XR)
        expect('check fails on an x2 entry whose console counted recoveries',
               rc == 1 and 'e1: verdict=done_with_resets resets=27' in out)
        rc, out, _ = call(*base_args, '--check', '--partial', DA)
        expect('check fails on died_after, naming entry and verdict',
               rc == 1 and 'e1: verdict=died_after=gpu_init_done' in out)
        rc, out, _ = call(*base_args, '--check', '--partial', NV)
        expect('check fails on a slice without verdict lines', rc == 1 and 'no verdict lines' in out)
        rc, out, _ = call(*base_args, '--check', '--partial', A, D)
        expect('check flags a duplicate entry', rc == 1 and 'entry 1 is in both' in out)
        expect('Merge itself flags mixed commits', any('different commits' in p for p in
               Merge(table_l, entry_cases(table_l, must), [A, X]).problems))
        # campaign selection is explicit: without --campaign, slices of two commits are refused
        rc, out, err = call(*base_args, '--check', '--partial', A, X)
        expect('check on two commits without --campaign refuses (different commits), nothing ignored',
               rc == 1 and 'different commits' in out and 'ignoring' not in err)
        rc, out, err = call(*base_args, '--check', '--partial', '--campaign', 'a' * 8, A, X)
        expect('--campaign picks one commit and names the ignored slice',
               rc == 0 and 'checked 1 inputs, 2 entries with a record: OK' in out
               and err.count('ignoring') == 1 and X in err and 'campaign aaaaaaaa' in err)
        rc, out, err = call(*base_args, '--check', '--partial', '--campaign', 'b' * 8, A, X)
        expect('--campaign picks the other commit', rc == 0 and 'checked 1 inputs, 1 entries with a record: OK' in out
               and A in err and X not in err)
        rc, out, err = call(*base_args, '--check', '--partial', '--campaign', 'c' * 8, A, X)
        expect('--campaign matching no input is an error', rc == 2 and 'matches no input' in err)
        rc, out, err = call(*base_args, '--check', '--partial', '--campaign', 'aaaa', A, X)
        expect('--campaign needs 8 hex digits', rc == 2)
        rc, out, err = call(*base_args, '--check', '--partial', A, BW)
        expect('one commit: no campaign line', 'campaign' not in err)

        b0, b1 = 'dEQP-GLES3.b.0', 'dEQP-GLES3.b.1'

        def collide(name, field):
            return slice_(name, c1, [(1, entries[1], 4, 1, 3, 0, 0, 0, field)])
        CP = collide('crc-pair', '%s,%s;%s,%s' % (b0, b1, b0, b1))      # one CRC on two pages: both cases fail
        rc, out, _ = call(*base_args, '--check', '--partial', CP)
        expect('check accepts a k-name CRC collision group listed k times', rc == 0 and 'listed twice' not in out)
        rc, out, _ = call(*base_args, '--notpass', '--partial', CP)
        expect('a repeated collision group names each case once', out.count('e1:Fail %s' % b0) == 1)
        CT = collide('crc-triple', ';'.join(['%s,%s' % (b0, b1)] * 3))
        rc, out, _ = call(*base_args, '--check', '--partial', CT)
        expect('check still flags a collision group listed more than k times', rc == 1 and 'case listed twice' in out)
        CD = collide('crc-dup', '%s;%s;%s' % (b0, b1, b0))
        rc, out, _ = call(*base_args, '--check', '--partial', CD)
        expect('check still flags a plain name listed twice', rc == 1 and 'case listed twice: %s' % b0 in out)
        CM = collide('crc-mixed', '%s,%s;%s' % (b0, b1, b0))
        rc, out, _ = call(*base_args, '--check', '--partial', CM)
        expect('check still flags a collision candidate also named alone', rc == 1 and 'case listed twice' in out)

        rc, out, _ = call(*base_args, '--check', '--partial', OD)
        expect('old table: a row not run is not refused for its filter', rc == 0 and 'differs from the table' not in out)
        rc, out, _ = call(*base_args, '--check', '--partial', OR)
        expect('old table: a row that ran under another filter is refused',
               rc == 1 and 'entry 1 filter differs from the table' in out)
        rc, out, _ = call(*base_args, '--notpass', A, B)
        lines = [l for l in out.splitlines() if not l.startswith('#')]
        expect('notpass: the named failing case is Fail', 'e1:Fail dEQP-GLES3.b.1' in lines)
        expect('notpass: all-pass row lists nothing', not any(l.startswith('e0:') for l in lines))
        expect('notpass: a name outside the mustpass is dropped', not any('nonmust' in l for l in lines))
        expect('notpass: the no-record entry is NoResult per case', lines.count('e3:NoResult dEQP-GLES3.e.0') == 1)
        expect('notpass: the early row has its unresolved count', '# e2: unresolved 2 ' in out)
        expect('notpass: only the recorded entries are run', '# entries run (3 of 4): 0-2' in out)
        expect('notpass: the entry without a record is listed apart', '# entries without a record (1): 3' in out)
        expect('notpass: NoResult rows stay by default', 'e3:NoResult dEQP-GLES3.e.0' in out)
        rc, out2, _ = call(*base_args, '--notpass', '--skip-noresult', A, B)
        expect('skip-noresult: no NoResult row', 'NoResult dEQP' not in out2)
        expect('skip-noresult: the header lines stay', '# e3: no usable record' in out2 and
               '# entries without a record (1): 3' in out2)
        expect('skip-noresult: the Fail rows are unchanged',
               [l for l in out.splitlines() if l.startswith('e1:')] == [l for l in out2.splitlines() if l.startswith('e1:')])
        DUP = slice_('nmdup', c1, [(2, entries[2], 5, 4, 1, 0, 0, 0, 'dEQP-GLES3.d.0;dEQP-GLES3.d.0')])
        rc, out, _ = call(*base_args, '--notpass', DUP)
        expect('dup: a failing name listed twice is counted once, nothing unresolved',
               not re.search(r'^# e\d+: unresolved', out, re.M) and
               [l for l in out.splitlines() if l.startswith('e2:')] == ['e2:Fail dEQP-GLES3.d.0'])
        AMB = slice_('ambgrp', c1, [(2, entries[2], 5, 4, 1, 0, 0, 0, 'dEQP-GLES3.d.1,dEQP-GLES3.d.2')])
        rc, out, _ = call(*base_args, '--notpass', AMB)
        expect('amb: an ambiguous crc group of two is one failure, both candidates still listed',
               'fail 1 of which 1 named' in out and '1 more candidate names' in out and
               [l for l in out.splitlines() if l.startswith('e2:')] == ['e2:Fail dEQP-GLES3.d.1', 'e2:Fail dEQP-GLES3.d.2'])

        # crc-resolved.tsv: names re-resolved against the entry's full filter (cases the mustpass lacks)
        def with_fix(d, lines):
            with open(os.path.join(d, 'crc-resolved.tsv'), 'w') as fh:
                fh.write('# comment\n' + ''.join(lines))
        CRX = slice_('crcfix', c1, [(2, entries[2], 5, 3, 2, 0, 0, 0, 'dEQP-GLES3.d.0;crc:beef')])
        rc, out, _ = call(*base_args, '--notpass', CRX)
        expect('crcfix: without the file the crc stays unresolved', '1 names unresolved crc' in out)
        with_fix(CRX, ['2\tcrc:beef\tdEQP-GLES3.nonmust.9\n'])
        rc, out, _ = call(*base_args, '--notpass', CRX)
        expect('crcfix: the corrected name is outside the mustpass and named', '1 names outside the mustpass' in out and
               'unresolved crc' not in out and 'dEQP-GLES3.nonmust.9' in out)
        rc, out, _ = call(*base_args, '--check', '--partial', CRX)
        expect('crcfix: check takes the corrected record', 'crc-resolved' not in out)
        CRP = slice_('crcpair', c1, [(2, entries[2], 5, 4, 1, 0, 0, 0, 'dEQP-GLES3.d.1')])
        with_fix(CRP, ['2\tdEQP-GLES3.d.1\tdEQP-GLES3.nonmust.9,dEQP-GLES3.d.1\n'])
        rc, out, _ = call(*base_args, '--notpass', CRP)
        expect('crcfix: a widened pair keeps the mustpass candidate, one failure, no outside count',
               [l for l in out.splitlines() if l.startswith('e2:')] == ['e2:Fail dEQP-GLES3.d.1'] and
               'names outside' not in out and 'dEQP-GLES3.nonmust.9' in out)
        CRS = slice_('crcstale', c1, [(2, entries[2], 5, 4, 1, 0, 0, 0, 'dEQP-GLES3.d.1')])
        with_fix(CRS, ['2\tcrc:0000\tdEQP-GLES3.d.1\n'])
        rc, out, _ = call(*base_args, '--check', '--partial', CRS)
        expect('crcfix: a line naming no token of results.tsv is a problem', rc == 1 and 'names no token' in out)

        rc, out, _ = call(*base_args, '--totals', A, B)
        expect('totals: overall row', re.search(r'^total\s+14\s+11\s+8\s+1\s+1\s+0\s+4$', out, re.M) is not None)
        expect('totals: the unusable record counts as no record', 'no record: 1 of 4 entries (3), 1 mustpass' in out)
        rc, out, _ = call(*base_args, '--totals', A)
        expect('totals: entries without a record', 'no record: 2 of 4 entries (2-3), 6 mustpass cases' in out)

        # Armadillo-X2 rows: three-word records, w3 = 00000000 not stored, '-' in begun and noresult (board.sh x2 tree)
        d4 = ['dEQP-GLES3.d.%d' % k for k in range(4)]
        XP = slice_('x2-pass', c1, [(0, entries[0], '-', 4, 0, 0, 0, '-', '-')], board='x2')
        XF = slice_('x2-fail', c1, [(2, entries[2], '-', 1, 4, 0, 0, '-', ';'.join(d4))], board='x2')    # one four-name page
        XN = slice_('x2-none', c1, [(3, entries[3], '-', '-', '-', '-', '-', '-', '-')], board='x2')
        XD = slice_('x2-died', c1, [(0, entries[0], '-', 4, 0, 0, 0, '-', '-')], {0: ('died_after=gpu_init_done', 'absent')},
                    board='x2')
        XH = slice_('x2-half', c1, [(0, entries[0], '-', '-', 0, 0, 0, '-', '-')], board='x2')   # '-' in passed
        rc, out, _ = call(*base_args, '--check', '--partial', XP, XF, XN)
        expect('x2: check --partial accepts a passing, a failing and a no-result three-word row', rc == 0)
        rc, out, _ = call(*base_args, '--check', '--partial', XD)
        expect('x2: a three-word row is verdict-checked like a Verdin row', rc == 1 and 'e0: verdict=died_after' in out)
        rc, out, _ = call(*base_args, '--totals', XP)
        expect('x2: passing row: begun derived from the numbers, no record for the rest',
               re.search(r'^e0\s+4\s+4\s+4\s+0\s+0\s+0\s+0$', out, re.M) is not None and
               'no record: 3 of 4 entries (1-3)' in out)
        rc, out, _ = call(*base_args, '--notpass', XP)
        expect('x2: passing row lists nothing and is not NoResult',
               not [l for l in out.splitlines() if l.startswith('e0:')] and not re.search(r'^# e\d+: unresolved', out, re.M))
        rc, out, _ = call(*base_args, '--notpass', XF)
        lines = [l for l in out.splitlines() if not l.startswith('#')]
        expect('x2: four failing cases named from one page are Fail, each once',
               lines == ['e2:Fail %s' % n for n in d4])
        expect('x2: the named fails need no unresolved comment', not re.search(r'^# e\d+: unresolved', out, re.M))
        rc, out, _ = call(*base_args, '--totals', XF)
        expect('x2: failing row totals', re.search(r'^e2\s+5\s+5\s+1\s+4\s+0\s+0\s+0$', out, re.M) is not None)
        rc, out, _ = call(*base_args, '--notpass', XN)
        lines = [l for l in out.splitlines() if not l.startswith('#')]
        expect("x2: no-result row is NoResult for the entry's mustpass case, nothing else",
               lines == ['e3:NoResult dEQP-GLES3.e.0'] and 'e3: no usable record' in out)
        rc, out, _ = call(*base_args, '--totals', XN)
        expect('x2: no-result row counts as no record', 'no record: 4 of 4 entries (0-3)' in out)
        rc, out, _ = call(*base_args, '--notpass', XH)
        expect("x2: a row with '-' in passed is NoResult, never zero passes",
               out.count('e0:NoResult') == 4 and 'e0: no usable record' in out)
        rc, out, _ = call(*base_args, '--totals', XP, XF, XN)
        expect('x2: merged three-word rows total',
               re.search(r'^total\s+10\s+9\s+5\s+4\s+0\s+0\s+1$', out, re.M) is not None and
               'no record: 2 of 4 entries (1,3), 5 mustpass' in out)
        rc, out, _ = call(*base_args, '--check', '--partial', A, XF)
        expect('x2: a Verdin slice and an x2 slice of other entries merge', rc == 0)
        expect('x2: no w3 value is printed', 'w3' not in out and '00000000' not in out)
        # the board label: all X2 -> 'measured on the Armadillo-X2 (...)'; mixed -> per slice; Verdin only -> none
        xl = 'measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL)'
        rc, out, _ = call(*base_args, '--check', '--partial', XP, XF)
        ls = out.splitlines()
        expect('x2 label: --check names the X2 just before the checked line', len(ls) >= 2 and ls[-2] == xl
               and ls[-1].startswith('checked 2 inputs'))
        rc, out, _ = call(*base_args, '--notpass', XP, XF)
        ls = out.splitlines()
        expect('x2 label: --notpass has "# measured on the Armadillo-X2 (...)" as its second header line',
               len(ls) >= 2 and ls[0].startswith('# i.MX8MP dEQP-GLES3 at ') and ls[1] == '# ' + xl)
        rc, out, _ = call(*base_args, '--totals', XP, XF)
        expect('x2 label: --totals ends with the X2 line', out.splitlines()[-1] == xl)
        rc, out, _ = call(*base_args, '--notpass', A, XF)
        expect('x2 label: a mixed merge names each slice\'s board, no blanket X2 claim',
               '# boards: a: Verdin iMX8M Plus (entries 0-1); x2-fail: Armadillo-X2 (i.MX 8M Plus, GC7000UL) (entries 2)' in out.splitlines()
               and xl not in out)
        # one commit measured on both boards: Verdin entries 0-1, X2 (board name x2-console) entries 2-3
        XC = slice_('x2-console', c1, [whole2, F_rows[0]], board='x2-console')
        rc, out, _ = call(*base_args, '--check', A, XC)
        ls = out.splitlines()
        expect('mixed boards: a Verdin and an x2-console slice of one commit pass --check', rc == 0 and 'FAIL' not in out)
        expect('mixed boards: the summary names the board of each entry range',
               'boards: a: Verdin iMX8M Plus (entries 0-1); x2-console: ' + X2_LONG + ' (entries 2-3)' in ls)
        rc, out, _ = call(*base_args, '--notpass', A, XC)
        expect('mixed boards: --notpass header names the entry ranges',
               '# boards: a: Verdin iMX8M Plus (entries 0-1); x2-console: ' + X2_LONG + ' (entries 2-3)' in out.splitlines())
        rc, out, _ = call(*base_args, '--totals', A, XC)
        expect('mixed boards: --totals ends with the board line', out.splitlines()[-1].startswith('boards: a: Verdin'))
        XRD = slice_('x2-named', c1, [(2, entries[2], 1, 1, 0, 0, 0, 0, '-')])     # runner board name not x2
        with open(os.path.join(XRD, 'README.md'), 'a') as f:
            f.write('Measured on the Armadillo-X2, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL)\n')
        expect('mixed boards: a README stating the X2 outright wins over the verdict-line board name',
               board_of(XRD) == 'x2')
        XO = slice_('x2-other', c2, [(2, entries[2], 1, 1, 0, 0, 0, 0, '-')], board='x2')
        expect('mixed boards: a Verdin and an x2 slice of different commits are refused by Merge',
               any('different commits' in p for p in Merge(table_l, entry_cases(table_l, must), [A, XO]).problems))
        XD = slice_('x2-dup', c1, [(1, entries[1], 1, 1, 0, 0, 0, 0, '-')], board='x2')
        rc, out, _ = call(*base_args, '--check', '--partial', A, XD)
        expect('mixed boards: an entry in both a Verdin and an x2 slice is refused', rc == 1 and 'entry 1 is in both' in out)
        rc, out, _ = call(*base_args, '--check', A)
        expect('mixed boards: missing entries are still refused without --partial (Verdin slice alone)', rc == 1 and 'no record' in out)
        XR = slice_('x2-readme', c1, [(0, entries[0], 4, 4, 0, 0, 0, 0, '-')], lines=False)
        with open(os.path.join(XR, 'README.md'), 'a') as f:
            f.write('Run 2026-11-28, measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL)\n')
        expect('x2 label: a README naming the Armadillo-X2 alone makes an X2 slice', board_of(XR) == 'x2')
        expect('x2 label: three-word rows alone make an X2 slice', board_of(XN) == 'verdin' and board_of(XP) == 'x2')
        for mode in ('--check', '--notpass', '--totals'):
            rc, out, _ = call(*base_args, mode, *(['--partial'] if mode == '--check' else []), A, B)
            expect('x2 label: a Verdin-only %s names no board' % mode,
                   'Armadillo' not in out and 'measured on' not in out and 'boards:' not in out)
        # shortfall: a warning on stderr; --check also fails an undeclared one
        rc, out, err = call(*base_args, '--check', '--partial', A, B)
        expect('shortfall: entry 2 began 3 of 5 warns on stderr',
               'WARNING: e2: begun 3 of 5 mustpass (shortfall)' in err and 'e0:' not in err and 'e1:' not in err)
        expect('shortfall: --check fails the undeclared one, naming it',
               rc == 1 and 'FAIL: e2: begun 3 of 5 mustpass: a shortfall that no accepted-shortfall row declares' in out
               and 'WARNING' not in out)
        rc, out, err = call(*base_args, '--notpass', '--skip-noresult', A, B)
        expect('shortfall: --notpass stdout has no warning', rc == 0 and 'WARNING' not in out and 'WARNING: e2:' in err)
        rc, out, err = call(*base_args, '--check', '--partial', A)
        expect('no shortfall: complete rows print no warning', rc == 0 and 'WARNING' not in err)
        # begun above the mustpass count (a filter-only case such as uniform_api.random.23): accepted, complete
        OF = slice_('overfail', c1, [(3, entries[3], 2, 1, 1, 0, 0, 0, 'dEQP-GLES3.e.1')])
        OP = slice_('overpass', c1, [(3, entries[3], 2, 2, 0, 0, 0, 0, '-')])
        rc, out, err = call(*base_args, '--check', '--partial', OF)
        expect('over: one case above the mustpass is accepted, no FAIL line', rc == 0 and 'FAIL' not in out and 'OK' in out)
        expect('over: one informational line names the extra case',
               out.count('info: e3 began 1 case(s) above its 1 mustpass') == 1 and 'dEQP-GLES3.e.1' in out)
        expect('over: not a shortfall', 'shortfall' not in err)
        rc, out, _ = call(*base_args, '--totals', OF)
        row = [l.split() for l in out.splitlines() if l.startswith('e3 ')]
        expect('over: the named extra stays out of the fail total (mustpass 1, begun 2, pass 1, fail 0, none 0)',
               row == [['e3', '1', '2', '1', '0', '0', '0', '0']])
        rc, out, _ = call(*base_args, '--totals', OP)
        row = [l.split() for l in out.splitlines() if l.startswith('e3 ')]
        expect('over: an unnamed extra stays out of the pass total', row == [['e3', '1', '2', '1', '0', '0', '0', '0']])
        rc, out, _ = call(*base_args, '--check', '--partial', OP)
        expect('over: an unnamed extra is still counted in one info line', rc == 0 and 'info: e3 began 1 case(s)' in out)

        # without --table: the table of the commit the slices name, from the repository the script is in
        repo = os.path.join(root, 'repo')
        cts = os.path.join(repo, 'tools', 'cts')
        os.makedirs(cts)
        script = shutil.copy(os.path.abspath(__file__), cts)
        then, now = ['dEQP-GLES3.d.*', 'dEQP-GLES3.e.*'], ['dEQP-GLES3.d.0', 'dEQP-GLES3.e.*', 'dEQP-GLES3.d.*']
        env = {k: v for k, v in os.environ.items() if k not in ('GIT_DIR', 'GIT_WORK_TREE')}

        def git(*argv):
            return subprocess.run(['git', '-C', repo, '-c', 'user.name=t', '-c', 'user.email=t@t.invalid',
                                   '-c', 'commit.gpgsign=false'] + list(argv),
                                  check=True, capture_output=True, text=True, env=env).stdout.strip()

        def script_call(*argv):
            p = subprocess.run([sys.executable, '-I', script, '--mustpass', must] + list(argv),
                               capture_output=True, text=True, env=env)
            return p.returncode, p.stdout, p.stderr

        work_table = os.path.join(cts, TABLE_NAME)
        git('init', '-q')
        open(work_table, 'w').write('\n'.join(then) + '\n')
        git('add', '-A')
        git('commit', '-q', '-m', 'campaign')
        built = git('rev-parse', 'HEAD')
        open(work_table, 'w').write('\n'.join(now) + '\n')      # an entry split after the image was built
        rows = [(0, then[0], 5, 5, 0, 0, 0, 0, '-'), (1, then[1], 1, 1, 0, 0, 0, 0, '-')]
        CT1 = slice_('commit-table', built, [rows[0]])
        CT2 = slice_('commit-table-8', built[:8], [rows[1]])
        line = 'table: tools/cts/%s of commit %s, 2 entries' % (TABLE_NAME, built[:8])
        rc, out, _ = script_call('--check', CT1, CT2)
        expect('no --table: --check takes the table of the slices\' commit and says so',
               rc == 0 and out.startswith(line) and '2 entries with a record: OK' in out)
        rc, out, err = script_call('--totals', CT1, CT2)
        expect('no --table: --totals names the table on stderr only',
               rc == 0 and line in err and not re.search('^table: ', out, re.M) and 'no record: 0 of 2' in out)
        rc, out, err = script_call('--table', work_table, '--check', CT1, CT2)
        expect('--table wins over the commit\'s table, no table line',
               rc == 1 and 'entry 0 filter differs from the table' in out and
               not re.search('^table: ', out + err, re.M))
        gone = 'c' * 40
        NA = slice_('commit-gone', gone, rows)
        rc, out, _ = script_call('--check', NA)
        expect('commit not available: the working tree\'s table, said so, the mismatch explained',
               rc == 1 and out.startswith('table: the working tree\'s tools/cts/%s, 3 entries (commit cccccccc of '
                                          'the slices is not available here)' % TABLE_NAME)
               and 'entry 0 filter differs from the table' in out)
        rc, out, _ = script_call('--check', '--partial', CT1, slice_('commit-other', gone, [dash(0)]))
        expect('two commits without --table: still refused, no commit\'s table taken',
               rc == 1 and 'different commits' in out and not re.search('^table: ', out, re.M))
    finally:
        shutil.rmtree(root, ignore_errors=True)
    print('selftest: %s' % ('FAILED (%d)' % len(fails) if fails else 'OK'))
    return 1 if fails else 0


def main():
    if '--selftest' in sys.argv[1:]:
        return selftest()
    return run(sys.argv[1:])


if __name__ == '__main__':
    sys.exit(main())
