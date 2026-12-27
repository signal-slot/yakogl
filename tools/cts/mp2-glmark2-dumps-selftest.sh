#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Dry-run self-test of tools/cts/mp2-glmark2-dumps.sh: the DK image config
# (stm32mp257f_dk, 800x600, frame dump, one scene, a window) and the build and run command
# lines for a scene, without a board and without a build.
# gate-row: row: tools   mp2-glmark2-dumps-selftest.sh (the DK frame-dump image config and command lines, dry run)
# gate-row: run: no_board_env tools/cts/mp2-glmark2-dumps-selftest.sh
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
T=$HERE/mp2-glmark2-dumps.sh
fail() { echo "mp2-glmark2-dumps-selftest: $*" >&2; exit 1; }

"$T" --self-test > /dev/null || fail "the script's own --self-test"

# the sample's board files give the DK image the vivante-st profile and the
# frame dump option exists to be set
grep -qx 'CONFIG_YAKOGL_VIVANTE_ST=y' "$REPO/driver/samples/zephyr/glmark2/boards/stm32mp257f_dk_stm32mp257fxx_a35.conf" || fail "the DK conf lacks vivante-st"
grep -q '^config GLMARK2_FRAME_DUMP' "$REPO/driver/samples/zephyr/glmark2/Kconfig" || fail "no GLMARK2_FRAME_DUMP in the sample's Kconfig"

b=$("$T" --dry-run build /nonexistent-img 1) || fail "dry-run build"
[ "$(wc -l <<< "$b")" = 1 ] || fail "one scene, one build line: $b"
for w in 'west build' '-b stm32mp257f_dk/stm32mp257fxx/a35' '-DYAKOGL_WERROR=ON' '-DCONFIG_GLMARK2_SIZE="800x600"' '-DCONFIG_GLMARK2_FRAME_DUMP=y' '-DCONFIG_GLMARK2_ARGS="-b build:use-vbo=false"' '/nonexistent-img/gm01-build'; do
    grep -qF -- "$w" <<< "$b" || fail "build line lacks '$w': $b"
done
r=$("$T" --dry-run run /nonexistent-img /nonexistent-rec 1) || fail "dry-run run"
grep -qF 'tools/board.sh stm32mp257f-dk run /nonexistent-img/gm01-build/zephyr/zephyr.bin /nonexistent-rec gm01-build' <<< "$r" || fail "run line: $r"
grep -qF -- '--scene build' <<< "$r" || fail "decode line: $r"
# a dry run neither builds nor needs a console
[ ! -e /nonexistent-img ] || fail "dry run created a directory"
grep -qF -- '--off-screen' <<< "$b" && fail "the DK has a window: no --off-screen"
grep -q 'RUN_BOUND=[0-9]' <<< "$r" || fail "run line has no RUN_BOUND: $r"
# a range names its scenes, in order
[ "$("$T" --dry-run build /nonexistent-img 1-3 | wc -l)" = 3 ] || fail "range 1-3"
# no address, UART path or credential is written in the scripts
if grep -En '[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+|/dev/tty' "$T" "$HERE/mp2-glmark2-dumps-selftest.sh" | grep -v 'selftest.sh:.*grep -En'; then fail "an address or UART path in a file"; fi
echo "mp2-glmark2-dumps-selftest: ok"
