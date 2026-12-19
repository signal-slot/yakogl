#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-row: row: tools   mp2-bootstate-table.py self-test (synthetic mp2_bootstate console logs)
# gate-row: run: python3 -I tools/cts/mp2-bootstate-table.py --self-test
# gate-row: rowkey: key_python_row tools/cts/mp2-bootstate-table.py
"""One row per boot from mp2_bootstate console logs (tools/probes/stm32mp257f_dk/mp2_bootstate).

usage: mp2-bootstate-table.py LOG [LOG ...]      (one console log per boot)
       mp2-bootstate-table.py --self-test

Columns: file, reset reason (BL2's "Reset reason" line), gc_power level read
(the "found" kHz of `power-on level found`) and set, real clock (MHz, the
`gpu-clock` line), lane-z level of the texel pair (blue 128 -> low, 168 ->
x1.3125, 240 -> x1.875, else unknown), alpha excess (the scaled texel's
alpha minus its wanted alpha, in hex), the alpha level word of the
scaled frame (exact, low, high, other), and the register-window words that
differ from the first boot's (`regs hw-init` point: `<off>=<value>`; a word
marked `~` is unstable and skipped; a word missing on one side is `-`).
A line the log lacks reads `n/a`.
"""
import re
import sys

POINT = "hw-init"


def parse(text):
    r = {"reason": "n/a", "found": "n/a", "set": "n/a", "clk": "n/a",
         "lane": "n/a", "alpha": "n/a", "alpha-level": "n/a", "regs": {}}
    for line in text.splitlines():
        m = re.search(r"Reset reason:\s*(.*?)(?:\s*\(0x[0-9a-fA-F]+\).*)?$", line)
        if m and "reason" in line and r["reason"] == "n/a":
            r["reason"] = m.group(1).strip()
            continue
        m = re.search(r"bootstate: power-on level found (\d+) set (\d+)", line)
        if m:
            r["found"], r["set"] = m.group(1), m.group(2)
            continue
        m = re.search(r"bootstate: gpu-clock (\d+)\b", line)
        if m:
            r["clk"] = m.group(1)
            continue
        m = re.search(r"bootstate: texel pair scaled 0x([0-9a-fA-F]{8}) bare 0x([0-9a-fA-F]{8})", line)
        if m:
            blue = int(m.group(1), 16) >> 16 & 0xff
            r["lane"] = ("low" if abs(blue - 128) <= 2 else
                         "x1.3125" if abs(blue - 168) <= 2 else
                         "x1.875" if abs(blue - 240) <= 2 else "unknown")
            continue
        m = re.search(r"bootstate: texel-scaled pixel \(\d+,\d+\) 0x([0-9a-fA-F]{8}) want 0x([0-9a-fA-F]{8})", line)
        if m:
            d = (int(m.group(1), 16) >> 24) - (int(m.group(2), 16) >> 24)
            r["alpha"] = "%+d" % d if d else "0"
            continue
        m = re.search(r"bootstate: texel-scaled alpha 0x([0-9a-fA-F]{2}) want 0x([0-9a-fA-F]{2}); "
                      r"frame exact \d+ low \d+ high \d+ other \d+ level=(\S+)", line)
        if m:
            r["alpha-level"] = m.group(3)
            continue
        m = re.search(r"bootstate: regs %s (.*)$" % POINT, line)
        if m and not m.group(1).startswith("hash"):
            for w in m.group(1).split():
                k = re.fullmatch(r"([0-9a-fA-F]{3})=([0-9a-fA-F]{8})(~?)", w)
                if k and not k.group(3):
                    r["regs"][k.group(1)] = k.group(2)
    return r


def diff_regs(base, cur):
    out = []
    for off in sorted(set(base) | set(cur)):
        a, b = base.get(off), cur.get(off)
        if a != b:
            out.append("%s=%s" % (off, b if b is not None else "-"))
    return out


def table(files, read=None):
    rd = read or (lambda p: open(p, errors="replace").read())
    rows, base = [], None
    for p in files:
        r = parse(rd(p))
        if base is None:
            base = r["regs"]
        d = diff_regs(base, r["regs"]) if r["regs"] else []
        rows.append([p, r["reason"], "%s/%s" % (r["found"], r["set"]), r["clk"],
                     r["lane"], r["alpha"], r["alpha-level"], " ".join(d) if d else "-"])
    head = ["file", "reset-reason", "level found/set", "clk-MHz", "lane-z", "alpha", "alpha-level", "regs-differing"]
    w = [max(len(x[i]) for x in rows + [head]) for i in range(len(head))]
    return "\n".join("  ".join(c.ljust(w[i]) for i, c in enumerate(x)).rstrip()
                     for x in [head] + rows) + "\n"


SYN = {
    "a": ("NOTICE:  Reset reason: Power-on Reset (PORRSTN)\n"
          "bootstate: power-on level found 800000 set 800000 (asked 0, 0 = the level found)\n"
          "bootstate: regs hw-init 000=00070900 004=7fffffff 008=00000001 00c=00000002~\n"
          "bootstate: regs hw-init hash 0x1234abcd shown 3 changing 1\n"
          "bootstate: gpu-clock 800 (MHz; 800.000 MHz from 1000 WAITs)\n"
          "bootstate: texel-scaled pixel (32,32) 0x80808080 want 0x80808080; frame exact 4096\n"
          "bootstate: texel-scaled alpha 0x80 want 0x80; frame exact 4096 low 0 high 0 other 0 level=exact\n"
          "bootstate: texel pair scaled 0x80808080 bare 0x80808080 (blue 128 none, 168 low, 240 high)\n"),
    "b": ("NOTICE:  Reset reason: System reset (SYSRST)\n"
          "bootstate: power-on level found 600000 set 600000 (asked 0, 0 = the level found)\n"
          "bootstate: regs hw-init 000=00070900 004=7fffffff 008=00000005 00c=00000009\n"
          "bootstate: gpu-clock 600 (MHz; x)\n"
          "bootstate: texel-scaled pixel (32,32) 0x99f08080 want 0x80808080; frame exact 0\n"
          "bootstate: texel-scaled alpha 0x99 want 0x80; frame exact 0 low 0 high 0 other 4096 level=other\n"
          "bootstate: texel pair scaled 0x99f08080 bare 0x80808080 (blue 128 none, 168 low, 240 high)\n"),
    "c": ("mp2_bootstate: build x\n"
          "bootstate: texel pair scaled 0x80a88080 bare 0x80808080 (x)\n"),
}


def self_test():
    got = table(["a.log", "b.log", "c.log"], lambda p: SYN[p[0]])
    rows = [l.split() for l in got.splitlines()[1:]]
    exp = [
        ["a.log", "Power-on", "Reset", "(PORRSTN)", "800000/800000", "800", "low", "0", "exact", "-"],
        ["b.log", "System", "reset", "(SYSRST)", "600000/600000", "600", "x1.875", "+25", "other", "008=00000005", "00c=00000009"],
        ["c.log", "n/a", "n/a/n/a", "n/a", "x1.3125", "n/a", "n/a", "-"],
    ]
    # a's reason text keeps its trailing "(PORRSTN)": only a hex code is cut
    if rows != exp:
        print("FAIL: got\n%s\nexpected %r" % (got, exp))
        return 1
    print("mp2-bootstate-table self-test: ok")
    return 0


def main(argv):
    if argv == ["--self-test"]:
        return self_test()
    if not argv or argv[0].startswith("-"):
        print(__doc__, file=sys.stderr)
        return 2
    sys.stdout.write(table(argv))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
