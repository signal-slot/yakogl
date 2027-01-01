#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Write the README.md of one i.MX8MP dEQP-GLES3 board slice from a session's `tools/board.sh imx8mp` (or x2) output.

  imx8mp-gles3-slice.py --commit HASH40 --rows AA-BB|LIST --date YYYY-MM-DD --lines FILE [--lines FILE...]
                        [--records DIR...] [--results results.tsv] [--out DIR]
                        [--artefacts FILE] [--preflight FILE] [--window START/END] [--run-date YYYY-MM-DD]
                        [--campaign [--table FILE] [--mustpass FILE]] [--variant WORD]

--rows is the slice's table rows (one range AA-BB, or a comma list of rows and ranges in rising order, e.g.
67,69-80,85-90: the directory suffix is then rows67p69-80p85-90, the scope= line and the README name the exact rows,
TREE_ROWS reads 66,68-79,84-89), counted from 1 as the directory name `<date>-imx8mp-gles3-<hash8>-rows<AA>-<BB>`
counts them: rows01-13 are entries 0-12 (`e<NN>` counts from 0). AA-AA (or AA) is a one-row slice.
--lines is the captured board.sh stdout (`-` is stdin; the run's and the tally's lines may be in one file):
every `board.sh imx8mp e<NN> rc=.. verdict=.. ...` line, verbatim, or every `board.sh x2 e<NN> ...` line of an
Armadillo-X2 session (tools/cts/imx8mp-gles3-board.sh --board x2: boot=kexec-dev, DEV, "never a row" in board.sh's
words; by the owner's decision of 2026-11-27 they are rows of this campaign, docs/es3/board-recipe-imx8mp.md,
"Running a GLES3 slice on the Armadillo-X2"). The board is read from the lines; one slice is one board's session,
so lines of both boards are refused (exit 2). An X2 slice's README says "measured on the Armadillo-X2 (i.MX 8M Plus,
GC7000UL) with tools/board.sh x2 (crash-route kexec)", names its records under records/x2/ and its image under
$IMX8MP_OUT/x2/, and names the slice after --out when that is `<YYYY-MM[-DD]>-imx8mp-gles3-[x2-]<hash8>-rowsAA-BB`
of the commit and rows (the X2 campaign's `2026-11-imx8mp-gles3-x2-<hash8>-rowsAA-BB`), or
`<YYYY-MM-DD>-x2-gles3-<hash8>-rowsAA-BB` (the name `slices.py check` holds an X2 slice to from 2026-12-07; the date
is the name's). With that last name --out also gets a slice.txt (board=x2, set=gles3, the commit, the name's date,
result=cases, listed=notpass), and with --campaign (or IMX8MP_BOARD=x2 in the environment, which then requires that
name for --out) the campaign slice itself takes that name and board=x2, set=gles3, listed=all, its scope= saying
Armadillo-X2 (the form `slices.py families --board x2 --set gles3` reads); with results.tsv beside it, `slices.py cases` then builds cases.tsv. The older forms
write no slice.txt. A Verdin slice's README is byte for byte what it was before.
--run-date is the day the session ran when it is not the slice's --date (the campaign's slice names keep
2026-11-16, docs/es3/board-recipe-imx8mp.md): it goes into the "Run ..." lines, --date stays in the name. Page lines (`e<NN>-p<k>`) are counted per
entry, not copied. A line seen twice verbatim counts once; two different lines for one entry (a rerun: pass
the line that counts), an entry outside the range, or an entry of the range without a line are refused
(exit 2), as is a commit that is not 40 hex characters. --records names the record directories
(`records/imx8mp/...`: run directories `<YYYYMMDD-HHMM>-e<NN>-<sha8>` or a parent holding them); with it, every
entry needs a run directory, and the README names the given directories by their last component only.
--scan is the stdout of imx8mp-console-scan.py (repeatable): its `!! NO FINISH row N (hang|watchdog end|reset) ...;
last result NAME;` lines give an entry's kind and last case. For every row recorded as reset or hung the README gets
a "## Resets and hangs" section with one marker-led line per event, which imx8mp-gles3-report.py counts: `Recovery eNN
...` (GPU recoveries, after which the entry goes on: a numeric resets= above 0 or verdict done_with_resets), `WDOG1 eNN
...` (a watchdog stop, a run without a finish: a scan NO FINISH of kind reset or watchdog end) or `Hang: eNN ...`
(a scan NO FINISH of kind hang; without a scan line, verdict no_record, failed or died_after=...), `; last case NAME`
appended to the last two when the scan names one. An entry with recoveries that also did not finish has a line of each.
A row of none of these adds nothing (no section).
--results is the tally's results.tsv (its rows of the slice give the counts and the failing names the README
lists per entry); it must have a row for every entry of the slice.

