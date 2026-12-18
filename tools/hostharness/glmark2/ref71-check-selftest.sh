#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Host self-test of ref71-check.sh on synthetic report text and run
# directories: a regression of a listed scene exits 1 and names it, a clean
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

check() { # <name> <want rc> <want text> <report> [run dir] [expect file]
  out=$(REF71_EXPECT="${6:-$tmp/expect}" bash "$here/ref71-check.sh" "$4" ${5:+"$5"} 2>&1)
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
check "a scene outside the file is not checked" 0 "1 listed scenes" "$tmp/glerr.txt" "" "$tmp/expect-a"

printf '### Findings\n| 0 | `a:x=1` | ok, 3, 3, 0, 0, 0 |\n' > "$tmp/notable.txt"
check "no Scenes table: exit 1" 1 "no Scenes table" "$tmp/notable.txt"

# nonblack: the picture line of logs/v3d71/<#>.log
printf 'a:x=1\tnonblack\n' > "$tmp/expect-nb"
mkdir -p "$tmp/run/logs/v3d71"
echo 'glmark2-picture: [a] x=1: 8x8; probes c 0; crc16 1, crc16q 1; mean 0 0 0; black yes' > "$tmp/run/logs/v3d71/0.log"
check "a black picture flagged nonblack: exit 1" 1 "FAIL: a:x=1: the picture is black" "$tmp/clean.txt" "$tmp/run" "$tmp/expect-nb"
echo 'glmark2-picture: [a] x=1: 8x8; probes c 0; crc16 1, crc16q 1; mean 9 9 9; black no' > "$tmp/run/logs/v3d71/0.log"
check "a lit picture flagged nonblack: exit 0" 0 "1 listed scenes" "$tmp/clean.txt" "$tmp/run" "$tmp/expect-nb"
rm "$tmp/run/logs/v3d71/0.log"
check "no picture line: exit 1" 1 "no glmark2-picture line" "$tmp/clean.txt" "$tmp/run" "$tmp/expect-nb"
check "nonblack without a run directory: exit 1" 1 "give the run directory" "$tmp/clean.txt" "" "$tmp/expect-nb"

printf 'a:x=1\tgreen\n' > "$tmp/expect-bad"
check "an unknown flag: exit 1" 1 "unknown flag" "$tmp/clean.txt" "" "$tmp/expect-bad"

out=$(env -u GLMARK2_SRC bash "$here/ref71-check.sh" --run 2>&1)
rc=$?
if [ "$rc" -eq 3 ] && grep -q "gap: GLMARK2_SRC" <<<"$out"; then ok "--run without GLMARK2_SRC: exit 3 naming it"; else bad "--run gap (rc $rc: $out)"; fi

out=$(bash "$here/ref71-check.sh" 2>&1)
rc=$?
if [ "$rc" -eq 2 ] && grep -q Usage <<<"$out"; then ok "no arguments: usage, exit 2"; else bad "usage (rc $rc: $out)"; fi

# the committed expectation file parses: every line is a name with at most a known flag
if grep -v '^#' "$here/ref71-expect.txt" | grep -v '^$' | awk -F'\t' 'NF > 2 || (NF == 2 && $2 != "nonblack") { exit 1 }'; then
  ok "ref71-expect.txt: names and known flags only"
else
  bad "ref71-expect.txt has a malformed line"
fi
exit $fail
