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
#   --test-partition N   the card's partition this directory goes to (default 3)
#   --normal-partition N the card's normal OS boot partition (default 1)
#   --autoboot FILE    where autoboot.txt is written (default: <out>-autoboot.txt)
#   --check CONFIG AUTOBOOT  only check two such files for the one-shot rule
#                      below (with the two --*-partition numbers); exit 1 if not
#
# The partition holds: config.txt, the image as --kernel, and the pinned
# files (bcm2712-rpi-5-b.dtb). Each firmware file's sha256 is checked against
# the pin before anything is written. The image must carry the arm64 Image
# header (ARM\x64 at offset 56), as the firmware loads it at 0x200000.
#
# One-shot only. The test image is reached through the firmware's tryboot
# (reboot "0 tryboot") and never otherwise, so a power-on, a reset or the
# reboot after a failed tryboot reaches the normal OS:
#   - autoboot.txt goes into the card's FIRST FAT partition (the normal OS's
#     boot partition: the boot loader reads autoboot.txt only there). Its
#     [all] section names the normal partition (boot_partition=N, with
#     tryboot_a_b=1: in tryboot mode the chosen partition's config.txt is
#     read); its [tryboot] section alone names the test partition
#     (raspberrypi.com, "autoboot.txt" and "Fail-safe OS updates (tryboot)").
#     While it is on the card, a tryboot goes to the test partition, so
#     board.sh pi5's tryboot.txt runs do not work: remove it after the session.
#   - config.txt here holds kernel= (the lines of tools/rpi5/boot-config.sh,
#     which board.sh writes into tryboot.txt) only under [tryboot]: a boot of
#     this partition without the tryboot flag finds no kernel of ours.
# The tryboot flag is cleared by the boot that reads it, so the next reset
# boots [all]. Both files are checked (--check) before the script says done.
# Nothing here has run on a board (docs/standalone-boot.md: untested).
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/rpi5/boot-config.sh
. "$HERE/boot-config.sh"

die() { echo "boot-partition.sh: $*" >&2; exit 1; }

out=${TMPDIR:-/var/tmp}/rpi5-boot
fw= fetch= kernel=zephyr.bin fat= fat_mib=128 pin=$HERE/firmware.pin img=
test_part=3 normal_part=1 autoboot= check=
while [ $# -gt 0 ]; do
    case $1 in
        --out) out=${2:?}; shift 2 ;;
        --firmware) fw=${2:?}; shift 2 ;;
        --fetch) fetch=${2:?}; shift 2 ;;
        --kernel) kernel=${2:?}; shift 2 ;;
        --fat) fat=${2:?}; shift 2 ;;
        --fat-size-mib) fat_mib=${2:?}; shift 2 ;;
        --pin) pin=${2:?}; shift 2 ;;
        --test-partition) test_part=${2:?}; shift 2 ;;
        --normal-partition) normal_part=${2:?}; shift 2 ;;
        --autoboot) autoboot=${2:?}; shift 2 ;;
        --check) check=1; chk_config=${2:?}; chk_autoboot=${3:?}; shift 3 ;;
        -h | --help) sed -n '5,49p' "$0"; exit 0 ;;
        -*) die "unknown option $1" ;;
        *) [ -z "$img" ] || die "one image only"; img=$1; shift ;;
    esac
done
for n in "$test_part" "$normal_part"; do
    [[ $n =~ ^[1-9][0-9]?$ ]] || die "partition number '$n': 1 to 99"
done
[ "$test_part" != "$normal_part" ] || die "--test-partition and --normal-partition are both $test_part"

