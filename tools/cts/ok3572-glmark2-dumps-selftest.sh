#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Dry-run self-test of tools/cts/ok3572-glmark2-dumps.sh: the argument
# handling, the build line of a scene (default and shader NIR) and the chain
# batches of --run, without a board and without a Zephyr build.
# gate-row: row: tools   ok3572-glmark2-dumps-selftest.sh (OK3572-C glmark2 frame-dump images, dry run)
# gate-row: run: no_board_env tools/cts/ok3572-glmark2-dumps-selftest.sh
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
T=$HERE/ok3572-glmark2-dumps.sh
fail() { echo "ok3572-glmark2-dumps-selftest: $*" >&2; exit 1; }

"$T" --self-test > /dev/null || fail "the script's own --self-test"
n=$("$T" scenes | wc -l)
[ "$n" -gt 0 ] || fail "no scenes"

# build: one west line per scene, all of the scenes by default
b=$("$T" --dry-run --build /nonexistent-img) || fail "dry-run build"
[ "$(grep -c '^west ' <<< "$b")" = "$n" ] || fail "one build line per scene"
l1=$(grep '^west ' <<< "$b" | head -1)
for w in '-b ok3572_c' '-DCONFIG_GLMARK2_FRAME_DUMP=y' '-DYAKOGL_WERROR=ON' '-DCONFIG_GLMARK2_ARGS="-b build:use-vbo=false"' '/nonexistent-img/gm01-build'; do
    grep -qF -- "$w" <<< "$l1" || fail "build line lacks '$w': $l1"
done
grep -qF mali-shader-nir.conf <<< "$b" && fail "default build names the shader NIR conf"
s=$("$T" --dry-run --snir --scenes 1 --build /nonexistent-img 2>&1) || fail "dry-run snir build"
grep -qF 'EXTRA_CONF_FILE=' <<< "$s" || fail "--snir lacks EXTRA_CONF_FILE: $s"
grep -qF 'deqp/mali-shader-nir.conf' <<< "$s" || fail "--snir lacks mali-shader-nir.conf"
grep -qF '\;' <<< "$("$T" --dry-run --scenes 13 --build /nonexistent-img)" || fail "effect2d ';' not escaped"

# run: one image and label per scene, in chains of --batch
r=$("$T" --dry-run --batch 5 --run /nonexistent-img /nonexistent-log) || fail "dry-run run"
[ "$(grep -c '^tools/board.sh ok3572-c chain /nonexistent-log ' <<< "$r")" = "$(((n + 4) / 5))" ] || fail "chains of 5: $r"
[ "$(grep -c '^  gm.*: image /nonexistent-img/gm' <<< "$r")" = "$n" ] || fail "an image per scene"
first=$(grep '^tools/board.sh' <<< "$r" | head -1)
grep -qF '/nonexistent-img/gm01-build/zephyr/zephyr.bin gm01-build ' <<< "$first" || fail "chain line: $first"
[ "$(wc -w <<< "$first")" = 14 ] || fail "a chain of 5 scenes: 3 words + 5 image/label pairs: $first"
d=$("$T" --dry-run --run /nonexistent-img /nonexistent-log --scenes 1-2) && fail "--scenes after the operands accepted"

# png: one decode line per selected scene, named by scene

p=$("$T" --dry-run --scenes 2 --png /nonexistent-log /nonexistent-png) || fail "dry-run png"
[ "$(wc -l <<< "$p")" = 1 ] && grep -qF '/nonexistent-png/gm02-' <<< "$p" || fail "png line: $p"

# selection and argument handling
"$T" --dry-run --scenes 1-3 --build /x | grep -c '^west ' | grep -qx 3 || fail "range 1-3"
"$T" --dry-run --scenes 1,3 --build /x | grep -c '^west ' | grep -qx 2 || fail "list 1,3"
"$T" --dry-run --scenes nosuch --build /x > /dev/null 2>&1 && fail "unknown scene accepted"
"$T" --dry-run --scenes 3-1 --build /x > /dev/null 2>&1 && fail "backwards range accepted"
"$T" --dry-run --batch 0 --run /x /y > /dev/null 2>&1 && fail "--batch 0 accepted"
"$T" --dry-run --run /x > /dev/null 2>&1 && fail "--run without a logdir accepted"
"$T" --dry-run --build --run /x /y > /dev/null 2>&1 && fail "two modes accepted"
"$T" --bogus > /dev/null 2>&1 && fail "unknown option accepted"
"$T" > /dev/null 2>&1 && fail "no mode accepted"
# a dry run neither builds nor creates a directory
[ ! -e /nonexistent-img ] && [ ! -e /nonexistent-log ] || fail "dry run created a directory"
# no address, UART path or credential is written in the scripts
if grep -En '[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+|/dev/tty' "$T" "$HERE/ok3572-glmark2-dumps-selftest.sh" | grep -v 'selftest.sh:.*grep -En'; then fail "an address or UART path in a file"; fi
echo "ok3572-glmark2-dumps-selftest: ok"
