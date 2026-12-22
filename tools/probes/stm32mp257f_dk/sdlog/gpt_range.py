#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""gpt_range.py - is a sector range of the DK's boot card free space?

    python3 -I gpt_range.py GPT-FILE DISK-SECTORS START COUNT

GPT-FILE is the head of the whole card as tools/board-stm32mp2.sh reads it
with dd over ssh (MP2_SDLOG=1): at least the protective MBR, the primary GPT
header (LBA 1) and its partition entries. DISK-SECTORS is the card's size in
512-byte sectors (/sys/block/<disk>/size). START and COUNT are the console
ring's range on the card (CONFIG_YAKOGL_STM32MP2_SDLOG_SECTOR, and
CONFIG_YAKOGL_RAMLOG_SIZE rounded up to whole sectors).

The range is accepted only when all of this holds, else it is refused:
  - the header is a GPT header ("EFI PART", its CRC32 checks, my_lba 1,
    512-byte sectors) and the entries' CRC32 checks;
  - the backup header is the disk's last sector (alternate_lba =
    DISK-SECTORS - 1): a header of another disk, or a card whose size is not
    the one the table was written for, is refused;
  - the range lies within first_usable_lba .. last_usable_lba, so it is
    neither the primary GPT (MBR, header, entries) nor the backup GPT (its
    entries and header after last_usable_lba);
  - it overlaps no partition (every entry with a non-zero type GUID).

Prints one line, "ok: ..." (exit 0) or "refused: ..." (exit 3); exit 2 for
usage or an unreadable file. It reads files only: the runner does the dd.
"""
import struct
import sys
import zlib

SECTOR = 512


def refuse(why):
    print("refused: " + why)
    return 3


def check(blob, disk, start, count):
    if count < 1 or start < 0:
        return refuse("an empty or negative range (start %d, count %d)" % (start, count))
    end = start + count - 1
    if len(blob) < 2 * SECTOR:
        return refuse("the card's head is %d bytes, too short for a GPT header" % len(blob))
    hdr = blob[SECTOR:2 * SECTOR]
    if hdr[:8] != b"EFI PART":
        return refuse("no GPT header at LBA 1 of the card (no 'EFI PART')")
    hsize, hcrc = struct.unpack_from("<II", hdr, 12)
    if hsize < 92 or hsize > SECTOR:
        return refuse("the GPT header size %d is not 92..512" % hsize)
    h = bytearray(hdr[:hsize])
    h[16:20] = b"\0\0\0\0"
    if zlib.crc32(bytes(h)) & 0xffffffff != hcrc:
        return refuse("the GPT header's CRC32 does not check")
    my_lba, alt_lba, first_usable, last_usable = struct.unpack_from("<QQQQ", hdr, 24)
    entry_lba, n_entries, entry_size, entries_crc = struct.unpack_from("<QIII", hdr, 72)
    if my_lba != 1:
        return refuse("the GPT header at LBA 1 says it is at LBA %d" % my_lba)
    if alt_lba != disk - 1:
        return refuse("the backup GPT header is at LBA %d, not the card's last sector %d "
                      "(DISK-SECTORS %d): not this card's table" % (alt_lba, disk - 1, disk))
    if entry_size < 128 or entry_size % 8:
        return refuse("the GPT entry size %d is not a multiple of 8 from 128" % entry_size)
    elo = entry_lba * SECTOR
    ehi = elo + n_entries * entry_size
    if len(blob) < ehi:
        return refuse("the card's head (%d bytes) ends before the GPT entries' end (%d bytes)"
                      % (len(blob), ehi))
    entries = blob[elo:ehi]
    if zlib.crc32(entries) & 0xffffffff != entries_crc:
        return refuse("the GPT entries' CRC32 does not check")
    esec = (n_entries * entry_size + SECTOR - 1) // SECTOR
    if not (entry_lba + esec - 1 < first_usable <= last_usable < alt_lba - esec):
        return refuse("the GPT's usable sectors %d..%d do not lie between the primary entries "
                      "and the backup entries" % (first_usable, last_usable))
    if start < first_usable:
        return refuse("the range %d..%d overlaps the primary GPT (sectors 0..%d)"
                      % (start, end, first_usable - 1))
    if end > last_usable:
        return refuse("the range %d..%d overlaps the backup GPT (sectors %d..%d)%s"
                      % (start, end, last_usable + 1, disk - 1,
                         " and ends past the card's %d sectors" % disk if end >= disk else ""))
    last_end = first_usable - 1
    for i in range(n_entries):
        e = entries[i * entry_size:(i + 1) * entry_size]
        if e[:16] == bytes(16):
            continue
        plo, phi = struct.unpack_from("<QQ", e, 32)
        name = e[56:128].decode("utf-16-le", "replace").split("\0", 1)[0]
        if plo <= end and start <= phi:
            return refuse("the range %d..%d overlaps partition %d '%s' (sectors %d..%d)"
                          % (start, end, i + 1, name, plo, phi))
        last_end = max(last_end, phi)
    print("ok: sectors %d..%d are free: in no partition (the last one ends at %d), "
          "inside the usable sectors %d..%d, before the backup GPT at %d"
          % (start, end, last_end, first_usable, last_usable, last_usable + 1))
    return 0


def main(argv):
    if len(argv) != 5 or argv[1] in ("-h", "--help"):
        sys.stderr.write(__doc__)
        return 2
    try:
        disk, start, count = int(argv[2]), int(argv[3]), int(argv[4])
    except ValueError:
        sys.stderr.write("gpt_range: DISK-SECTORS, START and COUNT are decimal numbers\n")
        return 2
    try:
        with open(argv[1], "rb") as f:
            blob = f.read()
    except OSError as e:
        sys.stderr.write("gpt_range: %s\n" % e)
        return 2
    return check(blob, disk, start, count)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
