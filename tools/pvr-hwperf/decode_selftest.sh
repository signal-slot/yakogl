#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Self-test of tools/pvr-hwperf/decode.py: decode the hand-written
# tools/testdata/pvr-hwperf/fixture.log and compare with expected.txt there
# (its "# SPDX-" header lines aside); read the same log from stdin; check that --core-mhz changes the
# microseconds; and check that a log with no drain exits 1.
# usage: sh tools/pvr-hwperf/decode_selftest.sh (the gate runs it as a
# tools row, tools/check_selftests.py)
set -eu
here=$(cd "$(dirname "$0")" && pwd)
data=$here/../testdata/pvr-hwperf
py=${PYTHON:-python3}
tmp=$(mktemp -d "${TMPDIR:-.}/pvr-hwperf-test.XXXXXX")
trap 'rm -rf "$tmp"' EXIT INT TERM
fail=0

sed '/^# SPDX-/d' "$data/expected.txt" >"$tmp/want"
"$py" -I "$here/decode.py" "$data/fixture.log" >"$tmp/got"
if cmp -s "$tmp/want" "$tmp/got"; then
	echo "ok   fixture.log matches expected.txt"
else
	echo "FAIL fixture.log differs from expected.txt:"
	diff -u "$tmp/want" "$tmp/got" || true
	fail=1
fi

"$py" -I "$here/decode.py" <"$data/fixture.log" >"$tmp/stdin"
if cmp -s "$tmp/got" "$tmp/stdin"; then
	echo "ok   stdin gives the same table"
else
	echo "FAIL stdin output differs from the file's"
	fail=1
fi

# At 720 MHz: 9000 TA ticks = 3200 us, and the log's ns (at
# 800 MHz) are flagged.
"$py" -I "$here/decode.py" --core-mhz 720 "$data/fixture.log" >"$tmp/720"
if grep -q '^  ta     geometry           60      3200.000       53.333 ' "$tmp/720" &&
	grep -q 'implied 800.000 MHz' "$tmp/720"; then
	echo "ok   --core-mhz 720 rescales the ticks and flags the log's clock"
else
	echo "FAIL --core-mhz 720:"
	cat "$tmp/720"
	fail=1
fi

if printf 'no drain here\n' | "$py" -I "$here/decode.py" >/dev/null; then
	echo "FAIL a log with no drain exited 0"
	fail=1
else
	echo "ok   a log with no drain exits non-zero"
fi

exit "$fail"
