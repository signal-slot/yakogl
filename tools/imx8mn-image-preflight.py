#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The i.MX 8M Nano EVK image check before U-Boot's go, on synthetic ELFs.
# gate-row: row: tools   imx8mn-image-preflight.py (synthetic ELFs)
# gate-row: run: python3 -I tools/imx8mn-image-preflight.py --self-test
"""Host check that an i.MX 8M Nano EVK Zephyr image fits its load window.

usage: python3 -I tools/imx8mn-image-preflight.py [--no-marker] ZEPHYR.ELF [ZEPHYR.BIN]
       python3 -I tools/imx8mn-image-preflight.py --self-test

The image is loaded and started at 0x60000000 by U-Boot's `go` and must end
at or below 0x70000000 (the 256 MiB RAM node; the GPU carve-out starts at
0x80000000, tools/board/imx8mn.sh YAKO_ADDR / LOAD_END).

Why a new script and not a --board option of x2-image-preflight.py: the
X2 script is one fixed rule (its constants, messages and self-test are the
X2's); a board switch would touch every line of it and risk the X2's
output.  This one imports the ELF reader and the synthetic-ELF builder
from it and adds only imx8mn's own window and one footprint line.

Checks, one line each, `preflight: <check> ok|FAIL <detail>` (the X2's):
  elf, base, window, marker (marker is left out with --no-marker, the
  NETBOOT_NO_WATCHDOG case)
then `preflight: footprint=<bytes>` (highest PT_LOAD end - 0x60000000, the
value for the record's `footprint` meta; `none` when no segment) and
`preflight: PASS` or `preflight: FAIL`.
Exit 0 pass, 1 a failed check, 2 unreadable input.  Standard library only.
"""
import contextlib
import importlib.util
import io
import os
import sys
import tempfile

_here = os.path.dirname(os.path.abspath(__file__))
_spec = importlib.util.spec_from_file_location("x2pre", os.path.join(_here, "x2-image-preflight.py"))
x2 = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(x2)

GO = 0x60000000
WINDOW_END = 0x70000000
Unreadable = x2.Unreadable


def check(elf, binary=None, marker=True):
    """(rows, footprint bytes or None)."""
    x2.GO, x2.WINDOW_END = GO, WINDOW_END  # the same values; explicit
    rows = x2.check(elf, binary)
    if not marker:
        rows = [r for r in rows if r[0] != "marker"]
    _p, _e, segs = x2.parse(elf)
    fp = max(s[0] + s[1] for s in segs) - GO if segs else None
    if binary is not None and fp is not None:
        fp = max(fp, len(binary))
    return rows, fp


def report(rows, fp):
    for name, ok, detail in rows:
        print("preflight: %s %s %s" % (name, "ok" if ok else "FAIL", detail))
    print("preflight: footprint=%s" % ("none" if fp is None else fp))
    good = all(r[1] for r in rows)
    print("preflight: PASS" if good else "preflight: FAIL")
    return 0 if good else 1


def run(argv):
    marker = "--no-marker" not in argv
    args = [a for a in argv if a != "--no-marker"]
    if len(args) not in (1, 2):
        print("usage: imx8mn-image-preflight.py [--no-marker] ZEPHYR.ELF [ZEPHYR.BIN]", file=sys.stderr)
        return 2
    try:
        elf = x2.read(args[0])
        binary = x2.read(args[1]) if len(args) == 2 else None
        rows, fp = check(elf, binary, marker)
    except Unreadable as e:
        print("preflight: unreadable input: %s" % e, file=sys.stderr)
        return 2
    return report(rows, fp)


def self_test():
    fails = 0
    M = x2.MARKER
    mk = x2.make_elf

    def want(label, argv_or_elf, code, binary=None, marker=True, text=None):
        nonlocal fails
        buf = io.StringIO()
        try:
            with contextlib.redirect_stdout(buf):
                rows, fp = check(argv_or_elf, binary, marker)
                got = report(rows, fp)
        except Unreadable:
            got = 2
        out = buf.getvalue()
        if got != code or (text is not None and text not in out):
            fails += 1
            print("self-test: %s: exit %d, want %d\n%s" % (label, got, code, out))

    good = mk([(GO, 0x2000, b"x" * 64 + M + b"\0")])
    want("good", good, 0, text="footprint=%d" % 0x2000)
    want("11 MB image", mk([(GO, 11200000, M)]), 0, text="footprint=11200000")
    want("two segments", mk([(GO, 0x2000, M), (GO + 0x100000, 0x5000, b"")]), 0, text="footprint=%d" % 0x105000)
    want("exactly at window", mk([(GO, 0x2000, M), (0x6fff0000, 0x10000, b"")]), 0, text="footprint=%d" % 0x10000000)
    want("one byte past", mk([(GO, 0x2000, M), (0x6fff0000, 0x10001, b"")]), 1)
    want("bss past window", mk([(GO, 0x10000001, M)]), 1)
    want("bin past window", good, 1, binary=M + b"\0" * 0x10000000)
    want("good bin", good, 0, binary=b"y" * 8 + M)
    want("high base", mk([(GO + 0x1000, 0x2000, M)], entry=GO + 0x1000), 1)
    want("low base", mk([(GO - 0x1000, 0x2000, M)]), 1)
    want("X2 window end is not ours", mk([(GO, 0x2000, M), (0x7fff0000, 0x10000, b"")]), 1)
    want("no marker", mk([(GO, 0x2000, b"nothing")]), 1)
    want("no marker allowed", mk([(GO, 0x2000, b"nothing")]), 0, marker=False)
    want("not aarch64", mk([(GO, 0x2000, M)], machine=62), 1)
    want("no segments", mk([]), 1, text="footprint=none")
    want("not an elf", b"hello", 2)
    want("truncated", good[:100], 2)

    with tempfile.TemporaryDirectory(prefix="imx8mnpre.", dir=os.environ.get("TMPDIR")) as d:
        p = os.path.join(d, "z.elf")
        with open(p, "wb") as f:
            f.write(good)
        for label, argv, code in (("file", [p], 0), ("--no-marker", ["--no-marker", p], 0),
                                  ("missing", [os.path.join(d, "none.elf")], 2), ("no args", [], 2)):
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                got = run(argv)
            if got != code:
                fails += 1
                print("self-test: run %s: exit %d, want %d" % (label, got, code))
    print("imx8mn-image-preflight self-test: %s" % ("%d failed" % fails if fails else "ok"))
    return 1 if fails else 0


def main(argv):
    if argv == ["--self-test"]:
        return self_test()
    return run(argv)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
