#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-row: row: tools   check_reads.py check: every read of the rows that ended in this recording run reaches its row
# gate-row: run: python3 -I tools/check_reads.py check
"""The files each gate row reads, recorded on main, and the rows a change reaches by them.

usage: tools/check_reads.py reduce <trace dir> <rows file> <commit> <out.json>
       tools/check_reads.py reduce-row <row trace dir> <row file> <out.json> [<fns file>]
       tools/check_reads.py merge <rows dir> <commit> <out.json>   (refused unless the recording run ended every row)
       tools/check_reads.py fold <previous record.json> <rows dir> <commit> <out.json> [<stale file>]
       tools/check_reads.py plan <record.json> <stale file> <base> <path>...
       tools/check_reads.py fns <record.json>
       tools/check_reads.py check [<record.json> [<selection.json>]]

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

    {"commit": <commit>, "rows": {<label>: {
        "files": [...], "dirs": [...], "probes": [...],
        "git": ["names"|"contents"], "ls_names": [...], "ls_contents": [...]}}}

- a tracked file the row opened, looked at or ran is in `files`; a tracked
  directory it listed (or opened) is in `dirs` (the top of the tree is "");
- a path of the tree that did not exist and the row looked at, opened or
  listed is in `probes` (`[ -f x ]`, an import that tries x.py, a test that
  reads a file when it is there): a new file at that path, or under it,
  can change the row. A path .gitignore ignores is not kept (build output,
  scratch); a new file there is not answered by the record (plan);
- a git command in the tree (its own opens and looks are not counted, its
  words are): commit metadata (rev-parse, log, describe, merge-base, ...)
  reads no file; `show <rev>:<path>` and `check-ignore` read the paths they
  name; `ls-files` reads the names of the paths under its pathspecs
  (`ls_names`), and their contents too (`ls_contents`) when an option
  prints more than names (`-s`, `--format`, `-m`, ...); a pathspec of the
  whole tree, or one with magic, is `names` or `contents` in `git`; any
  other command (grep, diff, cat-file, status, ...) reads every file
  (`contents`); a git command in a repository outside the tree (a
  self-test's own) is not the tree's, nor is one given the --git-dir of
  another repository; a pathspec naming a path .gitignore ignores is not
  kept (it names no tracked file);
- cargo: what cargo itself looks at or lists is not a read (it stats every
  file of a package to find its targets); a path it looked for and did not
  find is a probe (a `.cargo/config.toml`, a `build.rs`). The sources of
  the units are reads, from their dep-info (a fresh unit runs no compiler,
  so only its dep-info names them), with the build scripts'
  rerun-if-changed inputs (a directory one names is listed, with every
  directory under it: cargo reruns the script when anything in it
  changes). The units are those whose fingerprint cargo opened
  (`<target>/<profile>/.fingerprint/<package>-<hash>/`: the `deps/*-<hash>.d`
  and `build/<package>-<hash>/` beside it; in cargo's newer build-dir
  layout `<target>/<profile>/build/<package>/<hash>/{fingerprint,out,run}`:
  the dep-info in `out/`, the build script's output in `run/stdout`; the
  trace has the target directory's paths too), and those cargo_test wrote in the deps file. A
  row that ran cargo with no unit found has no record. Cargo's discovery
  of a package's targets (a listing of tests/, examples/, ...) is not in the
  record; plan answers a new file there by the package's manifest. A test binary's own
  reads at run time are traced like any program's: the recording run runs
  every binary, the test cache does not skip one (tools/check.sh cargo_test);
- a row has no record when it did not pass (a failed row's reads stop where
  it failed; a gap or a row left out ran nothing), and when a tracked file
  its command names is not among its reads: the trace did not see the row's
  own program, so it cannot be trusted to have seen the rest.

reduce-row: the same for one row, as it ends: <row trace dir> holds the
files of the row's own processes (check.sh exports ROWTRACE_DIR=<trace>/<n>
in the row's shell before its command, and the shim starts a file in the
new directory), <row file> is the row's line. It writes {<label>: {...}}
or {} (no record), and check.sh removes the row's trace. So the trace on
disk and in memory is that of one row, never the whole run's, and a run
cut short leaves the records of the rows that ended. (reduce, of one trace
of the whole run at its end, is what the first two nightlies with the
record ran: 2026-12-07 timed out at 5 h, 2026-12-08 lost its runner at
2 h 20 min, and neither left a record.) With <fns file> (one name per
line, check.sh's run_row: each function of the gate the row's shells ran
under its command), the row's record has `fns`, those names sorted
(issue #30781).

fns: for each row of the record that has `fns`, a line
`<label><TAB><name> <name>...` (the line ends after the tab when the row
ran no function of the gate): the functions tools/check.sh's listing of the
rows' definitions (YAKOGL_CHECK_ROW_FNS) takes as the row's, in place of
those its command's words name.

merge: the record of <commit> from the rows' records in <rows dir>
(*.json, reduce-row's): at the end of the run, and in the workflow when
the run did not get there.

fold: the record of <commit> from a recording run at <commit> that may have
been cut short (merge refuses such a run) and the record before it. Run it
in the checkout of <commit>. For each row label:

- the row passed in this run: its new record;
- it ended without a pass, or with a trace that cannot be trusted (its line
  <rows dir>/<n> is there, a record in <n>.json is not): none;
- it did not end in this run (it has no line in <rows dir>): its record in
  <previous record.json>, only if main's change from that record's commit
  to <commit> does not reach the row: plan, asked for that change, prints
  `valid <label>` and no `want <label>`, and no `every <path>`. Else none;
- <previous record.json> is missing or unreadable, or its commit is not in
  the clone: the rows of this run only.

A row's reads differ only when a file it read changes, or when a path it
lists or looked for appears or goes, and plan's rules cover each. So a kept
record holds at <commit> as it stands: the result has one commit, and plan,
tools/gate/change.sh and tools/gate/carry.sh use it like any other. It has
`"folded": true` beside `commit` and `rows`, which tells it from the partial
record of a run cut short. Two cases are stricter than plan. When the change
touches a .gitignore, no previous record is kept: a path the old one ignored
is not among the recorded probes, and the new one may track it. A record
that lists a directory <commit> no longer has is not kept: plan takes the
removal of a directory's last file as a change of the listing above it only.

<stale file> is plan's: one label a line, the rows whose definition differs
between the previous record's commit and <commit>, and those that are gone
(a label only one of the two commits has). Without the argument, or when
the file cannot be read, nothing is known about the definitions and no
previous record is kept; an empty file says that no definition changed. A
caller makes it from the two commits' own listings, <old> being the previous
record's commit, and leaves it out when a step fails:

    python3 -I tools/check_reads.py fns <previous record.json> > fns
    git show <old>:tools/check.sh > old-check.sh
    list() { YAKOGL_CHECK_ROW_FNS=$PWD/fns YAKOGL_CHECK_ROWS_AT=$2 \
      YAKOGL_CHECK_ROW_DEFS=1 YAKOGL_CHECK_ROOT=$PWD bash "$1"; }
    list old-check.sh <old> > old.defs; list tools/check.sh "" > new.defs
    grep -h '^rowdef' old.defs new.defs | cut -f2,3 | sort | uniq -u |
      cut -f1 | sort -u > <stale file>

(YAKOGL_CHECK_ROW_FNS unset when `fns` is empty). It is the comparison of
script_rows_changed in tools/gate/change.sh, which leaves out the labels
that are gone. As there, a listing counts only when it has its
`machinery<TAB>setup` line (it got to its end) and no label twice.

plan: the rows a change of <path>... (the diff from <base>, the merge base,
to the work tree) reaches by the record, for `tools/check.sh --changed`
(YAKOGL_CHECK_READS). <stale file> lists the labels whose definition
changed since the record's commit. Prints `valid <label>` for every row
of the record that is not stale, and for each valid row the change
reaches, `want <label>`, and `tests <label>` when it reaches the row only
through paths of tests/. The change's paths are taken against the record's
commit: a path that existed there reaches by what the rows read of it, a
path new since then as an added path. The change from the record's commit
to <base> (the drift) reaches no row by itself: `drift <paths> <added>`
counts it. When the change has a path new since the record, a file the
drift modified may name it: the rows that read such a file are reached
too (a whole word of the path or its basename; for a Python file or a
Rust file cargo takes as a target also its stem, as `import` and `--test`
name it; for any Rust file its module name, in a Rust file of its own
directory or of one above it; at <base>): `drift-new <new paths> <naming files> <rows>`. A row that started to read an existing
file through the drift is not seen until the next record. A row is
reached by:

- a changed path among its `files`, or matched by an `ls_contents`
  pathspec, or any changed path when it reads every file (`contents`);
- an added or removed path matched by an `ls_names` pathspec, or any added
  or removed path when it reads every name (`names`);
- an added or removed path that changes the listing of a directory in its
  `dirs`: the directory that holds the path's first component that is new
  (added) or gone (removed);
- an added path that is one of its `probes`, or under one;
- an added path cargo would find as a target of a package (cargo's
  discovery is not traced: a root tests/<t>.rs, tests/<t>/main.rs, the same
  under examples/, benches/, src/bin/; a package's build.rs, src/main.rs,
  src/lib.rs; any Cargo.toml or Cargo.lock): `wide <path>`. A target in a
  directory reaches the rows that built every target there (they read the
  roots of two or more of them: a whole-suite or `--all-targets` build);
  the row that builds just that target is new and runs anyway. Any other
  reaches the rows that read the package's Cargo.toml.

Why a new file reaches no other row: a row's run can only differ when
something it reads differs. A new file is read only by being listed (a
directory listing, `git ls-files`), by being looked for by its name (a
probe), or through a file the row already reads that names it, and that
file then changes too, in this diff or in the change since the record
(drift). An added path .gitignore ignores is the one the record cannot
answer for (its probes are not kept): `every <path>`, and check.sh runs
every row.

check: what each row read against what selects it (plan criterion c13). A
row's reads are its record in <record.json>; the reads it declares, by
which `--changed` selects it, are its record in <selection.json> (the
record a pull request's run is given; <record.json> itself when there is
no second file). For each read of each row of <record.json>, a change of
that path must reach the row by plan's rules (Change.reaches) on the
selection: a file it read, modified; a new name in a directory it listed;
the path it looked for, added; a pathspec of `git ls-files` or `git grep`,
or the whole tree's names or contents, read in the selection by the same or
a wider one. A row the selection has no record of runs for any change, so
its reads are covered. Each read that is not covered is a line

    row <label> reads tracked path <path> (<kind>), not covered

(`looks for path` for a probe, `every tracked path's names|contents` for a
git read of the whole tree) and the exit is 1; otherwise 0. The paths are
taken in the tree of <record.json>'s commit, which must be here. With no
file (its gate row, declared above): a row of a recording run
(tools/check.sh with YAKOGL_CHECK_READS_RECORD; its rows see
YAKOGL_CHECK_READS_PRELOADED) checks the records of the rows that have
ended so far in that run (<dir>/rows/*.json, reduce-row's) at HEAD, each
against itself: that plan's rules reach a row by every kind of read the
recording gives it. Outside a recording run there is no record to check:
it says so and exits 0. The comparison with the record a pull request
selects by (two files) is the self-test's (tools/check_reads_selftest.sh,
the c35b3702 case): a row's checks do not see that record (tools/check.sh
unsets YAKOGL_CHECK_READS before the rows).

The check is one pass over the record: each selection row's reads are made
into sets once (Cover), and each read is a lookup in them, Change.reaches'
rule for a change of that one path. Building a Change per read (it copies
the whole tree) took about 38 ms a read, about 18 hours on the nightly's
record of 2026-12-22 (1543 rows, 1,686,246 reads), and 0e958d2a8 reverted
the mode for it. The self-test checks a record of that size in a bound.
"""
import contextlib
import fnmatch
import glob
import io
import json
import os
import re
import subprocess
import sys

