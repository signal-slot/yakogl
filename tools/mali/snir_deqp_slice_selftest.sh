#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of snir_deqp.py --slice: board_status reads a slice with cases.tsv
# (current form) and one with results.tsv (older form), several slices joined and
# the same case with two statuses an error naming both slices, on the fixtures of
# tools/mali/testdata/snir_deqp_slice/. Host only; it pins no count.
# gate-row: row: tools   snir_deqp_slice_selftest.sh (snir_deqp.py reads cases.tsv and results.tsv slices)
# gate-row: run: no_board_env bash tools/mali/snir_deqp_slice_selftest.sh
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/selftest_checks.sh
. "$HERE/../selftest_checks.sh"
passed=0 failed=0
check() { checks_ran; if [ "$2" -eq 0 ]; then passed=$((passed + 1)); echo "  ok    $1"; else failed=$((failed + 1)); echo "  FAIL  $1"; sed 's/^/        /' <<< "$3"; fi; }
out=$(python3 -I - "$HERE" <<'PY'
import importlib.util, os, sys
here = sys.argv[1]
spec = importlib.util.spec_from_file_location("snir_deqp", os.path.join(here, "snir_deqp.py"))
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
fx = os.path.join(here, "testdata", "snir_deqp_slice")
bad = []
c = m.board_status([os.path.join(fx, "cases")])
if c.get("dEQP-GLES2.a.one") != "Pass" or c.get("dEQP-GLES2.a.two") != "Fail":
    bad.append("cases.tsv slice read as %r" % c)
r = m.board_status([os.path.join(fx, "results")])
if r.get("dEQP-GLES2.a.two") != "NoResult" or r.get("dEQP-GLES2.a.three") != "Fail":
    bad.append("results.tsv slice read as %r" % r)
two = m.board_status([os.path.join(fx, "cases"), os.path.join(fx, "cases2")])
if two.get("dEQP-GLES2.a.two") != "Fail" or two.get("dEQP-GLES2.b.four") != "Fail" or two.get("dEQP-GLES2.a.one") != "Pass":
    bad.append("two slices not joined: %r" % two)
for pair in ((("cases", "conflict")), (("results", "cases"))):
    try:
        m.board_status([os.path.join(fx, n) for n in pair])
        bad.append("no error for the conflict of %r" % (pair,))
    except SystemExit as e:
        msg = str(e)
        if "dEQP-GLES2.a.two" not in msg or pair[0] not in msg or pair[1] not in msg:
            bad.append("conflict error does not name case and both slices: %s" % msg)
rows = m.join_rows([os.path.join(fx, "cases"), os.path.join(fx, "cases2")])
if [c for c, _ in rows] != sorted(set(c for c, _ in rows), key=[c for c, _ in rows].index) or ("dEQP-GLES2.b.four", "Fail") not in rows:
    bad.append("join_rows: %r" % rows)
try:
    m.join_rows([os.path.join(fx, "cases"), os.path.join(fx, "conflict")])
    bad.append("join_rows: no error for a conflict")
except SystemExit:
    pass
for b in bad:
    print(b)
sys.exit(1 if bad else 0)
PY
)
check "board_status reads cases.tsv and results.tsv slices" "$?" "$out"
echo "snir_deqp_slice_selftest: $passed checks passed, $failed failed"
checks_end || exit 1
[ "$failed" -eq 0 ]
