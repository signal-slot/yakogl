#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Dry-run self-test of tools/cts/mp2-glmark2-dumps.sh: the STM32MP257F-DK image
# config (board stm32mp257f_dk, frame dump, 800x600, one scene, no --off-screen),
# the build and run command lines for a scene and the RUN_BOUND worked out from
# the console's baud, without a board and without a build. The run's decode and
# its two results (the picture, the board's verdict) with a stand-in board.sh,
# and which of the board's exit codes stop the run.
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
# run: the script in a copy of the tree, where tools/board.sh is a stand-in that
# makes a record from $FAKE_CONSOLE (none when empty) and exits $FAKE_RC (with
# FAKE_AT set, only for that label; 0 for the others); FAKE_CALLS logs the labels
tmp=$(mktemp -d) || fail "mktemp"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/tree/tools/cts" "$tmp/img/gm01-build/zephyr"
cp "$T" "$HERE/glmark2-fb.py" "$HERE/glmark2-pictures.txt" "$tmp/tree/tools/cts/"
echo image > "$tmp/img/gm01-build/zephyr/zephyr.bin"
cat > "$tmp/tree/tools/board.sh" <<'STUB'
#!/bin/bash
[ -z "${FAKE_CALLS:-}" ] || echo "$5" >> "$FAKE_CALLS"
[ -z "${FAKE_AT:-}" ] || [ "$5" = "$FAKE_AT" ] || { FAKE_RC=0 FAKE_VERDICT=done; }
[ -n "${FAKE_CONSOLE:-}" ] || exit "$FAKE_RC"
r=$4/20270101-0000-$5-deadbeef
mkdir -p "$r"
cp "$FAKE_CONSOLE" "$r/console.txt"
echo "verdict: board-stm32mp2.sh stm32mp257f-dk $5 rc=$FAKE_RC verdict=$FAKE_VERDICT boot=uboot-sd row" > "$r/INDEX.txt"
exit "$FAKE_RC"
STUB
chmod +x "$tmp/tree/tools/board.sh"
python3 -I - "$tmp" <<'PY' || fail "the sample dumps"
import base64, binascii, sys
rows = [bytes((x, y, 7)[c] for x in range(8) for c in range(3)) for y in range(4)]
lines = ["glmark2-fb: [build] use-vbo=false 8x4 begin"]
for y, r in enumerate(rows):
    lines.append("glmark2-fb: %d %04x %s" % (y, binascii.crc_hqx(r, 0xFFFF), base64.b64encode(r).decode()))
lines.append("glmark2-fb: end crc32 %08x" % binascii.crc32(b"".join(rows)))
for name, text in (("whole", lines), ("damaged", lines[:2] + lines[3:]), ("nodump", ["glmark2: FAIL rc=-5"])):
    with open("%s/%s.txt" % (sys.argv[1], name), "w") as f:
        f.write("\n".join(text) + "\n")
PY
# one_run CONSOLE VERDICT RC: a run of scene 1 into an empty records directory
# (KEEP=1: not emptied); its output in $out, its exit code in $code
one_run() {
    [ "${KEEP:-0}" = 1 ] || rm -rf "$tmp/rec"
    code=0
    out=$(FAKE_CONSOLE=${1:+$tmp/$1.txt} FAKE_VERDICT=$2 FAKE_RC=$3 RUN_BOUND=1 BOARD_CONSOLE_LOG=$tmp/console \
        "$tmp/tree/tools/cts/mp2-glmark2-dumps.sh" run "$tmp/img" "$tmp/rec" 1 2>&1) || code=$?
}
rd=$tmp/rec/20270101-0000-gm01-build-deadbeef
has() { grep -qF -- "$1" <<< "$out" || fail "no '$1' in: $out"; }
# bad WHICH: the line that names what is bad
bad() { grep -qx "gm01-build: bad: $1" <<< "$out" || fail "bad is not '$1': $out"; }
one_run whole done 0
[ "$code" = 0 ] || fail "done, whole dump: rc $code: $out"
has 'gm01-build: picture: ok; board verdict: done (rc 0)'
[ -s "$rd/gm01-build.png" ] || fail "done, whole dump: no PNG"
one_run whole failed 4
[ "$code" = 1 ] || fail "failed verdict, whole dump: rc $code: $out"
has 'gm01-build: picture: ok; board verdict: failed (rc 4)'
bad 'board verdict'
[ -s "$rd/gm01-build.png" ] || fail "failed verdict, whole dump: no PNG"
one_run nodump failed 4
[ "$code" = 1 ] || fail "failed verdict, no dump: rc $code: $out"
has 'gm01-build: picture: no dump; board verdict: failed (rc 4)'
bad 'picture and board verdict'
one_run nodump done 0
[ "$code" = 1 ] || fail "done, no dump: rc $code: $out"
bad picture
one_run damaged done 0
[ "$code" = 1 ] || fail "damaged dump: rc $code: $out"
has 'gm01-build: picture: damaged dump, rerun it; board verdict: done (rc 0)'
bad picture
[ -s "$rd/gm01-build.damaged.png" ] && [ ! -e "$rd/gm01-build.png" ] || fail "damaged dump: the PNG's name"
# a run that leaves no record does not decode an older one
one_run whole done 0
rm "$rd/gm01-build.png" || fail "no PNG to remove"
KEEP=1 one_run "" "" 2
[ "$code" = 1 ] || fail "no record: rc $code: $out"
has 'the board run failed (rc 2) and left no record'
[ ! -e "$rd/gm01-build.png" ] || fail "no record: an older record was decoded"

