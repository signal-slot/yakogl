#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/ci/gate_notices.py on logs of check.sh's real line shapes
# (tools/testdata/gate_notices/): a scoped run, a full run, a failed run, a
# run without row times, a missing log, and the escaping of '%' and CR/LF.
# A row that started and is not done is listed with its elapsed time; a row
# answered by a recorded pass (no .ended) and the rows of a check.sh that a
# row started are not.
# gate-row: row: tools   gate notices: scope, failed rows and slowest rows from check.sh's log
# gate-row: run: bash tools/ci/gate_notices_selftest.sh
set -u
cd "$(dirname "$0")/../.." || exit 2
fx=tools/testdata/gate_notices
bad=0
t=$(mktemp -d) || exit 2
trap 'rm -rf "$t"' EXIT
export GATE_NOTICES_ROWS="$t/none/rows" # never the rows of the gate this runs in
expect() { # name, log, expected output
  local out
  out=$(python3 -I tools/ci/gate_notices.py "$2")
  if [ "$out" != "$3" ]; then
    echo "gate_notices_selftest: FAIL: $1"; diff <(echo "$3") <(echo "$out"); bad=1
  fi
}
expect scoped "$fx/scoped.log" '::notice title=gate-scope::5 path(s), scopes: tools docs
::notice title=gate-failed-rows::none
::notice title=gate-slow-rows::test    gpu-vivante (tests/es3_foo.rs)=90, tools,check-gles3-failures-doc-selftest=4, fmt=3'
expect full "$fx/full.log" '::notice title=gate-scope::5 path(s), scopes: all
::notice title=gate-failed-rows::none
::notice title=gate-slow-rows::host-test,gpu-vivante,shaderc-online=2001, host-test,gpu-powervr,shaderc-online=793, fmt=3'
expect every-row "$fx/every-row.log" '::notice title=gate-scope::3 path(s), every row: tools/check.sh (outside the row definitions: data:ROW_DEF_VOLATILE)
::notice title=gate-failed-rows::none
::notice title=gate-slow-rows::fmt=3'
expect reads-record "$fx/reads.log" '::notice title=gate-scope::4 path(s), reads record of abcdef1234: 300 row(s) answer by what they read, 12 of them reached; 0 added path(s) cargo would find as a target
::notice title=gate-failed-rows::none
::notice title=gate-slow-rows::fmt=3'
expect failed "$fx/failed.log" '::notice title=gate-scope::2 path(s), scopes: tools tests
::notice title=gate-failed-rows::rows:%0Atools,check-gles3-failures-doc-selftest%0Atest,es3_foo%0Acargo fmt --check
::notice title=gate-slow-rows::test,es3_foo=77, tools,check-gles3-failures-doc-selftest=5'
expect failed-spaces "$fx/failed-rows-spaces.log" '::notice title=gate-scope::none
::notice title=gate-failed-rows::rows:%0Atest es3_msaa_pvr gpu-powervr%0Ahost-test,gpu-powervr shaderc-online
::notice title=gate-slow-rows::test es3_msaa_pvr gpu-powervr=12'
expect notimes "$fx/notimes.log" '::notice title=gate-scope::none
::notice title=gate-failed-rows::none
::notice title=gate-slow-rows::none'
expect missing "$fx/does-not-exist.log" '::notice title=gate-scope::none
::notice title=gate-failed-rows::none
::notice title=gate-slow-rows::none'
# A compiler above its class (check.sh's summary names it): one more notice,
# and the row is not a failed one.
expect over-class "$fx/over-class.log" '::notice title=gate-scope::1 path(s), scopes: tools
::notice title=gate-failed-rows::none
::notice title=gate-slow-rows::build   yakogl-mali-gles (mali-shader-nir, without host-test)=82
::notice title=gate-over-class::yakogl_mali_genxml (crate, class other) peaked at 645 MB, above the 640 MB its class books'
{ printf 'check.sh: --changed 1: 1 path(s), scopes: a%%b\r\n'
  for i in 1 2 3 4 5 6 7 8 9 10 11 12; do printf 'ok    r%s [%ss]\n' "$i" "$i"; done; } > "$t/log"
out=$(python3 -I tools/ci/gate_notices.py "$t/log")
case "$out" in *'scopes: a%25b'*) ;; *) echo "gate_notices_selftest: FAIL: % not escaped"; bad=1 ;; esac
case "$out" in *'r12=12, r11=11, r10=10, r9=9, r8=8, r7=7, r6=6, r5=5, r4=4, r3=3') ;; *) echo "gate_notices_selftest: FAIL: ten longest"; bad=1 ;; esac
[ "$(printf '%s\n' "$out" | wc -l)" -eq 3 ] || { echo "gate_notices_selftest: FAIL: not three lines"; bad=1; }
# a row that started and did not end is listed with its elapsed time
r="$t/run/tests-1/rows"; mkdir -p "$r"
now=$(date +%s)
echo "test    slow (tests/a.rs)" > "$r/1.label"; echo $((now - 3600)) > "$r/1.started"
echo "fmt" > "$r/2.label"; echo $((now - 5)) > "$r/2.started"; echo $now > "$r/2.ended"; : > "$r/2.done"
out=$(GATE_NOTICES_ROWS="$t/run/*/rows" python3 -I tools/ci/gate_notices.py "$t/log" | grep gate-running-rows)
case "$out" in '::notice title=gate-running-rows::test    slow (tests/a.rs)='36??) ;; *) echo "gate_notices_selftest: FAIL: running row: $out"; bad=1 ;; esac
# The outer run of a check.sh that a row of it started: the nested run's rows
# (its directory sorts first, by the smaller pid) are not the gate's, and a
# row answered by a recorded pass has .done and no .ended (tools/gate/step.sh).
o="$t/nest/tests-200/rows"; i="$t/nest/tests-100/rows"; mkdir -p "$o" "$i"
row() { echo "$3" > "$1/$2.label"; echo $((now - $4)) > "$1/$2.started"; } # dir, n, label, age
row "$o" 1 "tools   a self-test that runs check.sh" 3600
row "$o" 2 "tools   answered by a recorded pass" 3000; : > "$o/2.done"
row "$i" 1 "tools   the nested run's row" 600
out=$(GATE_NOTICES_ROWS="$t/nest/*/rows" python3 -I tools/ci/gate_notices.py "$t/log" | grep gate-running-rows)
case "$out" in '::notice title=gate-running-rows::tools   a self-test that runs check.sh='36??) ;; *) echo "gate_notices_selftest: FAIL: nested and recorded rows: $out"; bad=1 ;; esac
[ "$bad" -eq 0 ] && echo "gate_notices_selftest: ok"
exit "$bad"
