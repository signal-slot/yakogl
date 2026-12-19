#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Selftest of tools/rpi5/boot-partition.sh on a stub firmware set, offline:
# the config.txt lines, the one-shot rule (the test image only under
# [tryboot], autoboot.txt's default the normal partition), the file list,
# the sha256 pin, the refusals.
#
# The Pi 5 boot partition built from the repository (docs/standalone-boot.md,
# "Raspberry Pi 5"): config.txt lines, the file list, the sha256 pin and the
# refusals, on a stub firmware set, offline.
# the same function (boot-config.sh): its tryboot lines are compared too.
# gate-row: row: tools   rpi5 boot-partition.sh (config.txt, file list, pin, refusals; offline)
# gate-row: run: selftest_row tools/rpi5/boot-partition-selftest.sh
set -u
here=$(cd "$(dirname "$0")" && pwd)
. "$here/../selftest_checks.sh"
checks_sites check eq
p="$here/boot-partition.sh"
t=$(mktemp -d "${TMPDIR:-/var/tmp}/rpi5-bp.XXXXXX") || exit 1
trap 'rm -rf "$t"' EXIT
fail=0
gap=0
check() { # name expected-rc command...
    checks_ran
    local name=$1 want=$2
    shift 2
    if out=$("$@" 2>&1); then got=0; else got=$?; fi
    if [ "$got" = "$want" ]; then echo "ok: $name"; else
        echo "FAIL: $name (rc $got, want $want)"; echo "$out"; fail=1
    fi
}
eq() { # name got want
    checks_ran
    if [ "$2" = "$3" ]; then echo "ok: $1"; else
        echo "FAIL: $1"; printf 'got:\n%s\nwant:\n%s\n' "$2" "$3"; fail=1
    fi
}

# a stub firmware set and its pin
mkdir "$t/fw"
printf 'stub dtb\n' >"$t/fw/bcm2712-rpi-5-b.dtb"
sum=$(sha256sum "$t/fw/bcm2712-rpi-5-b.dtb" | cut -d' ' -f1)
printf 'commit 0123456789abcdef0123456789abcdef01234567\nfile %s bcm2712-rpi-5-b.dtb\n' "$sum" >"$t/pin"
# an arm64 Image: 56 bytes, then ARM\x64
{ head -c 56 /dev/zero; printf 'ARM\x64'; head -c 64 /dev/zero; } >"$t/zephyr.bin"
head -c 200 /dev/zero >"$t/notimage.bin"

check build 0 "$p" --pin "$t/pin" --firmware "$t/fw" --out "$t/out" "$t/zephyr.bin"
eq "config.txt lines" "$(grep -v '^#' "$t/out/config.txt")" "[tryboot]
kernel=zephyr.bin
enable_uart=1
uart_2ndstage=1
[all]"
eq "autoboot.txt lines" "$(grep -v '^#' "$t/out-autoboot.txt")" "[all]
tryboot_a_b=1
boot_partition=1
[tryboot]
boot_partition=3"
eq "autoboot.txt not on the test partition" "$(ls "$t/out" | grep -c autoboot || true)" 0
# the one-shot rule, read the way the firmware reads the files: the default
# section names the normal partition and no kernel; tryboot alone the test one
eq "no kernel= outside [tryboot]" "$(awk '/^\[/{s=$0} /^kernel=/ && s!="[tryboot]"' "$t/out/config.txt")" ""
eq "default selection is the normal partition" "$(awk '/^\[/{s=$0} /^boot_partition=/ && s=="[all]"' "$t/out-autoboot.txt")" boot_partition=1
eq "tryboot-only selection is the test partition" "$(awk '/^\[/{s=$0} /^boot_partition=/ && s=="[tryboot]"' "$t/out-autoboot.txt")" boot_partition=3
check oneshot-check 0 "$p" --check "$t/out/config.txt" "$t/out-autoboot.txt"
# a config without the tryboot condition fails the check: the old form
# (kernel= under [all]), the same in a [pi5] section, and autoboot.txt without
# [tryboot], with the test partition as default, or without tryboot_a_b
mkdir "$t/bad"
. "$here/boot-config.sh"
rpi_boot_config pi5 zephyr.bin >"$t/bad/config-all.txt"
check refuse-config-without-tryboot 1 "$p" --check "$t/bad/config-all.txt" "$t/out-autoboot.txt"
sed 's/^\[tryboot\]$/[pi5]/' "$t/out/config.txt" >"$t/bad/config-pi5.txt"
check refuse-config-other-filter 1 "$p" --check "$t/bad/config-pi5.txt" "$t/out-autoboot.txt"
{ cat "$t/out/config.txt"; echo kernel=zephyr.bin; } >"$t/bad/config-tail.txt"
check refuse-config-kernel-after-all 1 "$p" --check "$t/bad/config-tail.txt" "$t/out-autoboot.txt"
printf '[all]\ntryboot_a_b=1\nboot_partition=3\n' >"$t/bad/autoboot-notry.txt"
check refuse-autoboot-without-tryboot 1 "$p" --check "$t/out/config.txt" "$t/bad/autoboot-notry.txt"
printf '[all]\ntryboot_a_b=1\nboot_partition=3\n[tryboot]\nboot_partition=1\n' >"$t/bad/autoboot-swapped.txt"
check refuse-autoboot-swapped 1 "$p" --check "$t/out/config.txt" "$t/bad/autoboot-swapped.txt"
printf '[all]\nboot_partition=1\n[tryboot]\nboot_partition=3\n' >"$t/bad/autoboot-noab.txt"
check refuse-autoboot-without-a-b 1 "$p" --check "$t/out/config.txt" "$t/bad/autoboot-noab.txt"
check refuse-same-partitions 1 "$p" --pin "$t/pin" --firmware "$t/fw" --test-partition 1 --out "$t/o11" "$t/zephyr.bin"
check refuse-autoboot-in-out 1 "$p" --pin "$t/pin" --firmware "$t/fw" --autoboot "$t/o12/autoboot.txt" --out "$t/o12" "$t/zephyr.bin"
check refuse-autoboot-exists 1 "$p" --pin "$t/pin" --firmware "$t/fw" --autoboot "$t/out-autoboot.txt" --out "$t/o13" "$t/zephyr.bin"
check partitions 0 "$p" --pin "$t/pin" --firmware "$t/fw" --test-partition 4 --normal-partition 2 --out "$t/o14" "$t/zephyr.bin"
eq "autoboot.txt follows the partitions" "$(grep '^boot_partition=' "$t/o14-autoboot.txt" | tr '\n' ' ')" "boot_partition=2 boot_partition=4 "
eq "file list" "$(cd "$t/out" && ls | tr '\n' ' ')" "bcm2712-rpi-5-b.dtb config.txt zephyr.bin "
eq "image copied" "$(cmp "$t/zephyr.bin" "$t/out/zephyr.bin" && echo same)" same
eq "no Pi 4 files" "$(ls "$t/out" | grep -c 'start4\|fixup4\|kernel8\|kernel_2712' || true)" 0
eq "no arm_64bit" "$(grep -c arm_64bit "$t/out/config.txt" || true)" 0

