#!/usr/bin/env bash
# tools/rpi5/boot-partition.sh: assemble a Raspberry Pi 5 boot partition for a
# Zephyr image from the repository (docs/standalone-boot.md, 'Raspberry Pi 5').
# Host only. It writes a directory and, with --fat, a FAT32 image FILE; it never
# writes a block device (a block device or /dev path as output is refused) and
# never touches a board.
#
# usage: boot-partition.sh --image zephyr.bin --out DIR [--kernel NAME]
#                          [--fat FILE.img] [--fat-size-mib N]
#                          [--firmware-dir DIR] [--hdmi-timings "17 ints"]
#   --image     the rpi_5 zephyr.bin (linked at 0x200000)
#   --out       the boot partition directory to create (must not exist or be empty)
#   --kernel    file name on the partition and the kernel= line (default
#               yakogl-default.bin; the Pi 5's own default, kernel_2712.img, is refused)
#   --fat       also build a FAT32 image file (needs mkfs.vfat and mcopy)
#   --firmware-dir  a directory holding the firmware files (default: fetched
#               from the pinned raspberrypi/firmware commit into $TMPDIR; the
#               sha256 of each file is checked either way)
#
# Files on the partition (the Pi 5 has no start4.elf, fixup4.dat or bootcode.bin:
# the boot loader is in the SPI EEPROM, BL31 comes with it): config.txt, the
# Pi 5's DTB bcm2712-rpi-5-b.dtb, and the image. No overlays/, no cmdline.txt
# (Zephyr reads neither). config.txt comes from pi5_config (pi5-config.sh), the
# writer tools/board.sh's pi5 arm uses for tryboot.txt and config.txt.
#
# Pinned firmware: https://github.com/raspberrypi/firmware, commit below
# (master of 2026-12-03), boot/bcm2712-rpi-5-b.dtb. Bump the commit and the
# sha256 together; the sha256 is of the file as fetched at that commit.
set -euo pipefail

FW_COMMIT=d38af811ee125d19492fc0666a29477619b2bc07
FW_FILES=(bcm2712-rpi-5-b.dtb)
FW_SHA256=(5dc2627ac581eb9f82366bc28011e1e70a7da41a63a10ecca908ab2719766945)

HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=pi5-config.sh
. "$HERE/pi5-config.sh"

die() { echo "boot-partition.sh: $*" >&2; exit 1; }

IMAGE= OUT= KERNEL=yakogl-default.bin FAT= FATSIZE=64 FWDIR= TIMINGS=
while [ $# -gt 0 ]; do
    case $1 in
    --image) IMAGE=${2:?}; shift 2 ;;
    --out) OUT=${2:?}; shift 2 ;;
    --kernel) KERNEL=${2:?}; shift 2 ;;
    --fat) FAT=${2:?}; shift 2 ;;
    --fat-size-mib) FATSIZE=${2:?}; shift 2 ;;
    --firmware-dir) FWDIR=${2:?}; shift 2 ;;
    --hdmi-timings) TIMINGS=${2:?}; shift 2 ;;
    -h|--help) sed -n '2,/^set -e/p' "$0" | sed '$d'; exit 0 ;;
    *) die "unknown argument $1" ;;
    esac
done
[ -n "$IMAGE" ] && [ -n "$OUT" ] || die "--image and --out are required (--help)"
[ -f "$IMAGE" ] || die "image $IMAGE is not a file"

# never a device: refuse /dev paths and block devices, for both outputs, also
# through symlinks
refuse_device() {
    local p=$1 r
    r=$(readlink -m "$p")
    case $r in /dev|/dev/*) die "$p resolves to $r: a device path is refused (this script writes a directory and image files only)" ;; esac
    [ -b "$p" ] && die "$p is a block device: refused"
    [ -b "$r" ] && die "$r is a block device: refused"
    [ -c "$r" ] && die "$r is a character device: refused"
    return 0
}
refuse_device "$OUT"
[ -z "$FAT" ] || { refuse_device "$FAT"; [ -d "$FAT" ] && die "--fat $FAT is a directory"; }

case $KERNEL in
kernel_2712.img|kernel8.img|*/*|'') die "--kernel $KERNEL: a plain file name that is not a Pi OS kernel name" ;;
esac
[[ $KERNEL =~ ^[A-Za-z0-9._-]+$ ]] || die "--kernel $KERNEL: letters, digits, . _ - only"
[ -z "$TIMINGS" ] || [[ $TIMINGS =~ ^[0-9]+(\ [0-9]+){16}$ ]] || die "--hdmi-timings takes 17 integers"
[[ $FATSIZE =~ ^[0-9]+$ ]] || die "--fat-size-mib takes a number"
if [ -e "$OUT" ]; then
    [ -d "$OUT" ] || die "$OUT exists and is not a directory"
    [ -z "$(ls -A "$OUT")" ] || die "$OUT is not empty"
fi

# the firmware set: fetched when no directory is given, checked either way
if [ -z "$FWDIR" ]; then
    : "${TMPDIR:?TMPDIR is not set}"
    FWDIR=$(mktemp -d "$TMPDIR/pi5-fw.XXXXXX")
    for f in "${FW_FILES[@]}"; do
        curl -fsSL -m 300 -o "$FWDIR/$f" \
            "https://raw.githubusercontent.com/raspberrypi/firmware/$FW_COMMIT/boot/$f" ||
            die "fetching $f at raspberrypi/firmware $FW_COMMIT failed"
    done
fi
for i in "${!FW_FILES[@]}"; do
    f=${FW_FILES[$i]}
    [ -f "$FWDIR/$f" ] || die "$FWDIR/$f is missing"
    got=$(sha256sum "$FWDIR/$f" | cut -d' ' -f1)
    [ "$got" = "${FW_SHA256[$i]}" ] || die "$f sha256 is $got, pinned ${FW_SHA256[$i]} (raspberrypi/firmware $FW_COMMIT)"
done

mkdir -p "$OUT"
for f in "${FW_FILES[@]}"; do cp "$FWDIR/$f" "$OUT/$f"; done
cp "$IMAGE" "$OUT/$KERNEL"
{
    echo "# tools/rpi5/boot-partition.sh: kernel= must name our file (the Pi 5's default is kernel_2712.img)"
    pi5_config "$KERNEL" "$TIMINGS"
} > "$OUT/config.txt"
echo "boot-partition.sh: $OUT: config.txt $KERNEL ${FW_FILES[*]} (firmware $FW_COMMIT)"

if [ -n "$FAT" ]; then
    command -v mkfs.vfat >/dev/null 2>&1 || [ -x /usr/sbin/mkfs.vfat ] || die "--fat needs mkfs.vfat"
    command -v mcopy >/dev/null 2>&1 || die "--fat needs mcopy (mtools)"
    mkfs=$(command -v mkfs.vfat || echo /usr/sbin/mkfs.vfat)
    need=$(( $(stat -c %s "$IMAGE") / 1048576 * 2 + 8 ))
    [ "$FATSIZE" -ge "$need" ] || die "--fat-size-mib $FATSIZE is too small for the image (at least $need)"
    rm -f "$FAT"
    truncate -s "${FATSIZE}M" "$FAT"
    "$mkfs" -F 32 -n YAKOGL "$FAT" >/dev/null
    mcopy -i "$FAT" -s "$OUT"/* ::/
    echo "boot-partition.sh: FAT32 image $FAT (${FATSIZE} MiB)"
fi
