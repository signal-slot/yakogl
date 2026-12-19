#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of tools/env/build-cache-units.sh: fake trees of both cargo
# build-dir layouts under $TMPDIR with chosen read and write times. It
# deletes only inside those trees.
#
# build-cache-units.sh on fake trees of both cargo build-dir layouts: used
# units stay file by file, unused units go whole, --dry-run and noatime
# remove nothing.
# gate-row: row: tools   build-cache-units.sh (old and new build-dir layout, --dry-run, noatime; fake tree)
# gate-row: run: bash tools/env/build_cache_units_selftest.sh

set -u
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
prog=$here/build-cache-units.sh
work=$(mktemp -d "${TMPDIR:-/tmp}/build_cache_units_selftest.XXXXXX") || exit 1
trap 'rm -rf -- "$work"' EXIT
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }
check() { # name, command...
  local n=$1
  shift
  if "$@"; then ok "$n"; else bad "$n"; fi
}
export YAKOGL_CACHE_MOUNT_OPTIONS=rw,relatime

# The last write is NEW; the cut is two days before it.
NEW='2026-03-10 12:00:00 UTC'
READ='2026-03-09 12:00:00 UTC' # after the cut
OLD='2026-02-01 12:00:00 UTC'  # before the cut

# mk <atime> <mtime> <path>: a file of 1 KiB with those times.
mk() {
  mkdir -p "$(dirname "$3")"
  head -c 1024 /dev/zero > "$3"
  touch -a -d "$1" "$3"
  touch -m -d "$2" "$3"
}

# build <root>: the same units in both layouts. Hashes: a1.. used by a read,
# b2.. used by a write, c3.. unused, d4.. unused.
build_old() {
  local r=$1/debug h
  for h in "a1a1a1a1a1a1a1a1|$READ|$OLD" "b2b2b2b2b2b2b2b2|$OLD|$READ" \
    "c3c3c3c3c3c3c3c3|$OLD|$OLD" "d4d4d4d4d4d4d4d4|$OLD|$OLD"; do
    IFS="|" read -r hash at mt <<< "$h"
    mk "$at" "$mt" "$r/.fingerprint/foo-$hash/lib-foo"
    mk "$OLD" "$OLD" "$r/.fingerprint/foo-$hash/lib-foo.json"
    mk "$OLD" "$OLD" "$r/deps/libfoo-$hash.rlib"
    mk "$OLD" "$OLD" "$r/deps/libfoo-$hash.rmeta"
    mk "$OLD" "$OLD" "$r/deps/foo-$hash.d"
    mk "$OLD" "$OLD" "$r/build/foo-$hash/out/gen.rs"
  done
  mk "$OLD" "$OLD" "$r/deps/libother-eeeeeeeeeeeeeeee.rlib"
  mk "$OLD" "$NEW" "$r/foo.d" # the last write
  mk "$OLD" "$OLD" "$r/incremental/foo-xx/s-1/dep-graph.bin"
  mk "$READ" "$OLD" "$r/incremental/foo-xx/s-2/query-cache.bin"
}
build_new() {
  local r=$1/debug h
  for h in "a1a1a1a1a1a1a1a1|$READ|$OLD" "b2b2b2b2b2b2b2b2|$OLD|$READ" \
    "c3c3c3c3c3c3c3c3|$OLD|$OLD" "d4d4d4d4d4d4d4d4|$OLD|$OLD"; do
    IFS="|" read -r hash at mt <<< "$h"
    mk "$at" "$mt" "$r/build/foo/$hash/fingerprint/lib-foo"
    mk "$OLD" "$OLD" "$r/build/foo/$hash/fingerprint/lib-foo.json"
    mk "$OLD" "$OLD" "$r/build/foo/$hash/out/libfoo-$hash.rlib"
    mk "$OLD" "$OLD" "$r/build/foo/$hash/run/stdout"
    mk "$OLD" "$OLD" "$r/deps/libfoo-$hash.rlib"
  done
  mk "$OLD" "$OLD" "$r/deps/libother-eeeeeeeeeeeeeeee.rlib"
  mk "$OLD" "$NEW" "$r/foo.d" # the last write
  mk "$OLD" "$OLD" "$r/incremental/foo-xx/s-1/dep-graph.bin"
  mk "$READ" "$OLD" "$r/incremental/foo-xx/s-2/query-cache.bin"
}

snapshot() { find "$1" \( -type f -o -type d \) | LC_ALL=C sort; }
gone() { local p; for p in "$@"; do [ ! -e "$p" ] || return 1; done; }
kept() { local p; for p in "$@"; do [ -e "$p" ] || return 1; done; }

# --- old layout
o=$work/old
build_old "$o"
snapshot "$o" > "$work/old.before"
"$prog" --dry-run "$o" > "$work/old.dry" 2>&1
check "old layout: --dry-run removes nothing" bash -c "snapshot() { find \"\$1\" \\( -type f -o -type d \\) | LC_ALL=C sort; }; [ \"\$(snapshot '$o')\" = \"\$(cat '$work/old.before')\" ]"
check "old layout: --dry-run lists an unused unit and the bytes" \
  bash -c "grep -q 'would remove .*/.fingerprint/foo-c3c3c3c3c3c3c3c3\$' '$work/old.dry' && grep -Eq 'would remove 2 unused units .*: [1-9][0-9]* bytes' '$work/old.dry'"
