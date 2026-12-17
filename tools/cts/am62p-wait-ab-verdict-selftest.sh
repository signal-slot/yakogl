#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Self-test of am62p-wait-ab-verdict.py on fixtures under
# tools/cts/testdata/am62p-wait-ab/set/ (excerpts of the committed slice
# 2026-12-11-am62p-glmark2-a3fc1fae, with synthetic second arms): a win (terrain
# falls, re-posts gone), a loss (pictures differ), a refusal of arms with
# different sha8. Host only; no board. Exit 0 when every check passes.
# gate-row: row: tools   am62p-wait-ab-verdict-selftest.sh (AM62P glmark2 wait arms: frame ms, re-posts, pictures, one sha8)
# gate-row: run: selftest_row tools/cts/am62p-wait-ab-verdict-selftest.sh
set -u
here=$(cd "$(dirname "$0")" && pwd)
tool=$here/am62p-wait-ab-verdict.py
set_=$here/testdata/am62p-wait-ab/set
work=$(mktemp -d "${TMPDIR:-/var/tmp}/waitab.XXXXXX") || exit 2
trap 'rm -rf "$work"' EXIT
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }
has() { grep -q -e "$1" "$work/$2"; }
A=$set_/2026-12-11-am62p-glmark2-a3fc1fae
run() { python3 -I "$tool" "$@" > "$work/out" 2> "$work/err"; echo $?; }

rc=$(run "$A" "$A-reposts" "$A-pic")
[ "$rc" = 0 ] && ok "three arms: exit 0" || bad "three arms: exit $rc"
has '^| A | terrain | ' out && ok "arm A terrain row" || bad "arm A terrain row"
has '^| reposts | all | ' out && ok "all-scenes row" || bad "all-scenes row"
has '^ab: arm reposts terrain .* pictures equal -> win$' out && ok "win verdict" || bad "win verdict"
has '^ab: arm pic terrain .* pictures differ -> loss$' out && ok "loss verdict" || bad "loss verdict"
has 'GPU resets 0, GL errors 0' out && ok "health printed" || bad "health printed"

rc=$(run "$A" "$set_/2026-12-11-am62p-glmark2-b3fc1fae-other")
[ "$rc" != 0 ] && ok "different sha8: non-zero exit" || bad "different sha8: exit 0"
has 'not one origin/main commit' err && ok "different sha8: named" || bad "different sha8: named"
[ ! -s "$work/out" ] && ok "different sha8: no verdict" || bad "different sha8: printed"

rc=$(run "$A" "$work/nothere")
[ "$rc" != 0 ] && ok "unreadable arm: non-zero exit" || bad "unreadable arm"

if grep -rEq '([0-9]{1,3}\.){3}[0-9]{1,3}|/home/|/dev/tty|/Users/' "$set_"; then bad "fixtures redacted"; else ok "fixtures redacted"; fi
exit $fail
