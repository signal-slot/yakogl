#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of tools/cts/ok3572-glmark2-dumps.sh: the dry-run plan (one image
# and label per scene, the chain batches, the build lines with and without the
# shader NIR switch, the decode lines) and the argument handling, with no
# board and no Zephyr build.
# gate-row: row: tools   ok3572-glmark2-dumps-selftest.sh (the OK3572-C glmark2 frame-dump plan: scenes, chain batches, build lines, dry run)
# gate-row: run: no_board_env tools/cts/ok3572-glmark2-dumps-selftest.sh
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
T=$HERE/ok3572-glmark2-dumps.sh
fail() { echo "ok3572-glmark2-dumps-selftest: $*" >&2; exit 1; }
refused() { # refused WHY ARGS...: the script exits 2 and builds nothing
    local why=$1 rc
    shift
    "$T" "$@" > /dev/null 2>&1
    rc=$?
    [ "$rc" = 2 ] || fail "$why: exit $rc, not 2"
}

grep -qx 'CONFIG_YAKOGL_GPU_MALI=y' "$REPO/driver/samples/zephyr/glmark2/boards/ok3572_c.conf" || fail "ok3572_c.conf lacks the Mali back end"
grep -q '^config GLMARK2_FRAME_DUMP' "$REPO/driver/samples/zephyr/glmark2/Kconfig" || fail "no GLMARK2_FRAME_DUMP in the sample's Kconfig"
grep -qx 'CONFIG_YAKOGL_MALI_SHADER_NIR=n' "$REPO/driver/samples/zephyr/deqp/old-walks.conf" || fail "no old walks' conf"

# one scene per line, a label and an argument each; the plan has as many
# build lines as `scenes` has scenes
scenes=$("$T" scenes) || fail "scenes"
n=$(wc -l <<< "$scenes")
[ "$n" -gt 0 ] || fail "no scenes"
b=$("$T" --dry-run --build /nonexistent-img) || fail "dry-run build"
[ "$(wc -l <<< "$b")" = "$n" ] || fail "one build line per scene: $b"
while read -r label _; do
    grep -qF -- "-d /nonexistent-img/$label " <<< "$b" || fail "no build line for $label"
done <<< "$scenes"
[ "$(grep -c -- '-b ok3572_c ' <<< "$b")" = "$n" ] || fail "every build is for ok3572_c"
[ "$(grep -c -- '-DYAKOGL_WERROR=ON' <<< "$b")" = "$n" ] || fail "every build has -Werror"
[ "$(grep -c -- '-DCONFIG_GLMARK2_FRAME_DUMP=y' <<< "$b")" = "$n" ] || fail "every build has the frame dump"
if grep -q 'EXTRA_CONF_FILE' <<< "$b"; then fail "the default plan names a conf"; fi
grep -qF -- '-DCONFIG_GLMARK2_ARGS="-b build:use-vbo=false"' <<< "$b" || fail "scene 1's argument: $b"
# a `;` in a scene's argument is escaped for CMake
grep -qF '\;' <<< "$b" || fail "effect2d's ; not escaped"
# --old-walks adds the conf to every build line
s=$("$T" --dry-run --old-walks --build /nonexistent-img) || fail "dry-run --old-walks build"
[ "$(grep -c -- '-DEXTRA_CONF_FILE=.*driver/samples/zephyr/deqp/old-walks.conf' <<< "$s")" = "$n" ] || fail "--old-walks: the conf on every line"
# --old-walks takes this checkout's fragment, whatever --src names
s=$("$T" --dry-run --old-walks --src "$REPO" --build /nonexistent-img) || fail "dry-run --old-walks --src build"
[ "$(grep -c -- "-DEXTRA_CONF_FILE=$REPO/driver/samples/zephyr/deqp/old-walks.conf" <<< "$s")" = "$n" ] || fail "--old-walks: not this checkout's conf"
# --snir (from when the path was opt-in) names the default's symbol on every
# line, so a --src from before the path became the default gets the path too
s=$("$T" --dry-run --snir --build /nonexistent-img) || fail "dry-run --snir build"
[ "$(grep -c -- '-DCONFIG_YAKOGL_MALI_SHADER_NIR=y' <<< "$s")" = "$n" ] || fail "--snir: the symbol on every line"
if grep -q 'EXTRA_CONF_FILE' <<< "$s"; then fail "--snir names a conf"; fi
refused "--old-walks with --snir" --dry-run --old-walks --snir --build /nonexistent-img
# a dry run neither builds nor creates anything
[ ! -e /nonexistent-img ] || fail "dry run created a directory"

