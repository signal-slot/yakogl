#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of the gate's build-directory pruning (YAKOGL_CHECK_PRUNE=1):
# tools/gate/set_prune.sh on a fake gate target, the hold that
# tools/gate/cargo.sh's cargo takes on a build directory (gate_set_hold), and
# check.sh's prune_sets and lane_writer_sets, taken from check.sh as they
# are. It removes only inside its own directory under build/check.
#
# The fake target holds builds a, b, c (oldest use first), a directory that
# is not a cargo target, a symbolic link to a build outside the target, and
# the base target's own files. --free-below 0 never acts; a figure above any
# disk's free space removes every build that may go, least recently used
# first, and keeps the ones held by a process, named by --keep, not a cargo
# target, or a link.
#
# the build-directory pruning of a full run on a small disk
# (YAKOGL_CHECK_PRUNE=1): set_prune.sh, cargo.sh's hold on a build
# directory, and check.sh's prune_sets and lane_writer_sets
# gate-row: row: tools   gate build-directory pruning: idle builds go least recently used first (set_prune_selftest.sh)
# gate-row: run: tools/gate/set_prune_selftest.sh
set -u
cd "$(dirname "$0")/../.." || exit 2
top=$PWD
# shellcheck source=tools/selftest_checks.sh
. tools/selftest_checks.sh
checks_sites check has
fails=0
check() {
  checks_ran
  if [ "$2" -eq 0 ]; then echo "ok: $1"; else echo "FAIL: $1"; fails=$((fails + 1)); fi
}
# has <what> <ERE> <text>: a line of the text matches
has() {
  checks_ran
  local rc
  grep -qE -- "$2" <<<"$3"
  rc=$?
  check "$1" "$rc"
  [ "$rc" -eq 0 ] || printf '%s\n' "$3" | tail -20 | sed 's/^/    /'
}
mkdir -p build/check || exit 2
tmp=$(mktemp -d build/check/set-prune-selftest.XXXXXX) || exit 2
tmp=$(cd "$tmp" && pwd -P)
holder=
trap '[ -z "$holder" ] || kill "$holder" 2>/dev/null; rm -rf -- "$tmp"' EXIT
prune=$top/tools/gate/set_prune.sh
ALL=999999999 # GiB: more than any disk has free

# mk: a fresh fake gate target at $tmp/target
T=$tmp/target
mk() {
  local b i=0
  rm -rf -- "$T" "$tmp/outside"
  mkdir -p "$T/set/.held" "$T/debug" "$tmp/outside/out"
  : > "$T/CACHEDIR.TAG"
  echo base > "$T/debug/base-file"
  for b in a b c; do
    mkdir -p "$T/set/$b/test/deps"
    : > "$T/set/$b/CACHEDIR.TAG"
    head -c 200000 /dev/zero > "$T/set/$b/test/deps/t-0123"
    : > "$T/set/.held/$b"
    i=$((i + 1))
    touch -d "2026-01-0$i 00:00" "$T/set/.held/$b"
  done
  mkdir -p "$T/set/notcargo"
  echo x > "$T/set/notcargo/file"
  : > "$tmp/outside/out/CACHEDIR.TAG"
  ln -s "$tmp/outside/out" "$T/set/link"
}

# never below 0 GiB: nothing happens and nothing is printed
mk
out=$(bash "$prune" "$T" --free-below 0 2>&1)
check "free-below 0: exit 0" $?
check "free-below 0: prints nothing" "$([ -z "$out" ] && echo 0 || echo 1)"
check "free-below 0: every build stays" "$([ -d "$T/set/a" ] && [ -d "$T/set/b" ] && [ -d "$T/set/c" ] && echo 0 || echo 1)"

# below the figure: every build that may go, least recently used first
mk
out=$(bash "$prune" "$T" --free-below "$ALL" 2>&1)
check "below: exit 0" $?
has "below: a removed" '^set_prune.sh: removed set/a \(' "$out"
check "below: oldest first (a, b, c)" \
  "$([ "$(grep -o 'removed set/[a-z]*' <<<"$out" | paste -sd' ')" = 'removed set/a removed set/b removed set/c' ] && echo 0 || echo 1)"
has "below: a summary line" '^set_prune.sh: .* GiB free was below [0-9]+ GiB: removed 3 set\(s\)' "$out"
check "below: the builds are gone" "$([ ! -e "$T/set/a" ] && [ ! -e "$T/set/b" ] && [ ! -e "$T/set/c" ] && echo 0 || echo 1)"
check "below: not a cargo target: stays" "$([ -f "$T/set/notcargo/file" ] && echo 0 || echo 1)"
check "below: a link stays, and what it points to" "$([ -L "$T/set/link" ] && [ -f "$tmp/outside/out/CACHEDIR.TAG" ] && echo 0 || echo 1)"
check "below: the base target stays" "$([ -f "$T/debug/base-file" ] && [ -f "$T/CACHEDIR.TAG" ] && echo 0 || echo 1)"

