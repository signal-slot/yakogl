#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Self-test of tools/check_scope_readers.py on tools/testdata/check_scope_readers/.

usage: python3 -I tools/check_scope_readers_selftest.py

Each case is a copy of the miniature repository `repo/` in a scratch
directory (TMPDIR), with one of the other fixture directories laid over it
and, for the declaration cases, a not-read file written here. The live tree
and the real tools/check.sh are not read: what the checker says about a
change of them is its own row's business, not this self-test's.
"""
import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
CHECKER = os.path.join(HERE, "check_scope_readers.py")
FIXTURES = os.path.join(HERE, "testdata", "check_scope_readers")
NOT_READ = "tools/check_scope_readers.not-read"
BASE_ENV = "YAKOGL_CHECK_CHANGED_BASE"

DOC = "docs/table.md"
DOC_PAIR = "tools doc_check self-test reads docs/table.md"
LIST_PAIRS = ["test lib (words) reads shaders/list.txt", "test lib reads shaders/list.txt"]
INCLUDE_PAIRS = sorted(LIST_PAIRS + ["test lib (words) reads shaders/words.txt", "test lib reads shaders/words.txt"])
DIR_PAIRS = ["test lib (words) reads shaders/sets/", "test lib reads shaders/sets/"]

checks = fails = 0


def check(label, ok, detail=""):
    global checks, fails
    checks += 1
    if not ok:
        fails += 1
        print("FAIL %s%s" % (label, ("\n" + detail.rstrip()) if detail else ""))


def tree(work, name, overlays=(), not_read=None):
    """A copy of repo/ with <overlays> laid over it and <not_read> as its declarations."""
    root = os.path.join(work, name)
    shutil.copytree(os.path.join(FIXTURES, "repo"), root)
    for o in overlays:
        shutil.copytree(os.path.join(FIXTURES, o), root, dirs_exist_ok=True)
    if not_read is not None:
        with open(os.path.join(root, NOT_READ), "w", encoding="utf-8") as f:
            f.write(not_read)
    return root


def run(root, *args, base=None):
    """The checker on <root>; <base> is what check.sh would export. The gate's
    own value, when this self-test is a row of a --changed run, is not handed on."""
    env = dict(os.environ)
    env.pop(BASE_ENV, None)
    if base is not None:
        env[BASE_ENV] = base
    proc = subprocess.run([sys.executable, "-I", CHECKER, "--root", root] + list(args), capture_output=True,
                          text=True, stdin=subprocess.DEVNULL, env=env)
    return proc.returncode, proc.stdout + proc.stderr


def git(root, *args):
    env = dict(os.environ, GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_SYSTEM=os.devnull, GIT_AUTHOR_NAME="t",
               GIT_AUTHOR_EMAIL="t@example.invalid", GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@example.invalid")
    subprocess.run(["git", "-C", root, "-c", "commit.gpgsign=false"] + list(args), check=True, capture_output=True,
                   env=env, stdin=subprocess.DEVNULL)


def append(root, rel, text):
    with open(os.path.join(root, rel), "a", encoding="utf-8") as f:
        f.write(text)


def unreached(out):
    return sorted(ln[len("unreached: "):] for ln in out.split("\n") if ln.startswith("unreached: "))


def main():
    work = tempfile.mkdtemp(prefix="check-scope-readers-selftest.")
    try:
        # 1. every reader is reached: whatever changes, nothing is unreached
        rc, out = run(tree(work, "pass"))
        check("pass: no change, exit 0 and it says so", rc == 0 and "no change to judge" in out, out)
        rc, out = run(os.path.join(work, "pass"), "--all")
        check("pass: --all, exit 0 and nothing unreached", rc == 0 and unreached(out) == [], out)
        rc, out = run(os.path.join(work, "pass"), "--paths", DOC, "shaders/list.txt", "tests/words.rs")
        check("pass: a change of the document, a shader and a test, exit 0", rc == 0 and unreached(out) == [], out)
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

        # 2. c35b3702 in small: a self-test reads the live document, its row is
        # in the tools scope only, and a pull request changes the document
        doc = tree(work, "doc", ["doc-unreached"])
        rc, out = run(doc, "--paths", DOC)
        check("doc: a change of the document fails", rc == 1, out)
        check("doc: it names the row and the document, and only that pair", unreached(out) == [DOC_PAIR], out)
        check("doc: it says where the path is named and the two scopes", "(named at tools/doc_check_test.sh:12; "
              "the row's scopes: tools; the path's: docs)" in out, out)
        rc, out = run(doc, "--paths", "tools/doc_check.sh", "shaders/list.txt")
        check("doc: a change that does not touch the document passes", rc == 0 and unreached(out) == [], out)
        rc, out = run(doc)
        check("doc: no change, nothing to judge", rc == 0 and "no change to judge" in out, out)
        rc, out = run(doc, "--all")
        check("doc: --all names the pair", rc == 1 and unreached(out) == [DOC_PAIR], out)
        # the same from a commit, as the row gets it from check.sh --changed
        git(doc, "init", "-q")
        git(doc, "add", "-A")
        git(doc, "commit", "-q", "-m", "base")
        append(doc, "shaders/list.txt", "more\n")
        git(doc, "commit", "-q", "-a", "-m", "a shader")
        rc, out = run(doc, base="HEAD~1")
        check("doc: the row's run for a change of a shader passes", rc == 0 and "1 path(s) of the change from HEAD~1"
              in out, out)
        append(doc, DOC, "\n## The table\n")
        git(doc, "commit", "-q", "-a", "-m", "the document gains its table")
        rc, out = run(doc, base="HEAD~1")
        check("doc: the row's run for the pull request that changes the document fails (%s)" % BASE_ENV,
              rc == 1 and unreached(out) == [DOC_PAIR], out)
        rc, out = run(doc, "--changed", "HEAD~1")
        check("doc: --changed <base> is the same", rc == 1 and unreached(out) == [DOC_PAIR], out)
        rc, out = run(doc, "--changed", "HEAD")
        check("doc: nothing changed since HEAD, exit 0", rc == 0 and unreached(out) == [], out)
        append(doc, DOC, "one more line\n")
        rc, out = run(doc, "--changed", "HEAD")
        check("doc: a change of the work tree that is not committed counts", rc == 1 and
              unreached(out) == [DOC_PAIR], out)
        rc, out = run(doc, "--paths", "shaders/list.txt", base="HEAD~1")
        check("doc: a mode on the command line wins over %s" % BASE_ENV, rc == 0 and unreached(out) == [], out)
        git(doc, "rm", "-q", "-f", DOC)
        rc, out = run(doc, "--changed", "HEAD")
        check("doc: a removed path is not judged", rc == 0 and "1 path(s) of the change from HEAD, 0 in the tree"
              in out, out)
        rc, out = run(doc, "--changed", "no-such-commit")
        check("doc: a base that is not a commit, exit 2", rc == 2 and "is not a commit" in out, out)

        # 3. a test target's include_str! file and the file it opens are not reached
        inc = tree(work, "include", ["include-unreached"])
        rc, out = run(inc, "--paths", "shaders/words.txt", "shaders/list.txt")
        check("include: exit 1", rc == 1, out)
        check("include: the two files, for the target's row and the whole-suite row; not for the row in "
              "their scope", unreached(out) == INCLUDE_PAIRS, out)
        check("include: says where the include is", "(named at tests/words.rs; " in out
              and "(named at tests/words.rs:12; " in out, out)
        rc, out = run(inc, "--paths", "shaders/list.txt")
        check("include: only the readers of the path that changed", rc == 1 and unreached(out) == LIST_PAIRS, out)
        rc, out = run(inc, "--paths", "tests/words.rs")
        check("include: a change of the reader alone is not a change of what it reads", rc == 0, out)

        # 4. a directory a test lists: a changed or new file under it
        sets = tree(work, "dir", ["dir-unreached"])
        rc, out = run(sets, "--paths", "shaders/sets/b.txt")
        check("dir: a change of a file under a directory a row reads fails", rc == 1 and
              unreached(out) == DIR_PAIRS, out)
        check("dir: it names the file", "1 of the 1 touched file(s) under it, the first shaders/sets/b.txt" in out, out)
        rc, out = run(sets, "--paths", "shaders/list.txt")
        check("dir: a change beside the directory passes", rc == 0, out)

        # 5. the not-read declarations, and no list of readers
        decl = "not-read: tools/doc_check_test.sh names docs/table.md\tit greps for the name\n"
        rc, out = run(tree(work, "notread", ["doc-unreached"], "# why\n" + decl), "--paths", DOC)
        check("not-read: a declaration hides the path", rc == 0 and unreached(out) == [], out)
        rc, out = run(tree(work, "notread-stale", [], decl))
        check("not-read: a declaration that hides nothing is stale, with no change too", rc == 1 and
              "stale: not-read line 1: tools/doc_check_test.sh names no tracked path 'docs/table.md'" in out, out)
        rc, out = run(tree(work, "noreason", ["doc-unreached"], decl.split("\t")[0] + "\n"))
        check("not-read: a declaration without a reason fails", rc == 1 and "not-read: line 1: want" in out, out)
        rc, out = run(tree(work, "twice", ["doc-unreached"], decl + decl))
        check("not-read: a declaration given twice fails", rc == 1 and
              "not-read: line 2: the declaration of line 1 again" in out, out)
        rc, out = run(tree(work, "listed", ["doc-unreached"], DOC_PAIR + "\tissue #1\n"), "--paths", DOC)
        check("not-read: a reader cannot be listed as known: the line is refused and the pair still fails",
              rc == 1 and "not-read: line 1: want" in out and unreached(out) == [DOC_PAIR], out)
        rc, out = run(tree(work, "elsewhere", ["doc-unreached"]), "--not-read", os.path.join(work, "notread", NOT_READ),
                      "--paths", DOC)
        check("not-read: --not-read names the file", rc == 0, out)

        # 6. a check.sh that cannot list its rows is not a pass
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
        rc, out = run(os.path.join(work, "pass"), "--all", "--paths", DOC)
        check("two modes: usage, exit 2", rc == 2 and "usage:" in out, out)
    finally:
        shutil.rmtree(work, ignore_errors=True)
    print("check_scope_readers_selftest: %d checks, %d failed" % (checks, fails))
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
