#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Tests of sweep_passsets.py on synthetic records and git repositories.

    python3 -I tools/mali/test_sweep_passsets.py

Each test runs the tool as a command, as the gate does.
"""
import os
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
TOOL = os.path.join(HERE, "sweep_passsets.py")


def tool(*args, cwd=None):
    r = subprocess.run([sys.executable, "-I", TOOL, *args], capture_output=True, text=True,
                       cwd=cwd)
    return r.returncode, r.stdout + r.stderr


def sweep_log(verdicts, summary=True, run=256):
    """verdicts: {case: 'PASS'|'REFUSED'|...}; run: the cases the run covered."""
    lines = ["run-local.sh: start x", "panthor-gltest: %d case(s), one process each" % run]
    for n, v in sorted(verdicts.items()):
        lines.append("panthor-gltest: verdict case %d name%d: %s rc 0" % (n, n, v))
    if summary:
        counts = {}
        for v in verdicts.values():
            counts[v] = counts.get(v, 0) + 1
        lines.append("panthor-gltest: %d case(s) run: " % run +
                     ", ".join("%s %d" % (k, counts[k]) for k in sorted(counts)))
    return "\n".join(lines) + "\n"


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        f.write(text)


def verdicts(passing, total=6):
    return {n: ("PASS" if n in passing else "REFUSED") for n in range(total)}


class SetsMode(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = self.tmp.name

    def tearDown(self):
        self.tmp.cleanup()

    def record(self, name, runs, sub="ours"):
        for i, passing in enumerate(runs):
            write(os.path.join(self.root, name, sub, "0%d-panthor-gltest--sweep-%d.log" % (i, i)),
                  sweep_log(verdicts(passing)))

    def test_growing_sets_pass(self):
        self.record("2026-10-19-a", [{1}, {1}])
        self.record("2026-10-20-b", [{1, 2}, {1, 2}])
        rc, out = tool(self.root)
        self.assertEqual(rc, 0, out)
        self.assertIn("2026-10-19-a", out)
        self.assertIn("1 PASS", out)
        self.assertIn("2 PASS", out)

    def test_shrink_names_the_cases(self):
        self.record("2026-10-19-a", [{1, 3, 4}, {1, 3, 4}])
        self.record("2026-10-20-b", [{1, 2}, {1, 2}])
        rc, out = tool(self.root)
        self.assertEqual(rc, 1, out)
        self.assertIn("SHRINK 2026-10-19-a", out)
        self.assertIn("lacks: 3 4", out)

    def test_record_set_is_both_runs(self):
        # case 3 passes in one run only: not in the record's set, so no shrink.
        self.record("2026-10-19-a", [{1, 3}, {1}])
        self.record("2026-10-20-b", [{1}, {1}])
        rc, out = tool(self.root)
        self.assertEqual(rc, 0, out)

    def test_baselines_partial_and_single_case_logs_are_skipped(self):
        self.record("2026-10-19-a", [{1}, {1}])
        self.record("2026-10-20-b", [{1, 2}, {1, 2}])
        # the tree before the change: has case 5, must not count
        self.record("2026-10-19-a", [{1, 5}], sub="base")
        write(os.path.join(self.root, "2026-10-19-a", "ours", "09-killed-sweep.log"),
              sweep_log(verdicts({1, 5}), summary=False))
        write(os.path.join(self.root, "2026-10-19-a", "ours", "10-one.log"),
              "panthor-gltest: verdict case 5 x: PASS \npanthor-gltest: 1 case(s) run: PASS 1\n")
        rc, out = tool(self.root)
        self.assertEqual(rc, 0, out)
        self.assertIn("(2 sweep log(s))", out)

    def test_multi_case_set_runs_are_not_sweeps(self):
        # a 4-case --set run without the record's PASS case 1 must not empty its set
        self.record("2026-10-19-a", [{1, 2}, {1, 2}])
        self.record("2026-10-20-b", [{1, 2, 3}, {1, 2, 3}])
        part = {n: "REFUSED" for n in range(4)}
        write(os.path.join(self.root, "2026-10-19-a", "03-set.log"), sweep_log(part, run=4))
        rc, out = tool(self.root)
        self.assertEqual(rc, 0, out)
        self.assertRegex(out, r"2026-10-19-a\s+2 PASS \(2 sweep log\(s\)\)")

    def test_summary_mismatch_is_an_error(self):
        self.record("2026-10-19-a", [{1}, {1}])
        p = os.path.join(self.root, "2026-10-19-a", "ours", "00-panthor-gltest--sweep-0.log")
        with open(p) as f:
            text = f.read().replace("PASS 1", "PASS 2")
        write(p, text)
        rc, out = tool(self.root)
        self.assertEqual(rc, 2, out)
        self.assertIn("ERROR", out)

    def test_directory_without_sweep_is_ignored(self):
        self.record("2026-10-19-a", [{1}, {1}])
        write(os.path.join(self.root, "2026-10-18-notes", "README.md"), "nothing\n")
        rc, out = tool(self.root)
        self.assertEqual(rc, 0, out)
        self.assertNotIn("notes", out)


class LogLayout(unittest.TestCase):
    """Records laid out like tools/cts/log/<date>-<item>/."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = self.tmp.name

    def tearDown(self):
        self.tmp.cleanup()

    def record(self, name, runs, total=6):
        for i, v in enumerate(runs):
            write(os.path.join(self.root, name, "sweep-%d.verdicts.txt" % (i + 1)),
                  sweep_log(v if isinstance(v, dict) else verdicts(v, total)))
        write(os.path.join(self.root, name, "README.md"), "notes\n")
        write(os.path.join(self.root, name, "predictions.txt"), "case 1: PASS\n")
        # a case run that is not a sweep
        write(os.path.join(self.root, name, "case-5.log"),
              "panthor-gltest: verdict case 5 x: FAIL rc -1\npanthor-gltest: 1 case(s) run: FAIL 1\n")

    def test_verdicts_txt_records(self):
        self.record("2026-10-27-a", [{1}, {1}])
        self.record("2026-10-28-b", [{1, 2}, {1, 2}])
        rc, out = tool(self.root)
        self.assertEqual(rc, 0, out)
        self.assertIn("(2 sweep log(s))", out)

    def test_require_pass(self):
        self.record("2026-10-27-a", [{1}, {1}])
        self.record("2026-10-28-b", [{1, 2, 3}, {1, 2, 3}])
        rc, out = tool("--require", "1,2,3", self.root)
        self.assertEqual(rc, 0, out)

    def test_require_missing_case_names_log_and_line(self):
        self.record("2026-10-27-a", [{1}, {1}])
        self.record("2026-10-28-b", [{1, 2, 3}, {1, 2}])
        rc, out = tool("--require", "2,3", self.root)
        self.assertEqual(rc, 1, out)
        self.assertIn("REQUIRED case 3: not PASS in", out)
        self.assertIn("sweep-2.verdicts.txt: panthor-gltest: verdict case 3 name3: REFUSED rc 0", out)
        self.assertNotIn("REQUIRED case 2", out)

    def test_require_absent_case(self):
        self.record("2026-10-28-b", [{1}, {1}])
        rc, out = tool("--require", "99", self.root)
        self.assertEqual(rc, 1, out)
        self.assertIn("REQUIRED case 99: no verdict line in", out)

    def test_delta_exact_strings(self):
        self.record("2026-10-27-a", [{1}, {1}])
        self.record("2026-10-28-b", [{1, 2}, {1, 2}])
        rc, out = tool("--delta", self.root)
        self.assertEqual(rc, 0, out)
        self.assertIn("case 2: panthor-gltest: verdict case 2 name2: REFUSED rc 0 -> "
                      "panthor-gltest: verdict case 2 name2: PASS rc 0", out)
        self.assertNotIn("case 1:", out)
        self.assertIn("1 case(s) differ", out)

    def test_delta_with_one_record(self):
        self.record("2026-10-27-a", [{1}, {1}])
        rc, out = tool("--delta", self.root)
        self.assertEqual(rc, 0, out)
        self.assertIn("--delta needs two records", out)


