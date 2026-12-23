#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The Verdin iMX95 probes' verdict record, read back (vi95_record.h).

usage: vi95_record.py [--force] [--base ADDR] [FILE]
       vi95_record.py --board-script

A probe built with VI95_PROBE_RECORD (imx95_lvds_ids) keeps every line it
prints in DRAM that the board's Linux can map after the PSCI reset
(vi95_record.h says where and why there). This turns what was read back
into the probe's lines again.

--board-script prints the POSIX sh script that reads the record on the board,
as root (`sudo -n sh -s < script`; imx95_lvds_ids/README.md, "Read-back
without the console"). It needs devmem2 (the stock image's /usr/bin/devmem2;
CONFIG_STRICT_DEVMEM lets /dev/mem map the no-map reserve, not read(2) it). It
prints the /proc/iomem lines of 0x80000000-0x80ffffff as "# iomem: ..."
lines, then devmem2's output for the header's eight words and, when w0 is
the magic, for the text's words; its own remarks are "# vi95_record: ..."
lines, which the reader repeats on stderr as "vi95_record: board: ...".

FILE (default stdin) is any of:
- that script's output: devmem2's "Value at address 0xADDR (...): 0xVALUE"
  lines (or "Read at address ..."), the word at ADDR - base;
- words as `od -A n -t x4` prints them (8 hex digits each, w0 first);
- the area's raw bytes (it starts with the magic).

The lines go to stdout as the console printed them; what the record says
of itself goes to stderr, one "vi95_record: ..." line each. Exit 0 a whole
record (also one that did not reach its end: stderr says so); 3 no record
(no words, or w0 not the magic: never written, cleared, or lost in the
reset); 4 a broken record (a check failed; --force prints its text anyway);
2 usage or unreadable input.

The layout's numbers are read from vi95_record.h beside this file, so the
writer and this reader cannot disagree on them.
"""
import os
import re
import sys
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
HEADER_FILE = os.path.join(HERE, "vi95_record.h")
NAMES = ("PHYS", "SIZE", "MAGIC", "VERSION", "HEADER", "ENDED", "DROPPED", "CUT")
FLAG_TEXT = {
    "ENDED": None,
    "DROPPED": "a line did not fit the area and is not in the text",
    "CUT": "a line was longer than the writer's buffer: only its start is kept",
}

DEVMEM_RE = re.compile(r"(?:Value|Read) at address\s+0x([0-9a-fA-F]+)\s*\([^)]*\):\s*0x([0-9a-fA-F]+)")
WORDS_RE = re.compile(r"^\s*([0-9a-fA-F]{8}(?:\s+[0-9a-fA-F]{8})*)\s*$")


class Usage(Exception):
    pass


def layout():
    """The VI95_REC_* numbers of vi95_record.h."""
    k = {}
    with open(HEADER_FILE, encoding="utf-8") as f:
        for line in f:
            m = re.match(r"#define\s+VI95_REC_([A-Z]+)\s+(0x[0-9a-fA-F]+|[0-9]+)u?\b", line)
            if m and m.group(1) in NAMES:
                k[m.group(1)] = int(m.group(2), 0)
    missing = [n for n in NAMES if n not in k]
    if missing:
        raise Usage("%s lacks VI95_REC_%s" % (HEADER_FILE, ", VI95_REC_".join(missing)))
    return k


def board_script(k):
    """The board-side reader (POSIX sh, devmem2, sed; run as root)."""
    last = k["PHYS"] + k["SIZE"] - 1
    return """#!/bin/sh
