#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Self-test of am62p-wait-ab-verdict.py on the slice excerpts under
# tools/cts/testdata/am62p-wait-ab/set/ (terrain, shadow and refract of the
# committed 2026-12-11-am62p-glmark2-a3fc1fae, plus made-up arms: -reposts
# (terrain faster, no re-posts), -pic (a picture moves), -other (another sha8)).
# Host only; no board. Exit 0 when every check passes.
set -u
here=$(cd "$(dirname "$0")" && pwd)
tool=$here/am62p-wait-ab-verdict.py
set=$here/testdata/am62p-wait-ab/set
a=$set/2026-12-11-am62p-glmark2-a3fc1fae
work=$(mktemp -d "${TMPDIR:-/var/tmp}/waitab.XXXXXX") || exit 2
trap 'rm -rf "$work"' EXIT
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }
run() { python3 -I "$tool" "$@" > "$work/out" 2> "$work/err"; echo $?; }
has() { grep -q -e "$1" "$work/$2"; }

rc=$(run "$a" "$a-reposts" "$a-pic")
[ "$rc" = 0 ] && ok "two arms against A: exit 0" || bad "two arms: exit $rc"
has '^ab: arm reposts terrain 60.010 vs 79.828, reposts/frame 0.0000 vs 0.0635, pictures equal -> win$' out && ok "reposts arm wins" || bad "reposts arm line"
has '^ab: arm pic terrain 50.000 vs 79.828, .*pictures differ -> loss$' out && ok "picture arm loses" || bad "pic arm line"
[ "$(grep -c '^ab: ' "$work/out")" = 2 ] && ok "one verdict line per arm B.." || bad "verdict lines"
has '^| A | terrain | 79.828 | 0.0635 |$' out && ok "arm A terrain row" || bad "arm A terrain row"
has '^| A | refract | 34.838 |' out && ok "refract frame ms" || bad "refract row"
has '^| A | shadow | 10.561 |' out && ok "shadow frame ms" || bad "shadow row"
has '^arm A: pictures against column am62p: 3 scenes, match 1, mismatch 2; GPU resets 0, GL errors 0$' out && ok "picture split, resets, errors" || bad "picture line"

rc=$(run "$a" "$a")
[ "$rc" != 0 ] && ok "same suffix twice refused" || bad "same suffix"

rc=$(run "$a" "$a-reposts" "$set/2026-12-11-am62p-glmark2-b3fc1fae-other")
[ "$rc" != 0 ] && ok "different sha8: non-zero exit" || bad "different sha8 accepted"
has 'sha8 a3fc1fae, b3fc1fae' err && ok "different sha8: names both" || bad "different sha8 message"
[ ! -s "$work/out" ] && ok "different sha8: nothing printed" || bad "different sha8 printed"

rc=$(run "$a")
[ "$rc" != 0 ] && ok "one arm: refused" || bad "one arm"
rc=$(run "$a" "$work/nothere")
[ "$rc" != 0 ] && ok "not a slice: refused" || bad "not a slice"

if grep -rEq '([0-9]{1,3}\.){3}[0-9]{1,3}|/home/|/dev/tty|/Users/' "$set"; then bad "fixtures redacted"; else ok "fixtures redacted"; fi

exit $fail