# git commands that read no file of the tree, only commits, refs and settings
GIT_METADATA = {"rev-parse", "log", "describe", "merge-base", "rev-list", "symbolic-ref", "config", "var",
                "version", "--version", "branch", "worktree", "for-each-ref", "show-ref", "init"}
# `git ls-files` options that print the names and nothing else; any other
# option (-s, --stage, -m, --format, --eol, --debug, -t, ...) prints what
# depends on the files' contents too
LS_NAMES_LONG = {"--cached", "--others", "--ignored", "--deleted", "--directory", "--no-empty-directory",
                 "--exclude-standard", "--full-name", "--error-unmatch", "--recurse-submodules", "--sparse",
                 "--deduplicate", "--exclude", "--exclude-from", "--exclude-per-directory"}
LS_NAMES_SHORT = set("zcoid")
LS_ARG = {"-x", "-X", "--exclude", "--exclude-from", "--exclude-per-directory"}
# the targets cargo finds in a package's directory (target auto-discovery)
CARGO_TARGET = re.compile(r"(?:tests|examples|benches|src/bin)/[^/]+(?:\.rs|/main\.rs)|build\.rs|src/main\.rs|src/lib\.rs")


def git_lines(*args, stdin=None):
    out = subprocess.run(["git"] + list(args), capture_output=True, text=True, input=stdin)
    if out.returncode != 0:
        sys.exit("check_reads.py: git %s failed: %s" % (" ".join(args), out.stderr.strip()))
    return [line for line in out.stdout.split("\n") if line]