The README has the 40-hex commit, the verdict lines in a fenced block (what imx8mp-gles3-merge.py --check and
imx8mp-gles3-times.py read), a per-entry table (rc, verdict, resets, back_after, uptime, pages) and, with
--results, the per-entry counts and the not-pass list (failing names). The tally's results.tsv and rows.md
go beside it, as in every committed slice; one slice alone passes `imx8mp-gles3-merge.py --check --partial`.
--artefacts (the stdout of imx8mp-gles3-artefacts.sh), --preflight (the preflight's stdout) and --window
(board-clock UTC, `HH:MM/HH:MM`, or `YYYY-MM-DDTHH:MM/YYYY-MM-DDTHH:MM`) are optional. With any of them the draft
also has a "## What ran" section (window, artefact lines with the path cut to the part below $IMX8MP_OUT, the
preflight result, the commands with knob names only) and a "## Console" section; without all three the output has
neither. The Console section says "not captured, recoveries not observed" only when no entry has a console: no
numeric resets= in a verdict line and no console.txt or console.ts in its run directory under --records (the last by
name). Otherwise it says the console was read and gives each entry's recoveries from its verdict line (an entry
without a number is "not counted").
Without --out the README goes to stdout; with --out it is DIR/README.md. Before it is written or printed,
imx8mp-gles3-redact.py --check must find nothing in it (exit 1 on a hit, nothing written). The check's scratch
file is under --out, else $TMPDIR, else the current directory; never /tmp or /var/tmp.
With --out and --records, every entry of the slice whose run directory (`<YYYYMMDD-HHMM>-e<NN>-<sha8>`, the last
by name when an entry has several) holds a meta.txt gets it copied beside the README as e<NN>.meta.txt, the
optional file imx8mp-gles3-times.py reads when a verdict line has no numeric back_after (a refused X2 jump, a
ping-less return). Only the lines whose key a reader uses are copied (META_KEYS: jump, refused_rc, refused, lost,
back, back_after, t_reboot, t_back, rc_cycle, timeline; the last value of a key, as board.sh's mget reads it),
through imx8mp-gles3-redact.py --fix; a copy that still fails --check refuses the slice (exit 1, nothing written).
Each copy gets its e<NN>.meta.txt.license (REUSE).

--campaign writes a slice of the one-commit Armadillo-X2 campaign in the slice format of tools/cts/slices.py
(tools/cts/log/README.md, "The slice format"), so that the campaign's slices alone give `slices.py state --board
imx8mp,x2 --set gles3` one commit. It needs board.sh x2 verdict lines, --records, --results and --out, and --out's
last component must be the slice's name, `<date>-imx8mp-gles3-x2-<hash8>-rows<AA>-<BB>` (`-rows<AA>` for one row):
`imx8mp` in the name (c1's glob needs `-imx8mp-gles3-`) and board=x2 in slice.txt (slices.py accepts that pair),
`x2` the session word, and slice.txt's scope= and the README say the Armadillo-X2. Every --campaign slice is measured on
the X2, so slice.txt says board=x2 whichever name form --out has; board=imx8mp is for a run on the Verdin only.
Besides the README (and the eNN.meta.txt copies) it writes:
  slice.txt          board=x2, set=gles3, commit=<40 hex>, date=--date, result=cases, listed=all, scope=...
  cases.tsv          every case of the slice's entries: the status of its `deqp: <Status> <case>` line in the entry's
                     console (the console.txt of its run directory under --records, the last by name), with the
                     message of its `  <Status> (<message>)` line, and NoResult for each mustpass case of the entry
                     with no such line (not begun, or begun without a result). An entry's cases are those of
                     its filter in the entry table, matched in --mustpass (default tools/cts/gles3-mustpass.txt).
                     The table is --table when given; else tools/cts/imx8mp-gles3-tree.txt as --commit has it
                     (git show <commit>:tools/cts/imx8mp-gles3-tree.txt), since the table changes and the slice may
                     be of an older image; when git cannot give that, the working tree's file, with one
                     `slice: table: ...` line on stderr. listed=all, so a Pass here replaces
                     an older listed=notpass slice's Fail of the case.
  tally-results.tsv  --results verbatim (board.sh tally's count table; slices.py check refuses a count table named
                     results.tsv in a listed=all slice, and imx8mp-gles3-merge.py reads the one *results.tsv),
                     and rows.md when it stands beside --results; each with a .license sidecar.
The console is the per-case source, the record (results.tsv) the authority: before anything is written each
entry's console is checked against its row, and an incomplete or foreign console refuses the slice (exit 2,
nothing written): no row or no usable record, no console, a Pass/Fail/NotSupported/other count that differs from
the record's, a failing name the record holds that the console has as Pass or NotSupported or not at all, a
`deqp: summary` whose "with a result" differs from the console's result lines, a result line for a case outside
the entry's filter, a damaged `deqp: ... dEQP-` line, or one case with two statuses. The messages are scrubbed
with imx8mp-gles3-redact.py --fix, every written file must pass its --check, and the slice must pass slices.py
check before it leaves the scratch directory under --out.

--variant WORD marks an image that is not the default build (tools/cts/log/README.md, "The slice format";
slices.py keeps such a slice apart from the default state): slice.txt gets variant=WORD and the README says the image
was not the default build. WORD is what slices.py takes (lower case letters, digits and '-', not starting with '-').
It needs a form that writes slice.txt (--campaign, or --out with the `<YYYY-MM-DD>-x2-gles3-...` name); any other
form is refused (exit 2). Since commit 1f65d274a tools/cts/imx8mp-deqp-build.sh builds the X2's GLES3 image with 4x
framebuffer objects (msaa-fbo) by default: a default image gets no --variant, while MSAA_FBO=0 at such a commit, or
MSAA_FBO=1 at an older one, is a variant (--variant msaa-fbo for the latter).
"""
import argparse, os, re, shutil, subprocess, sys, tempfile, importlib.util

HERE = os.path.dirname(os.path.abspath(__file__))
LINE = re.compile(r'^\s*(board\.sh\s+(imx8mp|x2)\s+e(\d+)(?:-p(\d+))?\s+rc=\S+\s+verdict=\S+.*?)\s*$')
X2_MEASURED = 'measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec)'
X2_NOT_VERDIN = 'Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.'

SCAN_NF = re.compile(r'^!! NO FINISH row (\d+) \((hang|watchdog end|reset)\) at [^;]*; last result ([^;]*);')

RUN_DIR = re.compile(r'-e(\d+)-[0-9a-f]{8}$')


class Refuse(Exception):
    pass


class Rows:
    """The slice's table rows (counted from 1): one range AA-BB or a comma list of rows and ranges (67,69-80,85-90).
    The ranges must be in rising order and apart (no row twice, no two touching ranges)."""

    def __init__(self, spans):
        self.spans = spans
        self.rows = [r for lo, hi in spans for r in range(lo, hi + 1)]
        self.entries = [r - 1 for r in self.rows]
        self.one = len(self.rows) == 1

    def tag(self, row_alone=False):
        """the directory-name suffix: rows01-13; rows67p69-80p85-90 for a list. A single row is rowsNN-NN (the
        slice and record names), rowsNN with row_alone (the campaign slice's name)"""
        return 'rows' + 'p'.join('%02d' % lo if lo == hi and (row_alone or len(self.spans) > 1) else '%02d-%02d' % (lo, hi)
                                 for lo, hi in self.spans)

    def _list(self, spans, sep):
        return sep.join('%d' % lo if lo == hi else '%d-%d' % (lo, hi) for lo, hi in spans)

    def text(self, one='rows'):
        """'rows 3-4', 'rows 67, 69-80, 85-90'; a single row 'rows 5' (one='row' for 'row 5')"""
        return '%s %d' % (one, self.rows[0]) if self.one else 'rows ' + self._list(self.spans, ', ')

    def ent(self):
        """'entry 4', 'entries 2-3', 'entries 66, 68-79, 84-89' (the table's entries count from 0)"""
        if self.one:
            return 'entry %d' % self.entries[0]
        return 'entries ' + self._list([(lo - 1, hi - 1) for lo, hi in self.spans], ', ')

    def selector(self):
        """TREE_ROWS=<this>: AA-BB for one range, a comma list of entries and ranges otherwise"""
        if len(self.spans) == 1:
            return '%d-%d' % (self.spans[0][0] - 1, self.spans[0][1] - 1)
        return self._list([(lo - 1, hi - 1) for lo, hi in self.spans], ',')


def parse_rows(s):
    spans, last = [], 0
    for part in s.split(','):
        m = re.fullmatch(r'(\d+)(?:-(\d+))?', part)
        lo, hi = (int(m.group(1)), int(m.group(2) or m.group(1))) if m else (0, 0)
        if not m or not 1 <= lo <= hi:
            raise Refuse('--rows must be AA-BB, or a comma list of rows and ranges (67,69-80,85-90), with 1 <= AA <= BB '
                         '(rows counted from 1), got %r' % s)
        if lo <= last + 1 and spans:
            raise Refuse('--rows %r: ranges must rise and leave a gap (join %d-%d with the one before it, or drop the repeat)'
                         % (s, lo, hi))
        spans.append((lo, hi))
        last = hi
    return Rows(spans)


def read_lines(paths):
    rows, pages, boards = {}, {}, set()
    for p in paths:
        f = sys.stdin if p == '-' else open(p, errors='replace')
        for l in f:
            m = LINE.match(l)
            if not m:
                continue
            line, e, pg = m.group(1), int(m.group(3)), m.group(4)
            boards.add(m.group(2))
            if pg is not None:
                pages.setdefault(e, set()).add(int(pg))
            elif e in rows and rows[e] != line:
                raise Refuse('entry e%02d has two different verdict lines (a rerun: pass only the one that counts)' % e)
            else:
                rows[e] = line
        if f is not sys.stdin:
            f.close()
    if len(boards) > 1:
        raise Refuse('verdict lines of two boards (board.sh imx8mp and board.sh x2): one slice is one board\'s session')
    return rows, pages, (boards.pop() if boards else 'imx8mp')


def read_scans(paths):
    """{entry: (kind, last case or None)} from the stdout of imx8mp-console-scan.py (kind: reset | hang)."""
    out = {}
    for p in paths:
        with open(p, errors='replace') as f:
            for l in f:
                m = SCAN_NF.match(l.strip())
                if m:
                    case = m.group(3).strip()
                    out[int(m.group(1))] = ('hang' if m.group(2) == 'hang' else 'reset',
                                            None if case in ('none', '(none)', '') else case)
    return out


def stop_kind(line, scan):
    """'reset' (a watchdog stop), 'hang' or None for a run without a finish: the scan's NO FINISH kind if it has one,
    else 'hang' for a verdict that says the entry did not end. resets= counts GPU recoveries, never a stop."""
    if scan:
        return scan[0]
    v = kv(line, 'verdict')
    if v in ('no_record', 'failed') or v.startswith('died_after'):
        return 'hang'
    return None


def recoveries(line):
    """The GPU recoveries a verdict line counts (resets=<n>), or None when it holds no number."""
    r = kv(line, 'resets')
    return int(r) if r.isdigit() else None


def fault_lines(want, rows, scans):
    o = []
    for e in want:
        sc, l = scans.get(e), rows[e]
        t = 'rc=%s verdict=%s resets=%s back_after=%s' % (kv(l, 'rc'), kv(l, 'verdict'), kv(l, 'resets'), kv(l, 'back_after'))
        n, k = recoveries(l), stop_kind(l, sc)
        if n or kv(l, 'verdict') == 'done_with_resets':
            count = '%d GPU recover%s' % (n, 'y' if n == 1 else 'ies') if n else 'GPU recovery, not counted'
            o.append('Recovery e%02d: %s in the entry%s (%s)' % (e, count, '' if k else ', which went on to its end', t))
        if k:
            case = '; last case %s' % sc[1] if sc and sc[1] else ''
            o.append(('WDOG1 e%02d: the entry ended on a WDOG1 reset (%s)%s' if k == 'reset' else
                      'Hang: e%02d: the entry hung (%s)%s') % (e, t, case))
    return o


def run_dirs(records):
    seen = set()
    for r in records:
        if not os.path.isdir(r):
            raise Refuse('no such record directory: %s' % os.path.basename(os.path.normpath(r)))
        m = RUN_DIR.search(os.path.basename(os.path.normpath(r)))
        if m:
            seen.add(int(m.group(1)))
        for _, dirs, _ in os.walk(r):
            for d in dirs:
                m = RUN_DIR.search(d)
                if m:
                    seen.add(int(m.group(1)))
    return seen


# The meta.txt keys the slice readers use (imx8mp-gles3-times.py's meta_time reads jump, refused_rc, back, timeline's
# 'ssh back <n>s', t_reboot, t_back and lost). Every other line of a record's meta.txt stays in the record.
META_KEYS = ('jump', 'refused_rc', 'refused', 'lost', 'back', 'back_after', 't_reboot', 't_back', 'rc_cycle',
             'timeline')


def meta_files(records, want):
    """{entry: path of the meta.txt in its run directory}; of several run directories of one entry, the last by name."""
    found = {}
    for r in records:
        for root, dirs, files in os.walk(os.path.normpath(r)):
            dirs.sort()
            b = os.path.basename(root)
            m = RUN_DIR.search(b)
            if m and int(m.group(1)) in want and 'meta.txt' in files:
                e = int(m.group(1))
                if e not in found or b >= found[e][0]:
                    found[e] = (b, os.path.join(root, 'meta.txt'))
    return {e: p for e, (_, p) in found.items()}


def meta_text(path):
    """The reader keys of a meta.txt, one 'key=value' line each (the last value of a key), in the file's order."""
    kv = {}
    with open(path, errors='replace') as f:
        for l in f:
            k, eq, v = l.rstrip('\n').partition('=')
            if eq and k in META_KEYS:
                kv.pop(k, None)
                kv[k] = v
    return ''.join('%s=%s\n' % x for x in kv.items())


def redact(mode, p):
    return subprocess.run([sys.executable, '-I', os.path.join(HERE, 'imx8mp-gles3-redact.py'), mode, p],
                          capture_output=True, text=True)


def redacted_metas(metas, parent):
    """({entry: redacted text}, None), or (None, message) when a copy still fails the redact check after --fix."""
    out = {}
    with tempfile.TemporaryDirectory(prefix='.slice-redact.', dir=parent) as t:
        for e in sorted(metas):
            name = 'e%02d.meta.txt' % e
            p = os.path.join(t, name)
            with open(p, 'w') as f:
                f.write(meta_text(metas[e]))
            redact('--fix', p)
            r = redact('--check', p)
            if r.returncode != 0:
                return None, (r.stdout + r.stderr).replace(p, name)
            with open(p, errors='replace') as f:
                out[e] = f.read()
    return out, None


def load(fname, modname):
    spec = importlib.util.spec_from_file_location(modname, os.path.join(HERE, fname))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


# ---- --campaign: slice.txt and cases.tsv of a one-commit Armadillo-X2 campaign slice ----------------------------

CAMPAIGN_RESULTS = 'tally-results.tsv'
NORESULT_DETAIL = "no result line in the entry's console (not begun, or begun without a result)"
STATUSES = ('Pass', 'Fail', 'NotSupported', 'QualityWarning', 'CompatibilityWarning', 'ResourceError',
            'InternalError', 'Crash', 'Timeout')
# board.sh's 'HH:MM:SS ' (or an epoch) stamp: one space, so a message line's own indent stays
C_STAMP = re.compile(r'^(?:\d{2}:\d{2}:\d{2}|\d{9,11}\.\d+) ')
C_RESULT = re.compile(r'^deqp: (\w+) (dEQP-\S+)\s*$')
C_SUMMARY = re.compile(r'^deqp: summary: (\d+) cases begun, (\d+) with a result, (\d+) without')


def campaign_name(date, h8, rw, new=False):
    """the campaign slice's name: `<date>-x2-gles3-<hash8>-rowsAA-BB` (new: board=x2, the form slices.py families
    reads with --board x2) or the older `<date>-imx8mp-gles3-x2-<hash8>-rowsAA[-BB]`"""
    if new:
        return '%s-x2-gles3-%s-%s' % (date, h8, rw.tag())
    return '%s-imx8mp-gles3-x2-%s-%s' % (date, h8, rw.tag(True))


def campaign_new(a, h8, rw):
    """True when the campaign slice takes the X2 name: --out already ends in it, or IMX8MP_BOARD=x2 is set
    (the session's own variable, docs/es3/board-recipe-imx8mp.md)"""
    return bool(x2_new_name(a, h8, rw)) or os.environ.get('IMX8MP_BOARD') == 'x2'


def read_console(path):
    """({case: status}, {case: message}, summary (begun, with result, without) or None, [problems])"""
    sl = load('slices.py', 'slices_for_slice')
    with open(path, errors='replace') as f:
        text = f.read().replace('\0', '').replace('\r', '')
    lines = text.split('\n')
    if lines and lines[-1] == '':
        lines.pop()
    elif lines:
        lines.pop()          # the capture stopped mid-line: that line is no result (its case name may be cut)
    got, probs, summary = {}, [], None
    for n, l in enumerate(lines, 1):
        l = C_STAMP.sub('', l, count=1)
        m = C_RESULT.match(l)
        if m:
            st, case = m.groups()
            if st not in STATUSES:
                probs.append('line %d: unknown status %r for %s' % (n, st, case))
            elif case in got and got[case] != st:
                probs.append('%s is %s at line %d, %s before' % (case, st, n, got[case]))
            else:
                got[case] = st
            continue
        m = C_SUMMARY.match(l)
        if m:
            summary = tuple(int(x) for x in m.groups())
            continue
        if l.startswith('deqp: ') and ' dEQP-' in l:
            probs.append('line %d: a damaged result line' % n)
    msgs = {c: sl.one_line(msg) for c, (st, msg) in sl.deqp_messages(text, C_STAMP).items() if got.get(c) == st}
    return got, {c: m for c, m in msgs.items() if m and m != got[c]}, summary, probs


def console_of(records, e):
    """the console.txt of entry e's run directory (the last by name), or None"""
    found = None
    for r in records:
        for root, dirs, files in os.walk(os.path.normpath(r)):
            dirs.sort()
            b = os.path.basename(root)
            m = RUN_DIR.search(b)
            if m and int(m.group(1)) == e and 'console.txt' in files and (found is None or b >= found[0]):
                found = (b, os.path.join(root, 'console.txt'))
    return found[1] if found else None


def campaign_table(merge, commit, path):
    """The entry table of a --campaign slice: `path` (--table) when given, else the table as `commit` has it, else (git
    cannot give it) the working tree's file, said on stderr."""
    if path:
        return merge.load_table(path)
    text = merge.commit_file(commit, merge.TABLE_NAME)
    if text is not None:
        return merge.table_lines(text.splitlines())
    print('slice: table: the working tree\'s tools/cts/%s (git cannot give commit %s\'s here)'
          % (merge.TABLE_NAME, commit[:8]), file=sys.stderr)
    return merge.load_table(os.path.join(HERE, merge.TABLE_NAME))


def campaign_cases(want, records, results_path, commit, table_path, mustpass_path):
    """-> ({case: (status, '-', message)}, [problems]): each entry's console checked against its record."""
    merge = load('imx8mp-gles3-merge.py', 'merge_for_slice')
    table = campaign_table(merge, commit, table_path)
    ents = [e for e in want if e < len(table)]
    per = dict(zip(ents, merge.entry_cases([table[e] for e in ents], mustpass_path)))
    rows = {r[0]: r for r in merge.read_rows(results_path)}
    out, probs = {}, []

    def put(case, v, e):
        old = out.get(case)
        if old is None or old[0] == 'NoResult':
            out[case] = v
        elif v[0] != 'NoResult' and v[0] != old[0]:
            probs.append('e%02d: %s is %s, %s in another entry of the slice' % (e, case, v[0], old[0]))

    for e in want:
        p = lambda s: probs.append('e%02d: %s' % (e, s))
        r = rows.get(e)
        if e >= len(table) or r is None or r[1] != table[e]:
            p('no row in %s, or its filter is not the table\'s' % os.path.basename(results_path))
            continue
        tally, names, groups = r[2], r[3], r[5]
        if tally is None:
            p('no usable record (a dash row): the console cannot be checked against it')
            continue
        con = console_of(records, e)
        if con is None:
            p('no console.txt in its run directory: the session ran without the console')
            continue
        got, msgs, summary, cprobs = read_console(con)
        for x in cprobs:
            p('console ' + x)
        rx = merge.pattern_regexes(table[e])
        foreign = sorted(c for c in got if not any(x.match(c) for x in rx))
        if foreign:
            p('%d result line(s) for cases outside the entry\'s filter (another entry\'s console?), first %s'
              % (len(foreign), foreign[0]))
        n = {'Pass': 0, 'Fail': 0, 'NotSupported': 0, 'other': 0}
        for st in got.values():
            n[st if st in n else 'other'] += 1
        rec = dict(zip(('Pass', 'Fail', 'NotSupported', 'other'), tally[1:5]))
        diff = ['%s %d (record %d)' % (k, n[k], rec[k]) for k in n if n[k] != rec[k]]
        if diff:
            p('the console is not complete: its counts differ from the record: ' + ', '.join(diff))
        if summary is not None and summary[1] != len(got):
            p('the console has %d result lines, its deqp: summary says %d with a result' % (len(got), summary[1]))
        for g in groups:
            cand = [c for c in g if not c.startswith(('crc:', 'PAGE'))]
            if cand and not any(got.get(c) not in (None, 'Pass', 'NotSupported') for c in cand):
                p('the record names %s failing, the console has it %s' % (
                    ','.join(cand), ' / '.join(sorted({got.get(c) or 'without a result line' for c in cand}))))
        for c in sorted(got):
            put(c, (got[c], '-', msgs.get(c, '')), e)
        for c in per.get(e, []):
            if c not in got:
                put(c, ('NoResult', '-', NORESULT_DETAIL), e)
    return out, probs


def campaign_files(a, name, rw, cases, h8, new=False):
    """{file name: text} of slice.txt, cases.tsv, the count table and rows.md with their sidecars"""
    lic = ('# SPDX-License-Identifier: Apache-2.0', '# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.')
    span, ent = rw.text(), rw.ent()
    st = list(lic) + [
        '# %s: what ran, against which commit, when (tools/cts/log/README.md, "The slice format")' % name,
        'board=x2', 'set=gles3', 'commit=%s' % a.commit, 'date=%s' % a.date, 'result=cases', 'listed=all',
        'scope=%s of tools/cts/imx8mp-gles3-tree.txt (%s), measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL)'
        % (span, ent)]
    if a.variant is not None:
        st.insert(-1, 'variant=%s' % a.variant)
    ct = list(lic) + ['# %s: one line per case, from each entry\'s console (deqp: <Status> <case>) checked against '
                      'its record, NoResult for a mustpass case without a result line; measured on the Armadillo-X2'
                      % name, 'case\tstatus\tvalue\tdetail']
    for c in sorted(cases):
        s, v, d = cases[c]
        ct.append('%s\t%s\t%s\t%s' % (c, s, v, d.replace('\t', ' ')))
    side = ('SPDX-License-Identifier: Apache-2.0\nSPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n'
            'Results of our i.MX8MP dEQP-GLES3 slice (%s at %s, measured on the Armadillo-X2), written by tools/board.sh '
            'x2 tally.\n' % (span, h8))
    with open(a.results, errors='replace') as f:
        files = {'slice.txt': '\n'.join(st) + '\n', 'cases.tsv': '\n'.join(ct) + '\n',
                 CAMPAIGN_RESULTS: f.read(), CAMPAIGN_RESULTS + '.license': side}
    rmd = os.path.join(os.path.dirname(os.path.abspath(a.results)), 'rows.md')
    if os.path.isfile(rmd):
        with open(rmd, errors='replace') as f:
            files['rows.md'] = f.read()
        files['rows.md.license'] = side
    return files


def scrub_details(cases, parent):
    """the messages through imx8mp-gles3-redact.py --fix (only the message column: a case name is never rewritten)"""
    keys = [c for c in sorted(cases) if cases[c][2]]
    if not keys:
        return cases
    with tempfile.TemporaryDirectory(prefix='.slice-redact.', dir=parent) as t:
        p = os.path.join(t, 'details.txt')
        with open(p, 'w') as f:
            f.write(''.join(cases[c][2].replace('\n', ' ') + '\n' for c in keys))
        redact('--fix', p)
        with open(p, errors='replace') as f:
            fixed = f.read().split('\n')
    out = dict(cases)
    for c, d in zip(keys, fixed):
        out[c] = (cases[c][0], cases[c][1], d)
    return out


def read_results(path):
    out = {}
    with open(path, errors='replace') as f:
        for l in f:
            if l.startswith('#') or not l.strip():
                continue
            c = l.rstrip('\n').split('\t')
            if len(c) >= 9 and c[0].isdigit():
                out[int(c[0])] = c
    return out


def kv(line, k):
    m = re.search(r'\b%s=(\S+)' % k, line)
    return m.group(1) if m else '-'


WINDOW = re.compile(r'(?:\d{4}-\d{2}-\d{2}T)?([01]\d|2[0-3]):[0-5]\d')


def parse_window(s):
    p = s.split('/')
    if len(p) != 2 or not all(WINDOW.fullmatch(x) for x in p):
        raise Refuse('--window must be START/END as HH:MM/HH:MM (board-clock UTC), got %r' % s)
    return [x.split('T')[-1] for x in p]


def rel_artefact(path):
    """The part of an artefact path below $IMX8MP_OUT: from es3-<hash8> (x2/es3-<hash8>) or the stage 1 directory on."""
    parts = path.split('/')
    for i, c in enumerate(parts):
        if re.match(r'es3-[0-9a-f]{8}(\.|$)', c) or c.startswith('deqp-stage1'):
            if i > 0 and parts[i - 1] == 'x2' and c.startswith('es3-'):
                i -= 1
            return '/'.join(parts[i:])
    return parts[-1]


def read_artefacts(path):
    out = []
    with open(path, errors='replace') as f:
        for l in f:
            l = l.rstrip('\n')
            m = re.match(r'^(\d+ [0-9a-f]{64}) (\S+)$', l)
            if m:
                out.append('%s %s' % (m.group(1), rel_artefact(m.group(2))))
            elif re.match(r'^\s*(#\s*)?CONFIG_\w+|^\s*(Memory region|RAM:|FLASH:)', l):
                out.append(l)
    if not any(re.match(r'^\d+ [0-9a-f]{64} ', l) for l in out):
        raise Refuse('--artefacts has no "bytes sha256 file" line (the stdout of imx8mp-gles3-artefacts.sh)')
    return out


def read_preflight(path):
    with open(path, errors='replace') as f:
        ls = [l.strip() for l in f]
    nok = sum(1 for l in ls if l.startswith('ok '))
    bad = sum(1 for l in ls if l.startswith('FAIL '))
    last = [l for l in ls if l.startswith('preflight:')]
    if not last:
        raise Refuse('--preflight has no "preflight: ..." result line')
    return nok, bad, last[-1]


def what_ran(a, rw, h8, board='imx8mp'):
    o = ['', '## What ran', '']
    if a.window:
        st, en = parse_window(a.window)
        o += ['Run %s, %s-%s UTC (the board\'s clock): %s of `tools/cts/imx8mp-gles3-tree.txt`'
              % (a.run_date or a.date, st, en, rw.text('row')),
              '(`TREE_ROWS=%s`), one boot per entry.' % rw.selector(), '']
    if a.artefacts:
        o += ['`tools/cts/imx8mp-gles3-artefacts.sh %ses3-%s` (bytes, sha256, file below `$IMX8MP_OUT`):'
              % ('x2/' if board == 'x2' else '', h8), '',
              '```'] + read_artefacts(a.artefacts) + ['```', '']
    if a.preflight:
        nok, bad, last = read_preflight(a.preflight)
        o += ['`tools/cts/imx8mp-gles3-preflight.sh %s--commit %s --out $IMX8MP_OUT`: %d `ok` line%s, %s`%s`.'
              % ('--board x2 ' if board == 'x2' else '', a.commit, nok, '' if nok == 1 else 's', '%d `FAIL`, ' % bad if bad else '', last), '']
    if board == 'x2':
        rec = '$REC'
        o += ['The run, knob names only (values come from the environment; `$REC` is',
              '`records/x2/<YYYYMMDD-HHMM>-es3-%s-%s-<image sha8>`):' % (h8, rw.tag()), '', '```',
              'TREE_ROWS=%s TREE_IMAGE=$IMX8MP_OUT/x2/es3-%s/zephyr/zephyr.bin IMX8MP_BOARD=x2 \\' % (rw.selector(), h8),
              '  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt BOARD_HOST=$BOARD_HOST [BOARD_UART=$BOARD_UART] \\',
              '  tools/cts/imx8mp-gles3-board.sh tree %s' % rec,
              'IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally %s' % rec, '```', '',
              '`BOARD_HOST` and `BOARD_UART` are named, never their values.']
        return o
    o += ['The run, knob names only (values come from the environment):', '', '```',
          'TREE_ROWS=%s TREE_IMAGE=$IMX8MP_OUT/es3-%s/zephyr/zephyr.bin BOARD_BOOT=uboot-mmc \\' % (rw.selector(), h8),
          '  BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt RUN_BOUND=$RUN_BOUND BOARD_UART=$BOARD_UART \\',
          '  NAMES=0 tools/cts/imx8mp-gles3-board.sh tree records/imx8mp/es3-%s-%s   # pass 1: the rows'
          % (h8, rw.tag()),
          '  ...  (NAMES unset) tools/cts/imx8mp-gles3-board.sh tree records/imx8mp/es3-%s-%s   # pass 2: the name pages'
          % (h8, rw.tag()),
          'tools/cts/imx8mp-gles3-board.sh tally records/imx8mp/es3-%s-%s' % (h8, rw.tag()), '```', '',
          '`BOARD_HOST` and `BOARD_UART` are named, never their values.']
    return o


