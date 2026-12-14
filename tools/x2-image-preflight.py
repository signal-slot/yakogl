#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The X2 image check before U-Boot's go, on synthetic ELFs.
# gate-row: row: tools   x2-image-preflight.py (synthetic ELFs)
# gate-row: run: python3 -I tools/x2-image-preflight.py --self-test
# gate-row: reads: tools/x2-image-preflight.py
"""Host check that an Armadillo-X2 Zephyr image is fit for U-Boot's `go`.

usage: python3 -I tools/x2-image-preflight.py ZEPHYR.ELF [ZEPHYR.BIN]
       python3 -I tools/x2-image-preflight.py --self-test

The rule (docs/notes/x2-uboot-boot.md, "Load address for `go`"): the file is
loaded to 0x60000000 and started with `go 0x60000000`; the image must stay
under 0x70000000, the window of the DTS's `zephyr,sram`.  An image without the
watchdog marker (`gc_wdog_arm: armed`) is never run: the board has no remote
power control.

Checks, one line each, `preflight: <check> ok|FAIL <detail>`:
  elf     EM_AARCH64, ELFCLASS64, little-endian
  base    lowest PT_LOAD p_paddr is 0x60000000; the entry point is 0x60000000
          or inside the first PT_LOAD segment (the note gives no other rule)
  window  max(p_paddr + p_memsz) <= 0x70000000; with a .bin, base + size too
  marker  `gc_wdog_arm: armed` in a PT_LOAD segment's file bytes, or in the
          .bin when one is given
then `preflight: PASS` or `preflight: FAIL`.
Exit 0 pass, 1 a failed check, 2 unreadable input.  Standard library only.
"""
import os
import struct
import sys
import tempfile

GO = 0x60000000
WINDOW_END = 0x70000000
MARKER = b"gc_wdog_arm: armed"
PT_LOAD = 1
EM_AARCH64 = 183


class Unreadable(Exception):
    pass


def read(path):
    try:
        with open(path, "rb") as f:
            return f.read()
    except OSError as e:
        raise Unreadable("%s: %s" % (path, e.strerror or e))


def parse(data):
    """(header problem or None, entry, [(paddr, memsz, filebytes)])."""
    if len(data) < 64 or data[:4] != b"\x7fELF":
        raise Unreadable("not an ELF file")
    cls, enc = data[4], data[5]
    if cls != 2 or enc != 1:
        return ("class %d, data %d (need ELFCLASS64, little-endian)" % (cls, enc), 0, [])
    (_t, machine, _v, entry, phoff, _sh, _fl, _eh, phentsize, phnum) = struct.unpack_from("<HHIQQQIHHH", data, 16)
    problem = None if machine == EM_AARCH64 else "e_machine %d (need %d)" % (machine, EM_AARCH64)
    segs = []
    for i in range(phnum):
        off = phoff + i * phentsize
        if off + 56 > len(data):
            raise Unreadable("program header %d is past the end of the file" % i)
        (ptype, _fl, poff, _va, paddr, filesz, memsz, _al) = struct.unpack_from("<IIQQQQQQ", data, off)
        if ptype != PT_LOAD:
            continue
        if poff + filesz > len(data):
            raise Unreadable("segment %d is past the end of the file" % i)
        segs.append((paddr, memsz, data[poff:poff + filesz]))
    return problem, entry, segs


def check(elf, binary=None):
    """List of (name, ok, detail) for the four checks."""
    problem, entry, segs = parse(elf)
    out = [("elf", problem is None, problem or "AArch64, ELFCLASS64, little-endian")]
    if not segs:
        out.append(("base", False, "no PT_LOAD segment"))
        out.append(("window", False, "no PT_LOAD segment"))
    else:
        low = min(s[0] for s in segs)
        first = segs[0]
        in_first = first[0] <= entry < first[0] + first[1]
        ok = low == GO and (entry == GO or in_first)
        out.append(("base", ok, "lowest paddr 0x%x, entry 0x%x (want paddr 0x%x, entry that or in the first segment 0x%x+0x%x)"
                    % (low, entry, GO, first[0], first[1])))
        high = max(s[0] + s[1] for s in segs)
        ok = high <= WINDOW_END
        detail = "highest end 0x%x (limit 0x%x)" % (high, WINDOW_END)
        if binary is not None:
            bend = GO + len(binary)
            ok = ok and bend <= WINDOW_END
            detail += ", bin end 0x%x" % bend
        out.append(("window", ok, detail))
    if binary is not None:
        found, where = MARKER in binary, "the .bin"
    else:
        found, where = any(MARKER in s[2] for s in segs), "a PT_LOAD segment"
    out.append(("marker", found, "'%s' %s in %s" % (MARKER.decode(), "found" if found else "not found", where)))
    return out