def dirs_of(files):
    dirs = {""}
    for p in files:
        d = os.path.dirname(p)
        while d and d not in dirs:
            dirs.add(d)
            d = os.path.dirname(d)
    return dirs


def tree_at(commit):
    files = set(git_lines("ls-tree", "-r", "--name-only", commit))
    return files, dirs_of(files)


def ignored(paths):
    """The paths .gitignore ignores, of those given, tracked or not."""
    if not paths:
        return set()
    out = subprocess.run(["git", "check-ignore", "--no-index", "--stdin", "-z"], capture_output=True,
                         input="\0".join(paths) + "\0", text=True, errors="surrogateescape")
    if out.returncode not in (0, 1):
        sys.exit("check_reads.py: git check-ignore failed: %s" % out.stderr.strip())
    return set(p for p in out.stdout.split("\0") if p)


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


def pathspecs(rel, words):
    """The repo-relative pathspecs of an ls-files run in <rel>, "" for the
    whole tree (none given, `.` at the top, or one with magic)."""
    if not words:
        return [""]
    out = []
    for w in words:
        if w.startswith(":"):
            return [""]
        p = os.path.normpath(os.path.join(rel, w))
        if p in (".", "") or p.startswith(".."):
            return [""]
        out.append(p)
    return out


def ls_files(rest, rel):
    """('names'|'contents', pathspecs) of `git ls-files <rest>` run in <rel>."""
    what, words, i = "names", [], 0
    while i < len(rest):
        a = rest[i]
        i += 1
        if a == "--":
            words += rest[i:]
            break
        if not a.startswith("-") or a == "-":
            words.append(a)
            continue
        if a.startswith("--"):
            name = a.split("=", 1)[0]
            if name not in LS_NAMES_LONG:
                what = "contents"
            if name in LS_ARG and "=" not in a:
                i += 1
            continue
        # a cluster of short options; x and X take the rest or the next word
        for j, c in enumerate(a[1:]):
            if c in "xX":
                if j == len(a) - 2:
                    i += 1
                break
            if c not in LS_NAMES_SHORT:
                what = "contents"
    return what, pathspecs(rel, words)


def git_reads(text, root, dirs):
    """What a git event reads: ('files', set), ('names'|'contents', None) for
    the whole tree, ('ls_names'|'ls_contents', [pathspec]) or (None, None)."""
    words = text.split("\x1f")
    cwd, args = words[0], words[1:]
    repo, i = cwd, 0
    while i < len(args) and args[i].startswith("-"):
        if args[i] in ("-C", "-c") and i + 1 < len(args):
            if args[i] == "-C":
                repo = os.path.normpath(os.path.join(repo, args[i + 1]))
            i += 2
            continue
        if args[i].startswith(("--git-dir", "--work-tree")):
            # a --git-dir other than the tree's names another repository:
            # it reads nothing of the tree (Mesa's build asks its own)
            name, eq, value = args[i].partition("=")
            if not eq and i + 1 < len(args):
                value = args[i + 1]
            if name == "--git-dir" and os.path.normpath(os.path.join(repo, value)) != os.path.join(root, ".git"):
                return None, None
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
        what, specs = ls_files(rest, rel)
        if "" in specs:
            return what, None
        return "ls_" + what, specs
    if sub == "grep":
        specs = grep_specs(rest, rel)
        if specs is None or "" in specs:
            return "contents", None
        return "ls_contents", specs
    return "contents", None


# `git grep` options that take the next word when not joined to it
GREP_ARG = {"-e", "-A", "-B", "-C", "-m", "--max-depth", "--threads", "--max-count", "--after-context",
            "--before-context", "--context"}


def grep_specs(rest, rel):
    """The pathspecs of `git grep <rest>` run in <rel>: it reads the contents
    of the tracked files they match (check.sh's tools/check_rows.py runs
    `git grep ... -- '*.rs'` at each start). None when it may read more or
    other than that: no `--`, a revision or a pattern file before it, or
    untracked files (--untracked, --no-index, --no-exclude-standard)."""
    if "--" not in rest:
        return None
    opts, words, has_e = rest[:rest.index("--")], rest[rest.index("--") + 1:], False
    positional, i = [], 0
    while i < len(opts):
        a = opts[i]
        i += 1
        if a in ("-f", "--untracked", "--no-index", "--no-exclude-standard", "--recurse-submodules") or \
                a.startswith("--file") or a.startswith("-O") or a.startswith("--open-files-in-pager"):
            return None
        if a == "-e" or a.startswith("--regexp"):
            has_e = True
        if a in GREP_ARG:
            i += 1
            continue
        if not a.startswith("-") or a == "-":
            positional.append(a)
    # the pattern is the first word unless -e gave it; any other is a revision
    if len(positional) > (0 if has_e else 1):
        return None
    return pathspecs(rel, words)


def depinfo(deps_file, root):
    """The paths of this tree the dep-info files and build outputs a deps
    file names, ({sources}, {rerun-if-changed inputs}), or None when the
    deps file is missing."""
    try:
        lines = open(deps_file, errors="surrogateescape").read().split("\n")
    except OSError:
        return None
    return depinfo_lines(lines, root)