NO_CONSOLE = [
    'not captured, recoveries not observed: `BOARD_UART` was unset, so `tools/board.sh` kept no console',
    'for these boots and GPU recoveries were not observable (`resets=absent` is `board.sh`\'s, it does',
    'not count them on this board). The zero-recovery proof of the recipe is missing for every row; this is',
    'reported, not claimed.']


def console_entries(records, want):
    """The entries whose run directory (the last by name) holds a console.txt or console.ts."""
    found = {}
    for r in records:
        for root, dirs, files in os.walk(os.path.normpath(r)):
            b = os.path.basename(root)
            m = RUN_DIR.search(b)
            if m and int(m.group(1)) in want:
                e = int(m.group(1))
                if e not in found or b >= found[e][0]:
                    found[e] = (b, 'console.txt' in files or 'console.ts' in files)
    return {e for e, (_, has) in found.items() if has}


def console_section(want, rows, records):
    """"## Console": the recoveries per entry from the verdict lines, or that no console exists."""
    counts = {e: recoveries(rows[e]) for e in want}
    kept = console_entries(records, want)
    o = ['', '## Console', '']
    if not kept and all(n is None for n in counts.values()):
        return o + NO_CONSOLE
    if any(n is not None for n in counts.values()):
        o.append('The console was read. GPU recoveries per entry, from the verdict lines\' `resets=`:')
    else:
        o.append('A console was kept, but no verdict line counts its GPU recoveries:')
    o.append(', '.join('e%d %s' % (e, 'not counted (`resets=%s`)' % kv(rows[e], 'resets') if counts[e] is None
                                   else counts[e]) for e in want) + '.')
    if any(n is None for n in counts.values()):
        o.append('No zero-recovery proof is claimed for an entry that is not counted.')
    return o


