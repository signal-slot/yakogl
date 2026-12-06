#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""HOST-ONLY tip table and counting not-pass list of three host-deqp runs.

  python3 -I tools/cts/host-gles3-tally.py RUN RUN RUN
        [--tip FILE] [--notpass FILE]
  python3 -I tools/cts/host-gles3-tally.py --part FILE RUN
  python3 -I tools/cts/host-gles3-tally.py --merge PART PART PART
        [--owners RULES]... [--tip FILE] [--notpass FILE]
  python3 -I tools/cts/host-gles3-tally.py --apply-owners NOTPASS RULES...
        --out FILE
  python3 -I tools/cts/host-gles3-tally.py --check-owned NOTPASS
  python3 -I tools/cts/host-gles3-tally.py --selftest

Each RUN is a run directory tools/cts/host-deqp-run.sh wrote (README 2b):
c_*.qpa (a resumed c_NNN.rK.qpa too), all.txt and the commit file
"<sha> <gpu> <module> ...". The three runs must be GPU powervr, vivante and
v3d (one each, read from the commit file) of ONE commit; runs of different
commits are refused. The .qpa parsing is copied from deqp-limits-tally.py
(stdlib only; under -I the script's directory is not on sys.path, so nothing
is imported from it).

Output (a), --tip FILE (default stdout): the per-group table in the format of
docs/es3/host-gles3-tip.tsv: a '# host dEQP-GLES3 (MODULE=m, N cases) at
<commit>, HOST-ONLY: API, compile and refusal verdicts only, render verdicts
meaningless' line, then the tab separated columns
'gpu group pass fail notsupported crash other', rows sorted by gpu (powervr,
v3d, vivante) then group. group = the first two path parts after dEQPGLESn.
(functional.buffer, info.version). pass = Pass; crash = Crash plus a case
that began and was cut off or never began; other = any other status
(QualityWarning, Timeout, ResourceError, ...).

Output (b), --notpass FILE: the counting not-pass list, a '#' header line then
'gpu case status kind message rc owner' (tab separated; rc and owner are left
empty for the triage). kind:
  refusal   a back end or the GL core refused by name ('online shaderc',
            'refused', 'not supported', 'unimplemented'; a NotSupported case)
  gl-error  a wrong GL error ('Got invalid error', 'Unexpected GL error',
            'Texture upload failed: GL_...')
  crash     Crash, or no result in a chunk that died (Incomplete, NotRun)
  compile   'Compile failed', 'Failed to compile'
A Fail whose message matches none of these is a render/value verdict and is
not listed (render verdicts are meaningless on the host); nor are Pass and
QualityWarning.

