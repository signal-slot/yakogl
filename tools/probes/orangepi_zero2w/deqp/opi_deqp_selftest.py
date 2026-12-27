#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""opi_deqp.py against a board that is not there: the console text of a row goes
through ramlog.c into a region as the image leaves it (noua_selftest.py's
harness, a C compiler), and the board hangs, faults and loses its power."""
import contextlib
import io
import os
import re
import struct
import sys
import tempfile
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "../noua")]
import noua_selftest  # noqa: E402
import opi_deqp as od  # noqa: E402

GROUP = "dEQP-GLES2.functional.color_clear.*"
MANY = "dEQP-GLES2.functional.shaders.*"
ZONE = (od.nl.ZONE_BYTES // od.nl.SLOT - 1) * od.nl.TEXT


class FakeBoard:
    """A row's cases one by one; `does` says what a case does instead of passing."""

    def __init__(self, region, does, per_row=10**6, chatter="yakogl: a line of the library", guard=True):
        self.region, self.does, self.per_row = region, does, per_row
        self.chatter, self.guard = chatter, guard
        self.run, self.asked, self.off = 0, [], False

    def arm(self, image):
        self.names = od.slot.read(od.read(image, "rb"))["filter"].split(",")
        self.asked.append(self.names)
        self.run += 1
        self.token = 0x594B0001
        return "%08x" % self.run

    def console(self):
        out, stage, verdict = ["*** Booting Zephyr"], 7, 1
        for i, n in enumerate(self.names):
            out.append("@%d %016x" % (i + 1, od.fnv(n)))
            what = self.does.get(n, "Pass")
            if what == "power":
                return None
            if what == "hang":
                return "\n".join(out) + "\nyakogl: half a li", 6, 0
            if what == "fault":
                return "\n".join(out + ["orangepi_zero2w: fatal error, reason 0"]) + "\n", 14, 3
            if what == "long":
                return "\n".join(out + ["", od.TOO_LONG + "120 s"]) + "\n", 7, 0
            if i + 1 == self.per_row:
                return "\n".join(out + [od.LIFETIME + ", at 1800000 ms"]) + "\n", 7, 0
            if self.chatter:
                out.append(self.chatter)
            out.append({"Pass": "=Pass 12", "lossy": "=Pass 12 lost=2"}.get(
                what, "=%s 7 Image\tcomparison failed" % what))
            if self.guard and sum(len(s) + 1 for s in out) > ZONE - 8192:  # zero2w_deqp_room()
                return "\n".join(out + [od.FULL + ", at 5 ms"]) + "\n", 7, 0
        out += [od.DONE + "some", od.MARKS + "GPU memory 5 of 9 KiB"]
        return "\n".join(out) + "\n", stage, verdict

    def boot(self):
        self.token = 0
        self.left = self.console()
        if self.left is None and not self.off:
            self.off = True  # the hand that brings it back is the next call
            raise od.Hand("not back")

    def collect(self, to):
        self.off = False
        if self.left is None:
            region, rtc = b"", bytes(32)
        else:
            text, stage, verdict = self.left
            region = bytes(self.region(text.encode(), run=self.run))
            rtc = noua_selftest.rtc(self.token, self.run, zs=0x5A000000 | verdict << 16 | stage)
        od.write(os.path.join(to, "region.bin"), region)
        od.write(os.path.join(to, "rtc.bin"), rtc)