# the run plan: every scene once, in order, <batch> at a time, label beside image
r=$("$T" --dry-run --batch 5 --run /nonexistent-img /nonexistent-log) || fail "dry-run run"
chains=$(grep -c '^chain ' <<< "$r")
[ "$chains" = $(((n + 4) / 5)) ] || fail "batches of 5: $chains chains for $n scenes"
[ "$(grep -c 'tools/board.sh ok3572-c chain /nonexistent-log ' <<< "$r")" = "$chains" ] || fail "chain lines: $r"
want=$(awk '{print $1}' <<< "$scenes" | paste -sd' ' -)
got=$(grep -o '[^ ]*/zephyr/zephyr.bin [^ ]*' <<< "$r" | while read -r img lab; do
    [ "$img" = "/nonexistent-img/$lab/zephyr/zephyr.bin" ] || fail "image $img is not label $lab's"
    echo "$lab"
done | paste -sd' ' -)
[ "$got" = "$want" ] || fail "run order: $got"
# one chain when the batch holds all the scenes
[ "$("$T" --dry-run --batch "$n" --run /nonexistent-img /nonexistent-log | grep -c '^chain ')" = 1 ] || fail "one batch of all scenes"
# a real run without a console refuses before anything
refused "run without BOARD_UART" --run /nonexistent-img /nonexistent-log < /dev/null
[ ! -e /nonexistent-log ] || fail "a refused run created the log directory"

# --scenes: a number, a range, a label and a -b argument; the order named
o=$("$T" --dry-run --scenes 2,1,gm05-texture --build /i) || fail "--scenes list"
[ "$(wc -l <<< "$o")" = 3 ] || fail "--scenes 2,1,gm05-texture"
grep -qF -- '-d /i/gm02-build ' <<< "$(sed -n 1p <<< "$o")" || fail "--scenes keeps the order named"
[ "$("$T" --dry-run --scenes 1-3 --build /i | wc -l)" = 3 ] || fail "range 1-3"
[ "$("$T" --dry-run --scenes texture:texture-filter=mipmap --build /i | wc -l)" = 1 ] || fail "a -b argument"
refused "an unknown scene" --dry-run --scenes nosuch --build /i
refused "a bare family name" --dry-run --scenes build --build /i
refused "a backwards range" --dry-run --scenes 3-1 --build /i
refused "a scene named twice" --dry-run --scenes 1,1 --build /i
refused "an empty scene" --dry-run --scenes 1, --build /i
refused "--batch 0" --dry-run --batch 0 --run /i /l
refused "--batch text" --dry-run --batch x --run /i /l
refused "no mode" --dry-run
refused "two modes" --dry-run --build --run /i
refused "an unknown option" --dry-run --nosuch --build /i
refused "build without a directory" --dry-run --build
refused "run with one directory" --dry-run --run /i
refused "--src that is no checkout" --dry-run --src /nonexistent --build /i

# the decode plan: one PNG per scene, named by its label, scene named to the decoder
p=$("$T" --dry-run --png /nonexistent-log /nonexistent-png) || fail "dry-run png"
[ "$(wc -l <<< "$p")" = "$n" ] || fail "one decode line per scene"
grep -qF -- 'glmark2-fb.py /nonexistent-log/<run directory of gm01-build>/console.txt /nonexistent-png/gm01-build.png --scene build' <<< "$p" || fail "decode line: $p"
[ ! -e /nonexistent-png ] || fail "a dry run created the PNG directory"

# the decode itself, on a throwaway run directory with no dump: exit 1, named
tmp=$(mktemp -d) || fail "mktemp"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/log/20260101-0000-gm01-build-abcd1234"
echo "no dump here" > "$tmp/log/20260101-0000-gm01-build-abcd1234/console.txt"
"$T" --scenes 1 --png "$tmp/log" "$tmp/png" > /dev/null 2>&1 && fail "a console with no dump decoded"
[ ! -e "$tmp/png/gm01-build.png" ] || fail "a picture from a console with no dump"
"$T" --scenes 2 --png "$tmp/log" "$tmp/png" > /dev/null 2>&1 && fail "a scene with no run directory decoded"
python3 -I "$HERE/glmark2-fb.py" --self-test > /dev/null || fail "glmark2-fb.py --self-test"

# no address, UART path or credential is written in the scripts
if grep -En '[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+|/dev/tty' "$T" "$HERE/ok3572-glmark2-dumps-selftest.sh" | grep -v 'selftest.sh:.*grep -En'; then fail "an address or UART path in a file"; fi
echo "ok3572-glmark2-dumps-selftest: ok"
