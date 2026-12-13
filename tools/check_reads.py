#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The files each gate row reads, recorded on main, and the rows a change reaches by them.

usage: tools/check_reads.py reduce <trace dir> <rows file> <commit> <out.json>
       tools/check_reads.py reduce-row <row trace dir> <row file> <out.json>
       tools/check_reads.py merge <rows dir> <commit> <out.json>
       tools/check_reads.py plan <record.json> <stale file> <base> <path>...
       tools/check_reads.py check-row <row trace dir> <row file> <globs file>
       tools/check_reads.py reached <path>... < <label US globs lines>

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
  whole tree, or one with magic other than an exclusion, is `names` or
  `contents` in `git`; `grep`, `diff` and `status` with pathspecs read
  the contents of the paths they match (`ls_contents`; an exclusion is
  left out, so they read at least what they name), `cat-file <rev>:<path>`
  reads the path; any other command reads every file (`contents`); a git command in a repository outside the tree (a
  self-test's own) is not the tree's;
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
  record; plan answers a new file there by its scopes. A test binary's own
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
2 h 20 min, and neither left a record.)

check-row: whether a row read only what its `reads:` lines declare (the
globs in <globs file>, blank-separated; tools/check_rows.py). Each run of
tools/check.sh traces the rows that declare reads (tools/gate/step.sh),
and this judges the row as it ends: every tracked file it read matches a
glob; in a directory it walks (it listed it and read files in two or more
of its subdirectories), so does a file a new entry would hold; a git
pathspec it gave matches one too (its wildcard as a new name; a pathspec
naming a path .gitignore ignores names no tracked file); and a git command
that read the whole tree needs the glob `**` (git with the --git-dir of
another repository reads nothing of it). The globs are git's
(`:(glob)`): `*` and `?` match within one path component, `**` across
them. Prints one line per
read that is not declared and exits 1; exits 0 when all are; exits 3 and
says why when the row has no record to judge by (it did not pass, or the
trace did not see it).

