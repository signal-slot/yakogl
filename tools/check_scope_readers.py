#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""A change must reach every gate row that reads a path it touches.

usage: python3 -I tools/check_scope_readers.py [--root <dir>] [--not-read <file>]
                [--changed <base> | --paths <path>... | --all] [--list]

`tools/check.sh --changed <base>` runs the rows the changed paths reach
through its path-to-scope map. A row that reads a tracked file the map does
not send to it stays out of the gate of the pull request that changes the
file, and main goes red after the merge: c35b3702 edited
docs/es3-cts-failures.md, which tools/cts/check-gles3-failures-doc-selftest.sh
read, and that self-test's row was not reached by a change of the document
(red for 15.5 hours, plan #425).

So this judges the change, in the gate of that change: for every path the
change touches (added or modified), every row that reads the path must be
reached by it. The row "scope map: a change reaches every row that reads a
path it touches" of tools/check.rows runs it without a mode; the change is
then the one check.sh runs for (`--changed <base>`, which it exports as
YAKOGL_CHECK_CHANGED_BASE: the diff from <base> to HEAD and the work tree's
own changes, as check.sh lists them). A run for no change (the nightly, a
full run) has no path to judge: it reads the rows and the declarations
below and says so.

  --changed <base>   the change from <base>, as above
  --paths <path>...  a change of those paths (the self-test; "what would a
                     change of this file miss")
  --all              every reader of the tree, as if every file changed: the
                     survey of what the map does not reach today. By hand
                     only; it is no row. It was one, with a list of the
                     pairs known on one day beside it: the list was a copy
                     of the tree's state that every other change made stale
                     (a renamed row, a new test, a host with a gap), and a
                     new reader went onto it instead of into a scope.
  --list             also print every reader found

There is no list of known misses. A miss that is in the tree today is
judged when a change touches its path, which is when it can break the row;
the change then names the scope (or the reader moves to a fixture), once.

What is read, for every row:

  rows      check.sh's own: the script runs in plan mode (YAKOGL_CHECK_PLAN=1,
            every row, nothing executed) under `bash -x`, and each `scope`,
            `tests_row` and `step` call of the trace is read, so loops and
            variables are already expanded. Nothing of check.sh is parsed
            except the bodies of its functions (below).
  readers   of a row's command:
            - an argument that names a tracked file;
            - when that file is a shell or Python script, the tracked files
              its text names: a literal repository path, `$VAR/<path>` or
              `<path>` relative to the repository or to the script's own
              directory (a variable assigned from mktemp, TMPDIR or /tmp is
              scratch, not the repository), and a tracked directory under a
              `testdata` or `fixtures` component;
            - the same reading of an argument that is inline code (`sh -c`,
              `python3 -c`) and of the body of a check.sh function the
              command names;
            - for a `cargo test` row of the root package, tests/<name>.rs of
              each target it runs (`--test <name>`, `tests_row <name>`, or
              every target that holds code in the row's feature set when
              the command names none: tools/check_live_tests.py, as
              check.sh's cargo_test asks it), with what the target
              pulls in (`mod`, `#[path]`, `include!`, `include_str!`,
              `include_bytes!`) and each string literal in those sources that
              is the path of a tracked file or directory (what fs::read*,
              File::open and read_dir are given).
            A directory is one reader, written `<dir>/`: a changed file
            under it is read by the row.
  reached   `tools/check.sh --scope-of <path>` gives the path's scopes, and
            the row is selected as check.sh's wanted() selects it: the path's
            scopes hold `all`, or the row's hold `all`, `licence` or one of
            the path's, or the row runs a test target that
            tools/check_tests_reach.py names for a path of the `tests` scope.
            A whole-suite row narrowed to those targets (tests_narrow_row)
            reaches the path only when they include every target reading it.
            The scope map is judged, not the reads record
            (tools/check_reads.py): a row the record answers for runs for
            what it read whatever the map says, and the map is what selects
            every other row, and every row of a run without a record.

Each reader of a touched path that is not reached is printed as

  unreached: <row> reads <path>
             (named at <where>; the row's scopes: ...; the path's: ...)

and the exit status is 1. The fix is in the change: a claim of the path in
the check.rows file of its directory (`paths:` and `scope:` with a scope of
the row), `also <scope>` on the gate line of the test that reads it, or a
reader that reads a fixture instead of the live file.

The reading of a script is textual, so a script that names a path without
reading it (a pattern it greps for, an argument it gives the scope map) is
taken for a reader. tools/check_scope_readers.not-read says so, one
declaration per line:

  not-read: <script> names <path>   TAB   why it is not a read

`<path>` may be `*`, every path the script names. A declaration that hides
nothing is stale and fails (on a host whose plan has a `gap`, rows are
absent for that reason: it is noted and not judged). A written file
(`> <path>`), a path under a variable assigned from mktemp, TMPDIR or /tmp,
a relative path after a `cd` into one, and a Python docstring are not
readers in the first place.

Not read: clippy rows, `cargo test` rows of other packages (`-p`,
`--manifest-path`) and `--lib` rows (their sources are under src/, which the
map sends to every row or to the GPU's), scripts a script starts, paths a
script builds from pieces, and a removed path (nothing in the tree can name
it and still run). Exit 2: check.sh could not list its rows or its scopes,
or <base> is not a commit.
"""
import importlib.util
import multiprocessing
import multiprocessing.pool
import os
import re
import shlex
import subprocess
import sys
import threading

HERE = os.path.dirname(os.path.abspath(__file__))
GATE = "tools/check.sh"
NOT_READ_FILE = "tools/check_scope_readers.not-read"
BASE_ENV = "YAKOGL_CHECK_CHANGED_BASE"
REACH = "tools/check_tests_reach.py"
LIVE = "tools/check_live_tests.py"
TESTS = "tests"
JOBS = max(1, min(8, os.cpu_count() or 1))

TRACE_CALL = re.compile(r"^\++ (step|scope|tests_row)(?: |$)")
FUNCTION = re.compile(r"^(\w+)\(\) [{(]\n(.*?)^[})]\n", re.M | re.S)
ASSIGN = re.compile(r"^\s*(?:(?:local|export|readonly|declare)\s+(?:-\w+\s+)*)?(\w+)=(.*)$", re.M)
SCRATCH = re.compile(r"mktemp|TMPDIR|tempfile|/tmp\b")
# a path: from a `/` (after a variable, or absolute), or a relative one that is
# not the tail of a variable's name
PATH_RUN = re.compile(r"/[A-Za-z0-9_./+-]{2,}|(?<![A-Za-z0-9_./+\-${])[A-Za-z0-9_.+-][A-Za-z0-9_./+-]{2,}")
VAR_BEFORE = re.compile(r"\$\{?(\w+)\}?\"?$")
CD = re.compile(r"(^\s*|[(;&|]\s*)cd\s+(?:--\s+)?\"?\$\{?(\w+)")
WRITTEN = re.compile(r">\s*\"?$")
NOT_READ = re.compile(r"^not-read: (\S+) names (\S+)$")
PY_TRIPLE = re.compile(r'''("""|\'\'\')(?:.|\n)*?\1''')
FIXTURE_DIR = re.compile(r"(^|/)(testdata|fixtures)(/|$)")
SCRIPT_EXT = (".sh", ".bash", ".py")

RS_MOD = re.compile(r"^\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;", re.M)
RS_PATH_ATTR = re.compile(r'#\[\s*path\s*=\s*"([^"]+)"\s*\]')
RS_INCLUDE = re.compile(r'\binclude(?:_str|_bytes)?!\s*\(\s*"([^"]+)"')
RS_STRING = re.compile(r'"((?:[^"\\\n]|\\.)*)"')
RS_COMMENT = re.compile(r"^\s*//.*$", re.M)

CARGO_NOT_SUITE = {"-p", "--package", "--manifest-path", "--test", "--lib", "--doc", "--bin", "--bins",
                   "--example", "--examples", "--bench", "--benches", "--workspace"}


def die(msg):
    print("check_scope_readers: " + msg, file=sys.stderr)
    sys.exit(2)


class Tree:
    """The tracked files under a root, and the directories they make."""

    def __init__(self, root):
        self.root = root
        self.files = set(self._list())
        self.dirs = {}
        for f in sorted(self.files):
            parts = f.split("/")
            for n in range(1, len(parts)):
                self.dirs.setdefault("/".join(parts[:n]), []).append(f)
        self._text = {}

    def _list(self):
        try:
            top = subprocess.run(["git", "-C", self.root, "rev-parse", "--show-toplevel"],
                                 capture_output=True, text=True)
            if top.returncode == 0 and os.path.realpath(top.stdout.strip()) == os.path.realpath(self.root):
                out = subprocess.run(["git", "-C", self.root, "ls-files", "-z"], check=True,
                                     capture_output=True, text=True).stdout
                return [p for p in out.split("\0") if p and os.path.isfile(os.path.join(self.root, p))]
        except (OSError, subprocess.CalledProcessError):
            pass
        # not a checkout of its own (a fixture tree): every file under it
        out = []
        for base, dirs, names in os.walk(self.root):
            dirs[:] = sorted(d for d in dirs if d != ".git")
            for n in names:
                out.append(os.path.relpath(os.path.join(base, n), self.root).replace(os.sep, "/"))
        return out

    def text(self, rel):
        if rel not in self._text:
            try:
                with open(os.path.join(self.root, rel), encoding="utf-8", errors="replace") as f:
                    self._text[rel] = f.read()
            except OSError:
                self._text[rel] = ""
        return self._text[rel]

    def is_script(self, rel):
        if rel.endswith(SCRIPT_EXT):
            return True
        return "." not in os.path.basename(rel) and self.text(rel).startswith("#!")


def norm(path):
    p = os.path.normpath(path).replace(os.sep, "/")
    return None if p.startswith("..") or p.startswith("/") or p == "." else p


class Row:
    def __init__(self, label, scopes, tests, argv):
        self.label = label
        self.scopes = scopes
        self.tests = tests
        self.argv = argv
        self.suite = False
        # path (a file, or "<dir>/") -> the test targets of this row that read
        # it, or None when something other than a test target does
        self.readers = {}
        self.where = {}  # path -> what names it, for the report

    def read(self, path, where, target=None):
        self.where.setdefault(path, where)
        if target is None:
            self.readers[path] = None
        elif path not in self.readers:
            self.readers[path] = {target}
        elif self.readers[path] is not None:
            self.readers[path].add(target)


def plan_rows(root):
    """The rows of <root>/tools/check.sh, from the trace of its plan mode."""
    r, w = os.pipe()
    env = dict(os.environ, YAKOGL_CHECK_PLAN="1", PS4="+ ", BASH_XTRACEFD=str(w))
    for name in ("YAKOGL_CHECK_PATHS", "YAKOGL_CHECK_CONFIGS", "YAKOGL_CHECK_NO_CLIPPY", "YAKOGL_CHECK_INPUT_KEYS",
                 "YAKOGL_CHECK_JOBS", "SHELLOPTS"):
        env.pop(name, None)
    try:
        proc = subprocess.Popen(["bash", "-x", GATE], cwd=root, env=env, pass_fds=(w,), stdin=subprocess.DEVNULL,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    except OSError as e:
        die("cannot run %s: %s" % (GATE, e))
    os.close(w)
    out_box = []
    reader = threading.Thread(target=lambda: out_box.append(proc.stdout.read()))
    reader.start()
    with os.fdopen(r, "rb") as f:
        trace = f.read().decode("utf-8", "replace")
    reader.join()
    proc.wait()
    out = re.sub(r"\x1b\[[0-9;]*m", "", out_box[0].decode("utf-8", "replace"))
    if proc.returncode == 2:
        die("%s could not list its rows (exit 2):\n%s" % (GATE, out[-2000:]))
    gaps = [ln for ln in out.splitlines() if ln.startswith("gap ")]

    rows, scopes, tests = [], ["all"], []
    lines = trace.split("\n")
    i = 0
    while i < len(lines):
        m = TRACE_CALL.match(lines[i])
        if not m:
            i += 1
            continue
        # an argument with a newline in it goes on over the next lines
        text, words = lines[i], None
        for j in range(i, min(i + 400, len(lines))):
            if j > i:
                text += "\n" + lines[j]
            try:
                words = shlex.split(text.split(" ", 1)[1])
                i = j
                break
            except ValueError:
                continue
        i += 1
        if words is None:
            die("cannot read the trace of %s at: %s" % (GATE, lines[i - 1][:200]))
        call, args = words[0], words[1:]
        if call == "scope":
            scopes = " ".join(args).split()
        elif call == "tests_row":
            tests = " ".join(args).split()
        elif args:
            row_tests = list(tests)
            for k in range(1, len(args) - 1):
                if args[k] == "--test":
                    row_tests.append(args[k + 1])
            rows.append(Row(" ".join(args[0].split()), list(scopes), row_tests, args[1:]))
            tests = []
    if not rows:
        die("%s planned no row:\n%s" % (GATE, out[-2000:]))
    return rows, gaps


def scratch_vars(text):
    """The variables of a script that hold a scratch directory, not the tree."""
    out = set()
    assigns = ASSIGN.findall(text)
    while True:
        more = {v for v, rhs in assigns if v not in out and
                (SCRATCH.search(rhs) or any(re.search(r"\$\{?%s\b" % re.escape(s), rhs) for s in out))}
        if not more:
            return out
        out |= more


def named_paths(tree, text, here, name):
    """{path: where}: the tracked files and fixture directories a script's
    text names, each with the first line that names it (<name>:<line>)."""
    if name.endswith(".py"):
        text = PY_TRIPLE.sub(lambda m: "\n" * m.group(0).count("\n"), text)
    lines = ["" if ln.lstrip().startswith("#") else ln for ln in text.split("\n")]
    scratch = scratch_vars("\n".join(lines))
    found = {}
    scratch_cwd = False  # the script has changed into a scratch directory
    for n, line in enumerate(lines, 1):
        cd_here = False
        for m in CD.finditer(line):
            into = m.group(2) in scratch
            cd_here = cd_here or into
            if not m.group(1).strip():
                scratch_cwd = into
        for m in PATH_RUN.finditer(line):
            tok, before = m.group(0), line[:m.start()]
            if tok.startswith("/"):
                var = VAR_BEFORE.search(before)
                if var and var.group(1) in scratch:
                    continue
                if var:
                    before = before[:var.start()]
            elif "/" not in tok or scratch_cwd or cd_here:
                # a bare name is not a path; a relative path under a scratch
                # directory is not the tree's
                continue
            if WRITTEN.search(before):
                continue
            rel = tok.lstrip("/")
            cands = [norm(rel)]
            if here is not None:
                cands.append(norm(os.path.join(here, rel)))
            for c in cands:
                if c is None:
                    continue
                c = c.rstrip(".") if c not in tree.files and c not in tree.dirs else c
                if c in tree.files:
                    found.setdefault(c, "%s:%d" % (name, n))
                    break
                if c in tree.dirs and FIXTURE_DIR.search(c):
                    found.setdefault(c + "/", "%s:%d" % (name, n))
                    break
    return found


def rs_pulled_in(tree, rel, text):
    here = os.path.dirname(rel)
    stem = os.path.splitext(os.path.basename(rel))[0]
    base = here if stem in ("mod", "main") or here == TESTS else os.path.join(here, stem)
    out = set()
    for m in RS_MOD.finditer(text):
        for c in (os.path.join(base, m.group(1) + ".rs"), os.path.join(base, m.group(1), "mod.rs"),
                  os.path.join(here, m.group(1) + ".rs"), os.path.join(here, m.group(1), "mod.rs")):
            c = norm(c)
            if c in tree.files:
                out.add(c)
    for rx in (RS_PATH_ATTR, RS_INCLUDE):
        for m in rx.finditer(text):
            c = norm(os.path.join(here, m.group(1)))
            if c in tree.files:
                out.add(c)
    return out


def target_reads(tree, target, cache):
    """{path: where}: what test target <target> reads, its sources included."""
    if target in cache:
        return cache[target]
    root = "%s/%s.rs" % (TESTS, target)
    seen, todo = {}, [(root, root)]
    while todo:
        f, where = todo.pop()
        if f in seen or f not in tree.files:
            continue
        seen[f] = where
        if not f.endswith(".rs"):
            continue
        text = RS_COMMENT.sub("", tree.text(f))
        todo.extend((g, f) for g in rs_pulled_in(tree, f, text))
        for m in RS_STRING.finditer(text):
            lit = m.group(1)
            if "/" not in lit.strip("/") and "." not in lit:
                continue
            c = norm(lit.lstrip("/"))
            if c in tree.files:
                pass
            elif c in tree.dirs and "/" in c:
                c += "/"
            else:
                continue
            if c not in seen:
                seen[c] = "%s:%d" % (f, text.count("\n", 0, m.start()) + 1)
    cache[target] = seen
    return seen


def live_targets(tree, argv, targets, cache):
    """The targets a whole-suite row builds: those holding code in its feature
    set (tools/check_live_tests.py, as check.sh's cargo_test asks it), or
    every target when the tool is not there or cannot tell."""
    feats, default = [], []
    for a, b in zip(argv, argv[1:]):
        if a in ("--features", "-F"):
            feats.append(b)
    if "--no-default-features" in argv:
        default = ["--no-default-features"]
    key = (",".join(feats), bool(default))
    if key not in cache:
        cache[key] = targets
        if os.path.isfile(os.path.join(tree.root, LIVE)):
            proc = subprocess.run([sys.executable, "-I", LIVE, "--split"] + default + [key[0]], cwd=tree.root,
                                  capture_output=True, text=True, stdin=subprocess.DEVNULL)
            live = [ln[5:] for ln in proc.stdout.split("\n") if ln.startswith("live ")]
            if proc.returncode == 0 and live:
                cache[key] = [t for t in targets if t in set(live)]
    return cache[key]


def find_readers(tree, rows, not_read):
    gate = tree.text(GATE)
    functions = dict(FUNCTION.findall(gate))
    targets = sorted(f[len(TESTS) + 1:-3] for f in tree.files
                     if f.startswith(TESTS + "/") and f.endswith(".rs") and f.count("/") == 1)
    script_cache, target_cache, live_cache = {}, {}, {}
    used = set()  # the not-read declarations that hid a path

    def named(key, text, here, name):
        if key not in script_cache:
            got = named_paths(tree, text, here, name)
            for path in list(got):
                for decl in ((name, path), (name, "*")):
                    if decl in not_read:
                        used.add(decl)
                        got.pop(path, None)
            script_cache[key] = got
        return script_cache[key]

    root = os.path.realpath(tree.root) + os.sep
    for row in rows:
        for n, arg in enumerate(row.argv):
            rel = arg[len(root):] if arg.startswith(root) else arg
            rel = None if os.path.isabs(rel) else norm(rel)
            if rel in tree.files:
                row.read(rel, "the row's command")
                if tree.is_script(rel):
                    for p, where in named(rel, tree.text(rel), os.path.dirname(rel), rel).items():
                        row.read(p, where)
            elif arg in functions:
                name = "%s %s()" % (GATE, arg)
                for p, where in named(name, functions[arg], None, name).items():
                    row.read(p, where)
            elif any(c.isspace() for c in arg):
                for p, where in named_paths(tree, arg, None, "the row's command").items():
                    row.read(p, where.rsplit(":", 1)[0])
        argv = row.argv
        cargo_test = "cargo_test" in argv or any(a == "cargo" and b == "test" for a, b in zip(argv, argv[1:]))
        run = [t for t in row.tests if "%s/%s.rs" % (TESTS, t) in tree.files]
        if cargo_test and not row.tests and not CARGO_NOT_SUITE.intersection(argv):
            row.suite = True
            run = live_targets(tree, argv, targets, live_cache)
        for t in run:
            for p, where in target_reads(tree, t, target_cache).items():
                row.read(p, where, t)
    return used


FORKED = None


def forked_targets(path):
    """Reach._targets in a forked worker (a bound method does not pickle)."""
    return FORKED._targets(path)


class Reach:
    """check.sh's selection of a row for one changed path."""

    def __init__(self, tree):
        self.tree = tree
        self.scopes = {}
        self.targets = {}
        self.mod = None
        path = os.path.join(tree.root, REACH)
        if os.path.isfile(path):
            try:
                spec = importlib.util.spec_from_file_location("check_tests_reach_of_tree", path)
                self.mod = importlib.util.module_from_spec(spec)
                spec.loader.exec_module(self.mod)
                # main() walks every target's sources for each call: once is enough
                inner, memo = self.mod.closure, {}
                self.mod.closure = lambda t: memo[t] if t in memo else memo.setdefault(t, inner(t))
            except Exception as e:  # the tool is not this file's: any failure means "cannot tell"
                print("check_scope_readers: %s cannot be loaded (%s): a tests path reaches every test target" %
                      (REACH, e), file=sys.stderr)
                self.mod = None

    def _scope_chunk(self, chunk):
        proc = subprocess.run(["bash", GATE, "--scope-of"] + chunk, cwd=self.tree.root, capture_output=True,
                              text=True, stdin=subprocess.DEVNULL)
        lines = [ln for ln in proc.stdout.split("\n") if ln]
        if proc.returncode != 0 or len(lines) != len(chunk):
            return "%s --scope-of failed (exit %d): %s" % (GATE, proc.returncode, proc.stderr[-500:])
        out = []
        for p, ln in zip(chunk, lines):
            if not ln.startswith(p + " ") and ln != p:
                return "%s --scope-of printed '%s' for %s" % (GATE, ln, p)
            out.append(ln[len(p):].split())
        return out

    def load(self, paths):
        """The scopes of <paths>, and the test targets of those in `tests`."""
        todo = sorted(p for p in paths if p not in self.scopes)
        chunks = [todo[n:n + 200] for n in range(0, len(todo), 200)]
        with multiprocessing.pool.ThreadPool(JOBS) as pool:
            for chunk, got in zip(chunks, pool.map(self._scope_chunk, chunks)):
                if isinstance(got, str):
                    die(got)
                self.scopes.update(zip(chunk, got))
        tests = [p for p in todo if "tests" in self.scopes[p] and "all" not in self.scopes[p]]
        if not tests:
            return
        # the first call reads every target's sources (memo); the workers are
        # forked after it and share them
        global FORKED
        self.targets[tests[0]] = self._targets(tests[0])
        rest = tests[1:]
        FORKED = self
        try:
            with multiprocessing.get_context("fork").Pool(JOBS) as pool:
                got = pool.map(forked_targets, rest, chunksize=8)
        except (OSError, ValueError):
            got = [self._targets(p) for p in rest]
        self.targets.update(zip(rest, got))

    def _targets(self, path):
        """ALL, WIDEN or the set of targets, as check.sh makes TEST_TARGETS."""
        got = "ALL"
        if self.mod is not None:
            try:
                got = self.mod.main([path]) or "ALL"
            except Exception:
                got = "ALL"
        return got if got in ("ALL", "WIDEN") else set(got.split()) | {"redaction_scan"}

    def test_targets(self, path):
        if path not in self.targets:
            self.targets[path] = self._targets(path)
        return self.targets[path]

    def file_reaches(self, path, row, targets):
        scopes = self.scopes[path]
        if "all" in scopes:
            return True
        tt = None
        if "tests" in scopes:
            tt = self.test_targets(path)
            if tt == "WIDEN":
                return True
        wanted = bool(row.tests and tt and (tt == "ALL" or tt.intersection(row.tests)))
        other = False  # a scope of the row besides `tests` selects it
        for s in row.scopes:
            if s in ("all", "licence"):
                return True
            if s in scopes:
                wanted = True
                other = other or s != "tests"
        if not wanted:
            return False
        # tests_narrow_row: the whole-suite row runs TEST_TARGETS only
        if row.suite and isinstance(tt, set) and not other and "local" not in row.scopes and targets is not None:
            return targets <= tt
        return True


def load_not_read(path):
    """The declarations: {(script, path or "*"): line}, and the problems of
    the file."""
    not_read, problems = {}, []
    try:
        with open(path, encoding="utf-8") as f:
            lines = f.read().split("\n")
    except OSError:
        return not_read, problems
    for n, ln in enumerate(lines, 1):
        if not ln.strip() or ln.lstrip().startswith("#"):
            continue
        text, tab, why = ln.partition("\t")
        decl = NOT_READ.match(" ".join(text.split()))
        if not tab or not why.strip() or not decl:
            problems.append("not-read: line %d: want 'not-read: <script> names <path>', a TAB, and the reason "
                            "(a reader the map does not reach is not listed here: name its scope)" % n)
        elif decl.groups() in not_read:
            problems.append("not-read: line %d: the declaration of line %d again" % (n, not_read[decl.groups()]))
        else:
            not_read[decl.groups()] = n
    return not_read, problems


def changed_paths(root, base):
    """The paths of the change from <base>, as check.sh --changed lists
    them: the diff to HEAD and the work tree's own changes, a rename as its
    old path and its new one."""
    def git(*args):
        return subprocess.run(["git", "-C", root] + list(args), capture_output=True, text=True,
                              stdin=subprocess.DEVNULL)
    if git("rev-parse", "--verify", "--quiet", base + "^{commit}").returncode != 0:
        die("--changed %s is not a commit" % base)
    diff = git("diff", "--no-renames", "--name-only", "-z", base, "HEAD")
    status = git("status", "--porcelain", "--no-renames", "-z")
    if diff.returncode != 0 or status.returncode != 0:
        die("cannot list the change from %s: %s" % (base, (diff.stderr + status.stderr)[-500:]))
    return {p for p in diff.stdout.split("\0") if p} | {e[3:] for e in status.stdout.split("\0") if e[3:]}


def main(argv):
    root, decls, listing, mode, base, paths = os.path.dirname(HERE), None, False, None, None, []
    args = list(argv)
    while args:
        a = args.pop(0)
        if a == "--root" and args:
            root = os.path.abspath(args.pop(0))
        elif a == "--not-read" and args:
            decls = os.path.abspath(args.pop(0))
        elif a == "--list":
            listing = True
        elif a == "--changed" and args and mode is None:
            mode, base = "changed", args.pop(0)
        elif a == "--all" and mode is None:
            mode = "all"
        elif a == "--paths" and args and mode is None:
            mode = "paths"
            while args and not args[0].startswith("--"):
                paths.append(args.pop(0))
        else:
            print(__doc__.split("\n\n")[1], file=sys.stderr)
            return 2
    if mode is None and os.environ.get(BASE_ENV):
        mode, base = "changed", os.environ[BASE_ENV]
    if decls is None:
        decls = os.path.join(root, NOT_READ_FILE)
    if not os.path.isfile(os.path.join(root, GATE)):
        die("no %s under %s" % (GATE, root))

    tree = Tree(root)
    not_read, problems = load_not_read(decls)
    rows, gaps = plan_rows(root)
    used = find_readers(tree, rows, not_read)

    # the files the change touches that are in the tree: None, every file
    if mode == "all":
        touched, what = None, "every file of the tree"
    elif mode is None:
        touched, what = set(), "no change to judge (no --changed, and %s is not set)" % BASE_ENV
    else:
        named = changed_paths(root, base) if mode == "changed" else set(filter(None, map(norm, paths)))
        touched = named & tree.files
        what = "%d path(s) of the change%s, %d in the tree" % (len(named), " from " + base if base else "",
                                                              len(touched))
    under = {}  # directory -> the touched files under it
    for f in touched or ():
        parts = f.split("/")
        for n in range(1, len(parts)):
            under.setdefault("/".join(parts[:n]), []).append(f)

    def judged(p):
        """The files of reader <p> (a file, or `<dir>/`) the change touches."""
        if p.endswith("/"):
            return tree.dirs[p[:-1]] if touched is None else sorted(under.get(p[:-1], ()))
        return [p] if touched is None or p in touched else []

    reach = Reach(tree)
    need = set()
    for row in rows:
        for p in row.readers:
            need.update(judged(p))
    reach.load(need)

    unreached = {}  # pair text -> the detail line
    pairs = 0
    for row in rows:
        for p in sorted(row.readers):
            pairs += 1
            if listing:
                print("reads: %s reads %s (%s)" % (row.label, p, row.where[p]))
            files = judged(p)
            bad = [f for f in files if not reach.file_reaches(f, row, row.readers[p])]
            if not bad:
                continue
            detail = "named at %s; the row's scopes: %s; the path's: %s" % (
                row.where[p], " ".join(row.scopes), " ".join(reach.scopes[bad[0]]) or "none")
            if p.endswith("/"):
                detail += "; %d of the %d touched file(s) under it, the first %s" % (len(bad), len(files), bad[0])
            unreached["%s reads %s" % (row.label, p)] = detail

    notes = 0
    for decl, n in sorted(not_read.items(), key=lambda kv: kv[1]):
        if decl in used:
            continue
        if gaps:
            notes += 1
            print("note: not-read line %d not judged here: this host's plan has %d gap(s), and no row it holds "
                  "runs '%s'" % (n, len(gaps), decl[0]))
            continue
        problems.append("stale: not-read line %d: %s names no tracked path %s that a row would read: remove "
                        "the line" % (n, decl[0], "at all" if decl[1] == "*" else "'%s'" % decl[1]))
    for msg in problems:
        print(msg)
    for pair in sorted(unreached):
        print("unreached: " + pair)
        print("           (%s)" % unreached[pair])
    print("check_scope_readers: %d row(s), %d reader(s); %s: %d file(s) a row reads, %d unreached reader(s); "
          "%d stale or malformed not-read line(s), %d not judged" %
          (len(rows), pairs, what, len(need), len(unreached), len(problems), notes))
    if unreached:
        print("check_scope_readers: FAIL: the change touches a path a row reads and does not reach that row. Name "
              "the path in a scope of the row (a `paths:` and `scope:` claim in the check.rows file of the path's "
              "directory, or `also <scope>` on the gate line of the test that reads it), or make the reader read "
              "a fixture instead of the live file; a script that names the path and does not read it: a line in "
              "%s" % NOT_READ_FILE)
    return 1 if unreached or problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
