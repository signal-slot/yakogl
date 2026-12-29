#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-row: row: tools   check_scope_readers_selftest.py (the scope-readers checker on its fixtures)
# gate-row: run: python3 -I tools/check_scope_readers_selftest.py
"""Self-test of tools/check_scope_readers.py on tools/testdata/scope_readers/.

Run: python3 -I tools/check_scope_readers_selftest.py

Each *.case file is one case: a repository of two commits (the selection
record's commit, then HEAD), a reads record, a selection record, and what
the checker must say. Its lines (`#` starts a comment):

    file: <path>            tracked at both commits
    gone: <path>            tracked at the record's commit, deleted at HEAD
    added: <path>           added at HEAD
    reads-at: record|head   the commit of the reads record (record)
    reads: <label> | <kind> | <path>    a read of the reads record
    selects: <label> | <kind> | <path>  a read of the selection record
    same                    the selection is the reads record (one file)
    stale: <label>          a row whose definition changed (the stale file)
    mode: files|preloaded|none
                            how the checker is run: with the files (files);
                            as a row of a recording run, the reads record's
                            rows in YAKOGL_CHECK_READS_PRELOADED/rows
                            (preloaded); with neither (none)
    unreached: <label> | <path>         a line the checker must print
    out: <text>             a line the checker must print

The checker's `unreached:` lines must be exactly those of the case, and its
exit 1 when the case has one, 0 otherwise. Nothing of the live tree is read:
each case builds its repository under a temporary directory.
"""
import glob
import json
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
CHECKER = os.path.join(HERE, "check_scope_readers.py")
FIX = os.path.join(HERE, "testdata", "scope_readers")
fails = 0


def git(repo, *args):
    out = subprocess.run(["git", "-C", repo] + list(args), capture_output=True, text=True)
    if out.returncode != 0:
        sys.exit("check_scope_readers_selftest: git %s: %s" % (" ".join(args), out.stderr.strip()))
    return out.stdout.strip()


def parse(path):
    case = {"file": [], "gone": [], "added": [], "reads": [], "selects": [], "stale": [], "unreached": [],
            "out": [], "reads-at": "record", "mode": "files", "same": False}
    with open(path) as f:
        for line in f:
            line = line.rstrip("\n")
            if not line.strip() or line.startswith("#"):
                continue
            if line == "same":
                case["same"] = True
                continue
            key, sep, value = line.partition(": ")
            if not sep or key not in case:
                sys.exit("check_scope_readers_selftest: %s: not a case line: %r" % (path, line))
            if key in ("reads", "selects", "unreached"):
                value = tuple(v.strip() if i else v for i, v in enumerate(value.split(" | ")))
            if isinstance(case[key], list):
                case[key].append(value)
            else:
                case[key] = value
    return case


def record(commit, reads):
    rows = {}
    for label, kind, path in reads:
        rows.setdefault(label, {}).setdefault(kind, []).append(path)
    return {"commit": commit, "rows": {k: {kk: sorted(vv) for kk, vv in v.items()} for k, v in rows.items()}}


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        f.write(text)


def run_case(name, case, tmp):
    global fails
    repo = os.path.join(tmp, "repo")
    os.makedirs(repo)
    git(repo, "init", "-q")
    git(repo, "config", "user.name", "selftest")
    git(repo, "config", "user.email", "selftest@invalid")
    git(repo, "config", "commit.gpgsign", "false")
    for p in case["file"] + case["gone"]:
        write(os.path.join(repo, p), p + "\n")
    git(repo, "add", "-A")
    git(repo, "commit", "-q", "-m", "the selection record's commit")
    c1 = git(repo, "rev-parse", "HEAD")
    for p in case["gone"]:
        os.remove(os.path.join(repo, p))
    for p in case["added"]:
        write(os.path.join(repo, p), p + "\n")
    git(repo, "add", "-A")
    git(repo, "commit", "-q", "--allow-empty", "-m", "HEAD")
    c2 = git(repo, "rev-parse", "HEAD")
    reads_commit = c2 if case["reads-at"] == "head" else c1
    reads = record(reads_commit, case["reads"])
    files = os.path.join(tmp, "files")
    os.makedirs(files)
    reads_file = os.path.join(files, "reads.json")
    with open(reads_file, "w") as f:
        json.dump(reads, f)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("YAKOGL_CHECK_READS", "GIT_"))}
    args = []
    if case["mode"] == "files":
        args = [reads_file]
        if not case["same"]:
            sel_file = os.path.join(files, "selection.json")
            with open(sel_file, "w") as f:
                json.dump(record(c1, case["selects"]), f)
            args.append(sel_file)
            if case["stale"]:
                stale_file = os.path.join(files, "stale")
                write(stale_file, "".join(s + "\n" for s in case["stale"]))
                args.append(stale_file)
    elif case["mode"] == "preloaded":
        rows = os.path.join(tmp, "reads", "rows")
        os.makedirs(rows)
        for i, (label, r) in enumerate(sorted(reads["rows"].items())):
            with open(os.path.join(rows, "%d.json" % i), "w") as f:
                json.dump({label: r}, f)
        env["YAKOGL_CHECK_READS_PRELOADED"] = os.path.dirname(rows)
        # a row of a recording run inherits tools/check.sh's owner too;
        # check_reads.merge refuses the rows without it (run_complete)
        env["YAKOGL_CHECK_READS_OWNER"] = "1"
    out = subprocess.run([sys.executable, "-I", CHECKER] + args, cwd=repo, env=env, capture_output=True, text=True)
    lines = out.stdout.split("\n")
    got = sorted(line for line in lines if line.startswith("unreached: "))
    want = sorted("unreached: row %s reads %s" % u for u in case["unreached"])
    problems = []
    if out.returncode != (1 if want else 0):
        problems.append("exit %d, want %d" % (out.returncode, 1 if want else 0))
    if got != want:
        problems.append("unreached lines %r, want %r" % (got, want))
    for text in case["out"]:
        if text not in lines:
            problems.append("no line %r" % text)
    if problems:
        fails += 1
        print("FAIL  %s: %s\n      stdout: %s\n      stderr: %s" % (name, "; ".join(problems), out.stdout.strip(),
                                                                    out.stderr.strip()))
    else:
        print("ok    %s" % name)


def main():
    cases = sorted(glob.glob(os.path.join(FIX, "*.case")))
    if not cases:
        sys.exit("check_scope_readers_selftest: no case under %s" % FIX)
    parsed = {os.path.basename(c): parse(c) for c in cases}
    # the plan's criterion: a fixture where an unreached reader fails the checker
    if not any(c["unreached"] and c["mode"] == "files" for c in parsed.values()):
        sys.exit("check_scope_readers_selftest: no case where an unreached reader fails the checker")
    for name, case in parsed.items():
        with tempfile.TemporaryDirectory(prefix="scope-readers-selftest.") as tmp:
            run_case(name, case, tmp)
    print("check_scope_readers_selftest: %s" % ("FAIL" if fails else "ok"))
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
