#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# glmark2_series.py on short made-up consoles: a normal scene, a scene with
# periodic slow frames, a cut line and a console without series lines.
# gate-row: row: tools   glmark2_series selftest (the glmark2 frame-series tables from a console)
# gate-row: run: selftest_row tools/cts/glmark2_series-selftest.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tool=$here/glmark2_series.py
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }
run() { python3 -I "$tool" "$@"; }
has() { case $out in *"$1"*) ;; *) fail "'$1' missing in: $out" ;; esac; }
row() { has "$(printf "$1")"; }

# normal: CR line ends and other lines around; the first entry is large
printf '%s\r\n' 'boot text' \
	'glmark2-series: [build] <default>: intervals 4 stored 4 left out 0 (us: interval/wait/busy)' \
	'glmark2-series: [build] <default>: @0: 900/800/700 10/1/5 30/3/7 20/2/6' \
	'glmark2-cost: [build] <default>: x' >"$tmp/normal.txt"
out=$(run --tsv "$tmp/normal.txt")
has "$(printf '0\t[build] <default>\t3\t4\t0\t0\tinterval\t10\t20\t30\t\t')"
has "$(printf 'wait\t1\t2\t3\t\t')"
has "$(printf 'busy\t5\t6\t7\t\t')"
out=$(run --tsv --keep-first "$tmp/normal.txt")
has "$(printf '4\t4\t0\t0\tinterval\t10\t25\t900\t0\t')"

# periodic: every fourth frame is slow, over two lines
{
	echo 'glmark2-series: arm=off [terrain] <default>: intervals 12 stored 12 left out 0 (us: interval/wait/busy)'
	echo 'glmark2-series: arm=off [terrain] <default>: @0: 100/0/100 100/0/100 100/0/100 300/0/100 100/0/100 100/0/100 100/0/100 300/0/100'
	echo 'glmark2-series: arm=off [terrain] <default>: @8: 100/0/100 100/0/100 100/0/100 300/0/100'
} >"$tmp/periodic.txt"
out=$(run "$tmp/periodic.txt")
has 'scene: arm=off [terrain] <default>'
has 'frames 11 (stored 12, left out 0, missing 0)'
has 'interval over 1.5 x median: 3 frames'
has 'at: 3 7 11'
has 'distances: 4 4'
has 'busy over 1.5 x median: 0 frames'
has 'cut or broken series lines: 0'
out=$(run --over 3 "$tmp/periodic.txt")
has 'interval over 3 x median: 0 frames'

# cut: a line cut inside an entry, one cut between entries, a joined one, one
# cut inside the prefix and a last line without its newline
{
	echo 'glmark2-series: s: intervals 40 stored 40 left out 0 (us: interval/wait/busy)'
	echo 'glmark2-series: s: @0: 1/1/1 1/1/1 1/1/1 1/1/1 1/1/1 1/1/1 1/1/1 1/1/1'
	echo 'glmark2-series: s: @8: 2/2/2 2/2'
	echo 'glmark2-series: s: @16: 3/3/3 3/3/3'
	echo 'glmark2-series: s: @24: 4/4/4 4/4glmark2-series: s: @32: 5/5/5'
	echo 'glmark2-ser'
	printf 'glmark2-series: s: @32: 5/5/5 5/5/5 5/5/5 5/5/5 5/5/5 5/5/5 5/5/5 5/5/5'
} >"$tmp/cut.txt"
out=$(run "$tmp/cut.txt")
has 'cut or broken series lines: 5 (line 3, 4, 5, 6, 7)'
has 'frames 7 (stored 40, left out 0, missing 32)'

# a second run of a scene, and one whose first line is lost
{
	echo 'glmark2-series: s: intervals 2 stored 2 left out 0 (us: interval/wait/busy)'
	echo 'glmark2-series: s: @0: 1/1/1 2/2/2'
	echo 'glmark2-series: s: @0: 3/3/3 4/4/4 5/5/5 6/6/6 7/7/7 8/8/8 9/9/9 9/9/9'
} >"$tmp/twice.txt"
out=$(run --tsv "$tmp/twice.txt")
row 's\t1\t2\t0\t0\tinterval\t2\t2\t2'
row 's #2\t7\t?\t?\t?\tinterval\t4\t7\t9'

# no series lines
printf 'boot text\nglmark2-kick: 1\n' >"$tmp/none.txt"
out=$(run "$tmp/none.txt")
has 'no scene with series lines'
has 'cut or broken series lines: 0'
out=$(run --tsv "$tmp/none.txt")
has "$(printf '%s\t0\t-\t' "$tmp/none.txt")"

got=0; run "$tmp/absent.txt" >/dev/null 2>&1 || got=$?
[ "$got" = 2 ] || fail "absent file: exit $got, want 2"
echo "glmark2_series selftest: ok"