--part FILE RUN reads ONE run directory (any of the three GPUs) and writes a
text part file, so runs made on different machines can meet in the tree. Line 1
is '# host-gles3-part commit=<sha> gpu=<gpu> module=<m> cases=<n>' (n = the
cases of the run's all.txt and logs, the number the tip header prints). Then
'# section tip' and that GPU's tip rows, then '# section notpass' and its
not-pass rows, with the columns and order of the full outputs (no column
header lines).

--merge PART PART PART reads the three part files (one per GPU) and writes
exactly what the three-run mode writes for the same runs, byte for byte
(--tip and --notpass as above). It refuses (exit 1) parts of different commits
or modules, a missing or repeated GPU, and a malformed file.

--owners RULES (repeatable; with --merge or the three-run mode) fills the rc
and owner columns of the not-pass list from owner rules files, such as
docs/es3/host-gles3-owners.tsv. Line 1 of a rules file is the header
'# host-gles3-owners: gpu<TAB>case_re<TAB>message_re<TAB>rc<TAB>owner<TAB>note';
other lines starting with '#' are comments, blank lines are skipped, and each
rule is those six tab separated columns. gpu is powervr, v3d, vivante or '*'
(any). case_re and message_re are Python re.search patterns over the case and
the message (an empty one matches anything). rc is RC1..RC18 (an RC of
docs/es3-cts-failures.md), G7, 'new' (a cause with no RC) or 'allowed' (a
NotSupported row the ES 3.0 mustpass permits); owner is a plan or issue
reference '#<n>' or '#<n>/#<m>' (any number, e.g. #428, #350/#325),
'host-artefact' (the cause is only the Linux OSAL's missing command stream,
documented in docs/notes/), 'issue:<slug>' (slug [a-z0-9-]+: a new GitHub issue
drafted in a report, before it has a number), 'unowned', or 'none', which goes
with 'allowed' and only with it. The rules
of the files in the order given are tried top to bottom and the first match
wins (put the specific rules first). A row no rule matches is listed on stderr
and the run exits 1 without writing anything.

--apply-owners NOTPASS RULES... --out FILE does the same for one file that is
already written: a not-pass list as --notpass writes it (its '#' and column
header lines are kept), or a part file, whose not-pass section is taken and
written under a not-pass header of the part's commit. rc and owner are
replaced on every row, so the file may already hold an earlier triage.

--check-owned NOTPASS reads a written not-pass list or part file and exits 1,
listing gpu/rc/message counts, if any row's owner is 'unowned' or one of the
closed plans #335, #355, #354, #359, #360, #361, #364 (also inside a
'#a/#b' reference); otherwise it exits 0 and prints the row count by owner.

Exit 0 ok, 1 a refused input (an unmatched row too), 2 a bad command line.
"""
import argparse
import contextlib
import glob
import io
import os
import re
import shutil
import sys
import tempfile
from xml.sax.saxutils import unescape

CASE_RE = re.compile(r'^dEQP-GLES[23]\.functional\.')
BEGIN = re.compile(r'^#beginTestCaseResult (\S+)')
QPA_OPEN = re.compile(r'<TestCaseResult\b[^>]*\bCasePath="([^"]+)"')
RESULT = re.compile(r'<Result\b[^>]*\bStatusCode="([^"]*)"([^>]*)>')
RESULT_END = '</Result>'
END = re.compile(r'^#endTestCaseResult')
TERMINATE = re.compile(r'^#terminateTestCaseResult (\S+)')
ENTITIES = {"&quot;": '"', "&apos;": "'"}

GPUS = ('powervr', 'v3d', 'vivante')
GROUP_RE = re.compile(r'^dEQP-GLES[0-9]+\.([^.]+(?:\.[^.]+)?)')

KINDS = (
    ('compile', re.compile(r'Compile failed|Failed to compile', re.I)),
    ('gl-error', re.compile(r'Got invalid error|Unexpected (?:GL )?error|'
                            r'invalid error|Texture upload failed: GL_|'
                            r'Expected (?:GL )?error|glGetError\(\) returned|'
                            r'\bGL_(?:INVALID|OUT_OF)_[A-Z_]+', re.I)),
    ('refusal', re.compile(r'online shaderc|refused|not supported|unsupported|'
                           r'unimplemented|not implemented', re.I)),
)


class TallyError(Exception):
    """A refused input; main turns it into exit 1."""


def message(msg):
    """One dEQP status message, whole: entities decoded, blank lines and the
    line breaks dropped, the parts joined by ' / ' (a compile refusal names
    the reason on the line after its first). None stays None."""
    if msg is None:
        return None
    parts = [p.strip() for p in unescape(msg, ENTITIES).splitlines() if p.strip()]
    return ' / '.join(parts)


def read_qpa(path, began, res):
    """One .qpa into began (set of cases its logs opened) and res (case ->
    (status, message)). Reads #beginTestCaseResult markers and TestCaseResult
    blocks (either opens the case), a <Result StatusCode="..."> whose text may
    span lines, a self-closed Result, #terminateTestCaseResult inside an open
    result-less block (its status word is the case's result), and a block
    still open at the file's end. A case that began is in began even with no
    Result; the last Result or terminate status of a case wins (a resumed
    chunk's retry)."""
    case = status = msg = None
    in_msg = False

    def close():
        nonlocal case, status, msg
        if case is not None and status is not None:
            res[case] = (status, message(msg))
        case = status = msg = None

    with open(path, encoding='utf-8', errors='replace') as f:
        for line in f:
            line = line.rstrip('\n')
            if in_msg and (QPA_OPEN.search(line) or BEGIN.match(line)
                           or TERMINATE.match(line)):
                in_msg = False   # the Result never closed: the case was cut off
            if in_msg:
                msg += '\n' + line.split(RESULT_END, 1)[0]
                if RESULT_END in line:
                    in_msg = False
                continue
            o, b = QPA_OPEN.search(line), BEGIN.match(line)
            if o or b:
                name = (o or b).group(1)
                if name != case:      # '#beginTestCaseResult X' precedes X's own block
                    close()
                    case, status, msg = name, None, None
                began.add(name)
                continue
            m = RESULT.search(line)
            if m and case is not None:
                status = m.group(1)
                tail = line[m.end():]
                if m.group(2).rstrip().endswith('/'):
                    msg = None                      # <Result ... />: status, no message
                elif RESULT_END in tail:
                    msg = tail.split(RESULT_END, 1)[0]
                else:
                    msg, in_msg = tail, True        # keep the first line: 'Compile failed:'
            t = TERMINATE.match(line)
            if t:
                if case is not None and status is None:
                    status, msg = t.group(1), None
                close()
            elif END.match(line):
                close()
    close()


def load_run(path):
    """One host-deqp run directory into {dir, gpu, module, commit, asked,
    began, res}. A directory without c_*.qpa, or a run with no parsed result,
    is refused: an empty run is not an outcome."""
    run = {'dir': path, 'gpu': None, 'module': None, 'commit': None,
           'asked': None, 'began': set(), 'res': {}}
    if not os.path.isdir(path):
        raise TallyError('no such run directory: %s' % path)
    logs = sorted(glob.glob(os.path.join(path, 'c_*.qpa')))
    if not logs:
        raise TallyError('%s is not a run directory (no c_*.qpa): pass a directory '
                         'tools/cts/host-deqp-run.sh wrote (tools/cts/README.md 2b)' % path)
    cf = os.path.join(path, 'commit')
    if os.path.isfile(cf):
        with open(cf, encoding='utf-8', errors='replace') as f:
            tok = f.readline().split()
        if len(tok) >= 3:
            run['commit'], run['gpu'], run['module'] = tok[0], tok[1], tok[2]
    af = os.path.join(path, 'all.txt')
    if os.path.isfile(af):
        with open(af, encoding='utf-8', errors='replace') as f:
            run['asked'] = [ln.strip() for ln in f if ln.strip() and not ln.startswith('#')]
    for lg in logs:
        read_qpa(lg, run['began'], run['res'])
    if not run['res']:
        raise TallyError('%s: no <Result StatusCode= parsed from %s: an empty run or an '
                         'unreadable log, not an outcome'
                         % (path, ' '.join(os.path.basename(p) for p in logs[:4])))
    return run


def universe(run):
    return set(run['asked'] or ()) | run['began'] | set(run['res'])


def case_status(run, case):
    """Its logged status; the synthetic Incomplete for a case that began and
    was cut off; None for a case its logs do not hold."""
    if case in run['res']:
        return run['res'][case][0]
    return 'Incomplete' if case in run['began'] else None


def group_name(case):
    m = GROUP_RE.match(case)
    return m.group(1) if m else case


def same_commit(a, b):
    return a.startswith(b) or b.startswith(a)


def load_three(paths):
    runs = {}
    for p in paths:
        r = load_run(p)
        if not r['gpu'] or not r['commit']:
            raise TallyError('%s: no commit file ("<sha> <gpu> <module>")' % p)
        if r['gpu'] not in GPUS:
            raise TallyError('%s: gpu %r is not one of %s' % (p, r['gpu'], ' '.join(GPUS)))
        if r['gpu'] in runs:
            raise TallyError('%s: a second run of gpu %s' % (p, r['gpu']))
        runs[r['gpu']] = r
    if sorted(runs) != sorted(GPUS):
        raise TallyError('need one run each of %s, got %s' % (' '.join(GPUS), ' '.join(sorted(runs))))
    first = runs['powervr']
    for g in GPUS:
        if not same_commit(runs[g]['commit'], first['commit']):
            raise TallyError('runs of different commits: powervr %s, %s %s'
                             % (first['commit'], g, runs[g]['commit']))
        if runs[g]['module'] != first['module']:
            raise TallyError('runs of different modules: %s vs %s' % (first['module'], runs[g]['module']))
    return runs


def commit_of(runs):
    return max((runs[g]['commit'] for g in GPUS), key=len)[:12]


def tip_head(module, ncases, commit):
    return ['# host dEQP-GLES3 (MODULE=%s, %d cases) at %s, HOST-ONLY: API, compile and '
            'refusal verdicts only, render verdicts meaningless' % (module, ncases, commit),
            'gpu\tgroup\tpass\tfail\tnotsupported\tcrash\tother']


def tip_rows(run):
    tab = {}
    for c in universe(run):
        st = case_status(run, c) or 'NotRun'
        row = tab.setdefault(group_name(c), [0, 0, 0, 0, 0])
        if st == 'Pass':
            row[0] += 1
        elif st == 'Fail':
            row[1] += 1
        elif st == 'NotSupported':
            row[2] += 1
        elif st in ('Crash', 'Incomplete', 'NotRun'):
            row[3] += 1
        else:
            row[4] += 1
    return ['\t'.join([run['gpu'], grp] + [str(n) for n in tab[grp]]) for grp in sorted(tab)]


def tip_lines(runs):
    first = runs['powervr']
    out = tip_head(first['module'], len(universe(first)), commit_of(runs))
    for g in GPUS:
        out += tip_rows(runs[g])
    return out


def classify(status, msg):
    """The kind of one non-Pass case, or None when it is not counted."""
    if status in ('Crash', 'Incomplete', 'NotRun'):
        return 'crash'
    if status in ('Pass', 'QualityWarning', 'CompatibilityWarning'):
        return None
    for kind, rx in KINDS:
        if rx.search(msg):
            return kind
    if status == 'NotSupported':
        return 'refusal'
    if status in ('Timeout', 'ResourceError', 'InternalError'):
        return 'crash'
    return None


def notpass_head(commit):
    return ['# host dEQP-GLES3 counting not-pass cases at %s, HOST-ONLY: refusals, wrong GL errors, '
            'crashes and compile failures; render verdicts are not listed' % commit,
            'gpu\tcase\tstatus\tkind\tmessage\trc\towner']


def notpass_rows(run):
    out = []
    for c in sorted(universe(run)):
        st = case_status(run, c) or 'NotRun'
        if st == 'Incomplete':
            msg = 'began and was cut off (no <Result StatusCode=)'
        elif st == 'NotRun':
            msg = 'never began'
        else:
            msg = run['res'][c][1] or ''
        kind = classify(st, msg)
        if kind is None:
            continue
        msg = msg.replace('\t', ' ').replace('\n', ' ')
        out.append('\t'.join([run['gpu'], c, st, kind, msg, '', '']))
    return out


def notpass_lines(runs):
    out = notpass_head(commit_of(runs))
    for g in GPUS:
        out += notpass_rows(runs[g])
    return out


PART_MAGIC = '# host-gles3-part'
PART_HEAD = re.compile(r'^# host-gles3-part commit=(\S+) gpu=(\S+) module=(\S+) cases=(\d+)$')


def part_lines(run):
    """The part file of one loaded run."""
    return ['%s commit=%s gpu=%s module=%s cases=%d'
            % (PART_MAGIC, run['commit'], run['gpu'], run['module'], len(universe(run))),
            '# section tip'] + tip_rows(run) + ['# section notpass'] + notpass_rows(run)


def write_part(path, run):
    with open(path, 'w', encoding='utf-8') as f:
        f.write('\n'.join(part_lines(run)) + '\n')


def load_part(path):
    """One part file into {path, commit, gpu, module, cases, tip, notpass};
    anything that is not what part_lines writes is refused."""
    try:
        with open(path, encoding='utf-8') as f:
            text = f.read()
    except (OSError, UnicodeDecodeError) as e:
        raise TallyError('%s: cannot read the part file: %s' % (path, e))
    if not text.endswith('\n'):
        raise TallyError('%s: malformed part file (empty or no final newline)' % path)
    lines = text[:-1].split('\n')
    m = PART_HEAD.match(lines[0])
    if not m:
        raise TallyError('%s: malformed part file (line 1 is not a "%s" header)' % (path, PART_MAGIC))
    part = {'path': path, 'commit': m.group(1), 'gpu': m.group(2), 'module': m.group(3),
            'cases': int(m.group(4))}
    if part['gpu'] not in GPUS:
        raise TallyError('%s: gpu %r is not one of %s' % (path, part['gpu'], ' '.join(GPUS)))
    if len(lines) < 3 or lines[1] != '# section tip' or '# section notpass' not in lines[2:]:
        raise TallyError('%s: malformed part file (sections "# section tip" and '
                         '"# section notpass" expected, in that order)' % path)
    cut = lines.index('# section notpass', 2)
    part['tip'], part['notpass'] = lines[2:cut], lines[cut + 1:]
    if '# section notpass' in part['notpass'] or '# section tip' in part['tip']:
        raise TallyError('%s: malformed part file (a section repeated)' % path)
    for ln in part['tip']:
        f = ln.split('\t')
        if len(f) != 7 or f[0] != part['gpu'] or not all(x.isdigit() for x in f[2:]):
            raise TallyError('%s: malformed tip row: %r' % (path, ln))
    for ln in part['notpass']:
        f = ln.split('\t')
        if len(f) != 7 or f[0] != part['gpu'] or f[5] or f[6]:
            raise TallyError('%s: malformed not-pass row: %r' % (path, ln))
    return part


def merge_parts(paths):
    """(tip lines, not-pass lines) of three part files: what the three-run
    mode gives for the runs the parts came from."""
    parts = {}
    for p in paths:
        pt = load_part(p)
        if pt['gpu'] in parts:
            raise TallyError('%s: a second part of gpu %s (%s has it already)'
                             % (p, pt['gpu'], parts[pt['gpu']]['path']))
        parts[pt['gpu']] = pt
    if sorted(parts) != sorted(GPUS):
        raise TallyError('need one part each of %s, got %s' % (' '.join(GPUS), ' '.join(sorted(parts))))
    first = parts['powervr']
    for g in GPUS:
        if not same_commit(parts[g]['commit'], first['commit']):
            raise TallyError('parts of different commits: powervr %s, %s %s'
                             % (first['commit'], g, parts[g]['commit']))
        if parts[g]['module'] != first['module']:
            raise TallyError('parts of different modules: %s vs %s' % (first['module'], parts[g]['module']))
    commit = max((parts[g]['commit'] for g in GPUS), key=len)[:12]
    tip = tip_head(first['module'], first['cases'], commit)
    notpass = notpass_head(commit)
    for g in GPUS:
        tip += parts[g]['tip']
        notpass += parts[g]['notpass']
    return tip, notpass


RULES_HEAD = '# host-gles3-owners: gpu\tcase_re\tmessage_re\trc\towner\tnote'
RC_RE = re.compile(r'^(?:RC(?:[1-9]|1[0-8])|G7|new|allowed)$')
OWNER_RE = re.compile(r'^(?:#\d+(?:/#\d+)*|host-artefact|issue:[a-z0-9-]+|unowned|none)$')
CLOSED_PLANS = ('#335', '#355', '#354', '#359', '#360', '#361', '#364')


def load_rules(path):
    """One owner rules file into a list of {gpu, case, msg, rc, owner, at};
    a header, column count, gpu, pattern, rc or owner that is not what the
    module docstring says is refused."""
    try:
        with open(path, encoding='utf-8') as f:
            lines = f.read().split('\n')
    except (OSError, UnicodeDecodeError) as e:
        raise TallyError('%s: cannot read the rules file: %s' % (path, e))
    if lines[0] != RULES_HEAD:
        raise TallyError('%s: line 1 is not the rules header %r' % (path, RULES_HEAD))
    rules = []
    for n, ln in enumerate(lines[1:], 2):
        if not ln.strip() or ln.startswith('#'):
            continue
        at = '%s:%d' % (path, n)
        f = ln.split('\t')
        if len(f) != 6:
            raise TallyError('%s: %d columns, 6 expected (gpu case_re message_re rc owner note)'
                             % (at, len(f)))
        gpu, case_re, msg_re, rc, owner = f[:5]
        if gpu != '*' and gpu not in GPUS:
            raise TallyError('%s: gpu %r is not one of %s or *' % (at, gpu, ' '.join(GPUS)))
        if not RC_RE.match(rc):
            raise TallyError('%s: rc %r is not RC1..RC18, G7, new or allowed' % (at, rc))
        if not OWNER_RE.match(owner):
            raise TallyError('%s: owner %r is not #<n>[/#<m>], host-artefact, issue:<slug>, '
                             'unowned or none' % (at, owner))
        if (rc == 'allowed') != (owner == 'none'):
            raise TallyError('%s: rc allowed goes with owner none, and only with it' % at)
        try:
            rx = [re.compile(case_re), re.compile(msg_re)]
        except re.error as e:
            raise TallyError('%s: bad pattern: %s' % (at, e))
        rules.append({'gpu': gpu, 'case': rx[0], 'msg': rx[1], 'rc': rc, 'owner': owner, 'at': at})
    return rules


def apply_owners(lines, rules):
    """(lines with rc and owner filled, unmatched rows) for not-pass lines:
    '#' and column header lines pass through, each row takes the rc and owner
    of the first rule that matches its gpu, case and message."""
    out, unmatched = [], []
    for ln in lines:
        if ln.startswith('#') or ln.startswith('gpu\tcase\t'):
            out.append(ln)
            continue
        f = ln.split('\t')
        if len(f) != 7:
            raise TallyError('malformed not-pass row: %r' % ln)
        for r in rules:
            if r['gpu'] in ('*', f[0]) and r['case'].search(f[1]) and r['msg'].search(f[4]):
                f[5], f[6] = r['rc'], r['owner']
                break
        else:
            f[5] = f[6] = ''
            unmatched.append(ln)
        out.append('\t'.join(f))
    return out, unmatched


def owned(lines, rule_paths):
    """apply_owners over every rules file in order; an unmatched row is
    refused, each one named on stderr."""
    rules = []
    for p in rule_paths:
        rules += load_rules(p)
    out, unmatched = apply_owners(lines, rules)
    if unmatched:
        for ln in unmatched:
            print('host-gles3-tally: no owner rule matches: %s' % ln, file=sys.stderr)
        raise TallyError('%d not-pass row(s) match no rule of %s'
                         % (len(unmatched), ' '.join(rule_paths)))
    return out


def notpass_input(path):
    """The not-pass lines of a not-pass list or of a part file."""
    try:
        with open(path, encoding='utf-8') as f:
            text = f.read()
    except (OSError, UnicodeDecodeError) as e:
        raise TallyError('%s: cannot read the not-pass file: %s' % (path, e))
    if text.startswith(PART_MAGIC):
        part = load_part(path)
        return notpass_head(part['commit'][:12]) + part['notpass']
    if not text.endswith('\n'):
        raise TallyError('%s: malformed not-pass file (empty or no final newline)' % path)
    return text[:-1].split('\n')


def check_owned(lines):
    """(by-owner row counts, {(gpu, rc, message): n} of the rows whose owner
    is 'unowned' or a closed plan) over not-pass lines."""
    by_owner, bad = {}, {}
    for ln in lines:
        if not ln or ln.startswith('#') or ln.startswith('gpu\tcase\t'):
            continue
        f = ln.split('\t')
        if len(f) != 7:
            raise TallyError('not-pass row with %d columns, 7 expected: %s' % (len(f), ln))
        owner = f[6]
        by_owner[owner] = by_owner.get(owner, 0) + 1
        if owner == 'unowned' or any(p in CLOSED_PLANS for p in owner.split('/')):
            k = (f[0], f[5], f[4])
            bad[k] = bad.get(k, 0) + 1
    return by_owner, bad


def selftest():
    tmp = tempfile.mkdtemp(prefix='hostgles3tally.')

    def mk(gpu, sha, blocks, asked):
        d = os.path.join(tmp, gpu + sha)
        os.mkdir(d)
        with open(os.path.join(d, 'commit'), 'w') as f:
            f.write('%s %s gles3\n' % (sha, gpu))
        with open(os.path.join(d, 'all.txt'), 'w') as f:
            f.write('\n'.join(asked) + '\n')
        with open(os.path.join(d, 'c_000.qpa'), 'w') as f:
            for case, status, msg in blocks:
                f.write('#beginTestCaseResult %s\n' % case)
                if status is not None:
                    f.write('<Result StatusCode="%s">%s</Result>\n' % (status, msg))
                    f.write('#endTestCaseResult\n')
        return d

    try:
        P = 'dEQP-GLES3.functional.'
        cases = [P + 'buffer.a', P + 'buffer.b', P + 'shader_api.program_binary.x',
                 P + 'negative_api.y', P + 'fbo.z', P + 'fbo.q', P + 'texture.t',
                 'dEQP-GLES3.info.version', P + 'fbo.multi']
        blocks = [
            (cases[0], 'Pass', ''),
            (cases[1], 'Fail', 'Image comparison failed'),
            (cases[2], 'NotSupported', 'Program binaries not supported'),
            (cases[3], 'Fail', 'Got invalid error: GL_INVALID_ENUM'),
            (cases[4], 'Fail', 'Compile failed:\nFailed to compile shader program'),
            (cases[5], 'Fail', 'online shaderc: the code generator refused this fragment shader'),
            (cases[6], None, ''),   # began, cut off
            (cases[7], 'QualityWarning', 'meh'),
            (cases[8], 'Fail', 'Expected error but got none'),
        ]
        paths = [mk(g, 'abc123def456', blocks, cases) for g in GPUS]
        runs = load_three(paths)
        tip = tip_lines(runs)
        assert tip[0] == ('# host dEQP-GLES3 (MODULE=gles3, 9 cases) at abc123def456, HOST-ONLY: '
                          'API, compile and refusal verdicts only, render verdicts meaningless'), tip[0]
        assert tip[1] == 'gpu\tgroup\tpass\tfail\tnotsupported\tcrash\tother', tip[1]
        assert len(tip) == 2 + 3 * 6, len(tip)
        rows = [ln.split('\t') for ln in tip[2:]]
        assert [r[0] for r in rows] == ['powervr'] * 6 + ['v3d'] * 6 + ['vivante'] * 6
        want = {'functional.buffer': '1 1 0 0 0', 'functional.shader_api': '0 0 1 0 0',
                'functional.negative_api': '0 1 0 0 0', 'functional.fbo': '0 3 0 0 0',
                'functional.texture': '0 0 0 1 0', 'info.version': '0 0 0 0 1'}
        for r in rows[:6]:
            assert ' '.join(r[2:]) == want[r[1]], r
        assert [r[1] for r in rows[:6]] == sorted(want)
        body = [ln.split('\t') for ln in notpass_lines(runs)[2:]]
        assert notpass_lines(runs)[1] == 'gpu\tcase\tstatus\tkind\tmessage\trc\towner'
        assert len(body) == 6 * 3, len(body)
        kinds = {r[1]: r[3] for r in body if r[0] == 'v3d'}
        assert kinds == {cases[2]: 'refusal', cases[3]: 'gl-error', cases[4]: 'compile',
                         cases[5]: 'refusal', cases[6]: 'crash', cases[8]: 'gl-error'}, kinds
        assert all(len(r) == 7 and r[5] == '' and r[6] == '' for r in body)
        msgs = {r[1]: r[4] for r in body if r[0] == 'v3d'}
        assert msgs[cases[4]] == 'Compile failed: / Failed to compile shader program', msgs
        # part + merge == the three-run output, byte for byte
        pf = []
        for g, p in zip(GPUS, paths):
            pf.append(os.path.join(tmp, 'part.' + g))
            write_part(pf[-1], load_run(p))
        mt, mn = merge_parts(pf)
        assert mt == tip and mn == notpass_lines(runs), 'merge differs from the three-run output'
        assert merge_parts(pf[::-1])[0] == tip, 'merge depends on the argument order'
        with open(pf[0]) as f:
            hdr = f.readline().rstrip('\n')
        assert hdr == '# host-gles3-part commit=abc123def456 gpu=powervr module=gles3 cases=9', hdr

        def refused(files, what):
            try:
                merge_parts(files)
            except TallyError:
                return
            raise AssertionError('merge accepted ' + what)

        def variant(name, fn):
            out = os.path.join(tmp, name)
            with open(pf[1]) as f:
                text = f.read()
            with open(out, 'w') as f:
                f.write(fn(text))
            return out

        other = os.path.join(tmp, 'part.other')
        odir = mk('v3d', 'fff000fff000', blocks, cases)
        write_part(other, load_run(odir))
        refused([pf[0], pf[1], other], 'different commits')
        refused([pf[0], variant('mod', lambda t: t.replace('module=gles3', 'module=gles2')), pf[2]],
                'different modules')
        refused(pf[:2], 'two parts')
        refused([pf[0], pf[1], pf[1]], 'a repeated gpu')
        refused([pf[0], pf[1], os.path.join(tmp, 'nonesuch')], 'a missing file')
        for name, fn in (('empty', lambda t: ''),
                         ('nohdr', lambda t: t.split('\n', 1)[1]),
                         ('nosec', lambda t: t.replace('# section notpass\n', '')),
                         ('swapped', lambda t: t.replace('# section tip', '# section X', 1)),
                         ('nonl', lambda t: t.rstrip('\n')),
                         ('cols', lambda t: t.replace('\tfunctional.', '\tx\tfunctional.', 1)),
                         ('num', lambda t: t.replace('\tfunctional.buffer\t', '\tfunctional.buffer\tz', 1)),
                         ('gpu', lambda t: t.replace('gpu=v3d', 'gpu=foo', 1))):
            refused([pf[0], variant(name, fn), pf[2]], 'a malformed part (%s)' % name)
        # owner rules: the first match wins, a gpu rule beside a '*' one,
        # an unmatched row exits 1 and writes nothing
        def rules_file(name, rules, head=RULES_HEAD):
            p = os.path.join(tmp, name)
            with open(p, 'w') as f:
                f.write(head + '\n# a comment\n\n' + ''.join('\t'.join(r) + '\n' for r in rules))
            return p

        rl = rules_file('owners', [
            ('v3d', r'\.negative_api\.', '', 'new', '#364', 'the gpu rule, before the * one'),
            ('*', r'\.negative_api\.', 'invalid error', 'RC10', '#359', ''),
            ('*', r'\.shader_api\.program_binary\.', '', 'G7', '#364', ''),
            ('*', '', 'online shaderc', 'RC13', 'unowned', 'first of the two rules fbo.q matches'),
            ('*', r'\.fbo\.', '', 'RC17', '#354', ''),
        ])
        rest = rules_file('rest', [('*', r'\.texture\.', '', 'allowed', 'none', '')])
        want = {'negative_api.y': ('RC10', '#359'), 'shader_api.program_binary.x': ('G7', '#364'),
                'fbo.q': ('RC13', 'unowned'), 'fbo.z': ('RC17', '#354'), 'fbo.multi': ('RC17', '#354'),
                'texture.t': ('allowed', 'none')}
        got = owned(mn, [rl, rest])
        assert got[:2] == mn[:2], got[:2]
        for r in (ln.split('\t') for ln in got[2:]):
            w = ('new', '#364') if r[0] == 'v3d' and 'negative_api' in r[1] else want[r[1][len(P):]]
            assert tuple(r[5:]) == w, r
        out = os.path.join(tmp, 'owned')
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            rc = main(['--merge'] + pf + ['--owners', rl, '--notpass', out, '--tip', out + '.tip'])
        assert rc == 1, rc
        assert not os.path.exists(out) and not os.path.exists(out + '.tip'), 'an unmatched run wrote'
        assert err.getvalue().count('no owner rule matches: ') == 3, err.getvalue()
        assert all(P + 'texture.t\t' in ln for ln in err.getvalue().splitlines()[:3]), err.getvalue()
        assert main(['--merge'] + pf + ['--owners', rl, '--owners', rest, '--notpass', out,
                     '--tip', out + '.tip']) == 0
        with open(out) as f:
            assert f.read() == '\n'.join(got) + '\n', 'merge --owners differs from owned()'
        np = os.path.join(tmp, 'notpass')
        with open(np, 'w') as f:
            f.write('\n'.join(mn) + '\n')
        assert main(['--apply-owners', np, rl, rest, '--out', out]) == 0
        with open(out) as f:
            assert f.read() == '\n'.join(got) + '\n', '--apply-owners differs from owned()'
        assert main(['--apply-owners', out, rl, rest, '--out', out + '.2']) == 0
        with open(out + '.2') as f:
            assert f.read() == '\n'.join(got) + '\n', 'a second triage is not the same'
        assert main(['--apply-owners', pf[1], rl, rest, '--out', out]) == 0
        with open(out) as f:
            assert f.read().split('\n')[2:-1] == [ln for ln in got if ln.startswith('v3d\t')]
        os.remove(out)
        with contextlib.redirect_stderr(io.StringIO()):
            assert main(['--apply-owners', np, rl, '--out', out]) == 1
        assert not os.path.exists(out), 'an unmatched --apply-owners wrote'
        for name, rules, head in (
                ('head', [], '# host-gles3-owners'),
                ('rc', [('*', '', '', 'RC19', 'unowned', '')], RULES_HEAD),
                ('owner', [('*', '', '', 'new', 'bogus', '')], RULES_HEAD),
                ('none', [('*', '', '', 'new', 'none', '')], RULES_HEAD),
                ('allowed', [('*', '', '', 'allowed', 'unowned', '')], RULES_HEAD),
                ('gpu', [('mali', '', '', 'new', 'unowned', '')], RULES_HEAD),
                ('cols', [('*', '', '', 'new', 'unowned')], RULES_HEAD),
                ('re', [('*', '(', '', 'new', 'unowned', '')], RULES_HEAD)):
            try:
                load_rules(rules_file('bad.' + name, rules, head))
                raise AssertionError('a bad rules file accepted (%s)' % name)
            except TallyError:
                pass
        for good in ('#428', '#350/#325', '#1', 'host-artefact', 'issue:v3d-oom-2',
                     'unowned'):
            load_rules(rules_file('ok.' + good.replace(':', '_').replace('/', '_'),
                                  [('*', '', '', 'new', good, '')], RULES_HEAD))
        load_rules(rules_file('ok.none', [('*', '', '', 'allowed', 'none', '')], RULES_HEAD))
        for badown in ('#', '428', '#4/', '#4/5', 'issue:', 'issue:A_b', 'Host-artefact',
                       'host-artefact/#4', '#4 '):
            try:
                load_rules(rules_file('bad.o', [('*', '', '', 'new', badown, '')], RULES_HEAD))
                raise AssertionError('owner %r accepted' % badown)
            except TallyError:
                pass
        try:
            load_rules(rules_file('bad.a', [('*', '', '', 'allowed', '#428', '')], RULES_HEAD))
            raise AssertionError('allowed with a plan accepted')
        except TallyError:
            pass
        row = 'v3d\tdEQP-GLES3.x.%d\tNotSupported\tcount\tmsg\tnew\t%s'
        hd = ['# h', 'gpu\tcase\tstatus\tkind\tmessage\trc\towner']
        okf = os.path.join(tmp, 'owned.ok')
        with open(okf, 'w') as f:
            f.write('\n'.join(hd + [row % (1, '#428'), row % (2, '#428'), row % (3, 'host-artefact'),
                                    row % (4, '#350/#325'), row % (5, 'issue:foo')]) + '\n')
        assert check_owned(notpass_input(okf))[0] == {'#428': 2, 'host-artefact': 1,
                                                     '#350/#325': 1, 'issue:foo': 1}
        assert main(['--check-owned', okf]) == 0
        for badown in ('unowned', '#359', '#335/#355', '#428/#364'):
            bf = os.path.join(tmp, 'owned.bad')
            with open(bf, 'w') as f:
                f.write('\n'.join(hd + [row % (1, '#428'), row % (2, badown)]) + '\n')
            assert check_owned(notpass_input(bf))[1] == {('v3d', 'new', 'msg'): 1}, badown
            assert main(['--check-owned', bf]) == 1, badown
        bad = [paths[0], paths[2], odir]
        try:
            load_three(bad)
            raise AssertionError('different commits accepted')
        except TallyError as e:
            assert 'different commits' in str(e), e
        try:
            load_three(paths[:2])
            raise AssertionError('two runs accepted')
        except TallyError:
            pass
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    print('selftest ok')


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('runs', nargs='*', help='the three run directories (powervr, vivante, v3d)')
    ap.add_argument('--tip', help='write the tip table here (default stdout)')
    ap.add_argument('--notpass', help='write the counting not-pass list here')
    ap.add_argument('--part', nargs=2, metavar=('FILE', 'RUN'),
                    help='write the part file of ONE run directory')
    ap.add_argument('--merge', nargs=3, metavar='PART', help='merge the three part files')
    ap.add_argument('--owners', action='append', default=[], metavar='RULES',
                    help='fill rc and owner of the not-pass list from this rules file (repeatable)')
    ap.add_argument('--apply-owners', nargs='+', metavar='FILE',
                    help='NOTPASS RULES...: fill rc and owner of a written not-pass list or part file')
    ap.add_argument('--out', help='where --apply-owners writes')
    ap.add_argument('--check-owned', metavar='NOTPASS',
                    help='exit 1 if a row of this not-pass list is unowned or owned by a closed plan')
    ap.add_argument('--selftest', action='store_true')
    a = ap.parse_args(argv)
    if a.selftest:
        selftest()
        return 0
    if a.check_owned:
        if a.runs or a.part or a.merge or a.tip or a.notpass or a.owners or a.apply_owners or a.out:
            ap.error('--check-owned takes NOTPASS only')
        try:
            by_owner, bad = check_owned(notpass_input(a.check_owned))
        except TallyError as e:
            print('host-gles3-tally: %s' % e, file=sys.stderr)
            return 1
        if bad:
            print('host-gles3-tally: %d row(s) unowned or owned by a closed plan:'
                  % sum(bad.values()), file=sys.stderr)
            for (gpu, rc, msg), n in sorted(bad.items(), key=lambda kv: (-kv[1], kv[0])):
                print('%6d  %s  %s  %s' % (n, gpu, rc, msg), file=sys.stderr)
            return 1
        for o, n in sorted(by_owner.items()):
            print('%6d  %s' % (n, o))
        return 0
    if a.apply_owners:
        if a.runs or a.part or a.merge or a.tip or a.notpass or a.owners:
            ap.error('--apply-owners takes NOTPASS RULES... --out FILE only')
        if len(a.apply_owners) < 2 or not a.out:
            ap.error('--apply-owners needs NOTPASS, at least one RULES file and --out FILE')
        try:
            out = owned(notpass_input(a.apply_owners[0]), a.apply_owners[1:])
        except TallyError as e:
            print('host-gles3-tally: %s' % e, file=sys.stderr)
            return 1
        with open(a.out, 'w', encoding='utf-8') as f:
            f.write('\n'.join(out) + '\n')
        return 0
    if a.out:
        ap.error('--out goes with --apply-owners')
    if a.part:
        if a.runs or a.merge or a.tip or a.notpass or a.owners:
            ap.error('--part takes FILE RUN only')
        try:
            run = load_run(a.part[1])
            if not run['gpu'] or not run['commit']:
                raise TallyError('%s: no commit file ("<sha> <gpu> <module>")' % a.part[1])
            if run['gpu'] not in GPUS:
                raise TallyError('%s: gpu %r is not one of %s' % (a.part[1], run['gpu'], ' '.join(GPUS)))
        except TallyError as e:
            print('host-gles3-tally: %s' % e, file=sys.stderr)
            return 1
        write_part(a.part[0], run)
        return 0
    try:
        if a.merge:
            if a.runs:
                ap.error('--merge takes the three part files only')
            tipl, npl = merge_parts(a.merge)
        else:
            if len(a.runs) != 3:
                ap.error('give exactly three run directories')
            runs = load_three(a.runs)
            tipl, npl = tip_lines(runs), notpass_lines(runs)
        if a.owners:
            npl = owned(npl, a.owners)
    except TallyError as e:
        print('host-gles3-tally: %s' % e, file=sys.stderr)
        return 1
    tip = '\n'.join(tipl) + '\n'
    if a.tip:
        with open(a.tip, 'w', encoding='utf-8') as f:
            f.write(tip)
    else:
        sys.stdout.write(tip)
    if a.notpass:
        with open(a.notpass, 'w', encoding='utf-8') as f:
            f.write('\n'.join(npl) + '\n')
    return 0


if __name__ == '__main__':
    sys.exit(main())
