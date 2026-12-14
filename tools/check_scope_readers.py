#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Every tracked file a row of tools/check.sh reads must reach that row.

usage: python3 -I tools/check_scope_readers.py [--root <dir>] [--allow <file>] [--list]

`tools/check.sh --changed <base>` runs the rows the changed paths reach
through its path-to-scope map. A row that reads a tracked file the map does
not send to it stays out of the gate of the pull request that changes the
file, and main goes red after the merge: c35b3702 edited
docs/es3-cts-failures.md, which tools/cts/check-gles3-failures-doc-selftest.sh
read, and that self-test's row was not reached by a change of the document.

What this checks, for every row:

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
              File::open and read_dir are given). A top-level module under a
              one-line `#[cfg(...)]` that is false for the row's features
              (`--features`, closed over Cargo.toml's [features] as
              tools/check_live_tests.py closes them) is not compiled there
              and not read; a cfg it cannot decide is read.
            A directory is one reader, written `<dir>/`: it is reached when
            every tracked file under it is.
  reached   `tools/check.sh --scope-of <path>` gives the path's scopes, and
            the row is selected as check.sh's wanted() selects it: the path's
            scopes hold `all`, or the row's hold `all`, `licence` or one of
            the path's, or the row runs a test target that
            tools/check_tests_reach.py names for a path of the `tests` scope.
            A whole-suite row narrowed to those targets (tests_narrow_row)
            reaches the path only when they include every target reading it.

Each reader not reached is printed as

  unreached: <row> reads <path>

and the exit status is 1. The allowlist (tools/check_scope_readers.allow)
may hold such a pair, one per line: `<row> reads <path>`, a TAB, and the
issue or plan item that resolves it (it holds none today: plan #374 resolved
the last). An allowlisted pair is not a failure; an entry that is no longer
an unreached reader is one (`stale:`), so the list only shrinks. An entry whose row this host's plan does not hold
is stale too, unless the plan printed a `gap` (a host input is missing and
rows are absent for that reason): then it is noted and not judged.

The reading of a script is textual, so a script that names a path without
reading it (a pattern it greps for, an argument it gives the scope map) is
taken for a reader. The same file says so, and that line stays:

  not-read: <script> names <path>   TAB   why it is not a read

`<path>` may be `*`, every path the script names. `<script>` may be `*`
for a file under a directory that rows read (a document among a test's
data: the README of a shader corpus): no reader of a directory above the
file reads it, and a reader that names the file itself still does. A
declaration that hides nothing is stale as well. A written file (`> <path>`), a path under a
variable assigned from mktemp, TMPDIR or /tmp, a relative path after a `cd`
into one, and a Python docstring are not readers in the first place.