def depinfo_lines(lines, root):
    """The paths the `d <file.d>` and `b <output>` lines name."""
    sources, inputs = set(), set()
    for line in lines:
        kind, _, f = line.partition(" ")
        text = None
        # a build script's output: <dir>/output (the old layout), or what cargo's
        # new build-dir layout writes beside it, <dir>/run/stdout
        for cand in (f, os.path.join(os.path.dirname(f), "run", "stdout")) if kind == "b" and os.path.basename(f) == "output" else (f,):
            try:
                text = open(cand, errors="surrogateescape").read()
                break
            except OSError:
                pass
        if text is None:
            continue
        if kind == "d":
            for dl in text.replace("\\\n", " ").split("\n"):
                # `# env-dep:NAME=value` lines name variables, not files
                if ":" not in dl or dl.startswith("#"):
                    continue
                for w in re.split(r"(?<!\\) ", dl.split(":", 1)[1]):
                    w = w.replace("\\ ", " ").strip()
                    if w:
                        sources.add(os.path.normpath(w if os.path.isabs(w) else os.path.join(root, w)))
        elif kind == "b":  # output or run/stdout
            for bl in text.split("\n"):
                m = re.match(r"cargo::?rerun-if-changed=(.*)$", bl)
                if m:
                    w = m.group(1)
                    inputs.add(os.path.normpath(w if os.path.isabs(w) else os.path.join(root, w)))
    return sources, inputs


def unit_sources(fingerprints, root):
    """The sources of the cargo units whose fingerprint files were opened."""
    lines = []
    for f in fingerprints:
        # the old layout: <profile>/.fingerprint/<pkg>-<hash>/, the dep-info in
        # <profile>/deps and <profile>/build/<pkg>-<hash>/, the build script's
        # output in <profile>/build/<pkg>-<hash>/output
        m = re.match(r"(.*)/\.fingerprint/([^/]+)-([0-9a-f]{16})/", f)
        if m:
            profile, pkg, h = m.groups()
            lines += ["d " + d for d in glob.glob(os.path.join(profile, "deps", "*-%s.d" % h))]
            lines += ["d " + d for d in glob.glob(os.path.join(profile, "build", "%s-%s" % (pkg, h), "*.d"))]
            lines.append("b " + os.path.join(profile, "build", "%s-%s" % (pkg, h), "output"))
            continue
        # the new layout: <profile>/build/<pkg>/<hash>/{fingerprint,out,run}/,
        # the dep-info in out/, the build script's output in run/stdout
        m = re.match(r"(.*/build/[^/]+/[0-9a-f]{16})/fingerprint/", f)
        if m:
            unit = m.group(1)
            lines += ["d " + d for d in glob.glob(os.path.join(unit, "out", "*.d"))]
            lines.append("b " + os.path.join(unit, "run", "stdout"))
    return depinfo_lines(lines, root)


def within(paths, d):
    return {f for f in paths if d == "" or f.startswith(d + "/")}


def read_rows(rows_file):
    rows = []
    with open(rows_file, errors="surrogateescape") as f:
        for line in f:
            line = line.rstrip("\n")
            if line and not line.startswith("#"):
                rows.append(line.split("\t"))
    return rows


def rel_of(path, root):
    path = os.path.normpath(path)
    if path == root:
        return ""
    return path[len(root) + 1:] if path.startswith(root + "/") else None


def row_reads(fields, procs, tree, root, files, dirs):
    """The record of one row (a dict of sets), or None when it has none.
    <procs> holds the row's process files, <tree> those of its process tree."""
    label, verdict, proc, deps, program = fields[0], fields[1], fields[2], fields[3], fields[4:]
    if verdict != "ok":
        return None
    r = {"files": set(), "dirs": set(), "probes": set(), "git": set(), "ls_names": set(), "ls_contents": set()}
    ran_cargo, units = False, set()
    for p in tree:
        events = procs.get(p, (None, []))[1]
        exe = {os.path.basename(t) for k, t in events if k == "e"}
        is_cargo, is_git = "cargo" in exe, "git" in exe
        ran_cargo = ran_cargo or is_cargo
        for kind, text in events:
            if is_cargo and kind == "o" and ("/.fingerprint/" in text or "/fingerprint/" in text):
                units.add(text)
            # all of git's opens and looks: its reads are its words
            if kind == "e" or (is_git and kind in ("o", "s", "d")):
                continue
            if kind == "g":
                what, named = git_reads(text, root, dirs)
                if what == "files":
                    r["files"] |= named & files
                elif what in ("ls_names", "ls_contents"):
                    r[what] |= set(named)
                elif what:
                    r["git"].add(what)
                continue
            rel = rel_of(text, root)
            if rel is None or rel == ".git" or rel.startswith(".git/"):
                continue
            if rel in files or rel in dirs:
                # cargo's own looks and listings: its reads are its units'
                if is_cargo and kind in ("s", "d"):
                    continue
                if rel in files:
                    r["files"].add(rel)
                elif kind in ("d", "o"):
                    r["dirs"].add(rel)
            else:
                r["probes"].add(rel)
    if proc not in procs:
        return None  # the trace saw nothing of the row: no record
    if any(w in files and w not in r["files"] for w in program):
        return None  # the row's own program is not among its reads: not trusted
    if ran_cargo:
        tested = depinfo(deps, root)
        built = unit_sources(units, root)
        sources = (tested[0] if tested else set()) | built[0]
        inputs = (tested[1] if tested else set()) | built[1]
        if not sources:
            return None  # cargo ran and no dep-info names its sources: not trusted
        for path in sources | inputs:
            rel = rel_of(path, root)
            if rel is None:
                continue
            if rel in files:
                r["files"].add(rel)
            elif rel in dirs:
                # cargo reruns a build script when anything under a
                # directory it names changes: the files and the listings
                r["files"] |= within(files, rel)
                r["dirs"] |= within(dirs, rel) | {rel}
            else:
                r["probes"].add(rel)
    # the probes .gitignore ignores are build output and scratch, not kept,
    # and so are the pathspecs that name such a path (a self-test asking
    # whether its scratch file is tracked)
    r["probes"] -= ignored(sorted(p for p in r["probes"] if p))
    for k in ("ls_names", "ls_contents"):
        r[k] -= ignored(sorted(p for p in r[k] if p and not any(c in p for c in "*?[")))
    return {k: sorted(v) for k, v in r.items()}


