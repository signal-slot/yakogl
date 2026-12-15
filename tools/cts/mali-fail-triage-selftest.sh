#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/mali-fail-triage-selftest.sh
#
# Host-only check of tools/cts/mali-fail-triage.py on the fixtures in
# tools/cts/testdata/mali-fail-triage/: two slices (a forecast refusal, its
# sibling variants and a message-only one, an unforecast refusal, a fault chunk
# with loop cases, plain Fails, a lost chunk). The printed draft must equal
# expected.md byte for byte, carry no address or user@host, name each NEW row
# in a draft issue, and --self-test must pass. A slice that cannot be read
# exits 2. Exits 0 only if every comparison matches and every check line
# runs (tools/selftest_checks.sh).
# gate-row: row: tools   mali-fail-triage-selftest.sh (mali-fail-triage.py drafts the cause table and issue list from slices)
# gate-row: run: selftest_row tools/cts/mali-fail-triage-selftest.sh
# gate-row: reads: docs/notes/mali-gles2-forecast.md src/** tools/cts/mali-deqp-tally.py
# gate-row:   tools/cts/mali-fail-triage.py tools/cts/mali-kmsg.py tools/cts/testdata/mali-deqp/**
# gate-row:   tools/cts/testdata/mali-fail-triage/** tools/selftest_checks.sh
set -u

HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/selftest_checks.sh
. "$HERE/../selftest_checks.sh"
checks_sites ok
TOOL=$HERE/mali-fail-triage.py
DATA=$HERE/testdata/mali-fail-triage
fail=0
ok()  { checks_ran; printf '  ok    %s\n' "$1"; }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }

run() { python3 -I "$TOOL" --forecast "$DATA/forecast.md" --mali-src "$DATA/mali-src.rs" "$@"; }

got=$(run "$DATA"/slices/* 2>&1)
if [ "$got" = "$(cat "$DATA/expected.md")" ]; then ok "output equals expected.md"; else bad "output differs from expected.md"; fi

if grep -Eq '([0-9]{1,3}\.){3}[0-9]{1,3}|[A-Za-z0-9_.-]+@[A-Za-z0-9_.-]+' <<<"$got"; then bad "draft carries an address or user@host"; else ok "no address or user@host"; fi

new=$(grep -c '\*\*NEW\*\*' <<<"$got")
issues=$(grep -c '^### Draft issue:' <<<"$got")
[ "$new" -gt 0 ] && [ "$new" = "$issues" ] && ok "one draft issue per NEW row ($new)" || bad "NEW rows $new, draft issues $issues"

for pat in 'refused MixedPrecision .*yes' 'refused CompareForm .*yes' 'made-up form is not lowered yet .*yes' \
           'hang-risk: fragment loop .*yes' 'fault chunk: mmu_faults .*NEW' 'refused blend_equation_separate .*NEW'; do
    grep -Eq "$pat" <<<"$got" && ok "row: $pat" || bad "no row: $pat"
done

# iMX95 (Zephyr) fixture: S3 has a refusals.tsv; a WDOG3 hang row, a lifetime row, no kmsg/, one slice
# with rows.tsv instead of chunks.tsv. The hang rows are causes that are not Fails.
imx=$(run "$DATA"/imx95/* 2>&1)
if [ "$imx" = "$(cat "$DATA/expected-imx95.md")" ]; then ok "iMX95 output equals expected-imx95.md"; else bad "iMX95 output differs from expected-imx95.md"; fi
for pat in 'hang: WDOG3 feeding stopped \| 2 ' 'hang: lifetime over \| 1 '; do
    grep -Eq "$pat" <<<"$imx" && ok "iMX95 row: $pat" || bad "no iMX95 row: $pat"
done
# refusals.tsv present: only the case listed there is refused, though its row's exit line says first_refused=ARITH
grep -Eq 'unexplained Fail in functional.e \| 1 ' <<<"$imx" && grep -Eq 'made-up form is not lowered yet \| 1 ' <<<"$imx" \
    && ok "refusals.tsv: refused counted per case" || bad "refusals.tsv: refused not counted per case"
grep -q 'Draft issue: .*hang' <<<"$imx" && bad "a hang row opened a draft issue" || ok "no draft issue for a hang row"

# imx95-rows-tsv.py's header (lifetime_s, bbm) in rows.tsv, no chunks.tsv: a hang row still reads as a hang
rw=$(run "$DATA"/imx95-rows/* 2>&1)
if [ "$rw" = "$(cat "$DATA/expected-imx95-rows.md")" ]; then ok "rows.tsv (lifetime_s, bbm header) equals expected-imx95-rows.md"; else bad "rows.tsv (lifetime_s, bbm header) differs from expected-imx95-rows.md"; fi
grep -Eq 'hang: WDOG3 feeding stopped \| 2 ' <<<"$rw" && ok "rows.tsv header: hang row read" || bad "rows.tsv header: hang row not read"

python3 -I "$TOOL" --forecast "$DATA/forecast.md" "$DATA/nope" >/dev/null 2>&1; rc=$?
[ "$rc" = 2 ] && ok "unreadable slice exits 2" || bad "unreadable slice exited $rc"

python3 -I "$TOOL" --self-test >/dev/null 2>&1; rc=$?
[ "$rc" = 0 ] && ok "--self-test" || bad "--self-test exited $rc"

checks_end || fail=$((fail + 1))
if [ "$fail" = 0 ]; then echo "mali-fail-triage-selftest: ok"; exit 0; fi
echo "mali-fail-triage-selftest: $fail failed"
exit 1
