#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Report the done_lossy image rows of a board-stage.sh tree record.

    python3 -I tools/cts/board-stage-lossy.py RECORD_DIR_OR_LOG...

tools/cts/board-stage.sh runs a board's image tree through `tools/board.sh
<board> tree TABLE records/<board>/deqp-<sha8>` (modes deqp and ms4). Each
image gets one verdict line from board.sh (tools/board.sh, header of `run`):

    board.sh <board> <name> rc=<rc> verdict=<v> boot=... [lost=<n>] ...

board.sh writes it into the image's run directory
(<out>/<YYYYMMDD-HHMM>-<name>-<sha8>/INDEX.txt, as "verdict: <line>"), prints it
on stdout (the stage's log) and again in `board.sh <board> tally`.
verdict=done_lossy means the image ended but its console capture lost result
lines the image counted (lost=<n>, deqp-uart-tally.py --lost). board-stage.sh
can still exit 0 then; this helper is the check that does not.

Input:
  a directory  a tree record (<out>/): every run directory's INDEX.txt, in name
               (that is, time) order; a run directory itself (its INDEX.txt).
               Without any INDEX.txt, the directory's own *.txt/*.log/*.out files.
  a file       a log holding verdict lines (board-stage.sh's or board.sh's
               stdout, a tally, an INDEX.txt).
A row's state is its last verdict line within one argument (a rerun of the
image replaces it); each argument is its own record, so the same image name in
two arguments (a 1x and an ms4 record) is two rows.

Output: one line per done_lossy row on stdout,
    board-stage-lossy: done_lossy: <name> lost=<n|unknown> (<file>)
and a summary on stderr.

Exit: 0 no row is done_lossy; 1 at least one is; 2 unreadable input (no such
path, a file that cannot be read or decoded, no verdict line at all, or a
board.sh verdict line without a well-formed verdict= or lost= field).
"""
import os
import re
import sys

PROG = "board-stage-lossy"
# a board.sh verdict line, anywhere on the line ("verdict: ", "row NN: " prefixes)
HEAD = re.compile(r"\bboard\.sh (\S+) (\S+) rc=")
VERDICT = re.compile(r" verdict=([a-z_]+)(?=\s|$)")
LOST = re.compile(r" lost=(\S*)")
RUNDIR = re.compile(r"^\d{8}-\d{4}-.+$")
LOGEXT = (".txt", ".log", ".out")


class Bad(Exception):
    pass


def read(path):
    try:
        with open(path, "rb") as f:
            data = f.read()
    except OSError as e:
        raise Bad("%s: cannot read (%s)" % (path, e.strerror or e))
    try:
        return data.decode("utf-8")
    except UnicodeDecodeError:
        raise Bad("%s: not UTF-8 text" % path)


def files_of(path):
    """the files to read for one argument, in order"""
    if os.path.isfile(path):
        return [path]
    if not os.path.isdir(path):
        raise Bad("%s: no such file or directory" % path)
    try:
        entries = sorted(os.listdir(path))
    except OSError as e:
        raise Bad("%s: cannot list (%s)" % (path, e.strerror or e))
    own = os.path.join(path, "INDEX.txt")
    if os.path.isfile(own):
        return [own]
    idx = [os.path.join(path, e, "INDEX.txt") for e in entries
           if RUNDIR.match(e) and os.path.isfile(os.path.join(path, e, "INDEX.txt"))]
    if idx:
        return idx
    return [os.path.join(path, e) for e in entries
            if e.endswith(LOGEXT) and os.path.isfile(os.path.join(path, e))]


def scan(arg, path, text, rows):
    """rows: (arg, name) -> (verdict, lost or None, path); returns the verdict lines seen"""
    seen = 0
    for n, line in enumerate(text.splitlines(), 1):
        m = HEAD.search(line)
        if not m:
            continue
        name = m.group(2)
        v = VERDICT.search(line, m.end())
        if not v:
            raise Bad("%s:%d: board.sh verdict line for %s without a verdict= field" % (path, n, name))
        lost = None
        lf = LOST.search(line, m.end())
        if lf:
            if not lf.group(1).isdigit():
                raise Bad("%s:%d: %s: lost=%s is not a count" % (path, n, name, lf.group(1)))
            lost = int(lf.group(1))
        rows.pop((arg, name), None)  # the latest state, in the order rows end
        rows[(arg, name)] = (v.group(1), lost, path)
        seen += 1
    return seen


def main(argv):
    if len(argv) < 2 or argv[1] in ("-h", "--help"):
        sys.stderr.write(__doc__.split("\n\n")[1] + "\n")
        return 2 if len(argv) < 2 else 0
    rows = {}
    try:
        for arg in argv[1:]:
            files = files_of(arg)
            seen = 0
            for f in files:
                seen += scan(arg, f, read(f), rows)
            if not seen:
                raise Bad("%s: no board.sh verdict line (not a board-stage record or log)" % arg)
    except Bad as e:
        sys.stderr.write("%s: %s\n" % (PROG, e))
        return 2
    lossy = [(k[1], r) for k, r in rows.items() if r[0] == "done_lossy"]
    for name, (_, lost, path) in lossy:
        print("%s: done_lossy: %s lost=%s (%s)" % (PROG, name, "unknown" if lost is None else lost, path))
    if lossy:
        sys.stderr.write("%s: FAIL: %d of %d image row(s) done_lossy\n" % (PROG, len(lossy), len(rows)))
        return 1
    sys.stderr.write("%s: ok: no done_lossy row in %d image row(s)\n" % (PROG, len(rows)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
