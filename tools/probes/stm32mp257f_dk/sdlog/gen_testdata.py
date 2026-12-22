#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""gen_testdata.py - a DK-shaped boot card and console rings for MP2_SDLOG=1.

    python3 -I gen_testdata.py OUTDIR RING-SIZE CONSOLE-TEXT STALE-TEXT

Writes into OUTDIR (tools/board_stm32mp2_selftest.sh runs it in its scratch
directory; nothing of it is kept in the tree):

  card.img   the whole card as a sparse file of the DK card's size, 124735488
             sectors: a protective MBR, the primary GPT and its entries, the
             backup entries and header at the end. The partitions carry the
             labels of the DK's card (fsbla1 .. userfs, #1281) in its order;
             their start sectors are this fixture's, not read from a board,
             except for what dk-blind-facts measured: the last partition
             (userfs) ends at sector 10065886, and the sectors from 10065887 to
             124735454 (the backup GPT's entries begin after them) are free.
  gpt.bin    the card's first 34 sectors, what the runner reads with dd.
  ring-*.bin RING-SIZE bytes each (CONFIG_YAKOGL_RAMLOG_SIZE: the 32-byte
             header included), laid out as driver/zephyr/lib/board/common/
             ramlog.c keeps the ring in RAM, the bytes sdlog-writer copies to
             the card (ramlog/README.md "Format"):
               ok        CONSOLE-TEXT whole
               noend     CONSOLE-TEXT without its last line (the image's end)
               stale     STALE-TEXT: an earlier run's ring left on the card
               truncated CONSOLE-TEXT in a ring whose header claims 1024 data
                         bytes more than RING-SIZE holds (ramlog_decode.py
                         exit 4)
"""
import struct
import sys
import uuid
import zlib

SECTOR = 512
DISK = 124735488                 # the DK card's sectors (dk-blind-facts)
N_ENTRIES, ENTRY_SIZE = 128, 128
ESEC = N_ENTRIES * ENTRY_SIZE // SECTOR
FIRST_USABLE = 2 + ESEC          # 34
LAST_USABLE = DISK - 1 - ESEC - 1   # 124735454, as measured
LINUX_FS = uuid.UUID("0fc63daf-8483-4772-8e79-3d69d8477de4")
# (label, start, last): the DK card's labels in its order; starts are the
# fixture's, userfs's last sector the measured one
PARTS = [
    ("fsbla1", 34, 545),
    ("fsbla2", 546, 1057),
    ("metadata1", 1058, 2081),
    ("metadata2", 2082, 3105),
    ("fip-a", 3106, 11297),
    ("fip-b", 11298, 19489),
    ("u-boot-env", 19490, 20513),
    ("bootfs", 20514, 151585),
    ("vendorfs", 151586, 184353),
    ("rootfs", 184354, 8572961),
    ("userfs", 8572962, 10065886),
]


def entries():
    out = bytearray()
    for i, (name, lo, hi) in enumerate(PARTS):
        e = struct.pack("<16s16sQQQ", LINUX_FS.bytes_le, uuid.UUID(int=i + 1).bytes_le, lo, hi, 0)
        out += e + name.encode("utf-16-le").ljust(72, b"\0")
    return bytes(out.ljust(N_ENTRIES * ENTRY_SIZE, b"\0"))


def header(my_lba, alt_lba, entry_lba, ents):
    def pack(crc):
        return struct.pack("<8sIIIIQQQQ16sQIII", b"EFI PART", 0x00010000, 92, crc, 0,
                           my_lba, alt_lba, FIRST_USABLE, LAST_USABLE,
                           uuid.UUID(int=0xD15C).bytes_le, entry_lba, N_ENTRIES, ENTRY_SIZE,
                           zlib.crc32(ents) & 0xffffffff)
    return pack(zlib.crc32(pack(0)) & 0xffffffff).ljust(SECTOR, b"\0")


def mbr():
    m = bytearray(SECTOR)
    m[446:462] = struct.pack("<B3sB3sII", 0, b"\0\x02\0", 0xEE, b"\xff\xff\xff", 1,
                             min(DISK - 1, 0xffffffff))
    m[510:512] = b"\x55\xaa"
    return bytes(m)


def ring(text, size, claim=0):
    data = size - 32
    body = text[-data:] if len(text) > data else text
    return (struct.pack("<8I", 0x474C4B59, 1, data + claim, len(text), text.count(b"\n"), 0, 0, 0)
            + body.ljust(data, b"\0"))


def main(argv):
    if len(argv) != 5:
        sys.stderr.write(__doc__)
        return 2
    out, size = argv[1], int(argv[2], 0)
    text = open(argv[3], "rb").read()
    stale = open(argv[4], "rb").read()
    ents = entries()
    head = mbr() + header(1, DISK - 1, 2, ents) + ents
    with open(out + "/card.img", "wb") as f:
        f.truncate(DISK * SECTOR)
        f.write(head)
        f.seek((DISK - 1 - ESEC) * SECTOR)
        f.write(ents + header(DISK - 1, 1, DISK - 1 - ESEC, ents))
    open(out + "/gpt.bin", "wb").write(head)
    lines = text.rstrip(b"\n").split(b"\n")
    rings = {
        "ok": ring(text, size),
        "noend": ring(b"\n".join(lines[:-1]) + b"\n", size),
        "stale": ring(stale, size),
        "truncated": ring(text, size, claim=1024),
    }
    for name, blob in rings.items():
        assert len(blob) == size
        open("%s/ring-%s.bin" % (out, name), "wb").write(blob)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
