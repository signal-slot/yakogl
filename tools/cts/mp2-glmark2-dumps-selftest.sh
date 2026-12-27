#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Dry-run self-test of tools/cts/mp2-glmark2-dumps.sh: the STM32MP257F-DK image
# config (board stm32mp257f_dk, frame dump, 800x600, one scene, no --off-screen),
# the build and run command lines for a scene and the RUN_BOUND worked out from
# the console's baud, without a board and without a build.
# gate-row: row: tools   mp2-glmark2-dumps-selftest.sh (the DK frame-dump image config and command lines, dry run)
# gate-row: run: no_board_env tools/cts/mp2-glmark2-dumps-selftest.sh
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
T=$HERE/mp2-glmark2-dumps.sh
fail() { echo "mp2-glmark2-dumps-selftest: $*" >&2; exit 1; }

"$T" --self-test > /dev/null || fail "the script's own --self-test"

S=$REPO/driver/samples/zephyr/glmark2
grep -qx 'CONFIG_YAKOGL_VIVANTE_ST=y' "$S/boards/stm32mp257f_dk_stm32mp257fxx_a35.conf" || fail "the DK conf lacks vivante-st"
grep -q '^config GLMARK2_FRAME_DUMP' "$S/Kconfig" || fail "no GLMARK2_FRAME_DUMP in the sample's Kconfig"

b=$("$T" --dry-run build /nonexistent-img 1) || fail "dry-run build"
[ "$(wc -l <<< "$b")" = 1 ] || fail "one scene, one build line: $b"
for w in 'west build' '-b stm32mp257f_dk/stm32mp257fxx/a35' '-DYAKOGL_WERROR=ON' '-DCONFIG_GLMARK2_SIZE="800x600"' \
    '-DCONFIG_GLMARK2_FRAME_DUMP=y' '-DCONFIG_GLMARK2_ARGS="-b build:use-vbo=false"' '/nonexistent-img/gm01-build'; do
    grep -qF -- "$w" <<< "$b" || fail "build line lacks '$w': $b"
done
if grep -qF -- '--off-screen' <<< "$b"; then fail "the DK has a window: no --off-screen: $b"; fi
r=$("$T" --dry-run run /nonexistent-img /nonexistent-rec 1) || fail "dry-run run"
grep -qE 'tools/board.sh stm32mp257f-dk run /nonexistent-img/gm01-build/zephyr/zephyr.bin /nonexistent-rec gm01-build' <<< "$r" || fail "run line: $r"
grep -qF -- '--scene build' <<< "$r" || fail "decode line: $r"
# RUN_BOUND: the dump's time at the dts' baud, plus a quarter, plus the default's 120 s
baud=$(sed -n 's/^[[:space:]]*current-speed = <\([0-9]*\)>;.*/\1/p' "$REPO/driver/boards/st/stm32mp257f_dk/stm32mp257f_dk_stm32mp257fxx_a35.dts" | head -1)
[ -n "$baud" ] || fail "no baud in the dts"
want=$(python3 -c "import math; d=math.ceil(1935000*10/$baud); print(d+d//4+120)")
grep -q "^RUN_BOUND=$want " <<< "$r" || fail "RUN_BOUND $want not in: $r"
r2=$(RUN_BOUND=77 "$T" --dry-run run /nonexistent-img /nonexistent-rec 1) || fail "dry-run run, RUN_BOUND set"
grep -q '^RUN_BOUND=77 ' <<< "$r2" || fail "a set RUN_BOUND is kept: $r2"
# a dry run neither builds nor needs a console
[ ! -e /nonexistent-img ] || fail "dry run created a directory"
# --src names another checkout
d=$("$T" --dry-run --src "$REPO" build /nonexistent-img 2) || fail "--src"
grep -qF -- "-DYAKOGL_DIR=$REPO" <<< "$d" || fail "--src not in the build line: $d"
# a range names its scenes, in order
[ "$("$T" --dry-run build /nonexistent-img 1-3 | wc -l)" = 3 ] || fail "range 1-3"
# no address, UART path or credential is written in the scripts
if grep -En '[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+|/dev/tty' "$T" "$HERE/mp2-glmark2-dumps-selftest.sh" | grep -v 'selftest.sh:.*grep -En'; then fail "an address or UART path in a file"; fi
echo "mp2-glmark2-dumps-selftest: ok"
