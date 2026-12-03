#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Selftest of tools/cts/pi4-gles3-notpass.py: regenerating docs/es3/pi4-gles3-notpass.tsv
# gives the committed bytes, every row of docs/es3/pi4-gles3-fails.tsv is there with a
# family, and gles3-triage.py --check passes with total 3291.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$here/../..
tmp=$(mktemp -d "${TMPDIR:-/var/tmp}/pi4np.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
python3 "$here/pi4-gles3-notpass.py" --out "$tmp/out.tsv"
cmp "$tmp/out.tsv" "$root/docs/es3/pi4-gles3-notpass.tsv" || { echo "FAIL: generated file differs" >&2; exit 1; }
rows=$(grep -vc '^#' "$root/docs/es3/pi4-gles3-fails.tsv")
out=$(python3 "$here/gles3-triage.py" "$root/docs/es3/pi4-gles3-notpass.tsv" --check)
echo "$out" | grep -q "^total	$rows\$" || { echo "FAIL: total != $rows" >&2; exit 1; }
if grep -v '^#' "$root/docs/es3/pi4-gles3-notpass.tsv" | awk -F'\t' 'NF!=4||$4==""||$4=="unassigned"{bad=1} END{exit !bad}'; then
  echo "FAIL: a row lacks a 4th column family" >&2; exit 1
fi
if grep -v '^#' "$root/docs/es3/pi4-gles3-notpass.tsv" | awk -F'\t' '$1=="NotSupported" && $4 !~ /^(ns-allowed-|.*-ns-gap-)/{bad=1} END{exit !bad}'; then
  echo "FAIL: a NotSupported row is neither ns-allowed nor ns-gap" >&2; exit 1
fi
echo "pi4-gles3-notpass selftest ok ($rows rows)"
