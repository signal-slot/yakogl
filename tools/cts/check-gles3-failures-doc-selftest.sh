#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Selftest of check-gles3-failures-doc.py on the fixtures under
# tools/cts/testdata/gles3-doc/ only: a passing doc, a wrong count, a missing
# family, a family with no rows, a row with no site, one with no issue, an
# absent section (exit 2), and the no-argument defaults run in a throwaway tree
# that holds the fixtures at the default paths. It reads no live document: the
# live docs/es3-cts-failures.md is checked by the checker's own row in
# tools/check.sh (scope es3doc, which an edit of that document reaches). Until
# 2026-12-03 this self-test also pinned the live document "as it is today", so a
# docs-only edit (c35b3702) passed its own gate and turned main red.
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

# No arguments: the defaults (paths from the repository root the checker sits
# in) are read. The checker and the triage it imports are copied into a
# throwaway tree whose default paths hold the fixtures, so the defaults are
# tested without reading the live files: the passing fixture gives exit 0, the
# wrong count exit 1.
t="$tmp/tree"
mkdir -p "$t/docs/es3" "$t/tools/cts"
cp "$chk" "$here/gles3-triage.py" "$t/tools/cts/"
cp "$fx/notpass.tsv" "$t/docs/es3/am62p-gles3-notpass.tsv"
cp "$fx/families.txt" "$t/tools/cts/am62p-gles3-families.txt"
# defaults NAME WANT_EXIT WANT_TEXT
defaults() {
  cp "$fx/$1.md" "$t/docs/es3-cts-failures.md"
  rc=0
  python3 -I "$t/tools/cts/check-gles3-failures-doc.py" >"$tmp/out" 2>&1 || rc=$?
  [ "$rc" = "$2" ] || { cat "$tmp/out" >&2; fail "defaults $1: exit $rc, want $2"; }
  grep -q "$3" "$tmp/out" || { cat "$tmp/out" >&2; fail "defaults $1: output lacks '$3'"; }
}
defaults pass 0 "ok, 2 families, 3 rows"
defaults count 1 "table says 3, triage counts 2"
echo "check-gles3-failures-doc-selftest: ok"
