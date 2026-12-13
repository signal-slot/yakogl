#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# slices.py cases gives no verdict to a dEQP result line a console-loss note
# cut (the note on the line, or starting the line after it), and keeps every
# whole line. Fixture: tools/cts/testdata/slices-cutoff/. Host only.
# gate-row: row: tools   slices-cutoff-selftest.sh (slices.py cases ignores result lines cut by a console-loss note)
# gate-row: run: no_board_env bash tools/cts/slices-cutoff-selftest.sh
# gate-row: reads: tools/cts/slices-cutoff-selftest.sh tools/cts/slices.py
# gate-row:   tools/cts/testdata/slices-cutoff/**
set -u
here=$(cd "$(dirname "$0")" && pwd)
fix="$here/testdata/slices-cutoff"
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }
got=$(python3 -I "$here/slices.py" cases --stdout "$fix" 2>&1 | grep -v '^#' | cut -f1,2)
has() { grep -qxF "$(printf '%s\t%s' "$1" "$2")" <<<"$got"; }
for c in one:Pass two:Fail three:Pass five:Pass seven:Pass; do
	has "dEQP-GLES2.functional.a.${c%%:*}" "${c##*:}" && ok "a.${c%%:*} keeps its verdict" || bad "a.${c%%:*} lost: $got"
done
for c in fo six; do
	grep -q "a\.$c" <<<"$got" && bad "a.$c (cut by a note) has a verdict" || ok "a.$c (cut by a note) has none"
done
[ "$fail" = 0 ] && echo ok || echo "slices-cutoff-selftest: FAILED"
exit "$fail"