# the order follows the hold file's mtime, not the name
mk
touch -d "2026-02-01 00:00" "$T/set/.held/a"
out=$(bash "$prune" "$T" --free-below "$ALL" 2>&1)
check "order: a used last goes last" \
  "$([ "$(grep -o 'removed set/[a-z]*' <<<"$out" | paste -sd' ')" = 'removed set/b removed set/c removed set/a' ] && echo 0 || echo 1)"

# --keep
mk
out=$(bash "$prune" "$T" --free-below "$ALL" --keep b 2>&1)
check "keep: b stays" "$([ -d "$T/set/b" ] && [ ! -e "$T/set/a" ] && [ ! -e "$T/set/c" ] && echo 0 || echo 1)"
has "keep: counted" '\(0 in use, 1 kept\)' "$out"

# a build a process holds through cargo.sh's gate_set_hold stays while the
# process runs, and goes after it ended; the hold marks its last use
mk
(
  # shellcheck source=tools/gate/cargo.sh
  . tools/gate/cargo.sh
  GATE_TARGET=$T
  gate_set_hold b
  gate_set_hold b
  echo "$(stat -c %Y "$T/set/.held/b") ${#GATE_SET_HELD[@]}" > "$tmp/held"
  exec sleep 60
) &
holder=$!
for _ in $(seq 100); do [ -s "$tmp/held" ] && break; sleep 0.1; done
read -r mt nheld < "$tmp/held"
check "hold: marks the use now" "$([ "$mt" -gt "$(date -d '2026-06-01' +%s)" ] && echo 0 || echo 1)"
check "hold: one lock per build and process" "$([ "$nheld" = 1 ] && echo 0 || echo 1)"
out=$(bash "$prune" "$T" --free-below "$ALL" 2>&1)
check "hold: the held build stays" "$([ -d "$T/set/b" ] && [ ! -e "$T/set/a" ] && [ ! -e "$T/set/c" ] && echo 0 || echo 1)"
has "hold: counted as in use" '\(1 in use, 0 kept\)' "$out"
kill "$holder" 2>/dev/null
wait "$holder" 2>/dev/null
holder=
out=$(bash "$prune" "$T" --free-below "$ALL" 2>&1)
has "hold: gone after the process ended" '^set_prune.sh: removed set/b ' "$out"

# a cargo that asks while a removal holds the lock waits for it
mk
exec {lk}>> "$T/set/.held/a"
flock -x "$lk"
(
  exec {lk}>&-
  . tools/gate/cargo.sh
  GATE_TARGET=$T
  gate_set_hold a
  echo held > "$tmp/waited"
) &
w=$!
sleep 0.5
check "hold: waits while a removal holds the build" "$([ ! -e "$tmp/waited" ] && echo 0 || echo 1)"
exec {lk}>&-
wait "$w"
check "hold: then takes it" "$([ -s "$tmp/waited" ] && echo 0 || echo 1)"

# refusals and bad arguments
for bad in "/ --free-below 1" "$top --free-below 1" "$T --free-below x" "$T" "$tmp/none --free-below 1" "$T --free-below 1 --frob"; do
  # shellcheck disable=SC2086
  bash "$prune" $bad > /dev/null 2>&1
  check "refused (exit 2): $bad" "$([ $? -eq 2 ] && echo 0 || echo 1)"
done

# check.sh's prune_sets and lane_writer_sets, as check.sh defines them
fn() { sed -n "/^$1() {/,/^}/p" tools/check.sh tools/gate/*.sh; }
defs=$(fn prune_sets; fn lane_writer_sets)
has "check.sh defines prune_sets and lane_writer_sets" '^lane_writer_sets\(\) \{' "$defs"
eval "$defs"
mk
ROWS=$tmp/rows
mkdir -p "$ROWS"
GATE_TARGET=$T
# row 1 wrote a lane and built b; row 2 wrote only the checkout and built c
printf 'w:capi-debug r:tree\n' > "$ROWS/1.uses"
printf 'b\n.\n' > "$ROWS/1.sets"
printf 'w:tree\n' > "$ROWS/2.uses"
printf 'c\n' > "$ROWS/2.sets"
lane_writer_sets 1
lane_writer_sets 2
check "lane_writer_sets: the lane writer's build, not the base" "$([ "$(cat "$ROWS/keep.sets")" = b ] && echo 0 || echo 1)"
PRUNE_FREE_BELOW=0
prune_sets 3
check "prune_sets: above the figure: nothing noted" "$([ ! -s "$ROWS/3.evict" ] && echo 0 || echo 1)"
PRUNE_FREE_BELOW=$ALL
prune_sets 4
out=$(cat "$ROWS/4.evict")
has "prune_sets: notes what went" '^set_prune.sh: removed set/a ' "$out"
check "prune_sets: the lane writer's build stays" "$([ -d "$T/set/b" ] && [ ! -e "$T/set/a" ] && [ ! -e "$T/set/c" ] && echo 0 || echo 1)"

cd "$top" || exit 2
checks_end || fails=$((fails + 1))
echo "set_prune_selftest: $fails failed"
[ "$fails" -eq 0 ]
