#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: tools/probes/verdin_imx95/imx95_scmi/check.sh
# gate-reads: tools/probes/verdin_imx95/imx95_scmi/expected.txt
# gate-reads: tools/probes/verdin_imx95/imx95_scmi/testdata/console-pass.txt
# Host selftest of check.sh on canned consoles (testdata/): the canned pass
# matches expected.txt; a changed value, a missing key, a FAIL verdict and a
# bad expectation line each fail with their own line.
set -eu
# grep_text <text> <grep argument>...: grep over <text>, given to grep as a
# here-document. Through a pipe (printf ... | grep -q), a grep that stops at
# its first match leaves printf writing to a closed pipe: "write error:
# Broken pipe" on stderr, or a false status under pipefail. POSIX sh has no
# here-string.
grep_text() {
  _grep_text=$1
  shift
  grep "$@" <<GREP_TEXT_EOF
$_grep_text
GREP_TEXT_EOF
}
here=$(cd "$(dirname "$0")" && pwd)
t=$(mktemp -d "${TMPDIR:-/tmp}/vi95scmi.XXXXXX")
trap 'rm -rf "$t"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }
good=$here/testdata/console-pass.txt

out=$(sh "$here/check.sh" "$good") || fail "the canned pass did not pass: $out"
grep_text "$out" -qx 'imx95_scmi check: 24 expected, 24 match, 0 differ, 0 missing; verdict PASS' ||
    fail "summary: $out"

# a level another agent lowered
sed 's/perf 12 level = 3/perf 12 level = 2/' "$good" > "$t/differ"
if out=$(sh "$here/check.sh" "$t/differ"); then fail "a changed value passed"; fi
grep_text "$out" -qx 'differs: perf 12 level = 2 (want 3)' || fail "differ line: $out"

# a clock whose line is not there
grep -v 'clk 155 permissions' "$good" > "$t/missing"
if out=$(sh "$here/check.sh" "$t/missing"); then fail "a missing key passed"; fi
grep_text "$out" -qx 'missing: clk 155 permissions' || fail "missing line: $out"

# the probe's own FAIL
sed 's/imx95_scmi: PASS .*/imx95_scmi: FAIL rc -5: the base protocol did not answer (1 facts)/' "$good" > "$t/fail"
if out=$(sh "$here/check.sh" "$t/fail"); then fail "a FAIL verdict passed"; fi
grep_text "$out" -q 'verdict FAIL$' || fail "verdict: $out"

# an expectation line without a tab
printf 'base agent 2 AP-NS\n' > "$t/exp"
if out=$(sh "$here/check.sh" "$good" "$t/exp"); then fail "a bad expectation passed"; fi
grep_text "$out" -q '^expected.txt: bad line' || fail "bad line: $out"

# usage
if sh "$here/check.sh" 2>/dev/null; then fail "no argument passed"; else [ $? = 2 ] || fail "usage exit"; fi

echo "imx95_scmi check selftest: ok"