def write_record(commit, rows_out, out, **marks):
    tmp = out + ".tmp"
    with open(tmp, "w") as f:
        json.dump({"commit": commit, "rows": rows_out, **marks}, f, separators=(",", ":"), sort_keys=True)
    os.replace(tmp, out)


def reduce(tdir, rows_file, commit, out):
    """The record of every row of <rows file> from one trace directory of
    every process: a row's process tree by the parent lines."""
    root = os.path.realpath(os.getcwd())
    files = set(git_lines("ls-files"))
    dirs = dirs_of(files)
    procs = read_events(tdir)
    children = {}
    for p, (parent, _) in procs.items():
        children.setdefault(parent, []).append(p)
    rows_out = {}
    for fields in read_rows(rows_file):
        tree, todo = set(), [fields[2]]
        while todo:
            p = todo.pop()
            if p not in tree:
                tree.add(p)
                todo += children.get(p, [])
        r = row_reads(fields, procs, tree, root, files, dirs)
        if r is not None:
            rows_out[fields[0]] = r
    write_record(commit, rows_out, out)
    return 0


def reduce_row(tdir, row_file, out, fns_file=None):
    """One row's record, from the trace directory of its own processes
    (tools/check.sh gives each row one, ROWTRACE_DIR): every file there is
    of the row's process tree. Writes {label: record} to <out>, or {} when
    the row has no record. <fns_file>: the functions of the gate the row's
    shells ran (`fns`), when check.sh wrote it."""
    root = os.path.realpath(os.getcwd())
    files = set(git_lines("ls-files"))
    dirs = dirs_of(files)
    procs = read_events(tdir) if os.path.isdir(tdir) else {}
    rows_out = {}
    for fields in read_rows(row_file):
        r = row_reads(fields, procs, procs.keys(), root, files, dirs)
        if r is not None:
            # no file: the row's functions are not known, and its
            # definition stays the one its command's words name
            if fns_file is not None and os.path.isfile(fns_file):
                with open(fns_file, errors="surrogateescape") as f:
                    r["fns"] = sorted({w for w in f.read().split("\n") if w})
            rows_out[fields[0]] = r
    tmp = out + ".tmp"
    with open(tmp, "w") as f:
        json.dump(rows_out, f, separators=(",", ":"), sort_keys=True)
    os.replace(tmp, out)
    return 0


def fns(record_file):
    """The functions each row of the record ran, for the listing of the
    rows' definitions (tools/gate/defs.sh, YAKOGL_CHECK_ROW_FNS)."""
    with open(record_file) as f:
        rows = json.load(f)["rows"]
    for label, r in sorted(rows.items()):
        if "fns" in r and "\t" not in label and "\n" not in label:
            print("%s\t%s" % (label, " ".join(r["fns"])))
    return 0


def run_name():
    """The run a merge belongs to, for its messages: the CI run (the
    workflow's name and number) or, outside CI, the host's own."""
    env = os.environ.get
    if env("GITHUB_RUN_ID"):
        return "run %s of %s (%s)" % (env("GITHUB_RUN_ID"), env("GITHUB_WORKFLOW", "?"), env("GITHUB_EVENT_NAME", "?"))
    return "a run outside CI"


def run_complete(rows_dir):
    """True when <rows dir> is the one of the recording run this process
    belongs to and that run got to its end. tools/check.sh merges the rows'
    records in its summary, which every row has ended before (a row is run
    or left, none is still running), and there only: the shell that
    summarises has the run's own YAKOGL_CHECK_READS_PRELOADED and
    YAKOGL_CHECK_READS_OWNER. A run cut short (the job's time limit, a lost
    runner, a failed step) never gets to its summary, and the workflow
    merges what ended from a shell of its own, without them: the record of
    such a run is partial and has dropped readers."""
    top = os.environ.get("YAKOGL_CHECK_READS_PRELOADED", "")
    if not top or not os.environ.get("YAKOGL_CHECK_READS_OWNER"):
        return False
    return os.path.realpath(rows_dir) == os.path.realpath(os.path.join(top, "rows"))


def fold(rows_dir):
    """The rows of the records reduce-row wrote (<rows dir>/*.json), folded
    into one dict, whether or not their run has ended. merge keeps a record
    of them only from a finished run; tools/check_scope_readers.py, a row of
    the run itself, reads the rows that have ended so far and keeps
    nothing."""
    rows_out = {}
    for name in sorted(os.listdir(rows_dir)):
        if name.endswith(".json"):
            with open(os.path.join(rows_dir, name)) as f:
                rows_out.update(json.load(f))
    return rows_out


def merge(rows_dir, commit, out):
    """The record of <commit> from the rows' records reduce-row wrote
    (<rows dir>/*.json), of a run that ended every row only: a record
    folded from a run cut short (a cancelled nightly) has lost the readers
    of the rows that never ended, and a pull request that used it would not
    reach their rows. Such a run is refused, its message names it, and no
    <out.json> is left (a stale one is removed): a --changed run then finds
    no record from this run, and uses the last complete one or, with none,
    what tools/gate/change.sh does without a record (every row)."""
    if not run_complete(rows_dir):
        try:
            os.remove(out)
        except FileNotFoundError:
            pass
        print("check_reads.py: merge refused: %s did not run every row to its end (%s is not the rows "
              "directory of a finished recording run): no record of %s is kept"
              % (run_name(), rows_dir, commit[:10]))
        return 1
    rows_out = fold(rows_dir)
    write_record(commit, rows_out, out)
    print("check_reads.py: the record of %s: %d row(s)" % (commit[:10], len(rows_out)))
    return 0


def have_commit(commit):
    return subprocess.run(["git", "cat-file", "-e", commit + "^{commit}"], capture_output=True).returncode == 0


def previous_record(record_file):
    """(record, "") of the record fold starts from, or (None, why not)."""
    try:
        with open(record_file) as f:
            record = json.load(f)
        commit, rows = record["commit"], record["rows"]
        if not isinstance(commit, str) or not all(isinstance(r, dict) for r in rows.values()):
            raise ValueError("not a reads record")
    except (OSError, ValueError, KeyError, TypeError, AttributeError) as e:
        return None, "the previous record %s is missing or unreadable (%s)" % (record_file, e)
    if not have_commit(commit):
        return None, "the previous record's commit %s is not here" % commit[:10]
    return record, ""