class NextT6Record(unittest.TestCase):
    """The shape the next board record has: <date>-t6-<name>/ with sweep-1 and
    sweep-2 verdicts files, next to a README, and earlier t6 records."""

    setUp = LogLayout.setUp
    tearDown = LogLayout.tearDown
    record = LogLayout.record

    def test_identical_sweeps_strict_superset_exit_0(self):
        self.record("2026-11-07-t6-step4a", [{1, 2}, {1, 2}])
        self.record("2026-11-12-t6-next", [{1, 2, 3, 4}, {1, 2, 3, 4}])
        rc, out = tool("--delta", self.root)
        self.assertEqual(rc, 0, out)
        self.assertNotIn("SHRINK", out)
        self.assertIn("delta 2026-11-07-t6-step4a -> 2026-11-12-t6-next: 2 case(s) differ", out)
        self.assertIn("case 3: panthor-gltest: verdict case 3 name3: REFUSED rc 0 -> "
                      "panthor-gltest: verdict case 3 name3: PASS rc 0", out)
        self.assertIn("case 4:", out)

    def test_differing_sweeps_pass_set_is_the_intersection(self):
        # case 3 passes in sweep-1 only: not in the record's set, and a later
        # record without it does not shrink.
        self.record("2026-11-07-t6-step4a", [{1, 2, 3}, {1, 2}])
        self.record("2026-11-12-t6-next", [{1, 2}, {1, 2}])
        rc, out = tool(self.root)
        self.assertEqual(rc, 0, out)
        self.assertRegex(out, r"2026-11-07-t6-step4a\s+2 PASS")

    def test_differing_sweeps_delta_joins_lines(self):
        self.record("2026-11-07-t6-step4a", [{1}, {1}])
        self.record("2026-11-12-t6-next", [{1, 2}, {1}])
        rc, out = tool("--delta", self.root)
        self.assertEqual(rc, 0, out)
        self.assertIn("case 2: panthor-gltest: verdict case 2 name2: REFUSED rc 0 -> "
                      "panthor-gltest: verdict case 2 name2: PASS rc 0 || "
                      "panthor-gltest: verdict case 2 name2: REFUSED rc 0", out)

    def test_differing_sweeps_require_names_the_failing_log(self):
        self.record("2026-11-12-t6-next", [{1, 2}, {1}])
        rc, out = tool("--require", "2", self.root)
        self.assertEqual(rc, 1, out)
        self.assertIn("REQUIRED case 2: not PASS in", out)
        self.assertIn("sweep-2.verdicts.txt", out)
        self.assertNotIn("sweep-1.verdicts.txt: panthor", out)

    def test_pass_dropping_to_refused_or_fail_exits_1_and_names_it(self):
        self.record("2026-11-07-t6-step4a", [{1, 2, 3}, {1, 2, 3}])
        fail = {n: ("PASS" if n in (1, 3) else "FAIL" if n == 2 else "REFUSED")
                for n in range(6)}
        self.record("2026-11-12-t6-next", [fail, fail])
        rc, out = tool("--delta", self.root)
        self.assertEqual(rc, 1, out)
        self.assertIn("SHRINK 2026-11-07-t6-step4a has 1 PASS case(s) the newest "
                      "(2026-11-12-t6-next) lacks: 2", out)
        self.assertIn("case 2: panthor-gltest: verdict case 2 name2: PASS rc 0 -> "
                      "panthor-gltest: verdict case 2 name2: FAIL rc 0", out)

        self.record("2026-11-13-t6-later", [{1, 3}, {1, 3}])
        rc, out = tool(self.root)
        self.assertEqual(rc, 1, out)
        self.assertIn("SHRINK 2026-11-07-t6-step4a has 1 PASS case(s) the newest "
                      "(2026-11-13-t6-later) lacks: 2", out)

    def test_every_earlier_record_is_checked(self):
        self.record("2026-11-07-t6-a", [{1, 2}, {1, 2}])
        self.record("2026-11-09-t6-b", [{1, 2, 3}, {1, 2, 3}])
        self.record("2026-11-12-t6-c", [{1, 3}, {1, 3}])
        rc, out = tool(self.root)
        self.assertEqual(rc, 1, out)
        self.assertIn("SHRINK 2026-11-07-t6-a has 1 PASS case(s) the newest (2026-11-12-t6-c) lacks: 2", out)
        self.assertIn("SHRINK 2026-11-09-t6-b has 1 PASS case(s) the newest (2026-11-12-t6-c) lacks: 2", out)
        self.assertIn("2 of 2 earlier record(s)", out)

    def test_order_is_by_date_directory(self):
        # 2026-11-12 is created first but sorts after 2026-11-07.
        self.record("2026-11-12-t6-next", [{1, 2, 3}, {1, 2, 3}])
        self.record("2026-11-07-t6-step4a", [{1, 2}, {1, 2}])
        rc, out = tool("--delta", self.root)
        self.assertEqual(rc, 0, out)
        self.assertIn("delta 2026-11-07-t6-step4a -> 2026-11-12-t6-next:", out)
        # swapped contents: the 11-12 record is the newest, so it must not shrink
        self.record("2026-11-12-t6-next", [{1}, {1}])
        rc, out = tool(self.root)
        self.assertEqual(rc, 1, out)
        self.assertIn("SHRINK 2026-11-07-t6-step4a", out)
        self.assertNotIn("SHRINK 2026-11-12", out)

    def test_other_directories_and_readmes_are_ignored(self):
        self.record("2026-11-07-t6-step4a", [{1}, {1}])
        self.record("2026-11-12-t6-next", [{1, 2}, {1, 2}])
        write(os.path.join(self.root, "README.md"), "index\n")
        write(os.path.join(self.root, "2026-11-30-notes", "README.md"), "no sweep\n")
        write(os.path.join(self.root, "2026-11-30-notes", "predictions.txt"),
              "panthor-gltest: verdict case 1 x: PASS\n")
        write(os.path.join(self.root, "2026-11-pi4-gltest", "run.txt"), "pi4\n")
        # a record whose only log is a one-case run is not a sweep
        write(os.path.join(self.root, "2026-11-30-pi4-x", "gl_test.log"),
              sweep_log({0: "PASS"}, run=1))
        rc, out = tool("--delta", self.root)
        self.assertEqual(rc, 0, out)
        for name in ("notes", "pi4"):
            self.assertNotIn(name, out)
        self.assertIn("delta 2026-11-07-t6-step4a -> 2026-11-12-t6-next:", out)

    def commit_record(self, name, runs, date):
        """A record committed in a git repository at self.root on `date`."""
        if not os.path.isdir(os.path.join(self.root, ".git")):
            for args in (["init", "-q"], ["config", "user.email", "t@example.org"],
                         ["config", "user.name", "t"]):
                subprocess.run(["git", *args], cwd=self.root, check=True, capture_output=True)
        self.record(name, runs)
        env = dict(os.environ, GIT_AUTHOR_DATE=date, GIT_COMMITTER_DATE=date)
        subprocess.run(["git", "add", "-A"], cwd=self.root, check=True, capture_output=True)
        subprocess.run(["git", "commit", "-q", "-m", name], cwd=self.root, check=True,
                       capture_output=True, env=env)

    def test_month_only_record_is_dated_by_its_commit(self):
        # as text 2026-11-t6 sorts after 2026-11-26; its commit dates it 11-12
        self.commit_record("2026-11-t6-sweep-a", [{1, 2}, {1, 2}], "2026-11-12T04:00:00Z")
        self.commit_record("2026-11-26-t6-sweep-b", [{1, 2, 3}, {1, 2, 3}], "2026-11-26T00:05:00Z")
        rc, out = tool("--delta", self.root)
        self.assertEqual(rc, 0, out)
        self.assertIn("delta 2026-11-t6-sweep-a -> 2026-11-26-t6-sweep-b:", out)
        # a month-only record committed after the dated one is the newest
        self.commit_record("2026-11-t6-sweep-c", [{1}, {1}], "2026-11-28T00:00:00Z")
        rc, out = tool(self.root)
        self.assertEqual(rc, 1, out)
        self.assertIn("SHRINK 2026-11-26-t6-sweep-b has 2 PASS case(s) the newest "
                      "(2026-11-t6-sweep-c) lacks: 2 3", out)

    def test_month_only_record_outside_git_sorts_first_in_its_month(self):
        self.record("2026-11-26-t6-sweep-b", [{1, 2, 3}, {1, 2, 3}])
        self.record("2026-11-t6-sweep-a", [{1, 2}, {1, 2}])
        self.record("2026-10-30-t6-sweep-z", [{1}, {1}])
        rc, out = tool("--delta", self.root)
        self.assertEqual(rc, 0, out)
        self.assertIn("delta 2026-11-t6-sweep-a -> 2026-11-26-t6-sweep-b:", out)
        self.assertLess(out.index("2026-10-30-t6-sweep-z"), out.index("2026-11-t6-sweep-a"))

    def test_fixed_case_counts_only_for_its_newest_record(self):
        fixed = os.path.join(self.root, "fixed.txt")
        # the test path is from the repository's top; this tool exists there
        write(fixed, "# comment\n2026-11-26-t6-b 2 tools/mali/sweep_passsets.py fixed later\n")
        self.record("2026-11-12-t6-a", [{1, 2}, {1, 2}])
        self.record("2026-11-26-t6-b", [{1, 3}, {1, 3}])
        rc, out = tool("--fixed", fixed, self.root)
        self.assertEqual(rc, 0, out)
        self.assertIn("FIXED 2026-11-26-t6-b case 2: tools/mali/sweep_passsets.py: fixed later", out)
        self.assertNotIn("SHRINK", out)
        # a newer record must pass the case itself
        self.record("2026-11-30-t6-c", [{1, 3}, {1, 3}])
        rc, out = tool("--fixed", fixed, self.root)
        self.assertEqual(rc, 1, out)
        self.assertIn("SHRINK 2026-11-12-t6-a has 1 PASS case(s) the newest (2026-11-30-t6-c) lacks: 2", out)
        self.assertNotIn("FIXED", out)
        # a line naming no existing test is an error
        write(fixed, "2026-11-30-t6-c 2 tests/no_such_test.rs gone\n")
        rc, out = tool("--fixed", fixed, self.root)
        self.assertEqual(rc, 2, out)
        self.assertIn("no such test tests/no_such_test.rs", out)


