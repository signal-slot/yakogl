#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""tri_ref.py - compares two pandecode traces of a frame: Mesa's (the
reference) and pf_tri's (pf_decode on pf_tri --dump), line by line, and
accepts only the differences an allow file explains.

    tri_ref.py <mesa trace> <pf_tri trace> <allow file>
    tri_ref.py --selftest

Before comparing, both traces lose what placement alone changes: every
GPU address (a hex number in [32 MiB, 8 GiB) on any line but a colour
value's) becomes <A>, but for the fragment job's Framebuffer pointer, whose
low six bits are a tag (v7.xml "Framebuffer Pointer": the type and the
ZS/CRC extension bit), kept as <A>|tag; pandecode's
"memory_<va> + <n>" and "<buffer> + <n>" uniform locations become <mem>,
and the host pointer pandecode prints for a shader is dropped. Whether each
pointer names the right descriptor is tri_mesa_tests.rs's check, not this.

Each remaining difference line (difflib's - for Mesa's, + for pf_tri's) is
named by its path, the section headers above it joined by '/' (for example
"Tiler Job Payload/Vertex/Attribute Buffer/Size: 0x30"), and must match a
rule of the allow file:

    <id> <side> <regex>

side is - (Mesa's line) or + (pf_tri's); the regex is matched (re.search)
against the path. Comment lines (#) say why. The output lists each
difference with the rule that explains it; a difference no rule explains
fails, and a rule that explained nothing is listed (stale) and fails too,
so the allow file stays the list of what differs.

Exit 0 PASS, 1 FAIL, 2 bad input.
"""

import difflib
import re
import sys

ADDR_LO = 32 << 20
ADDR_HI = 8 << 30
HEX = re.compile(r"(?<![0-9A-Za-z_])(0x)?([0-9a-f]{7,9})(?![0-9A-Za-z_])")
COLOUR_LINE = re.compile(r"^\s*(Color \d|Clear Color|Word\d+):")
TAGGED_LINE = re.compile(r"^\s*Framebuffer: ")


def normalize(line):
    line = line.rstrip("\n")
    line = re.sub(r"Shader 0x[0-9a-f]+ ", "Shader ", line)
    line = re.sub(r"\b(memory_[0-9a-f]+|descriptors|code|target) \+ \d+", "<mem>", line)
    if COLOUR_LINE.match(line):
        return line

    tagged = TAGGED_LINE.match(line)

    def addr(m):
        v = int(m.group(2), 16)
        if not (ADDR_LO <= v < ADDR_HI):
            return m.group(0)
        return "<A>|%d" % (v & 0x3F) if tagged else "<A>"

    return HEX.sub(addr, line)


def paths(lines):
    """The path of each line: the headers above it (a line ending in ':'
    at a smaller indentation) and the line itself."""
    out = []
    stack = []  # (indent, header)
    for line in lines:
        s = line.strip()
        ind = len(line) - len(line.lstrip(" "))
        while stack and stack[-1][0] >= ind:
            stack.pop()
        out.append("/".join([h for _, h in stack] + [s]))
        if s.endswith(":") and s:
            stack.append((ind, s[:-1]))
    return out


def load_rules(path):
    rules = []
    with open(path) as f:
        for n, line in enumerate(f, 1):
            s = line.strip()
            if not s or s.startswith("#"):
                continue
            parts = s.split(None, 2)
            if len(parts) != 3 or parts[1] not in "-+":
                raise ValueError("%s:%d: want '<id> <-|+> <regex>'" % (path, n))
            rules.append((parts[0], parts[1], re.compile(parts[2])))
    return rules


def compare(mesa_lines, mine_lines, rules):
    """(explained [(side, path, id)], unexplained [(side, path)], stale ids)"""
    a = [normalize(l) for l in mesa_lines]
    b = [normalize(l) for l in mine_lines]
    pa, pb = paths(a), paths(b)
    explained, unexplained, used = [], [], set()
    sm = difflib.SequenceMatcher(None, a, b, autojunk=False)
    for tag, i1, i2, j1, j2 in sm.get_opcodes():
        if tag == "equal":
            continue
        for side, ps in (("-", pa[i1:i2]), ("+", pb[j1:j2])):
            for p in ps:
                if not p.split("/")[-1]:
                    continue  # a blank line
                hit = next((r for r in rules if r[1] == side and r[2].search(p)), None)
                if hit:
                    used.add(hit[0])
                    explained.append((side, p, hit[0]))
                else:
                    unexplained.append((side, p))
    stale = sorted({r[0] for r in rules} - used)
    return explained, unexplained, stale


def main(argv):
    if argv[1:] == ["--selftest"]:
        return selftest()
    if len(argv) != 4:
        print(__doc__.strip().splitlines()[2].strip(), file=sys.stderr)
        return 2
    try:
        with open(argv[1]) as f:
            mesa = f.readlines()
        with open(argv[2]) as f:
            mine = f.readlines()
        rules = load_rules(argv[3])
    except (OSError, ValueError) as e:
        print("tri_ref: %s" % e)
        return 2
    if not mesa or not mine:
        print("tri_ref: an empty trace (%s: %d lines, %s: %d lines)" % (argv[1], len(mesa), argv[2], len(mine)))
        return 2
    explained, unexplained, stale = compare(mesa, mine, rules)
    print("tri_ref: %d Mesa lines, %d pf_tri lines" % (len(mesa), len(mine)))
    for side, p, rid in explained:
        print("  explained %-10s %s %s" % (rid, side, p))
    for side, p in unexplained:
        print("  UNEXPLAINED %s %s" % (side, p))
    for rid in stale:
        print("  STALE rule %s explained nothing" % rid)
    if unexplained or stale:
        print("tri_ref: FAIL (%d unexplained, %d stale rules)" % (len(unexplained), len(stale)))
        return 1
    print("tri_ref: PASS (%d differences, each explained)" % len(explained))
    return 0


def selftest():
    mesa = [
        "Job Header (f7fe3340):\n",
        "  Index: 1\n",
        "Parameters:\n",
        "  Tiler: 0xf7fe3500\n",
        "  Has ZS CRC Extension: true\n",
        "Payload:\n",
        "  Framebuffer: 0xf7fe3003\n",
        "    Color 0: 0xffff0000\n",
    ]
    mine = [
        "Job Header (f7fe3640):\n",
        "  Index: 1\n",
        "Parameters:\n",
        "  Tiler: 0xf7fe3580\n",
        "  Has ZS CRC Extension: false\n",
        "Payload:\n",
        "  Framebuffer: 0xf7fe37c1\n",
        "    Color 0: 0xffff0000\n",
    ]
    rules = [
        ("crc", "-", re.compile(r"^Parameters/Has ZS CRC Extension: true$")),
        ("crc", "+", re.compile(r"^Parameters/Has ZS CRC Extension: false$")),
        ("tag", "-", re.compile(r"^Payload/Framebuffer: <A>\|3$")),
        ("tag", "+", re.compile(r"^Payload/Framebuffer: <A>\|1$")),
    ]
    ok = True
    e, u, s = compare(mesa, mine, rules)
    # Addresses alone differ on the header and Tiler lines; the colour
    # line is not an address.
    ok &= not u and not s and len(e) == 4
    e, u, s = compare(mesa, mine, rules[:2] + [("stale", "-", re.compile("nothing"))])
    ok &= len(u) == 2 and s == ["stale"]
    mine2 = mine[:7] + ["    Color 0: 0xfffe0000\n"]
    e, u, s = compare(mesa, mine2, rules)
    ok &= u == [("-", "Payload/Color 0: 0xffff0000"), ("+", "Payload/Color 0: 0xfffe0000")]
    print("tri_ref selftest: %s" % ("PASS" if ok else "FAIL"))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
