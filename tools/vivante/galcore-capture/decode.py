#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
"""Print what galcore_capture.c copied: one line per state write.

usage: decode.py <capture dir> [--commit N]...

    ==== commit 12 sub 0 piece 0: 34 words, core 0 engine 0 ====
    0x0380c GL_FLUSH_CACHE 0x00000c23
    STALL        0x48000000 0x00000705

A state write is its address, its name and its value; a register the tables
do not know has its address as its name, and a value the front end converts
from fixed point ends in FIXP. Every other command is the line
../cs_decode.py prints, whose tables and packet lengths this uses; the names
come from driver/src/vivante/hw.

The programs saved with GALCORE_CAPTURE_CODE follow their commit, a line per
instruction, its four words first:

    ==== commit 12 vertex program at 0x581b6400: 14 instructions ====
      0  0x0f811018 0x39001f20 0x00000000 0x00000000  ...

With YAKOGL_TOOLS naming a yakogl-tools binary (cargo build -p yakogl-tools),
its etna-dis gives the text after the words; without, the words stand alone.

Exit 1, after printing what there is, when the capture is not whole: an error
the library noted, a file that does not hold what the index says, a command
cut off at a piece's end, a command of unknown length (what follows it may be
misread), or no piece at all.
"""
import argparse
import os
import struct
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))
import cs_decode  # noqa: E402

HW = os.path.join(HERE, "..", "..", "..", "driver", "src", "vivante", "hw")


def read_index(path):
    """(pieces, programs, errors): the `piece` and `program` lines as dicts,
    the `error` lines."""
    pieces, programs, errors = [], [], []
    with open(path, encoding="utf-8") as f:
        for line in f:
            kind, _, rest = line.rstrip("\n").partition(" ")
            if kind == "error":
                errors.append(rest)
            elif kind == "piece":
                w = rest.split()
                pieces.append({k: int(v, 0) for k, v in zip(w[::2], w[1::2])})
            elif kind == "program":
                w = rest.split()
                programs.append({k: v if k == "stage" else int(v, 0) for k, v in zip(w[::2], w[1::2])})
    return pieces, programs, errors


def blocks(data):
    """The length-prefixed blocks of a commit file; a short one as it is."""
    out, off = [], 0
    while off + 4 <= len(data):
        (length,) = struct.unpack_from("<I", data, off)
        out.append(data[off + 4:off + 4 + length])
        off += 4 + length
    return out


def lines(words, regs):
    """(text lines, what is wrong with the stream)."""
    out, wrong, i = [], [], 0
    while i < len(words):
        w = words[i]
        op = w >> 27
        if op == 0x01:
            count = (w >> 16) & 0x3ff or 0x400
            fixp = " FIXP" if w & (1 << 26) else ""
            for j, v in enumerate(words[i + 1:i + 1 + count]):
                addr = (w & 0xffff) * 4 + j * 4
                out.append("0x%05x %s 0x%08x%s" % (addr, regs.name(addr), v, fixp))
            size = 1 + count
            if i + size > len(words):
                wrong.append("its last command is cut off")
            i += size + size % 2
            continue
        size = 2 if op == 0x09 else cs_decode.PACKET_WORDS.get(op, 1)
        name = cs_decode.OPCODES.get(op)
        if name is None:
            name = "OP_0x%02x" % op
            wrong.append("word %d: 0x%08x is a command of unknown length" % (i, w))
        out.append(cs_decode.decode_packet(op, name, words[i:i + size]))
        if i + size > len(words):
            wrong.append("its last command is cut off")
        # the front end reads pairs: a one-word command has a pad after it
        i += size + size % 2
    return out, wrong


def disassemble(tool, words):
    """One instruction's text. One at a time: etna-dis ends at the first it
    does not know, and NXP's compiler may use some that ours does not."""
    p = subprocess.run([tool, "etna-dis", "--hex", " ".join("0x%08x" % w for w in words)],
                       capture_output=True, text=True)
    _, found, text = p.stdout.partition("] ")
    return text.strip() if p.returncode == 0 and found else "(etna-dis does not know it)"


def program_lines(words, tool):
    out = []
    for i in range(0, len(words), 4):
        line = "%3d  %s" % (i // 4, " ".join("0x%08x" % w for w in words[i:i + 4]))
        out.append(line + ("  " + disassemble(tool, words[i:i + 4]) if tool else ""))
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("dir")
    ap.add_argument("--commit", type=int, action="append", help="only this commit (may be repeated)")
    args = ap.parse_args()

    regs = cs_decode.Regs(*(os.path.join(HW, n) for n in ("state_3d.xml.h", "state.xml.h", "state_blt.xml.h")))
    tool = os.environ.get("YAKOGL_TOOLS")
    pieces, programs, bad = read_index(os.path.join(args.dir, "index.txt"))
    if args.commit:
        pieces = [p for p in pieces if p["commit"] in args.commit]
    if not pieces:
        bad.append("no piece in the index")
    for commit in sorted({p["commit"] for p in pieces}):
        mine = [p for p in pieces if p["commit"] == commit]
        with open(os.path.join(args.dir, "commit-%06d.cs" % commit), "rb") as f:
            data = blocks(f.read())
        if [p["words"] * 4 for p in mine] != [len(b) for b in data]:
            bad.append("commit %d: the file does not hold the index's pieces" % commit)
        for p, block in zip(mine, data):
            print("==== commit %(commit)d sub %(sub)d piece %(piece)d: %(words)d words, "
                  "core %(core)d engine %(engine)d ====" % p)
            out, wrong = lines(struct.unpack("<%dI" % (len(block) // 4), block[:len(block) // 4 * 4]), regs)
            print("\n".join(out))
            bad += ["commit %d sub %d piece %d: %s" % (p["commit"], p["sub"], p["piece"], x) for x in wrong]
        for p in (p for p in programs if p["commit"] == commit):
            print("==== commit %(commit)d %(stage)s program at 0x%(gpu)08x: %(instructions)d instructions ====" % p)
            name = "commit-%(commit)06d.%(stage)s-0x%(gpu)08x-%(instructions)d.bin" % p
            with open(os.path.join(args.dir, name), "rb") as f:
                data = f.read()
            if len(data) != p["instructions"] * 16:
                bad.append("%s: not the length the index says" % name)
            words = struct.unpack("<%dI" % (len(data) // 16 * 4), data[:len(data) // 16 * 16])
            print("\n".join(program_lines(words, tool)))
    for b in bad:
        print("decode.py: " + b, file=sys.stderr)
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
