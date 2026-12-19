#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Host only, no cargo: tools/mali/route.sh's per-program watchdog against a
# fake compiler (YAKOGL_MALI_ROUTE_RUNNER) that hangs on one program. The
# hanging program must be recorded as `hang` and every other program of the
# same share and of the other shares must still be measured.
#
#   tools/mali/route-selftest.sh   prints "...: N checks passed"
#
# tools/mali/route.sh's per-program watchdog, against a fake compiler that
# hangs on one program (no cargo).
# gate-row: row: tools   mali route.sh watchdog self-test (a hang is recorded, the share goes on)
# gate-row: run: tools/mali/route-selftest.sh
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/selftest_checks.sh
. "$HERE/../selftest_checks.sh"
tmp=$(mktemp -d "${TMPDIR:-/tmp}/route-selftest-XXXXXX")
trap 'rm -rf "$tmp"' EXIT
checks_sites check
total=0 failed=0

check() {
  checks_ran
  local what=$1 got=$2 want=$3
  total=$((total + 1))
  if [ "$got" = "$want" ]; then
    echo "  ok    $what"
  else
    failed=$((failed + 1))
    echo "  FAIL  $what: got [$got] want [$want]"
  fi
}

# the fake compiler: a program named hang* never answers, the rest answer
cat >"$tmp/fake.sh" <<'FAKE'
#!/bin/bash
while IFS=$'\t' read -r name _; do
  printf 'begin\t%s\n' "$name"
  case "$name" in
    hang*) exec sleep 1000 ;;
  esac
  printf 'measure\t%s\tEQUAL\tdigest\tok\n' "$name"
done <"$YAKOGL_MALI_MEASURE_LIST"
FAKE
chmod +x "$tmp/fake.sh"

mkdir "$tmp/dir"
for n in a b hang1 c d; do
  : >"$tmp/dir/$n.vert"
  : >"$tmp/dir/$n.frag"
done

# one share holds all five programs (--jobs 1): the hang sits in the middle
start=$(date +%s)
YAKOGL_MALI_ROUTE_RUNNER=$tmp/fake.sh "$HERE/route.sh" measure "$tmp/dir" --jobs 1 --timeout 1 >"$tmp/out" 2>"$tmp/err"
check "measure exits 0 with a hang in it" "$?" 0
check "the hang is recorded as hang" "$(awk -F'\t' '$1 == "hang1" {print $2}' "$tmp/out")" hang
check "the other programs are EQUAL" "$(awk -F'\t' '$2 == "EQUAL" {print $1}' "$tmp/out" | tr '\n' ' ')" "a b c d "
check "every program has one row" "$(grep -c . "$tmp/out")" 5
check "the watchdog did not wait for the sleep" "$(($(date +%s) - start < 60))" 1

# two hangs in two shares, and the --timeout default is settable by environment
mkdir "$tmp/dir2"
for n in hang1 hang2 x y; do
  : >"$tmp/dir2/$n.vert"
  : >"$tmp/dir2/$n.frag"
done
YAKOGL_MALI_ROUTE_TIMEOUT=1 YAKOGL_MALI_ROUTE_RUNNER=$tmp/fake.sh "$HERE/route.sh" measure "$tmp/dir2" --jobs 2 >"$tmp/out2" 2>/dev/null
check "two hangs, two shares: both hang" "$(awk -F'\t' '$2 == "hang" {print $1}' "$tmp/out2" | tr '\n' ' ')" "hang1 hang2 "
check "two hangs: the rest finish" "$(awk -F'\t' '$2 == "EQUAL" {print $1}' "$tmp/out2" | tr '\n' ' ')" "x y "

"$HERE/route.sh" measure "$tmp/dir" --timeout 0 >/dev/null 2>&1
check "a timeout of 0 is a usage error" "$?" 2

checks_end || exit 1
[ "$failed" -eq 0 ] || exit 1
echo "route-selftest: $total checks passed"
