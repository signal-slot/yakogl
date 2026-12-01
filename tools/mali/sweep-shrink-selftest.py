#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Tests of sweep_passsets.py's record order and its host-fixed table
(docs/notes/mali-sweep-shrink.md), on synthetic records and on tools/cts/log:
the board records are read here and not by a cargo test, so tools/cts/log
stays outside the test rows' tree key. 13 tests.

    python3 -I tools/mali/sweep-shrink-selftest.py

A self-test by its name: tools/check.sh gives it a row of its own
(tools/check_selftests.py).
"""
import os
import re
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.normpath(os.path.join(HERE, "..", ".."))
TOOL = os.path.join(HERE, "sweep_passsets.py")
# an existing file, as the test a host-fixed line names (relative to the tree)
A_TEST = "tools/mali/sweep_passsets.py"


def tool(*args):
    r = subprocess.run([sys.executable, "-I", TOOL, *args], capture_output=True, text=True)
    return r.returncode, r.stdout + r.stderr


def sweep_log(passing, total=6):
    lines = []
    for n in range(total):
        lines.append("panthor-gltest: verdict case %d name%d: %s rc 0"
                     % (n, n, "PASS" if n in passing else "REFUSED"))
    lines.append("panthor-gltest: 256 case(s) run: PASS %d, REFUSED %d"
                 % (len(passing), total - len(passing)))
    return "\n".join(lines) + "\n"


class Synthetic(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = os.path.join(self.tmp.name, "log")
        self.dates = os.path.join(self.tmp.name, "dates.txt")
        self.fixed = os.path.join(self.tmp.name, "fixed.txt")
        for p in (self.dates, self.fixed):
            open(p, "w").close()

    def tearDown(self):
        self.tmp.cleanup()

    def record(self, name, passing):
        for n in (1, 2):
            p = os.path.join(self.root, name, "sweep-%d.verdicts.txt" % n)
            os.makedirs(os.path.dirname(p), exist_ok=True)
            with open(p, "w") as f:
                f.write(sweep_log(passing))

    def write(self, path, text):
        with open(path, "w") as f:
            f.write(text)

    def run_tool(self, *args):
        return tool("--dates", self.dates, "--host-fixed", self.fixed, *args, self.root)

    def test_a_record_without_a_day_takes_its_date_from_the_table(self):
        # by name alone 2026-11-t6-old sorts after 2026-11-26 and is the "newest"
        self.record("2026-11-t6-old", {1, 2})
        self.record("2026-11-26-t6-new", {1, 2, 3})
        self.write(self.dates, "# comment\n2026-11-t6-old 2026-11-12 03:52\n")
        rc, out = self.run_tool("--delta")
        self.assertEqual(rc, 0, out)
        self.assertNotIn("SHRINK", out)
        self.assertIn("delta 2026-11-t6-old -> 2026-11-26-t6-new:", out)

    def test_two_records_of_one_day_are_ordered_by_time(self):
        self.record("2026-11-t6-b-first", {1})
        self.record("2026-11-t6-a-second", {1, 2})
        self.write(self.dates, "2026-11-t6-b-first 2026-11-12 00:46\n"
                               "2026-11-t6-a-second 2026-11-12 03:52\n")
        rc, out = self.run_tool("--delta")
        self.assertEqual(rc, 0, out)
        self.assertIn("delta 2026-11-t6-b-first -> 2026-11-t6-a-second:", out)

    def test_a_record_without_a_day_and_without_a_line_is_an_error(self):
        self.record("2026-11-t6-old", {1, 2})
        self.record("2026-11-26-t6-new", {1, 2, 3})
        rc, out = self.run_tool()
        self.assertEqual(rc, 2, out)
        self.assertIn("ERROR 2026-11-t6-old: no day in the record's name", out)

    def test_a_real_shrink_is_still_named(self):
        self.record("2026-11-t6-old", {1, 2})
        self.record("2026-11-26-t6-new", {1, 3})
        self.write(self.dates, "2026-11-t6-old 2026-11-12\n")
        rc, out = self.run_tool()
        self.assertEqual(rc, 1, out)
        self.assertIn("SHRINK 2026-11-t6-old has 1 PASS case(s) the newest "
                      "(2026-11-26-t6-new) lacks: 2", out)

    def test_a_host_fixed_case_is_named_and_is_no_shrink(self):
        self.record("2026-11-07-a", {1, 2})
        self.record("2026-11-26-b", {1, 3})
        self.write(self.fixed, "2026-11-26-b 2 %s\n" % A_TEST)
        rc, out = self.run_tool()
        self.assertEqual(rc, 0, out)
        self.assertNotIn("SHRINK", out)
        self.assertIn("HOST-FIXED case 2: panthor-gltest: verdict case 2 name2: REFUSED rc 0; "
                      "fixed on the host since (%s)" % A_TEST, out)

    def test_a_host_fixed_line_covers_its_case_only(self):
        self.record("2026-11-07-a", {1, 2, 4})
        self.record("2026-11-26-b", {1, 3})
        self.write(self.fixed, "2026-11-26-b 2 %s\n" % A_TEST)
        rc, out = self.run_tool()
        self.assertEqual(rc, 1, out)
        self.assertIn("lacks: 4\n", out)

    def test_a_host_fixed_line_ends_with_the_next_record(self):
        # the line names 2026-11-26-b; a newer record must PASS the case itself
        self.record("2026-11-07-a", {1, 2})
        self.record("2026-11-26-b", {1, 3})
        self.record("2026-11-30-c", {1, 3})
        self.write(self.fixed, "2026-11-26-b 2 %s\n" % A_TEST)
        rc, out = self.run_tool()
        self.assertEqual(rc, 1, out)
        self.assertIn("SHRINK 2026-11-07-a has 1 PASS case(s) the newest (2026-11-30-c) lacks: 2", out)
        self.assertNotIn("HOST-FIXED", out)

    def test_a_host_fixed_line_needs_its_test_file(self):
        self.record("2026-11-07-a", {1, 2})
        self.record("2026-11-26-b", {1, 3})
        self.write(self.fixed, "2026-11-26-b 2 tests/no_such_test.rs\n")
        rc, out = self.run_tool()
        self.assertEqual(rc, 2, out)
        self.assertIn("names tests/no_such_test.rs, which does not exist", out)

    def test_a_host_fixed_line_of_a_passing_case_is_an_error(self):
        self.record("2026-11-07-a", {1, 2})
        self.record("2026-11-26-b", {1, 2, 3})
        self.write(self.fixed, "2026-11-26-b 2 %s\n" % A_TEST)
        rc, out = self.run_tool()
        self.assertEqual(rc, 2, out)
        self.assertIn("case 2 is PASS in 2026-11-26-b: drop its line", out)

    def test_require_is_not_relaxed_by_a_host_fixed_line(self):
        self.record("2026-11-07-a", {1, 2})
        self.record("2026-11-26-b", {1, 3})
        self.write(self.fixed, "2026-11-26-b 2 %s\n" % A_TEST)
        rc, out = self.run_tool("--require", "2")
        self.assertEqual(rc, 1, out)
        self.assertIn("REQUIRED case 2: not PASS", out)


# the cases `--delta` named as SHRINK (docs/notes/mali-sweep-shrink.md, section 2)
SHRINK_21 = (149, 177, 178, 179, 206, 215, 229, 230, 231, 232, 233, 234, 235, 236, 237, 238, 239, 240, 243, 248, 249)
VERDICT = re.compile(r"^panthor-gltest: verdict case (\d+) \S+: (\S+)")


def sweeps(record):
    """The verdict of each case in each of the two sweeps of a record."""
    out = []
    for n in (1, 2):
        path = os.path.join(REPO, "tools/cts/log", record, "sweep-%d.verdicts.txt" % n)
        with open(path, encoding="utf-8", errors="replace") as f:
            out.append({int(m.group(1)): m.group(2) for m in map(VERDICT.match, f) if m})
    return out


class Tree(unittest.TestCase):
    """tools/cts/log with the two tables of tools/mali."""

    def test_the_records_are_in_run_order_and_none_shrinks(self):
        rc, out = tool("--delta", os.path.join(REPO, "tools/cts/log"))
        self.assertEqual(rc, 0, out)
        self.assertNotIn("SHRINK", out)
        names = [l.split()[0] for l in out.splitlines() if " PASS (" in l]
        i = names.index
        self.assertLess(i("2026-11-07-t6-step4a"), i("2026-11-t6-sweep336"))
        self.assertLess(i("2026-11-t6-sweep336"), i("2026-11-t6-sweep-1a22bd38"))
        self.assertLess(i("2026-11-t6-sweep-1a22bd38"), i("2026-11-26-t6-sweep-d9efa418"))

    def test_the_21_shrink_cases_are_passes_the_newest_record_gained(self):
        new = sweeps("2026-11-26-t6-sweep-d9efa418")
        old = sweeps("2026-11-t6-sweep-1a22bd38")
        for case in SHRINK_21:
            for n, s in enumerate(new):
                self.assertEqual(s.get(case), "PASS", "case %d, d9efa418 sweep %d" % (case, n + 1))
            for n, s in enumerate(old):
                self.assertNotEqual(s.get(case), "PASS", "case %d, 1a22bd38 sweep %d" % (case, n + 1))
        # the one case that did leave PASS between the two records
        for s in old:
            self.assertEqual(s.get(128), "PASS")
        for s in new:
            self.assertEqual(s.get(128), "REFUSED")

    def test_every_host_fixed_line_names_a_record_and_a_test(self):
        import sweep_passsets as sp
        for record, cases in sp.read_host_fixed().items():
            self.assertTrue(os.path.isdir(os.path.join(REPO, "tools/cts/log", record)), record)
            for case, test in cases.items():
                self.assertTrue(os.path.isfile(os.path.join(REPO, test)), (record, case, test))


if __name__ == "__main__":
    sys.path.insert(0, HERE)
    unittest.main()