class Deqp(noua_selftest.Noua):
    def setUp(self):
        self.t = tempfile.TemporaryDirectory()
        self.addCleanup(self.t.cleanup)
        self.top = os.path.join(self.t.name, "s")
        self.image = os.path.join(self.t.name, "zephyr.bin")
        od.write(self.image, b"x" * 100 + struct.pack("<24sIiI", od.slot.MAGIC, 131072, -1, 0) + bytes(131072 + 50))
        self.names = od.mustpass([GROUP])

    def drive(self, board, *args, only=GROUP):
        out = io.StringIO()
        with mock.patch.object(od, "Board", lambda *a: board), mock.patch.dict(os.environ, BOARD="b"), \
                contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
            rc = od.main(["run", self.top, "--image", self.image, "--only", only, *args])
        return rc, out.getvalue()

    def results(self):
        return od.Session(self.top).results()

    def test_a_group_with_every_kind_of_end(self):
        n = self.names
        does = {n[2]: "Fail", n[4]: "hang", n[6]: "fault", n[8]: "long"}
        rc, out = self.drive(FakeBoard(self.region, does))
        self.assertEqual(rc, 0, out)
        got = self.results()
        self.assertEqual(sorted(got), sorted(n))
        self.assertEqual({k: v[0] for k, v in got.items() if v[0] != "Pass"},
                         {n[2]: "Fail", n[4]: "Crash", n[6]: "Crash", n[8]: "Timeout"})
        self.assertEqual(got[n[2]][2], "Image comparison failed")
        self.assertIn("fatal error", got[n[6]][2])
        console = od.read(os.path.join(self.top, "row-0001", "console.txt"))
        self.assertIn("deqp: Fail %s\n" % n[2], console)
        self.assertIn(": GPU memory 5 of 9 KiB\n", out)

    def test_a_loss_stands_with_the_case_that_had_it(self):
        n = self.names[:4]
        text = "\n".join(s % od.fnv(c) for c, s in zip(n, (
            "@1 %016x\n=Fail 3 lost=1 Image comparison failed", "@2 %016x\n=Pass 4",
            "@3 %016x\n=Pass 5 lost=2", "@4 %016x\n=Fail 6 lost in space")))
        self.assertEqual(od.decode(text, n, None)[0], {
            n[0]: ("Fail", "3", "GPU work lost during this case: 1; Image comparison failed"),
            n[1]: ("Pass", "4", ""),
            n[2]: ("Pass", "5", "GPU work lost during this case: 2"),
            n[3]: ("Fail", "6", "lost in space")})
        # status names it, although it passed
        self.assertEqual(self.drive(FakeBoard(self.region, {n[1]: "lossy"}))[0], 0)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            od.main(["status", self.top, "--only", GROUP])
        self.assertIn("Pass\t%s\tGPU work lost during this case: 2\n" % n[1], out.getvalue())

    def test_the_end_of_the_lifetime_is_no_case_s_fault(self):
        board = FakeBoard(self.region, {}, per_row=5)
        rc, out = self.drive(board)
        self.assertEqual(rc, 0, out)
        self.assertEqual({v[0] for v in self.results().values()}, {"Pass"})
        self.assertEqual(board.asked[1][0], board.asked[0][4])

    def test_a_case_that_takes_the_power_is_found(self):
        bad = self.names[7]
        board = FakeBoard(self.region, {bad: "power"})
        for _ in range(40):
            rc, out = self.drive(board, "--batch", "16")
            if rc != 3:
                break
            self.assertIn("not back", out)
        self.assertEqual(rc, 0, out)
        got = self.results()
        self.assertEqual({k for k, v in got.items() if v[0] != "Pass"}, {bad})
        self.assertEqual(got[bad][0], "Crash")

    def test_stopping_between_rows_and_another_image(self):
        board = FakeBoard(self.region, {})
        self.assertEqual(self.drive(board, "--batch", "3", "--rows", "2")[0], 1)
        self.assertEqual(len(self.results()), 6)
        od.write(self.image, od.read(self.image, "rb") + b"y")
        with self.assertRaises(SystemExit):
            self.drive(board)

    def test_an_image_that_runs_nothing_stops_the_tree(self):
        board = FakeBoard(self.region, {})
        board.console = lambda: ("*** Booting Zephyr\nno case\n", 7, 2)
        rc, out = self.drive(board)
        self.assertEqual((rc, len(board.asked)), (3, 1), out)

    def test_a_lost_record_moves_no_name(self):
        n = self.names[:4]
        text = "\n".join(["@1 %016x" % od.fnv(n[0]), "[noua: record 9 lost]", "=Fail 3 x",
                          "@3 %016x" % od.fnv(n[2]), "=Pass 1", "@4 %016x" % od.fnv("another"), "=Fail 1"])
        got, console = od.decode(text, n, "why")
        self.assertEqual(got, {n[2]: ("Pass", "1", "")})
        self.assertIn("not in the row", console)

    def test_no_two_cases_have_one_hash(self):
        names = od.mustpass([])
        self.assertEqual(len({od.fnv(n) for n in names}), len(names))

    def test_a_row_of_passes_fills_the_zone_and_no_more(self):
        n = len(od.mustpass([MANY]))
        self.assertGreater(n, od.batch())
        board = FakeBoard(self.region, {}, chatter=None)
        rc, out = self.drive(board, "--rows", "1", only=MANY)
        self.assertEqual((rc, len(self.results())), (1, od.batch()), out)
        self.assertNotIn("run again", out)
        self.assertNotIn("[noua", od.read(os.path.join(self.top, "row-0001", "console.txt")))
        # a row more and it would have been the image that ended it
        self.assertGreater((od.batch() + 80) * od.CASE_LOG + od.ROW_LOG, ZONE)

    def test_a_row_that_prints_much_ends_and_the_next_goes_on(self):
        n = od.mustpass([MANY])[:900]
        board = FakeBoard(self.region, dict.fromkeys(n[::3], "Fail"), chatter="y" * 90)
        rc, out = self.drive(board, "--rows", "2", only=MANY)
        self.assertEqual(rc, 1, out)
        self.assertIn(" run again: the log zone was full;", out)
        first = len(board.asked[0]) - len(set(board.asked[0]) & set(board.asked[1]))
        self.assertEqual(board.asked[1][0], board.asked[0][first])
        self.assertLessEqual({v[0] for v in self.results().values()}, {"Pass", "Fail"})

    def test_overwritten_records_are_no_results(self):
        """An image that does not stop: what the zone lost runs again."""
        board = FakeBoard(self.region, {}, chatter="y" * 90, guard=False)
        rc, out = self.drive(board, "--batch", "600", "--rows", "1", only=MANY)
        got = self.results()
        self.assertEqual({v[0] for v in got.values()}, {"Pass"})
        self.assertLess(len(got), 600)
        self.assertIn("%d of 600 cases have a result; %d run again: the console lacks records"
                      % (len(got), 600 - len(got)), out)
        # and a directory that has them as NoResult heals
        path = os.path.join(self.top, "row-0001", "result.tsv")
        old = {n: got.get(n, ("NoResult", "-", "the row ended without this case")) for n in board.asked[0]}
        od.write(path, od.tsv(old))
        self.assertEqual(self.results(), got)
        board.guard = True
        self.drive(board, "--batch", "600", "--rows", "1", only=MANY)
        self.assertEqual(board.asked[1][0], next(n for n in board.asked[0] if n not in got))

    def test_a_case_dEQP_did_not_run_stays_without(self):
        n = self.names[:2]
        self.assertEqual(od.decode("@1 %016x\n=Pass 1\n%s" % (od.fnv(n[0]), od.DONE), n, None)[0][n[1]][0], "NoResult")

    def test_a_record_cut_by_a_hole_is_none(self):
        n = self.names[:1]
        text = "@1 %016x\n=Fai\n[noua: records 5-9 were overwritten: x]\nx 3\n%s" % (od.fnv(n[0]), od.DONE)
        self.assertEqual(od.decode(text.replace("=Fai", "=Pass 1"), n, None)[0], {})
        self.assertEqual(od.decode(text, n, None)[0], {})

    def test_the_wait_says_what_it_waits_for(self):
        now = [0]
        ssh = iter(["old", ""] + ["old"] * 15 + [None] * 15 + ["new"])

        def answer(cmd, **_):
            a = next(ssh)
            return mock.Mock(returncode=255 if a is None else 0, stdout=a, stderr="ssh: connect to b: No route to host\n")
        out = io.StringIO()
        with mock.patch.object(od.subprocess, "run", answer), contextlib.redirect_stdout(out), \
                mock.patch.object(od.time, "sleep", lambda s: now.__setitem__(0, now[0] + s)), \
                mock.patch.object(od.time, "monotonic", lambda: now[0]):
            od.Board("b", 2400).boot()
        said = out.getvalue().splitlines()
        self.assertEqual(len(said), 2, said)
        self.assertIn("1 min: it answers, but has not rebooted", said[0])
        self.assertIn("2 min: ssh does not reach it (No route to host)", said[1])

    def test_the_slice_is_the_tree_s(self):
        self.drive(FakeBoard(self.region, {self.names[1]: "Fail", self.names[2]: "lossy"}))
        out = os.path.join(self.t.name, "2026-12-28-zero2w-gles2-01234567")
        self.assertEqual(od.main(["slice", self.top, out, "--commit", "01234567" * 5, "--date", "2026-12-28"]), 0)
        import subprocess
        r = subprocess.run([sys.executable, "-I", os.path.join(od.REPO, "tools/cts/slices.py"), "check", out],
                           stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        self.assertEqual(r.returncode, 0, r.stdout)

    def test_the_records_are_the_image_s(self):
        """The two lines as deqp_log.c prints them."""
        c = od.read(os.path.join(od.REPO, "driver/samples/zephyr/deqp/src/deqp_log.c"))
        self.assertIn('printk("@%u %016llx\\n"', c)
        self.assertIn('printk("=%s %u", status', c)
        self.assertIn('printk(" lost=%u", lost)', c)
        self.assertTrue(re.search(r"0xcbf29ce484222325u.*0x100000001b3u", c, re.S))
        b = od.read(os.path.join(od.REPO, "driver/samples/zephyr/deqp/src/zero2w_board.c"))
        self.assertIn(od.TOO_LONG + "%d s", b)
        self.assertIn(od.MARKS + "GPU", b)
        self.assertIn('orangepi_zero2w_end("%s")' % od.FULL.split(": ")[1], b)


def load_tests(loader, _tests, _pattern):
    s = unittest.TestSuite()
    for name in loader.getTestCaseNames(Deqp):
        if name in Deqp.__dict__:  # not noua_selftest's again
            s.addTest(Deqp(name))
    return s


if __name__ == "__main__":
    unittest.main()