Not read: clippy rows, `cargo test` rows of other packages (`-p`,
`--manifest-path`) and `--lib` rows (their sources are under src/, which the
map sends to every row or to the GPU's), scripts a script starts, and paths a
script builds from pieces. Exit 2: check.sh could not list its rows or its
scopes.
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
ALLOW = "tools/check_scope_readers.allow"
REACH = "tools/check_tests_reach.py"
LIVE = "tools/check_live_tests.py"
TESTS = "tests"
JOBS = max(1, min(8, os.cpu_count() or 1))

TRACE_CALL = re.compile(r"^\++ (step|scope|tests_row)(?: |$)")
GATE_PART = re.compile(r'^gate_file=(tools/gate/[a-z_]+\.sh); eval "\$GATE_PART"$', re.M)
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
CFG_ATTR = re.compile(r"^#\[(cfg\(.*\))\]\s*$")
OUTER_ATTR_LINE = re.compile(r"^#\[.*\]\s*$")
MOD_BLOCK = re.compile(r"^(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{\s*$")
MOD_ONE_LINE = re.compile(r"^(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*;\s*$")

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


def live_tests_module():
    """tools/check_live_tests.py beside this file (its cfg reading), or None."""
    global LIVE_MOD
    if LIVE_MOD is False:
        LIVE_MOD = None
        try:
            spec = importlib.util.spec_from_file_location("check_live_tests_of_checker", os.path.join(HERE, "..", LIVE))
            mod = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(mod)
            LIVE_MOD = mod
        except Exception:  # cannot read cfgs: every block is read
            LIVE_MOD = None
    return LIVE_MOD


LIVE_MOD = False


def row_features(tree, argv):
    """The cargo features a `cargo test` row builds with (Cargo.toml's
    [features], closed), or None when they cannot be told."""
    mod = live_tests_module()
    if mod is None:
        return None
    feats, default = [], "--no-default-features" not in argv
    for a, b in zip(argv, argv[1:]):
        if a in ("--features", "-F"):
            feats += [x for x in re.split(r"[,\s]+", b) if x]
    if not any(a in ("--features", "-F") for a in argv) and not any(
            a == "cargo" or a == "cargo_test" for a in argv):
        return None
    if default:
        feats.append("default")
    try:
        table, always, deps = mod.manifest_tables(tree.root)
        if table is None:
            return None
        got = mod.closure(feats, table if "default" in table else dict(table, default=[]), always, deps)
    except Exception:
        return None
    return None if got is None else frozenset(got)


def drop_dead_modules(text, feats):
    """<text> with each top-level `#[cfg(<predicate>)] mod <name> { ... }` (or
    `mod <name>;`) whose predicate is false for <feats> blanked, its lines
    kept as empty lines: rustc compiles none of it in that feature set. Only
    a one-line attribute at column 0 before a module at column 0, whose block
    ends at the next `}` at column 0, is read; anything else is kept (the
    reading errs towards a read)."""
    mod = live_tests_module()
    if feats is None or mod is None or "#[cfg(" not in text:
        return text
    lines = text.split("\n")
    i = 0
    while i < len(lines):
        m = CFG_ATTR.match(lines[i])
        if not m or i + 1 >= len(lines):
            i += 1
            continue
        try:
            tokens = mod.TOKEN.findall(m.group(1))
            tree, end = mod.parse(tokens, 0)
            dead = end == len(tokens) and tree[0] == "cfg" and len(tree[1]) == 1 and \
                mod.value(tree[1][0], feats) is False
        except Exception:
            dead = False
        j = i + 1
        while j < len(lines) and OUTER_ATTR_LINE.match(lines[j]):
            j += 1
        if not dead or j >= len(lines):
            i += 1
            continue
        if MOD_ONE_LINE.match(lines[j]):
            last = j
        elif MOD_BLOCK.match(lines[j]):
            last = next((k for k in range(j + 1, len(lines)) if lines[k] == "}"), None)
            if last is None:
                i += 1
                continue
        else:
            i += 1
            continue
        for k in range(i, last + 1):
            lines[k] = ""
        i = last + 1
    return "\n".join(lines)


def target_reads(tree, target, cache, feats=None):
    """{path: where}: what test target <target> reads, its sources included,
    when built with the features <feats> (None: not known, all of it)."""
    if (target, feats) in cache:
        return cache[(target, feats)]
    root = "%s/%s.rs" % (TESTS, target)
    seen, todo = {}, [(root, root)]
    while todo:
        f, where = todo.pop()
        if f in seen or f not in tree.files:
            continue
        seen[f] = where
        if not f.endswith(".rs"):
            continue
        text = drop_dead_modules(RS_COMMENT.sub("", tree.text(f)), feats)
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
    cache[(target, feats)] = seen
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
    # the gate is its script and the parts the script loads
    gate = tree.text(GATE)
    gate += "".join(tree.text(part) for part in GATE_PART.findall(gate))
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
        feats = row_features(tree, argv) if run else None
        for t in run:
            for p, where in target_reads(tree, t, target_cache, feats).items():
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
        return got if got in ("ALL", "WIDEN") else set(got.split())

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

    def unreached_files(self, path, row, targets):
        files = self.tree.dirs[path[:-1]] if path.endswith("/") else [path]
        return [f for f in files if not self.file_reaches(f, row, targets)]


def load_allow(path):
    """The allowlist: {pair text: (line, resolver)}, {(script, path or "*"):
    line} of the not-read declarations, and the problems of the file."""
    entries, not_read, problems = {}, {}, []
    try:
        with open(path, encoding="utf-8") as f:
            lines = f.read().split("\n")
    except OSError:
        return entries, not_read, problems
    for n, ln in enumerate(lines, 1):
        if not ln.strip() or ln.lstrip().startswith("#"):
            continue
        pair, tab, why = ln.partition("\t")
        pair = " ".join(pair.split())
        decl = NOT_READ.match(pair)
        if not tab or not why.strip() or not (decl or " reads " in pair):
            problems.append("allow: line %d: want '<row> reads <path>' or 'not-read: <script> names <path>', "
                            "a TAB, and the reason" % n)
        elif decl:
            if decl.groups() in not_read:
                problems.append("allow: line %d: the declaration of line %d again" % (n, not_read[decl.groups()]))
            not_read[decl.groups()] = n
        elif pair in entries:
            problems.append("allow: line %d: the pair of line %d again" % (n, entries[pair][0]))
        else:
            entries[pair] = (n, why.strip())
    return entries, not_read, problems


def main(argv):
    root, allow, listing = os.path.dirname(HERE), None, False
    args = list(argv)
    while args:
        a = args.pop(0)
        if a == "--root" and args:
            root = os.path.abspath(args.pop(0))
        elif a == "--allow" and args:
            allow = os.path.abspath(args.pop(0))
        elif a == "--list":
            listing = True
        else:
            print(__doc__.split("\n\n")[1], file=sys.stderr)
            return 2
    if allow is None:
        allow = os.path.join(root, ALLOW)
    if not os.path.isfile(os.path.join(root, GATE)):
        die("no %s under %s" % (GATE, root))

    tree = Tree(root)
    entries, not_read, problems = load_allow(allow)
    rows, gaps = plan_rows(root)
    used = find_readers(tree, rows, not_read)
    reach = Reach(tree)
    need = set()
    for row in rows:
        for p in row.readers:
            need.update(tree.dirs[p[:-1]] if p.endswith("/") else [p])
    reach.load(need)

    unreached = {}  # pair text -> where the path is named
    labels = set()
    pairs = 0
    for row in rows:
        labels.add(row.label)
        for p in sorted(row.readers):
            pairs += 1
            if listing:
                print("reads: %s reads %s (%s)" % (row.label, p, row.where[p]))
            bad = reach.unreached_files(p, row, row.readers[p])
            if p.endswith("/") and bad:
                # `not-read: * names <file>`: no reader of a directory above
                # <file> reads it (a document among a directory's data)
                hidden = [f for f in bad if ("*", f) in not_read]
                used.update(("*", f) for f in hidden)
                bad = [f for f in bad if f not in hidden]
            if bad:
                detail = "named at " + row.where[p]
                if p.endswith("/"):
                    detail += "; %d of its %d files, the first %s" % (len(bad), len(tree.dirs[p[:-1]]), bad[0])
                unreached["%s reads %s" % (row.label, p)] = detail

    for decl, n in sorted(not_read.items(), key=lambda kv: kv[1]):
        if decl not in used:
            problems.append("stale: allow line %d: %s names no tracked path %s that a row would read: remove "
                            "the line" % (n, decl[0], "at all" if decl[1] == "*" else "'%s'" % decl[1]))
    fails = len(problems)
    for msg in problems:
        print(msg)
    allowed = 0
    for pair in sorted(unreached):
        if pair in entries:
            allowed += 1
            continue
        fails += 1
        print("unreached: " + pair)
        print("           (%s)" % unreached[pair])
    notes = 0
    for pair, (n, _) in sorted(entries.items(), key=lambda kv: kv[1][0]):
        if pair in unreached:
            continue
        label = pair.rsplit(" reads ", 1)[0]
        if label not in labels and gaps:
            notes += 1
            print("note: allow line %d not judged here: this host's plan has %d gap(s) and no row '%s'" %
                  (n, len(gaps), label))
            continue
        fails += 1
        why = "the path reaches the row, or the row no longer reads it" if label in labels else "no such row"
        print("stale: allow line %d: %s (%s): remove the line" % (n, pair, why))
    print("check_scope_readers: %d row(s), %d reader(s), %d unreached (%d allowlisted), %d stale or malformed "
          "allow line(s), %d not judged" % (len(rows), pairs, len(unreached), allowed,
                                            fails - (len(unreached) - allowed), notes))
    if fails:
        print("check_scope_readers: FAIL: name the path in the row's scope (path_scopes in %s), or make the row "
              "read fixtures instead of the live file" % GATE)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