reached: the rows a change reaches by their `reads:`. Each line of the
standard input is a row's label, US (0x1f) and its globs; prints the label
of each row one of whose globs matches a changed <path> (tools/check.sh
--changed selects a row that declares its reads by this, its definition
and the gate's machinery; tools/gate/select.sh).

merge: the record of <commit> from the rows' records in <rows dir>
(*.json, reduce-row's): at the end of the run, and in the workflow when
the run did not get there.

plan: the rows a change of <path>... (the diff from <base>, the merge base,
to the work tree) reaches by the record, for `tools/check.sh --changed`
(YAKOGL_CHECK_READS). <stale file> lists the labels whose definition
changed since the record's commit (or holds `ALL`). Prints, for every row
of the record that is not stale and that the change from the record's
commit to <base> does not reach, `valid <label>` (a row that change
reaches may read other files at <base> than it did at the record's commit:
it reaches by its scopes); and `drift <paths> <rows>`, how many. For each
valid row the change reaches, `want <label>`. A row is reached by:

- a changed path among its `files`, or matched by an `ls_contents`
  pathspec, or any changed path when it reads every file (`contents`);
- an added or removed path matched by an `ls_names` pathspec, or any added
  or removed path when it reads every name (`names`);
- an added or removed path that changes the listing of a directory in its
  `dirs`: the directory that holds the path's first component that is new
  (added) or gone (removed);
- an added path that is one of its `probes`, or under one.

Why a new file reaches no other row: a row's run can only differ when
something it reads differs. A new file is read only by being listed (a
directory listing, `git ls-files`), by being looked for by its name (a
probe), or through a file the row already reads that names it, and that
file then changes too, in this diff or in the change since the record
(drift). So `wide <path>` is printed only for an added path the record
cannot answer for: one cargo would find as a target of a package (cargo's
discovery is not traced: a root tests/<t>.rs, tests/<t>/main.rs, the same
under examples/, benches/, src/bin/; a package's build.rs, src/main.rs,
src/lib.rs; any Cargo.toml or Cargo.lock), or one .gitignore ignores (its
probes are not kept). check.sh gives every row reached by the wide paths'
scopes, as without a record.
"""
import fnmatch
import glob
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
        # an exclusion only narrows what the others name: left out
        if w.startswith((":!", ":^", ":(exclude)")):
            continue
        if w.startswith(":"):
            return [""]
        p = os.path.normpath(os.path.join(rel, w))
        if p in (".", "") or p.startswith(".."):
            return [""]
        out.append(p)
    return out or [""]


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
    if sub == "cat-file":
        named = [a.split(":", 1)[1] for a in rest if ":" in a and not a.startswith("-")]
        if not any(a.startswith("--batch") for a in rest):
            return ("files", {os.path.normpath(os.path.join(rel, p)) for p in named}) if named else (None, None)
        return "contents", None
    if sub in ("diff", "status"):
        # the pathspecs after `--` (status: any word that is not an option);
        # a diff without them may name revisions only: every file
        if "--" in rest:
            words = rest[rest.index("--") + 1:]
        elif sub == "status":
            words = [a for a in rest if not a.startswith("-")]
        else:
            return "contents", None
        specs = pathspecs(rel, words)
        return ("contents", None) if "" in specs else ("ls_contents", specs)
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
    return row_reads_why(fields, procs, tree, root, files, dirs)[0]


def row_reads_why(fields, procs, tree, root, files, dirs):
    """(the record of one row, None) or (None, why it has none)."""
    label, verdict, proc, deps, program = fields[0], fields[1], fields[2], fields[3], fields[4:]
    if verdict != "ok":
        return None, "the row did not pass"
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
        return None, "the trace saw nothing of the row's process"
    if any(w in files and w not in r["files"] for w in program):
        return None, "the trace did not see the row's own program read"
    if ran_cargo:
        tested = depinfo(deps, root)
        built = unit_sources(units, root)
        sources = (tested[0] if tested else set()) | built[0]
        inputs = (tested[1] if tested else set()) | built[1]
        if not sources:
            return None, "cargo ran and no dep-info names its sources"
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
        r[k] -= ignored(sorted(p for p in r[k] if p and not WILD.search(p)))
    return {k: sorted(v) for k, v in r.items()}, None


# a name no tracked path has: a new entry of a directory, or what a pathspec's
# wildcard stands for
NEW = "\x01"
WILD = re.compile(r"[*?]+|\[[^]]*\]")


GLOB_RE = {}


def glob_re(g):
    """A `reads:` glob as a regular expression, with git's wildcards (its
    `:(glob)` pathspec magic): `*` and `?` do not match `/`, `**` as a whole
    component (`**/`, `/**`, `/**/`) matches any path (`a/**/b` also a/b),
    anywhere else it is a plain `*`, `[...]` one character of the set."""
    if g not in GLOB_RE:
        out, i = [], 0
        while i < len(g):
            whole = g.startswith("**", i) and (i == 0 or g[i - 1] == "/")
            if whole and g.startswith("**/", i):
                out.append("(?:.*/)?")
                i += 3
            elif whole and i + 2 == len(g):
                out.append(".*")
                i += 2
            elif g.startswith("*", i):
                # a run of stars that is not a whole component is one `*`
                while g.startswith("*", i):
                    i += 1
                out.append("[^/]*")
            elif g[i] == "*":
                out.append("[^/]*")
                i += 1
            elif g[i] == "?":
                out.append("[^/]")
                i += 1
            elif g[i] == "[" and "]" in g[i + 2:]:
                j = g.index("]", i + 2)
                body = g[i + 1:j]
                out.append("[" + ("^" + body[1:] if body[:1] == "!" else body).replace("\\", "\\\\") + "]")
                i = j + 1
            else:
                out.append(re.escape(g[i]))
                i += 1
        GLOB_RE[g] = re.compile("".join(out) + r"\Z")
    return GLOB_RE[g]


def declared(path, globs):
    """Whether one of the row's `reads:` globs matches <path>."""
    return any(glob_re(g).match(path) for g in globs)


def walked(r):
    """The directories a row walks: listed (its `dirs`), not the top of the
    tree, and with files it read in two or more of their subdirectories (the
    record slices under tools/cts/log, the boards Zephyr finds). A new entry
    there is one the row may read, so its `reads:` must match one."""
    files, out = r.get("files", []), set()
    for d in r.get("dirs", []):
        if not d:
            continue
        subs = {f[len(d) + 1:].split("/", 1)[0] for f in files
                if f.startswith(d + "/") and "/" in f[len(d) + 1:]}
        if len(subs) >= 2:
            out.add(d)
    return out


def as_new(path, walk):
    """<path> with the entry under each walked directory above it renamed to
    a new name: a file a new entry would hold."""
    parts = path.split("/")
    return "/".join(NEW if i and "/".join(parts[:i]) in walk else p for i, p in enumerate(parts))


def undeclared(r, globs, tracked):
    """(what, why) for each read of record <r> no glob of <globs> declares: a
    tracked file it read, a file a new entry of a directory it walks would
    hold, the paths a git pathspec it gave names (<tracked>: the tracked
    files), a git command that read the whole tree."""
    if "**" in globs:
        return []
    out = [("**", "git read every %s of the tree" % ("file" if g == "contents" else "name"))
           for g in r.get("git", [])]
    walk = walked(r)
    for f in r.get("files", []):
        if not declared(f, globs):
            out.append((f, "read"))
            continue
        n = as_new(f, walk)
        if n != f and not declared(n, globs):
            d = "/".join(f.split("/")[:n.split("/").index(NEW)])
            out.append((f, "read in walking %s: a new entry of %s is not declared" % (d, d)))
    for s in sorted(set(r.get("ls_names", [])) | set(r.get("ls_contents", []))):
        n = WILD.sub(NEW, s)
        if not declared(n if n != s or s in tracked else s + "/" + NEW, globs):
            out.append((s, "a git pathspec"))
    return out


def check_row(tdir, row_file, globs_file):
    """Whether the row's reads are those its `reads:` declares: exit 0, 1
    (each read it does not declare printed), or 3 (no record of the row to
    judge by, and why)."""
    root = os.path.realpath(os.getcwd())
    tracked = set(git_lines("ls-files"))
    with open(globs_file) as f:
        globs = f.read().split()
    procs = read_events(tdir) if os.path.isdir(tdir) else {}
    fields = read_rows(row_file)[0]
    r, why = row_reads_why(fields, procs, procs.keys(), root, tracked, dirs_of(tracked))
    if r is None:
        print("its reads are not checked: %s" % why)
        return 3
    bad = undeclared(r, globs, tracked)
    for what, why in bad:
        print("reads %s, which its reads: lines do not declare (%s)" % (what, why))
    return 1 if bad else 0


def write_record(commit, rows_out, out):
    tmp = out + ".tmp"
    with open(tmp, "w") as f:
        json.dump({"commit": commit, "rows": rows_out}, f, separators=(",", ":"), sort_keys=True)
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


def reduce_row(tdir, row_file, out):
    """One row's record, from the trace directory of its own processes
    (tools/check.sh gives each row one, ROWTRACE_DIR): every file there is
    of the row's process tree. Writes {label: record} to <out>, or {} when
    the row has no record."""
    root = os.path.realpath(os.getcwd())
    files = set(git_lines("ls-files"))
    dirs = dirs_of(files)
    procs = read_events(tdir) if os.path.isdir(tdir) else {}
    rows_out = {}
    for fields in read_rows(row_file):
        r = row_reads(fields, procs, procs.keys(), root, files, dirs)
        if r is not None:
            rows_out[fields[0]] = r
    tmp = out + ".tmp"
    with open(tmp, "w") as f:
        json.dump(rows_out, f, separators=(",", ":"), sort_keys=True)
    os.replace(tmp, out)
    return 0


def merge(rows_dir, commit, out):
    """The record of <commit> from the rows' records reduce-row wrote
    (<rows dir>/*.json): the rows that ended, so a run cut short (a
    timeout, a lost runner) still leaves the record of what it ran."""
    rows_out = {}
    for name in sorted(os.listdir(rows_dir)):
        if name.endswith(".json"):
            with open(os.path.join(rows_dir, name)) as f:
                rows_out.update(json.load(f))
    write_record(commit, rows_out, out)
    print("check_reads.py: the record of %s: %d row(s)" % (commit[:10], len(rows_out)))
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


def plan(record_file, stale_file, base, paths):
    with open(record_file) as f:
        record = json.load(f)
    commit = record["commit"]
    if subprocess.run(["git", "cat-file", "-e", commit + "^{commit}"], capture_output=True).returncode != 0:
        return 0  # the record's commit is not here: no row is valid
    with open(stale_file) as f:
        stale = set(line.rstrip("\n") for line in f)
    if "ALL" in stale:
        return 0
    at_record = tree_at(commit)
    # the change from the record's commit to the base: a row it reaches may
    # read other files at the base than its record says (a script edited on
    # main to read a new file); such a row reaches by its scopes
    before, drift = at_record, set()
    if base and git_lines("rev-parse", base + "^{commit}")[0] != git_lines("rev-parse", commit + "^{commit}")[0]:
        before = tree_at(base)
        moved = git_lines("diff", "--no-renames", "--name-only", commit, base)
        d = Change(at_record, moved, before[0])
        drift = {label for label, r in record["rows"].items() if d.reaches(r)}
        print("drift %d %d" % (len(moved), len(drift)))
    exists_now = set(git_lines("ls-files", "--", *paths)) | {p for p in paths if os.path.lexists(p)} if paths else set()
    c = Change(before, paths, exists_now)
    packages = {os.path.dirname(p) for p in before[0] | c.after[0] if os.path.basename(p) == "Cargo.toml"}
    unignored = set(c.add) - ignored(c.add)
    for p in c.add:
        if p not in unignored or cargo_target(p, packages):
            print("wide %s" % p)
    for label, r in sorted(record["rows"].items()):
        if label in stale or label in drift:
            continue
        print("valid %s" % label)
        if c.reaches(r):
            print("want %s" % label)
    return 0


def reached(paths):
    for line in sys.stdin:
        label, _, globs = line.rstrip("\n").partition("\x1f")
        if label and any(declared(p, globs.split()) for p in paths):
            print(label)
    return 0


def main(argv):
    if len(argv) == 5 and argv[0] == "reduce":
        return reduce(*argv[1:])
    if len(argv) == 4 and argv[0] == "reduce-row":
        return reduce_row(*argv[1:])
    if len(argv) == 4 and argv[0] == "merge":
        return merge(*argv[1:])
    if len(argv) == 4 and argv[0] == "check-row":
        return check_row(*argv[1:])
    if argv[:1] == ["reached"]:
        return reached(argv[1:])
    if len(argv) >= 4 and argv[0] == "plan":
        return plan(argv[1], argv[2], argv[3], argv[4:])
    sys.exit(__doc__)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