def unreached(record_file, record, commit, stale_file):
    """(labels, ""): the rows of the previous record that main's change from
    its commit to <commit> does not reach, by plan itself; or (set(), why
    none is kept)."""
    if stale_file is None or not os.path.isfile(stale_file) or not os.access(stale_file, os.R_OK):
        return set(), "no list of the rows whose definition changed"
    moved = git_lines("diff", "--no-renames", "--name-only", record["commit"], commit)
    if any(os.path.basename(p) == ".gitignore" for p in moved):
        return set(), "the change touches a .gitignore"
    files, dirs = tree_at(commit)
    said = io.StringIO()
    with contextlib.redirect_stdout(said):
        # the previous record's commit as the base: the whole change is the
        # diff, none of it drift, which reaches no row
        plan(record_file, stale_file, record["commit"], moved, after=files)
    valid, want = set(), set()
    for line in said.getvalue().split("\n"):
        word, _, rest = line.partition(" ")
        if word == "every":
            return set(), "the change adds %s, which .gitignore ignores" % rest
        if word in ("valid", "want"):
            (valid if word == "valid" else want).add(rest)
    return {label for label in valid - want if dirs.issuperset(record["rows"][label].get("dirs", []))}, ""


def fold_record(record_file, rows_dir, commit, out, stale_file=None):
    """The subcommand fold (see the module's header): the rows of this run
    that passed, and of those that did not end in it the previous record's
    that main's change since does not reach."""
    if not os.path.isdir(rows_dir):
        sys.exit("check_reads.py: fold: no rows directory %s" % rows_dir)
    if not have_commit(commit):
        sys.exit("check_reads.py: fold: the commit %s is not here" % commit)
    commit = git_lines("rev-parse", commit + "^{commit}")[0]
    passed = fold(rows_dir)
    # a row's line (<n>) is written as it ends, whatever its verdict
    ended = {fields[0] for name in os.listdir(rows_dir) if name.isdigit()
             for fields in read_rows(os.path.join(rows_dir, name))} | set(passed)
    kept = {}
    record, why = previous_record(record_file)
    if record is not None:
        labels, why = unreached(record_file, record, commit, stale_file)
        kept = {label: record["rows"][label] for label in labels - ended}
    write_record(commit, {**kept, **passed}, out, folded=True)
    print("check_reads.py: the folded record of %s: %d row(s) passed in this run, %d ended without a record, %s"
          % (commit[:10], len(passed), len(ended) - len(passed),
             "none kept: " + why if why else "%d of %d kept from the record of %s"
             % (len(kept), len(record["rows"]), record["commit"][:10])))
    return 0


def spec_match(path, spec):
    """git's pathspec match, widened: the path or one of its directories
    matches the spec as a prefix or as a glob (`*` matches `/` too)."""
    if spec == "" or path == spec or path.startswith(spec + "/"):
        return True
    if not any(c in spec for c in "*?["):
        return False
    p = path
    while p:
        if fnmatch.fnmatchcase(p, spec):
            return True
        p = os.path.dirname(p)
    return False


def listing_dir(path, tree):
    """The directory whose listing an added (removed) path changes: the one
    that holds the path's first component that is not in <tree>, the tree
    before (after) the change."""
    parts = path.split("/")
    for n in range(1, len(parts) + 1):
        if "/".join(parts[:n]) not in tree:
            return "/".join(parts[:n - 1])
    return None


class Change:
    """The paths of a change against the tree before it (files, dirs): a
    path not in it is added, one in it that does not exist after (not in
    <exists_after>) removed, any other modified."""

    def __init__(self, before, paths, exists_after):
        bfiles, bdirs = before
        self.mod, self.add, self.rem = [], [], []
        for p in paths:
            if p not in bfiles:
                self.add.append(p)
            else:
                (self.mod if p in exists_after else self.rem).append(p)
        afiles = (bfiles - set(self.rem)) | set(self.add)
        self.after = (afiles, dirs_of(afiles))
        self.changed = self.mod + self.add + self.rem
        self.named = self.add + self.rem
        self.listings = {listing_dir(p, bfiles | bdirs) for p in self.add} | \
            {listing_dir(p, self.after[0] | self.after[1]) for p in self.rem}
        self.new = set()  # the added paths and the directories above them
        for p in self.add:
            while p and p not in self.new:
                self.new.add(p)
                p = os.path.dirname(p)

    def reaches(self, r):
        if not self.changed:
            return False
        git = set(r.get("git", []))
        if "contents" in git or ("names" in git and self.named):
            return True
        if not self.new.isdisjoint(r.get("probes", [])) or not self.listings.isdisjoint(r.get("dirs", [])):
            return True
        rf = set(r.get("files", []))
        if any(p in rf for p in self.changed):
            return True
        if any(spec_match(p, s) for s in r.get("ls_contents", []) for p in self.changed):
            return True
        return any(spec_match(p, s) for s in r.get("ls_names", []) for p in self.named)


def cargo_target(path, packages):
    """Whether cargo would find <path> as a target of a package (or it is a
    manifest or lock file): cargo's discovery is not traced."""
    if os.path.basename(path) in ("Cargo.toml", "Cargo.lock"):
        return True
    for pkg in packages:
        rest = path if pkg == "" else path[len(pkg) + 1:] if path.startswith(pkg + "/") else None
        if rest is not None and CARGO_TARGET.fullmatch(rest):
            return True
    return False


TARGET_DIR = re.compile(r"(tests|examples|benches|src/bin)/")


def builds_all(read, target_dirs):
    """Whether the files a row read hold the roots of two or more targets of
    one of <target_dirs>: it built every target there."""
    for td in target_dirs:
        pat = re.compile(re.escape(td) + r"/[^/]+(?:\.rs|/main\.rs)")
        if sum(1 for f in read if pat.fullmatch(f)) >= 2:
            return True
    return False


