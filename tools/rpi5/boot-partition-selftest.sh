#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# boot-partition-selftest.sh - tools/rpi5/boot-partition.sh against a stub
# firmware set, offline: the file list, the config.txt lines (the ones
# tools/board.sh's pi5 arm writes), the pin check, the refusals.
#
#   tools/rpi5/boot-partition-selftest.sh
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/selftest_checks.sh
. "$HERE/../selftest_checks.sh"
SCRIPT=$HERE/boot-partition.sh
T=$(mktemp -d "${TMPDIR:-.}/bp-selftest.XXXXXX")
trap 'rm -rf "$T"' EXIT
FAIL=0
checks_sites check
check() { # check DESCRIPTION COMMAND...
    checks_ran
    local d=$1; shift
    if "$@" >"$T/last" 2>&1; then echo "ok    $d"; else echo "FAIL  $d"; sed 's/^/      /' "$T/last"; FAIL=1; fi
}
refuses() { # refuses DESCRIPTION PATTERN COMMAND...
    checks_ran
    local d=$1 p=$2; shift 2
    if "$@" >"$T/last" 2>&1; then echo "FAIL  $d (it succeeded)"; FAIL=1
    elif grep -q -- "$p" "$T/last"; then echo "ok    $d"
    else echo "FAIL  $d (no '$p')"; sed 's/^/      /' "$T/last"; FAIL=1; fi
}
checks_sites check refuses

# a stub firmware set and its pins (never the real pins: no network)
mkdir -p "$T/fw/overlays"
printf 'stub dtb\n' >"$T/fw/bcm2712-rpi-5-b.dtb"
printf 'stub overlay\n' >"$T/fw/overlays/bcm2712d0.dtbo"
{
    echo "# commit 0123456789abcdef0123456789abcdef01234567"
    (cd "$T/fw" && sha256sum bcm2712-rpi-5-b.dtb overlays/bcm2712d0.dtbo)
} >"$T/pins"
printf 'stub zephyr\n' >"$T/zephyr.bin"
B="$SCRIPT --firmware-dir $T/fw --pins $T/pins"

check "assembles the partition directory" $B --out "$T/out" "$T/zephyr.bin"
check "the file list is config.txt, zephyr.bin, the DTB and the overlay" \
    test "$(cd "$T/out" && find . -type f | sort | tr '\n' ' ')" = "./bcm2712-rpi-5-b.dtb ./config.txt ./overlays/bcm2712d0.dtbo ./zephyr.bin "
check "no Pi 4 files (start4.elf, fixup4.dat, armstub, kernel_2712.img)" \
    test -z "$(cd "$T/out" && find . -name 'start*' -o -name 'fixup*' -o -name 'armstub*' -o -name 'kernel_2712*')"
check "config.txt is the four lines of board.sh's pi5 tryboot.txt" \
    test "$(cat "$T/out/config.txt")" = "[all]
kernel=zephyr.bin
enable_uart=1
uart_2ndstage=1"
check "config.txt has no arm_64bit and no hdmi_timings" \
    test -z "$(grep -E 'arm_64bit|hdmi_' "$T/out/config.txt")"
check "the image is copied byte for byte" cmp "$T/zephyr.bin" "$T/out/zephyr.bin"
check "--kernel renames the image and the kernel= line" bash -c \
    "$B --out '$T/out2' --kernel yakogl-x.bin '$T/zephyr.bin' && grep -qx 'kernel=yakogl-x.bin' '$T/out2/config.txt' && test -f '$T/out2/yakogl-x.bin'"
check "board.sh's pi5 arm writes the same text (one function)" bash -c \
    ". '$HERE/pi5-config.sh'; pi5_config zephyr.bin | cmp - '$T/out/config.txt' && grep -q 'pi5_config' '$HERE/../board.sh'"

echo "tampered" >"$T/fw/bcm2712-rpi-5-b.dtb"
refuses "a firmware file that differs from its pin stops it" "pinned" $B --out "$T/out3" "$T/zephyr.bin"
check "a refused run wrote nothing" test ! -e "$T/out3"
printf 'stub dtb\n' >"$T/fw/bcm2712-rpi-5-b.dtb"
rm "$T/fw/overlays/bcm2712d0.dtbo"
refuses "a missing firmware file stops it" "is missing" $B --out "$T/out3" "$T/zephyr.bin"
refuses "a kernel name with a slash is refused" "plain file name" $B --out "$T/out3" --kernel a/b "$T/zephyr.bin"
refuses "a missing image is refused" "is not a file" $B --out "$T/out3" "$T/none.bin"
refuses "a device node as --image is refused" "regular file" $B --out "$T/out3" --image /dev/null "$T/zephyr.bin"
check "the real pins file names a commit and pins the Pi 5 DTB, and every other line is a comment or a pin" bash -c \
    "grep -qE '^# commit [0-9a-f]{40}\$' '$HERE/firmware.sha256' &&
     grep -qE '^[0-9a-f]{64}  bcm2712-rpi-5-b\.dtb\$' '$HERE/firmware.sha256' &&
     ! grep -vE '^(#.*|[0-9a-f]{64}  [A-Za-z0-9_./-]+)?\$' '$HERE/firmware.sha256'"

# the FAT image, where mtools is installed
if command -v mkfs.vfat >/dev/null && command -v mcopy >/dev/null; then
    printf 'stub overlay\n' >"$T/fw/overlays/bcm2712d0.dtbo"
    check_if "a FAT32 image holds the same files" bash -c \
        "$B --out '$T/out4' --image '$T/p.img' --size-mib 40 '$T/zephyr.bin' && mdir -/ -b -i '$T/p.img' :: | grep -q zephyr.bin && mtype -i '$T/p.img' ::config.txt | cmp - '$T/out4/config.txt'"
else
    echo "note  FAT image check not run: mkfs.vfat or mtools missing"
fi

checks_end || FAIL=1
[ "$FAIL" = 0 ] && echo "boot-partition-selftest: all ok"
exit "$FAIL"
