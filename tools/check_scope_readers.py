#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-row: row: tools   check_scope_readers.py: a diff of only a tracked path a row read selects that row
# gate-row: run: python3 -I tools/check_scope_readers.py
"""Every tracked path a row reads must select that row on `--changed`.

usage: tools/check_scope_readers.py [<reads.json> [<selection.json> [<stale file>]]]

Plan #374, criterion c2. `tools/check.sh --changed <base>` selects its rows
by the reads record of the last recording run on main (tools/gate/change.sh,
reads_plan, and tools/gate/select.sh, wanted()): a row runs when the record
has no answer for it (it is not in the record, or its definition changed
since the record's script: the stale rows), and otherwise when
`tools/check_reads.py plan` says the change reaches it. c35b3702 edited
docs/es3-cts-failures.md, which a self-test read, and that self-test's row
was not selected by its pull request: main went red for 15.5 hours.

For each row of <reads.json> (what the rows read) and each tracked file the
row read (its `files`), this asks whether the selection for a diff of only
that path selects the row, against <selection.json> (the record a pull
request's run is given; <reads.json> itself when there is no second file)
and <stale file> (the labels whose definition changed since the selection
record's commit, one per line; none when not given, which can only report
more: a stale row runs for any change):

- a row the selection record has no entry for, or a stale one: selected
  (it runs for every change);
- a path of the selection record's tree that is in the work tree:
  modified, and selected when check_reads.py's rule for a change of that
  one path reaches the row (check_reads.Cover.change, which is
  Change.reaches for a single path, built once per row);
- any other path (deleted from the work tree since the selection record,
  or added since it): what `check_reads.py plan <selection.json> <stale>
  <its commit> <path>` prints, run in this process (check_reads.plan): the
  row is selected when it is not `valid` or is `want`ed. So a deleted path
  is a removal, an added one an addition, by plan's own rules.

The paths are taken in the work tree of the repository this runs in, at its
top; the selection record's commit must be here. Each pair not selected is
a line

    unreached: row <label> reads <path>

and the exit is 1; otherwise 0. The reads of other kinds (directories
listed, paths looked for, git pathspecs) are check_reads.py check's
(criterion c13); this takes the paths a row read whole.

With no file (its gate row, declared above): in a recording run
(tools/check.sh with YAKOGL_CHECK_READS_RECORD; its rows see
YAKOGL_CHECK_READS_PRELOADED), the records of the rows that have ended so far
(<dir>/rows/*.json, reduce-row's), folded at HEAD as check_reads.py check
folds them, are both the reads and the selection (check_reads.merge is not
used: it refuses a run that has not ended every row, which this row's run
has not). Outside a recording run (a pull request's
run, a run by hand) there is no reads record: it says so and exits 0, as
check_reads.py check does. tools/check.sh unsets YAKOGL_CHECK_READS before
the rows, so a row never sees the record its run selected by; the
comparison of two records is the files' form above (the self-test,
tools/check_scope_readers_selftest.py).

The record's parsing (its rows, its tree, the change's reach and the plan)
is tools/check_reads.py's, imported; nothing of it is repeated here.
"""
import contextlib
import io
import json
import os
import subprocess
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import check_reads  # noqa: E402


def load(path):
    with open(path) as f:
        return json.load(f)


def planned(sel_file, stale_file, commit, path):
    """(valid, want): the row labels check_reads.plan prints for a diff of
    only <path> from the selection record's commit."""
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        check_reads.plan(sel_file, stale_file, commit, [path])
    valid, want = set(), set()
    for line in out.getvalue().split("\n"):
        kind, _, label = line.partition(" ")
        if kind == "valid":
            valid.add(label)
        elif kind == "want":
            want.add(label)
    return valid, want


def unreached(reads, sel_file, stale_file):
    """[(label, path)]: each tracked file a row of <reads> read that a diff
    of only that path would not select the row for."""
    sel = load(sel_file)
    commit = sel["commit"]
    if subprocess.run(["git", "cat-file", "-e", commit + "^{commit}"], capture_output=True).returncode != 0:
        sys.exit("check_scope_readers.py: the selection record's commit %s is not here" % commit)
    stale = set()
    if stale_file:
        with open(stale_file) as f:
            stale = {line.rstrip("\n") for line in f if line.strip()}
    before = check_reads.tree_at(commit)
    now = set(check_reads.git_lines("ls-files"))
    plans = {}
    out = []
    for label, r in sorted(reads.items()):
        if label not in sel["rows"] or label in stale:
            continue  # no answer in the selection record: the row runs for any change
        cover = check_reads.Cover(sel["rows"][label], before)
        for path in sorted(set(r.get("files", []))):
            if path in before[0] and (path in now or os.path.lexists(path)):
                if not cover.change(path):
                    out.append((label, path))
                continue
            if path not in plans:
                plans[path] = planned(sel_file, stale_file or os.devnull, commit, path)
            valid, want = plans[path]
            if label in valid and label not in want:
                out.append((label, path))
    return out


def main(argv):
    if len(argv) > 3 or any(a.startswith("-") for a in argv):
        sys.exit(__doc__)
    argv = [os.path.abspath(a) for a in argv]
    os.chdir(check_reads.git_lines("rev-parse", "--show-toplevel")[0])
    with tempfile.TemporaryDirectory(prefix="scope-readers.") as tmp:
        if argv:
            reads_file = argv[0]
            sel_file = argv[1] if len(argv) > 1 else argv[0]
            stale_file = argv[2] if len(argv) > 2 else None
            what = reads_file
        else:
            top = os.environ.get("YAKOGL_CHECK_READS_PRELOADED", "")
            rdir = os.path.join(top, "rows") if top else ""
            if not rdir or not os.path.isdir(rdir):
                print("check_scope_readers.py: not a recording run (no YAKOGL_CHECK_READS_PRELOADED/rows): "
                      "no reads record to check")
                return 0
            reads_file = sel_file = os.path.join(tmp, "record.json")
            head = check_reads.git_lines("rev-parse", "HEAD")[0]
            # the rows that have ended so far, folded here as check_reads.py
            # check does: check_reads.merge keeps the record of a run that
            # ended every row only, and this row runs before the run's end
            rows = {}
            for name in sorted(os.listdir(rdir)):
                if name.endswith(".json"):
                    with open(os.path.join(rdir, name)) as f:
                        rows.update(json.load(f))
            check_reads.write_record(head, rows, reads_file)
            stale_file = None
            what = "the rows of this recording run that ended"
        reads = load(reads_file)["rows"]
        bad = unreached(reads, sel_file, stale_file)
    for label, path in bad:
        print("unreached: row %s reads %s" % (label, path))
    print("check_scope_readers.py: %s: %d row(s), %d pair(s) a diff of only the path does not select"
          % (what, len(reads), len(bad)))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