def meta_license(rw, h8, board):
    return ('SPDX-License-Identifier: Apache-2.0\nSPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n'
            'Run metadata of our i.MX8MP dEQP-GLES3 slice (%s at %s%s), written by tools/board.sh %s.\n'
            % (rw.text(), h8, ', measured on the Armadillo-X2' if board == 'x2' else '', board))


def meta_outputs(metas, rw, h8, board):
    """{file name: text} of the eNN.meta.txt copies and their REUSE sidecars"""
    out = {}
    for e, t in metas.items():
        out['e%02d.meta.txt' % e] = t
        out['e%02d.meta.txt.license' % e] = meta_license(rw, h8, board)
    return out


def x2_new_name(a, h8, rw):
    """The basename of --out when it is `<YYYY-MM-DD>-x2-gles3-<hash8>-rowsAA-BB` for this commit and rows (the
    name slices.py check holds an X2 slice to from 2026-12-07), else None."""
    b = os.path.basename(os.path.normpath(a.out)) if a.out else ''
    if re.fullmatch(r'\d{4}-\d{2}-\d{2}-x2-gles3-%s-%s' % (h8, rw.tag()), b):
        return b
    return None


def slice_txt(name, commit, rw, variant=None):
    var = '' if variant is None else 'variant=%s\n' % variant
    return ('# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n'
            '# %s: what ran, against which commit, when (tools/cts/log/README.md, "The slice format")\n'
            'board=x2\nset=gles3\ncommit=%s\ndate=%s\nresult=cases\nlisted=notpass\n%s'
            'scope=%s of tools/cts/imx8mp-gles3-tree.txt (%s), measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL)\n'
            % (name, commit, name[:10], var, rw.text(), rw.ent()))


