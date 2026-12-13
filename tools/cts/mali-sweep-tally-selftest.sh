#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: tools/cts/mali-sweep-tally.py
# gate-reads: tools/cts/testdata/mali-sweep-tally/log/2026-11-t6-sweep-1a22bd38/sweep-1.verdicts.txt
# gate-reads: tools/cts/testdata/mali-sweep-tally/log/2026-11-t6-sweep336/sweep-1.verdicts.txt
# Selftest of mali-sweep-tally.py: the 1a22bd38 record's tally, the diff of
# 2026-11-t6-sweep336 against it, a broken summary, and identical files.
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
tool="$here/mali-sweep-tally.py"
old="$here/testdata/mali-sweep-tally/log/2026-11-t6-sweep-1a22bd38/sweep-1.verdicts.txt"
mid="$here/testdata/mali-sweep-tally/log/2026-11-t6-sweep336/sweep-1.verdicts.txt"
tmp=$(mktemp -d -t mali-sweep-tally.XXXXXX)
trap 'rm -rf "$tmp"' EXIT
fail() { echo "mali-sweep-tally-selftest: FAIL: $*" >&2; exit 1; }
run() { python3 -I "$tool" "$@"; }
tab=$(printf '\t')

out=$(run "$old") || fail "1a22bd38 record rejected"
want="panthor-gltest: 256 case(s) run: FAIL 3, NO-CASE 73, PASS 165, REFUSED 6, SKIP 9"
grep_text "$out" -qxF "$want" || fail "tally is not '$want'"

out=$(run --against "$old" "$mid") || fail "diff of sweep336 against 1a22bd38 failed"
grep_text "$out" -q '^Changed cases: [1-9]' || fail "sweep336 shows no changed case"
grep_text "$out" -qx "NO-CASE${tab}73${tab}80${tab}+7" || fail "NO-CASE delta is not 73 -> 80"
out=$(run --markdown --against "$old" "$mid") || fail "markdown diff failed"
grep_text "$out" -qF '| verdict | old | new | delta |' || fail "markdown delta table missing"

sed 's/^\(panthor-gltest: 256 case(s) run:\) FAIL 3,/\1 FAIL 4,/' "$old" >"$tmp/broken.txt"
if run "$tmp/broken.txt" >/dev/null 2>&1; then fail "a broken summary was accepted"; fi
grep -v 'case(s) run' "$old" >"$tmp/nosum.txt"
if run "$tmp/nosum.txt" >/dev/null 2>&1; then fail "a missing summary was accepted"; fi

cp "$old" "$tmp/same.txt"
out=$(run --against "$old" "$tmp/same.txt") || fail "identical files failed"
grep_text "$out" -q '^Changed cases: 0' || fail "identical files show changed cases"
grep_text "$out" -q '^New cases.*: 0$' || fail "identical files show new cases"
grep_text "$out" -q '^Removed cases.*: 0$' || fail "identical files show removed cases"
if grep_text "$out" -q "${tab}[+-][1-9]"; then fail "identical files show a class delta"; fi
echo "mali-sweep-tally-selftest: ok"
