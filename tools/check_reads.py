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
        "imports": [...],
        "git": ["names"|"contents"], "ls_names": [...], "ls_contents": [...],
        "cargo": {"args": [...], "manifests": [...], "probes": [...], "build": [...]}}}}

(`cargo` only for a row with a cargo of its own, below.)

- a tracked file the row opened, looked at or ran is in `files`; a tracked
  directory it listed (or opened) is in `dirs` (the top of the tree is "");
- a path of the tree that did not exist and the row looked at, opened or
  listed is in `probes` (`[ -f x ]`, an import that tries x.py, a test that
  reads a file when it is there): a new file at that path, or under it,
  can change the row. A path .gitignore ignores is not kept (build output,
  scratch); a new file there is not answered by the record (plan);
- a directory that only Python's import system listed is not in `dirs`
  (issue #35151): it lists each directory of sys.path it searches, and takes
  from the listing only whether the module's name is there. `imports` has
  those names, `<directory>/<name>` with no suffix, for every module looked
  for in a directory of the tree, found there or not. rowtrace.c tells such a
  listing (`i`, with the names in `n` lines) from the program's own (`d`:
  os.listdir, os.scandir, glob, pathlib); a listing it cannot tell is a `d`,
  and a directory that any process of the row listed itself is in `dirs`;
