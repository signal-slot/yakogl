#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# mp2_hello_image.sh: the STM32MP257F-DK's return-trial image (mp2_hello,
# issues #7 and #1281) with the board layer's OP-TEE watchdog on (its
# prj.conf leaves it off, for the runner's MP2_NO_WATCHDOG=1 step): it builds
# (tools/zephyr_image.sh), and it carries the layer's watchdog marker once
# (driver/zephyr/lib/board/stm32mp2/stm32mp2_wdog.c, the "gc_wdog_arm: armed"
# line tools/board-stm32mp2.sh refuses an image without). That the layer's
# early code is what the image runs is checked after every stm32mp2 image's
# link (stm32mp2/check_early_hooks.cmake). The gate's row is in check.rows
# beside this script.
set -u
cd "$(dirname "$0")/../../.." || exit 2
dir=build/zephyr-werror/stm32mp257f_dk-mp2_hello
tools/zephyr_image.sh stm32mp257f_dk/stm32mp257fxx/a35 tools/probes/stm32mp257f_dk/mp2_hello \
  stm32mp257f_dk-mp2_hello -DCONFIG_YAKOGL_STM32MP2_WDOG=y || exit $?
marker=$(strings -n 20 "$dir/zephyr/zephyr.bin" | grep -c '^gc_wdog_arm: armed OP-TEE arm,smc-wdt ') || true
[ "$marker" = 1 ] || { echo "zephyr.bin carries the watchdog marker ${marker:-0} times, not once"; exit 1; }
