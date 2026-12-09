#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# boot-partition.sh - assemble a Raspberry Pi 5 boot partition from the
# repository: the pinned firmware files, our config.txt, and a zephyr.bin.
# Host only. It writes a directory, and optionally a FAT image file; never a
# block device. docs/standalone-boot.md ("Raspberry Pi 5") says what it is for.
#
#   tools/rpi5/boot-partition.sh [options] <zephyr.bin>
#     --out DIR         the partition's directory (default $TMPDIR/pi5-boot)
#     --image FILE      also write a FAT32 image of it (needs mkfs.vfat and
#                       mtools); FILE must be a regular file path, not a device
#     --size-mib N      the FAT image's size (default 512)
#     --kernel NAME     the image's name on the partition (default zephyr.bin)
#     --firmware-dir D  boot/ of a raspberrypi/firmware checkout at the pinned
#                       commit; without it the files are fetched from
#                       raw.githubusercontent.com into $TMPDIR
#     --pins FILE       the sha256 list (default tools/rpi5/firmware.sha256)
#
# Every firmware file is checked against the pins before it is copied; a
# mismatch or a missing file stops the script before anything is written.
# The partition holds: config.txt, <kernel>, bcm2712-rpi-5-b.dtb, overlays/.
# The pins name the firmware commit they were taken from.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/rpi5/pi5-config.sh
. "$HERE/pi5-config.sh"

die() { echo "boot-partition.sh: $*" >&2; exit 1; }

OUT= IMAGE= SIZE=512 KERNEL=zephyr.bin FWDIR= PINS=$HERE/firmware.sha256 BIN=
while [ $# -gt 0 ]; do
    case $1 in
    --out) OUT=${2:?}; shift 2 ;;
    --image) IMAGE=${2:?}; shift 2 ;;
    --size-mib) SIZE=${2:?}; shift 2 ;;
    --kernel) KERNEL=${2:?}; shift 2 ;;
    --firmware-dir) FWDIR=${2:?}; shift 2 ;;
    --pins) PINS=${2:?}; shift 2 ;;
    -*) die "unknown option $1" ;;
    *) [ -z "$BIN" ] || die "one image only"; BIN=$1; shift ;;
    esac
done
[ -n "$BIN" ] || die "usage: boot-partition.sh [options] <zephyr.bin>"
[ -f "$BIN" ] || die "$BIN is not a file"
case $KERNEL in
    */* | "" | .*) die "--kernel '$KERNEL': a plain file name" ;;
esac
[ -f "$PINS" ] || die "no pins file $PINS"
if [ -n "$IMAGE" ]; then
    [ ! -b "$IMAGE" ] || die "$IMAGE is a block device: this script never writes one"
    [ ! -e "$IMAGE" ] || [ -f "$IMAGE" ] || die "$IMAGE exists and is not a regular file"
    case $SIZE in '' | *[!0-9]*) die "--size-mib '$SIZE'" ;; esac
    command -v mkfs.vfat >/dev/null || die "--image needs mkfs.vfat (dosfstools)"
    command -v mcopy >/dev/null || die "--image needs mtools (mcopy, mmd)"
fi
OUT=${OUT:-${TMPDIR:-.}/pi5-boot}
case $OUT in /dev/*) die "--out $OUT is under /dev" ;; esac
[ ! -b "$OUT" ] || die "--out is a block device"

# the pinned files: "<sha256>  <path>" lines
PINLIST=$(grep -v '^[[:space:]]*#' "$PINS" | grep -v '^[[:space:]]*$' || true)
[ -n "$PINLIST" ] || die "$PINS lists no file"
COMMIT=$(sed -n 's/^# commit \([0-9a-f]\{40\}\)$/\1/p' "$PINS" | head -n1)

WORK=$(mktemp -d "${TMPDIR:-.}/pi5-bp.XXXXXX")
trap 'rm -rf "$WORK"' EXIT
STAGE=$WORK/stage
mkdir -p "$STAGE"

while read -r sum path; do
    case $path in /* | *..*) die "pin path '$path'" ;; esac
    mkdir -p "$STAGE/$(dirname "$path")"
    if [ -n "$FWDIR" ]; then
        [ -f "$FWDIR/$path" ] || die "$FWDIR/$path is missing"
        cp "$FWDIR/$path" "$STAGE/$path"
    else
        [ -n "$COMMIT" ] || die "$PINS names no firmware commit to fetch from"
        curl -sfL --retry 3 -o "$STAGE/$path" \
            "https://raw.githubusercontent.com/raspberrypi/firmware/$COMMIT/boot/$path" ||
            die "fetching $path at $COMMIT failed"
    fi
    got=$(sha256sum "$STAGE/$path" | cut -d' ' -f1)
    [ "$got" = "$sum" ] || die "$path: sha256 $got, pinned $sum (firmware commit ${COMMIT:-unnamed})"
done <<<"$PINLIST"

cp "$BIN" "$STAGE/$KERNEL"
pi5_config "$KERNEL" >"$STAGE/config.txt"

# the checks passed: now write the output
rm -rf "$OUT"
mkdir -p "$OUT"
cp -R "$STAGE/." "$OUT/"
echo "boot-partition.sh: wrote $OUT ($(cd "$OUT" && find . -type f | sort | tr '\n' ' '))"

if [ -n "$IMAGE" ]; then
    rm -f "$IMAGE"
    dd if=/dev/zero of="$IMAGE" bs=1M count=0 seek="$SIZE" status=none
    mkfs.vfat -F 32 -n YAKOGL "$IMAGE" >/dev/null
    (cd "$OUT" && find . -type d ! -path . | sort | while read -r d; do mmd -i "$IMAGE" "::${d#./}"; done)
    (cd "$OUT" && find . -type f | sort | while read -r f; do mcopy -i "$IMAGE" "$f" "::${f#./}"; done)
    echo "boot-partition.sh: wrote FAT32 image $IMAGE ($SIZE MiB)"
fi