- a git command in the tree (its own opens and looks are not counted, its
  words are; the opens and looks of a program it starts are counted, also
  when that program goes on in the trace file of git's fork): commit
  metadata (rev-parse, log, describe, merge-base, ...) reads no file; `show <rev>:<path>` and `check-ignore` read the paths they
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
- a row's own cargo (issue #35151). Cargo opens every manifest of the
  workspace and the lock file for any build, and a file that build scripts
  include is read by every build, so as ordinary reads they send an edit of
  one Cargo.toml to every cargo row. For a row whose command is cargo_test's
  (tools/gate/tests.sh) or every_declared_test's, with no environment of its
  own and no option that moves the build (CARGO_TEST_OTHER), the record has
  `cargo`: `args`, the row's `cargo test` arguments; `manifests`, the
  Cargo.toml and Cargo.lock files that only the row's cargo opened;
  `probes`, the missing paths only it looked for to find a package's
  targets (build.rs, src/main.rs, a directory of targets); `build`, the
  files only build scripts read (a script, what it includes, its
  rerun-if-changed inputs): named by a build script's dep-info or output
  and by no other unit's, and touched by no process but cargo, the
  compiler and the scripts. None of these is in `files` or `probes`. The
  row's cargo is the one its shells start; a cargo that a test binary or a
  script in another language starts hands that program what it read, and
  its reads are ordinary. A manifest or a build script's file that another
  program of the row read stays an ordinary read, and so does any other
  path cargo looked for (a README, .cargo/config.toml);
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
And fold asks cargo nothing: a row whose cargo the change touches (a
manifest, a build script's file) is not kept. A kept row keeps its `cargo`.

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
through paths of tests/. A row's `valid` is its last line, written once the
row's answer is known: a plan that ends early (an error, a signal) leaves
the rows it did not answer without `valid`, and such a row runs; it never
leaves a `valid` whose `want` is missing. The change's paths are taken against the record's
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
- an added or removed path that gives or takes one of its `imports`: the
  path, or a directory that is new or gone with it, is the name itself (a
  package) or the name with a module's suffix (`json.py`, `json.pyc`,
  `json.abi3.so`): a tools/json.py beside a script that imports json. A
  record without `imports` (made before the field) has the directory in
  `dirs` and is reached by every new name there, as before;
- an added path cargo would find as a target of a package (cargo's
  discovery is not traced: a root tests/<t>.rs, tests/<t>/main.rs, the same
  under examples/, benches/, src/bin/; a package's build.rs, src/main.rs,
  src/lib.rs; any Cargo.toml or Cargo.lock): `wide <path>`. A target in a
  directory reaches the rows that built every target there (they read the
  roots of two or more of them: a whole-suite or `--all-targets` build);
  the row that builds just that target is new and runs anyway. Any other
  reaches the rows that read the package's Cargo.toml.

A row with `cargo` in its record is reached through it only when what
cargo makes of the change differs. The change touches the row's cargo when
it changes, adds or removes any Cargo.toml or Cargo.lock of the tree (not
only those the recorded build opened: a member new since the record is one
more), adds a path of `probes` or a target of a package whose manifest is
in `manifests`, or changes a file of `build`. Then plan compares the base
and the work tree (CargoCompare; the tree at the base is made in a scratch
directory, under build/check when git ignores it):

- cargo's unit graph (`cargo test --no-run --unit-graph -Z unstable-options
  <args>`): the packages, targets, features, profiles and dependencies of
  every unit the row builds. That call's cargo alone is given
  RUSTC_BOOTSTRAP=1, which a stable one needs for `-Z`; the compiler it
  asks is not, nor is any call that builds. A row that names its targets with `--test`
  and `--lib` alone takes its units from the graph of the same arguments
  without them, so one graph a side answers for every row of a feature set;
- of each changed manifest of a package in that graph, or of a directory
  above one (a workspace's root), all that the unit graph does not answer
  for: everything but the dependency tables, the features' lists, the
  profiles, `[patch]`, `[replace]` and the workspace's member lists. That
  is the package's fields, `[lints]`, the targets' settings and the names
  of the features (a name gone or new changes the `unexpected_cfgs`
  warnings, and a warning fails a row);
- of a changed Cargo.lock, the entries of the packages in the graph, and
  all of it that is no package entry;
- when a file of `build` changed: the build scripts of the row's units,
  built and run on both sides (`cargo build --tests --keep-going` with a
  compiler wrapper that builds only the scripts and what they are built
  from; `cargo test` cannot go on past a unit that fails, and the command
  is used only when its build-script units are the row's, by the graphs),
  each side in a target directory of its own: each script's standard
  output, what cargo took from it, and every file of its OUT_DIR, with the
  side's own paths replaced. A dependant sees a build script only through
  these.

The row is not reached when all of it is equal. It is reached, as before,
on any difference and whenever the comparison cannot be made: cargo fails
on either side, the toolchain refuses the unstable option (a stable cargo
does), a manifest cannot be parsed, a build script did not run. The build
scripts' runs have a time limit for one plan (SCRIPT_RUNS_SECONDS), spent
on the builds with the most rows first; the rows of a build not started
within it are reached. A row whose record has no `cargo` (a record made
before the field, another command) has the manifests among its `files` and
is reached by them as before. plan prints `cargo <rows> <same> <seconds>`:
the rows only their cargo could reach, those of them whose build is the
same, and what the comparison took; on standard error, why the others are
reached.

Why a new file reaches no other row: a row's run can only differ when
something it reads differs. A new file is read only by being listed (a
directory listing, `git ls-files`), by being looked for by its name (a
probe, an import), or through a file the row already reads that names it, and that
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
the path it looked for, added; a module it looked for, added; a pathspec of `git ls-files` or `git grep`,
or the whole tree's names or contents, read in the selection by the same or
a wider one. A row the selection has no record of runs for any change, so
its reads are covered. A read of the row's cargo is covered by the same
list of the selection's `cargo`, a manifest also by any `cargo` there (every
manifest is compared), or as a file or a path looked for. Each read that
is not covered is a line

    row <label> reads tracked path <path> (<kind>), not covered

(`looks for path` for a probe or an import, `every tracked path's names|contents` for a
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
import concurrent.futures
import contextlib
import fnmatch
import glob
import hashlib
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.parse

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
# the directories cargo lists for them
CARGO_TARGET_DIRS = ("tests", "examples", "benches", "src/bin")
MANIFEST_NAMES = ("Cargo.toml", "Cargo.lock")
# cargo_test's options that take the next word (tools/gate/tests.sh)
CARGO_TEST_VALUE = {"--features", "-F", "-p", "--package", "--test", "--bin", "--example", "--bench", "--profile",
                    "--target", "-j", "--jobs", "--manifest-path", "--exclude", "--color", "--config", "-Z"}
# options with which the build is not the plain one of the checkout: such a
# row has no `cargo` field
CARGO_TEST_OTHER = {"--manifest-path", "--config", "-Z", "--target-dir", "--locked", "--frozen", "--offline",
                    "--lockfile-path", "--unit-graph", "--message-format"}
# the programs between a row's shell and the cargo that is the row's own: a
# cargo another program starts (a test binary, a script in another
# language) hands that program what it read
CARGO_DRIVERS = {"bash", "sh", "dash", "env", "timeout", "flock", "nice", "cargo", "rustup", "cargo-nextest"}
BUILD_SCRIPT_EXE = re.compile(r"build[-_]script[-_]")
# the programs between cargo and a compiler or a build script it starts: a
# compiler wrapper (the gate's own is tools/check_rustc_slot.py, a Python
# script run through env; sccache) and a build script that asks the compiler
CARGO_BELOW = re.compile(r"rustc|env|sh|bash|python3(\.[0-9]+)?|sccache|build[-_]script[-_].*")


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
                elif kind in ("o", "s", "d", "n", "x", "g", "e"):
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


def depinfo(deps_file, root, plain=None):
    """The paths of this tree the dep-info files and build outputs a deps
    file names, ({sources}, {rerun-if-changed inputs}), or None when the
    deps file is missing."""
    try:
        lines = open(deps_file, errors="surrogateescape").read().split("\n")
    except OSError:
        return None
    return depinfo_lines(lines, root, plain)


def depinfo_lines(lines, root, plain=None):
    """The paths the `d <file.d>` and `b <output>` lines name. <plain>, a
    set, gets the sources of the units that are no build script (a build
    script's dep-info is build_script_<name>-<hash>.d)."""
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
                        w = os.path.normpath(w if os.path.isabs(w) else os.path.join(root, w))
                        sources.add(w)
                        if plain is not None and not os.path.basename(f).startswith("build_script_"):
                            plain.add(w)
        elif kind == "b":  # output or run/stdout
            for bl in text.split("\n"):
                m = re.match(r"cargo::?rerun-if-changed=(.*)$", bl)
                if m:
                    w = m.group(1)
                    inputs.add(os.path.normpath(w if os.path.isabs(w) else os.path.join(root, w)))
    return sources, inputs


def unit_sources(fingerprints, root, plain=None):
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
    return depinfo_lines(lines, root, plain)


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


def cargo_words(program):
    """The `cargo test` arguments of a row whose command is cargo_test's
    (tools/gate/tests.sh: its own options, the test name filter and the
    harness's arguments left out) or check.sh's every_declared_test
    <target> <features>; None for any other command, and for one with an
    environment of its own or an option of CARGO_TEST_OTHER."""
    if len(program) == 3 and program[0] == "every_declared_test":
        return ["--no-default-features", "--features", program[2], "--test", program[1]]
    if not program or program[0] != "cargo_test":
        return None
    words = program[1:]
    if words[:1] == ["--libtest"]:
        words = words[1:]
    if words[:1] == ["--leave"]:
        words = words[2:]
    if words[:1] == ["env"]:
        return None
    out, value = [], False
    for a in words:
        if value:
            out.append(a)
            value = False
        elif a == "--":
            break
        elif a.split("=", 1)[0] in CARGO_TEST_OTHER or a.startswith("+"):
            return None
        elif a in CARGO_TEST_VALUE:
            out.append(a)
            value = True
        elif a.startswith("-") and a != "--no-fail-fast":
            out.append(a)
    return None if value else out


def build_chain(p, procs, exes):
    """Whether the process <p> (a cargo, a compiler or a build script) is
    of the row's own build: below a cargo through compiler wrappers and
    build scripts alone (CARGO_BELOW), and from that cargo up through
    shells and the programs that start cargo alone (CARGO_DRIVERS). Not
    so: a build a test binary or a script in another language started,
    which read its outcome."""
    seen, under = set(), False
    while p in procs and p not in seen:
        seen.add(p)
        under = under or "cargo" in exes(p)
        if any(e not in CARGO_DRIVERS if under else not CARGO_BELOW.fullmatch(e) for e in exes(p)):
            return False
        p = procs[p][0]
    return under


def discovery_probe(path, packages):
    """Whether cargo looked for <path> to find a package's targets: a
    target's root (CARGO_TARGET) or a directory of them, in a package."""
    pkg = max((k for k in packages if k == "" or path.startswith(k + "/")), key=len, default=None)
    if pkg is None:
        return False
    rest = path[len(pkg) + 1:] if pkg else path
    return bool(CARGO_TARGET.fullmatch(rest)) or rest in CARGO_TARGET_DIRS


def row_reads(fields, procs, tree, root, files, dirs):
    """The record of one row (a dict of sets, and `cargo`), or None when it
    has none. <procs> holds the row's process files, <tree> those of its
    process tree."""
    label, verdict, proc, deps, program = fields[0], fields[1], fields[2], fields[3], fields[4:]
    if verdict != "ok":
        return None
    r = {"files": set(), "dirs": set(), "probes": set(), "imports": set(), "git": set(), "ls_names": set(),
         "ls_contents": set()}
    ran_cargo, units = False, set()
    args = cargo_words(program)
    exe_of = {}

    def exes(p):
        if p not in exe_of:
            exe_of[p] = {os.path.basename(t) for k, t in procs.get(p, (None, []))[1] if k == "e"}
        return exe_of[p]

    # the manifests and the missing paths only the row's own cargo touched,
    # and the paths a program outside the row's build touched
    manifests, looked, other = set(), set(), set()
    for p in tree:
        events = procs.get(p, (None, []))[1]
        exe = exes(p)
        is_cargo = "cargo" in exe
        ran_cargo = ran_cargo or is_cargo
        build = args is not None and (is_cargo or "rustc" in exe or any(BUILD_SCRIPT_EXE.match(e) for e in exe)) and \
            build_chain(p, procs, exes)
        own = build and is_cargo
        # whether the program running is git: from its `e` line to the next
        # one. What git forks and execs (a hook, an ssh) goes on in the
        # fork's trace file, and is read like any other program
        is_git = False
        for kind, text in events:
            if is_cargo and kind == "o" and ("/.fingerprint/" in text or "/fingerprint/" in text):
                units.add(text)
            if kind == "e":
                is_git = os.path.basename(text) == "git"
                continue
            # all of git's opens and looks: its reads are its words
            if is_git and kind in ("o", "s", "d"):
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
            if kind == "n":
                # a module looked for: whether the name is there, not a look
                # at a path (a file found is opened, a line of its own)
                r["imports"].add(rel)
                continue
            if rel in files or rel in dirs:
                # cargo's own looks and listings: its reads are its units'
                if is_cargo and kind in ("s", "d"):
                    continue
                if rel in files:
                    if own and kind == "o" and os.path.basename(rel) in MANIFEST_NAMES:
                        manifests.add(rel)
                        continue
                    r["files"].add(rel)
                    if not build:
                        other.add(rel)
                elif kind in ("d", "o"):
                    r["dirs"].add(rel)
            elif own:
                looked.add(rel)
            else:
                r["probes"].add(rel)
    if proc not in procs:
        return None  # the trace saw nothing of the row: no record
    if any(w in files and w not in r["files"] for w in program):
        return None  # the row's own program is not among its reads: not trusted
    scripted = set()  # what the build scripts read: their sources and inputs
    if ran_cargo:
        plain = set()
        tested = depinfo(deps, root, plain)
        built = unit_sources(units, root, plain)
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
                if path not in plain:
                    scripted.add(rel)
            elif rel in dirs:
                # cargo reruns a build script when anything under a
                # directory it names changes: the files and the listings
                r["files"] |= within(files, rel)
                r["dirs"] |= within(dirs, rel) | {rel}
                scripted |= within(files, rel)
            else:
                r["probes"].add(rel)
        scripted -= {rel_of(path, root) for path in plain}
    cargo = None
    if args is not None and ran_cargo:
        # The row's own cargo (cargo_words): the manifests only it opened,
        # the paths only it looked for to find targets, and the files only
        # build scripts read are no ordinary reads. plan compares what
        # cargo makes of them at the base and in the work tree.
        packages = {os.path.dirname(f) for f in files if os.path.basename(f) == "Cargo.toml"}
        found = {q for q in looked - r["probes"] if discovery_probe(q, packages)}
        r["probes"] |= looked - found
        scripted -= other
        r["files"] -= scripted
        cargo = {"args": args, "manifests": sorted(manifests - r["files"]),
                 "probes": sorted(found - ignored(sorted(found))), "build": sorted(scripted)}
    else:
        r["files"] |= manifests
        r["probes"] |= looked
    # the probes .gitignore ignores are build output and scratch, not kept,
    # and so are the pathspecs that name such a path (a self-test asking
    # whether its scratch file is tracked)
    r["probes"] -= ignored(sorted(p for p in r["probes"] if p))
    r["imports"] -= ignored(sorted(r["imports"]))
    for k in ("ls_names", "ls_contents"):
        r[k] -= ignored(sorted(p for p in r[k] if p and not any(c in p for c in "*?[")))
    r = {k: sorted(v) for k, v in r.items()}
    if cargo is not None:
        r["cargo"] = cargo
    return r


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
        # no comparison of a row's cargo: this step has a few minutes, and
        # a row the change touches there is recorded again by the next run
        plan(record_file, stale_file, record["commit"], moved, after=files, compare=False)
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


def module_name(path):
    """The name Python's import system finds <path> by in its directory, as
    `imports` has it (<directory>/<name>): a directory's own, a module file's
    without its suffix (.py, .pyc, .so and the longer ones that end in .so);
    None for any other. A module's name has no dot."""
    d, base = os.path.split(path)
    stem, dot, rest = base.partition(".")
    if not stem or (dot and rest not in ("py", "pyc", "so") and not rest.endswith(".so")):
        return None
    return os.path.join(d, stem)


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
        # the module names that came or went: those of the added (removed)
        # paths and of the directories that are new (gone) with them
        self.modules = set()
        for paths, tree in ((self.add, before), (self.rem, self.after)):
            for p in paths:
                while p and p not in tree[0] and p not in tree[1]:
                    self.modules.add(module_name(p))
                    p = os.path.dirname(p)
        self.modules.discard(None)

    def reaches(self, r):
        if not self.changed:
            return False
        git = set(r.get("git", []))
        if "contents" in git or ("names" in git and self.named):
            return True
        if not self.new.isdisjoint(r.get("probes", [])) or not self.listings.isdisjoint(r.get("dirs", [])):
            return True
        if not self.modules.isdisjoint(r.get("imports", [])):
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
    cf = r.get("cargo")
    if isinstance(cf, dict):
        # a manifest or a build script's file that names a new path: no
        # comparison is asked for it
        rf |= set(cf.get("manifests", [])) | set(cf.get("build", []))
    return not rf.isdisjoint(files) or \
        any(spec_match(p, s) for s in r.get("ls_contents", []) for p in files)


class CompareError(Exception):
    """The comparison of a row's build at the base and in the work tree
    could not be made: the row is reached."""


def not_compared(e):
    """Why a comparison was not made, from what stopped it. Any exception
    is such a reason, not CompareError alone: the unit graph is an unstable
    format, the record is read as it is, and the base's tree and the build
    scripts' outputs are files on a disk. A comparison that ends in an
    error must reach its row, never end the plan."""
    return str(e) if isinstance(e, CompareError) else "%s: %s" % (type(e).__name__, e)


# The seconds one plan gives the builds and runs of build scripts. The unit
# graphs of every feature set of the test rows take seconds together; the
# build scripts of all of them, built and run on both sides, took minutes
# on a machine with nothing built (some compile C). So the builds with the
# most rows are compared first, and a build not started within the limit
# is not compared: its rows are reached, as before.
SCRIPT_RUNS_SECONDS = 60


# The parts of a manifest cargo's unit graph answers for: which packages,
# targets, features and profiles a build has. Every other part is compared
# as text: the package's fields (the CARGO_PKG_* variables, `build`,
# `links`, the targets' own settings), `[lints]`, and the names of the
# features (a name gone or new changes the `unexpected_cfgs` warnings, and
# a warning fails a row).
MANIFEST_IN_GRAPH = ("dependencies", "dev-dependencies", "build-dependencies", "target", "profile", "patch", "replace")
WORKSPACE_IN_GRAPH = ("members", "default-members", "exclude", "dependencies", "resolver")
# The wrapper of the build-script runs: cargo builds and runs the units the
# file $CHECK_READS_UNITS lists (the build scripts and what they are built
# from) and no other unit.
UNITS_WRAPPER = """#!/bin/sh
[ -n "${CARGO_PKG_NAME-}" ] || exec "$@"
prev= name=
for a in "$@"; do
  [ "$prev" != --crate-name ] || name=$a
  prev=$a
done
if grep -qxF "$CARGO_PKG_NAME\t$name" "$CHECK_READS_UNITS"; then exec "$@"; fi
echo "check_reads.py: $CARGO_PKG_NAME $name: no unit of a build script, not built" >&2
exit 1
"""


def test_selection(args):
    """(<args> without them, [("test", <name>) | ("lib", None)]) when the
    arguments select targets with `--test <name>` and `--lib` alone: the
    row's units are then those of these roots in the graph of every
    target. (<args>, None) for any other selection, or none: every root of
    the graph of <args> itself."""
    rest, sel, i = [], [], 0
    while i < len(args):
        a = args[i]
        i += 1
        name = None
        if a == "--test" and i < len(args):
            name = args[i]
            i += 1
        elif a.startswith("--test="):
            name = a[7:]
        elif a == "--lib":
            sel.append(("lib", None))
            continue
        elif a.split("=", 1)[0] in ("--bin", "--bins", "--example", "--examples", "--bench", "--benches", "--tests",
                                    "--all-targets", "--doc", "--test"):
            return list(args), None
        else:
            rest.append(a)
            if a in CARGO_TEST_VALUE and i < len(args):
                rest.append(args[i])
                i += 1
            continue
        if any(c in name for c in "*?["):
            return list(args), None
        sel.append(("test", name))
    return (rest, sel) if sel else (list(args), None)


# The RUSTC_WRAPPER of a unit-graph call that carries RUSTC_BOOTSTRAP: cargo
# keeps the variable, which lets a stable one take `-Z`, and the compiler it
# asks does not see it, so it names the cfgs the row's build has (with the
# variable it names unstable ones too, and cargo would keep those answers in
# the target directory for the build-script runs).
UNBOOTSTRAP_WRAPPER = """#!/bin/sh
unset RUSTC_BOOTSTRAP
exec "$@"
"""


class UnitGraph:
    """cargo's unit graph of one build, the tree's own path replaced by
    `@`, so that the graphs of two checkouts of one tree are equal."""

    def __init__(self, text, root):
        marks = [(root, "@")]
        if urllib.parse.quote(root) != root:
            marks.append((urllib.parse.quote(root), "@"))

        def norm(v):
            if isinstance(v, str):
                for a, b in marks:
                    v = v.replace(a, b)
                return v
            if isinstance(v, list):
                return [norm(x) for x in v]
            if isinstance(v, dict):
                return {k: norm(x) for k, x in v.items()}
            return v

        g = norm(json.loads(text))
        self.units, self.roots = g["units"], g["roots"]
        self.keys, self.below = {}, {}
        # the roots that are tests: by a test target's name, and the others
        # (the library's unit tests)
        self.tests, self.libs = {}, []
        for i in self.roots:
            u = self.units[i]
            if u["mode"] != "test":
                continue
            if u["target"]["kind"] == ["test"]:
                self.tests.setdefault(u["target"]["name"], []).append(i)
            elif not {"bin", "example", "bench"} & set(u["target"]["kind"]):
                self.libs.append(i)

    def key(self, i):
        """A unit with all it is built from, as one hash."""
        if i not in self.keys:
            u = self.units[i]
            deps = sorted([json.dumps({k: v for k, v in d.items() if k != "index"}, sort_keys=True), self.key(d["index"])]
                          for d in u.get("dependencies", []))
            body = json.dumps([{k: v for k, v in u.items() if k != "dependencies"}, deps], sort_keys=True)
            self.keys[i] = hashlib.sha256(body.encode()).hexdigest()
        return self.keys[i]

    def select(self, sel):
        """The roots of a row: all of them, or those <sel> names."""
        if sel is None:
            return list(self.roots)
        out = []
        for kind, name in sel:
            found = self.tests.get(name, []) if kind == "test" else self.libs
            if not found:
                raise CompareError("the unit graph has no root for --%s%s" % (kind, " " + name if name else ""))
            out += found
        return out

    def closure(self, roots):
        """The units <roots> are built from, themselves included."""
        out = set()
        for i in roots:
            if i not in self.below:
                deps = [d["index"] for d in self.units[i].get("dependencies", [])]
                self.below[i] = frozenset({i}).union(self.closure(deps))
            out |= self.below[i]
        return out

    def packages(self, units):
        """({names}, {directories in the tree}) of the units' packages."""
        names, where = set(), set()
        for i in units:
            src, _, frag = self.units[i]["pkg_id"].rpartition("#")
            path = src.split("?")[0].rstrip("/")
            names.add(frag.split("@")[0] if "@" in frag else os.path.basename(path))
            if src.startswith("path+file://@"):
                where.add(urllib.parse.unquote(src[len("path+file://@"):]).strip("/"))
        return names, where

    def scripts(self, units):
        """The packages whose build script runs among <units>."""
        return {self.units[i]["pkg_id"] for i in units if self.units[i]["mode"] == "run-custom-build"}

    def script_units(self):
        """`<package>\t<crate>` of every unit a build script's run is
        built from, for UNITS_WRAPPER."""
        runs = [i for i, u in enumerate(self.units) if u["mode"] == "run-custom-build"]
        out = set()
        for i in self.closure(runs):
            u = self.units[i]
            if u["mode"] != "run-custom-build":
                out.add("%s\t%s" % (sorted(self.packages([i])[0])[0], u["target"]["name"].replace("-", "_")))
        return out


class CargoCompare:
    """What cargo makes of the manifests and the build scripts at the base
    and in the work tree, for the rows whose record has `cargo` (the
    module's header, plan). A comparison that cannot be made raises
    CompareError. Each cargo run is made once: per side and per set of
    arguments."""

    def __init__(self, base, paths):
        self.base, self.paths = base, set(paths)
        self.root = os.path.realpath(os.getcwd())
        self.tmp = self.base_dir = None
        self.full = False
        self.graphs, self.runs, self.rests, self.locks, self.verdicts = {}, {}, {}, {}, {}
        self.seconds = self.run_seconds = 0.0

    def close(self):
        if self.tmp:
            shutil.rmtree(self.tmp, ignore_errors=True)

    def scratch(self):
        """A directory for the base's tree and the build scripts' builds:
        in the checkout's build/check when git ignores it (check.sh's own
        scratch, on the checkout's disk), else the system's."""
        if self.tmp is None:
            top = None
            if subprocess.run(["git", "check-ignore", "-q", "build/check/x"], capture_output=True).returncode == 0:
                top = os.path.join(self.root, "build", "check")
                os.makedirs(top, exist_ok=True)
            self.tmp = tempfile.mkdtemp(prefix="reads-cargo.", dir=top)
            # made here, before prefetch's cargo calls run it at once
            with open(os.path.join(self.tmp, "rustc-unbootstrapped"), "w") as f:
                f.write(UNBOOTSTRAP_WRAPPER)
                os.fchmod(f.fileno(), 0o755)
        return self.tmp

    def side(self, which, full=False):
        """The directory of the work tree, or of the tree at the base, made
        at first use in the scratch directory: the manifests, the lock
        files, cargo's settings and every Rust source, which is all a unit
        graph is made from (cargo finds the targets by their files); with
        <full>, every other file too, for the build scripts' runs. A path
        that does not differ from the work tree's is a copy of it, or with
        <full> a link to it by name: the directories are the base's own, so
        a path relative to one finds the base's file. No hard link: one
        more name changes the file's status, and git then reads the whole
        work tree again at every status and diff."""
        if which == "head":
            return self.root
        t0 = time.monotonic()
        d = os.path.join(self.scratch(), "base")
        if self.base_dir is None:
            self.differs = self.paths | set(self.git("diff", "--no-renames", "--name-only", "-z", self.base).split("\0"))
            self.entries, self.made = [], set()
            for entry in self.git("ls-tree", "-r", "-z", self.base).split("\0"):
                meta, _, path = entry.partition("\t")
                if path and meta.split()[1] == "blob":
                    self.entries.append((meta.split()[0], meta.split()[2], path))
            self.base_dir = d
            self.place(False)
        if full and not self.full:
            self.place(True)
            self.full = True
        self.seconds += time.monotonic() - t0
        return d

    def place(self, rest):
        """The base's files in its directory: those a unit graph is made
        from, or with <rest> the others."""
        blobs = []
        for mode, sha, path in self.entries:
            name = os.path.basename(path)
            graph = name in MANIFEST_NAMES or name.endswith(".rs") or name.startswith("rust-toolchain") or \
                "/.cargo/" in "/" + path
            if graph == rest:
                continue
            dst, src = os.path.join(self.base_dir, path), os.path.join(self.root, path)
            if os.path.dirname(dst) not in self.made:
                os.makedirs(os.path.dirname(dst), exist_ok=True)
                self.made.add(os.path.dirname(dst))
            if path in self.differs or not os.path.lexists(src):
                blobs.append((mode, sha, dst))
            elif rest:
                os.symlink(src, dst)
            else:
                shutil.copy2(src, dst, follow_symlinks=False)
        if blobs:
            out = subprocess.run(["git", "cat-file", "--batch"], capture_output=True,
                                 input="".join(sha + "\n" for _, sha, _ in blobs).encode())
            if out.returncode != 0:
                raise CompareError("git cat-file failed: %s" % os.fsdecode(out.stderr).strip())
            at = 0
            for mode, sha, dst in blobs:
                end = out.stdout.index(b"\n", at)
                head = out.stdout[at:end].split()
                if len(head) != 3 or head[1] != b"blob":
                    raise CompareError("git cat-file gave no blob for %s" % sha)
                data = out.stdout[end + 1:end + 1 + int(head[2])]
                at = end + 2 + int(head[2])
                if mode == "120000":
                    os.symlink(os.fsdecode(data), dst)
                else:
                    with open(dst, "wb") as f:
                        f.write(data)
                    os.chmod(dst, 0o755 if mode == "100755" else 0o644)

    @staticmethod
    def git(*args):
        out = subprocess.run(["git"] + list(args), capture_output=True)
        if out.returncode != 0:
            raise CompareError("git %s failed: %s" % (args[0], os.fsdecode(out.stderr).strip()))
        return os.fsdecode(out.stdout)

    @staticmethod
    def command(args, runs):
        """The cargo command of a row's build, `cargo test --no-run <args>`;
        with <runs>, the command that builds the same build scripts and
        goes on past a unit that fails, which `cargo test` has no option
        for (script_runs checks that its build scripts are the same)."""
        if not runs:
            return ["test", "--no-run"] + list(args)
        profile = [] if {"--profile", "--release", "-r"} & {a.split("=", 1)[0] for a in args} else ["--profile", "test"]
        return ["build", "--tests", "--keep-going"] + profile + list(args)

    def target(self, which):
        """The target directory of a side, in the scratch directory. Each
        side has its own: cargo names a unit of a workspace's package by its
        path in the workspace, the same on both sides, and takes a unit as
        built when its sources are older than its last build, so in one
        directory the second side would be given the first side's build
        scripts and their outputs."""
        return os.path.join(self.scratch(), "target-" + which)

    def cargo(self, which, words, **env):
        cmd = ["cargo", words[0], "--locked", "--target-dir", self.target(which)] + words[1:]
        cwd = self.side(which)
        t0 = time.monotonic()
        try:
            return subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, errors="surrogateescape",
                                  env={k: v for k, v in {**os.environ, **env}.items() if k != "CARGO_PKG_NAME"})
        except OSError as e:
            raise CompareError("cargo did not start: %s" % e)
        finally:
            self.seconds += time.monotonic() - t0

    def unstable(self):
        """The environment of a unit-graph call, and of no other: `-Z` on a
        stable cargo. A RUSTC_BOOTSTRAP of the caller's own is the row
        build's too, and stays as it is."""
        if "RUSTC_BOOTSTRAP" in os.environ:
            return {}
        return {"RUSTC_BOOTSTRAP": "1", "RUSTC_WRAPPER": os.path.join(self.scratch(), "rustc-unbootstrapped")}

    def graph(self, which, args, runs=False):
        """The unit graph of a row's build (command) on one side."""
        k = (which, tuple(args)) + (("runs",) if runs else ())
        if k not in self.graphs:
            try:
                out = self.cargo(which, self.command(args, runs) + ["--unit-graph", "-Z", "unstable-options"],
                                 **self.unstable())
                if out.returncode != 0:
                    why = [line for line in out.stderr.split("\n") if line.strip()]
                    raise CompareError("cargo's unit graph of `%s` at the %s: %s" % (
                        " ".join(args), "merge base" if which == "base" else "work tree", why[0] if why else "failed"))
                self.graphs[k] = UnitGraph(out.stdout, self.side(which))
            except Exception as e:  # not_compared: any error is "no graph"
                self.graphs[k] = CompareError(not_compared(e))
        if isinstance(self.graphs[k], Exception):
            raise self.graphs[k]
        return self.graphs[k]

    def prefetch(self, keys):
        """The unit graphs of both sides for each set of arguments, several
        cargo at once (a graph builds nothing and takes no lock)."""
        if not keys:
            return
        self.side("base")
        jobs = [(w, k) for k in sorted(keys) for w in ("base", "head")]
        t0, before = time.monotonic(), self.seconds
        with concurrent.futures.ThreadPoolExecutor(max_workers=min(8, os.cpu_count() or 1)) as pool:
            for w, k in jobs:
                pool.submit(lambda w=w, k=k: self.graph_quiet(w, k))
        self.seconds = before + time.monotonic() - t0

    def graph_quiet(self, which, args):
        try:
            self.graph(which, args)
        except Exception:  # graph keeps the reason for the row that asks
            pass

    def rest(self, which, manifest):
        """A manifest less what the unit graph answers for, as text; None
        when the side has no such file."""
        k = (which, manifest)
        if k not in self.rests:
            try:
                import tomllib
                with open(os.path.join(self.side(which), manifest), "rb") as f:
                    m = tomllib.load(f)
            except FileNotFoundError:
                m = None
            except (ImportError, ValueError, OSError) as e:
                raise CompareError("%s cannot be read as TOML: %s" % (manifest, e))
            if m is not None:
                for key in MANIFEST_IN_GRAPH:
                    m.pop(key, None)
                if isinstance(m.get("features"), dict):
                    m["features"] = sorted(m["features"])
                if isinstance(m.get("workspace"), dict):
                    for key in WORKSPACE_IN_GRAPH:
                        m["workspace"].pop(key, None)
                m = json.dumps(m, sort_keys=True, default=str)
            self.rests[k] = m
        return self.rests[k]

    def lock(self, which, lock, names):
        """The entries of a lock file for the packages <names>, and all of
        it that is no package entry, as text."""
        k = (which, lock)
        if k not in self.locks:
            try:
                import tomllib
                with open(os.path.join(self.side(which), lock), "rb") as f:
                    self.locks[k] = tomllib.load(f)
            except FileNotFoundError:
                self.locks[k] = None
            except (ImportError, ValueError, OSError) as e:
                raise CompareError("%s cannot be read as TOML: %s" % (lock, e))
        m = self.locks[k]
        if m is None:
            return None
        packages = m.get("package", [])
        if not isinstance(packages, list):
            raise CompareError("%s: `package` is no list" % lock)
        return json.dumps([{k: v for k, v in m.items() if k != "package"},
                           [e for e in packages if not isinstance(e, dict) or e.get("name") in names]],
                          sort_keys=True, default=str)

    def script_runs(self, which, args, needed):
        """{package: [what each run of its build script gave]} of the build
        scripts of a row's build on one side: cargo builds and runs them,
        and nothing else, in the scratch directory. What a run gave is its
        standard output, what cargo read from it and every file of its
        OUT_DIR, with the paths of the side replaced. <needed>: the keys of
        the build-script runs of the row; each must be a unit of the
        command that runs them here (command)."""
        g = self.graph(which, args, runs=True)
        have = {g.key(i) for i, u in enumerate(g.units) if u["mode"] == "run-custom-build"}
        if not needed <= have:
            raise CompareError("`cargo %s` does not run the build scripts of the row's build" % " ".join(self.command(args, True)))
        k = (which, tuple(args))
        if k in self.runs:
            return self.runs[k]
        if self.run_seconds > SCRIPT_RUNS_SECONDS:
            raise CompareError("the build scripts of `%s` were not run: those of other builds took the %d s a plan gives them"
                               % (" ".join(args), SCRIPT_RUNS_SECONDS))
        t0 = time.monotonic()
        try:
            self.runs[k] = self.run_scripts(which, args, g)
        finally:
            self.run_seconds += time.monotonic() - t0
        return self.runs[k]

    def run_scripts(self, which, args, g):
        tmp, root = self.scratch(), self.side(which, full=True)
        wrapper, listed = os.path.join(tmp, "rustc-units"), os.path.join(tmp, "units.%d" % len(self.runs))
        if not os.path.exists(wrapper):
            with open(wrapper, "w") as f:
                f.write(UNITS_WRAPPER)
            os.chmod(wrapper, 0o755)
        with open(listed, "w") as f:
            f.write("".join(line + "\n" for line in sorted(g.script_units())))
        out = self.cargo(which, self.command(args, True) + ["--message-format=json"],
                         RUSTC_WRAPPER=wrapper, CHECK_READS_UNITS=listed)
        runs = {}
        for line in out.stdout.split("\n"):
            try:
                m = json.loads(line)
            except ValueError:
                continue
            if not isinstance(m, dict) or m.get("reason") != "build-script-executed" or not m.get("out_dir"):
                continue
            out_dir = m["out_dir"].rstrip("/")
            marks = [(os.fsencode(a), b) for a, b in ((out_dir, b"@OUT@"), (self.target(which), b"@TARGET@"), (root, b"@"))]

            def norm(data):
                for a, b in marks:
                    data = data.replace(a, b)
                return data

            h = hashlib.sha256(norm(json.dumps({key: v for key, v in m.items() if key != "package_id"}, sort_keys=True).encode()))
            said = None
            for cand in (os.path.join(os.path.dirname(out_dir), "output"), os.path.join(os.path.dirname(out_dir), "run", "stdout")):
                try:
                    with open(cand, "rb") as f:
                        said = f.read()
                    break
                except OSError:
                    pass
            if said is None:
                continue  # no standard output found: the package has no run, and a row that needs it is reached
            h.update(b"\0stdout\0" + norm(said))
            for top, subdirs, names in os.walk(out_dir):
                subdirs.sort()
                for name in sorted(names + [d for d in subdirs if os.path.islink(os.path.join(top, d))]):
                    path = os.path.join(top, name)
                    h.update(b"\0" + norm(os.fsencode(os.path.relpath(path, out_dir))) + b"\0")
                    if os.path.islink(path):
                        h.update(b"link " + norm(os.fsencode(os.readlink(path))))
                    else:
                        with open(path, "rb") as f:
                            h.update(norm(f.read()))
            runs.setdefault(os.fsdecode(norm(os.fsencode(m["package_id"]))), []).append(h.hexdigest())
        return {pkg: sorted(v) for pkg, v in runs.items()}

    def run_first(self, counts):
        """The build scripts of the builds with the most rows first
        ({arguments: rows}), while the time a plan gives them lasts."""
        for args, _ in sorted(counts.items(), key=lambda kv: (-kv[1], kv[0])):
            for which in ("base", "head"):
                try:
                    self.script_runs(which, list(args), set())
                except Exception:  # same finds the reason again for the rows of this build
                    break

    def key_of(self, args):
        """The arguments whose unit graph answers for a row's."""
        return tuple(test_selection(args)[0])

    def same(self, args, manifests, build):
        """(True, "") when a row's build is the same at the base and in the
        work tree, else (False, what differs). <manifests>: the changed
        manifests and lock files, to be compared; <build>: the build
        scripts' runs are to be compared."""
        try:
            k = (tuple(args), tuple(sorted(manifests)), build)
            if k not in self.verdicts:
                self.verdicts[k] = self.compare(args, manifests, build)
            return self.verdicts[k]
        except Exception as e:  # not_compared: any error reaches the row
            verdict = (False, "not compared: %s" % not_compared(e))
            try:
                self.verdicts[k] = verdict
            except Exception:  # no key could be made of the record's words
                pass
            return verdict

    def compare(self, args, manifests, build):
        if not isinstance(args, list) or not all(isinstance(a, str) for a in args):
            raise CompareError("the record's cargo arguments are no list of words")
        rest, sel = test_selection(args)
        gb, gh = self.graph("base", rest), self.graph("head", rest)
        rb, rh = gb.select(sel), gh.select(sel)
        if sorted(gb.key(i) for i in rb) != sorted(gh.key(i) for i in rh):
            return False, "the unit graph"
        ub, uh = gb.closure(rb), gh.closure(rh)
        names, where = gb.packages(ub)
        for m in sorted(manifests):
            if os.path.basename(m) == "Cargo.lock":
                if self.lock("base", m, names) != self.lock("head", m, names):
                    return False, "%s, for a package of the build" % m
            # a package of the build, or a directory above one (a workspace's root)
            elif any(d == os.path.dirname(m) or os.path.dirname(m) == "" or d.startswith(os.path.dirname(m) + "/") for d in where):
                if self.rest("base", m) != self.rest("head", m):
                    return False, "%s, outside its dependencies, feature lists and profiles" % m
        if build:
            sb = self.script_runs("base", rest, {gb.key(i) for i in ub if gb.units[i]["mode"] == "run-custom-build"})
            sh = self.script_runs("head", rest, {gh.key(i) for i in uh if gh.units[i]["mode"] == "run-custom-build"})
            for pkg in sorted(gb.scripts(ub) | gh.scripts(uh)):
                if pkg not in sb or pkg not in sh:
                    raise CompareError("the build script of %s did not run at the %s" % (pkg, "merge base" if pkg not in sb else "work tree"))
                if sb[pkg] != sh[pkg]:
                    return False, "the build script of %s" % pkg
        return True, ""


