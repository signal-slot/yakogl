#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The rows of tools/check.sh that read a tracked path their scope does not reach.

usage: tools/check_scope_readers.py [--root DIR] [--allow FILE] [--row GLOB]
                                    [--list | --suggest | --summary]

A pull request's gate runs `tools/check.sh --changed <merge base>`: only the
rows whose `scope` line names a scope of a changed path (the scope map,
path_scopes() in check.sh). A row that reads a path whose scopes it does not
carry is not run when only that path changes, so the change can land and break
the row on main. On 2026-11-30 c35b3702 changed docs/es3-cts-failures.md
(scope `docs`); the tools row check-gles3-failures-doc-selftest.sh reads that
document, did not run on that pull request, and main was red for 15.5 hours.

This checker finds every such row and path:

1. The rows: check.sh's plan (YAKOGL_CHECK_PLAN=1, every row, nothing run)
   under `bash -x`, with the stand-ins tools/check_scope_selftest.sh uses
   (a west workspace, a glmark2 tree) and no other input of the dependency
   layout (tools/cts/deps.toml), so the plan is the same on every host. From
   the trace, each `step` gives a row's label and expanded command, the
   `scope` line in force its scopes, and `tests_row` (or a `--test` in the
   command) its test targets. A row the plan prints as a `gap` has no command
   and is not read; the output names each (`not read`).
