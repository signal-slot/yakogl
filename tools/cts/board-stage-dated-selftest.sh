#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/board-stage-dated-selftest.sh
#
# Host-only check of board-stage.sh's dated_record on a temporary records tree:
# the dated name from the GM rundir, the fallback stamp, an existing dated
# directory left alone, and the name against readme-glmark2-check.py's pattern.
set -u
HERE=$(dirname "$0")
D=$(mktemp -d "${TMPDIR:-.}/board-stage-dated.XXXXXX") || exit 2
trap 'rm -rf "$D"' EXIT
BOARD_STAGE_SOURCE_ONLY=1 source "$HERE/board-stage.sh" || exit 2
fail=0
chk() { if [ "$2" = "$3" ]; then echo "  ok    $1"; else echo "  FAIL  $1: want '$3' got '$2'"; fail=1; fi; }
RE='^records/am62p/[0-9]{8}-[0-9]{4}-[A-Za-z0-9._-]+-[0-9a-f]{8}$'

R=$D/records/am62p
mkdir -p "$R/common-abcd1234/20261125-1200-GM-aaaaaaaa" "$R/common-abcd1234/20261125-1210-GT-bbbbbbbb"
echo x > "$R/common-abcd1234/20261125-1200-GM-aaaaaaaa/INDEX.txt"
out=$(dated_record "$R/common-abcd1234")
chk "GM stamp" "$([ -f "$R/20261125-1200-common-abcd1234/20261125-1200-GM-aaaaaaaa/INDEX.txt" ] && echo y)" y
chk "output names it" "$out" "board-stage.sh: dated record: $R/20261125-1200-common-abcd1234"
chk "hard link" "$([ "$R/common-abcd1234/20261125-1200-GM-aaaaaaaa/INDEX.txt" -ef "$R/20261125-1200-common-abcd1234/20261125-1200-GM-aaaaaaaa/INDEX.txt" ] && echo y)" y
chk "original kept" "$([ -d "$R/common-abcd1234" ] && echo y)" y
echo "records/am62p/$(basename "$R"/2026*-common-abcd1234)" | grep -Eq "$RE"; chk "matches checker regex" $? 0

touch "$R/20261125-1200-common-abcd1234/marker"
out=$(dated_record "$R/common-abcd1234")
chk "existing left alone" "$([ -f "$R/20261125-1200-common-abcd1234/marker" ] && echo y)" y
case $out in *"left alone"*) chk "says left alone" y y;; *) chk "says left alone" n y;; esac
chk "no second copy" "$(ls -d "$R"/*-common-abcd1234 | wc -l)" 1

mkdir -p "$R/common-feed5678/x"
out=$(DATED_NOW=20261202-0930 dated_record "$R/common-feed5678/")
chk "fallback stamp" "$([ -d "$R/20261202-0930-common-feed5678/x" ] && echo y)" y
mkdir -p "$R/common-0000ffff"
out=$(dated_record "$R/common-0000ffff")
echo "records/am62p/$(basename "${out##*: }")" | grep -Eq "$RE"; chk "real-clock name matches regex" $? 0
[ $fail = 0 ] && echo "board-stage-dated-selftest: ok"
exit $fail
