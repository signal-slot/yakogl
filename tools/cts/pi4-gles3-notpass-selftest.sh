#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Selftest of tools/cts/pi4-gles3-notpass.py on the fixtures in
# tools/cts/testdata/pi4-gles3-notpass/ (a cut of docs/es3/pi4-gles3-fails.tsv, its console
# messages, the family rules): regenerating gives the expected bytes, every row of the fails
# table is there with a family, and gles3-triage.py --check passes with total = rows. The
# committed docs/es3 tables are not read; the generated file against them (the 'committed
# bytes' assertion) needs a checker row of its own.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
fx=$here/testdata/pi4-gles3-notpass
tmp=$(mktemp -d "${TMPDIR:-/var/tmp}/pi4np.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
python3 "$here/pi4-gles3-notpass.py" --fails "$fx/fails.tsv" --rules "$fx/families.txt" \
  --logs "$fx/log" --out "$tmp/out.tsv"
cmp "$tmp/out.tsv" "$fx/notpass.expected.tsv" || { echo "FAIL: generated file differs" >&2; exit 1; }
rows=$(grep -vc '^#' "$fx/fails.tsv")
out=$(python3 "$here/gles3-triage.py" "$tmp/out.tsv" --check)
echo "$out" | grep -q "^total	$rows\$" || { echo "FAIL: total != $rows" >&2; exit 1; }
if grep -v '^#' "$tmp/out.tsv" | awk -F'\t' 'NF!=4||$4==""||$4=="unassigned"{bad=1} END{exit !bad}'; then
  echo "FAIL: a row lacks a 4th column family" >&2; exit 1
fi
if grep -v '^#' "$tmp/out.tsv" | awk -F'\t' '$1=="NotSupported" && $4 !~ /^(ns-allowed-|.*-ns-gap-)/{bad=1} END{exit !bad}'; then
  echo "FAIL: a NotSupported row is neither ns-allowed nor ns-gap" >&2; exit 1
fi
echo "pi4-gles3-notpass selftest ok ($rows rows)"
