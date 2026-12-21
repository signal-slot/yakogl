#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Host self-test of ref71-check.sh on synthetic report text: a regression of a listed scene exits 1 and names it, a clean
# report exits 0. Needs no glmark2 checkout and no build.
set -u
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d "${TMPDIR:-/tmp}/ref71_check_selftest.XXXXXX") || exit 1
trap 'rm -rf "$tmp"' EXIT
fail=0
ok() { echo "ok: $1"; }
bad() { echo "FAIL: $1"; fail=1; }

report() { # <cell of scene a> <cell of scene b>
  printf '### Scenes\n\n| # | entry | v3d71: status |\n|---|---|---|\n'
  printf '| 0 | `a:x=1` | %s |\n| 1 | `b` | %s |\n\n### Findings\n\n| 9 | `c` | ok, 3, 3, 9, 9, 0 |\n' "$1" "$2"
}
printf 'a:x=1\nb\n' > "$tmp/expect"

check() { # <name> <want rc> <want text> <report> [expect file]
  out=$(REF71_EXPECT="${5:-$tmp/expect}" bash "$here/ref71-check.sh" "$4" 2>&1)
  rc=$?
  if [ "$rc" -eq "$2" ] && grep -q -- "$3" <<<"$out"; then ok "$1"; else bad "$1 (rc $rc: $out)"; fi
}

report 'ok, 3, 3, 0, 0, 0' 'ok, 3, 6, 0, 0, 0' > "$tmp/clean.txt"
check "clean report: exit 0" 0 "2 listed scenes" "$tmp/clean.txt"

report 'ok, 3, 3, 1, 0, 0' 'ok, 3, 6, 0, 0, 0' > "$tmp/refused.txt"
check "a refused draw: exit 1 naming the scene" 1 "FAIL: a:x=1: refused=1" "$tmp/refused.txt"

report 'ok, 3, 3, 0, 0, 0' 'ok, 3, 6, 0, 3, 0' > "$tmp/glerr.txt"
check "a GL error: exit 1 naming the scene" 1 "FAIL: b: GL errors=3" "$tmp/glerr.txt"

report 'ok, 3, 3, 0, 0, 0' '**no end** (rc 1)' > "$tmp/noend.txt"
check "no end line: exit 1" 1 "FAIL: b: no ok end line" "$tmp/noend.txt"

printf '### Scenes\n\n| 0 | `a:x=1` | ok, 3, 3, 0, 0, 0 |\n' > "$tmp/missing.txt"
check "a listed scene missing from the table: exit 1" 1 "FAIL: b: not in the report" "$tmp/missing.txt"

printf 'a:x=1\n' > "$tmp/expect-a"
check "a scene outside the file is not checked" 0 "1 listed scenes" "$tmp/glerr.txt" "$tmp/expect-a"

printf '### Findings\n| 0 | `a:x=1` | ok, 3, 3, 0, 0, 0 |\n' > "$tmp/notable.txt"
check "no Scenes table: exit 1" 1 "no Scenes table" "$tmp/notable.txt"

# the picture flag is gone: a line carrying it is an unknown flag
printf 'a:x=1\tnonblack\n' > "$tmp/expect-nb"
check "the removed nonblack flag: exit 1" 1 "unknown flag" "$tmp/clean.txt" "$tmp/expect-nb"

printf 'a:x=1\tgreen\n' > "$tmp/expect-bad"
check "an unknown flag: exit 1" 1 "unknown flag" "$tmp/clean.txt" "$tmp/expect-bad"

out=$(env -u GLMARK2_SRC bash "$here/ref71-check.sh" --run 2>&1)
rc=$?
if [ "$rc" -eq 3 ] && grep -q "gap: GLMARK2_SRC" <<<"$out"; then ok "--run without GLMARK2_SRC: exit 3 naming it"; else bad "--run gap (rc $rc: $out)"; fi

out=$(bash "$here/ref71-check.sh" 2>&1)
rc=$?
if [ "$rc" -eq 2 ] && grep -q Usage <<<"$out"; then ok "no arguments: usage, exit 2"; else bad "usage (rc $rc: $out)"; fi

# the committed expectation file parses: every line is a scene name alone
if grep -v '^#' "$here/ref71-expect.txt" | grep -v '^$' | awk -F'\t' 'NF > 1 { exit 1 }'; then
  ok "ref71-expect.txt: scene names only"
else
  bad "ref71-expect.txt has a malformed line"
fi
exit $fail
