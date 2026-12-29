#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Self-test of am62p-wait-ab-verdict.py on the slice excerpts under
# tools/cts/testdata/am62p-wait-ab/ (terrain, shadow and refract of the committed
# slice 2026-12-11-am62p-glmark2-a3fc1fae, arm A as it is, the other arms
# synthetic; armF has re-posts past the print cap): win, loss (slower, pictures differ, a GPU reset), and the refusals
# (sha8 differs, one arm, an unreadable directory); pictures are judged per scene: a moving-probe flip (armC) is not a difference, a static one (armG) is. Host only; no board.
# Exit 0 when every check passes.
#
# The AM62P glmark2 wait-arm A/B verdict (frame ms, re-posts a frame, picture
# split, resets) on slice excerpts; arms of different sha8 are refused.
# gate-row: row: tools   am62p-wait-ab-verdict-selftest.sh (AM62P glmark2 wait arms: frame ms, re-posts, pictures, refusals)
# gate-row: run: selftest_row tools/cts/am62p-wait-ab-verdict-selftest.sh
set -u
here=$(cd "$(dirname "$0")" && pwd)
tool=$here/am62p-wait-ab-verdict.py
data=$here/testdata/am62p-wait-ab
p=2026-12-11-am62p-glmark2
work=$(mktemp -d "${TMPDIR:-/var/tmp}/waitab.XXXXXX") || exit 2
trap 'rm -rf "$work"' EXIT
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }
has() { grep -q -e "$1" "$work/$2"; }
arm() { echo "$data/$p-$1"; }

python3 -I "$tool" "$(arm a3fc1fae-armA)" "$(arm a3fc1fae-armB)" "$(arm a3fc1fae-armC)" \
    "$(arm a3fc1fae-armD)" "$(arm a3fc1fae-armE)" > "$work/out" 2> "$work/err"
rc=$?
[ "$rc" = 0 ] && ok "four arms against A: exit 0" || bad "four arms: exit $rc"
has '^ab: arm armB terrain 79.95 vs 61.25, reposts/frame 0.06-2.02 vs 0.00, pictures equal -> win$' out && ok "B wins" || bad "B wins"
# armC: only shadow's probe c moved (an animated probe): not a difference
has '^ab: arm armC terrain 79.95 vs 61.25, reposts/frame 0.06-2.02 vs 0.00, pictures equal -> win$' out && ok "C: a moving-probe flip is not a difference" || bad "C"
has '^picture armC \[shadow\] <default>: equal (.*probe c left out' out && ok "C: shadow judged on its stable probes" || bad "C shadow line"
! has 'pictures differ' out && ok "C: no differs" || bad "C: differs printed"
has '^ab: arm armD terrain 79.95 vs 90.10, .* pictures equal -> loss$' out && ok "D: slower is a loss" || bad "D"
has '^ab: arm armE terrain .* pictures equal -> loss$' out && ok "E: a GPU reset is a loss" || bad "E"
python3 -I "$tool" "$(arm a3fc1fae-armA)" "$(arm a3fc1fae-armG)" > "$work/outg" 2>&1
# armG: shadow's probe tl (static) is off, probe c as in A
grep -q '^picture armG \[shadow\] <default>: differs (probe tl' "$work/outg" && grep -q '^pictures arm armG against A: equal 2, differs 1, not judged 0$' "$work/outg" \
    && grep -q 'pictures differ -> loss$' "$work/outg" && ok "G: a static difference is differs" || bad "G static difference"
has '^  terrain  ms/frame 79.95  reposts/frame 0.063-2.024  (8-255 re-posts)$' out && ok "arm A terrain line" || bad "arm A terrain line"
has '^  shadow   ms/frame 10.58' out && has '^  refract  ms/frame 34.92' out && has '^  all      ms/frame' out && ok "all scenes printed" || bad "scenes"
has '^  pictures against column am62p: 3 scenes, match 1, mismatch 2$' out && ok "picture split" || bad "picture split"
has '^  GPU resets 1, GL errors 0$' out && ok "resets printed" || bad "resets"

# more re-posts than the print cap shows (the driver prints the first 8 and then
# every 256th): the count is a range rebuilt from the 'N so far' counter, never
# the number of lines; one number only where the counter pins it
python3 -I "$tool" "$(arm a3fc1fae-armA)" "$(arm a3fc1fae-armF)" > "$work/out" 2> "$work/err"
rc=$?
[ "$rc" = 0 ] && ok "armF (11 printed re-post lines, counter to 768): exit 0" || bad "armF: exit $rc"
has '^  shadow   ms/frame 10.58  reposts/frame 0.271-0.801  (257-759 re-posts)$' out && ok "re-posts past the cap: a range, not the lines" || bad "armF shadow range"
has '^  refract  ms/frame 34.92  reposts/frame 0.003-1.774  (1-511 re-posts)$' out && ok "armF refract range" || bad "armF refract range"
has '^ab: arm armF terrain 79.95 vs 79.95, reposts/frame 0.06-2.02 vs 0.06-2.02, pictures equal -> equal$' out && ok "verdict rule unchanged by the range" || bad "armF verdict"

# an A/B run is one commit: different sha8 is refused, non-zero, nothing judged
python3 -I "$tool" "$(arm a3fc1fae-armA)" "$(arm b4d2e0c1-armB)" > "$work/out" 2> "$work/err"
rc=$?
[ "$rc" != 0 ] && ok "different sha8: exit $rc" || bad "different sha8 accepted"
has 'refused: different sha8' err && ok "different sha8: named" || bad "different sha8: message"
[ ! -s "$work/out" ] && ok "different sha8: no verdict" || bad "different sha8: verdict printed"

python3 -I "$tool" "$(arm a3fc1fae-armA)" > /dev/null 2>&1
[ $? != 0 ] && ok "one arm: refused" || bad "one arm"
python3 -I "$tool" "$(arm a3fc1fae-armA)" "$work/nothere" > /dev/null 2>&1
[ $? != 0 ] && ok "unreadable directory: refused" || bad "unreadable directory"

# fixtures carry no address, path or host name
if grep -rEq '([0-9]{1,3}\.){3}[0-9]{1,3}|/home/|/dev/tty|/Users/' "$data"; then bad "fixtures redacted"; else ok "fixtures redacted"; fi
exit $fail
