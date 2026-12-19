#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of deqp-host-measure.sh --refusals FILE: the run and extract
# stages over a three-case fixture (testdata/host-measure-refusals/) with a
# fake deqp-gles2 (DEQP_RUNNER), no CTS build. Checks that FILE has one
# "<case>\t<text or PASS/OK>\t<site>" line per case, sorted by case name, and
# that measure.tsv is still written. No count of cases is pinned.
#
# tools/mali/test-host-measure-refusals.sh: deqp-host-measure.sh --refusals
# writes one sorted "<case>\t<text or PASS/OK>\t<site>" line per case (fake
# deqp-gles2 over a fixture, no CTS build). Host only.
# gate-row: row: tools   deqp-host-measure.sh --refusals self-test (TSV format on a fixture)
# gate-row: run: tools/mali/test-host-measure-refusals.sh
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
FIX=$HERE/testdata/host-measure-refusals
tmp=$(mktemp -d "${TMPDIR:-/tmp}/host-measure-refusals-XXXXXX")
trap 'rm -rf "$tmp"' EXIT
fail=0
bad() { echo "test-host-measure-refusals: FAIL: $*" >&2; fail=1; }

mkdir "$tmp/slice"
cp "$FIX/refusals.tsv" "$FIX/results.tsv" "$tmp/slice/"
for st in run extract; do
	DEQP_RUNNER=$FIX/runner.sh bash "$HERE/deqp-host-measure.sh" --out "$tmp/out" \
		--slice "$tmp/slice" --cases "$FIX/cases.txt" --jobs 1 --stage $st \
		--refusals "$tmp/refusals.tsv" > "$tmp/$st.log" 2>&1 || { bad "stage $st exited non-zero"; cat "$tmp/$st.log" >&2; }
done

[ -f "$tmp/out/measure.tsv" ] || bad "measure.tsv missing"
[ -f "$tmp/refusals.tsv" ] || { bad "refusals file missing"; exit 1; }
awk -F'\t' 'NF != 3 { exit 1 }' "$tmp/refusals.tsv" || bad "a line does not have 3 tab-separated fields"
cut -f1 "$tmp/refusals.tsv" | LC_ALL=C sort -c || bad "lines are not sorted by case name"
# every case of the list has a line
while read -r c; do
	[ -n "$c" ] || continue
	grep -q "^$c	" "$tmp/refusals.tsv" || bad "no line for $c"
done < "$FIX/cases.txt"
grep -q '^dEQP-GLES2.fix.a_passes	PASS	$' "$tmp/refusals.tsv" || bad "a passing case is not marked PASS"
grep -q '^dEQP-GLES2.fix.b_refused	an integer or boolean value	' "$tmp/refusals.tsv" ||
	bad "a refused case does not carry the refusal text"
[ "$fail" = 0 ] && echo "test-host-measure-refusals: ok"
exit "$fail"