# The Verdin iMX95 probes' verdict record, read on the board as root
# (made by tools/probes/verdin_imx95/common/vi95_record.py --board-script;
# its output is that script's input). Reads only.
set -u
b=0x%(phys)x
max=%(max)d
command -v devmem2 >/dev/null 2>&1 || { echo "# vi95_record: no devmem2 on this board"; exit 3; }
sed -n 's/^\\( *80[0-9a-f]\\{6\\}-[0-9a-f]* : .*\\)$/# iomem: \\1/p' "${VI95_IOMEM:-/proc/iomem}"
echo "# vi95_record: base 0x%(phys)x..0x%(last)x"
rd() { devmem2 "$(printf '0x%%x' $((b + $1)))" w; }
val() { printf '%%s\\n' "$1" | sed -n 's/^.*at address .*: 0x\\([0-9a-fA-F]*\\)$/\\1/p'; }
i=0
while [ "$i" -lt %(hw)d ]; do
    o=$(rd $((4 * i))) || { echo "# vi95_record: devmem2 failed at word $i"; exit 3; }
    printf '%%s\\n' "$o"
    [ "$i" = 0 ] && w0=$(val "$o")
    [ "$i" = 2 ] && len=$(val "$o")
    i=$((i + 1))
done
case "${w0:-}" in
%(magic)s) ;;
*) echo "# vi95_record: w0 is '${w0:-}', not the magic: no record"; exit 0 ;;
esac
n=$(((0x${len:-0} + 3) / 4 + %(hw)d))
[ "$n" -le "$max" ] || n=$max
while [ "$i" -lt "$n" ]; do
    o=$(rd $((4 * i))) || { echo "# vi95_record: devmem2 failed at word $i"; exit 3; }
    printf '%%s\\n' "$o"
    i=$((i + 1))
done
echo "# vi95_record: end, $n words"
""" % {
        "phys": k["PHYS"],
        "last": last,
        "max": k["SIZE"] // 4,
        "hw": k["HEADER"] // 4,
        "magic": " | ".join(sorted({"%08x" % k["MAGIC"], "%08X" % k["MAGIC"]})),
    }


def words_of(data, k, base):
    """The record's words from the input, and the board script's remarks
    (its iomem lines, then its own '# vi95_record: ' lines)."""
    magic = k["MAGIC"].to_bytes(4, "little")
    if data[:4] == magic:
        n = len(data) // 4
        return [int.from_bytes(data[4 * i:4 * i + 4], "little") for i in range(n)], [], []
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        raise Usage("the input is neither the area's bytes (no magic at its start) nor text")
    iomem = [l[len("# iomem: "):] for l in text.splitlines() if l.startswith("# iomem: ")]
    said = [l[len("# vi95_record: "):] for l in text.splitlines() if l.startswith("# vi95_record: ")]
    at = {}
    for m in DEVMEM_RE.finditer(text):
        a, v = int(m.group(1), 16), int(m.group(2), 16)
        if a < base or a >= base + k["SIZE"] or (a - base) % 4:
            raise Usage("devmem2 read 0x%x, outside the record at 0x%x" % (a, base))
        at[(a - base) // 4] = v & 0xFFFFFFFF
    if at:
        w = []
        while len(w) in at:
            w.append(at[len(w)])
        return w, iomem, said
    w = []
    for line in text.splitlines():
        m = WORDS_RE.match(line)
        if m:
            w += [int(t, 16) for t in m.group(1).split()]
    return w, iomem, said


def iomem_notes(iomem, base):
    """What /proc/iomem says of the record's address."""
    notes = []
    for line in iomem:
        m = re.match(r"\s*([0-9a-fA-F]+)-([0-9a-fA-F]+) : (.*)$", line)
        if not m or not int(m.group(1), 16) <= base <= int(m.group(2), 16):
            continue
        what = m.group(3).strip()
        if what == "System RAM":
            notes.append("/proc/iomem: 0x%x is System RAM (%s): this Linux uses it, the record "
                         "may be overwritten and STRICT_DEVMEM refuses it" % (base, line.strip()))
        else:
            notes.append("/proc/iomem: 0x%x is in '%s' (%s)" % (base, what, line.strip()))
    return notes


