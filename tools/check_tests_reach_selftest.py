#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-row: row: tools   check_tests_reach_selftest.py (the targets a change of tests/ reaches = a search a path)
# gate-row: run: python3 -I tools/check_tests_reach_selftest.py
"""Self-test of tools/check_tests_reach.py on small trees made here.

Run: python3 -I tools/check_tests_reach_selftest.py

The tool looks names up in an index of words and greps outside tests/ once
for all paths (issue #35213). The reference below is the reading it
replaced: for each path a regex over the joined sources of every target and
a `git grep`. On every tree the two must agree on each path alone, on each
ordered pair of paths (the first ALL or WIDEN ends the reading) and on all
paths at once. Each path's answer alone is also written here, so that the
two cannot agree on nothing. Last, the comparison must see an index that
lost a word and an outside reading that lost a name.
"""
import importlib.util
import itertools
import os
import re
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("check_tests_reach", os.path.join(HERE, "check_tests_reach.py"))
tool = importlib.util.module_from_spec(spec)
spec.loader.exec_module(tool)

# the trees are repositories of their own
for name in [k for k in os.environ if k.startswith("GIT_")]:
    del os.environ[name]


# The reference: the tool as it was before issue #35213, with its reading of
# `mod` and `include!` lines (pulled_in) and of a path's keys (keys_of),
# which did not change.
def ref_closure(target):
    seen, todo, texts = set(), [target], []
    while todo:
        f = todo.pop()
        if f in seen:
            continue
        seen.add(f)
        t = tool.read(f)
        texts.append(t)
        if f.endswith(".rs"):
            todo.extend(tool.pulled_in(f, t))
    return seen, "\n".join(texts)


def ref_outside_reads(rel):
    base = os.path.basename(rel)
    out = subprocess.run(
        ["git", "grep", "-lF", "-e", base, "--", "tools", "src", "driver", "capi", "examples", "build.rs",
         "Cargo.toml", ".github", ":!*.md"],
        cwd=tool.ROOT, capture_output=True, text=True).stdout
    return bool(out.strip())


def ref_main(paths, memo):
    """The reference's answer. `memo` keeps a tree's closures and git greps."""
    d = os.path.join(tool.ROOT, "tests")
    roots = {f[:-3]: "tests/%s" % f for f in os.listdir(d) if f.endswith(".rs") and os.path.isfile(os.path.join(d, f))}
    for f in os.listdir(d):
        if os.path.isfile(os.path.join(d, f, "main.rs")):
            if f in roots:
                return "ALL"
            roots[f] = "tests/%s/main.rs" % f
    if not roots:
        return "ALL"
    if "info" not in memo:
        memo["info"] = {t: ref_closure(r) for t, r in roots.items()}
    info = memo["info"]
    hit = set()
    for p in paths:
        p = os.path.normpath(p)
        parts = p.split("/")
        if parts[0] != "tests" or len(parts) < 2:
            return "ALL"
        if len(parts) == 2 and p.endswith(".rs"):
            t = parts[1][:-3]
            if t in info:
                hit.add(t)
            for u, (files, _) in info.items():
                if p in files:
                    hit.add(u)
            if t not in info:
                for u, (_, text) in info.items():
                    if re.search(r'\b%s\b' % re.escape(t), text):
                        hit.add(u)
            continue
        if parts[1] == "fixtures" or not p.endswith(".rs"):
            if p not in memo:
                memo[p] = ref_outside_reads(p)
            if memo[p]:
                return "WIDEN"
        found = set()
        ks = tool.keys_of(p)
        for u, (files, text) in info.items():
            if p in files or any(re.search(r'(?<![\w])%s(?![\w])' % re.escape(k), text) for k in ks):
                found.add(u)
        if not found:
            return "ALL"
        hit |= found
    return " ".join(sorted(hit)) if hit else "ALL"


