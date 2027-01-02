#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/ci/gate_notices.py on logs of check.sh's real line shapes
# (tools/testdata/gate_notices/): a scoped run, a full run, a failed run, a
# run without row times, a missing log, and the escaping of '%' and CR/LF.
# A row that started and is not done is listed with its elapsed time; a row
# answered by a recorded pass (no .ended) and the rows of a check.sh that a
# row started are not. A failed order row's runs are listed, each with its
# target, row, kind, seed and failed tests. What failed in each failed row, the
# notice gate-failed-details, is left out of these comparisons: it is the text
# of tools/ci/gate_failures.py, which tools/ci/gate_failures_selftest.py pins
# on this script's output; here, that a failed run has it and no other run.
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
  out=$(python3 -I tools/ci/gate_notices.py "$2" | grep -v '^::notice title=gate-failed-details::')
  if [ "$out" != "$3" ]; then
    echo "gate_notices_selftest: FAIL: $1"; diff <(echo "$3") <(echo "$out"); bad=1
  fi
}
expect scoped "$fx/scoped.log" '::notice title=gate-scope::5 path(s), scopes: tools docs
::notice title=gate-failed-rows::none
::notice title=gate-slow-rows::test    gpu-vivante (tests/es3_foo.rs)=90, tools,check-gles3-failures-doc-selftest=4, fmt=3
::notice title=gate-summary::none'
expect full "$fx/full.log" '::notice title=gate-scope::5 path(s), scopes: all
::notice title=gate-failed-rows::none
::notice title=gate-slow-rows::host-test,gpu-vivante,shaderc-online=2001, host-test,gpu-powervr,shaderc-online=793, fmt=3
::notice title=gate-summary::none'
expect every-row "$fx/every-row.log" '::notice title=gate-scope::3 path(s), every row: tools/check.sh (outside the row definitions: data:ROW_DEF_VOLATILE)
::notice title=gate-failed-rows::none
::notice title=gate-slow-rows::fmt=3
::notice title=gate-summary::none'
expect reads-record "$fx/reads.log" '::notice title=gate-scope::4 path(s), reads record of abcdef1234: 300 row(s) answer by what they read, 12 of them reached; 0 added path(s) cargo would find as a target
::notice title=gate-failed-rows::none
::notice title=gate-slow-rows::fmt=3
::notice title=gate-summary::none'
expect failed "$fx/failed.log" '::notice title=gate-scope::2 path(s), scopes: tools tests
::notice title=gate-failed-rows::rows:%0Atools,check-gles3-failures-doc-selftest%0Atest,es3_foo%0Acargo fmt --check
::notice title=gate-slow-rows::test,es3_foo=77, tools,check-gles3-failures-doc-selftest=5
::notice title=gate-summary::none'
expect failed-spaces "$fx/failed-rows-spaces.log" '::notice title=gate-scope::none
::notice title=gate-failed-rows::rows:%0Atest es3_msaa_pvr gpu-powervr%0Ahost-test,gpu-powervr shaderc-online
::notice title=gate-slow-rows::test es3_msaa_pvr gpu-powervr=12
::notice title=gate-summary::none'
expect notimes "$fx/notimes.log" '::notice title=gate-scope::none
::notice title=gate-failed-rows::none
::notice title=gate-slow-rows::none
::notice title=gate-summary::none'
expect missing "$fx/does-not-exist.log" '::notice title=gate-scope::none
::notice title=gate-failed-rows::none
::notice title=gate-slow-rows::none
::notice title=gate-summary::none'
# A compiler above its class (check.sh's summary names it): one more notice,
# and the row is not a failed one.
expect over-class "$fx/over-class.log" '::notice title=gate-scope::1 path(s), scopes: tools
::notice title=gate-failed-rows::none
::notice title=gate-slow-rows::build   yakogl-mali-gles (mali-shader-nir, without host-test)=82
::notice title=gate-summary::check.sh: 1 ok, 0 failed, 0 gap(s)
::notice title=gate-over-class::yakogl_mali_genxml (crate, class other) peaked at 645 MB, above the 640 MB its class books'
{ printf 'check.sh: --changed 1: 1 path(s), scopes: a%%b\r\n'
  for i in 1 2 3 4 5 6 7 8 9 10 11 12; do printf 'ok    r%s [%ss]\n' "$i" "$i"; done; } > "$t/log"