def report(rows):
    for name, ok, detail in rows:
        print("preflight: %s %s %s" % (name, "ok" if ok else "FAIL", detail))
    good = all(r[1] for r in rows)
    print("preflight: PASS" if good else "preflight: FAIL")
    return 0 if good else 1


def make_elf(segs, entry=GO, machine=EM_AARCH64, cls=2, enc=1):
    """A synthetic ELF: segs = [(paddr, memsz, bytes)]."""
    n = len(segs)
    hdr = b"\x7fELF" + bytes([cls, enc, 1]) + b"\0" * 9
    hdr += struct.pack("<HHIQQQIHHHHHH", 2, machine, 1, entry, 64, 0, 0, 64, 56, n, 0, 0, 0)
    off = 64 + 56 * n
    ph, body = b"", b""
    for paddr, memsz, b in segs:
        ph += struct.pack("<IIQQQQQQ", PT_LOAD, 5, off + len(body), paddr, paddr, len(b), memsz, 4096)
        body += b
    return hdr + ph + body


def self_test():
    fails = 0

    def want(label, elf, binary, code):
        nonlocal fails
        import io
        import contextlib
        buf = io.StringIO()
        try:
            with contextlib.redirect_stdout(buf):
                got = report(check(elf, binary))
        except Unreadable:
            got = 2
        if got != code:
            fails += 1
            print("self-test: %s: exit %d, want %d\n%s" % (label, got, code, buf.getvalue()))

    good = make_elf([(GO, 0x2000, b"x" * 64 + MARKER + b"\0")])
    want("good", good, None, 0)
    want("good bin", good, b"y" * 8 + MARKER, 0)
    want("entry inside", make_elf([(GO, 0x2000, MARKER)], entry=GO + 0x40), None, 0)
    want("entry outside", make_elf([(GO, 0x2000, MARKER)], entry=GO + 0x5000), None, 1)
    want("low base", make_elf([(GO - 0x1000, 0x2000, MARKER)], entry=GO), None, 1)
    want("high base", make_elf([(GO + 0x1000, 0x2000, MARKER)], entry=GO + 0x1000), None, 1)
    want("past window", make_elf([(GO, 0x2000, MARKER), (0x6fff0000, 0x20000, b"")]), None, 1)
    want("exactly at window", make_elf([(GO, 0x2000, MARKER), (0x6fff0000, 0x10000, b"")]), None, 0)
    want("bin past window", good, MARKER + b"\0" * 0x10000000, 1)
    want("no marker", make_elf([(GO, 0x2000, b"nothing")]), None, 1)
    want("marker only in bss gap", make_elf([(GO, 0x2000, b"gc_wdog_arm: arme")]), None, 1)
    want("marker missing in bin", good, b"no marker", 1)
    want("not aarch64", make_elf([(GO, 0x2000, MARKER)], machine=62), None, 1)
    want("32 bit", make_elf([(GO, 0x2000, MARKER)], cls=1), None, 1)
    want("big endian", make_elf([(GO, 0x2000, MARKER)], enc=2), None, 1)
    want("no segments", make_elf([]), None, 1)
    want("not an elf", b"hello", None, 2)
    want("truncated", good[:100], None, 2)

    with tempfile.TemporaryDirectory(prefix="x2pre.", dir=os.environ.get("TMPDIR")) as d:
        p = os.path.join(d, "z.elf")
        with open(p, "wb") as f:
            f.write(good)
        if main([p]) != 0:
            fails += 1
            print("self-test: main on a file")
        if main([os.path.join(d, "missing.elf")]) != 2:
            fails += 1
            print("self-test: main on a missing file")
        if main([]) != 2:
            fails += 1
            print("self-test: main without arguments")
    print("x2-image-preflight self-test: %s" % ("%d failed" % fails if fails else "ok"))
    return 1 if fails else 0


def main(argv):
    if argv == ["--self-test"]:
        return self_test()
    if len(argv) not in (1, 2):
        print("usage: x2-image-preflight.py ZEPHYR.ELF [ZEPHYR.BIN]", file=sys.stderr)
        return 2
    try:
        elf = read(argv[0])
        binary = read(argv[1]) if len(argv) == 2 else None
        rows = check(elf, binary)
    except Unreadable as e:
        print("preflight: unreadable input: %s" % e, file=sys.stderr)
        return 2
    return report(rows)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
