#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Self-test of tools/check_scope_readers.py on tools/testdata/check_scope_readers/.

usage: python3 -I tools/check_scope_readers_selftest.py

Each case is a copy of the miniature repository `repo/` in a scratch
directory (TMPDIR), with one of the other fixture directories laid over it
and, for the allowlist cases, an allowlist written here. The live tree and
the real tools/check.sh are not read: what the checker says about them is
its own row's business, not this self-test's.
"""
import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
CHECKER = os.path.join(HERE, "check_scope_readers.py")
FIXTURES = os.path.join(HERE, "testdata", "check_scope_readers")
ALLOW = "tools/check_scope_readers.allow"

DOC_PAIR = "tools doc_check self-test reads docs/table.md"
INCLUDE_PAIRS = [
    "test lib (words) reads shaders/list.txt",
    "test lib (words) reads shaders/words.txt",
    "test lib reads shaders/list.txt",
    "test lib reads shaders/words.txt",
]

checks = fails = 0


def check(label, ok, detail=""):
    global checks, fails
    checks += 1
    if not ok:
        fails += 1
        print("FAIL %s%s" % (label, ("\n" + detail.rstrip()) if detail else ""))


def tree(work, name, overlays=(), allow=None):
    """A copy of repo/ with <overlays> laid over it and <allow> as its allowlist."""
    root = os.path.join(work, name)
    shutil.copytree(os.path.join(FIXTURES, "repo"), root)
    for o in overlays:
        shutil.copytree(os.path.join(FIXTURES, o), root, dirs_exist_ok=True)
    if allow is not None:
        with open(os.path.join(root, ALLOW), "w", encoding="utf-8") as f:
            f.write(allow)
    return root


def run(root, *args):
    proc = subprocess.run([sys.executable, "-I", CHECKER, "--root", root] + list(args), capture_output=True,
                          text=True, stdin=subprocess.DEVNULL)
    return proc.returncode, proc.stdout + proc.stderr


def unreached(out):
    return sorted(ln[len("unreached: "):] for ln in out.split("\n") if ln.startswith("unreached: "))


def main():
    work = tempfile.mkdtemp(prefix="check-scope-readers-selftest.")
    try:
        # 1. every reader is reached
        rc, out = run(tree(work, "pass"))
        check("pass: exit 0", rc == 0, out)
        check("pass: nothing unreached", unreached(out) == [] and "5 row(s)" in out and " 0 unreached" in out, out)
        rc, out = run(os.path.join(work, "pass"), "--list")
        for want in ("reads: tools doc_check self-test reads tools/doc_check.sh (tools/doc_check_test.sh:13)",
                     "reads: tools doc_check self-test reads tools/testdata/doc/without-table.md ",
                     "reads: tools docs/table.md has its section reads docs/table.md (the row's command)",
                     "reads: test lib (words) reads tests/data/words.txt (tests/words.rs)",
                     "reads: test lib (words) reads tests/data/more.txt (tests/words.rs:12)",
                     "reads: test lib (words) reads tests/common.rs ",
                     "reads: test lib (words, and the list) reads shaders/list.txt (tools/check.sh words_listed():1)",
                     "reads: test lib reads tests/words.rs "):
            check("pass: --list has '%s'" % want, want in out, out)
        # the scratch copy the self-test writes and reads is not the live document
        check("pass: a path under a scratch directory is not a reader",
              "doc_check self-test reads docs/table.md" not in out, out)

        # 2. a self-test reads a document its scope does not name (c35b3702)
        rc, out = run(tree(work, "doc", ["doc-unreached"]))
        check("doc: exit 1", rc == 1, out)
        check("doc: names the row and the document, and only that pair", unreached(out) == [DOC_PAIR], out)
        check("doc: says where the path is named", "(named at tools/doc_check_test.sh:12)" in out, out)

        # 3. a test target's include_str! file and the file it opens are not reached
        rc, out = run(tree(work, "include", ["include-unreached"]))
        check("include: exit 1", rc == 1, out)
        check("include: the two files, for the target's row and the whole-suite row; not for the row in "
              "their scope", unreached(out) == INCLUDE_PAIRS, out)
        check("include: says where the include is", "(named at tests/words.rs)" in out
              and "(named at tests/words.rs:12)" in out, out)

        # 3b. a module under a cfg the row's features make false is not read;
        # the module of a feature the row builds is
        rc, out = run(tree(work, "cfg", ["cfg-dead"]))
        check("cfg: exit 1", rc == 1, out)
        check("cfg: the built module's include only, for the rows that build with --features",
              unreached(out) == ["test lib (words) reads shaders/words.txt", "test lib reads shaders/words.txt"], out)

        # 3c. a document among the data of a directory a test walks
        rc, out = run(tree(work, "docdata", ["doc-in-data"]))
        check("doc in data: exit 1", rc == 1, out)
        check("doc in data: the directory, for each row of the target",
              unreached(out) == ["test lib (words) reads tests/data/", "test lib (words, and the list) reads tests/data/",
                                 "test lib reads tests/data/"], out)
        check("doc in data: names the document", "the first tests/data/README.md" in out, out)
        star = "not-read: * names tests/data/README.md\tthe test opens the .txt files only\n"
        rc, out = run(tree(work, "docdata-star", ["doc-in-data"], star))
        check("allow: a not-read declaration for every reader hides a file of a directory", rc == 0
              and unreached(out) == [], out)
        named = tree(work, "docdata-named", ["doc-in-data"], star)
        with open(os.path.join(named, "tests/words.rs"), "a", encoding="utf-8") as f:
            f.write('const README: &str = include_str!("data/README.md");\n')
        rc, out = run(named)
        check("allow: ... but not a reader that names the file itself", rc == 1 and
              "test lib (words) reads tests/data/README.md" in unreached(out), out)
        rc, out = run(tree(work, "star-stale", [], star))
        check("allow: a not-read declaration for every reader that hides nothing is stale", rc == 1 and
              "stale: allow line 1: * names no tracked path 'tests/data/README.md'" in out, out)

        # 4. the allowlist
        entry = DOC_PAIR + "\tissue #1\n"
        rc, out = run(tree(work, "allowed", ["doc-unreached"], "# known\n" + entry))
        check("allow: an allowlisted pair passes", rc == 0 and unreached(out) == [] and
              "1 unreached (1 allowlisted)" in out, out)
        rc, out = run(tree(work, "stale", [], entry))
        check("allow: an entry that is reached is stale, exit 1", rc == 1 and
              "stale: allow line 1: %s (the path reaches the row, or the row no longer reads it)" % DOC_PAIR in out,
              out)
        rc, out = run(tree(work, "norow", [], "tools no such row reads docs/table.md\tissue #1\n"))
        check("allow: an entry of a row that is gone is stale", rc == 1 and "(no such row)" in out, out)
        rc, out = run(tree(work, "noreason", ["doc-unreached"], DOC_PAIR + "\n"))
        check("allow: an entry without what resolves it fails", rc == 1 and "allow: line 1: want" in out, out)
        rc, out = run(tree(work, "twice", ["doc-unreached"], entry + entry))
        check("allow: an entry given twice fails", rc == 1 and "allow: line 2: the pair of line 1 again" in out, out)
        rc, out = run(tree(work, "other", ["doc-unreached", "include-unreached"], entry))
        check("allow: the other unreached readers still fail", rc == 1 and unreached(out) == INCLUDE_PAIRS, out)
        decl = "not-read: tools/doc_check_test.sh names docs/table.md\tit greps for the name\n"
        rc, out = run(tree(work, "notread", ["doc-unreached"], decl))
        check("allow: a not-read declaration hides the path", rc == 0 and unreached(out) == [], out)
        rc, out = run(tree(work, "notread-stale", [], decl))
        check("allow: a not-read declaration that hides nothing is stale", rc == 1 and
              "stale: allow line 1: tools/doc_check_test.sh names no tracked path 'docs/table.md'" in out, out)
        rc, out = run(tree(work, "elsewhere", ["doc-unreached"]), "--allow", os.path.join(work, "allowed", ALLOW))
        check("allow: --allow names the file", rc == 0, out)

        # 5. a check.sh that cannot list its rows is not a pass
        broken = tree(work, "broken")
        with open(os.path.join(broken, "tools/check.sh"), "w", encoding="utf-8") as f:
            f.write("#!/bin/bash\necho 'check.sh: cannot run, missing: cargo'\nexit 2\n")
        rc, out = run(broken)
        check("a check.sh that exits 2: exit 2", rc == 2 and "could not list its rows" in out, out)
        norows = tree(work, "norows")
        with open(os.path.join(norows, "tools/check.sh"), "w", encoding="utf-8") as f:
            f.write("#!/bin/bash\nexit 0\n")
        rc, out = run(norows)
        check("a check.sh that plans no row: exit 2", rc == 2 and "planned no row" in out, out)
    finally:
        shutil.rmtree(work, ignore_errors=True)
    print("check_scope_readers_selftest: %d checks, %d failed" % (checks, fails))
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
