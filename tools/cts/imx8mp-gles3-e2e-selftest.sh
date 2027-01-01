#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Host only, no board.
# gate-row: row: tools   imx8mp-gles3-e2e-selftest.sh (the end-of-campaign chain over a synthetic 133-entry campaign)
# gate-row: run: no_board_env bash tools/cts/imx8mp-gles3-e2e-selftest.sh
#
# imx8mp-gles3-e2e-selftest.sh - the end-of-campaign chain over a synthetic complete 133-entry campaign.
#
#   sh tools/cts/imx8mp-gles3-e2e-selftest.sh
#
# Copies the tool scripts (tools/cts/imx8mp-*.py|.sh, check-imx8mp-gles3-tree.py) and the frozen data they read
# (tools/cts/testdata/imx8mp-gles3-e2e/: mustpass list gzipped, tree tables, ROADMAP.md,
# docs/es3-cts-failures.md, the i.MX8MP docs and the three real 9bc82915 slices; no live document is read)
# into a git-free scratch tree under $TMPDIR, adds the 12 synthetic slices and the synthetic ES 2.0 record
# (imx8mp-gles3-synth.py), then runs merge.py --check,
# report.py --date 2026-11-14, redact.py --check, es2-regress.py and acceptance.sh --date 2026-11-14.
# Nothing is written into the repository. Needs TMPDIR (never /tmp), python3, git only if acceptance needs a root.
set -u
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
: "${TMPDIR:?set TMPDIR to a directory (the scratch tree is never written to /tmp)}"
HERE=$(cd "$(dirname "$0")" && pwd)
T=$(mktemp -d "$TMPDIR/imx8mp-e2e.XXXXXX") || exit 2
trap 'rm -rf "$T"' EXIT
fails=0
fail() { echo "FAIL $1"; fails=$((fails + 1)); }
py() { python3 -I "$@"; }

FIX="$HERE/testdata/imx8mp-gles3-e2e"
mkdir -p "$T/tools/cts" || exit 2
# the tools under test are the live scripts; every datum they read is the fixture's frozen copy
for f in "$HERE"/imx8mp-*.py "$HERE"/imx8mp-*.sh "$HERE/check-imx8mp-gles3-tree.py"; do
	cp "$f" "$T/tools/cts/" || exit 2
done
cp -r "$FIX/." "$T/" || exit 2
gzip -dc "$FIX/tools/cts/gles3-mustpass.txt.gz" >"$T/tools/cts/gles3-mustpass.txt" || exit 2
rm -f "$T/tools/cts/gles3-mustpass.txt.gz"
cd "$T" || exit 2
# The frozen 9bc82915 record of e26 is truly short (500 of its 623 mustpass cases began, verdict=done), which
# merge.py --check refuses. That is asserted first; the scratch copy is then completed for the rest of the chain.
R17=tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows17-34
out=$(py tools/cts/imx8mp-gles3-merge.py --check --partial $R17 2>&1); rc=$?
[ $rc -eq 1 ] && grep_text "$out" -q 'FAIL: e26: begun 500 of 623 mustpass' || fail "the recorded short e26 passed --check (rc=$rc)"
awk -F'\t' 'BEGIN { OFS = "\t" } $1 == 26 && $3 == 500 { $3 = 623; $4 += 123 } { print }' $R17/results.tsv >results.e26 && mv results.e26 $R17/results.tsv || exit 2
py tools/cts/imx8mp-gles3-synth.py "$T" || { echo "FAIL synth"; exit 1; }
C=tools/cts
D=$(ls -d $C/log/*-imx8mp-gles3-9bc82915-rows*)
echo "slices: $(echo "$D" | wc -l)"

out=$(py $C/imx8mp-gles3-merge.py --check $D 2>&1); rc=$?
echo "$out" | tail -1
[ $rc -eq 0 ] && grep_text "$out" -q '133 entries with a record: OK' || fail "merge --check rc=$rc"

out=$(py $C/imx8mp-gles3-report.py --date 2026-11-14 $D 2>&1); rc=$?
echo "report: rc=$rc"
[ $rc -eq 0 ] && ! grep_text "$out" -q PARTIAL || fail "report rc=$rc"

py $C/imx8mp-gles3-redact.py --check $C/log/*-imx8mp-gles3-* $C/log/*-imx8mp-es2-* >/dev/null 2>&1 || fail "redact --check"

out=$(py $C/imx8mp-es2-regress.py $C/log/2026-11-imx8mp-es2-9bc82915 2>&1); echo "$out" | tail -1
grep_text "$out" -q '29/29 entries, 0 worse, 0 missing' || fail "es2-regress"

# a broken campaign must fail: with one slice left out, merge --check names the entries without a record
out=$(py $C/imx8mp-gles3-merge.py --check $(echo "$D" | sed 1d) 2>&1); rc=$?
[ $rc -ne 0 ] && grep_text "$out" -q 'no record' || fail "merge --check accepted a campaign with a slice missing (rc=$rc)"

# p1 needs a git root with a base commit: the scratch tree is committed once
git init -q "$T" >/dev/null 2>&1
git -C "$T" add -A >/dev/null 2>&1
git -C "$T" -c user.name=t -c user.email=t@t.invalid commit -q -m base >/dev/null 2>&1
acc=$(bash $C/imx8mp-gles3-acceptance.sh --date 2026-11-14 --since HEAD "$T" 2>&1); echo "$acc"
grep_text "$acc" -q '^summary: 8 ok, 0 FAIL of 8$' || fail "acceptance"
[ $fails -eq 0 ] && echo "e2e selftest: ok" || echo "e2e selftest: $fails FAIL"
[ $fails -eq 0 ]