class CorpusMode(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.repo = self.tmp.name
        self.git("init", "-q")
        self.git("config", "user.email", "t@example.org")
        self.git("config", "user.name", "t")
        self.rev = {}

    def tearDown(self):
        self.tmp.cleanup()

    def git(self, *args):
        subprocess.run(["git", *args], cwd=self.repo, check=True, capture_output=True)

    def commit(self, tag, lines):
        write(os.path.join(self.repo, "tools/mali/corpus-verdicts.txt"),
              "# header\n" + "".join(l + "\n" for l in lines))
        self.git("add", "-A")
        self.git("commit", "-q", "-m", tag)
        self.git("tag", tag)

    def run_corpus(self, old, new):
        # the tool is copied next to the repository's tools/mali so git sees the repo
        dst = os.path.join(self.repo, "tools/mali/sweep_passsets.py")
        with open(TOOL) as f:
            write(dst, f.read())
        r = subprocess.run([sys.executable, "-I", dst, "corpus", old, new],
                           capture_output=True, text=True, cwd=self.repo)
        return r.returncode, r.stdout + r.stderr

    def test_forward_only(self):
        self.commit("a", ["x.frag: ok", "y.frag: Valhall: refused"])
        self.commit("b", ["x.frag: ok", "y.frag: ok", "z.frag: ok"])
        rc, out = self.run_corpus("a", "b")
        self.assertEqual(rc, 0, out)
        self.assertIn("all 1 ok line(s)", out)

    def test_ok_became_refusal(self):
        self.commit("a", ["x.frag: ok", "y.frag: ok"])
        self.commit("b", ["x.frag: Valhall: refused", "y.frag: ok"])
        rc, out = self.run_corpus("a", "b")
        self.assertEqual(rc, 1, out)
        self.assertIn("LOST x.frag: ok -> Valhall: refused", out)

    def test_ok_disappeared(self):
        self.commit("a", ["x.frag: ok", "y.frag: ok"])
        self.commit("b", ["y.frag: ok"])
        rc, out = self.run_corpus("a", "b")
        self.assertEqual(rc, 1, out)
        self.assertIn("LOST x.frag: ok -> (gone)", out)

    def test_unknown_revision(self):
        self.commit("a", ["x.frag: ok"])
        rc, out = self.run_corpus("a", "nope")
        self.assertNotEqual(rc, 0, out)


if __name__ == "__main__":
    unittest.main()