def cargo_touch(cf, c, manifests):
    """What of a row's cargo (its record's `cargo`) the change <c> touches:
    ([the changed manifests and lock files], <whether a file only build
    scripts read changed>), or None when it touches nothing of it. Any
    manifest or lock file of the tree counts, whether or not the recorded
    build opened it: a workspace member new since the record is one more.
    An added path cargo looked for to find a target, and an added target
    of a package whose manifest the build opened (<manifests>), are a
    question for the unit graph, with no manifest to compare."""
    changed = [p for p in c.changed if os.path.basename(p) in MANIFEST_NAMES]
    build = not set(cf.get("build", [])).isdisjoint(c.changed)
    if changed or build or not c.new.isdisjoint(cf.get("probes", [])) or not manifests.isdisjoint(cf.get("manifests", [])):
        return changed, build
    return None


def plan(record_file, stale_file, base, paths, after=None, compare=True):
    """See the module's header. <after>: the files of the tree after the
    change; the work tree's when None. <compare> False: a row whose cargo
    the change touches is reached, with no comparison (fold)."""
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
    # The rows with a cargo of their own (`cargo` in their record) that the
    # change touches only there: reached unless what cargo makes of the
    # manifests, and what the build scripts give, is the same at the base
    # and in the work tree (CargoCompare).
    rows = [(label, r) for label, r in sorted(record["rows"].items()) if label not in stale]
    # <touched>: the rows whose cargo the change touches; <unread>: those
    # whose record's `cargo` could not be read, which are reached.
    touched, unread = {}, {}
    for label, r in rows:
        cf = r.get("cargo")
        if isinstance(cf, dict):
            try:
                t = cargo_touch(cf, c, manifests)
            except Exception as e:  # not_compared
                unread[label] = "not compared: the record's cargo: %s" % not_compared(e)
                continue
            if t is not None:
                touched[label] = t
    cmp = CargoCompare(base, paths) if touched and compare and base else None
    try:
        if cmp is not None:
            ordinary = {label for label, r in rows if label in touched and (
                c.reaches(r) or label in drift or not manifests.isdisjoint(r.get("files", [])) or
                builds_all(set(r.get("files", [])), target_dirs))}
            try:
                # the builds to compare, and of each the rows that ask for
                # its build scripts' runs. A row whose arguments give no
                # key is left to its own comparison, which reaches it.
                keys, counts = set(), {}
                for label in touched:
                    if label in ordinary:
                        continue
                    try:
                        k = cmp.key_of(record["rows"][label]["cargo"].get("args", []))
                        hash(k)
                    except Exception:
                        continue
                    keys.add(k)
                    if touched[label][1]:
                        counts[k] = counts.get(k, 0) + 1
                cmp.prefetch(keys)
                cmp.run_first(counts)
            except Exception as e:  # not_compared: every touched row is then reached
                print("check_reads.py: plan: no comparison of the rows' cargo: %s" % not_compared(e), file=sys.stderr)
                cmp.close()
                cmp = None
        same, differs = 0, {}

        def cargo_reaches(label, r, change, wide):
            """Whether <change> reaches the row through its cargo. An
            error on the way to the answer is the answer "reached"."""
            if label in unread:
                differs[label] = unread[label]
                return True
            try:
                t = cargo_touch(r["cargo"], change, wide) if label in touched else None
                if t is None:
                    return False
                if cmp is None:
                    return True
                ok, why = cmp.same(r["cargo"].get("args"), t[0], t[1])
            except Exception as e:  # not_compared
                ok, why = False, "not compared: %s" % not_compared(e)
            if not ok:
                differs[label] = why
            return not ok

        for label, r in rows:
            # A row's lines are written once all of them are known, and
            # `valid` last: `valid` with no `want` says "answered, not
            # reached", so an error or the end of this process at any point
            # leaves the row with no `valid` (it runs), never with a `valid`
            # whose `want` is missing.
            lines = []
            read = set(r.get("files", []))
            builds = builds_all(read, target_dirs)
            reached = c.reaches(r) or label in drift or not manifests.isdisjoint(read) or builds
            if not reached and (label in touched or label in unread):
                reached = cargo_reaches(label, r, c, manifests)
                same += not reached
            if reached:
                lines.append("want %s" % label)
                # reached only through the paths of tests/
                if c_out is not None and not c_out.reaches(r) and manifests_out.isdisjoint(read) and \
                        not builds_all(read, target_dirs_out) and label not in drift and \
                        not cargo_reaches(label, r, c_out, manifests_out):
                    lines.append("tests %s" % label)
            sys.stdout.write("".join(line + "\n" for line in lines + ["valid %s" % label]))
        if cmp is not None:
            # the rows a manifest or a build script's input touched and no
            # other rule reached, those of them whose build is the same, and
            # what the comparison took
            print("cargo %d %d %.1f" % (same + len(differs), same, cmp.seconds))
        sys.stdout.flush()
        whys = {}
        for label, why in differs.items():
            whys.setdefault(why, []).append(label)
        for why, labels in sorted(whys.items()):
            print("check_reads.py: plan: %d row(s) reached by their cargo: %s (as %s)" % (len(labels), why, labels[0]),
                  file=sys.stderr)
    finally:
        if cmp is not None:
            cmp.close()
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
        self.imports = set(s.get("imports", []))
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
        if self.imports:
            p = path
            while p and p not in self.before[0] and p not in self.before[1]:
                if module_name(p) in self.imports:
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
        if kind == "imports":
            # a module of that name added; its file may be there already, and
            # then another of its names (a package) is the new one
            return path in self.imports or os.path.dirname(path) in self.dirs or bool(self.git) or \
                any(spec_match(path + ".py", sp) for sp in self.ls_names + self.ls_contents)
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
        for kind in ("files", "dirs", "probes", "imports", "git", "ls_names", "ls_contents"):
            for path in r.get(kind, []):
                if not cover.read(kind, path):
                    out.append((label, kind, path))
        # the reads of the row's own cargo: a manifest reaches a row whose
        # selection has a cargo too (any manifest is compared there), any
        # other by the same list of the selection's cargo, or as a file or
        # a path looked for
        cf, scf = r.get("cargo"), sel[label].get("cargo")
        if isinstance(cf, dict):
            scf = scf if isinstance(scf, dict) else {}
            for kind, as_kind in (("manifests", "files"), ("build", "files"), ("probes", "probes")):
                for path in cf.get(kind, []):
                    if not (path in scf.get(kind, []) or (kind == "manifests" and scf) or cover.read(as_kind, path)):
                        out.append((label, "cargo " + kind, path))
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
        elif kind in ("probes", "imports", "cargo probes"):
            print("row %s looks for path %s (%s), not covered" % (label, path, kind))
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
