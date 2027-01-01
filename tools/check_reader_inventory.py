#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-row: row: tools   reader inventory: every reader of a live committed path is reached by its change
# gate-row: run: python3 -I tools/check_reader_inventory.py --unresolved
"""Every reader of a live committed path, and whether a change of the path reaches it.

usage: tools/check_reader_inventory.py [--root <dir>] [--record <record.json> [--selection <selection.json>]]
                                       [--unresolved]

A self-test or a test that reads the live state of a committed document or a
growing tree (not a fixture of its own) passes or fails with that file. When
a change of the file does not make the gate of the same pull request run the
reader, the change can land green and break the reader on main: c35b3702
added a table to docs/es3-cts-failures.md, and the self-test that read the
document as it was that day failed on every later pull request for 15.5
hours (plan #374, criterion c3). This lists every such reader from the
reads record (tools/check_reads.py) and classifies each entry (reader,
path): each row of the record that is a
  self-test (it ran a tracked file whose name holds `selftest`) or a test
  (its label's kind is `test`), and each of its reads that is live: a
  document (a file under a docs/ directory, or a .md, .tsv, .txt or .csv
  file) or a growing tree (a directory it listed, a `git ls-files` pathspec,
  a git read of the whole tree's names or contents). The record is
  <record.json> (--record); in a row of a recording run of tools/check.sh
  (YAKOGL_CHECK_READS_PRELOADED/rows), the records of the rows that have
  ended so far, as `check_reads.py check` takes them; else there is none
  and this source lists nothing (it says so). The entry is `reached` when a
  change of that path reaches the row in the selection record
  (--selection, the record a pull request's `--changed` run is given; the
  record itself without it) by check_reads.py's rule (Cover, the rule of
  `plan`); a row the selection has no record of runs for any change.

Until 2027-01 a second source scanned the test code for path literals and
held each against the hand-kept list of the test cache's key. The list is
gone: the key is the whole tree (test_tree_key, tools/gate/tests.sh), so no
file a test reads can be outside it, and the record selects a test row for
each file its binaries open.

An entry whose path is under tools/testdata or tests/fixtures is `fixture`:
the reader reads test data that is its own, not the live state of the tree
(its change is the test's change). Any other entry is `unresolved`.

--root is the checkout to inventory (default: this script's). Prints one
line per entry (only the unresolved ones with --unresolved), the fields
separated by a tab:

    <class><TAB><source><TAB><reader><TAB><path><TAB><what>

(<source> is `record`; <reader> is a row's label; <what> is the read's
kind), then a summary line, and exits 1 when an entry
is unresolved, 0 otherwise. Its self-test is
tools/check_reader_inventory_selftest.sh.

Its gate row is declared in this script's header (tools/check_rows.py):
`--unresolved` on the tree, red while an entry is unresolved.
"""
import argparse
import importlib.util
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
FIXTURE_DIRS = ("tools/testdata", "tests/fixtures")
DOC_SUFFIXES = (".md", ".tsv", ".txt", ".csv")
RECORD_KINDS = ("files", "dirs", "probes", "git", "ls_names", "ls_contents")


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def under(path, dirs):
    return any(path == d or path.startswith(d + "/") for d in dirs)


def is_live(kind, path):
    if kind in ("dirs", "git", "ls_names", "ls_contents"):
        return True  # a listing, a pathspec, the whole tree: a tree that grows
    parts = path.split("/")
    return "docs" in parts[:-1] or path.endswith(DOC_SUFFIXES)


def is_reader(label, r):
    if label.split(" ", 1)[0] == "test":
        return True
    return any("selftest" in os.path.basename(f) for f in r.get("files", []))


def record_rows(args):
    """(rows, selection rows, commit, what) of the reads record, or None."""
    if args.record:
        with open(args.record) as f:
            rec = json.load(f)
        sel = rec
        if args.selection:
            with open(args.selection) as f:
                sel = json.load(f)
        return rec["rows"], sel["rows"], rec["commit"], args.record
    top = os.environ.get("YAKOGL_CHECK_READS_PRELOADED", "")
    rdir = os.path.join(top, "rows") if top else ""
    if not rdir or not os.path.isdir(rdir):
        return None
    rows = {}
    for name in sorted(os.listdir(rdir)):
        if name.endswith(".json"):
            with open(os.path.join(rdir, name)) as f:
                rows.update(json.load(f))
    return rows, rows, "HEAD", "the rows of this recording run that ended"


def record_entries(reads, got):
    rows, sel, commit, _ = got
    before = reads.tree_at(commit)
    for label, r in sorted(rows.items()):
        if not is_reader(label, r):
            continue
        cover = reads.Cover(sel[label], before) if label in sel else None
        for kind in RECORD_KINDS:
            for path in r.get(kind, []):
                if not is_live(kind, path):
                    continue
                if kind != "git" and under(path, FIXTURE_DIRS):
                    cls = "fixture"
                elif cover is None or cover.read(kind, path):
                    cls = "reached"
                else:
                    cls = "unresolved"
                yield cls, "record", label, path or ".", kind


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--root", default=os.path.dirname(HERE))
    ap.add_argument("--record")
    ap.add_argument("--selection")
    ap.add_argument("--unresolved", action="store_true", help="print only the unresolved entries")
    args = ap.parse_args()
    if args.selection and not args.record:
        ap.error("--selection needs --record")
    root = os.path.realpath(args.root)
    reads = load("check_reads", os.path.join(HERE, "check_reads.py"))
    os.chdir(root)  # check_reads.py's git commands run in the tree
    entries = []
    got = record_rows(args)
    if got is None:
        print("check_reader_inventory.py: no reads record (--record, or a recording run's rows): "
              "the record lists no reader")
    else:
        if subprocess.run(["git", "cat-file", "-e", got[2] + "^{commit}"], capture_output=True).returncode:
            sys.exit("check_reader_inventory.py: the record's commit %s is not here" % got[2])
        entries += record_entries(reads, got)
    count = {"reached": 0, "fixture": 0, "unresolved": 0}
    for e in entries:
        count[e[0]] += 1
        if e[0] == "unresolved" or not args.unresolved:
            print("\t".join(e))
    print("check_reader_inventory.py: %d entr%s: %d reached, %d fixture, %d unresolved" % (
        len(entries), "y" if len(entries) == 1 else "ies", count["reached"], count["fixture"], count["unresolved"]))
    return 1 if count["unresolved"] else 0


if __name__ == "__main__":
    sys.exit(main())