out=$(python3 -I tools/ci/gate_notices.py "$t/log")
case "$out" in *'scopes: a%25b'*) ;; *) echo "gate_notices_selftest: FAIL: % not escaped"; bad=1 ;; esac
case "$out" in *'r12=12, r11=11, r10=10, r9=9, r8=8, r7=7, r6=6, r5=5, r4=4, r3=3'$'\n'*) ;; *) echo "gate_notices_selftest: FAIL: ten longest"; bad=1 ;; esac
[ "$(printf '%s\n' "$out" | wc -l)" -eq 4 ] || { echo "gate_notices_selftest: FAIL: not four lines"; bad=1; }
details() { python3 -I tools/ci/gate_notices.py "$1" | grep -c '^::notice title=gate-failed-details::'; }
[ "$(details "$fx/failed.log")" = 1 ] || { echo "gate_notices_selftest: FAIL: a failed run without gate-failed-details"; bad=1; }
[ "$(details "$fx/scoped.log")" = 0 ] || { echo "gate_notices_selftest: FAIL: gate-failed-details without a failed row"; bad=1; }
# The summary line, verbatim from 'check.sh: ' on. A nested check.sh's summary,
# indented (a row answered by a recorded pass) or at the start of a line (a
# failed row's quoted output), is not the run's; a log cut before the run's own
# summary has none, a nested one in it or not.
summary() { # name, log, expected message
  local out
  out=$(python3 -I tools/ci/gate_notices.py "$2" | grep '^::notice title=gate-summary::')
  [ "$out" = "::notice title=gate-summary::$3" ] ||
    { echo "gate_notices_selftest: FAIL: $1: $out"; bad=1; }
}
at='2026-12-01T00:00:09.1234567Z '
green='check.sh: 12 ok, 0 failed, 0 gap(s) (a gap was not run: it is not a pass), 0 skipped (every row), 3 clippy rows left to the nightly, 0 not run (passed on main) in 61s; test binaries: 4 run, 0 skipped (passed on main); runner: cargo-nextest 0.9'
red='check.sh: 10 ok, 2 failed, 1 gap(s) (a gap was not run: it is not a pass), 0 skipped (every row)'
nested='check.sh: 1 ok, 1 failed, 0 gap(s) (a gap was not run: it is not a pass), 0 skipped (every row)'
printf '%s\n' "${at}ok    fmt [3s]" "$at"$'\e[32m'"$green"$'\e[0m' "$at"$'\e[32mcheck.sh: clean\e[0m' > "$t/green.log"
summary green "$t/green.log" "$green"
printf '%s\r\n' "$at$red" "${at}check.sh: fix the above before pushing" > "$t/red.log"
summary failures-and-gaps "$t/red.log" "$red"
quoted=("${at}skip  tools   a (passed on main abc)" "$at      $nested"
  "${at}FAIL  tools   b [4s]" "$at$nested" "${at}check.sh: fix the above before pushing"
  "${at}(whole output: build/check-fail/1/1.log)")
