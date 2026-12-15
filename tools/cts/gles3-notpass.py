#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-row: row: tools   gles3-notpass.py --self-test (the not-pass TSV reproduced from fixtures)
# gate-row: run: no_board_env python3 -I tools/cts/gles3-notpass.py --self-test
# gate-row: reads: tools/cts/am62p-gles3-merge.py tools/cts/check-gles3-tree.py
# gate-row:   tools/cts/deqp-uart-tally.py tools/cts/testdata/gles3-notpass-pi4/**
# gate-row:   tools/cts/testdata/gles3-notpass/**
"""Write a dEQP-GLES3 not-pass TSV (a session's working list; the tree keeps its slices).

  gles3-notpass.py [--commit SHA] [--board NAME] [--date RUN]
                   [--mustpass FILE] [-o OUT] SOURCE...
  gles3-notpass.py --pi4 [--mustpass FILE] [--tree FILE] [-o OUT] SESSION_DIR...
  gles3-notpass.py --splice OLD.tsv --rows AA-BB[,CC-DD] [--tree FILE]
                   [--commit SHA] [--date RUN] [--mustpass FILE] [-o OUT] SOURCE...
  gles3-notpass.py --self-test

A SOURCE is read whole, in the order given:
  <dir>       its cases.tsv, if present, then the *.qpa at its top, sorted.
              A directory named like a tree slice
              (<date>-am62p-gles3-<sha8>-rowsAA-BB/, tools/cts/log/) is
              checked as am62p-gles3-merge.py checks one (README.md 'commit:'
              line equal to the name) and its sha8 is the build, unless
              --commit names one. A directory from which no case could be
              read is an error, not an empty source.
  *.qpa       a dEQP log: <TestCaseResult CasePath="..."> blocks with a
              <Result StatusCode="...">, plus the console markers
              #beginTestCaseResult / #terminateTestCaseResult <Status> /
              #endTestCaseResult (the same reading as tools/cts/tree-diff.py:
              a block that closes without a Result — case cut off, board
              reset — records nothing, so the case is NoResult unless
              another source reported it).
  other file  per-case statuses, one per line: <case> TAB <status>
              [TAB <first message line>], the cases.tsv form of the tree's
              slices, e.g. the merged statuses of several slices. '#'
              comments. A status of NoResult is allowed here: it records
              the case as not having run.

A case twice with two different statuses (in one source or across two) is
an error, as in am62p-gles3-merge.py; twice with the same status keeps the
later line's message. Statuses are normalised with am62p-gles3-merge.py's
own norm() (imported from that file, not restated): CompatibilityWarning
counts as QualityWarning and any other non-Pass word (Crash, InternalError,
ResourceError, Timeout) counts as Fail, so the TSV holds exactly the
outcomes Fail, NotSupported, QualityWarning and NoResult — the same run
gives the same TSV whichever of the two tools wrote it.

What differs from am62p-gles3-merge.py: that tool is the tree's merge gate
— slice dirs only, README commit mandatory, totals and a --against delta.
This one is the writer for runs that are not slice dirs (the qpa logs of one
board session or of tools/cts/host-deqp-run.sh --gpu=pvr) and for a merged
status table, and its header names the run date, which merge's lacks.
--commit is mandatory unless a source directory names the build.

--pi4 writes the Pi 4 not-pass rows of session directories instead: every
SESSION_DIR (tools/cts/log/<date>-pi4-gles3-<sha8>-rowsAA-BB/) holds a
README.md with a 'commit' line and one <LABEL>.console.txt per image run
(the UART consoles of tools/cts/pi4-deqp-images.sh). All directories must
name one commit (a sha8 and the full sha of it agree; anything else is
refused, naming both commits and directories), and an image in two
directories is refused. The rows are "<LABEL>.console.txt:<Status> <case>",
sorted by case name, for every mustpass case of the image's tree line
(tools/cts/pi4-gles3-tree.txt, --tree) that is not Pass: the raw status
word, or NoResult for a case without a result line. The header names the
commit, the images run out of the tree's images and the images not run.
A console whose label the tree no longer has because the image was
re-split after the run (S32c into S32c1..S32c4: every tree label that is
the console's label plus a letter or a number) is read over the union of
its parts' lines under the label it ran as; the parts count as not run,
and a part with a console of its own beside it is refused.

--splice replaces the rows of OLD.tsv (the committed not-pass TSV, 3 columns
or more) that belong to some tree rows by the rows the SOURCEs give for those
rows, and keeps OLD's line for every other case, with any column after the
message (a cause-family column) untouched; new lines get an empty value in
such columns. A mustpass case belongs to the row of --tree (default
tools/cts/am62p-gles3-tree.txt, rows counted from 0 as board.sh tree does)
whose filter matches it: the table is read and each filter turned into a
regex by check-gles3-tree.py's own read_table() and row_regex() (imported,
not restated; a case matching two rows is refused). --rows lists the rows
that were run, AA-BB or one number, comma separated. Of those rows, a case
the SOURCEs do not report is NoResult; a reported case that belongs to
another row is an error (a slice of the wrong rows overwrites nothing). Rows
come out in mustpass order. The header gives, per row range, the build and
the run date the range comes from, one line each:
    # rows 0-10: build abcdef12, run 2026-11-21
OLD's own header lines are merged: its ranges lose the rows just replaced (a
range may split), and an OLD with only the one-line form 'build X, run Y:'
counts as covering every row of the tree. Build and date are --commit (or
the slice directory's) and --date.

Re-split rows (a board session reran part of a row, or the generator made
more rows than the table OLD was spliced against): --tree is the new table,
--resplit 22=3 says base row 22 is now three tree rows (22a-22c, following
each other), --rows counts the new table's rows, and the header keeps counting
base rows, naming the re-split ones and joining the dates of one build:
    # rows 0-45 (22 re-split as 22a-22c): build abcdef12, run 2026-11-22/25
(OLD's header names them too, so --resplit is needed once.) With re-split
rows the SOURCEs are read in the order given and a later one overrides an
earlier one for a case both report (a rerun is newer); a case of a re-split
row that no SOURCE reports keeps OLD's line (or its Pass) instead of
becoming NoResult; one build per row: parts of a re-split row on another
build than its other parts are refused. A table with no re-split row is
spliced and headed exactly as before.

stdout (or -o OUT): the header naming the build, the board and the run date,
then every mustpass case (tools/cts/gles3-mustpass.txt) that is not Pass, in
mustpass order, tab separated: <outcome> <case> <first message line>. A
NoResult has an empty message and a Fail with no message shows the raw
status word. stderr: the totals.
Exit 1 on any refusal, including sources from which nothing was read.
"""
import argparse
import datetime
import glob
import os
import re
import subprocess
import sys
from importlib.util import module_from_spec, spec_from_file_location
from xml.sax.saxutils import unescape

HERE = os.path.dirname(os.path.abspath(__file__))
BOARD = "TI AM62P (Verdin, PowerVR)"
COUNTED = ("Pass", "Fail", "NotSupported", "QualityWarning", "NoResult")


class NotpassError(Exception):
    """A refused input; main turns it into exit 1."""


def _merge_tool():
    path = os.path.join(HERE, "am62p-gles3-merge.py")
    if not os.path.isfile(path):
        sys.exit("gles3-notpass: %s not found: statuses must be normalised exactly "
                 "as the tree's merge tool normalises them" % path)
    spec = spec_from_file_location("am62p_gles3_merge", path)
    mod = module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