def decode(words, k):
    """(text bytes, notes, exit code) of a record's words."""
    hw = k["HEADER"] // 4
    if not words:
        return b"", ["no words read: no record"], 3
    if words[0] != k["MAGIC"]:
        return b"", ["w0 0x%08x is not the magic 0x%08x: no record (never written, cleared, "
                     "or lost in the reset)" % (words[0], k["MAGIC"])], 3
    if len(words) < hw:
        return b"", ["%d words, the header is %d: the read was cut" % (len(words), hw)], 4
    w0, w1, length, lines, stamp, tcrc, hcrc = words[:7]
    raw = b"".join(x.to_bytes(4, "little") for x in words)
    notes, bad = [], []
    version, flags = w1 & 0xFFFF, w1 >> 16
    if zlib.crc32(raw[:24]) != hcrc:
        bad.append("the header's CRC 0x%08x is not its words' 0x%08x (a reset between two "
                   "of its writes, or the words changed)" % (hcrc, zlib.crc32(raw[:24])))
    if version != k["VERSION"]:
        bad.append("version %d, this reader knows %d" % (version, k["VERSION"]))
    room = k["SIZE"] - k["HEADER"]
    if length > room:
        bad.append("text length %d, more than the area's %d" % (length, room))
        length = room
    text = raw[k["HEADER"]:k["HEADER"] + length]
    if len(text) < length:
        bad.append("text length %d, %d bytes read" % (length, len(text)))
    elif zlib.crc32(text) != tcrc:
        bad.append("the text's CRC 0x%08x is not its bytes' 0x%08x" % (tcrc, zlib.crc32(text)))
    if not bad and text.count(b"\n") != lines:
        bad.append("%d lines in the header, %d in the text" % (lines, text.count(b"\n")))
    notes.append("version %d, stamp 0x%08x, %d lines, %d bytes, flags 0x%x" %
                 (version, stamp, lines, length, flags))
    notes.append("ended: the probe reached its reset" if flags & k["ENDED"] else
                 "NOT ended: the record stops before the probe's end (a hang, a fault or "
                 "the watchdog's reset)")
    for name, why in FLAG_TEXT.items():
        if why and flags & k[name]:
            notes.append(why)
    unknown = flags & ~(k["ENDED"] | k["DROPPED"] | k["CUT"])
    if unknown:
        notes.append("unknown flags 0x%x" % unknown)
    return text, notes + ["BROKEN: " + b for b in bad], 4 if bad else 0


def main(argv):
    force = False
    base = None
    path = None
    args = list(argv)
    while args:
        a = args.pop(0)
        if a == "--board-script":
            if args or force or base is not None or path:
                raise Usage("--board-script takes nothing else")
            sys.stdout.write(board_script(layout()))
            return 0
        if a == "--force":
            force = True
        elif a == "--base":
            if not args:
                raise Usage("--base needs an address")
            base = int(args.pop(0), 0)
        elif a.startswith("-") and a != "-":
            raise Usage("unknown option %s" % a)
        elif path is None:
            path = a
        else:
            raise Usage("one FILE")
    k = layout()
    base = k["PHYS"] if base is None else base
    try:
        if path in (None, "-"):
            data = sys.stdin.buffer.read()
        else:
            with open(path, "rb") as f:
                data = f.read()
    except OSError as e:
        raise Usage("cannot read %s: %s" % (path, e.strerror))
    words, iomem, said = words_of(data, k, base)
    text, notes, rc = decode(words, k)
    for n in ["board: " + x for x in said] + iomem_notes(iomem, base) + notes:
        print("vi95_record: " + n, file=sys.stderr)
    if rc == 0 or (rc == 4 and force):
        sys.stdout.write(text.decode("utf-8", errors="replace"))
    return rc


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except Usage as e:
        print("vi95_record: %s" % e, file=sys.stderr)
        print(__doc__.split("\n\n")[1], file=sys.stderr)
        sys.exit(2)