def name_terms(path, target=True):
    """The words a file names a path by, as two sets: those any file may
    name it by, and those only a Rust file of a directory above it does.

    Everywhere: the path and its basename; for a Python file also its stem
    (`import` a module) and for a Rust file cargo takes as a target
    (<target>, cargo_target) its stem (`--test <stem>`). No other file is
    named by its stem everywhere: the stem of a data file is an ordinary
    word (`cases` of cases.tsv, `slice` of slice.txt), and so is that of
    many a module (`tests` of draw/tests.rs, `state`, `draw`), and the files
    that have that word do not name the file.

    From above: a Rust file's module name, bare and as `mod <name>`: its
    stem, or for <dir>/mod.rs the directory's name. rustc resolves
    `mod <name>;` to a file of the declaring file's own directory or of one
    below it; a module reached by #[path] or include! is named by its
    basename."""
    base = os.path.basename(path)
    stem, ext = os.path.splitext(base)
    terms, above = {path, base}, set()
    if ext == ".rs":
        name = os.path.basename(os.path.dirname(path)) if base == "mod.rs" else stem
        if name:
            above = {name, "mod " + name}
        if target and base != "mod.rs":
            terms.add(stem)
    elif ext == ".py":
        terms.add(stem)
    return {t for t in terms if t}, above


def grep_files(base, files, terms):
    """The <files> whose text at <base> has one of <terms> as a whole word
    (git grep -w -F)."""
    args = ["grep", "-l", "-I", "-w", "-F"]
    for t in sorted(terms):
        args += ["-e", t]
    out = set()
    files = sorted(files)
    for i in range(0, len(files), 500):
        res = subprocess.run(["git"] + args + [base, "--"] + [":(literal)" + f for f in files[i:i + 500]],
                             capture_output=True, text=True)
        if res.returncode > 1:  # 1: no file names one
            sys.exit("check_reads.py: git grep at %s failed: %s" % (base, res.stderr.strip()))
        out |= {line[len(base) + 1:] for line in res.stdout.split("\n") if line.startswith(base + ":")}
    return out


def naming_files(base, files, new_paths, packages):
    """The <files> whose text at <base> names one of <new_paths>
    (name_terms)."""
    terms, above = set(), {}
    for p in new_paths:
        everywhere, module = name_terms(p, cargo_target(p, packages))
        terms |= everywhere
        if module:
            above.setdefault(os.path.dirname(p), set()).update(module)
    out = grep_files(base, files, terms) if terms else set()
    for d, module in above.items():
        over = {f for f in files if f.endswith(".rs") and (d + "/").startswith(f[:f.rfind("/") + 1])}
        out |= grep_files(base, over, module)
    return out


def reads_any(r, files):
    """Whether the row read the contents of one of <files>."""
    if not files:
        return False
    if "contents" in r.get("git", []):
        return True
    rf = set(r.get("files", []))
    return not rf.isdisjoint(files) or \
        any(spec_match(p, s) for s in r.get("ls_contents", []) for p in files)


def plan(record_file, stale_file, base, paths, after=None):
    """See the module's header. <after>: the files of the tree after the
    change; the work tree's when None."""
    with open(record_file) as f:
        record = json.load(f)
    commit = record["commit"]
    if subprocess.run(["git", "cat-file", "-e", commit + "^{commit}"], capture_output=True).returncode != 0:
        return 0  # the record's commit is not here: no row is valid
    with open(stale_file) as f:
        stale = set(line.rstrip("\n") for line in f)
    at_record = tree_at(commit)
    # the change's paths against the record's tree: a path that existed
    # there reaches the rows that read it, one that did not the rows that
    # list its directory, looked for it or match it by a pathspec
    if after is not None:
        exists_now = after
    else:
        exists_now = set(git_lines("ls-files", "--", *paths)) | {p for p in paths if os.path.lexists(p)} if paths else set()
    c = Change(at_record, paths, exists_now)
    # the change from the record's commit to the base (drift) reaches no row
    # by itself. A path new since the record is read by a row only through
    # a listing, a lookup or a pathspec (c.reaches) or through a file that
    # names it: the rows that read a file the drift modified and whose text
    # at the base names the new path run too.
    drifted = bool(base) and \
        git_lines("rev-parse", base + "^{commit}")[0] != git_lines("rev-parse", commit + "^{commit}")[0]
    before, drift = tree_at(base) if drifted else at_record, set()
    packages = {os.path.dirname(p) for p in before[0] | c.after[0] if os.path.basename(p) == "Cargo.toml"}
    if drifted:
        moved = git_lines("diff", "--no-renames", "--name-only", commit, base)
        d = Change(at_record, moved, before[0])
        print("drift %d %d" % (len(moved), len(d.add)))
        if c.add and d.mod:
            namers = naming_files(base, d.mod, c.add, packages)
            drift = {label for label, r in record["rows"].items() if reads_any(r, namers)}
            print("drift-new %d %d %d" % (len(c.add), len(namers), len(drift)))
    unignored = set(c.add) - ignored(c.add)
    # an added target cargo finds (its discovery is not traced): a target of
    # a directory (tests/, examples/, benches/, src/bin/) reaches the rows
    # that built every target there (they read two or more of its targets'
    # roots); a manifest, a lock file, build.rs, src/main.rs or src/lib.rs
    # the rows that read the package's manifest. From the paths outside
    # tests/ and from all of them.
    manifests, manifests_out = set(), set()
    target_dirs, target_dirs_out = set(), set()
    for p in c.add:
        if p not in unignored:
            print("every %s" % p)
        elif cargo_target(p, packages):
            print("wide %s" % p)
            pkg = max((k for k in packages if k == "" or p.startswith(k + "/")), key=len)
            rest = p[len(pkg) + 1:] if pkg else p
            m = TARGET_DIR.match(rest)
            if m and os.path.basename(p) not in ("Cargo.toml", "Cargo.lock"):
                td = os.path.join(pkg, m.group(1))
                target_dirs.add(td)
                if not p.startswith("tests/"):
                    target_dirs_out.add(td)
            else:
                manifests.add(os.path.join(pkg, "Cargo.toml"))
                if not p.startswith("tests/"):
                    manifests_out.add(os.path.join(pkg, "Cargo.toml"))
    outside = [p for p in paths if not p.startswith("tests/")]
    c_out = Change(at_record, outside, exists_now) if len(outside) < len(paths) else None
    for label, r in sorted(record["rows"].items()):
        if label in stale:
            continue
        print("valid %s" % label)
        read = set(r.get("files", []))
        builds = builds_all(read, target_dirs)
        if c.reaches(r) or label in drift or not manifests.isdisjoint(read) or builds:
            print("want %s" % label)
            # reached only through the paths of tests/
            if c_out is not None and not c_out.reaches(r) and manifests_out.isdisjoint(read) and \
                    not builds_all(read, target_dirs_out) and label not in drift:
                print("tests %s" % label)
    return 0


