#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Dry-run self-test of tools/cts/pi5-glmark2-dumps.sh: the Pi 5 image config
# (rpi_5, frame dump, one scene, --off-screen) and the build and run command
# lines for a scene, without a board and without a build.
# gate-row: row: tools   pi5-glmark2-dumps-selftest.sh (the Pi 5 frame-dump image config and command lines, dry run)
# gate-row: run: no_board_env tools/cts/pi5-glmark2-dumps-selftest.sh
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
T=$HERE/pi5-glmark2-dumps.sh
fail() { echo "pi5-glmark2-dumps-selftest: $*" >&2; exit 1; }

"$T" --self-test > /dev/null || fail "the script's own --self-test"

# the sample's board files give the rpi_5 image the V3D 7.1 table and the
# frame dump option exists to be set
grep -qx 'CONFIG_YAKOGL_GPU_V3D71=y' "$REPO/driver/samples/zephyr/glmark2/boards/rpi_5.conf" || fail "rpi_5.conf lacks gpu-v3d71"
grep -q '^config GLMARK2_FRAME_DUMP' "$REPO/driver/samples/zephyr/glmark2/Kconfig" || fail "no GLMARK2_FRAME_DUMP in the sample's Kconfig"

b=$("$T" --dry-run build /nonexistent-img 1) || fail "dry-run build"
[ "$(wc -l <<< "$b")" = 1 ] || fail "one scene, one build line: $b"
for w in 'west build' '-b rpi_5' '-DCONFIG_GLMARK2_FRAME_DUMP=y' '-DCONFIG_GLMARK2_ARGS="--off-screen -b build:use-vbo=false"' '/nonexistent-img/gm01-build'; do
    grep -qF -- "$w" <<< "$b" || fail "build line lacks '$w': $b"
done
r=$("$T" --dry-run run /nonexistent-img /nonexistent-rec 1) || fail "dry-run run"
grep -qF 'tools/board.sh pi5 run /nonexistent-img/gm01-build/zephyr/zephyr.bin /nonexistent-rec gm01-build' <<< "$r" || fail "run line: $r"
grep -qF -- '--scene build' <<< "$r" || fail "decode line: $r"
# a dry run neither builds nor needs a console
[ ! -e /nonexistent-img ] || fail "dry run created a directory"
# a range names its scenes, in order
[ "$("$T" --dry-run build /nonexistent-img 1-3 | wc -l)" = 3 ] || fail "range 1-3"
# no address, UART path or credential is written in the scripts
if grep -En '[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+|/dev/tty' "$T" "$HERE/pi5-glmark2-dumps-selftest.sh" | grep -v 'selftest.sh:.*grep -En'; then fail "an address or UART path in a file"; fi
echo "pi5-glmark2-dumps-selftest: ok"
