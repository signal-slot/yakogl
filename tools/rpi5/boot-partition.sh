#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# boot-partition.sh - assemble a Raspberry Pi 5 boot partition from the
# repository: our config.txt, our image and the pinned firmware files, on
# nothing else (not a stock Pi OS card). Host only: it writes a directory and
# optionally a FAT image FILE, never a block device.
#
# usage: tools/rpi5/boot-partition.sh [options] <zephyr.bin>
#   --out DIR          the boot partition's directory (default: $TMPDIR/rpi5-boot)
#   --firmware DIR     a directory holding the pinned firmware files
#   --fetch DIR        or: download the pinned files into DIR (HTTPS, from
#                      raspberrypi/firmware at the commit of firmware.pin)
#   --kernel NAME      the image's name on the partition (default zephyr.bin);
#                      config.txt's kernel= names it (the Pi 5's own default,
#                      kernel_2712.img, is never ours)
#   --fat FILE         also write a FAT32 image of the directory (mkfs.vfat and
#                      mtools needed); FILE must not be under /dev
#   --fat-size-mib N   that image's size (default 128, at least 64)
#   --pin FILE         another pin file (the selftest's stub)
#
# The partition holds: config.txt (tools/rpi5/boot-config.sh: the lines
# board.sh writes into tryboot.txt), the image as --kernel, and the pinned
# files (bcm2712-rpi-5-b.dtb). Each firmware file's sha256 is checked against
# the pin before anything is written. The image must carry the arm64 Image
# header (ARM\x64 at offset 56), as the firmware loads it at 0x200000.
# Nothing here has run on a board (docs/standalone-boot.md: untested).
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/rpi5/boot-config.sh
. "$HERE/boot-config.sh"

die() { echo "boot-partition.sh: $*" >&2; exit 1; }

out=${TMPDIR:-/var/tmp}/rpi5-boot
fw= fetch= kernel=zephyr.bin fat= fat_mib=128 pin=$HERE/firmware.pin img=
while [ $# -gt 0 ]; do
    case $1 in
        --out) out=${2:?}; shift 2 ;;
        --firmware) fw=${2:?}; shift 2 ;;
        --fetch) fetch=${2:?}; shift 2 ;;
        --kernel) kernel=${2:?}; shift 2 ;;
        --fat) fat=${2:?}; shift 2 ;;
        --fat-size-mib) fat_mib=${2:?}; shift 2 ;;
        --pin) pin=${2:?}; shift 2 ;;
        -h | --help) sed -n '5,27p' "$0"; exit 0 ;;
        -*) die "unknown option $1" ;;
        *) [ -z "$img" ] || die "one image only"; img=$1; shift ;;
    esac
done
[ -n "$img" ] || die "no image given (usage: boot-partition.sh [options] <zephyr.bin>)"
[ -f "$img" ] || die "$img is not a file"
[[ $kernel =~ ^[A-Za-z0-9._-]+$ ]] || die "--kernel '$kernel': a plain file name only"
[ "$kernel" != kernel_2712.img ] || die "--kernel kernel_2712.img is the Pi 5's stock kernel name; use ours"
[[ $fat_mib =~ ^[0-9]+$ ]] && [ "$fat_mib" -ge 64 ] || die "--fat-size-mib must be an integer of at least 64"
[ -f "$pin" ] || die "pin file $pin missing"
case $out in /dev/* | /dev) die "--out under /dev: this script never writes a device" ;; esac
case $fat in /dev/* | /dev) die "--fat under /dev: this script never writes a device" ;; esac
if [ -n "$fat" ]; then [ ! -b "$fat" ] || die "--fat is a block device"; fi

# the image header: "ARM\x64" at byte 56 of an arm64 Image
magic=$(dd if="$img" bs=1 skip=56 count=4 2>/dev/null | od -An -tx1 | tr -d ' \n')
[ "$magic" = 41524d64 ] ||
    die "$img has no arm64 Image header (ARM\\x64 at offset 56): the firmware would not start it"

# the pin: file lines "file <sha256> <name>"
commit=$(awk '$1=="commit"{print $2}' "$pin")
[ -n "$commit" ] || die "$pin has no commit line"
mapfile -t pins < <(awk '$1=="file"{print $2 "  " $3}' "$pin")
[ ${#pins[@]} -gt 0 ] || die "$pin pins no file"

if [ -n "$fetch" ]; then
    command -v curl >/dev/null || die "--fetch needs curl"
    mkdir -p "$fetch"
    for p in "${pins[@]}"; do
        name=${p#*  }
        curl -fsSL --max-time 300 -o "$fetch/$name" \
            "https://raw.githubusercontent.com/raspberrypi/firmware/$commit/boot/$name" ||
            die "fetching $name at $commit failed"
    done
    fw=$fetch
fi
[ -n "$fw" ] || die "no firmware: give --firmware DIR (the pinned files) or --fetch DIR"
[ -d "$fw" ] || die "--firmware $fw is not a directory"
for p in "${pins[@]}"; do
    name=${p#*  }
    [ -f "$fw/$name" ] || die "firmware file $name missing from $fw"
    got=$(sha256sum "$fw/$name" | cut -d' ' -f1)
    [ "$got" = "${p%%  *}" ] || die "$name: sha256 $got, the pin ($commit) says ${p%%  *}"
done

# a fresh directory: never into one that holds something
if [ -e "$out" ]; then
    [ -d "$out" ] && [ -z "$(ls -A "$out")" ] || die "--out $out exists and is not an empty directory"
fi
mkdir -p "$out"
rpi_boot_config pi5 "$kernel" >"$out/config.txt"
cp "$img" "$out/$kernel"
for p in "${pins[@]}"; do
    name=${p#*  }
    cp "$fw/$name" "$out/$name"
done
echo "boot-partition.sh: $out: config.txt, $kernel, $(printf '%s ' "${pins[@]#*  }")(firmware $commit)"

if [ -n "$fat" ]; then
    command -v mkfs.vfat >/dev/null && command -v mcopy >/dev/null ||
        die "--fat needs mkfs.vfat and mtools (mcopy)"
    [ ! -e "$fat" ] || [ -f "$fat" ] || die "--fat $fat exists and is not a regular file"
    rm -f "$fat"
    truncate -s "${fat_mib}M" "$fat"
    mkfs.vfat -F 32 -n BOOT "$fat" >/dev/null
    (cd "$out" && mcopy -i "$fat" -s -p ./* ::/) || die "copying into $fat failed"
    echo "boot-partition.sh: FAT32 image $fat (${fat_mib} MiB)"
fi
