#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The library's tests in the Raspberry Pi 4's V3D host configuration
# (`gpu-v3d`: the in-process compiler, no offline table), the GL suite
# (`gl::`, `testutil::`) included: TestGl::shader hands each named shader's
# GLSL ES 1.00 text (testutil::shader_source) to glShaderSource and
# glCompileShader, so the online compiler compiles it as it would an
# application's, and a shader it refuses fails the test with its log.
#
# The tests are three binaries, the library's (the back end's), yakogl-gl's
# (the GL suite) and yakogl-shaderc's (the compiler's own tests), and the
# row's counts are over the three.
#
# Two things keep the row honest. The test count: at least min_tests must
# pass, so a filter or a cfg that drops a population turns the row red. And
# the ignored tests: each is printed with its reason, one line per test, and
# kept in build/check/v3d-ignored.txt (`ignored<TAB><test><TAB><reason>`),
# because an ignore nobody reads is a skip. Tests gated at compile time by
# GPU (`cfg(feature = "gpu-powervr")`, the PowerVR table's own values) are
# not in these binaries and are not listed.
#
# The row's command is check.sh's cargo_test_judged: this script reads the
# tests' output on stdin and cargo_test's status in CARGO_TEST_STATUS.
# gate-row: row: test    host-test,gpu-v3d,shaderc-online,no-shader-table (--lib, GL suite on the online compiler)
# gate-row: run: cargo_test_judged tools/gate/rows/v3d-lib-tests.sh -- --no-fail-fast -p yakogl -p yakogl-gl -p yakogl-shaderc
# gate-row:   --no-default-features
# gate-row:   --features host-test,gpu-v3d,shaderc-online,no-shader-table --lib
# gate-row: scope: v3d local
set -u
config=host-test,gpu-v3d,shaderc-online,no-shader-table
min_tests=2460
ignored=build/check/v3d-ignored.txt
status=${CARGO_TEST_STATUS:?the command of the row, cargo_test_judged, sets it}
# fd 3 is the row's notes in a gate run; by hand, the terminal
{ : >&3; } 2>/dev/null || exec 3>&1
out=$(cat)
grep -m20 -E '^test result|FAILED|panicked' <<<"$out"
mkdir -p "$(dirname "$ignored")" || exit 1
# "test <path> ... ignored, <reason>" (or no reason) -> one TSV row each
printf '%s\n' "$out" | sed -nE \
  -e 's/^test ([^ ]+) \.\.\. ignored, (.*)$/ignored\t\1\t\2/p' \
  -e 's/^test ([^ ]+) \.\.\. ignored$/ignored\t\1\t(no reason given)/p' |
  sort > "$ignored" || exit 1
# The ignored population, by name, never silent: on fd 3, which the log
# prints whatever the row's verdict.
if [ -s "$ignored" ]; then
  echo "      $config: $(wc -l < "$ignored") ignored test(s), listed in $ignored:" >&3
  sed 's/^/      /' "$ignored" >&3
fi
[ "$status" -eq 0 ] || exit 1
passed=$(awk '/^test result: ok\. [0-9]+ passed/ { n += $4; seen = 1 } END { if (seen) print n }' <<<"$out")
if [ -z "$passed" ] || [ "$passed" -lt "$min_tests" ]; then
  echo "only ${passed:-no} test(s) passed; the row expects at least $min_tests"
  exit 1
fi
# The summary's own ignored count must equal the rows written; if not, a
# line format changed and the list is incomplete.
want=$(awk '/^test result: ok\. .* [0-9]+ ignored;/ { for (i = 2; i <= NF; i++) if ($i == "ignored;") n += $(i - 1); seen = 1 } END { if (seen) print n }' <<<"$out")
got=$(wc -l < "$ignored")
if [ "$want" != "$got" ]; then
  echo "the summary says ${want:-?} ignored, $ignored lists $got"
  exit 1
fi