# file -> text. LINKS: symbolic link -> what it points to. A path of MISSING is
# tracked and not in the work tree, one of UNTRACKED only in the work tree.
TREE = {
    "tests/alone.rs": "#[test]\nfn it_runs() {}\n",
    "tests/shared.rs": "pub fn helper() {}\n",
    "tests/user.rs": "mod shared;\nmod common;\n",
    "tests/common/mod.rs": "pub mod deep;\n",
    "tests/common/deep.rs": 'const D: &str = include_str!("../fixtures/deep_only.txt");\n',
    "tests/multi/main.rs": "mod part;\n// formerly gone_target, and not gone_target2x\n",
    "tests/multi/part.rs": '#[path = "../odd/place.rs"]\nmod place;\n',
    "tests/odd/place.rs": "pub fn p() {}\n",
    "tests/dirs.rs": 'const D: &str = "tests/fixtures/shader_set";\n',
    "tests/names.rs": 'fn n() { open("one-two.frag"); open("three.frag"); open("two-one.bin"); let _ = "größe.txt"; }\n',
    "tests/near.rs": 'fn n() { open("xlonely.txt"); open("lonely_txt"); open("lonely2.txt"); }\n',
    "tests/fixtures/deep_only.txt": "d\n",
    "tests/fixtures/shader_set/a.vert": "v\n",
    "tests/fixtures/shader_set/b.expect.json": "{}\n",
    "tests/fixtures/one-two.frag": "f\n",
    "tests/fixtures/frag-two-one.bin": "f\n",
    "tests/fixtures/größe.txt": "f\n",
    "tests/fixtures/lonely.txt": "f\n",
    "tests/fixtures/part.rs": "fixture source\n",
    "tests/fixtures/shader_set/tool_reads.txt": "t\n",
    "tests/fixtures/shader_set/tail.txt": "t\n",
    "tests/fixtures/shader_set/in_binary.txt": "t\n",
    "tests/fixtures/shader_set/in_doc.txt": "t\n",
    "tests/fixtures/shader_set/in_link.txt": "t\n",
    "tests/fixtures/shader_set/in_missing.txt": "t\n",
    "tests/fixtures/shader_set/in_untracked.txt": "t\n",
    "tests/fixtures/shader_set/in_elsewhere.txt": "t\n",
    "tests/fixtures/shader_set/dotXtxt": "t\n",
    "tests/fixtures/shader_set/CASE.txt": "t\n",
    "tools/reader.sh": "cat tests/fixtures/shader_set/tool_reads.txt\ncat long_tail.txt.gz dot.txt case.txt\n",
    "tools/blob.bin": "\0\1in_binary.txt\0",
    "tools/NOTES.md": "in_doc.txt\n",
    "tools/gone.sh": "in_missing.txt\n",
    "tools/new.sh": "in_untracked.txt\n",
    "docs/list.txt": "in_elsewhere.txt in_link.txt\n",
    "build.rs": "fn main() { /* read_by_build.dat */ }\n",
}
LINKS = {"tools/link": "../docs/list.txt"}
MISSING = ["tools/gone.sh"]
UNTRACKED = ["tools/new.sh"]
# changed path -> the answer for it alone
PATHS = {
    # a root file, one another target pulls in, a target of modules
    "tests/alone.rs": "alone",
    "tests/shared.rs": "shared user",
    "tests/multi/main.rs": "multi",
    # a module in a directory
    "tests/common/mod.rs": "user",
    "tests/common/deep.rs": "user",
    "tests/multi/part.rs": "multi",
    "tests/odd/place.rs": "multi",
    # a fixture directory, a fixture by its name, one pulled in
    "tests/fixtures/shader_set/a.vert": "dirs",
    "tests/fixtures/shader_set/b.expect.json": "dirs",
    "tests/fixtures/one-two.frag": "names",
    "tests/fixtures/größe.txt": "names",
    "tests/fixtures/deep_only.txt": "user",
    "tests/fixtures/part.rs": "multi",
    # deleted: a file, a target another names, one no target names
    "tests/fixtures/shader_set/deleted.vert": "dirs",
    "tests/gone_target.rs": "multi",
    "tests/never_named.rs": "ALL",
    # its words are there, not next to each other; only inside longer words
    "tests/fixtures/frag-two-one.bin": "ALL",
    "tests/fixtures/lonely.txt": "ALL",
    # read outside tests/: by a tool, as the end of a longer name, by a file
    # with NUL bytes, by build.rs
    "tests/fixtures/shader_set/tool_reads.txt": "WIDEN",
    "tests/fixtures/shader_set/tail.txt": "WIDEN",
    "tests/fixtures/shader_set/in_binary.txt": "WIDEN",
    "tests/read_by_build.dat": "WIDEN",
    # not a reader: a document, a link, a file not in the work tree or not
    # tracked, a directory not looked at, another character or case
    "tests/fixtures/shader_set/in_doc.txt": "dirs",
    "tests/fixtures/shader_set/in_link.txt": "dirs",
    "tests/fixtures/shader_set/in_missing.txt": "dirs",
    "tests/fixtures/shader_set/in_untracked.txt": "dirs",
    "tests/fixtures/shader_set/in_elsewhere.txt": "dirs",
    "tests/fixtures/shader_set/dotXtxt": "dirs",
    "tests/fixtures/shader_set/CASE.txt": "dirs",
    # unknown, and outside tests/
    "tests/unknown/thing.dat": "ALL",
    "tests/unknown/thing.rs": "ALL",
    "src/lib.rs": "ALL",
    "tests": "ALL",
}