printf '%s\n' "${quoted[@]}" "$at$green" "${at}check.sh: clean" > "$t/nested.log"
summary nested-earlier "$t/nested.log" "$green"
printf '%s\n' "${quoted[@]}" "${at}ok    fmt [3s]" > "$t/cut.log"
summary no-summary "$t/cut.log" none
summary missing-log "$t/does-not-exist.log" none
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
# A failed order row (tools/gate/order.sh): one line per failed order run.
# order.log and order-whole.log are what check.sh printed and kept for a probe
# whose tests need their order; only the paths, the target and the row's label
# were replaced. The log quotes the last 40 lines of the row's output, so the
# run alone and those in one thread are only in the whole output, which the
# script reads from its working directory.
top=$PWD
mkdir -p "$t/whole/build/check-fail/7" "$t/quoted"
cp "$fx/order-whole.log" "$t/whole/build/check-fail/7/1.log"
order() { # working directory, log: the order notice, its %0A as line breaks
  (cd "$1" && python3 -I "$top/tools/ci/gate_notices.py" "$2") |
    sed -n 's/^::notice title=gate-order-failures:://p' | sed 's/%0A/\n/g'
}
same() { # name, expected, got
  [ "$3" = "$2" ] || { echo "gate_notices_selftest: FAIL: $1"; diff <(echo "$2") <(echo "$3"); bad=1; }
}
set='test    host-test,gpu-v3d,shaderc-online (every tests/ target)'
p="es3_probe | $set"
threads=$(for s in 67 68 69 70 71 72 73; do echo "$p | threads, seed 1751954$s | b_needs_a, c_needs_b"; done)
same "order: the whole output" "$p | alone | b_needs_a, c_needs_b
$p | one thread, seed 175195462 | c_needs_b
$p | one thread, seed 175195463 | c_needs_b
$p | one thread, seed 175195465 | b_needs_a, c_needs_b
$p | threads, seed 175195466 | b_needs_a, c_needs_b
$threads" "$(order "$t/whole" "$top/$fx/order.log")"
cut="only the end of the row's output was read: runs can be missing"
same "order: the quoted lines" "$cut
$threads" "$(order "$t/quoted" "$top/$fx/order.log")"
# the other notices of that run are the ones it had before
others=$(cd "$t/whole" && python3 -I "$top/tools/ci/gate_notices.py" "$top/$fx/order.log" | grep -v '=gate-order-failures::' | cut -d: -f3 | paste -sd' ')
same "order: the other notices" "notice title=gate-scope notice title=gate-failed-rows notice title=gate-slow-rows notice title=gate-summary notice title=gate-failed-details" "$others"
# No notice: the order row passed, a passed binary's lines beside it; the
# order row of a check.sh that a failed row started, a row of the run after it.
label='test    order runs: the test targets the change edits, in other orders'
{ grep '^order  ' "$fx/order.log"; echo "ok    $label [9s]"; echo 'check.sh: clean'; } > "$t/passed.log"
same "order: the row passed" "" "$(order "$t/whole" "$t/passed.log")"
{ cat "$fx/order.log"; echo "FAIL  tools   another row [1s]"; } > "$t/nested-order.log"
same "order: a nested run's row" "" "$(order "$t/whole" "$t/nested-order.log")"
# A run that ended with no failed test named, a binary with no failed run
# named, and more binaries than an annotation holds: each keeps a line while
# there is room, and the rest is counted.
binary() { echo "  FAILED binary $1 (test): passed in the row's order, failed in another (the order lines above); the row: $set"; }
run() { echo "order  $1 (test): FAILED on threads, shuffle seed $2 (the threads' timing is not reproduced by the seed): (cd /work/yakogl && /work/yakogl/x --shuffle-seed $2 ), log /work/yakogl/l.log"; }
{ echo "FAIL  $label [9s]"
  run aborted 5; echo "         thread 'main' (7) panicked at src/a.rs:1:1:"
  echo "         thread 'some::test' (8) panicked at /work/yakogl/src/a.rs:1:1:"
  binary aborted; binary unstarted; } > "$t/few.log"
same "order: no test named" "$cut
aborted | $set | threads, seed 5 | no failed test named, panic in thread some::test
unstarted | $set | no failed run named | no failed test named" "$(order "$t/quoted" "$t/few.log")"
mkdir -p "$t/many/build/check-fail/7"
for b in 1 2 3 4 5; do
  for s in $(seq 10 29); do run "t$b" "$s"; echo "         test a_test ... FAILED"; done
  binary "t$b"
done > "$t/many/build/check-fail/7/1.log"
out=$(order "$t/many" "$top/$fx/order.log")
[ "${#out}" -le 4096 ] && [ "${#out}" -gt 3800 ] || { echo "gate_notices_selftest: FAIL: order: ${#out} characters"; bad=1; }
for b in 1 2 3 4 5; do
  grep "^t$b | .* seed 10 | a_test\$" <<<"$out" > /dev/null || { echo "gate_notices_selftest: FAIL: order: t$b left out"; bad=1; }
done
same "order: the runs left out" "$((100 - $(grep -c ' | a_test$' <<<"$out"))) failed run(s) left out" "$(tail -n 1 <<<"$out")"
[ "$bad" -eq 0 ] && echo "gate_notices_selftest: ok"
exit "$bad"
