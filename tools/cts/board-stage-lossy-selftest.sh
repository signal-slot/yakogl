#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: tools/cts/board-stage-lossy.py tools/cts/board-stage.sh
# gate-reads: tools/cts/testdata/board-stage-lossy/**
#
#   tools/cts/board-stage-lossy-selftest.sh
#
# Host-only check of tools/cts/board-stage-lossy.py on the synthetic records in
# tools/cts/testdata/board-stage-lossy/: a tree record whose rows are all done
# (exit 0, no row line); board-stage.sh's log of an ms4 tree with one
# done_lossy row (exit 1, the row and its lost count named); a mixed record
# (done, done_with_resets, failed, done_lossy, and a done_lossy row whose rerun
# is done: exit 1, only the lossy row named); a single run directory and a
# single INDEX.txt; and malformed input (no verdict line, a verdict line
# without verdict=, a lost= that is no count, a missing path, a file that is
# not UTF-8, no argument: exit 2 each). The fixtures hold no board address,
# host name, UART path or credential.
set -u

HERE=$(dirname "$0")
TOOL=$HERE/board-stage-lossy.py
T=$HERE/testdata/board-stage-lossy
D=$(mktemp -d "${TMPDIR:-.}/board-stage-lossy.XXXXXX") || exit 2
trap 'rm -rf "$D"' EXIT
fail=0
pass=0
ok()  { printf '  ok    %s\n' "$1"; pass=$((pass + 1)); }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }

# check WHAT WANT_RC WANT_STDOUT_LINES ARG...: the exit status and stdout's line count;
# stdout lands in $D/out, stderr in $D/err
check() {
    local what=$1 want=$2 lines=$3 rc n
    shift 3
    python3 -I "$TOOL" "$@" > "$D/out" 2> "$D/err"
    rc=$?
    n=$(grep -c . "$D/out")
    if [ "$rc" = "$want" ] && [ "$n" = "$lines" ]; then ok "$what (exit $rc, $n row line(s))"
    else bad "$what: exit $rc (want $want), $n stdout line(s) (want $lines)"; sed 's/^/        /' "$D/out" "$D/err"; fi
}
has() { # has WHAT FILE FIXED-STRING
    if grep -qF -- "$3" "$2"; then ok "$1"; else bad "$1: no '$3' in $(basename "$2")"; sed 's/^/        /' "$2"; fi
}
hasnt() {
    if grep -qF -- "$3" "$2"; then bad "$1: '$3' in $(basename "$2")"; else ok "$1"; fi
}

echo "board-stage-lossy-selftest:"

# 1. all rows done
check "all-done record" 0 0 "$T/all-done"
has "all-done: ok summary names 3 rows" "$D/err" "no done_lossy row in 3 image row(s)"

# 2. one done_lossy row, from the stage's log
check "one-lossy log" 1 1 "$T/one-lossy.log"
has "one-lossy: the row is named with its count" "$D/out" "board-stage-lossy: done_lossy: img01-ms4 lost=3 ("
has "one-lossy: FAIL summary" "$D/err" "FAIL: 1 of 1 image row(s) done_lossy"

# 3. mixed states: only img03 is lossy now; img05's rerun is done
check "mixed record" 1 1 "$T/mixed"
has "mixed: img03 named with lost=5" "$D/out" "done_lossy: img03-blend lost=5 ("
hasnt "mixed: img05 (rerun done) not named" "$D/out" "img05-texture"
hasnt "mixed: done_with_resets is not lossy" "$D/out" "img02-depth"
hasnt "mixed: failed is not lossy" "$D/out" "img04-stencil"
has "mixed: FAIL summary counts 5 rows" "$D/err" "FAIL: 1 of 5 image row(s) done_lossy"
check "mixed plus all-done together (same names, two records)" 1 1 "$T/mixed" "$T/all-done"
has "two records: all 8 rows counted" "$D/err" "FAIL: 1 of 8 image row(s) done_lossy"
check "one run directory (done)" 0 0 "$T/all-done/20261101-1000-img01-color-aaaaaaaa"
check "one INDEX.txt (done_lossy, rerun not given)" 1 1 "$T/mixed/20261101-1120-img05-texture-bbbbbbbb/INDEX.txt"
has "INDEX.txt: img05 named with lost=2" "$D/out" "done_lossy: img05-texture lost=2 ("
printf 'board.sh am62p img09-x rc=4 verdict=done_lossy boot=uboot-ospi row resets=0\n' > "$D/nolost.log"
check "done_lossy without lost=" 1 1 "$D/nolost.log"
has "no lost=: count unknown" "$D/out" "done_lossy: img09-x lost=unknown ("

# 4. malformed input
check "no verdict line" 2 0 "$T/malformed/no-verdict.log"
has "no verdict line: says so" "$D/err" "no board.sh verdict line"
check "verdict line without verdict=" 2 0 "$T/malformed/no-verdict-field.log"
has "without verdict=: says so" "$D/err" "without a verdict= field"
check "lost= not a count" 2 0 "$T/malformed/bad-lost.log"
has "lost=many: says so" "$D/err" "lost=many is not a count"
check "missing path" 2 0 "$D/no-such-record"
printf 'board.sh am62p img01-color rc=0 verdict=done \377\376\n' > "$D/bin.log"
check "not UTF-8" 2 0 "$D/bin.log"
mkdir "$D/empty"
check "empty directory" 2 0 "$D/empty"
check "a good record and a bad file: still 2" 2 0 "$T/all-done" "$T/malformed/no-verdict.log"
check "no argument" 2 0

# 5. board-stage.sh's lossy_check: the stage's exit follows the helper (0 all
# done and silent, 1 done_lossy with the row line printed, 2 unreadable record)
stage() { BOARD_STAGE_SOURCE_ONLY=1 bash -c ". '$HERE/board-stage.sh'; lossy_check \"\$1\"; echo STAGE-CONTINUES" _ "$1" > "$D/out" 2> "$D/err"; }
stage "$T/all-done"; rc=$?
if [ "$rc" = 0 ] && grep -qx STAGE-CONTINUES "$D/out"; then ok "board-stage.sh: all-done record, stage goes on (exit 0)"; else bad "board-stage.sh all-done: exit $rc"; fi
stage "$T/mixed"; rc=$?
if [ "$rc" = 1 ] && ! grep -q STAGE-CONTINUES "$D/out"; then ok "board-stage.sh: done_lossy row stops the stage (exit 1)"; else bad "board-stage.sh mixed: exit $rc"; fi
has "board-stage.sh: lossy row line printed" "$D/out" "done_lossy: img03-blend lost=5 ("
stage "$T/malformed/no-verdict.log"; rc=$?
if [ "$rc" = 2 ]; then ok "board-stage.sh: unreadable record stops the stage (exit 2)"; else bad "board-stage.sh malformed: exit $rc"; fi

# the fixtures stay free of board addresses, UART paths and host:port pairs
if grep -rEn '([0-9]{1,3}\.){3}[0-9]{1,3}|/dev/(tty|serial)|[A-Za-z][A-Za-z0-9.-]*:[0-9]{2,5}\b|@' "$T" > "$D/leak"; then
    bad "fixtures hold an address, UART path or login"; sed 's/^/        /' "$D/leak"
else ok "fixtures hold no address, UART path or login"; fi

echo "board-stage-lossy-selftest: $pass ok, $fail failed"
[ "$fail" = 0 ]
