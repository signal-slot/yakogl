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

# A log of the old format (no post_ns on a kick line, or no kick lines) decodes
# with no kick table.
sed '/^\[00:00:07/,$d;/^# A drain from a log/d' "$data/fixture.log" >"$tmp/old.log"
"$py" -I "$here/decode.py" "$tmp/old.log" >"$tmp/old"
if ! grep -q 'post' "$tmp/old" && grep -q 'post-to-start: 2 of 4 kicks, mean 285.000 us a kick, sum 570.000 us' "$tmp/got"; then
	echo "ok   post-to-start summary; an old-format log has no kick table"
else
	echo "FAIL post-to-start or old-format check"
	fail=1
fi
printf '%s\n' '[x] pvr-hwperf: from=0 widx=0 wrap=0 size=1 fw_drops=0 packets=0 dropped=0 other=0 tasks=1 unmatched=0 open=0 overflow=0 span_ticks=0 span_ns=0 err=None' \
	'pvr-hwperf lane=ta tasks=1 gpu_ticks=0 gpu_ns=0 k2s_n=1 k2s_ticks=0 k2s_ns=0' \
	'pvr-hwperf kick seq=1 lane=ta src=ref k2s_ns=40000 gpu_ns=50000' >"$tmp/nopost.log"
"$py" -I "$here/decode.py" "$tmp/nopost.log" >"$tmp/nopost"
if ! grep -q 'post' "$tmp/nopost"; then
	echo "ok   a kick line without post_ns adds nothing"
else
	echo "FAIL kick line without post_ns"
	fail=1
fi

# The per-kick table: post-to-post between neighbouring seqs, post to geometry
# start, geometry end to fragment start (ta and 3d lines of one seq).
if grep -q '^  post-to-post: 2 of 4 kicks, mean 750.000 us, sum 1500.000 us, min 600.000 us, max 900.000 us$' "$tmp/got" &&
	grep -q '^  post-to-geom-start: 4 of 4 kicks, mean 400.000 us, min 130.000 us, max 700.000 us$' "$tmp/got" &&
	grep -q '^  geom-end-to-frag-start: 3 of 4 kicks, mean 436.667 us, min 155.000 us, max 1000.000 us$' "$tmp/got" &&
	! grep -q 'per kick' "$tmp/old" "$tmp/nopost"; then
	echo "ok   per-kick post-to-post, post-to-geom-start and geom-end-to-frag-start"
else
	echo "FAIL per-kick intervals"
	fail=1
fi

if printf 'no drain here\n' | "$py" -I "$here/decode.py" >/dev/null; then
	echo "FAIL a log with no drain exited 0"
	fail=1
else
	echo "ok   a log with no drain exits non-zero"
fi

exit "$fail"