def x2_name(a, h8, rw):
    """An X2 slice's directory name: the basename of --out when it is `<YYYY-MM[-DD]>-imx8mp-gles3-[x2-]<hash8>-rowsAA-BB`
    for this commit and these rows (the X2 campaign's `2026-11-imx8mp-gles3-x2-<hash8>-rowsAA-BB`), else the
    `<date>-imx8mp-gles3-<hash8>-rowsAA-BB` form."""
    b = os.path.basename(os.path.normpath(a.out)) if a.out else ''
    if re.fullmatch(r'\d{4}-\d{2}(?:-\d{2})?-imx8mp-gles3-(?:x2-)?%s-%s' % (h8, rw.tag()), b) or x2_new_name(a, h8, rw):
        return b
    return '%s-imx8mp-gles3-%s-%s' % (a.date, h8, rw.tag())


def build(a):
    """-> (README text, the board of the verdict lines). --lines is read here only: `-` (stdin) cannot be read twice."""
    if not re.fullmatch(r'[0-9a-f]{40}', a.commit):
        raise Refuse('--commit must be the full 40-hex commit, got %r' % a.commit)
    for k, v in (('--date', a.date), ('--run-date', a.run_date)):
        if v is not None and not re.fullmatch(r'\d{4}-\d{2}-\d{2}', v):
            raise Refuse('%s must be YYYY-MM-DD, got %r' % (k, v))
    rw = parse_rows(a.rows)
    if a.variant is not None:
        if not load('slices.py', 'slices_for_slice').WORD.fullmatch(a.variant):
            raise Refuse('--variant must be a word as slices.py takes it (lower case letters, digits and \'-\'), got %r'
                         % a.variant)
        if not (a.campaign or x2_new_name(a, a.commit[:8], rw)):
            raise Refuse('--variant goes into slice.txt: it needs --campaign, or --out <YYYY-MM-DD>-x2-gles3-%s-%s'
                         % (a.commit[:8], rw.tag()))
    want = rw.entries
    rows, pages, board = read_lines(a.lines)
    extra = sorted(set(rows) - set(want))
    if extra:
        raise Refuse('verdict lines for entries outside %s: %s' % (rw.text(), ' '.join('e%02d' % e for e in extra)))
    miss = [e for e in want if e not in rows]
    if miss:
        raise Refuse('no verdict line for: %s' % ' '.join('e%02d' % e for e in miss))
    if a.records:
        have = run_dirs(a.records)
        miss = [e for e in want if e not in have]
        if miss:
            raise Refuse('no record directory for: %s' % ' '.join('e%02d' % e for e in miss))
    scans = read_scans(a.scan)
    res = read_results(a.results) if a.results else None
    if res is not None:
        miss = [e for e in want if e not in res]
        if miss:
            raise Refuse('results.tsv has no row for: %s' % ' '.join('e%02d' % e for e in miss))
    h8 = a.commit[:8]
    span, ent = rw.text(), rw.ent()
    o = ['<!-- SPDX-License-Identifier: Apache-2.0 -->', '<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->',
         '# i.MX8MP dEQP-GLES3 table image es3-%s, %s (%s)' % (h8, span, ent), '',
         'commit %s' % a.commit, '',
         ]
    if a.variant is not None:
        o += ['The image was not the default build: `variant=%s` in `slice.txt`.' % a.variant, '']
    if board == 'x2':
        o += [X2_NOT_VERDIN, '',
              'Run %s, %s: the slice' % (a.run_date or a.date, X2_MEASURED),
              '`%s`, %s of `tools/cts/imx8mp-gles3-tree.txt` (%s, counted from 0 as the'
              % (campaign_name(a.date, h8, rw, campaign_new(a, h8, rw)) if a.campaign else x2_name(a, h8, rw), span, ent),
              'selector does), one crash-route kexec per entry, from the campaign commit above. The Toradex Verdin iMX8M',
              'Plus is off the farm; by the owner\'s decision of 2026-11-27 these kexec-dev runs (board.sh\'s `DEV`, "never',
              'a row") are rows of this campaign. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3',
              'slice on the Armadillo-X2".']
    else:
        o += ['Run %s on the Toradex Verdin iMX8M Plus (GC7000UL): the slice `%s-imx8mp-gles3-%s-%s`, %s of'
              % (a.run_date or a.date, a.date, h8, rw.tag(), span),
              '`tools/cts/imx8mp-gles3-tree.txt` (%s, counted from 0 as the selector does), one boot per entry, from the'
              % ent,
              'campaign commit above. The procedure is `docs/es3/board-recipe-imx8mp.md`, "Running a GLES3 slice session".']
    if a.records:
        o += ['', 'Records (gitignored): %s.' % ', '.join(
            '`records/%s/%s`' % (board, os.path.basename(os.path.normpath(r))) for r in a.records)]
    new = bool(a.artefacts or a.preflight or a.window)
    if new:
        o += what_ran(a, rw, h8, board)
    o += ['', '## Verdict lines', '',
          ('Verbatim from `tools/board.sh x2` (`back_after` is the jump to ssh; `DEV` and "never a row" are board.sh\'s'
           ' words, rows here by the owner\'s decision of 2026-11-27):' if board == 'x2' else
           'Verbatim from `tools/board.sh imx8mp` (`back_after` is reboot to ssh, `uptime` Linux\'s at that moment):'),
          '', '```']
    o += [rows[e] for e in want]
    o += ['```', '', '## Per entry', '']
    head = '| entry | rc | verdict | resets | back_after | uptime | pages |'
    if res is not None:
        head += ' begun | pass | fail | n.s. | other | none |'
    o += [head, '|' + '---|' * (head.count('|') - 1)]
    for e in want:
        l = rows[e]
        cells = ['e%d' % e, kv(l, 'rc'), kv(l, 'verdict'), kv(l, 'resets'), kv(l, 'back_after'), kv(l, 'uptime'),
                 str(len(pages.get(e, ())))]
        if res is not None:
            cells += res[e][2:8]
        o.append('| ' + ' | '.join(cells) + ' |')
    if res is not None:
        o += ['', '## Not-pass list', '',
              'The failing names `%s` holds per entry (`imx8mp-gles3-merge.py --notpass` reads them from'
              % (CAMPAIGN_RESULTS if a.campaign else 'results.tsv'),
              'there; the other statuses come from the per-case sources beside it):', '']
        for e in want:
            names = [n for n in res[e][8].split(';') if n and n != '-']
            o.append('- e%d: %s' % (e, ('%d failing: ' % len(names) + '; '.join(names)) if names else 'none named'))
    ev = fault_lines(want, rows, scans)
    if ev:
        o += ['', '## Resets and hangs', ''] + ['- ' + x for x in ev]
    if new:
        o += console_section(want, rows, a.records)
    if a.campaign:
        o += ['', '## Slice', '',
              '`slice.txt` and `cases.tsv` are what `tools/cts/slices.py` reads: listed=all, every case of these',
              'entries with the status of its `deqp:` line in the entry\'s console, which was checked against the',
              'record before this slice was written, and NoResult for a mustpass case without such a line.',
              '`%s` is `board.sh x2 tally`\'s `results.tsv` (renamed: a listed=all slice holds no count table' % CAMPAIGN_RESULTS,
              'named `results.tsv`).',
              '', '`imx8mp-gles3-merge.py --check` reads the verdict lines above and `%s`.' % CAMPAIGN_RESULTS, '']
    else:
        o += ['', '`imx8mp-gles3-merge.py --check` reads the verdict lines above; `results.tsv` and `rows.md` of the',
              'same tally stand beside this README.', '']
    return '\n'.join(o), board


