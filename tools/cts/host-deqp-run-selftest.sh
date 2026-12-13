#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# host-deqp-run.sh's case-list selection (LIST_ONLY=1, no CTS, no build): MODULE=gles3
# takes tools/cts/gles3-mustpass.txt, the list the AM62P tree uses, and a FILTER
# group gets every case that list names; GLES3_MUSTPASS=android reads the
# checkout's android lists instead. Synthetic android lists; no count is pinned.
# gate-row: row: tools   host-deqp-run-selftest.sh (host-deqp-run.sh takes its gles3 case list from gles3-mustpass.txt)
# gate-row: run: no_board_env bash tools/cts/host-deqp-run-selftest.sh
# gate-row: reads: tools/cts/*
set -u
here=$(cd "$(dirname "$0")" && pwd)
run=$here/host-deqp-run.sh
t=$(mktemp -d "${TMPDIR:-/tmp}/host-deqp-list.XXXXXX")
trap 'rm -rf "$t"' EXIT
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }

# A group of the committed list, and one of its cases.
group=dEQP-GLES3.functional.attribute_location.bind.
case1=$(grep -m1 -F "$group" "$here/gles3-mustpass.txt")
[ -n "$case1" ] || { echo "FAIL no case of $group in gles3-mustpass.txt"; exit 1; }

# A fake checkout whose android lists lack that case and name one other case.
mkdir -p "$t/cts/android/cts/main"
printf '%s\r\n' dEQP-GLES3.only.android.case > "$t/cts/android/cts/main/gles3-main-2020-03-01.txt"

list() {  # list <out> [env...] -- <filter>
  local out=$1; shift
  env "$@" CTS="$t/cts" OUT="$t/$out" LIST_ONLY=1 MODULE=gles3 "$run" "$FILTER" > "$t/$out.log" 2>&1
}

FILTER=$group
list a GLES3_MUSTPASS= || bad "gles3 list run failed"
grep -qxF "$case1" "$t/a/all.txt" && ok "a group's case of gles3-mustpass.txt is in the list" ||
  bad "case $case1 missing from the list"
grep -qxF dEQP-GLES3.only.android.case "$t/a/all.txt" && bad "android-only case leaked in" || ok "the checkout's android lists are not read by default"
[ "$(sort "$t/a/all.txt" | uniq -d | wc -l)" -eq 0 ] && ok "no duplicate cases" || bad "duplicates"
grep -qF -v "$group" "$t/a/all.txt" && bad "list holds cases outside the filter" || ok "filter narrows the list"

FILTER=dEQP-GLES3.only.
list b GLES3_MUSTPASS=android || bad "android list run failed"
grep -qxF dEQP-GLES3.only.android.case "$t/b/all.txt" && ok "GLES3_MUSTPASS=android reads the android lists (CR stripped)" ||
  bad "android case missing"

FILTER=$group
env CTS="$t/cts" OUT="$t/c" LIST_ONLY=1 "$run" "$group" > "$t/c.log" 2>&1
[ -f "$t/c/all.txt" ] && ! grep -q GLES3 "$t/c/all.txt" && ok "gles2 stays on gles2-mustpass.txt" || bad "gles2 list changed"
exit $fail
