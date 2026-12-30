#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Which integration test targets a change confined to tests/ reaches.

usage: tools/check_tests_reach.py <changed path>...

Prints one line, for tools/check.sh (the `tests` scope, docs/ci.md):

  ALL             cannot tell: run every test target of the test rows
  WIDEN           something outside tests/ reads a changed file: every row
  <target> ...    the targets (tests/<target>.rs, tests/<target>/main.rs) the paths reach

The reading is textual and conservative: a path selects more targets, never
fewer. A target is a root tests/<name>.rs or a tests/<name>/main.rs (a
target of several modules; Cargo.toml has no [[test]] entries). Its sources
are the root file and everything it pulls in with `mod`,
`#[path]`, `include!`, `include_str!` or `include_bytes!`, transitively. A
changed root tests/<name>.rs reaches <name> and every target that pulls it
in. A changed file under a tests/ subdirectory reaches the targets that pull
it in and those whose sources mention its path, name or directory (a fixture
is read by name). A fixture that anything outside tests/ also mentions
(tools/, src/, driver/, ...) is WIDEN: that reader is a row of its own.

A diff can hold thousands of paths (issue #35213), so nothing is read once a
path: a name is looked for only in the sources that hold all its words
(Sources.naming), and one grep looks for every path's name outside tests/
(outside_reads). tools/check_tests_reach_selftest.py holds the plain reading,
a search a path, and compares the answers.
"""
import os
import re
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TESTS = "tests"

MOD = re.compile(r'^\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;', re.M)
PATH_ATTR = re.compile(r'#\[\s*path\s*=\s*"([^"]+)"\s*\]')
INCLUDE = re.compile(r'\binclude(?:_str|_bytes)?!\s*\(\s*"([^"]+)"')
WORD = re.compile(r'\w+')
# where a reader outside tests/ is looked for
OUTSIDE = ["tools", "src", "driver", "capi", "examples", "build.rs", "Cargo.toml", ".github", ":!*.md"]
# files to one grep: their names are its arguments
GREP_FILES = 1000


def read(rel):
    try:
        with open(os.path.join(ROOT, rel), encoding="utf-8", errors="replace") as f:
            return f.read()
    except OSError:
        return ""


def exists(rel):
    return os.path.isfile(os.path.join(ROOT, rel))


def pulled_in(rel, text):
    """The repo-relative files `text` (the source of `rel`) pulls in."""
    here = os.path.dirname(rel)
    # a root file's `mod x;` is tests/x.rs; a mod.rs's is next to it
    base = here if os.path.basename(rel) in ("mod.rs", "main.rs") or here == TESTS else os.path.join(here, os.path.splitext(os.path.basename(rel))[0])
    out = set()
    for m in MOD.finditer(text):
        for c in (os.path.join(base, m.group(1) + ".rs"), os.path.join(base, m.group(1), "mod.rs"),
                  os.path.join(here, m.group(1) + ".rs"), os.path.join(here, m.group(1), "mod.rs")):
            if exists(c):
                out.add(os.path.normpath(c))
    for rx in (PATH_ATTR, INCLUDE):
        for m in rx.finditer(text):
            out.add(os.path.normpath(os.path.join(here, m.group(1))))
    return out


class Sources:
    """The sources of every target, each file read once.

    `roots` is target -> root file."""

    def __init__(self, roots):
        self.text = {}     # file -> its text
        self.targets = {}  # file -> the targets it is a source of
        self.words = {}    # word -> the files that hold it
        self.named = {}    # the answers of naming()
        pulls = {}
        for t, root in roots.items():
            todo = [root]
            while todo:
                f = todo.pop()
                if t in self.targets.setdefault(f, set()):
                    continue
                self.targets[f].add(t)
                if f not in pulls:
                    self.text[f] = read(f)
                    pulls[f] = pulled_in(f, self.text[f]) if f.endswith(".rs") else ()
                todo.extend(pulls[f])

    def index(self):
        for f, text in self.text.items():
            for w in set(WORD.findall(text)):
                self.words.setdefault(w, set()).add(f)

    def naming(self, form, key):
        """The targets with a source in which the regex `form` % key matches.

        `form` lets no word character stand next to the key, so every word of
        the key is a whole word of a text that matches: only the files that
        hold them all are searched."""
        if (form, key) not in self.named:
            if not self.words:
                self.index()
            words = WORD.findall(key)
            files = set.intersection(*(self.words.get(w, set()) for w in words)) if words else self.text
            rx = re.compile(form % re.escape(key))
            self.named[form, key] = set().union(*(self.targets[f] for f in files if rx.search(self.text[f])))
        return self.named[form, key]


def keys_of(rel):
    base = os.path.basename(rel)
    stem = os.path.splitext(base)[0]
    ks = {rel, base}
    if base in ("mod.rs", "main.rs"):
        ks = {rel, os.path.basename(os.path.dirname(rel))}
    else:
        ks.add(stem)
    parts = rel.split("/")
    # a file inside a fixture directory is read as part of that directory
    if len(parts) > 3:
        ks.add(parts[2])
    return {k for k in ks if k}


def outside_reads(names):
    """The `names` that a tracked file outside tests/ (OUTSIDE) holds."""
    env = dict(os.environ, LC_ALL="C")  # bytes, as they stand
    try:
        ls = subprocess.run(["git", "ls-files", "-s", "-z", "--"] + OUTSIDE, cwd=ROOT, capture_output=True).stdout
        # regular files (mode 100...): no symbolic link, no submodule
        files = [e.split(b"\t", 1)[1] for e in ls.split(b"\0") if e.startswith(b"100")]
        with tempfile.NamedTemporaryFile() as pats:
            pats.write(b"".join(os.fsencode(n) + b"\n" for n in names))
            pats.flush()

            def grep(some):
                # -s: a tracked file can be missing from the work tree
                r = subprocess.run(["grep", "-hasF", "-f", pats.name, "--"] + some, cwd=ROOT, env=env, capture_output=True)
                if r.stderr:
                    raise OSError(r.stderr.decode(errors="replace"))
                return set(r.stdout.split(b"\n"))

            with ThreadPoolExecutor(os.cpu_count()) as ex:
                lines = set().union(*ex.map(grep, (files[i:i + GREP_FILES] for i in range(0, len(files), GREP_FILES))))
    except OSError:
        return set(names)
    # the lines with any name: which names they are
    held = b"\n".join(lines)
    return {n for n in names if os.fsencode(n) in held}


def fixture(parts):
    """Whether something outside tests/ may read the path (its `parts`) by name."""
    return parts[1:2] == ["fixtures"] or not parts[-1].endswith(".rs")


def main(paths):
    d = os.path.join(ROOT, TESTS)
    roots = {f[:-3]: "%s/%s" % (TESTS, f) for f in os.listdir(d) if f.endswith(".rs") and os.path.isfile(os.path.join(d, f))}
    for f in os.listdir(d):
        if os.path.isfile(os.path.join(d, f, "main.rs")):
            if f in roots:
                return "ALL"  # two roots for one name: cargo refuses the package
            roots[f] = "%s/%s/main.rs" % (TESTS, f)
    if not roots:
        return "ALL"
    src = Sources(roots)
    paths = [os.path.normpath(p) for p in paths]
    outside = None
    hit = set()
    for p in paths:
        parts = p.split("/")
        if parts[0] != TESTS or len(parts) < 2:
            return "ALL"
        if len(parts) == 2 and p.endswith(".rs"):
            t = parts[1][:-3]
            if t in roots:
                hit.add(t)
            hit |= src.targets.get(p, set())
            # a deleted or renamed-away file: whoever names it
            if t not in roots:
                hit |= src.naming(r'\b%s\b', t)
            continue
        if fixture(parts):
            if outside is None:
                outside = outside_reads({os.path.basename(q) for q in paths if fixture(q.split("/"))})
            if os.path.basename(p) in outside:
                return "WIDEN"
        found = src.targets.get(p, set()).union(*(src.naming(r'(?<![\w])%s(?![\w])', k) for k in keys_of(p)))
        if not found:
            return "ALL"
        hit |= found
    return " ".join(sorted(hit)) if hit else "ALL"


if __name__ == "__main__":
    if len(sys.argv) < 2:
        print("usage: tools/check_tests_reach.py <changed path>...", file=sys.stderr)
        sys.exit(2)
    print(main(sys.argv[1:]))
