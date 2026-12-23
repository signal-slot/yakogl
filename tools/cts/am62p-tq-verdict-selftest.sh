#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# am62p-tq-verdict.py on small synthetic gl_test logs: go, no-go, the middle
# band (no-go for now), a FAIL line, too few rounds, a skipped case, and
# per-round lines (rounds.log, rounds-iqr.log) giving median and IQR.
# gate-row: row: tools   am62p-tq-verdict selftest (the TQ blit go/no-go verdict from a gl_test log)
# gate-row: run: selftest_row tools/cts/am62p-tq-verdict-selftest.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tool=$here/am62p-tq-verdict.py
data=$here/testdata/am62p-tq-verdict
fail() { echo "FAIL: $*" >&2; exit 1; }
for c in go:0:go no-go:0:no-go between:0:no-go fail:1:inconclusive short:1:inconclusive \
	missing:1:inconclusive rounds:0:go; do
	IFS=: read -r name rc word <<<"$c"
	got=0
	out=$(python3 -I "$tool" "$data/$name.log") || got=$?
	[ "$got" = "$rc" ] || fail "$name: exit $got, want $rc"
	case $out in "tq-verdict: $word: "*) ;; *) fail "$name: '$out'" ;; esac
done
out=$(python3 -I "$tool" "$data/rounds.log")
case $out in *"IQR"*) ;; *) fail "rounds: no IQR in '$out'" ;; esac
out=$(python3 -I "$tool" "$data/rounds-iqr.log")
case $out in *"render median 415 us, IQR 15 us"*"tq median 198 us, IQR 48 us"*) ;; *) fail "rounds-iqr: '$out'" ;; esac
got=0; python3 -I "$tool" >/dev/null 2>&1 || got=$?
[ "$got" = 2 ] || fail "no argument: exit $got, want 2"
echo "am62p-tq-verdict selftest: ok"