MERGE = _merge_tool()


def _merge_refused(msg):
    # merge's slice_commit reports through module-level die(); turn that
    # into our own exception instead of letting it exit for us.
    raise NotpassError(msg)


MERGE.die = _merge_refused

QPA_OPEN = re.compile(r"<TestCaseResult\b[^>]*\bCasePath=\"([^\"]+)\"")
BEGIN = re.compile(r"^#beginTestCaseResult (\S+)")
END = re.compile(r"^#endTestCaseResult")
TERMINATE = re.compile(r"^#terminateTestCaseResult (\S+)")
CLOSE = re.compile(r"</TestCaseResult>")
RESULT = re.compile(r"<Result\b[^>]*\bStatusCode=\"([^\"]*)\"([^>]*)>")
RESULT_END = "</Result>"


def first_line(text):
    """The first non-blank line of a dEQP message, entities decoded (dEQP
    escapes quotes in messages as &quot; / &apos;, cts-refusals.py's
    lesson: a pattern that stops at & captures nothing; and saxutils
    unescapes only &amp; &lt; &gt; unless the quote entities are named)."""
    entities = {"&quot;": '"', "&apos;": "'"}
    for line in unescape(text or "", entities).splitlines():
        line = line.strip()
        if line:
            return line
    return ""


def record(into, case, status, msg, src):
    """One reported status. merge's rule: a case twice with different raw
    statuses is an error; the same status again keeps the later message."""
    old = into.get(case)
    if old is not None and old[0] != status:
        raise NotpassError("%s: %s is %s here and %s in %s" % (src, case, status, old[0], old[2]))
    into[case] = (status, msg, src)


def read_qpa(path, into):
    """The TestCaseResult blocks and #terminateTestCaseResult markers of one
    .qpa, the per-case reading of tools/cts/tree-diff.py, keeping the first
    message line too. Returns the number of records."""
    n = 0
    case = status = msg = None
    in_msg = False
    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            line = line.rstrip("\n")
            if in_msg and (QPA_OPEN.search(line) or BEGIN.match(line) or TERMINATE.match(line)):
                in_msg = False   # the Result never closed: the case was cut off
            if in_msg:
                if RESULT_END in line:
                    msg += line.split(RESULT_END, 1)[0]
                    in_msg = False
                else:
                    msg += line
                continue
            o, b = QPA_OPEN.search(line), BEGIN.match(line)
            if o or b:
                name = (o or b).group(1)
                if name != case:      # "#beginTestCaseResult X" precedes X's own block
                    case, status, msg = name, None, None   # an unclosed block is no result
            m = RESULT.search(line)
            if m and case is not None:
                status = m.group(1)
                tail = line[m.end():]
                if m.group(2).rstrip().endswith("/"):
                    msg = None                       # <Result ... />: a status, no message
                elif RESULT_END in tail:
                    msg = tail.split(RESULT_END, 1)[0]
                else:
                    msg, in_msg = "", True
            t = TERMINATE.match(line)
            if t:
                if case is None:
                    raise NotpassError("%s: '#terminateTestCaseResult' with no case open" % path)
                record(into, case, t.group(1), first_line(msg), path)
                n += 1
                case = status = msg = None
            elif CLOSE.search(line) or END.match(line):
                if case is not None and status is not None:
                    record(into, case, status, first_line(msg), path)
                    n += 1
                if END.match(line):
                    case = status = msg = None
    return n


def read_statuses(path, into):
    """<case> TAB <status> [TAB <message>] lines, the cases.tsv form of the
    tree's slices (merge's read_cases, our own refusal text)."""
    n = 0
    with open(path, encoding="utf-8", errors="replace") as f:
        for k, line in enumerate(f, 1):
            line = line.rstrip("\n")
            if not line or line.startswith("#"):
                continue
            p = line.split("\t")
            if len(p) < 2 or len(p) > 3 or not p[0] or not p[1]:
                raise NotpassError("%s:%d: not <case> TAB <status> [TAB <message>]: %r"
                                   % (path, k, line))
            if p[1].startswith("dEQP-") and p[0] in COUNTED:
                raise NotpassError("%s:%d: outcome first? this reads <case> TAB <status>, "
                                   "the form of the slices, not the not-pass TSV" % (path, k))
            record(into, p[0], p[1], p[2] if len(p) == 3 else "", "%s:%d" % (path, k))
            n += 1
    return n


def read_dir(d, into):
    """cases.tsv of a tree slice (or of any run that keeps one), plus the
    *.qpa at the top of the directory. Nothing readable is an error: an
    empty result here would silently print a TSV of only NoResult."""
    n = 0
    cases = os.path.join(d, "cases.tsv")
    if os.path.isfile(cases):
        n += read_statuses(cases, into)
    for f in sorted(glob.glob(os.path.join(d, "*.qpa"))):
        n += read_qpa(f, into)
    if n == 0:
        raise NotpassError("%s: neither cases.tsv nor *.qpa recorded a case" % d)
    return n


def collect(paths, into):
    """Read every source into into ({}); return the set of commits the
    source directories named."""
    commits = set()
    for p in paths:
        if os.path.isdir(p):
            if MERGE.SLICE.match(os.path.basename(os.path.normpath(p))):
                commits.add(MERGE.slice_commit(p))
            read_dir(p, into)
        elif os.path.isfile(p):
            if p.endswith(".qpa"):
                read_qpa(p, into)
            else:
                read_statuses(p, into)
        else:
            raise NotpassError("no such file or directory: %s" % p)
    return commits


def resolve_commit(given, commits):
    if given:
        if commits and given not in commits:
            raise NotpassError("--commit %s, but the slices name %s"
                               % (given, ", ".join(sorted(commits))))
        return given
    if len(commits) > 1:
        raise NotpassError("the sources name different commits: %s" % ", ".join(sorted(commits)))
    if not commits:
        raise NotpassError("--commit is required: no source names the build")
    return commits.pop()


def slice_header(path):
    """(lo, hi, build, run) of a not-pass slice TSV (one '# rows AA-BB: build
    X, run Y' line, outcome-first lines), None for any other file."""
    if not os.path.isfile(path) or path.endswith(".qpa"):
        return None
    found = []
    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            if not line.startswith("#"):
                break
            m = RANGE_LINE.match(line.rstrip("\n"))
            if m:
                found.append(m)
    if not found:
        return None
    if len(found) > 1 or found[0].group(3):
        raise NotpassError("%s: a slice names one plain row range, not %d range line(s) or a re-split row"
                           % (path, len(found)))
    m = found[0]
    return int(m.group(1)), int(m.group(2)), m.group(4), m.group(5)


def read_notpass_slice(path, hdr, owner, mustpass, into):
    """A not-pass slice lists only what did not pass: every mustpass case of
    its rows it does not list is a Pass, one it lists is that outcome."""
    lo, hi = hdr[:2]
    listed = set()
    with open(path, encoding="utf-8", errors="replace") as f:
        for k, line in enumerate(f, 1):
            line = line.rstrip("\n")
            if not line.strip() or line.startswith("#"):
                continue
            p = line.split("\t")
            if len(p) < 3 or p[0] not in COUNTED or p[0] == "Pass" or not p[1].startswith("dEQP-"):
                raise NotpassError("%s:%d: not <outcome> TAB <case> TAB <message>: %r" % (path, k, line))
            if not lo <= owner.get(p[1], -1) <= hi:
                raise NotpassError("%s:%d: %s is not a case of its rows %d-%d" % (path, k, p[1], lo, hi))
            record(into, p[1], p[0], p[2], "%s:%d" % (path, k))
            listed.add(p[1])
    for c in mustpass:
        if lo <= owner.get(c, -1) <= hi and c not in listed:
            record(into, c, "Pass", "", path)


