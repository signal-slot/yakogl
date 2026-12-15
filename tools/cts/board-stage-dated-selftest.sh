#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/board-stage-dated-selftest.sh
#
# Host-only check of board-stage.sh's dated_record: the twin is named
# <YYYYMMDD-HHMM>-common-<H8> with the stamp of the oldest GM run directory
# (the clock without one), is a hard-linked copy, an existing twin is left
# alone, and common-<H8>/ is unchanged.
# gate-row: row: tools   board-stage-dated-selftest.sh (board-stage.sh's dated_record)
# gate-row: run: selftest_row tools/cts/board-stage-dated-selftest.sh
# gate-row: reads: tools/cts/board-stage.sh
set -u
HERE=$(dirname "$0")
D=$(mktemp -d "${TMPDIR:-.}/board-stage-dated.XXXXXX") || exit 2
trap 'rm -rf "$D"' EXIT
BOARD_STAGE_SOURCE_ONLY=1 source "$HERE/board-stage.sh"
set +e
fail=0
ck() { [ "$2" = "$3" ] || { echo "FAIL $1: got '$2', want '$3'"; fail=1; }; }

R=$D/records/pi4/common-abcd1234
mkdir -p "$R/20261201-1100-GM-abcd1234" "$R/20261201-1015-GM-abcd1234" "$R/20261201-1200-GT-abcd1234"
echo x > "$R/20261201-1015-GM-abcd1234/INDEX.txt"
out=$(dated_record "$R")
ck line "$out" "board-stage.sh: dated record $D/records/pi4/20261201-1015-common-abcd1234"
T=$D/records/pi4/20261201-1015-common-abcd1234
ck link "$(stat -c %i "$T/20261201-1015-GM-abcd1234/INDEX.txt")" "$(stat -c %i "$R/20261201-1015-GM-abcd1234/INDEX.txt")"
echo y > "$T/marker"
out=$(dated_record "$R")
case $out in *"left alone") ;; *) echo "FAIL exists: $out"; fail=1 ;; esac
ck alone "$(ls "$D/records/pi4" | wc -l)" 2
ck untouched "$([ -e "$R/marker" ] && echo yes || echo no)" no

R2=$D/records/am62p/common-11112222
mkdir -p "$R2/20261201-1015-GT-11112222"
out=$(dated_record "$R2")
case $out in "board-stage.sh: dated record $D/records/am62p/"[0-9]*-[0-9][0-9][0-9][0-9]-common-11112222) ;; *) echo "FAIL clock: $out"; fail=1 ;; esac
dated_record "$D/none" 2>/dev/null; ck missing $? 1

[ "$fail" = 0 ] && echo "board-stage-dated-selftest: ok"
exit "$fail"
