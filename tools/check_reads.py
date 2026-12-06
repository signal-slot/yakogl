#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The files each gate row reads, recorded on main, and the rows a change reaches by them.

usage: tools/check_reads.py reduce <trace dir> <rows file> <commit> <out.json>
       tools/check_reads.py plan <record.json> <stale file> <path>...

A recording run of tools/check.sh (YAKOGL_CHECK_READS_RECORD=<dir>, the
nightly on main) runs every process under tools/reads/rowtrace.so, which
writes what each process opens, looks at, lists and runs, and the words of
each git command, one file per process (tools/reads/rowtrace.c). check.sh
writes one line per row it ran to <rows file>:

    <label><TAB><verdict><TAB><process id><TAB><deps file><TAB><program>...

(the process id is the row's own shell, `<pid>.<start time>`; the deps
file lists the dep-info files of the cargo units the row built or found
fresh, `d <file.d>`, and the build scripts' outputs, `b <output>`; the
program words are the row's command). Issue #25328.

reduce: gathers the events of each row's process tree, keeps the paths of
the tree at <commit> (`git ls-files` of the work tree, which is <commit>),
and writes the record:

    {"commit": <commit>, "rows": {<label>: {"files": [...], "dirs": [...],
                                            "git": ["names"|"contents"]}}}

- a tracked file the row opened, looked at or ran is in `files`; a tracked
  directory it listed (or opened) is in `dirs`;
- a git command in the tree (its own opens and looks are not counted, its
  words are): commit metadata (rev-parse, log, describe,
  merge-base, ...) reads no file; `show <rev>:<path>` and `check-ignore`
  read the paths they name; `ls-files` reads the names (`names`); any other
  (grep, diff, cat-file, status, ...) reads every file (`contents`); a git
  command in a repository outside the tree (a self-test's own) is not the
  tree's;
- cargo: what cargo itself looks at is not a read (it stats every file of a
  package to find its targets); the sources of the units are, from their
  dep-info (a fresh unit runs no compiler, so only its dep-info names
  them), with the build scripts' rerun-if-changed inputs (every file under
  a directory one names). The units are those whose fingerprint cargo
  opened (`<target>/<profile>/.fingerprint/<package>-<hash>/`: the
  `deps/*-<hash>.d` and `build/<package>-<hash>/` beside it; the trace has
  the target directory's paths too), and those cargo_test wrote in the deps
  file. A row that ran cargo with no unit found has no record. It also gets the files under the TEST_TREE_PATHS lines
  of <rows file> (`#tree <path>`) when cargo_test ran in it: a test binary
  skipped because it passed before (the test cache) did not run, and those
  are the files tests read at run time, which the cache key covers;
- a row has no record when it did not pass (a failed row's reads stop where
  it failed; a gap or a row left out ran nothing), and when a tracked file
  its command names is not among its reads: the trace did not see the row's
  own program, so it cannot be trusted to have seen the rest.

plan: the rows a change of <path>... reaches by the record, for
`tools/check.sh --changed` (YAKOGL_CHECK_READS). <stale file> lists the
labels whose definition changed since the record's commit (or holds `ALL`).
Prints, for every row of the record that is not stale, `valid <label>`;
for each of them that the change reaches, `want <label>`: a changed path is
one of its files, or a path added or removed under one of its directories,
or the row reads every file (`contents`), or it reads the names (`names`)
and a path was added or removed. And `wide <path>` for each path the
record cannot answer for: a path that is not in the tree at the record's
commit (new since, or added by the change). check.sh gives every row
reached by the wide paths' scopes, as without a record, so a new file
reaches wide.
"""
import glob
import json
import os
import re
import subprocess
import sys

# git commands that read no file of the tree, only commits, refs and settings
GIT_METADATA = {"rev-parse", "log", "describe", "merge-base", "rev-list", "symbolic-ref", "config", "var",
                "version", "--version", "branch", "worktree", "for-each-ref", "show-ref", "init"}


def git_lines(*args):
    out = subprocess.run(["git"] + list(args), capture_output=True, text=True)
    if out.returncode != 0:
        sys.exit("check_reads.py: git %s failed: %s" % (" ".join(args), out.stderr.strip()))
    return [line for line in out.stdout.split("\n") if line]


def tracked_tree():
    files = set(git_lines("ls-files"))
    dirs = {""}
    for p in files:
        d = os.path.dirname(p)
        while d and d not in dirs:
            dirs.add(d)
            d = os.path.dirname(d)
    return files, dirs


def read_events(tdir):
    """{process: (parent, [(kind, text)])} of the trace files."""
    procs = {}
    for name in os.listdir(tdir):
        parent, events = None, []
        with open(os.path.join(tdir, name), errors="surrogateescape") as f:
            for line in f:
                kind, _, text = line.rstrip("\n").partition(" ")
                if kind == "P":
                    parent = parent or text
                elif kind in ("o", "s", "d", "x", "g", "e"):
                    events.append((kind, text))
        procs[name] = (parent, events)
    return procs


def git_reads(text, root, dirs):
    """('files', set) / ('names', None) / ('contents', None) / (None, None) of a git event."""
    words = text.split("\x1f")
    cwd, args = words[0], words[1:]
    repo, i = cwd, 0
    while i < len(args) and args[i].startswith("-"):
        if args[i] in ("-C", "-c") and i + 1 < len(args):
            if args[i] == "-C":
                repo = os.path.normpath(os.path.join(repo, args[i + 1]))
            i += 2
            continue
        if args[i].startswith("--git-dir") or args[i].startswith("--work-tree"):
            return "contents", None
        i += 1
    rel = os.path.relpath(repo, root)
    if rel == ".":
        rel = ""
    if rel.startswith("..") or rel not in dirs:
        return None, None
    sub, rest = (args[i], args[i + 1:]) if i < len(args) else ("", [])
    if sub in GIT_METADATA or not sub:
        return None, None
    if sub == "show":
        named = [a.split(":", 1)[1] for a in rest if ":" in a and not a.startswith("-")]
        if named and all(a.startswith("-") or ":" in a or re.fullmatch(r"[0-9a-f]{7,40}|HEAD[~^0-9]*", a) for a in rest):
            return "files", {os.path.normpath(os.path.join(rel, p)) for p in named}
        return "contents", None
    if sub == "check-ignore":
        return "files", {".gitignore"}
    if sub == "ls-files":
        return "names", None
    return "contents", None


def depinfo(deps_file, root):
    """The paths of this tree the dep-info files and build outputs a deps
    file names, or None when the deps file is missing."""
    try:
        lines = open(deps_file, errors="surrogateescape").read().split("\n")
    except OSError:
        return None
    return depinfo_lines(lines, root)


def depinfo_lines(lines, root):
    """The paths the `d <file.d>` and `b <output>` lines name."""
    paths = set()
    for line in lines:
        kind, _, f = line.partition(" ")
        try:
            text = open(f, errors="surrogateescape").read()
        except OSError:
            continue
        if kind == "d":
            for dl in text.replace("\\\n", " ").split("\n"):
                if ":" not in dl:
                    continue
                for w in re.split(r"(?<!\\) ", dl.split(":", 1)[1]):
                    w = w.replace("\\ ", " ").strip()
                    if w:
                        paths.add(os.path.normpath(w if os.path.isabs(w) else os.path.join(root, w)))
        elif kind == "b":
            for bl in text.split("\n"):
                m = re.match(r"cargo::?rerun-if-changed=(.*)$", bl)
                if m:
                    w = m.group(1)
                    paths.add(os.path.normpath(w if os.path.isabs(w) else os.path.join(root, w)))
    return paths


def unit_sources(fingerprints, root):
    """The sources of the cargo units whose fingerprint files were opened."""
    lines = []
    for f in fingerprints:
        m = re.match(r"(.*)/\.fingerprint/([^/]+)-([0-9a-f]{16})/", f)
        if not m:
            continue
        profile, pkg, h = m.groups()
        lines += ["d " + d for d in glob.glob(os.path.join(profile, "deps", "*-%s.d" % h))]
        lines += ["d " + d for d in glob.glob(os.path.join(profile, "build", "%s-%s" % (pkg, h), "*.d"))]
        lines.append("b " + os.path.join(profile, "build", "%s-%s" % (pkg, h), "output"))
    return depinfo_lines(lines, root)


def within(files, d):
    return {f for f in files if f.startswith(d + "/")}


def reduce(tdir, rows_file, commit, out):
    root = os.path.realpath(os.getcwd())
    files, dirs = tracked_tree()
    procs = read_events(tdir)
    children = {}
    for p, (parent, _) in procs.items():
        children.setdefault(parent, []).append(p)
    tree_paths, rows = [], []
    with open(rows_file, errors="surrogateescape") as f:
        for line in f:
            line = line.rstrip("\n")
            if line.startswith("#tree "):
                tree_paths.append(line[6:])
            elif line:
                rows.append(line.split("\t"))
    record = {}
    for fields in rows:
        label, verdict, proc, deps, program = fields[0], fields[1], fields[2], fields[3], fields[4:]
        if verdict != "ok":
            continue
        rfiles, rdirs, rgit, ran_cargo, units = set(), set(), set(), False, set()
        todo, seen = [proc], set()
        while todo:
            p = todo.pop()
            if p in seen:
                continue
            seen.add(p)
            todo += children.get(p, [])
            events = procs.get(p, (None, []))[1]
            exe = {os.path.basename(t) for k, t in events if k == "e"}
            is_cargo, is_git = "cargo" in exe, "git" in exe
            ran_cargo = ran_cargo or is_cargo
            for kind, text in events:
                if is_cargo and kind == "o" and "/.fingerprint/" in text:
                    units.add(text)
                # cargo's own looks, and all of git's: their reads are their
                # units' dep-info and their words
                if kind == "e" or (is_cargo and kind in ("s", "d")) or (is_git and kind in ("o", "s", "d")):
                    continue
                if kind == "g":
                    what, named = git_reads(text, root, dirs)
                    if what == "files":
                        rfiles |= named & files
                    elif what:
                        rgit.add(what)
                    continue
                path = os.path.normpath(text)
                if not path.startswith(root + "/"):
                    continue
                rel = path[len(root) + 1:]
                if rel in files:
                    rfiles.add(rel)
                elif rel in dirs and kind in ("d", "o"):
                    rdirs.add(rel)
        if proc not in procs:
            continue  # the trace saw nothing of the row: no record
        if any(w in files and w not in rfiles for w in program):
            continue  # the row's own program is not among its reads: not trusted
        if ran_cargo:
            tested = depinfo(deps, root)
            sources = (tested or set()) | unit_sources(units, root)
            if not sources:
                continue  # cargo ran and no dep-info names its sources: not trusted
            for path in sources:
                rel = path[len(root) + 1:] if path.startswith(root + "/") else None
                if rel in files:
                    rfiles.add(rel)
                elif rel in dirs:
                    rfiles |= within(files, rel)
            if tested is not None:  # cargo_test ran: its binaries' run-time reads
                for p in tree_paths:
                    rfiles |= {p} & files | within(files, p)
        record[label] = {"files": sorted(rfiles), "dirs": sorted(rdirs), "git": sorted(rgit)}
    with open(out, "w") as f:
        json.dump({"commit": commit, "rows": record}, f, separators=(",", ":"), sort_keys=True)
    return 0


def under(path, dirs):
    d = os.path.dirname(path)
    while d:
        if d in dirs:
            return True
        d = os.path.dirname(d)
    return False


def plan(record_file, stale_file, paths):
    with open(record_file) as f:
        record = json.load(f)
    commit = record["commit"]
    if subprocess.run(["git", "cat-file", "-e", commit + "^{commit}"], capture_output=True).returncode != 0:
        return 0  # the record's commit is not here: no row is valid
    at_record = set(git_lines("ls-tree", "-r", "--name-only", commit))
    with open(stale_file) as f:
        stale = set(line.rstrip("\n") for line in f)
    if "ALL" in stale:
        return 0
    wide = [p for p in paths if p not in at_record]
    exists_now = set(git_lines("ls-files", "--", *paths)) if paths else set()
    names_changed = any(p not in at_record or p not in exists_now for p in paths)
    for p in wide:
        print("wide %s" % p)
    for label, r in sorted(record["rows"].items()):
        if label in stale:
            continue
        print("valid %s" % label)
        rf, rd = set(r["files"]), set(r["dirs"])
        if ("contents" in r["git"] and paths) or ("names" in r["git"] and names_changed) or \
                any(p in rf or ((p in rd or under(p, rd)) and (p not in at_record or p not in exists_now))
                    for p in paths):
            print("want %s" % label)
    return 0


def main(argv):
    if len(argv) == 5 and argv[0] == "reduce":
        return reduce(*argv[1:])
    if len(argv) >= 3 and argv[0] == "plan":
        return plan(argv[1], argv[2], argv[3:])
    sys.exit(__doc__)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
