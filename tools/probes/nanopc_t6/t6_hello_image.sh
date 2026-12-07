#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# t6_hello_image.sh: the NanoPC-T6 image (Z1, t6_hello): it builds
# (tools/zephyr_image.sh), and its watchdog glue is in it: the EARLY hook
# resets the GIC's EOI mode, the report, the feeder, and the image carries
# the marker driver/tools/kexec-zephyr/nanopc-t6.sh requires. That WDT0 is
# armed before every init hook (from z_arm64_el1_plat_init, MMU off) is
# checked after every nanopc_t6 image's link, this one's included:
# driver/zephyr/lib/board/nanopc_t6/check_early_hooks.cmake. The gate's row
# is in check.rows beside this script.
set -u
cd "$(dirname "$0")/../../.." || exit 2
dir=build/zephyr-werror/nanopc_t6
tools/zephyr_image.sh nanopc_t6 tools/probes/nanopc_t6/t6_hello nanopc_t6 || exit $?
syms=$(nm "$dir/zephyr/zephyr.elf") || exit 1
for s in yd_t6_early_arm __init_t6_gic_eoi_reset __init_t6_wdt_report __init_t6_wdt_feed_start; do
  grep -qE " $s\$" <<<"$syms" || { echo "zephyr.elf has no $s: the nanopc_t6 watchdog glue is not in the image"; exit 1; }
done
marker=$(strings -n 20 "$dir/zephyr/zephyr.bin" | grep -c '^yakogl-wdt: nanopc_t6 WDT0 armed at boot; ') || true
[ "$marker" = 1 ] || { echo "zephyr.bin carries the watchdog marker ${marker:-0} times, not once"; exit 1; }