def campaign_prepare(a, board):
    """-> (name, rw, cases) of a --campaign slice, or Refuse (nothing written)"""
    if board != 'x2':
        raise Refuse('--campaign is the Armadillo-X2 campaign: the verdict lines are board.sh %s lines' % board)
    miss = [k for k, v in (('--out', a.out), ('--records', a.records), ('--results', a.results)) if not v]
    if miss:
        raise Refuse('--campaign needs %s' % ' and '.join(miss))
    rw = parse_rows(a.rows)
    new = campaign_new(a, a.commit[:8], rw)
    name = campaign_name(a.date, a.commit[:8], rw, new)
    if os.path.basename(os.path.normpath(a.out)) != name:
        raise Refuse('--campaign: --out must end in the slice name %s' % name)
    if os.path.exists(os.path.join(a.out, 'results.tsv')):
        raise Refuse('--campaign: %s holds a results.tsv; a listed=all slice keeps the count table as %s only'
                     % (name, CAMPAIGN_RESULTS))
    cases, probs = campaign_cases(rw.entries, a.records, a.results, a.commit, a.table, a.mustpass)
    if probs:
        raise Refuse('--campaign: the consoles do not make a complete slice (rerun the entry with the console, or '
                     'leave it to a later slice):\n  ' + '\n  '.join(probs))
    return name, rw, cases, new