ran = fails = 0


def check(what, ok):
    global ran, fails
    ran += 1
    if not ok:
        fails += 1
        print("check_tests_reach_selftest: FAIL: %s" % what)


def make(top, files, links=(), missing=(), untracked=()):
    for p, text in files.items():
        os.makedirs(os.path.dirname(os.path.join(top, p)), exist_ok=True)
        with open(os.path.join(top, p), "w", encoding="utf-8") as f:
            f.write(text)
    for p in links:
        os.symlink(links[p], os.path.join(top, p))
    subprocess.run(["git", "init", "-q"], cwd=top, check=True)
    subprocess.run(["git", "add", "-A", "-f", "--", ".", *(":!" + p for p in untracked)], cwd=top, check=True)
    for p in missing:
        os.remove(os.path.join(top, p))
    tool.ROOT = top


def differing(paths, memo):
    """The lists of paths on which the tool and the reference differ."""
    lists = [[p] for p in paths] + [list(q) for q in itertools.permutations(paths, 2)] + [list(paths)]
    return [(q, new, ref) for q in lists for new, ref in [(tool.main(q), ref_main(q, memo))] if new != ref]


def agree(what, paths, memo):
    bad = differing(paths, memo)
    check("%s: %d list(s) of paths differ, the first: %s" % (what, len(bad), bad[:1]), not bad)


with tempfile.TemporaryDirectory(prefix="tests-reach.") as tmp:
    top = os.path.join(tmp, "tree")
    make(top, TREE, LINKS, MISSING, UNTRACKED)
    memo = {}
    for path, want in PATHS.items():
        got = tool.main([path])
        check("%s: want '%s', got '%s'" % (path, want, got), got == want)
    # the pairs read the outside files again and again: one answer a list
    # of names is enough
    reading, kept = tool.outside_reads, {}

    def once(names):
        k = frozenset(names)
        if k not in kept:
            kept[k] = reading(names)
        return kept[k]

    tool.outside_reads = once
    agree("tree", list(PATHS), memo)
    narrow = [p for p, want in PATHS.items() if want not in ("ALL", "WIDEN")]
    check("all narrow paths at once", tool.main(narrow) == ref_main(narrow, memo) == "alone dirs multi names shared user")

    # the comparison sees a word the index lost, and a name the grep lost
    index = tool.Sources.index
    for word in ("shader_set", "gone_target", "two"):
        def lost(self, word=word):
            index(self)
            self.words.pop(word, None)
        tool.Sources.index = lost
        check("an index without '%s' is not seen" % word, differing([p for p in PATHS if word in p], memo))
    tool.Sources.index = index
    tool.outside_reads = lambda names: reading(names) - {"tail.txt"}
    check("an outside reading without tail.txt is not seen", differing(["tests/fixtures/shader_set/tail.txt"], memo))
    tool.outside_reads = reading

    # no root file; two roots for one name
    for name, files in (("empty", {"tests/fixtures/x.txt": "x\n"}),
                        ("twice", {"tests/t.rs": "\n", "tests/t/main.rs": "\n"})):
        make(os.path.join(tmp, name), files)
        paths = list(files)
        check("%s: %s" % (name, tool.main(paths)), tool.main(paths) == "ALL")
        agree(name, paths, {})

print("check_tests_reach_selftest: %d checks, %d failed" % (ran, fails))
sys.exit(1 if fails or not ran else 0)
