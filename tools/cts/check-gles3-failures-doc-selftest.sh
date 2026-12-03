#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Selftest of check-gles3-failures-doc.py on the fixtures under
# tools/cts/testdata/gles3-doc/ only: a passing doc, a wrong count, a missing
# family, a family with no rows, a row with no site, one with no issue, and an
# absent section (exit 2). It reads no live document: docs/es3-cts-failures.md
# is checked by the checker's own row (scope es3doc in tools/check.sh).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
chk="$here/check-gles3-failures-doc.py"
fx="$here/testdata/gles3-doc"
tmp=$(mktemp -d "${TMPDIR:-/tmp}/check-gles3-failures-doc.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
fail() { echo "check-gles3-failures-doc-selftest: FAIL: $*" >&2; exit 1; }

# run NAME WANT_EXIT WANT_TEXT
run() {
  rc=0
  python3 -I "$chk" "$fx/$1.md" "$fx/notpass.tsv" "$fx/families.txt" >"$tmp/out" 2>&1 || rc=$?
  [ "$rc" = "$2" ] || { cat "$tmp/out" >&2; fail "$1: exit $rc, want $2"; }
  grep -q "$3" "$tmp/out" || { cat "$tmp/out" >&2; fail "$1: output lacks '$3'"; }
}
run pass 0 "ok, 2 families, 3 rows"
run count 1 "table says 3, triage counts 2"
run missing 1 "family 'FAM-b' (1 rows) is missing"
run extra 1 "'FAM-c' names a family with no rows"
run nosite 1 "has no file:line site"
run noissue 1 "has no #NNN"
run absent 2 "section '## AM62P failures by cause family' is absent"

echo "check-gles3-failures-doc-selftest: ok"