2. What a row reads (textual, one level deep):
   - the tracked paths named in its command;
   - the tracked paths named in the body of each check.sh function its
     command calls, unless that function is called by more than MACHINERY
     rows (cargo_test, selftest_row, ...: the gate's own machinery);
   - the tracked paths named in each tracked script (.sh, .py) its command or
     that function names (the self-test it runs), but not in the scripts that
     script calls in turn;
   - for a cargo test row, the sources of each test target it runs
     (tools/check_tests_reach.py's closure: mod, #[path], include!,
     include_str!, include_bytes!) and the paths those sources name in a read
     context (fs::read, read_dir, File::open, Path::new, join, concat!,
     CARGO_MANIFEST_DIR, ...). A row with no --test, --lib or -p runs every
     target tools/check_live_tests.py calls live in its feature set.
   A path is a literal (`tools/x`), relative to the script (`$here/../x`,
   `../x`), a brace list or a glob. Comments, Python docstrings and message
   lines (echo, printf, fail, print, ...) name nothing. In shell and Python
   text a directory counts only when it holds data (a component in DATA_DIRS);
   in Rust a directory in a read context always counts (read_dir).
3. Reach: a path's scopes come from `tools/check.sh --scope-of`, its test
   targets (scope `tests`) from tools/check_tests_reach.py, and a row is
   reached when check.sh's wanted() would select it for a diff of that path
   alone, narrowed as check.sh narrows the whole-suite test rows
   (tests_narrow_row). A glob or a directory is reached when every tracked
   file it covers is.

Every unreached (row, path) pair fails the check unless a line of the
allowlist (tools/check_scope_readers.allow) covers it:

    <row label> reads <path> -- <resolver>

where `*` in the label or the path matches any text, and <resolver> names
the work item or issue that removes the pair. A line without a resolver is an
error (exit 2); a line no pair matches is stale (exit 1): delete it in the
change that fixes its reader.

Output: one `unreached:` line per pair no line covers, one `stale allow:`
line per stale line, then every allowlist line with the pairs it covers
(`allowed:`), then a summary. --summary prints the counts per allowlist line
instead of every pair; --list prints every read with its verdict; --suggest
prints an allowlist line for each unreached pair. --row GLOB checks only the
rows whose label matches. --root DIR runs on another tree (the self-test's
fixtures): DIR/tools/check.sh is its gate.

Exit: 0 every pair reached or allowlisted, 1 an unreached pair or a stale
line, 2 the check could not run.
"""
import argparse
import functools
import importlib.util
import os
import re
import shlex
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

# a function the command of more rows than this calls is the gate's machinery
MACHINERY = 4
# a directory named in a shell or Python text counts as read when one of its
# components says it holds data
DATA_DIRS = {"testdata", "fixtures", "log", "data", "corpus", "reference", "expected", "golden", "records"}
# the first word of a shell line that only prints
SH_MESSAGE = re.compile(
    r"^\s*(?:[|&;]+\s*)?(?:echo|printf|fail|die|red|green|yellow|say|note|log|warn|info|ok|pass|skip|gap|"
    r"queue_line|usage|error|msg|check|expect|want|same)\b")
PY_MESSAGE = re.compile(r"^\s*(?:print|fail|ok|log|warn|note|sys\.exit|raise\s+\w+|parser\.error|check|expect|want)\s*\(")
RS_READ = re.compile(
    r"include_(?:str|bytes)!|fs::|read_to_string|read_dir|File::(?:open|create)|Path::new|PathBuf::from|"
    r"\.join\(|CARGO_MANIFEST_DIR|concat!|\bopen\(|\bread\(|\bload\w*\(|\bfixture")
RS_STRING = re.compile(r'"((?:[^"\\\n]|\\.)*)"')
# what a path token may hold; anything else separates tokens
TOKEN = re.compile(r"[A-Za-z0-9_.*?{},$/+@%~-]+")
CARGO_RUN = re.compile(r"(^|\s)(cargo_test|cargo\s+test|knobs_\w*tests|\w+_lib_tests)(\s|$)")
WHOLE_SUITE_OFF = {"-p", "--package", "--workspace", "--all", "--exclude", "--manifest-path", "--all-features",
                   "--lib", "--bins", "--bin", "--test", "--examples", "--example", "--benches", "--bench",
                   "--all-targets", "--doc"}


def die(msg):
    print("check_scope_readers: " + msg, file=sys.stderr)
    sys.exit(2)


class Tree:
    """The tracked files of the tree at `root`."""

    def __init__(self, root):
        self.root = os.path.realpath(root)
        files = None
        try:
            top = subprocess.run(["git", "rev-parse", "--show-toplevel"], cwd=self.root, capture_output=True,
                                 text=True, check=True).stdout.strip()
            if os.path.realpath(top) == self.root:
                out = subprocess.run(["git", "ls-files", "-z"], cwd=self.root, capture_output=True, text=True,
                                     check=True).stdout
                files = [p for p in out.split("\0") if p]
        except (OSError, subprocess.CalledProcessError):
            pass
        if files is None:
            # a fixture tree inside the checkout: every file under it
            files = []
            for d, dirs, names in os.walk(self.root):
                dirs[:] = [x for x in dirs if x not in (".git", "build", "target")]
                for n in names:
                    files.append(os.path.relpath(os.path.join(d, n), self.root))
        self.files = sorted(f for f in files if os.path.isfile(os.path.join(self.root, f)))
        self.fileset = set(self.files)
        self.dirs = {}
        for f in self.files:
            parts = f.split("/")
            for i in range(1, len(parts)):
                self.dirs.setdefault("/".join(parts[:i]), []).append(f)

    def text(self, rel):
        try:
            with open(os.path.join(self.root, rel), encoding="utf-8", errors="replace") as f:
                return f.read()
        except OSError:
            return ""

    @functools.lru_cache(maxsize=None)
    def glob(self, pattern):
        rx = re.compile("^" + "".join(
            ".*" if part == "**" else "[^/]*" if part == "*" else "[^/]" if part == "?" else re.escape(part)
            for part in re.split(r"(\*\*|\*|\?)", pattern)) + "$")
        return [f for f in self.files if rx.match(f)]


def brace_expand(tok):
    m = re.search(r"(?<!\$)\{([^{}]*,[^{}]*)\}", tok)
    if not m:
        return [tok]
    out = []
    for alt in m.group(1).split(","):
        out.extend(brace_expand(tok[:m.start()] + alt + tok[m.end():]))
    return out


def clean_text(text, kind):
    """`text` without what names nothing: comments, docstrings, message lines."""
    if kind == "py":
        text = re.sub(r'"""(?:.|\n)*?"""|\'\'\'(?:.|\n)*?\'\'\'', "", text)
    if kind == "rs":
        text = re.sub(r"/\*(?:.|\n)*?\*/", "", text)
    out = []
    for line in text.splitlines():
        s = line.strip()
        if kind in ("sh", "py"):
            if s.startswith("#"):
                continue
            if kind == "sh" and SH_MESSAGE.match(s):
                continue
            if kind == "py" and PY_MESSAGE.match(s):
                continue
            line = re.sub(r"(^|\s)#\s.*$", "", line)
        elif kind == "rs":
            if s.startswith("//"):
                continue
        out.append(line)
    return out


class Reads:
    """The tracked paths a text names."""

    def __init__(self, tree):
        self.tree = tree

    def resolve(self, tok, base, kind):
        """(shown path, [tracked files]) for one token, or None."""
        tree = self.tree
        tok = tok.strip(".,:;")
        tok = re.sub(r"\$\{(\w+)\}", r"$\1", tok)
        if "/" not in tok and not re.search(r"\.\w+$", tok):
            return None
        cands = []
        m = re.match(r"^\$\w+/(.*)$", tok)
        if m:
            rest = m.group(1)
            cands = [rest, os.path.join(base, rest)]
        elif tok.startswith("$"):
            return None
        elif tok.startswith("/"):
            rest = tok.lstrip("/")
            cands = [os.path.join(base, rest), rest] if rest.startswith("..") else [rest]
        elif tok.startswith(("./", "../")):
            cands = [os.path.join(base, tok)]
        else:
            cands = [tok, os.path.join(base, tok)] if base else [tok]
        for c in cands:
            if "$" in c:
                # a computed component: the directory before it
                c = c.split("$", 1)[0].rsplit("/", 1)[0]
                if not c or "/" not in c:
                    continue
            c = os.path.normpath(c)
            if c.startswith("..") or c == ".":
                continue
            if c in tree.fileset:
                return c, [c]
            if "*" in c or "?" in c:
                # a glob under a named directory, never one of the whole tree
                if "/" not in c or re.search(r"[*?]", c.split("/", 1)[0]):
                    continue
                hit = tree.glob(c)
                if hit:
                    return c, hit
                continue
            if c in tree.dirs and "/" in c:
                if kind == "rs" or DATA_DIRS & set(c.split("/")):
                    return c + "/", tree.dirs[c]
        return None

    def of_text(self, text, rel, kind):
        base = os.path.dirname(rel) if rel else ""
        found = {}
        lines = clean_text(text, kind)
        for i, line in enumerate(lines):
            if kind == "rs":
                # the line, or a call the line before opened and this one continues
                prev = lines[i - 1].rstrip() if i else ""
                if not (RS_READ.search(line) or (prev.endswith(("(", ",")) and RS_READ.search(prev))):
                    continue
                toks = [s for s in RS_STRING.findall(line)]
                toks = [t.lstrip("/") if t.startswith("/") else t for t in toks]
            else:
                toks = TOKEN.findall(line)
            for raw in toks:
                for tok in brace_expand(raw):
                    r = self.resolve(tok, base, kind)
                    if r:
                        found[r[0]] = r[1]
        found.pop(rel, None)
        return found


def kind_of(path):
    if path.endswith(".py"):
        return "py"
    if path.endswith(".rs"):
        return "rs"
    return "sh"


class Row:
    def __init__(self, label, scopes, tests, argv):
        self.label = label
        self.scopes = scopes
        self.tests = tests
        self.argv = argv


def plan_rows(tree):
    """Each row of the gate's plan at `tree`, from check.sh under bash -x."""
    gate = os.path.join(tree.root, "tools/check.sh")
    if not os.path.isfile(gate):
        die("no tools/check.sh under %s" % tree.root)
    with tempfile.TemporaryDirectory(prefix="scope-readers-") as tmp:
        for d in ("ws/zephyr", "gm2/src"):
            os.makedirs(os.path.join(tmp, d))
        # the same plan on every host: no input of the dependency layout
        # (tools/cts/deps.toml) a host exports, and no layout to load them from
        deps = set(re.findall(r'^name\s*=\s*"(\w+)"', tree.text("tools/cts/deps.toml"), re.M))
        env = {k: v for k, v in os.environ.items() if k not in deps and k not in (
            "YAKOGL_CHECK_CONFIGS", "MESA_V3D_TREE", "CCFARM_DEPS_DIR", "YAKOGL_CHECK_PATHS",
            "YAKOGL_CHECK_NO_CLIPPY", "YAKOGL_CHECK_JOBS", "YAKOGL_CHECK_INPUT_KEYS", "BASH_ENV", "ENV")}
        env.update(CONNECTED_DEPS_DIR=os.path.join(tmp, "no-layout"), ZEPHYR_WS=os.path.join(tmp, "ws"),
                   GLMARK2_SRC=os.path.join(tmp, "gm2"), MESA_V3D_TREE="", YAKOGL_CHECK_PLAN="1", PS4="+ ")
        p = subprocess.run(["bash", "-x", gate], cwd=tree.root, env=env, capture_output=True, text=True,
                           errors="replace")
    if p.returncode not in (0, 1):
        die("tools/check.sh's plan exited %d:\n%s" % (p.returncode, (p.stdout + p.stderr)[-2000:]))
    rows = []
    scopes, tests = ["all"], []
    for line in p.stderr.splitlines():
        m = re.match(r"^\++ (step|scope|tests_row)(?: (.*))?$", line)
        if not m:
            continue
        try:
            args = shlex.split(m.group(2) or "")
        except ValueError:
            args = (m.group(2) or "").split()
        if m.group(1) == "scope":
            scopes = " ".join(args).split() or ["all"]
        elif m.group(1) == "tests_row":
            tests = " ".join(args).split()
        elif args:
            rt = list(tests)
            for a, b in zip(args, args[1:]):
                if a == "--test":
                    rt.append(b)
            rows.append(Row(args[0], scopes, rt, args[1:]))
            tests = []
    if not rows:
        die("tools/check.sh's plan named no row (did step/scope/tests_row change?):\n%s" % p.stdout[-2000:])
    gaps = [ln[len("gap   "):] for ln in (re.sub(r"\x1b\[[0-9;]*m", "", x) for x in p.stdout.splitlines())
            if ln.startswith("gap   ")]
    return rows, gaps


def functions_of(tree):
    text = tree.text("tools/check.sh")
    out = {}
    for m in re.finditer(r"^(\w+)\(\) *\{\n(.*?)^\}", text, re.M | re.S):
        out[m.group(1)] = m.group(2)
    return out


def load_module(tree, rel):
    path = os.path.join(tree.root, rel)
    if not os.path.isfile(path):
        return None
    spec = importlib.util.spec_from_file_location("scope_readers_" + re.sub(r"\W", "_", rel), path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class PrefilterRe:
    """`re` for tools/check_tests_reach.py, with a substring test first.

    Its main() searches every target's text for a word (`\\bname\\b`, or the
    same with look-arounds); a text without the word as a substring cannot
    match, and skipping the regex then makes the answers the same and the
    check minutes faster.
    """
    WORD = re.compile(r"^(?:\\b|\(\?<!\[\\w\]\))(.*?)(?:\\b|\(\?!\[\\w\]\))$", re.S)

    def __getattr__(self, name):
        return getattr(re, name)

    def search(self, pattern, string, flags=0):
        m = self.WORD.match(pattern) if isinstance(pattern, str) else None
        if m and not flags:
            word = re.sub(r"\\(.)", r"\1", m.group(1))
            # only a word re.escape made: anything else is left to the regex
            if re.escape(word) == m.group(1) and word not in string:
                return None
        return re.search(pattern, string, flags)


class Gate:
    """check.sh's selection, for a diff of one path."""

    def __init__(self, tree):
        self.tree = tree
        self.scopes = {}
        reach = load_module(tree, "tools/check_tests_reach.py")
        if reach is not None:
            reach.re = PrefilterRe()
            reach.closure = functools.lru_cache(maxsize=None)(reach.closure)
            reach.outside_reads = functools.lru_cache(maxsize=None)(reach.outside_reads)
        self.reach = reach
        self._targets = {}

    def load_scopes(self, paths):
        paths = sorted(set(paths) - set(self.scopes))
        chunks = [paths[i:i + 150] for i in range(0, len(paths), 150)]

        def run(chunk):
            p = subprocess.run(["bash", os.path.join(self.tree.root, "tools/check.sh"), "--scope-of"] + chunk,
                               cwd=self.tree.root, capture_output=True, text=True)
            if p.returncode != 0:
                die("tools/check.sh --scope-of exited %d: %s" % (p.returncode, p.stderr[-500:]))
            return p.stdout

        with ThreadPoolExecutor(max_workers=os.cpu_count() or 2) as ex:
            for out in ex.map(run, chunks):
                for line in out.splitlines():
                    path, _, s = line.partition(" ")
                    self.scopes[path] = set(s.split())
        missing = [p for p in paths if p not in self.scopes]
        if missing:
            die("tools/check.sh --scope-of printed no scope for %s" % missing[0])

    def test_targets(self, path):
        """None (no `tests` scope), 'ALL', 'WIDEN' or the set of targets."""
        if "tests" not in self.scopes[path]:
            return None
        if path not in self._targets:
            if self.reach is None:
                got = "ALL"
            else:
                try:
                    got = self.reach.main([path])
                except Exception:  # noqa: BLE001 - check.sh takes a failure as ALL
                    got = "ALL"
            if got not in ("ALL", "WIDEN", ""):
                got = set(got.split()) | {"redaction_scan"}
            self._targets[path] = got or "ALL"
        return self._targets[path]

    def reaches(self, path, row, via):
        s = self.scopes[path]
        if "all" in s:
            return True
        tt = self.test_targets(path)
        if tt == "WIDEN":
            return True
        if row.tests and tt is not None and (tt == "ALL" or set(row.tests) & tt):
            return True
        if not any(r in ("all", "licence") or r in s for r in row.scopes):
            return False
        narrow = isinstance(tt, set) and all(
            r == "tests" or (r not in ("all", "licence", "local") and r not in s) for r in row.scopes)
        if narrow and via is not None:
            return via in tt
        return True


def live_split(tree, features, no_default):
    """`tools/check_live_tests.py --split`'s live targets, as check.sh asks."""
    cmd = [sys.executable, "-I", os.path.join(tree.root, "tools/check_live_tests.py"), "--split"]
    if no_default:
        cmd.append("--no-default-features")
    p = subprocess.run(cmd + [features], cwd=tree.root, capture_output=True, text=True)
    if p.returncode != 0:
        return None
    return [line.split()[1] for line in p.stdout.splitlines() if line.startswith("live ")]


class Checker:
    def __init__(self, tree, row_glob=None):
        self.tree = tree
        self.reads = Reads(tree)
        self.rows, self.gaps = plan_rows(tree)
        if row_glob:
            self.rows_checked = [r for r in self.rows if glob_match(row_glob, r.label)]
        else:
            self.rows_checked = self.rows
        self.funcs = functions_of(tree)
        calls = {}
        for r in self.rows:
            for f in set(a for a in r.argv if a in self.funcs):
                calls[f] = calls.get(f, 0) + 1
        self.machinery = {f for f, n in calls.items() if n > MACHINERY}
        self.gate = Gate(tree)
        self.targets = sorted(f[len("tests/"):-3] for f in tree.files if re.fullmatch(r"tests/[^/]+\.rs", f))
        self._target_reads = {}
        self._script_reads = {}
        self._live = {}

    def script_reads(self, rel):
        if rel not in self._script_reads:
            self._script_reads[rel] = self.reads.of_text(self.tree.text(rel), rel, kind_of(rel))
        return self._script_reads[rel]

    def target_reads(self, t):
        if t not in self._target_reads:
            rel = "tests/%s.rs" % t
            files = {rel}
            reach = self.gate.reach
            if reach is not None:
                try:
                    files = set(reach.closure(rel)[0])
                except Exception:  # noqa: BLE001
                    files = {rel}
            out = {}
            for f in sorted(files):
                if f in self.tree.fileset:
                    out[f] = [f]
                    if f.endswith(".rs"):
                        out.update(self.reads.of_text(self.tree.text(f), f, "rs"))
            self._target_reads[t] = out
        return self._target_reads[t]

    def row_targets(self, row):
        text = " ".join(row.argv)
        if row.label.startswith("clippy") or not CARGO_RUN.search(text):
            return list(row.tests)
        fn_bodies = " ".join(self.funcs.get(a, "") for a in row.argv if a in self.funcs and a not in self.machinery)
        tests = list(row.tests)
        if "--test" in fn_bodies:
            # a function that runs `--test "$1"`: its arguments that name a target
            tests += [a for a in row.argv if a in self.targets]
        if tests:
            return tests
        if any(a in WHOLE_SUITE_OFF or a.startswith(("--test=", "--bench=", "--bin=", "--example=", "--features=", "-F"))
               and a != "-F" for a in row.argv):
            return []
        if "--features" not in row.argv and "-F" not in row.argv:
            return []
        feats = []
        for a, b in zip(row.argv, row.argv[1:]):
            if a in ("--features", "-F"):
                feats.append(b)
        key = (",".join(feats), "--no-default-features" in row.argv)
        if key not in self._live:
            got = live_split(self.tree, key[0], key[1])
            self._live[key] = got if got is not None else list(self.targets)
        return self._live[key]

    def row_reads(self, row):
        """{(shown path, via target or None): [files]}"""
        out = {}
        scripts = []
        texts = []
        for a in row.argv:
            for part in [a] + a.split("=")[1:]:
                r = self.reads.resolve(part, "", "sh")
                if r:
                    out[(r[0], None)] = r[1]
                    if r[0].endswith((".sh", ".py")) and r[0] in self.tree.fileset:
                        scripts.append(r[0])
            if a in self.funcs and a not in self.machinery:
                texts.append(self.funcs[a])
        for body in texts:
            for shown, files in self.reads.of_text(body, "tools/check.sh", "sh").items():
                out[(shown, None)] = files
                if shown.endswith((".sh", ".py")) and shown in self.tree.fileset:
                    scripts.append(shown)
        for s in dict.fromkeys(scripts):
            for shown, files in self.script_reads(s).items():
                out[(shown, None)] = files
        for t in self.row_targets(row):
            for shown, files in self.target_reads(t).items():
                out.setdefault((shown, t), files)
        out.pop(("tools/check.sh", None), None)
        return out

    def run(self):
        """[(row, shown path, via, unreached files, files)]"""
        per_row = [(row, self.row_reads(row)) for row in self.rows_checked]
        need = set()
        for _, reads in per_row:
            for files in reads.values():
                need.update(files)
        self.gate.load_scopes(need)
        result = []
        for row, reads in per_row:
            for (shown, via), files in sorted(reads.items(), key=lambda kv: (kv[0][0], kv[0][1] or "")):
                bad = [f for f in files if not self.gate.reaches(f, row, via)]
                result.append((row, shown, via, bad, files))
        return result


def glob_match(pattern, text):
    rx = "^" + ".*".join(re.escape(p) for p in pattern.split("*")) + "$"
    return re.match(rx, text, re.S) is not None


def read_allow(path):
    lines = []
    if not os.path.isfile(path):
        return lines
    with open(path, encoding="utf-8") as f:
        for n, line in enumerate(f, 1):
            s = line.rstrip("\n")
            if not s.strip() or s.lstrip().startswith("#"):
                continue
            # a label may hold " reads " itself; a path holds no space
            m = re.match(r"^(.*) reads (\S+) -- (\S.*)$", s)
            if not m or not m.group(1).strip() or not m.group(2).strip():
                die("%s:%d: not '<row> reads <path> -- <resolver>': %s" % (path, n, s))
            lines.append({"n": n, "row": m.group(1), "path": m.group(2), "resolver": m.group(3).strip(),
                          "text": s, "pairs": []})
    return lines


def main(argv):
    ap = argparse.ArgumentParser(description="rows that read a tracked path their scope does not reach")
    ap.add_argument("--root", default=os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    ap.add_argument("--allow")
    ap.add_argument("--row")
    mode = ap.add_mutually_exclusive_group()
    mode.add_argument("--list", action="store_true")
    mode.add_argument("--suggest", action="store_true")
    mode.add_argument("--summary", action="store_true")
    a = ap.parse_args(argv)
    tree = Tree(a.root)
    allow_path = a.allow or os.path.join(tree.root, "tools/check_scope_readers.allow")
    allow = read_allow(allow_path)
    checker = Checker(tree, a.row)
    result = checker.run()
    gate = checker.gate

    unreached, nreads = [], 0
    for row, shown, via, bad, files in result:
        nreads += 1
        pair = "%s reads %s" % (row.label, shown)
        if a.list:
            print("%-9s %s%s  [row: %s] [path: %s]" % (
                "unreached" if bad else "reached", pair, " (test %s)" % via if via else "", " ".join(row.scopes),
                " ".join(sorted(set().union(*(gate.scopes[f] for f in files))))))
        if not bad:
            continue
        # the one line that covers the pair: the most literal (a glob read's
        # path holds a `*` itself), the first of equals
        hit = [ln for ln in allow if glob_match(ln["row"], row.label) and glob_match(ln["path"], shown)]
        if hit:
            best = max(hit, key=lambda ln: ((ln["row"] == row.label) + (ln["path"] == shown), -ln["n"]))
            best["pairs"].append(pair)
        else:
            unreached.append((row, shown, bad))
    if a.list:
        return 0
    seen = set()
    for row, shown, bad in unreached:
        key = (row.label, shown)
        if key in seen:
            continue
        seen.add(key)
        if a.suggest:
            print("%s reads %s -- ?" % (row.label, shown))
            continue
        scopes = " ".join(sorted(set().union(*(gate.scopes[f] for f in bad))))
        more = "" if len(bad) == 1 and bad[0] == shown else " (%d file(s) unreached, e.g. %s)" % (len(bad), bad[0])
        print("unreached: [row scopes: %s] %s reads %s [path scopes: %s]%s" % (
            " ".join(row.scopes), row.label, shown, scopes, more))
    if a.suggest:
        return 0
    for g in checker.gaps:
        print("not read (a gap in the plan, no command): " + g)
    stale = [ln for ln in allow if not ln["pairs"]] if not a.row else []
    for ln in stale:
        print("stale allow: %s:%d: %s" % (os.path.relpath(allow_path, tree.root), ln["n"], ln["text"]))
    for ln in allow:
        pairs = sorted(set(ln["pairs"]))
        if not pairs:
            continue
        print("allow %d pair(s), line %d: %s" % (len(pairs), ln["n"], ln["text"]))
        if not a.summary:
            for p in pairs:
                print("  allowed: " + p)
    allowed = len({p for ln in allow for p in ln["pairs"]})
    print("check_scope_readers: %d row(s) (%d checked, %d gap(s) not read), %d read(s), %d unreached "
          "(%d allowlisted, %d not), %d allowlist line(s), %d stale" % (
              len(checker.rows), len(checker.rows_checked), len(checker.gaps), nreads, allowed + len(seen), allowed,
              len(seen), len(allow), len(stale)))
    return 1 if seen or stale else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
