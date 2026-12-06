#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Which rows of the gate a change of one path reaches, from the plan.

usage: tools/check_row_reach.py --own-files   < <plan>
       tools/check_row_reach.py --rows <path> < <plan>

<plan> is `YAKOGL_CHECK_PLAN=reach tools/check.sh`: every row, each with the
scopes and test targets that reach it. The answer for a path is the one
`tools/check.sh --changed` gives (wanted(): the path's scopes from
`--scope-of`, and for the `tests` scope the targets of
tools/check_tests_reach.py), so tools/check_scope_selftest.sh checks a
property of every row instead of a list of paths and rows kept by hand
(issue #25328), and compares this answer with check.sh's own plan for a few
paths, so the two cannot drift apart.

--own-files: every row is reached by a change of each tracked file it names
(a test target it runs, a path in its label). Prints `checked <n>` and one
line per row and file that is not; exits 1 when one is not.

--rows <path>: the labels of the rows a change of <path> plans, sorted.
"""
import importlib.util
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROW = re.compile(r"^plan  (.*)\treach (.*); tests(.*)$")
BRACE = re.compile(r"tests/([a-z0-9_]*)\{([a-z0-9_,]+)\}([a-z0-9_]*)\.rs")
PATH = re.compile(r"(?<![\w./-])((?:[\w.-]+/)+[\w.-]+)")
ROOT_TEST = re.compile(r"tests/([a-z0-9_]+)\.rs")


def load_tests_reach():
    spec = importlib.util.spec_from_file_location("check_tests_reach", os.path.join(HERE, "check_tests_reach.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def read_plan(stream):
    rows = []
    for line in stream:
        m = ROW.match(line.rstrip("\n"))
        if m:
            rows.append((m.group(1), m.group(2).split(), m.group(3).split()))
    return rows


def scopes_of(paths):
    out = subprocess.run([os.path.join(HERE, "check.sh"), "--scope-of"] + sorted(paths),
                         capture_output=True, text=True, check=True).stdout
    return {line.split()[0]: line.split()[1:] for line in out.splitlines() if line.strip()}


class Reach:
    def __init__(self, paths):
        self.scopes = scopes_of(paths)
        self.targets = {}
        self.tests_reach = None

    def test_targets(self, path):
        """check.sh's TEST_TARGETS for a change of <path> alone."""
        if path not in self.targets:
            if self.tests_reach is None:
                self.tests_reach = load_tests_reach()
            self.targets[path] = self.tests_reach.main([path]).split()
        return self.targets[path]

    def reached(self, path, row_scopes, row_tests):
        """wanted() of tools/check.sh for a change of <path> alone."""
        scopes = self.scopes[path]
        if "all" in scopes:
            return True
        if "tests" in scopes and row_tests:
            # a changed root tests/<t>.rs reaches <t> (or, WIDEN, every row)
            root = ROOT_TEST.fullmatch(path)
            if root and root.group(1) in row_tests:
                return True
            t = self.test_targets(path)
            if t == ["WIDEN"] or t in ([], ["ALL"]) or set(row_tests) & set(t):
                return True
        if "tests" in scopes and self.test_targets(path) == ["WIDEN"]:
            return True
        return any(s in ("all", "licence") or s in scopes for s in row_scopes)


def named(label, tests, tracked):
    """The tracked files a row names: its test targets and the paths in its label."""
    files = {"tests/%s.rs" % t for t in tests}
    for m in BRACE.finditer(label):
        files |= {"tests/%s%s%s.rs" % (m.group(1), x, m.group(3)) for x in m.group(2).split(",")}
    files |= set(PATH.findall(label))
    return files & tracked


def main(argv):
    if argv[:1] == ["--own-files"] and len(argv) == 1:
        rows = read_plan(sys.stdin)
        if not rows:
            sys.exit("check_row_reach.py: no `plan  <row>\\treach ...` line on stdin")
        out = subprocess.run(["git", "ls-files"], capture_output=True, text=True, check=True).stdout
        tracked = set(out.splitlines())
        pairs = [(label, s, t, f) for label, s, t in rows for f in sorted(named(label, t, tracked))]
        reach = Reach({f for *_, f in pairs})
        bad = [(label, f) for label, s, t, f in pairs if not reach.reached(f, s, t)]
        print("checked %d" % len(pairs))
        for label, f in bad:
            print("%s: a change of it does not plan '%s' (path scopes '%s')" % (f, label, " ".join(reach.scopes[f])))
        return 1 if bad else 0
    if argv[:1] == ["--rows"] and len(argv) == 2:
        rows = read_plan(sys.stdin)
        reach = Reach({argv[1]})
        print("\n".join(sorted(label for label, s, t in rows if reach.reached(argv[1], s, t))))
        return 0
    sys.exit(__doc__)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
