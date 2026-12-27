#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The RAM log's format, writer against reader: ramlog.c compiled for the host
(ASan, UBSan) writes the zones, noua_log.py reads them, whole and damaged.

usage: noua_selftest.py    (needs a C compiler: $CC, else cc)
"""
import os
import struct
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
BOARD = os.path.join(HERE, "../../../../driver/zephyr/lib/board/orangepi_zero2w")
sys.path.insert(0, HERE)
import noua_log as nl  # noqa: E402

# stdin's bytes into a region of `size` bytes, printed whole; the region is
# full of ones first, as RAM the writer must not trust.
HARNESS = """
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "ramlog.h"
int main(int argc, char **argv)
{
	static uint32_t region[0x30000 / 4];
	struct ramlog l;
	int c;

	(void)argc;
	memset(region, 0xff, sizeof(region));
	ramlog_init(&l, region + 0x10000 / 4, region + 0x20000 / 4, 0x10000, strtoul(argv[1], NULL, 0));
	while ((c = getchar()) != EOF) {
		ramlog_putc(&l, (uint8_t)c);
	}
	fprintf(stderr, "%u", (unsigned)ramlog_room(&l));
	return fwrite(region, 1, sizeof(region), stdout) == sizeof(region) ? 0 : 1;
}
"""
RUN = 0x12345678


def rtc(token=0, run=RUN, ub=0x42000104, zs=0x5A010A07):
    return bytes(16) + struct.pack("<4I", token, run, ub, zs)


class Noua(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.dir = tempfile.TemporaryDirectory()
        src = os.path.join(cls.dir.name, "harness.c")
        cls.exe = os.path.join(cls.dir.name, "harness")
        with open(src, "w") as f:
            f.write(HARNESS)
        subprocess.run(
            [os.environ.get("CC", "cc"), "-std=c11", "-Wall", "-Wextra", "-Werror", "-O1", "-g",
             "-fsanitize=address,undefined", "-fno-sanitize-recover=undefined", "-I", BOARD,
             "-o", cls.exe, src, os.path.join(BOARD, "ramlog.c")], check=True)

    @classmethod
    def tearDownClass(cls):
        cls.dir.cleanup()

    def test_the_room_ends_where_the_first_record_is_overwritten(self):
        whole = (nl.ZONE_BYTES // nl.SLOT - 1) * nl.TEXT
        for used in (0, 1, 51, 52, 53, whole - 1, whole, whole + 1, 3 * whole):
            r = subprocess.run([self.exe, str(RUN)], input=b"x" * used, capture_output=True, check=True)
            self.assertEqual(int(r.stderr), max(0, whole - used), used)
            notes = nl.read_log(r.stdout, RUN)[1]
            self.assertEqual(any("overwritten" in n for n in notes), used > whole, used)

    def region(self, text, run=RUN, mode=1):
        r = bytearray(subprocess.run([self.exe, str(run)], input=text, capture_output=True, check=True).stdout)
        r[: 0x10000] = bytes(0x10000)
        struct.pack_into("<4I", r, 0, nl.UBOOT_MAGIC, run, mode, 41264)
        for at, flip in nl.WITNESS_AT:
            r[at : at + nl.WITNESS_BYTES] = struct.pack("<I", run ^ nl.WITNESS ^ flip) * (nl.WITNESS_BYTES // 4)
        return r

    def test_every_length_round_trips(self):
        for n in (0, 1, 3, 4, 51, 52, 53, 104, 105, 5000):
            text = bytes(33 + i % 90 for i in range(n))
            got, notes, have = nl.read_log(self.region(text), RUN)
            self.assertEqual(got.encode(), text, n)
            self.assertTrue(have)
            self.assertEqual([x for x in notes if "0 damaged" not in x], [])

    def test_a_full_log_keeps_its_beginning_and_its_end(self):
        slots = nl.ZONE_BYTES // nl.SLOT - 1
        for records in (slots - 1, slots, slots + 1, 2 * slots, 5000):
            text = b"".join(b"line %06d\n" % i for i in range(records * nl.TEXT // 12 + 1))[: records * nl.TEXT]
            got, notes, _ = nl.read_log(self.region(text), RUN)
            self.assertEqual([n for n in notes if "damaged" in n and "0 damaged" not in n], [])
            if records <= slots:
                self.assertEqual(got.encode(), text)
                self.assertFalse(any("overwritten" in n for n in notes))
                continue
            head, cut, tail = got.partition("\n[noua: records ")
            _, _, tail = tail.partition("]\n")
            self.assertTrue(cut)
            self.assertEqual(head.encode(), text[: nl.HEAD * nl.TEXT])
            self.assertEqual(tail.encode(), text[-(slots - nl.HEAD) * nl.TEXT :])
            self.assertTrue(any("records %d-%d were overwritten" % (nl.HEAD + 1, records - (slots - nl.HEAD)) in n for n in notes))

    def test_two_hours_of_the_soak_fit(self):
        """Two lines a minute, each as long as it can be, after a long start."""
        soak = ("soak: 118 min: 9999999 frames, lost 9999 restarts 99 gl-lost 9999 refused 9999999; KiB: gl 99999/99999 "
                "held 99999, keep 9999/9999, c 9999/9999 free 9999, ui 99999/99999 free 99999\n")
        board = "board: 7199 s: 3601 frames, worst 9999999 us, work 9999999 us, lines 100-749, late 3601\n"
        text = ("x" * 99 + "\n") * 180 + (soak + board) * 118
        got, notes, _ = nl.read_log(self.region(text.encode()), RUN)
        self.assertEqual(got, text)
        self.assertFalse(any("overwritten" in n for n in notes))

    def test_a_record_damaged_in_one_zone_comes_from_the_other(self):
        text = bytes(33 + i % 90 for i in range(520))
        r = self.region(text)
        r[nl.ZONES[0] + 3 * nl.SLOT + 9] ^= 1
        r[nl.ZONES[1] + 5 * nl.SLOT + 9] ^= 1
        r[nl.ZONES[0]] ^= 1  # and a header
        self.assertEqual(nl.read_log(r, RUN)[0].encode(), text)
        r[nl.ZONES[1] + 3 * nl.SLOT + 20] ^= 4  # record 3 in both
        got, _, _ = nl.read_log(r, RUN)
        self.assertIn("[noua: record 3 lost]", got)

    def test_another_run_s_log_is_not_read(self):
        got, _, have = nl.read_log(self.region(b"old", run=RUN + 1), RUN)
        self.assertEqual((got, have), ("", False))

    def test_a_reset_between_the_stores_of_a_character(self):
        r = self.region(b"x" * 52 + b"abc")
        a = nl.ZONES[0] + 2 * nl.SLOT
        struct.pack_into("<I", r, a + 4, 4)  # length stored, check word not
        r[a + 8 + 3] = ord("d")
        self.assertEqual(nl.read_log(r, RUN)[0], "x" * 52 + "abc")
        r[nl.ZONES[1] + 2 * nl.SLOT + 4] = 4  # and so in the other zone
        got, notes, _ = nl.read_log(r, RUN)
        self.assertEqual(got, "x" * 52)
        self.assertTrue(any("being written" in n and "abcd" in n for n in notes))

    def verdict(self, region, words, expect=None):
        rc, line, _, _ = nl.judge(bytes(region), words, expect)
        return rc, line

    def test_the_verdicts(self):
        r = self.region(b"hello\n")
        gone = bytes(nl.REGION)
        for want, piece, region, words in (
            (0, "PASS", r, rtc()),
            (0, "RTC word alone", gone, rtc()),
            (0, "RTC word alone", b"", rtc()),
            (1, "FAIL at step 4", r, rtc(zs=0x5A020407)),
            (1, "fatal error at step 2", r, rtc(zs=0x5A030207)),
            (1, "hung on purpose", r, rtc(zs=0x5A000309)),
            (1, "without a verdict: EL1", r, rtc(zs=0x5A000002)),
            (1, "did not reach its EL2 hook", r, rtc(zs=0)),
            (1, "did not load", r, rtc(ub=0x420001E1, zs=0)),
            (1, "returned to U-Boot", r, rtc(ub=0x420001E2, zs=0)),
            (1, "inside the U-Boot script", r, rtc(ub=0x42000102, zs=0)),
            (2, "still set", r, rtc(token=0x594B0001, ub=0, zs=0)),
            (2, "all 0", r, rtc(run=0, ub=0, zs=0)),
            (2, "not started", r, rtc(ub=0, zs=0)),
            (2, "not 32", r, b""),
            (2, "region.bin has 5", b"short", rtc()),
        ):
            rc, line = self.verdict(region, words)
            self.assertEqual(rc, want, line)
            self.assertIn(piece, line)

    def test_the_last_gpu_access(self):
        r = self.region(b"")
        self.assertNotIn("gpu:", "\n".join(nl.judge(bytes(r), rtc())[2]))
        struct.pack_into("<4I", r, nl.TRACE, 7, 0x80001880 + 0x60, 1, 6)
        self.assertIn("access 7, a write of 0x00000001 to +0x18e0, DID NOT COMPLETE", "\n".join(nl.judge(bytes(r), rtc())[2]))
        struct.pack_into("<4I", r, nl.TRACE, 8, 0x1000, 0, 8)
        self.assertIn("access 8, a read of +0x1000, the last, completed", "\n".join(nl.judge(bytes(r), rtc())[2]))

    def test_the_last_display_access(self):
        r = self.region(b"")
        for word, want in (
            (0x86515090, "a write of 0x00000005 to 0x06515090 (TCON TV0), DID NOT COMPLETE"),
            (0x46003004, "a byte read of 0x06003004 (HDMI controller), DID NOT COMPLETE"),
            (0x01008000, "a read of 0x01008000 (DE33), DID NOT COMPLETE"),
        ):
            struct.pack_into("<4I", r, nl.TRACE, 9, word, 5, 8)
            self.assertIn("display: access 9, " + want, "\n".join(nl.judge(bytes(r), rtc())[2]))

    def test_the_trials(self):
        r = self.region(b"", mode=2)
        self.assertEqual(self.verdict(r, rtc(zs=0))[0], 0)
        self.assertEqual(self.verdict(r, rtc(zs=0), "wdt")[0], 2)
        r[0x4000] ^= 1
        rc, line = self.verdict(r, rtc(zs=0))
        self.assertEqual(rc, 1)
        self.assertIn("DRAM lost", line)
        rc, line = self.verdict(self.region(b"", mode=3), rtc(ub=0x420001E2, zs=0))
        self.assertEqual(rc, 1)
        self.assertIn("watchdog did not reset", line)

class Script(unittest.TestCase):
    """noua.sh against a made /boot and /sys."""

    def setUp(self):
        self.t = tempfile.TemporaryDirectory()
        self.addCleanup(self.t.cleanup)
        t = self.t.name
        self.boot, self.sys, bin_ = (os.path.join(t, d) for d in ("boot", "sys", "bin"))
        dev = os.path.join(self.sys, "devices/platform/soc/7000000.rtc/nvmem0")
        os.makedirs(dev)
        os.makedirs(os.path.join(self.sys, "bus/nvmem/devices"))
        os.symlink(dev, os.path.join(self.sys, "bus/nvmem/devices/nvmem0"))
        self.rtc = os.path.join(dev, "nvmem")
        self.write(self.rtc, bytes(32))
        os.makedirs(self.boot)
        self.write(os.path.join(self.boot, "boot.scr"), b"source ${prefix}fixup.scr")
        self.write(os.path.join(t, "zephyr.bin"), bytes(56) + b"ARMd" + bytes(100))
        os.makedirs(bin_)
        for name, body in (("mkimage", 'cp "$8" "$9"'), ("modinfo", ":"), ("modprobe", ":")):
            self.write(os.path.join(bin_, name), b"#!/bin/sh\n" + body.encode() + b"\n")
            os.chmod(os.path.join(bin_, name), 0o755)
        self.env = dict(os.environ, NOUA_BOOT=self.boot, NOUA_SYS=self.sys, PATH=bin_ + ":" + os.environ["PATH"])

    def write(self, path, data):
        with open(path, "wb") as f:
            f.write(data)

    def read(self, path):
        with open(path, "rb") as f:
            return f.read()

    def sh(self, *args):
        r = subprocess.run(["sh", os.path.join(HERE, "noua.sh"), *args], env=self.env, text=True,
                           stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        return r.returncode, r.stdout

    def test_a_session_and_its_undo(self):
        before = sorted(os.listdir(self.boot))
        self.assertEqual(self.sh("arm", "run")[0], 1)
        for args in (("preflight",), ("install", os.path.join(HERE, "fixup.cmd")),
                     ("image", os.path.join(self.t.name, "zephyr.bin")), ("arm", "run")):
            rc, out = self.sh(*args)
            self.assertEqual(rc, 0, out)
        words = struct.unpack("<8I", self.read(self.rtc))
        self.assertEqual(words[:5] + words[6:], (0, 0, 0, 0, 0x594B0001, 0, 0))
        self.assertIn("%08x" % words[5], out)
        self.assertNotEqual(words[5], 0)
        d = os.path.join(self.t.name, "out")
        dev = os.path.join(self.sys, "devices/platform/64000000.yakogl-noua/rmem0")
        os.makedirs(dev)
        os.symlink(dev, os.path.join(self.sys, "bus/nvmem/devices/rmem0"))
        self.write(os.path.join(dev, "nvmem"), b"r" * nl.REGION)
        self.assertEqual(self.sh("collect", d)[0], 0)
        self.assertEqual(self.read(os.path.join(d, "region.bin")), b"r" * nl.REGION)
        self.assertEqual(self.read(os.path.join(d, "rtc.bin")), self.read(self.rtc))
        self.assertEqual(self.sh("uninstall")[0], 0)
        self.assertEqual(sorted(os.listdir(self.boot)), before)
        self.assertEqual(self.read(self.rtc), bytes(32))

    def test_another_s_fixup_is_left_alone(self):
        path = os.path.join(self.boot, "fixup.scr")
        self.write(path, b"theirs")
        for args in (("install", os.path.join(HERE, "fixup.cmd")), ("arm", "reset"), ("uninstall",)):
            self.assertEqual(self.sh(*args)[0], 1, args)
        self.assertEqual(self.read(path), b"theirs")

    def test_a_boot_script_without_the_hook_is_refused(self):
        self.write(os.path.join(self.boot, "boot.scr"), b"booti")
        rc, out = self.sh("install", os.path.join(HERE, "fixup.cmd"))
        self.assertEqual(rc, 1)
        self.assertIn("MISSING", out)
        self.assertFalse(os.path.exists(os.path.join(self.boot, "fixup.scr")))


if __name__ == "__main__":
    unittest.main()