"$prog" "$o" > "$work/old.out" 2>&1
check "old layout: the run exits cleanly and says what it removed" grep -q '^removed 2 unused units and the incremental files as old: ' "$work/old.out"
check "old layout: df lines before and after" test "$(grep -c '^ *Size\|^ *[0-9.]*[KMGT]* ' "$work/old.out")" -ge 2
for h in a1a1a1a1a1a1a1a1 b2b2b2b2b2b2b2b2; do
  check "old layout: used unit $h stays file by file" kept \
    "$o/debug/.fingerprint/foo-$h/lib-foo" "$o/debug/.fingerprint/foo-$h/lib-foo.json" \
    "$o/debug/deps/libfoo-$h.rlib" "$o/debug/deps/libfoo-$h.rmeta" "$o/debug/deps/foo-$h.d" \
    "$o/debug/build/foo-$h/out/gen.rs"
done
for h in c3c3c3c3c3c3c3c3 d4d4d4d4d4d4d4d4; do
  check "old layout: unused unit $h goes completely" gone \
    "$o/debug/.fingerprint/foo-$h" "$o/debug/deps/libfoo-$h.rlib" "$o/debug/deps/libfoo-$h.rmeta" \
    "$o/debug/deps/foo-$h.d" "$o/debug/build/foo-$h"
done
check "old layout: a file of another hash stays" kept "$o/debug/deps/libother-eeeeeeeeeeeeeeee.rlib" "$o/debug/foo.d"
check "old layout: old incremental file goes, read one stays" bash -c "[ ! -e '$o/debug/incremental/foo-xx/s-1' ] && [ -e '$o/debug/incremental/foo-xx/s-2/query-cache.bin' ]"

# --- new layout
n=$work/new
build_new "$n"
snapshot "$n" > "$work/new.before"
"$prog" --dry-run "$n" > "$work/new.dry" 2>&1
check "new layout: --dry-run removes nothing" bash -c "snapshot() { find \"\$1\" \\( -type f -o -type d \\) | LC_ALL=C sort; }; [ \"\$(snapshot '$n')\" = \"\$(cat '$work/new.before')\" ]"
check "new layout: --dry-run lists an unused unit and the bytes" \
  bash -c "grep -q 'would remove .*/build/foo/c3c3c3c3c3c3c3c3\$' '$work/new.dry' && grep -Eq 'would remove 2 unused units .*: [1-9][0-9]* bytes' '$work/new.dry'"
"$prog" "$n" > "$work/new.out" 2>&1
check "new layout: the run says what it removed" grep -q '^removed 2 unused units and the incremental files as old: ' "$work/new.out"
for h in a1a1a1a1a1a1a1a1 b2b2b2b2b2b2b2b2; do
  check "new layout: used unit $h stays file by file" kept \
    "$n/debug/build/foo/$h/fingerprint/lib-foo" "$n/debug/build/foo/$h/fingerprint/lib-foo.json" \
    "$n/debug/build/foo/$h/out/libfoo-$h.rlib" "$n/debug/build/foo/$h/run/stdout" "$n/debug/deps/libfoo-$h.rlib"
done
for h in c3c3c3c3c3c3c3c3 d4d4d4d4d4d4d4d4; do
  check "new layout: unused unit $h goes completely" gone "$n/debug/build/foo/$h" "$n/debug/deps/libfoo-$h.rlib"
done
check "new layout: a file of another hash stays" kept "$n/debug/deps/libother-eeeeeeeeeeeeeeee.rlib" "$n/debug/foo.d"
check "new layout: old incremental file goes, read one stays" bash -c "[ ! -e '$n/debug/incremental/foo-xx/s-1' ] && [ -e '$n/debug/incremental/foo-xx/s-2/query-cache.bin' ]"

# --- noatime removes nothing, in either layout
for l in old new; do
  d=$work/na-$l
  "build_$l" "$d"
  snapshot "$d" > "$work/na-$l.before"
  YAKOGL_CACHE_MOUNT_OPTIONS=rw,noatime,nosuid "$prog" "$d" > "$work/na-$l.out" 2>&1
  check "noatime ($l layout): nothing is removed" bash -c "snapshot() { find \"\$1\" \\( -type f -o -type d \\) | LC_ALL=C sort; }; [ \"\$(snapshot '$d')\" = \"\$(cat '$work/na-$l.before')\" ]"
  check "noatime ($l layout): says so" grep -q 'mounted noatime' "$work/na-$l.out"
done

# --- a write after now is not the last write
f=$work/future
build_old "$f"
mk "$OLD" "2099-01-01 00:00:00 UTC" "$f/debug/future.stamp"
"$prog" "$f" > "$work/future.out" 2>&1
check "a time after now is not the last write" gone "$f/debug/.fingerprint/foo-c3c3c3c3c3c3c3c3"

# --- empty and missing caches
mkdir "$work/empty"
check "an empty cache removes nothing and says so" bash -c "'$prog' '$work/empty' | grep -q 'is empty'"
check "a missing cache is not an error" bash -c "'$prog' '$work/none' | grep -q 'no build cache yet'"
check "no target dir is a usage error" bash -c "'$prog' >/dev/null 2>&1; [ \$? -eq 2 ]"

exit $fail
