#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/pr-c2-check-selftest.sh
#
# Host-only: pr-c2-check.sh on the fake log directories of
# tools/cts/testdata/pr-c2-check/: ok (both legs), no-knob-on (the knob-on
# log is NOT EXERCISED, partial renders 0), depth-mismatch (the knob-on
# log is FAIL depth), only-c (the one passing knob-on log is at the diagnostic
# placement 3) and c-and-d (a placement 3 log, then a placement 4 log). The
# ok logs have no placement line.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
CHK=$HERE/pr-c2-check.sh
FIX=$HERE/testdata/pr-c2-check
fail=0

# check NAME WANT-EXIT DIR PATTERN
check() {
    local out rc
    out=$("$CHK" "$FIX/$3" 2>&1); rc=$?
    if [ "$rc" = "$2" ] && grep -Fq -- "$4" <<<"$out"; then
        echo "ok   $1"
    else
        echo "FAIL $1: rc $rc (want $2), want '$4' in:"
        printf '%s\n' "$out" | sed 's/^/       /'
        fail=1
    fi
}

check "both legs" 0 ok \
    "pr-c2-check: OK knob-off 2026-12-pr-negative/off.log knob-on 2026-12-pr-217/on.log"
check "knob-on missing" 1 no-knob-on \
    "pr-c2-check: FAIL knob-on leg missing"
check "knob-on depth mismatch" 1 depth-mismatch \
    "pr-c2-check: FAIL knob-on leg missing"
check "only placement C passes" 1 only-c \
    "pr-c2-check: FAIL knob-on leg missing (no record with case 217 PASS, partial renders >= 1, HWR 0); skipped diagnostic placement 3 log 2026-12-pr-217/217-bgndC-on.log"
check "placements C and D pass" 0 c-and-d \
    "pr-c2-check: OK knob-off 2026-12-pr-negative/off.log knob-on 2026-12-pr-217/217-bgndD-on.log"
check "no log dir" 2 nonexistent "missing"

[ "$fail" = 0 ] && echo "pr-c2-check selftest: all passed"
exit "$fail"