def campaign_write(a, camp, readme, metas):
    """stage every file of the slice under --out, check it (redact, slices.py check), then move it in"""
    name, rw, cases, new = camp
    files = campaign_files(a, name, rw, scrub_details(cases, a.out), a.commit[:8], new)
    files['README.md'] = readme
    files.update(meta_outputs(metas, rw, a.commit[:8], 'x2'))
    with tempfile.TemporaryDirectory(prefix='.slice-campaign.', dir=a.out) as t:
        d = os.path.join(t, name)
        os.makedirs(d)
        for fn, txt in files.items():
            with open(os.path.join(d, fn), 'w') as f:
                f.write(txt)
        r = redact('--check', d)
        if r.returncode != 0:
            print('slice: the campaign slice fails the redact check, nothing written:\n%s'
                  % (r.stdout + r.stderr).replace(d + '/', ''), file=sys.stderr)
            return 1
        _, _, probs = load('slices.py', 'slices_for_slice').check_dir(d)
        if probs:
            print('slice: the campaign slice fails tools/cts/slices.py check, nothing written:\n  %s'
                  % '\n  '.join(probs), file=sys.stderr)
            return 1
        for fn in sorted(files):
            os.replace(os.path.join(d, fn), os.path.join(a.out, fn))
    n = {}
    for st, _, _ in cases.values():
        n[st] = n.get(st, 0) + 1
    print('slice: %s: %d cases (%s), listed=all' % (name, len(cases), ', '.join('%s %d' % (k, n[k]) for k in sorted(n))))
    return 0