def slice_rows(slices):
    """The row spec of slices [(path, (lo, hi, build, run))], disjoint: an
    overlap is refused, naming both files."""
    seen = {}
    for path, (lo, hi, _, _) in slices:
        for r in range(lo, hi + 1):
            if r in seen:
                raise NotpassError("rows overlap: row %d is in %s and in %s" % (r, seen[r], path))
            seen[r] = path
    out = []
    for r in sorted(seen):
        if out and out[-1][1] == r - 1:
            out[-1][1] = r
        else:
            out.append([r, r])
    return ",".join("%d-%d" % tuple(x) for x in out), set(seen)


def read_mustpass(path):
    with open(path, encoding="utf-8") as f:
        return [l.strip() for l in f if l.strip() and not l.startswith("#")]


def render(results, mustpass, commit, board, date):
    """The TSV text and its outcome counts (merge's rules for the raw
    status: norm() to the outcome, and a Fail with no message shows the
    raw status word)."""
    count = dict.fromkeys(COUNTED, 0)
    out = ["# SPDX-License-Identifier: Apache-2.0\n"
           "# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n"
           "# dEQP-GLES3 on the %s, build %s, run %s: every mustpass case\n"
           "# (tools/cts/gles3-mustpass.txt) whose result is not Pass. One case per line, tab separated:\n"
           "# <outcome> <case> <first message line>. NoResult: the case never ran\n"
           "# (no status in any source).\n" % (board, commit, date)]
    for case in mustpass:
        s = results.get(case)
        if s is None:
            outcome, msg = "NoResult", ""
        else:
            raw = s[0]
            outcome = "NoResult" if raw == "NoResult" else MERGE.norm(raw)
            msg = "" if outcome == "NoResult" else (s[1] or (raw if outcome == "Fail" else ""))
        count[outcome] += 1
        if outcome != "Pass":
            out.append("%s\t%s\t%s\n" % (outcome, case, msg))
    return "".join(out), count


COMMIT_LINE = re.compile(r"^\W*commit\W*\s*([0-9a-fA-F]{7,40})\b", re.I)


def session_commit(d):
    """The commit a Pi 4 session directory's README.md names ('commit: <sha>')."""
    readme = os.path.join(d, "README.md")
    if not os.path.isfile(readme):
        raise NotpassError("%s: no README.md (its 'commit' line names the build)" % d)
    with open(readme, encoding="utf-8", errors="replace") as f:
        for line in f:
            m = COMMIT_LINE.match(line)
            if m:
                return m.group(1).lower()
    raise NotpassError("%s: README.md has no 'commit: <sha>' line" % readme)


def pi4_commit(dirs):
    """The one commit of all session directories; refuse two. A short sha
    and the long one that starts with it are the same commit (the longer
    is kept)."""
    seen = []   # (commit, first dir)
    for d in dirs:
        c = session_commit(d)
        for i, (o, od) in enumerate(seen):
            if o.startswith(c) or c.startswith(o):
                if len(c) > len(o):
                    seen[i] = (c, od)
                break
        else:
            seen.append((c, d))
    if len(seen) > 1:
        raise NotpassError("the session directories name different commits: %s"
                           % "; ".join("%s (%s)" % (c, d) for c, d in seen))
    return seen[0][0]


