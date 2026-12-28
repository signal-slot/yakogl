#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/common-tally-pictures-selftest.sh [--update]
#
# Standalone self-test of glmark2_pictures() in tools/cts/common-tally.py: which
# "glmark2-picture:" line of a console stands for a scene. Small synthetic consoles
# under testdata/common-tally-pictures/ (handwritten, redacted: no board address,
# host name, UART path or credential), judged against that directory's table.txt:
#   post-hold  each scene's parsed line, then a later line of the same scene that
#              does not parse (cut short, as after the Pi 4's hold at dfabc888):
#              the parsed value is kept
#   marker     after the firmware's "board: record, " line (its replay of the
#              record) no line is read as a picture line: a different value, an
#              absent line and a new scene there change nothing
#   ordinary   neither: a later parsed line replaces an earlier one, a parsed line
#              replaces an unparseable one, absent and unreadable stay, and a
#              "board: record screen, " line does not stop reading (as before the fix)
#   animated   a scene the table lists "animated": probes that moved are not judged (a
#              match), all black still is (black); a scene not listed with the same
#              moved probe is a mismatch (judged against animated-table.txt)
#   crc-equal  three matches: two whose crc16 equals the reference, one within the
#              tolerance with another crc16; each has its scene line
# Each console runs through --gm-pictures and --gm-picture-lines; the exit code and
# output (the "build" line, which names the checkout, left out) are compared with
# expected/<case>-<mode>.out. --gm-pictures prints a line per scene, a match too:
# its scene lines are counted against the summary's "N scenes". Needs only python3
# (no yakogl-tools, no board).
# COMMON_TALLY_PY names another common-tally.py to test (default: the one beside this).
#
#   --update   rewrite the expected files from the output (review the diff)
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
SCRIPT=${COMMON_TALLY_PY:-$HERE/common-tally.py}
D=$HERE/testdata/common-tally-pictures
R=testdata/common-tally-pictures  # relative to tools/cts, so the output is the same anywhere
update=0; [ "${1:-}" = "--update" ] && update=1
command -v python3 > /dev/null || { echo "common-tally-pictures-selftest: python3 missing" >&2; exit 2; }
fail=0

check() {  # check <name> <args...>: run common-tally.py from tools/cts, compare with expected/<name>.out
    local c=$1 rc out exp=$D/expected/$1.out
    shift
    out=$(cd "$HERE" && python3 -I -u "$SCRIPT" "$@" 2>&1); rc=$?
    out=$(printf 'rc %s\n%s\n' "$rc" "$out" | grep -v '^common-tally: build ')
    if [ "$update" = 1 ]; then mkdir -p "$D/expected"; printf '%s\n' "$out" > "$exp"; echo "  updated $c"; return; fi
    if [ "$out" = "$(cat "$exp" 2>/dev/null)" ]; then
        echo "  ok    $c"
    else
        echo "  FAIL  $c: differs from expected/$c.out"
        diff "$exp" <(printf '%s\n' "$out") | sed 's/^/        | /' | head -20
        fail=$((fail + 1))
    fi
}

count() {  # count <name>: the scene lines of expected/<name>.out against its "N scenes"
    local exp=$D/expected/$1.out want got
    want=$(sed -n 's/^glmark2 pictures against column [^:]*: \([0-9]*\) scenes.*/\1/p' "$exp")
    got=$(grep -c '^scene \[' "$exp")
    if [ -n "$want" ] && [ "$got" = "$want" ]; then
        echo "  ok    $1: $got scene lines, $want scenes"
    else
        echo "  FAIL  $1: ${got:-0} scene lines, ${want:-no} scenes"
        fail=$((fail + 1))
    fi
}

echo "common-tally-pictures-selftest: $SCRIPT"
for c in post-hold marker ordinary crc-equal; do
    check "$c-pictures" --gm-pictures "$R/$c.txt" pi4 --table "$R/table.txt"
    check "$c-lines" --gm-picture-lines "$R/$c.txt" pi4
done
check animated-pictures --gm-pictures "$R/animated.txt" pi4 --table "$R/animated-table.txt"
[ "$update" = 1 ] && exit 0
for c in post-hold marker ordinary crc-equal; do
    count "$c-pictures"
done
count animated-pictures
if [ "$fail" = 0 ]; then
    echo "common-tally-pictures-selftest: ok"
    exit 0
fi
echo "common-tally-pictures-selftest: $fail check(s) failed"
exit 1
