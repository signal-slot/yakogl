#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Self-test of tools/check_scope_readers.py, on fixture trees only.

usage: tools/check_scope_readers_selftest.py

Each case under tools/testdata/check_scope_readers/ is a small tree: a stand-in
gate (gate-head.sh.in followed by the case's rows.sh.in, as tools/check.sh),
its scope map (scopes.in, as tools/scopes) and the files under tree/. Every
fixture file ends in `.in`, which is dropped when the tree is made under
TMPDIR, so that no fixture is a document of the docs scope, a self-test the
gate would run or a test target of this repository. For the same reason this
file names no path outside the tools scope: the pairs the checker must name
are in each case's expect.in. The cases:

  c35b3702  the row of c35b3702's gate that read docs/es3-cts-failures.md
            and docs/es3/am62p-gles3-notpass.tsv under the tools scope while
            the scope map gave both the docs scope: the checker fails and
            names both pairs; with the fix's shape (fix-scopes.in, the row
            under the new scope word) it passes; an allowlist covering both
            passes and lists each pair; a line no pair matches is stale; a
            line without a resolver is an error
  forms     the ways a script and a function name a path (relative to the
            script, a brace list, a glob, a data directory), and those that
            name nothing (comments, messages, docstrings, the machinery
            function of five rows, a directory that holds no data)
  cargo     the test targets of a whole-suite row and of a one-target row
            (tools/check_tests_reach.py decides the fixture's reach), a
            message in an assert, and a clippy row that runs no target
  norows    a gate whose plan names no row: exit 2
"""
import os
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
FIXTURES = os.path.join(ROOT, "tools/testdata/check_scope_readers")
CHECKER = os.path.join(HERE, "check_scope_readers.py")
REACH = os.path.join(HERE, "check_tests_reach.py")

checks = 0
fails = 0


def check(name, ok, detail=""):
    global checks, fails
    checks += 1
    if not ok:
        fails += 1
        sys.stdout.write("FAIL %s\n%s" % (name, detail if detail.endswith("\n") or not detail else detail + "\n"))


def lines_of(path):
    """The lines of a fixture file that are not comments."""
    with open(path, encoding="utf-8") as f:
        return [ln.rstrip("\n") for ln in f if ln.strip() and not ln.startswith("#")]


def make(case, work, scopes_first=None, rows_edit=None):
    """The tree of fixture `case` under `work`, as the checker's --root."""
    src = os.path.join(FIXTURES, case)
    root = os.path.join(work, case + ("-" + rows_edit[1].replace(" ", "-") if rows_edit else ""))
    shutil.rmtree(root, ignore_errors=True)
    tree = os.path.join(src, "tree")
    for d, _, names in os.walk(tree):
        for n in names:
            rel = os.path.relpath(os.path.join(d, n), tree)
            assert rel.endswith(".in"), rel
            dst = os.path.join(root, rel[:-3])
            os.makedirs(os.path.dirname(dst), exist_ok=True)
            shutil.copyfile(os.path.join(d, n), dst)
    os.makedirs(os.path.join(root, "tools"), exist_ok=True)
    with open(os.path.join(FIXTURES, "gate-head.sh.in"), encoding="utf-8") as f:
        gate = f.read()
    with open(os.path.join(src, "rows.sh.in"), encoding="utf-8") as f:
        rows = f.read()
    if rows_edit:
        rows = rows.replace(rows_edit[0], rows_edit[1])
    with open(os.path.join(root, "tools", "check.sh"), "w", encoding="utf-8") as f:
        f.write(gate + rows)
    scopes = lines_of(os.path.join(src, "scopes.in"))
    if scopes_first:
        scopes = lines_of(os.path.join(src, scopes_first)) + scopes
    with open(os.path.join(root, "tools", "scopes"), "w", encoding="utf-8") as f:
        f.write("\n".join(scopes) + "\n")
    if os.path.isdir(os.path.join(root, "tests")):
        shutil.copyfile(REACH, os.path.join(root, "tools", "check_tests_reach.py"))
    return root


def run(root, *args):
    p = subprocess.run([sys.executable, "-I", CHECKER, "--root", root] + list(args), capture_output=True,
                       text=True)
    return p.returncode, p.stdout + p.stderr


def unreached(out):
    return sorted(ln for ln in out.splitlines() if ln.startswith("unreached: "))


def main():
    work = os.path.join(os.environ.get("TMPDIR") or os.path.join(ROOT, "build"), "check_scope_readers_selftest")
    os.makedirs(work, exist_ok=True)
    try:
        # c35b3702: the pull request's gate would have failed on its own row
        c35 = make("c35b3702", work)
        want = sorted(lines_of(os.path.join(FIXTURES, "c35b3702", "expect.in")))
        rc, out = run(c35, "--allow", os.path.join(work, "none.allow"))
        check("c35b3702: exit 1", rc == 1, "exit %d\n%s" % (rc, out))
        check("c35b3702: both documents named", unreached(out) == want,
              "got:\n  %s\nwant:\n  %s" % ("\n  ".join(unreached(out)), "\n  ".join(want)))

        fixed = make("c35b3702", work, scopes_first="fix-scopes.in", rows_edit=("scope tools", "scope tools gles3doc"))
        rc, out = run(fixed, "--allow", os.path.join(work, "none.allow"))
        check("c35b3702 with the fix's scope word: exit 0", rc == 0 and not unreached(out), "exit %d\n%s" % (rc, out))

        allow = os.path.join(FIXTURES, "c35b3702", "allow.in")
        rc, out = run(c35, "--allow", allow)
        check("c35b3702 allowlisted: exit 0", rc == 0, "exit %d\n%s" % (rc, out))
        listed = sorted(ln[len("  allowed: "):] for ln in out.splitlines() if ln.startswith("  allowed: "))
        pairs = sorted(ln.split("] ", 1)[1].rsplit(" [path scopes:", 1)[0] for ln in want)
        check("c35b3702 allowlisted: the report lists every allowlisted pair", listed == pairs,
              "listed %s, want %s\n%s" % (listed, pairs, out))
        rc, out = run(c35, "--allow", allow, "--summary")
        check("--summary: per-line counts, no pairs",
              rc == 0 and "allowed:" not in out and out.count("allow 1 pair(s), line ") == 2, out)

        rc, out = run(fixed, "--allow", allow)
        check("a line no pair matches is stale: exit 1", rc == 1 and out.count("stale allow: ") == 2, out)

        rc, out = run(c35, "--allow", os.path.join(FIXTURES, "c35b3702", "allow-noresolver.in"))
        check("a line without a resolver: exit 2", rc == 2 and "<resolver>" in out, "exit %d\n%s" % (rc, out))

        # forms: what a script and a function name, and what names nothing
        forms = make("forms", work)
        want = sorted(lines_of(os.path.join(FIXTURES, "forms", "expect.in")))
        rc, out = run(forms, "--allow", os.path.join(work, "none.allow"))
        check("forms: exit 1", rc == 1, "exit %d\n%s" % (rc, out))
        check("forms: exactly the reads, none of the names", unreached(out) == want,
              "got:\n  %s\nwant:\n  %s" % ("\n  ".join(unreached(out)), "\n  ".join(want)))
        rc, out = run(forms, "--list")
        check("forms: a read the row's scope reaches is listed as reached",
              any(ln.startswith("reached   tools   forms reads tools/data/ok.txt") for ln in out.splitlines()), out)
        rc, out = run(forms, "--row", "tools   own*", "--allow", os.path.join(work, "none.allow"))
        check("--row: only the matching row",
              rc == 1 and [ln.split("] ", 1)[1].split(" [")[0] for ln in unreached(out)] ==
              ["tools   own function reads docs/own.txt"], out)
        rc, out = run(forms, "--allow", os.path.join(FIXTURES, "forms", "allow-star.in"))
        check("`*` on both sides of an allowlist line",
              rc == 0 and "allow %d pair(s), line " % len(want) in out, "exit %d\n%s" % (rc, out))

        # cargo: the targets a test row runs
        cargo = make("cargo", work)
        want = sorted(lines_of(os.path.join(FIXTURES, "cargo", "expect.in")))
        rc, out = run(cargo, "--allow", os.path.join(work, "none.allow"))
        check("cargo: the test rows' reads, not the clippy row's nor a message's",
              rc == 1 and unreached(out) == want,
              "exit %d, got:\n  %s\nwant:\n  %s" % (rc, "\n  ".join(unreached(out)), "\n  ".join(want)))
        rc, out = run(cargo, "--list")
        check("cargo: a fixture of the target, reached through the tests scope",
              any(ln.startswith("reached   test    host-test,gpu-powervr reads tests/data/t_one.txt (test t_one)")
                  for ln in out.splitlines()), out)

        # norows: nothing to check is not a pass
        rc, out = run(make("norows", work))
        check("a plan with no row: exit 2", rc == 2 and "named no row" in out, "exit %d\n%s" % (rc, out))

        # the convention that keeps this test's own row clean
        bad = [os.path.relpath(os.path.join(d, n), FIXTURES) for d, _, ns in os.walk(FIXTURES) for n in ns
               if not n.endswith(".in")]
        check("every fixture file ends in .in", not bad, "not .in: %s" % bad)
    finally:
        shutil.rmtree(work, ignore_errors=True)
    print("check_scope_readers_selftest: %d checks, %d failed" % (checks, fails))
    return 1 if fails else 0


if __name__ == "__main__":
    if len(sys.argv) != 1:
        sys.exit(__doc__)
    sys.exit(main())
