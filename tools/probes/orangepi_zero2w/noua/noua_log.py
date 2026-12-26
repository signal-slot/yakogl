#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Read what an Orange Pi Zero 2W image left for Linux (README.md).

usage: noua_log.py <region.bin> <rtc.bin> [--expect run|reset|wdt]

region.bin is the 192 KiB of DRAM at 0x64000000, or an empty file when Linux
had none; rtc.bin the RTC's eight general-purpose words. noua.sh collect
writes both. Prints the image's console and one line per channel, then
"VERDICT: ...". Exit 0: the run passed; 1: it failed; 2: the files do not
show a finished run (also a usage error).

The formats: driver/zephyr/lib/board/orangepi_zero2w/ramlog.h and noua.h,
and fixup.cmd for the script's record and witness.
"""
import argparse
import struct
import sys
import zlib

REGION = 0x30000
ZONES = (0x10000, 0x20000)
ZONE_BYTES = 0x10000
SLOT = 64
HEAD = (ZONE_BYTES // SLOT - 1) // 2  # the records that stay, ramlog.c's
TEXT = 52
RAMLOG_MAGIC = 0x4C5A4B59
UBOOT_MAGIC = 0x594B5542
WITNESS = 0xA5C30F69
TRACE = 0x10
WITNESS_AT = ((0x4000, 0), (0x8000, 0xFFFFFFFF))
WITNESS_BYTES = 0x4000
TOKEN = {0x594B0001: "run", 0x594B0002: "reset", 0x594B0003: "wdt"}
MODE = {1: "run", 2: "reset", 3: "wdt"}

UBOOT_STAGE = {
    0x01: "the token was taken",
    0x02: "the watchdog was armed",
    0x03: "the image was loaded",
    0x04: "the hand-over (go, reset or the wait) was next",
    0xE1: "the image did not load",
    0xE2: "the image returned, or no reset came within 40 s",
}
STAGE = {
    1: "EL2, MMU off",
    2: "EL1, MMU off",
    3: "PRE_KERNEL_1, the RAM log open",
    4: "PRE_KERNEL_1, the console up",
    5: "POST_KERNEL",
    6: "the application",
    7: "halted for the watchdog, which reset it",
    8: "the end's hook (the GPU stopped and powered off, or the display turned off)",
    9: "the main loop hung on purpose, the watchdog no longer fed",
    14: "a fatal error",
}
# The trace's address word: a GPU access is an offset into its 0x40000 bytes,
# a display access (opi_disp_*) the physical address, bit 30 a byte.
GPU_BYTES = 0x40000
DISPLAY = (
    (0x01000000, 0x01400000, "DE33"),
    (0x03000000, 0x03001000, "SYSCFG"),
    (0x03001000, 0x03002000, "CCU"),
    (0x06000000, 0x06010000, "HDMI controller"),
    (0x06010000, 0x06020000, "HDMI PHY wrapper"),
    (0x06510000, 0x06511000, "TCON TOP"),
    (0x06515000, 0x06516000, "TCON TV0"),
)
VERDICTS = {0: "none", 1: "PASS", 2: "FAIL", 3: "FATAL"}


def words(data, at, n):
    return struct.unpack_from("<%dI" % n, data, at)


def check_word(run, slot):
    return zlib.crc32(struct.pack("<I", run) + slot[: SLOT - 4])


def slot_of(n, slots, head):
    """Where record n is: the first `head` stay, the others are a ring."""
    return n if n <= head else head + 1 + (n - 1 - head) % (slots - 1 - head)


def read_zone(zone, run):
    """(header is good, {n: text}, {n: text} of the records that fail)."""
    slots = len(zone) // SLOT
    head = zone[:SLOT]
    w = words(head, 0, 16)
    good = w[0] == RAMLOG_MAGIC and w[2] == run and w[3] == slots and w[4] == HEAD and w[15] == check_word(run, head)
    ok, bad = {}, {}
    for i in range(1, slots):
        s = zone[i * SLOT : (i + 1) * SLOT]
        n, length = words(s, 0, 2)
        if n == 0 and not any(s):
            continue
        text = s[8 : 8 + min(length, TEXT)]
        placed = n != 0 and slot_of(n, slots, HEAD) == i and 1 <= length <= TEXT
        if placed and words(s, 60, 1)[0] == check_word(run, s):
            ok[n] = text
        elif placed:
            bad[n] = text
    return good, ok, bad


def read_log(region, run):
    """The console text from both zones, and what is wrong with it."""
    zones = [read_zone(region[z : z + ZONE_BYTES], run) for z in ZONES]
    notes = []
    for name, (good, ok, bad) in zip("AB", zones):
        notes.append("log zone %s: header %s, %d records, %d damaged" % (name, "ok" if good else "BAD", len(ok), len(bad)))
    # A record both zones hold is taken from the longer copy: a reset between
    # the two stores leaves the second one a character behind.
    good = {}
    for _, ok, _ in zones:
        for n, text in ok.items():
            if len(text) > len(good.get(n, b"")):
                good[n] = text
    if not good:
        return "", notes, any(z[0] for z in zones)
    first, last = min(good), max(good)
    # the record in flight at the reset: placed right after the last good one
    for _, _, bad in zones:
        if last + 1 in bad:
            notes.append("record %d was being written at the reset: %r" % (last + 1, bad[last + 1]))
            break
    # the ring's oldest record: before it and after the head, overwritten
    oldest = max(HEAD + 1, last - (ZONE_BYTES // SLOT - 1 - HEAD) + 1)
    out = []
    for n in range(first, last + 1):
        if HEAD < n < oldest:
            continue
        if n == oldest and oldest > HEAD + 1:
            line = "records %d-%d were overwritten: the log keeps its beginning and its end" % (HEAD + 1, oldest - 1)
            notes.append(line)
            out.append("\n[noua: %s]\n" % line)
        out.append(good[n].decode("utf-8", "replace") if n in good else "\n[noua: record %d lost]\n" % n)
    return "".join(out), notes, True


def witness(region, run):
    """(wrong bits, bits) of the pattern U-Boot wrote before the hand-over."""
    wrong = 0
    for at, flip in WITNESS_AT:
        want = struct.pack("<I", run ^ WITNESS ^ flip) * (WITNESS_BYTES // 4)
        got = region[at : at + WITNESS_BYTES]
        wrong += (int.from_bytes(got, "little") ^ int.from_bytes(want, "little")).bit_count()
    return wrong, 8 * WITNESS_BYTES * len(WITNESS_AT)


def access(n, what, val):
    """The register access on record, in words."""
    how = "write of 0x%08x to" % val if what >> 31 else "read of"
    addr = what & 0x7FFFFFFF
    if addr < GPU_BYTES:
        return "gpu: access %d, a %s +0x%04x" % (n, how, addr)
    byte, addr = addr >> 30, addr & 0x3FFFFFFF
    name = next((b for lo, hi, b in DISPLAY if lo <= addr < hi), "no display block")
    return "display: access %d, a %s%s 0x%08x (%s)" % (n, "byte " if byte else "", how, addr, name)


def judge(region, rtc, expect=None):
    """(exit status, verdict line, report lines, console text)."""
    out = []
    if len(rtc) != 32:
        return 2, "rtc.bin has %d bytes, not 32" % len(rtc), out, ""
    if len(region) not in (0, REGION):
        return 2, "region.bin has %d bytes, not %d" % (len(region), REGION), out, ""
    token, run, ub, zs = words(rtc, 16, 4)
    out.append("rtc: token 0x%08x run 0x%08x uboot 0x%08x image 0x%08x" % (token, run, ub, zs))
    if token in TOKEN:
        return 2, "the token is still set: no U-Boot script took it (not rebooted, or fixup.scr did not run)", out, ""
    if not any((run, ub, zs)):
        return 2, "the RTC words are all 0: never armed, cleared, or the board lost power", out, ""
    if ub >> 24 != 0x42:
        return 2, "no status from the U-Boot script: a run was not started", out, ""
    ustage, boots = ub & 0xFF, ub >> 8 & 0xFFFF
    out.append("uboot: last stage: %s; boots since: %d" % (UBOOT_STAGE.get(ustage, "0x%02x" % ustage), boots))
    marked = zs >> 24 == 0x5A
    verdict, step, stage = zs >> 16 & 0xFF, zs >> 8 & 0xFF, zs & 0xFF
    if marked:
        out.append(
            "image: last stage: %s; step %d; verdict %s"
            % (STAGE.get(stage, "0x%02x" % stage), step, VERDICTS.get(verdict, "0x%02x" % verdict))
        )
    else:
        out.append("image: no status word: its EL2 hook did not run")

    text, dram, have_log = "", None, False
    mode = expect
    if not region:
        out.append("dram: Linux had no region (no nvmem-rmem device)")
    else:
        magic, rrun, rmode, size = words(region, 0, 4)
        if magic == UBOOT_MAGIC and rrun == run:
            out.append("dram: U-Boot's record: mode %s, image %d bytes" % (MODE.get(rmode, rmode), size))
            mode = MODE.get(rmode)
        else:
            out.append("dram: U-Boot's record is not there (0x%08x, run 0x%08x)" % (magic, rrun))
        wrong, bits = witness(region, run)
        dram = wrong / bits
        out.append("dram: witness: %d of %d bits wrong" % (wrong, bits))
        begun, what, val, done = words(region, TRACE, 4)
        if begun:
            out.append(access(begun, what, val) + (", the last, completed" if begun == done else ", DID NOT COMPLETE"))
        text, notes, have_log = read_log(region, run)
        if mode in (None, "run"):
            out.extend(notes)
    if expect and mode and mode != expect:
        return 2, "the run on record is a %s, not a %s" % (mode, expect), out, text

    if ustage == 0xE1:
        return 1, "U-Boot did not load the image", out, text
    if ustage == 0xE2:
        what = {"run": "the image returned to U-Boot", "wdt": "the watchdog did not reset the SoC within 40 s"}
        return 1, what.get(mode, "U-Boot went on after the hand-over: no reset came"), out, text
    if ustage != 4:
        return 1, "the board reset inside the U-Boot script", out, text
    if boots > 1:
        out.append("note: %d boots since the hand-over: collected late, or a boot in between failed" % boots)

    if mode in ("reset", "wdt"):
        name = "U-Boot" if mode == "reset" else "watchdog"
        if dram is None:
            return 1, "the %s reset came back and the RTC kept its words; the region was not shown to Linux" % name, out, text
        if dram == 0:
            return 0, "the %s reset came back; the RTC and the DRAM kept their content" % name, out, text
        return 1, "the %s reset came back and the RTC kept its words; the DRAM lost %.3f %% of the bits" % (name, 100 * dram), out, text
    if not marked:
        return 1, "U-Boot jumped, the image did not reach its EL2 hook", out, text
    lost = "" if have_log else " (the log did not survive; this is the RTC word alone)"
    if verdict == 1:
        return 0, "the image reports PASS" + lost, out, text
    if verdict == 2:
        return 1, "the image reports FAIL at step %d%s" % (step, lost), out, text
    if verdict == 3:
        return 1, "a fatal error at step %d%s" % (step, lost), out, text
    if stage == 9:
        return 1, "the watchdog reset an image that hung on purpose, step %d%s" % (step, lost), out, text
    return 1, "the image ended without a verdict: %s, step %d%s" % (STAGE.get(stage, "stage %d" % stage), step, lost), out, text


def main():
    p = argparse.ArgumentParser(description="Read what an Orange Pi Zero 2W image left for Linux.")
    p.add_argument("region")
    p.add_argument("rtc")
    p.add_argument("--expect", choices=sorted(MODE.values()))
    a = p.parse_args()
    try:
        with open(a.region, "rb") as f:
            region = f.read()
        with open(a.rtc, "rb") as f:
            rtc = f.read()
    except OSError as e:
        print("noua_log: %s" % e, file=sys.stderr)
        return 2
    rc, verdict, report, text = judge(region, rtc, a.expect)
    if text:
        print("---- the image's console")
        print(text, end="" if text.endswith("\n") else "\n")
        print("----")
    for line in report:
        print(line)
    print("VERDICT: %s" % verdict)
    return rc


if __name__ == "__main__":
    sys.exit(main())