class Cover:
    """The reads by which a change of one path reaches a row of the
    selection record (<s>, the row's record): plan's rule, Change.reaches,
    taken for a change of a single path. Built once per row, then one
    lookup per read: a Change built per read copies the whole tree (its
    tree after the change), which took about 38 ms a read on the nightly's
    record (1,686,246 reads)."""

    def __init__(self, s, before):
        self.before = before
        self.git = set(s.get("git", []))
        self.contents = "contents" in self.git
        self.names = "names" in self.git
        self.files = set(s.get("files", []))
        self.dirs = set(s.get("dirs", []))
        self.probes = set(s.get("probes", []))
        self.ls_contents = list(s.get("ls_contents", []))
        self.ls_contents_set = set(self.ls_contents)
        self.ls_names = list(s.get("ls_names", []))
        self.ls_names_set = set(self.ls_names)

    def _listing(self, path):
        # listing_dir(path, files | dirs) of the tree before, without the union
        bfiles, bdirs = self.before
        parts = path.split("/")
        for n in range(1, len(parts) + 1):
            p = "/".join(parts[:n])
            if p not in bfiles and p not in bdirs:
                return "/".join(parts[:n - 1])
        return None

    def change(self, path):
        """Whether Change(before, [path], {path}).reaches(the row): a path
        of the tree before, modified; any other, added."""
        if self.contents:
            return True
        if path in self.files:
            return True
        if any(spec_match(path, sp) for sp in self.ls_contents):
            return True
        if path in self.before[0]:
            return False  # modified: named by no listing, probe or names read
        # added: its name, the listing it enters, the probes of it and the
        # directories above it, and the names pathspecs
        if self.names:
            return True
        if self.probes:
            p = path
            while p:
                if p in self.probes:
                    return True
                p = os.path.dirname(p)
        if self.dirs and self._listing(path) in self.dirs:
            return True
        return any(spec_match(path, sp) for sp in self.ls_names)

    def read(self, kind, path):
        """Whether a change of the tracked path the read (<kind>, <path>)
        names reaches the row."""
        if kind in ("files", "probes"):
            # the file modified; the path looked for, added (or modified,
            # when it is in the tree)
            return self.change(path)
        if kind == "dirs":
            # a new name in the directory changes its listing
            new = os.path.join(path, "check-reads-new-name") if path else "check-reads-new-name"
            while new in self.before[0] or new in self.before[1]:
                new += "-"
            return self.change(new)
        # git: what a pathspec or the whole tree read is read by the same or more
        if kind == "git":
            return self.contents or path in self.git
        if kind == "ls_contents":
            return self.contents or path in self.ls_contents_set
        # ls_names
        return bool(self.git) or path in self.ls_names_set or path in self.ls_contents_set


def uncovered(record, sel, before):
    """[(label, kind, path)]: each read of a row of <record> that a change of
    that path would not reach the row by in the selection <sel> (a row the
    selection has no record of runs for any change: its reads are covered).
    One pass: each selection row's Cover is built once, each read is one
    lookup in it."""
    out = []
    for label, r in sorted(record.items()):
        if label not in sel:
            continue
        cover = Cover(sel[label], before)
        for kind in ("files", "dirs", "probes", "git", "ls_names", "ls_contents"):
            for path in r.get(kind, []):
                if not cover.read(kind, path):
                    out.append((label, kind, path))
    return out


def check(args):
    """check [<record.json> [<selection.json>]]: see the module's header."""
    if args:
        with open(args[0]) as f:
            rec = json.load(f)
        sel = rec
        if len(args) > 1:
            with open(args[1]) as f:
                sel = json.load(f)
        rows, commit, what = rec["rows"], rec["commit"], args[0]
        sel_rows = sel["rows"]
    else:
        # a row of a recording run: the records of the rows that have ended
        # (tools/check.sh's READS_DIR/rows/*.json, reduce-row's), at HEAD
        top = os.environ.get("YAKOGL_CHECK_READS_PRELOADED", "")
        rdir = os.path.join(top, "rows") if top else ""
        if not rdir or not os.path.isdir(rdir):
            print("check_reads.py check: not a recording run (no YAKOGL_CHECK_READS_PRELOADED/rows): "
                  "no recorded reads to check")
            return 0
        rows = {}
        for name in sorted(os.listdir(rdir)):
            if name.endswith(".json"):
                with open(os.path.join(rdir, name)) as f:
                    rows.update(json.load(f))
        sel_rows, commit, what = rows, "HEAD", "the rows of this recording run that ended"
    if subprocess.run(["git", "cat-file", "-e", commit + "^{commit}"], capture_output=True).returncode != 0:
        sys.exit("check_reads.py check: the record's commit %s is not here" % commit)
    bad = uncovered(rows, sel_rows, tree_at(commit))
    for label, kind, path in bad:
        if kind == "git":
            print("row %s reads every tracked path's %s (git), not covered" % (label, path))
        elif kind == "probes":
            print("row %s looks for path %s (probes), not covered" % (label, path))
        else:
            print("row %s reads tracked path %s (%s), not covered" % (label, path or ".", kind))
    print("check_reads.py check: %s: %d row(s), %d read(s) not covered" % (what, len(rows), len(bad)))
    return 1 if bad else 0


def main(argv):
    if argv and argv[0] == "check" and len(argv) <= 3:
        return check(argv[1:])
    if len(argv) == 5 and argv[0] == "reduce":
        return reduce(*argv[1:])
    if len(argv) in (4, 5) and argv[0] == "reduce-row":
        return reduce_row(*argv[1:])
    if len(argv) == 2 and argv[0] == "fns":
        return fns(argv[1])
    if len(argv) == 4 and argv[0] == "merge":
        return merge(*argv[1:])
    if len(argv) in (5, 6) and argv[0] == "fold":
        return fold_record(*argv[1:])
    if len(argv) >= 4 and argv[0] == "plan":
        return plan(argv[1], argv[2], argv[3], argv[4:])
    sys.exit(__doc__)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