def read_tree(path):
    """[(label, [case filter patterns])] of the pi4-gles3-tree.txt images."""
    images, label = [], None
    with open(path, encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            m = re.match(r"# image (\S+):", line)
            if m:
                label = m.group(1)
            elif line and not line.startswith("#") and label:
                images.append((label, line.split(",")))
                label = None
    return images


def uart_tally():
    path = os.path.join(HERE, "deqp-uart-tally.py")
    spec = spec_from_file_location("deqp_uart_tally", path)
    mod = module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def pi4_rows(dirs, mustpass, tree):
    """(header+rows text, run labels, stopped labels) for the session dirs."""
    commit = pi4_commit(dirs)
    tally = uart_tally()
    filters = dict(tree)
    got, where, parts = {}, {}, {}
    for d in dirs:
        consoles = sorted(glob.glob(os.path.join(d, "*.console.txt")))
        if not consoles:
            raise NotpassError("%s: no <LABEL>.console.txt" % d)
        for c in consoles:
            label = os.path.basename(c)[:-len(".console.txt")]
            if label not in filters:
                split = [l for l, _ in tree if re.fullmatch(re.escape(label) + r"(?:[a-z]|[0-9]+)", l)]
                if not split:
                    raise NotpassError("%s: image %s is not in the tree" % (c, label))
                parts[label] = split
            if label in got:
                raise NotpassError("image %s is in both %s and %s" % (label, where[label], d))
            with open(c, encoding="utf-8", errors="replace") as f:
                got[label] = tally.scan(f.read())["got"]
            where[label] = d
    # A console whose label the tree no longer has (S32c re-split into S32c1..4,
    # T14a cut into T14a1, T14aa...) is superseded when every case it ran
    # belongs to a label the tree has that ran: those labels count the cases
    # and the old console is skipped, with a note.
    ran = [tally.filter_regex(f) for l, f in tree if l in got]
    for label in sorted(parts):
        if got[label] and all(any(r.match(case) for r in ran) for case in got[label]):
            sys.stderr.write("gles3-notpass: note: %s (%s) is skipped: the tree no longer has it and "
                             "every case it ran is counted under a label of the tree that ran\n"
                             % (label, os.path.basename(os.path.normpath(where[label]))))
            del got[label], where[label], parts[label]
            continue
        # a part that ran and holds none of this console's cases is a later cut, not a re-split of it
        mine = [l for l in parts[label] if l not in got
                or any(tally.filter_regex(filters[l]).match(case) for case in got[label])]
        parts[label] = mine
    for parent, split in parts.items():
        twice = [l for l in split if l in got]
        if twice:
            raise NotpassError("image %s ran both as %s (%s) and re-split as %s (%s)"
                               % (twice[0], parent, where[parent], twice[0], where[twice[0]]))
        filters[parent] = [p for l in split for p in filters[l]]
    order, seen = [], set()   # the tree's order; a re-split parent at its first part
    for label, _ in tree:
        owner = next((p for p, split in parts.items() if label in split), label)
        if owner in got and owner not in seen:
            order.append(owner)
            seen.add(owner)
    rows, stopped = [], []
    for label in order:
        rx = tally.filter_regex(filters[label])
        none = 0
        for case in mustpass:
            if not rx.match(case):
                continue
            st = got[label].get(case)
            if st is None:
                st, none = "NoResult", none + 1
            if st != "Pass":
                rows.append((case, "%s.console.txt:%s %s\n" % (label, st, case)))
        if none:
            stopped.append(label)
    run = [l for l, _ in tree if l in got]
    missing = [l for l, _ in tree if l not in got]
    resplit = "".join("; %s%s ran before its re-split into %s" % (p, "*" if p in stopped else "", " ".join(parts[p]))
                      for p in order if p in parts)
    head = ("# Pi 4 dEQP-GLES3 at %s: every case that is not Pass, per image of tools/cts/pi4-gles3-tree.txt\n"
            "# rows: <record>:<status> <case>, sorted by case name   (<image>.console.txt = the UART console of the image, "
            "the records of %s; NoResult = the case never began)\n"
            "# images run (%d of %d): %s%s%s%s\n"
            % (commit, ", ".join(sorted(os.path.basename(os.path.normpath(d)) for d in dirs)),
               len(run), len(tree), " ".join(l + ("*" if l in stopped else "") for l in run),
               " (*: cases of the image never began)" if stopped else "", resplit,
               "; not run: " + " ".join(missing) if missing else ""))
    return head + "".join(r for _, r in sorted(rows)), run, stopped


def tree_tool():
    path = os.path.join(HERE, "check-gles3-tree.py")
    spec = spec_from_file_location("check_gles3_tree", path)
    mod = module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def parse_rows(spec, n):
    """'0-10,22-38' or '5' -> sorted list of row numbers, each < n."""
    rows = set()
    for part in spec.split(","):
        m = re.fullmatch(r"(\d+)(?:-(\d+))?", part.strip())
        if not m:
            raise NotpassError("--rows: %r is not AA-BB or AA" % part)
        lo = int(m.group(1))
        hi = int(m.group(2) if m.group(2) is not None else m.group(1))
        if lo > hi or hi >= n:
            raise NotpassError("--rows: %s is not within the tree's rows 0-%d" % (part, n - 1))
        rows.update(range(lo, hi + 1))
    return sorted(rows)


def case_rows(tree_text, mustpass):
    """({case: tree row}, number of rows) with check-gles3-tree.py's matcher;
    a case in two rows is refused, a case in none has no entry."""
    tool = tree_tool()
    table = tool.read_table(tree_text)
    blob = "\n".join(mustpass)
    owner = {}
    for i, (_, _, filt) in enumerate(table):
        for m in tool.row_regex(filt).finditer(blob):
            if m.group(0) in owner:
                raise NotpassError("%s matches tree rows %d and %d" % (m.group(0), owner[m.group(0)], i))
            owner[m.group(0)] = i
    return owner, len(table)


RANGE_LINE = re.compile(r"^# rows (\d+)-(\d+)(?: \((.*?)\))?: build (\S+), run (\S+)\s*$")
RESPLIT_ITEM = re.compile(r"^(\d+) re-split as (\d+)a-(\d+)([b-z])$")
LEGACY_LINE = re.compile(r"^# .*? build (\S+), run ([^:]+?):")


def parse_resplits(text, lo, hi):
    """'22 re-split as 22a-22c, 30 re-split as 30a-30b' -> {22: 3, 30: 2}."""
    out = {}
    for item in text.split(", "):
        m = RESPLIT_ITEM.match(item.strip())
        if not m or m.group(1) != m.group(2) or m.group(1) != m.group(3):
            raise NotpassError("header: %r is not 'N re-split as Na-Nx'" % item)
        row = int(m.group(1))
        if not lo <= row <= hi or row in out:
            raise NotpassError("header: re-split row %d is outside its range %d-%d or named twice"
                               % (row, lo, hi))
        out[row] = ord(m.group(4)) - 96
    return out


def header_ranges(lines, nrows):
    """[(lo, hi, commit, date, {base row: parts})] of OLD's header. Rows are
    the base table's: a re-split row counts once, its parts are Na, Nb, ..."""
    out = []
    for m in map(RANGE_LINE.match, lines):
        if m:
            lo, hi = int(m.group(1)), int(m.group(2))
            rs = parse_resplits(m.group(3), lo, hi) if m.group(3) else {}
            out.append((lo, hi, m.group(4), m.group(5), rs))
    if not out:
        for l in lines:
            m = LEGACY_LINE.match(l)
            if m:
                return [(0, nrows - 1, m.group(1), m.group(2), {})]
    return out


def old_ranges(lines, nrows):
    """[(lo, hi, commit, date)] of OLD's header."""
    return [r[:4] for r in header_ranges(lines, nrows)]


def header_resplits(lines):
    """{base row: parts} of every re-split row the header names."""
    out = {}
    for r in header_ranges(lines, 0):
        out.update(r[4])
    return out


def row_bases(ntree, resplit):
    """(base row of each tree row, number of base rows): the parts of a
    re-split row follow each other in the tree."""
    nbase = ntree - sum(n - 1 for n in resplit.values())
    if nbase < 1 or any(b >= nbase for b in resplit):
        raise NotpassError("the tree has %d rows, too few for the re-split rows %s"
                           % (ntree, ",".join("%d=%d" % kv for kv in sorted(resplit.items()))))
    bases = []
    for b in range(nbase):
        bases.extend([b] * resplit.get(b, 1))
    return bases, nbase


def parse_resplit_arg(spec):
    """'22=3,30=2' -> {22: 3, 30: 2}: base row 22 became three tree rows."""
    out = {}
    for part in (spec or "").split(","):
        if not part.strip():
            continue
        m = re.fullmatch(r"(\d+)=(\d+)", part.strip())
        if not m or not 2 <= int(m.group(2)) <= 26 or int(m.group(1)) in out:
            raise NotpassError("--resplit: %r is not ROW=PARTS (2 to 26 parts, a row once)" % part)
        out[int(m.group(1))] = int(m.group(2))
    return out


def expand_dates(text):
    """'2026-10-13/14' -> ['2026-10-13', '2026-10-14']."""
    first, *rest = text.split("/")
    return [first] + [first[:len(first) - len(r)] + r if len(r) < len(first) else r for r in rest]


def join_dates(dates):
    """['2026-11-25', '2026-11-27'] -> '2026-11-25/27' (the day alone when
    year and month agree, as the one-line header writes '2026-10-13/14')."""
    dates = sorted(set(dates))
    out = dates[0]
    for d in dates[1:]:
        out += "/" + (d[len(d) - 2:] if d[:-2] == dates[0][:-2] else d)
    return out


def merge_ranges(old, rows, commit, date):
    """OLD's ranges minus the replaced rows plus the new ones, sorted;
    neighbouring rows of one build and date are joined."""
    per_row = {}
    for lo, hi, c, d in old:
        for r in range(lo, hi + 1):
            per_row[r] = (c, d)
    for r in rows:
        per_row[r] = (commit, date)
    out = []
    for r in sorted(per_row):
        if out and out[-1][1] == r - 1 and out[-1][2:] == per_row[r]:
            out[-1] = (out[-1][0], r) + per_row[r]
        else:
            out.append((r, r) + per_row[r])
    return out


def merge_ranges_resplit(old, base_rows, commit, date, resplit, whole):
    """The ranges of a table with re-split rows: OLD's per base row, the base
    rows run now replaced (a re-split row run again by the same build keeps
    the dates of its parts, joined; whole: the re-split rows all of whose
    parts were run now, which may change build), neighbouring rows of one build joined
    with their dates, each range naming the re-split rows it holds."""
    per_row = {}
    for lo, hi, c, d, _ in old:
        for r in range(lo, hi + 1):
            per_row[r] = (c, expand_dates(d))
    for b in base_rows:
        if b in resplit and b in per_row and per_row[b][0] != commit and b not in whole:
            raise NotpassError("row %d is re-split and has parts of build %s, not %s: "
                               "rerun every part on one build" % (b, per_row[b][0], commit))
        if b in resplit and b in per_row and per_row[b][0] == commit:
            per_row[b] = (commit, per_row[b][1] + [date])
        else:
            per_row[b] = (commit, [date])
    out = []
    for r in sorted(per_row):
        c, ds = per_row[r]
        if out and out[-1][1] == r - 1 and out[-1][2] == c:
            out[-1] = (out[-1][0], r, c, out[-1][3] + ds)
        else:
            out.append((r, r, c, list(ds)))
    return [(lo, hi, c, join_dates(ds),
             ", ".join("%d re-split as %da-%d%s" % (b, b, b, chr(96 + resplit[b]))
                       for b in sorted(resplit) if lo <= b <= hi))
            for lo, hi, c, ds in out]


def splice(old_text, tree_text, rows_spec, results, mustpass, commit, date, board, resplit=None, stats=None):
    """The spliced TSV text and the number of mustpass cases of the rows.
    resplit ({base row: parts}, added to the re-split rows OLD's header
    names) says the tree has more rows than the base table: the header then
    counts base rows, and a case of a re-split row that no source reports
    keeps OLD's line instead of becoming NoResult. Header lines of OLD that
    this function does not write (the family column's description) are kept
    after the ranges. A replaced case with the same case and outcome as in
    OLD keeps OLD's extra columns; stats['unfamilied'] counts the other
    replaced cases (empty extra columns) when OLD has such columns."""
    owner, nrows = case_rows(tree_text, mustpass)
    header_lines = [l for l in old_text.splitlines() if l.startswith("#")]
    rs = header_resplits(header_lines)
    for b, n in (resplit or {}).items():
        if rs.get(b, n) != n:
            raise NotpassError("--resplit %d=%d, but the header of OLD names %d parts" % (b, n, rs[b]))
        rs[b] = n
    bases, nbase = row_bases(nrows, rs)
    rows = set(parse_rows(rows_spec, nrows))
    stray = [c for c in results if c in owner and owner[c] not in rows]
    if stray:
        raise NotpassError("%d reported case(s) belong to rows outside %s, first: %s (row %d)"
                           % (len(stray), rows_spec, stray[0], owner[stray[0]]))
    mine = [c for c in mustpass if owner.get(c) in rows]
    if not mine:
        raise NotpassError("the rows %s hold no mustpass case" % rows_spec)
    text, _ = render(results, mine, commit, board, date)
    new = {l.split("\t")[1]: l for l in text.splitlines() if l and not l.startswith("#")}
    header, kept, old_of = [], {}, {}
    order = {c: i for i, c in enumerate(mustpass)}
    for k, line in enumerate(old_text.splitlines(), 1):
        if line.startswith("#"):
            header.append(line)
        elif line.strip():
            p = line.split("\t")
            if len(p) < 3 or p[0] not in COUNTED or not p[1].startswith("dEQP-"):
                raise NotpassError("OLD:%d: not <outcome> TAB <case> TAB <message>: %r" % (k, line))
            if p[1] not in order:
                raise NotpassError("OLD:%d: %s is not a mustpass case" % (k, p[1]))
            if p[1] in kept or p[1] in old_of:
                raise NotpassError("OLD:%d: %s twice" % (k, p[1]))
            old_of[p[1]] = p
            if owner.get(p[1]) not in rows:
                kept[p[1]] = p
    for c in mine:
        # a re-split row: the newest source that has a result wins, and no
        # source at all leaves the result an earlier run gave (or its Pass)
        if c not in results and bases[owner[c]] in rs:
            new.pop(c, None)
            if c in old_of:
                kept[c] = old_of[c]
    width = max([len(p) for p in kept.values()] + [3])
    lines = {c: "\t".join(p + [""] * (width - len(p))) for c, p in kept.items()}
    unfamilied = 0
    for c, l in new.items():
        extra = []
        o = old_of.get(c)
        if o and o[0] == l.split("\t")[0]:
            extra = o[3:]
        elif width > 3:
            unfamilied += 1
        lines[c] = l + "\t" + "\t".join(extra + [""] * (width - 3 - len(extra))) if width > 3 else l
    if stats is not None:
        stats["unfamilied"] = unfamilied
    if rs:
        run_base = sorted({bases[r] for r in rows})
        whole = {b for b in run_base if b not in rs or {r for r in range(nrows) if bases[r] == b} <= rows}
        ranges = merge_ranges_resplit(header_ranges(header, nbase), run_base, commit, date, rs, whole)
    else:
        ranges = merge_ranges(old_ranges(header, nrows), sorted(rows), commit, date)
    head = ("# SPDX-License-Identifier: Apache-2.0\n"
            "# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n"
            "# dEQP-GLES3 on the %s: every mustpass case\n"
            "# (tools/cts/gles3-mustpass.txt) whose result is not Pass. One case per line, tab separated:\n"
            "# <outcome> <case> <first message line>. NoResult: the case never ran\n"
            "# (no status in any source). Written by gles3-notpass.py --splice; the build and\n"
            "# the run date per row range of tools/cts/am62p-gles3-tree.txt (counted from 0):\n"
            % board)
    if rs:
        head = head.replace("(counted from 0):\n", "(counted from 0; a re-split row\n"
                            "# counts once, its parts are named 22a, 22b, ...):\n")
        head += "".join("# rows %d-%d%s: build %s, run %s\n" % (lo, hi, " (%s)" % r if r else "", c, d)
                        for lo, hi, c, d, r in ranges)
    else:
        head += "".join("# rows %d-%d: build %s, run %s\n" % r for r in ranges)
    own = set(head.splitlines())
    for h in header:
        if not (h in own or RANGE_LINE.match(h) or LEGACY_LINE.match(h)
                or h.startswith("# SPDX-") or h.startswith("# dEQP-GLES3 on the ")
                or h.startswith("# (tools/cts/gles3-mustpass.txt)") or h.startswith("# <outcome> <case>")
                or h.startswith("# (no status in any source)") or h.startswith("# the run date per row")
                or h.startswith("# counts once, its parts")):
            head += h + "\n"
    body = "".join(lines[c] + "\n" for c in sorted(lines, key=order.get))
    return head + body, len(mine)


def self_test():
    d = os.path.join(HERE, "testdata", "gles3-notpass")
    fails = []

    def check(name, cond, detail=""):
        print("  ok    %s" % name if cond else "  FAIL  %s %s" % (name, detail))
        if not cond:
            fails.append(name)

    def refuses(name, paths, word):
        try:
            collect(paths, {})
            check(name, False, "(no error)")
        except NotpassError as e:
            check(name, word.lower() in str(e).lower(), "(%s lacks %r)" % (e, word))

    mustpass = read_mustpass(os.path.join(d, "mustpass.txt"))
    results = {}
    logs = os.path.join(d, "logs")
    merged = os.path.join(d, "merged.tsv")
    slices = os.path.join(d, "slices", "2026-10-27-am62p-gles3-abcdef12-rows01-02")
    commits = collect([logs, merged, slices], results)
    check("the slice directory names the build", commits == {"abcdef12"}, "(%s)" % commits)

    text, count = render(results, mustpass, "abcdef12", BOARD, "2026-10-27")
    with open(os.path.join(d, "expected.tsv"), encoding="utf-8") as f:
        want = f.read()
    check("the TSV matches testdata/gles3-notpass/expected.tsv byte for byte",
          text == want, "(differs)")
    if text != want:
        import difflib
        sys.stderr.write("".join(difflib.unified_diff(
            want.splitlines(True), text.splitlines(True), "expected", "got")))
    got = {r.split("\t")[1]: r.split("\t")[0] for r in text.splitlines() if r and not r.startswith("#")}
    check("only the four outcomes of the TSV appear",
          set(got.values()) <= {"Fail", "NotSupported", "QualityWarning", "NoResult"}, "(%s)" % got)
    check("CompatibilityWarning became QualityWarning, Crash-like statuses Fail",
          got.get("dEQP-GLES3.b.compat") == "QualityWarning"
          and got.get("dEQP-GLES3.b.timeout") == "Fail"
          and got.get("dEQP-GLES3.a.terminated") == "Fail", "(%s)" % got)
    check("a case cut off (no Result) is NoResult, an unreported one too",
          got.get("dEQP-GLES3.a.cut") == "NoResult" and got.get("dEQP-GLES3.b.never") == "NoResult",
          "(%s)" % got)
    check("Pass cases are absent and the totals sum to the mustpass list",
          "dEQP-GLES3.a.pass" not in got and "dEQP-GLES3.b.merged_pass" not in got
          and sum(count.values()) == len(mustpass), "(%s)" % count)
    check("a case in two sources with the same status keeps the later message",
          [l for l in text.splitlines() if "dEQP-GLES3.a.fail" in l][0].endswith("\tretried: mismatch at row 3"))
    check("the #terminateTestCaseResult status won, its raw word is the message",
          [l for l in text.splitlines() if "dEQP-GLES3.a.terminated" in l][0] ==
          "Fail\tdEQP-GLES3.a.terminated\tInternalError")
    check("cases outside the mustpass list are ignored",
          "dEQP-GLES3.not.in.mustpass" not in got)

    bad = os.path.join(d, "bad")
    refuses("a case with two different statuses across sources is refused",
            [logs, merged, slices, os.path.join(bad, "conflict",
                                                "2026-10-27-am62p-gles3-abcdef12-rows08-08")],
            "dEQP-GLES3.a.pass")
    refuses("a directory with no cases.tsv and no qpa is refused",
            [os.path.join(bad, "empty-dir")], "neither cases.tsv nor *.qpa")
    refuses("a slice whose README names another commit is refused",
            [os.path.join(bad, "commit", "2026-10-27-am62p-gles3-abcdef12-rows09-09")], "deadbeef")
    refuses("sources from which nothing at all was read are refused",
            [os.path.join(bad, "noresults.tsv"), os.path.join(bad, "norecords",
                                                              "2026-10-27-am62p-gles3-abcdef12-rows07-07")],
            "recorded a case")
    def run_cli(*args):
        r = subprocess.run([sys.executable, "-I", os.path.abspath(__file__)] + list(args),
                           capture_output=True, text=True)
        return r.returncode, r.stdout, r.stderr

    rc, out, err = run_cli(logs, merged, slices, "--mustpass", os.path.join(d, "mustpass.txt"),
                           "--date", "2026-10-27")
    check("the CLI names the build from the slice and prints the TSV",
          rc == 0 and out == want, "(rc %d, %s)" % (rc, err[:200]))
    rc, _, err = run_cli(os.path.join(d, "bad", "noresults.tsv"), "--commit", "abcdef12")
    check("the CLI refuses a source from which nothing at all was read",
          rc == 1 and "no per-case result" in err, "(rc %d, %s)" % (rc, err[:200]))
    rc, _, err = run_cli(logs, merged, slices, "--commit", "deadbeef", "--date", "2026-10-27")
    check("the CLI refuses --commit disagreeing with the slices",
          rc == 1 and "deadbeef" in err, "(rc %d, %s)" % (rc, err[:200]))
    pi4_self_test(check)
    splice_self_test(check)
    return 1 if fails else 0


def pi4_self_test(check):
    d = os.path.join(HERE, "testdata", "gles3-notpass-pi4")
    tree_path, must_path = os.path.join(d, "tree.txt"), os.path.join(d, "mustpass.txt")
    tree, must = read_tree(tree_path), read_mustpass(must_path)
    lo, hi = os.path.join(d, "s1-lo"), os.path.join(d, "s2-hi")

    def bad(name):
        return os.path.join(d, "bad", name)

    def refused(name, dirs, word):
        try:
            pi4_rows(dirs, must, tree)
            check(name, False, "(no error)")
        except NotpassError as e:
            check(name, word.lower() in str(e).lower(), "(%s lacks %r)" % (e, word))

    text, run, stopped = pi4_rows([lo, hi], must, tree)
    check("pi4: the short and the full sha of one commit are accepted, the long one is named",
          "# Pi 4 dEQP-GLES3 at abcdef1234567890abcdef1234567890abcdef12:" in text)
    refused("pi4: two different commits are refused", [lo, bad("commit")], "different commits")
    refused("pi4: a label in two directories is refused", [lo, bad("dup")], "A1")
    refused("pi4: a label not in the tree is refused", [bad("unknown")], "not in the tree")
    refused("pi4: a directory with no console is refused", [bad("empty")], "no <LABEL>.console.txt")
    check("pi4: a case that never began is NoResult and its image is marked *",
          "B1.console.txt:NoResult dEQP-GLES3.b.never" in text and stopped == ["B1"]
          and "# images run (3 of 4): A1 B1* C1 (*:" in text, "(%s, %s)" % (stopped, run))
    rows = [l for l in text.splitlines() if not l.startswith("#")]
    cases = [l.split()[1] for l in rows]
    check("pi4: Pass cases are absent and rows are sorted by case name",
          cases == sorted(cases) and not any(":Pass " in l for l in rows), "(%s)" % rows)
    check("pi4: the header names directory basenames only",
          "the records of s1-lo, s2-hi;" in text and d not in text)
    with open(os.path.join(d, "expected.tsv"), encoding="utf-8") as f:
        want = f.read()
    check("pi4: the TSV matches testdata/gles3-notpass-pi4/expected.tsv byte for byte",
          text == want, "(differs)")
    r = subprocess.run([sys.executable, "-I", os.path.abspath(__file__), "--pi4", "--tree", tree_path,
                        "--mustpass", must_path, lo, hi], capture_output=True, text=True)
    check("pi4: the CLI form prints the same", r.returncode == 0 and r.stdout == want,
          "(rc %d, %s)" % (r.returncode, r.stderr[:200]))
    split_tree = read_tree(os.path.join(d, "resplit-tree.txt"))
    text2, run2, stopped2 = pi4_rows([lo, hi], must, split_tree)
    check("pi4: a console re-split after its run keeps its rows, its parts are not run",
          text2.splitlines()[3:] == want.splitlines()[3:] and run2 == ["A1", "C1"] and stopped2 == ["B1"]
          and "# images run (2 of 5): A1 C1 (*: cases of the image never began); "
              "B1* ran before its re-split into B1a B1b; not run: B1a B1b D1\n" in text2,
          "(%s)" % text2.splitlines()[2])
    try:
        pi4_rows([lo, bad("resplit-twice")], must, split_tree)
        check("pi4: a re-split part run beside its parent is refused", False, "(no error)")
    except NotpassError as e:
        check("pi4: a re-split part run beside its parent is refused", "B1a" in str(e), "(%s)" % e)
    cd = os.path.join(d, "cut")
    ctext, crun, cstopped = pi4_rows([os.path.join(cd, "s1"), os.path.join(cd, "s2")],
                                     read_mustpass(os.path.join(cd, "mustpass.txt")),
                                     read_tree(os.path.join(cd, "tree.txt")))
    with open(os.path.join(cd, "expected.tsv"), encoding="utf-8") as f:
        cwant = f.read()
    check("pi4: a cut label's moved cases are counted once, under the new label, not as NoResult of the old console",
          ctext == cwant and ":NoResult " not in ctext and "B1.console.txt:Fail dEQP-GLES3.b.never" not in ctext,
          "(%s)" % ctext)
    check("pi4: after a cut the images-run header counts both labels and marks none",
          crun == ["A1", "B1", "B1x"] and cstopped == [] and "# images run (3 of 3): A1 B1 B1x\n" in ctext,
          "(%s, %s)" % (crun, cstopped))
    # reTerminal (CM4) session directories: <date>-reterminal-pi4-gles3-<sha8>-rowsAA-BB,
    # <date> = YYYY-MM or YYYY-MM-DD; the same rows, the header names the basenames.
    import shutil
    import tempfile
    with tempfile.TemporaryDirectory() as td:
        for date in ("2026-12", "2026-12-03"):
            rl = os.path.join(td, "%s-reterminal-pi4-gles3-abcdef12-rows0-1" % date)
            rh = os.path.join(td, "%s-reterminal-pi4-gles3-abcdef12-rows2-3" % date)
            shutil.copytree(lo, rl)
            shutil.copytree(hi, rh)
            rtext, rrun, rstopped = pi4_rows([rl, rh], must, tree)
            check("pi4: reterminal dirs (%s) give the Pi 4 rows and name their basenames" % date,
                  rtext.splitlines()[3:] == want.splitlines()[3:] and rrun == run and rstopped == stopped
                  and "the records of %s-reterminal-pi4-gles3-abcdef12-rows0-1, %s-reterminal-pi4-gles3-abcdef12-rows2-3;"
                  % (date, date) in rtext and td not in rtext, "(%s)" % rtext.splitlines()[:3])
        try:
            pi4_rows([rl, os.path.join(bad("commit"))], must, tree)
            check("pi4: reterminal dir beside another commit is refused", False, "(no error)")
        except NotpassError as e:
            check("pi4: reterminal dir beside another commit is refused",
                  "different commits" in str(e) and os.path.basename(rl) in str(e), "(%s)" % e)
    sd = os.path.join(d, "superseded")
    sdirs = [os.path.join(sd, "s1"), os.path.join(sd, "s2")]
    r = subprocess.run([sys.executable, "-I", os.path.abspath(__file__), "--pi4", "--tree",
                        os.path.join(sd, "tree.txt"), "--mustpass", os.path.join(sd, "mustpass.txt")] + sdirs,
                       capture_output=True, text=True)
    body = [l for l in r.stdout.splitlines() if not l.startswith("#")]
    check("pi4: a superseded console (its label re-split, every case under tree labels) is skipped and named",
          r.returncode == 0 and "note: B1 (s1) is skipped" in r.stderr,
          "(rc %d, %s)" % (r.returncode, r.stderr[:200]))
    check("pi4: a case of a superseded console is counted once, under the label the tree gives it",
          body == ["B1b.console.txt:Crash dEQP-GLES3.b.omega", "B1a.console.txt:Fail dEQP-GLES3.b.zeta"]
          and "# images run (3 of 3): A1 B1a B1b\n" in r.stdout, "(%s)" % r.stdout)


def splice_self_test(check):
    must = (["dEQP-GLES3.a.%d" % i for i in range(4)] + ["dEQP-GLES3.b.%d" % i for i in range(3)]
            + ["dEQP-GLES3.c.0", "dEQP-GLES3.c.1"])
    tree = "# image A:\ndEQP-GLES3.a.*\n# image B:\ndEQP-GLES3.b.*\ndEQP-GLES3.c.*\n"   # rows 0, 1, 2
    old = ("# SPDX-License-Identifier: Apache-2.0\n"
           "# dEQP-GLES3 on the X, build 1111111, run 2026-10-13/14: every mustpass case\n"
           "Fail\tdEQP-GLES3.a.0\tstale\tfamA\n"
           "NotSupported\tdEQP-GLES3.a.1\tm\tfamA\n"
           "Fail\tdEQP-GLES3.b.1\tkeep b\tfamB\n"
           "Fail\tdEQP-GLES3.c.0\tkeep c\tfamC\n")
    got = {"dEQP-GLES3.a.2": ("Fail", "new msg", "s"), "dEQP-GLES3.a.0": ("Pass", "", "s"),
           "dEQP-GLES3.a.1": ("Pass", "", "s")}
    text, n = splice(old, tree, "0-0", dict(got), must, "2222222", "2026-11-21", "X")
    body = [l for l in text.splitlines() if not l.startswith("#")]
    check("splice: a replaced row shows its new cases, passes drop out, an unreported case is NoResult",
          body == ["Fail\tdEQP-GLES3.a.2\tnew msg\t", "NoResult\tdEQP-GLES3.a.3\t\t",
                   "Fail\tdEQP-GLES3.b.1\tkeep b\tfamB", "Fail\tdEQP-GLES3.c.0\tkeep c\tfamC"]
          and n == 4, "(%s)" % body)
    check("splice: other rows are untouched and their 4th column is kept",
          "Fail\tdEQP-GLES3.b.1\tkeep b\tfamB" in body and not any("stale" in l for l in body), "(%s)" % body)
    check("splice: the header names the new range and OLD's one-line build for the rest",
          "# rows 0-0: build 2222222, run 2026-11-21\n# rows 1-2: build 1111111, run 2026-10-13/14\n" in text,
          "(%s)" % text)
    text2, _ = splice(text, tree, "1-1", {"dEQP-GLES3.b.0": ("Fail", "x", "s"),
                                          "dEQP-GLES3.b.1": ("Pass", "", "s"),
                                          "dEQP-GLES3.b.2": ("Pass", "", "s")},
                      must, "3333333", "2026-11-22", "X")
    hdr = [l for l in text2.splitlines() if l.startswith("# rows")]
    check("splice: the header lists two commits after a second splice, merging OLD's ranges",
          hdr == ["# rows 0-0: build 2222222, run 2026-11-21", "# rows 1-1: build 3333333, run 2026-11-22",
                  "# rows 2-2: build 1111111, run 2026-10-13/14"], "(%s)" % hdr)
    body2 = [l for l in text2.splitlines() if not l.startswith("#")]
    check("splice: the first splice's rows survive the second",
          body2 == ["Fail\tdEQP-GLES3.a.2\tnew msg\t", "NoResult\tdEQP-GLES3.a.3\t\t",
                    "Fail\tdEQP-GLES3.b.0\tx\t", "Fail\tdEQP-GLES3.c.0\tkeep c\tfamC"], "(%s)" % body2)
    # family header and families
    fold = old.replace("Written by", "Written by", 1) + "# 4th column: the cause family\n# second family line\n"
    st = {}
    t3, _ = splice(fold, tree, "0-0", {"dEQP-GLES3.a.0": ("Fail", "new", "s"),
                                       "dEQP-GLES3.a.1": ("Fail", "other outcome", "s"),
                                       "dEQP-GLES3.a.2": ("Fail", "brand new", "s")},
                   must, "2222222", "2026-11-21", "X", None, st)
    check("splice: family header lines survive",
          t3.endswith("# rows 1-2: build 1111111, run 2026-10-13/14\n# 4th column: the cause family\n"
                      "# second family line\n" + "".join(l + "\n" for l in t3.splitlines() if not l.startswith("#")))
          and t3.count("# 4th column") == 1, "(%s)" % t3)
    b3 = [l for l in t3.splitlines() if not l.startswith("#")]
    check("splice: same case and outcome keeps its family, others are empty and counted",
          b3[:4] == ["Fail\tdEQP-GLES3.a.0\tnew\tfamA", "Fail\tdEQP-GLES3.a.1\tother outcome\t",
          "Fail\tdEQP-GLES3.a.2\tbrand new\t", "NoResult\tdEQP-GLES3.a.3\t\t"]
          and st["unfamilied"] == 3, "(%s %s)" % (b3, st))
    t4, _ = splice(t3, tree, "0-0", {"dEQP-GLES3.a.0": ("Fail", "new", "s"),
                                     "dEQP-GLES3.a.1": ("Fail", "other outcome", "s"),
                                     "dEQP-GLES3.a.2": ("Fail", "brand new", "s")},
                   must, "2222222", "2026-11-21", "X")
    check("splice: splicing a row's own cases back is byte-identical", t4 == t3)
    for name, spec, res, word in (
            ("a reported case outside the rows is refused", "0-0",
             {"dEQP-GLES3.b.0": ("Fail", "x", "s")}, "dEQP-GLES3.b.0"),
            ("rows beyond the tree are refused", "0-3", {}, "0-3")):
        try:
            splice(old, tree, spec, res, must, "2222222", "2026-11-21", "X")
            check("splice: " + name, False, "(no error)")
        except NotpassError as e:
            check("splice: " + name, word in str(e), "(%s)" % e)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("sources", nargs="*", metavar="SOURCE")
    ap.add_argument("--commit", help="the build the images were made from")
    ap.add_argument("--board", default=BOARD)
    ap.add_argument("--date", default=None, metavar="RUN")
    ap.add_argument("--mustpass", default=os.path.join(HERE, "gles3-mustpass.txt"))
    ap.add_argument("-o", "--output", metavar="OUT")
    ap.add_argument("--pi4", action="store_true", help="session directories of one Pi 4 commit")
    ap.add_argument("--tree", default=os.path.join(HERE, "pi4-gles3-tree.txt"))
    ap.add_argument("--splice", metavar="OLD.tsv", help="replace the --rows of OLD.tsv by the SOURCEs")
    ap.add_argument("--rows", metavar="AA-BB[,CC-DD]", help="tree rows (from 0) the SOURCEs hold, with --splice")
    ap.add_argument("--resplit", metavar="ROW=PARTS[,..]",
                    help="with --splice: the tree has these base rows split in PARTS rows (22=3: 22a-22c)")
    ap.add_argument("--self-test", action="store_true")
    a = ap.parse_args()
    if a.self_test:
        return self_test()
    if not a.sources:
        ap.error("at least one SOURCE is required")
    if a.splice:
        results = {}
        try:
            with open(a.splice, encoding="utf-8") as f:
                old = f.read()
            resplit = parse_resplit_arg(a.resplit)
            slices = [(p, h) for p in a.sources for h in [slice_header(p)] if h]
            if slices and len(slices) != len(a.sources):
                raise NotpassError("not-pass slice TSVs cannot be mixed with other sources")
            if not slices and not a.rows:
                raise NotpassError("--splice needs --rows (unless every SOURCE is a not-pass slice TSV)")
            if slices:
                rows_spec, covered = slice_rows(slices)
                if a.rows:
                    want = set(parse_rows(a.rows, 1 << 30))
                    if want != covered:
                        raise NotpassError("--rows %s, but the slices hold rows %s: missing %s, not asked for %s"
                                           % (a.rows, rows_spec, sorted(want - covered) or "none",
                                              sorted(covered - want) or "none"))
                a.rows = rows_spec
                if not a.date:
                    a.date = join_dates([h[3] for _, h in slices])
                tree = a.tree
                if tree == os.path.join(HERE, "pi4-gles3-tree.txt"):
                    tree = os.path.join(HERE, "am62p-gles3-tree.txt")
                must = read_mustpass(a.mustpass)
                with open(tree, encoding="utf-8") as f:
                    owner, _ = case_rows(f.read(), must)
                for p, h in slices:
                    read_notpass_slice(p, h, owner, must, results)
                commits = {h[2] for _, h in slices}
            elif resplit or header_resplits([l for l in old.splitlines() if l.startswith("#")]):
                # re-split rows: a later SOURCE overrides an earlier one
                commits = set()
                for src in a.sources:
                    one = {}
                    commits |= collect([src], one)
                    results.update(one)
            else:
                commits = collect(a.sources, results)
            commit = resolve_commit(a.commit, commits)
            if not results:
                raise NotpassError("no per-case result read from any source")
            a.date = a.date or datetime.date.today().isoformat()
            tree = a.tree
            if tree == os.path.join(HERE, "pi4-gles3-tree.txt"):
                tree = os.path.join(HERE, "am62p-gles3-tree.txt")
            with open(tree, encoding="utf-8") as f:
                tree_text = f.read()
            stats = {}
            text, n = splice(old, tree_text, a.rows, results, read_mustpass(a.mustpass),
                             commit, a.date, a.board, resplit, stats)
        except NotpassError as e:
            sys.stderr.write("gles3-notpass: %s\n" % e)
            return 1
        if a.output:
            with open(a.output, "w", encoding="utf-8") as f:
                f.write(text)
        else:
            sys.stdout.write(text)
        sys.stderr.write("commit %s, rows %s: %d mustpass case(s) replaced\n" % (commit, a.rows, n))
        nores = sum(1 for l in text.splitlines() if l.startswith("NoResult\t"))
        if nores:
            sys.stderr.write("gles3-notpass: %d NoResult case(s) in the table: they never ran\n" % nores)
        if stats.get("unfamilied"):
            sys.stderr.write("gles3-notpass: %d spliced case(s) have an empty family, to re-triage\n"
                             % stats["unfamilied"])
        return 0
    if a.pi4:
        try:
            text, run, stopped = pi4_rows(a.sources, read_mustpass(a.mustpass), read_tree(a.tree))
        except NotpassError as e:
            sys.stderr.write("gles3-notpass: %s\n" % e)
            return 1
        if a.output:
            with open(a.output, "w", encoding="utf-8") as f:
                f.write(text)
        else:
            sys.stdout.write(text)
        sys.stderr.write("%d image(s) run, %d stopped early\n" % (len(run), len(stopped)))
        return 0
    a.date = a.date or datetime.date.today().isoformat()
    results = {}
    try:
        commits = collect(a.sources, results)
        commit = resolve_commit(a.commit, commits)
        if not results:
            raise NotpassError("no per-case result read from any source")
        mustpass = read_mustpass(a.mustpass)
        text, count = render(results, mustpass, commit, a.board, a.date)
    except NotpassError as e:
        sys.stderr.write("gles3-notpass: %s\n" % e)
        return 1
    extra = sorted(set(results) - set(mustpass))
    if extra:
        sys.stderr.write("gles3-notpass: %d result(s) outside the mustpass list ignored"
                         " (first: %s)\n" % (len(extra), extra[0]))
    if a.output:
        with open(a.output, "w", encoding="utf-8") as f:
            f.write(text)
    else:
        sys.stdout.write(text)
    sys.stderr.write("commit %s, %d case(s) with a status\n" % (commit, len(results)))
    sys.stderr.write("Pass %d  Fail %d  NotSupported %d  QualityWarning %d  no result %d"
                     "  = %d (mustpass %d)\n" % (count["Pass"], count["Fail"], count["NotSupported"],
                                                 count["QualityWarning"], count["NoResult"],
                                                 len(mustpass), len(mustpass)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