# several scenes: which of the board's exit codes stop the run
for l in gm02-build gm03-texture; do
    mkdir -p "$tmp/img/$l/zephyr" && echo image > "$tmp/img/$l/zephyr/zephyr.bin" || fail "image $l"
done
# three_runs CONSOLE VERDICT RC AT: scenes 1-3, the board's VERDICT and RC at
# scene AT only; the labels the board ran, on one line, in $calls
three_runs() {
    rm -rf "$tmp/rec" "$tmp/calls"
    code=0
    out=$(FAKE_CONSOLE=${1:+$tmp/$1.txt} FAKE_VERDICT=$2 FAKE_RC=$3 FAKE_AT=$4 FAKE_CALLS=$tmp/calls \
        RUN_BOUND=1 BOARD_CONSOLE_LOG=$tmp/console \
        "$tmp/tree/tools/cts/mp2-glmark2-dumps.sh" run "$tmp/img" "$tmp/rec" 1-3 2>&1) || code=$?
    calls=$(paste -sd' ' "$tmp/calls")
}
for stop in '5 not_back the board did not come back' '7 needs_person a person is needed'; do
    read -r n word why <<< "$stop"
    three_runs whole "$word" "$n" gm02-build
    [ "$code" = 1 ] || fail "rc $n: exit $code: $out"
    [ "$calls" = 'gm01-build gm02-build' ] || fail "rc $n: the board ran '$calls': $out"
    has "gm02-build: picture: ok; board verdict: $word (rc $n)"
    [ -s "$tmp/rec/20270101-0000-gm02-build-deadbeef/gm02-build.png" ] || fail "rc $n: no PNG"
    has "stopped: gm02-build: board rc $n,"
    has "$why"
    grep -q '; not run: gm03-texture$' <<< "$out" || fail "rc $n: the scenes not run: $out"
    # no record either: the run still stops
    three_runs "" "" "$n" gm01-build
    [ "$code" = 1 ] && [ "$calls" = gm01-build ] || fail "rc $n, no record: exit $code, ran '$calls': $out"
    has "the board run failed (rc $n) and left no record"
    grep -q '; not run: gm02-build gm03-texture$' <<< "$out" || fail "rc $n, no record: the scenes not run: $out"
    # at the last scene there is none left
    three_runs whole "$word" "$n" gm03-texture
    grep -q '; not run: none$' <<< "$out" || fail "rc $n at the last scene: $out"
done
# a plain failed verdict goes on to the next scene
three_runs whole failed 4 gm01-build
[ "$code" = 1 ] || fail "failed verdict, three scenes: exit $code: $out"
[ "$calls" = 'gm01-build gm02-build gm03-texture' ] || fail "failed verdict: the board ran '$calls': $out"
has 'gm01-build: picture: ok; board verdict: failed (rc 4)'
if grep -q 'stopped:' <<< "$out"; then fail "failed verdict stopped the run: $out"; fi

# no address, UART path or credential is written in the scripts
if grep -En '[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+|/dev/tty' "$T" "$HERE/mp2-glmark2-dumps-selftest.sh" | grep -v 'selftest.sh:.*grep -En'; then fail "an address or UART path in a file"; fi
echo "mp2-glmark2-dumps-selftest: ok"