def scratch_parent(out):
    if out:
        return out
    t = os.environ.get('TMPDIR')
    if t and os.path.isdir(t):
        r = os.path.realpath(t)
        if not any(r == p or r.startswith(p + '/') for p in ('/tmp', '/var/tmp')):
            return t
    return os.getcwd()


def redact_ok(text, parent):
    with tempfile.TemporaryDirectory(prefix='.slice-redact.', dir=parent) as t:
        p = os.path.join(t, 'README.md')
        with open(p, 'w') as f:
            f.write(text)
        r = subprocess.run([sys.executable, '-I', os.path.join(HERE, 'imx8mp-gles3-redact.py'), '--check', p],
                           capture_output=True, text=True)
        return r.returncode == 0, (r.stdout + r.stderr).replace(p, 'README.md')


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('--commit', required=True)
    ap.add_argument('--rows', required=True)
    ap.add_argument('--date', required=True)
    ap.add_argument('--lines', action='append', required=True, metavar='FILE')
    ap.add_argument('--records', nargs='*', default=[])
    ap.add_argument('--results')
    ap.add_argument('--out')
    ap.add_argument('--scan', action='append', default=[], metavar='FILE')
    ap.add_argument('--artefacts', metavar='FILE')
    ap.add_argument('--preflight', metavar='FILE')
    ap.add_argument('--window', metavar='START/END')
    ap.add_argument('--run-date', metavar='YYYY-MM-DD')
    ap.add_argument('--campaign', action='store_true',
                    help='also write slice.txt, cases.tsv (listed=all) and tally-results.tsv: a one-commit X2 campaign slice')
    ap.add_argument('--table', help="--campaign: the table whose entries give cases.tsv's cases (default: "
                                    "--commit's imx8mp-gles3-tree.txt)")
    ap.add_argument('--mustpass', default=os.path.join(HERE, 'gles3-mustpass.txt'),
                    help="--campaign: the mustpass list those cases come from")
    ap.add_argument('--variant', metavar='WORD', help='the image was not the default build: slice.txt gets variant=WORD')
    a = ap.parse_args()
    camp = None
    try:
        text, board = build(a)
        if a.campaign:
            camp = campaign_prepare(a, board)
        if a.out:
            os.makedirs(a.out, exist_ok=True)
        ok, msg = redact_ok(text, scratch_parent(a.out))
        metas = None
        if ok and a.out and a.records:
            metas, mmsg = redacted_metas(meta_files(a.records, parse_rows(a.rows).entries), a.out)
    except (Refuse, OSError) as e:
        print('slice: refused: %s' % e, file=sys.stderr)
        return 2
    if not ok:
        print('slice: the README fails the redact check, nothing written:\n%s' % msg, file=sys.stderr)
        return 1
    if a.out and a.records and metas is None:
        print('slice: a meta.txt copy fails the redact check, nothing written:\n%s' % mmsg, file=sys.stderr)
        return 1
    if camp is not None:
        return campaign_write(a, camp, text, metas or {})
    if a.out:
        for fn, t in meta_outputs(metas or {}, parse_rows(a.rows), a.commit[:8], board).items():
            q = os.path.join(a.out, fn)
            with open(q + '.part', 'w') as f:
                f.write(t)
            os.replace(q + '.part', q)
        p = os.path.join(a.out, 'README.md')
        with open(p + '.part', 'w') as f:
            f.write(text)
        os.replace(p + '.part', p)
        rw = parse_rows(a.rows)
        nn = x2_new_name(a, a.commit[:8], rw)
        if nn:
            q = os.path.join(a.out, 'slice.txt')
            with open(q + '.part', 'w') as f:
                f.write(slice_txt(nn, a.commit, rw, a.variant))
            os.replace(q + '.part', q)
    else:
        sys.stdout.write(text)
    return 0


if __name__ == '__main__':
    sys.exit(main())