# oneshot_check CONFIG AUTOBOOT: the one-shot rule (see the header). Prints
# each breach; returns 1 if there is one.
oneshot_check() {
    awk -v test="$test_part" -v normal="$normal_part" '
        function bad(m) { print (end ? "" : FILENAME ": ") m; err = 1 }
        FNR == 1 { file++; sec = "all" }
        { sub(/\r$/, ""); sub(/^[ \t]+/, ""); sub(/[ \t]+$/, "") }
        /^#/ || /^$/ { next }
        /^\[.*\]$/ {
            sec = substr($0, 2, length($0) - 2)
            if (sec != "all" && sec != "tryboot") bad("section [" sec "]: only [all] and [tryboot] are allowed")
            next
        }
        file == 1 {
            if ($0 ~ /^(kernel|boot_partition|os_prefix|cmdline)=/ && sec != "tryboot")
                bad("\"" $0 "\" outside [tryboot]: a boot without the tryboot flag would start it")
            if ($0 ~ /^kernel=/ && sec == "tryboot") tk++
            next
        }
        file == 2 {
            if ($0 ~ /^boot_partition=/) bp[sec] = bp[sec] (bp[sec] == "" ? "" : ",") substr($0, 16)
            else if ($0 == "tryboot_a_b=1" && sec == "all") ab = 1
            else bad("\"" $0 "\" in [" sec "]: not a line of ours")
        }
        END {
            end = 1
            if (file != 2) { print "oneshot_check: two files needed"; exit 1 }
            if (!tk) bad("config.txt: no kernel= under [tryboot]")
            if (bp["all"] != normal) bad("autoboot.txt: [all] boot_partition is \"" bp["all"] "\", not the normal partition " normal)
            if (bp["tryboot"] != test) bad("autoboot.txt: [tryboot] boot_partition is \"" bp["tryboot"] "\", not the test partition " test)
            if (!ab) bad("autoboot.txt: no tryboot_a_b=1 in [all]")
            exit err
        }' "$1" "$2"
}
if [ -n "$check" ]; then
    [ -f "$chk_config" ] && [ -f "$chk_autoboot" ] || die "--check: $chk_config or $chk_autoboot is not a file"
    oneshot_check "$chk_config" "$chk_autoboot" || die "--check: $chk_config / $chk_autoboot break the one-shot rule"
    echo "boot-partition.sh: one-shot: the test partition $test_part only under [tryboot], the default is partition $normal_part"
    exit 0
fi

[ -n "$img" ] || die "no image given (usage: boot-partition.sh [options] <zephyr.bin>)"
[ -f "$img" ] || die "$img is not a file"
[[ $kernel =~ ^[A-Za-z0-9._-]+$ ]] || die "--kernel '$kernel': a plain file name only"
[ "$kernel" != kernel_2712.img ] || die "--kernel kernel_2712.img is the Pi 5's stock kernel name; use ours"
[[ $fat_mib =~ ^[0-9]+$ ]] && [ "$fat_mib" -ge 64 ] || die "--fat-size-mib must be an integer of at least 64"
[ -f "$pin" ] || die "pin file $pin missing"
case $out in /dev/* | /dev) die "--out under /dev: this script never writes a device" ;; esac
case $fat in /dev/* | /dev) die "--fat under /dev: this script never writes a device" ;; esac
[ -n "$autoboot" ] || autoboot=${out%/}-autoboot.txt
case $autoboot in /dev/* | /dev) die "--autoboot under /dev: this script never writes a device" ;; esac
case $(realpath -m "$autoboot") in "$(realpath -m "$out")"/*)
    die "--autoboot inside --out: autoboot.txt belongs on the normal OS's first partition, not the test partition" ;;
esac
[ ! -e "$autoboot" ] || die "--autoboot $autoboot exists: give a new file"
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
{
    echo "# tools/rpi5/boot-partition.sh: partition $test_part, one-shot: kernel= only under [tryboot]"
    rpi_boot_config pi5 "$kernel" | sed '1s/^\[all\]$/[tryboot]/'
    echo '[all]'
} >"$out/config.txt"
printf '%s\n' \
    "# tools/rpi5/boot-partition.sh: for the card's first FAT partition (the normal OS's)." \
    "# Default: partition $normal_part. Only a tryboot (reboot \"0 tryboot\") boots partition $test_part, once." \
    "# Remove it after the session: while it is here board.sh pi5's tryboot.txt runs go to partition $test_part." \
    '[all]' tryboot_a_b=1 "boot_partition=$normal_part" '[tryboot]' "boot_partition=$test_part" >"$autoboot"
oneshot_check "$out/config.txt" "$autoboot" || die "the generated files break the one-shot rule (a bug here)"
cp "$img" "$out/$kernel"
for p in "${pins[@]}"; do
    name=${p#*  }
    cp "$fw/$name" "$out/$name"
done
echo "boot-partition.sh: $out: config.txt, $kernel, $(printf '%s ' "${pins[@]#*  }")(firmware $commit)"
echo "boot-partition.sh: $autoboot: autoboot.txt for the card's first partition (default $normal_part, tryboot $test_part)"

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