check kernel-name 0 "$p" --pin "$t/pin" --firmware "$t/fw" --kernel yakogl.bin --out "$t/out2" "$t/zephyr.bin"
eq "kernel= follows --kernel" "$(grep '^kernel=' "$t/out2/config.txt")" kernel=yakogl.bin
eq "renamed file present" "$(ls "$t/out2" | tr '\n' ' ')" "bcm2712-rpi-5-b.dtb config.txt yakogl.bin "

# the same lines board.sh writes for the Pi 4 differ only by arm_64bit and
# arm_boost (Linux's 1.8 GHz limit, #29110)
eq "pi4 lines" "$(. "$here/boot-config.sh"; rpi_boot_config pi4 zephyr.bin | tr '\n' ' ')" "[all] kernel=zephyr.bin arm_64bit=1 arm_boost=1 enable_uart=1 uart_2ndstage=1 "

check refuse-stock-kernel 1 "$p" --pin "$t/pin" --firmware "$t/fw" --kernel kernel_2712.img --out "$t/o3" "$t/zephyr.bin"
check refuse-not-image 1 "$p" --pin "$t/pin" --firmware "$t/fw" --out "$t/o4" "$t/notimage.bin"
check refuse-no-image 1 "$p" --pin "$t/pin" --firmware "$t/fw" --out "$t/o5"
check refuse-no-firmware 1 "$p" --pin "$t/pin" --out "$t/o6" "$t/zephyr.bin"
check refuse-device 1 "$p" --pin "$t/pin" --firmware "$t/fw" --out /dev/null/x "$t/zephyr.bin"
check refuse-device-fat 1 "$p" --pin "$t/pin" --firmware "$t/fw" --out "$t/o7" --fat /dev/null "$t/zephyr.bin"
check refuse-full-out 1 "$p" --pin "$t/pin" --firmware "$t/fw" --out "$t/out" "$t/zephyr.bin"
printf 'changed\n' >"$t/fw/bcm2712-rpi-5-b.dtb"
check refuse-bad-sha 1 "$p" --pin "$t/pin" --firmware "$t/fw" --out "$t/o8" "$t/zephyr.bin"
eq "bad sha wrote nothing" "$(ls -d "$t/o8" 2>/dev/null | wc -l | tr -d ' ')" 0
rm "$t/fw/bcm2712-rpi-5-b.dtb"
check refuse-missing-file 1 "$p" --pin "$t/pin" --firmware "$t/fw" --out "$t/o9" "$t/zephyr.bin"

# the repository's own pin names a sha256 for each file it lists
eq "firmware.pin well formed" "$(awk '$1=="file" && $2 !~ /^[0-9a-f]{64}$/' "$here/firmware.pin" | wc -l | tr -d ' ')" 0
eq "firmware.pin commit" "$(awk '$1=="commit" && $2 ~ /^[0-9a-f]{40}$/' "$here/firmware.pin" | wc -l | tr -d ' ')" 1

# the FAT image, where the host has the tools
if command -v mkfs.vfat >/dev/null && command -v mcopy >/dev/null; then
    printf 'stub dtb\n' >"$t/fw/bcm2712-rpi-5-b.dtb"
    check_if fat 0 "$p" --pin "$t/pin" --firmware "$t/fw" --out "$t/o10" --fat "$t/boot.img" --fat-size-mib 64 "$t/zephyr.bin"
    eq_if "fat file list" "$(mdir -b -i "$t/boot.img" :: | sed 's|^::/||' | sort | tr '\n' ' ')" "bcm2712-rpi-5-b.dtb config.txt zephyr.bin "
    eq_if "fat config.txt is the one-shot one" "$(mtype -i "$t/boot.img" ::/config.txt | tr -d '\r')" "$(cat "$t/o10/config.txt")"
else
    gap=1
    echo "GAP: mtools missing: no mkfs.vfat/mcopy on this host, so the FAT image is NOT tested (install the mtools and dosfstools packages)"
fi

checks_end || exit 1
[ $fail = 0 ] || exit 1
# exit 77 is the gate's gap signal (tools/check.sh): the row ran but a step
# could not, so it is a gap, never a pass.
if [ $gap = 1 ]; then
    echo "boot-partition-selftest: GAP (exit 77): the rest passed, the FAT image was not tested"
    exit 77
fi
echo "boot-partition-selftest: pass"
