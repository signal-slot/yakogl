#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: tools/env/gate-cache-trim.sh tools/env/gate-probe.sh
#
# Self-test of tools/env/gate-probe.sh: the summary on canned samples, and a
# start/stop round trip on a canned rows directory.
set -u
here=$(cd "$(dirname "$0")" && pwd)
probe=$here/gate-probe.sh
tmp=$(mktemp -d) || exit 2
trap 'rm -rf "$tmp"' EXIT
fail=0
check() { # <what> <expected substring> <text>
  case "$3" in *"$2"*) echo "ok   $1" ;; *) echo "FAIL $1: wanted '$2' in:"; echo "$3"; fail=1 ;; esac
}

mkdir "$tmp/canned"
{
  printf 'ts\tload1\tdtotal\tdsteal\tdiowait\tcpu_some\tcpu_full\tmem_some\tmem_full\tio_some\tio_full\tmemavail_kb\tswap_used_kb\trustc\trows\n'
  printf '1\t4.00\t1000\t100\t10\t10.00\t0.00\t0.00\t0.00\t1.00\t0.00\t8388608\t0\t4\t2\n'
  printf '2\t8.00\t1000\t300\t30\t30.00\t10.00\t0.00\t0.00\t3.00\t0.00\t4194304\t2097152\t8\t4\n'
} > "$tmp/canned/samples.tsv"
out=$("$probe" summary "$tmp/canned")
check "sample count" "2 samples" "$out"
check "steal %" "steal 20.00 %" "$out"
check "iowait %" "iowait 2.00 %" "$out"
check "psi cpu" "cpu some avg 20.00, full avg 5.00" "$out"
check "max swap" "max swap used 2048 MiB" "$out"
check "min memavail" "min MemAvailable 4096 MiB" "$out"
check "rows at once" "rows at once: mean 3.00; rustc: mean 6.00" "$out"

mkdir "$tmp/empty"
check "no samples" "no samples" "$("$probe" summary "$tmp/empty")"

# stop without a start (the job failed before the start step): exit 0, no directory made
out=$("$probe" stop "$tmp/never-started" 2>&1); rc=$?
check "stop without start says so" "not started" "$out"
if [ "$rc" -eq 0 ] && [ ! -e "$tmp/never-started" ]; then echo "ok   stop without start: exit 0, nothing made"
else echo "FAIL stop without start: exit $rc"; fail=1; fi

# running rows: n.out without n.done (rows 2 and 3 of 4)
mkdir -p "$tmp/b/tests-1/rows"
touch "$tmp/b/tests-1/rows/1.out" "$tmp/b/tests-1/rows/1.done" "$tmp/b/tests-1/rows/2.out" \
  "$tmp/b/tests-1/rows/3.out" "$tmp/b/tests-1/rows/4.label"
export GATE_PROBE_ROWS="$tmp/b/tests-*/rows" GATE_PROBE_INTERVAL=1
"$probe" start "$tmp/live" > /dev/null
# Stop after the third sample, not after a fixed time: on a loaded host one
# sample can take longer than the interval.
for _ in $(seq 600); do [ "$(wc -l < "$tmp/live/samples.tsv")" -ge 4 ] && break; sleep 0.1; done
"$probe" stop "$tmp/live" > "$tmp/live.out"
check "facts name nproc" "nproc: " "$(cat "$tmp/live/facts.txt")"
check "running rows counted" "rows at once: mean 2.00" "$(cat "$tmp/live.out")"
check "summary file written" "samples" "$(cat "$tmp/live/summary.txt")"
n=$(wc -l < "$tmp/live/samples.tsv")
if [ "$n" -ge 3 ]; then echo "ok   sampler wrote $((n - 1)) samples"; else echo "FAIL sampler wrote too few samples"; fail=1; fi
if grep -qE '[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+' "$tmp/live/facts.txt"; then
  echo "FAIL facts hold an IPv4 address"; fail=1
else echo "ok   facts hold no IPv4 address"; fi

# facts: the job's user, uid and the sudo -n result, with a stub sudo for both outcomes
mkdir "$tmp/sudo-ok" "$tmp/sudo-fail"
printf '#!/bin/sh\n[ "$1" = -n ] && [ "$2" = true ] && exit 0\nexit 9\n' > "$tmp/sudo-ok/sudo"
printf '#!/bin/sh\nexit 1\n' > "$tmp/sudo-fail/sudo"
chmod +x "$tmp/sudo-ok/sudo" "$tmp/sudo-fail/sudo"
for o in ok fail; do
  PATH="$tmp/sudo-$o:$PATH" GATE_CACHE_TRIM_MB=0 "$probe" start "$tmp/facts-$o" > /dev/null
  "$probe" stop "$tmp/facts-$o" > /dev/null
  f=$(cat "$tmp/facts-$o/facts.txt")
  check "facts user ($o)" "user=$(id -un)" "$f"
  check "facts uid ($o)" "uid=$(id -u)" "$f"
done
check "sudo ok" "sudo=ok" "$(cat "$tmp/facts-ok/facts.txt")"
check "sudo fail with status" "sudo=fail 1" "$(cat "$tmp/facts-fail/facts.txt")"

# cache trim: fake meminfo and drop_caches
trim=$here/gate-cache-trim.sh
mi() { printf 'MemTotal: 8000000 kB\nCached: %s kB\n' "$1" > "$tmp/meminfo"; }
run_trim() { # <dir> <mb> <drop path>
  mkdir -p "$1"
  GATE_CACHE_TRIM_MB=$2 GATE_CACHE_TRIM_MEMINFO="$tmp/meminfo" GATE_CACHE_TRIM_DROP=$3 "$trim" once "$1"
}
: > "$tmp/drop"
mi 1048576   # 1 GiB
run_trim "$tmp/t1" 3072 "$tmp/drop"
check "no trim below threshold" "0" "$(wc -l < "$tmp/drop" | tr -d ' ')"
[ ! -s "$tmp/t1/cache-trim.log" ] && echo "ok   no log line below threshold" || { echo "FAIL log below threshold"; fail=1; }
mi 4194304   # 4 GiB
run_trim "$tmp/t2" 3072 "$tmp/drop"
check "trim above threshold writes 1" "1" "$(cat "$tmp/drop")"
check "trim logged with cached MiB" "$(printf 'trim\t4096\t')" "$(cat "$tmp/t2/cache-trim.log")"
run_trim "$tmp/t3" 3072 "$tmp/nodir/drop"
check "no-op when not permitted" "$(printf 'no-op\t4096')" "$(cat "$tmp/t3/cache-trim.log")"
: > "$tmp/drop"
run_trim "$tmp/t4" 0 "$tmp/drop"
[ ! -s "$tmp/drop" ] && [ ! -e "$tmp/t4/cache-trim.log" ] && echo "ok   off at 0" || { echo "FAIL off at 0"; fail=1; }
# the probe starts it, stops it, and counts the trims. A slow sync (as under io
# pressure) marks that the helper's first trim has begun; the probe is stopped
# while that trim is in flight and must still count it. One trim only: the
# next check is 600 s away.
mkdir "$tmp/bin"
printf '#!/bin/sh\n: > "%s/sync.began"\nsleep 1\n' "$tmp" > "$tmp/bin/sync"
chmod +x "$tmp/bin/sync"
export GATE_CACHE_TRIM_MB=3072 GATE_CACHE_TRIM_INTERVAL=600 GATE_CACHE_TRIM_MEMINFO="$tmp/meminfo" GATE_CACHE_TRIM_DROP="$tmp/drop"
PATH="$tmp/bin:$PATH" "$probe" start "$tmp/live2" > /dev/null
for _ in $(seq 600); do [ -e "$tmp/sync.began" ] && break; sleep 0.1; done
[ -e "$tmp/sync.began" ] && echo "ok   trim helper began a trim" || { echo "FAIL trim helper began no trim in 60 s"; fail=1; }
"$probe" stop "$tmp/live2" > "$tmp/live2.out"
check "probe counts the trim in flight" "cache trims: 1" "$(cat "$tmp/live2.out")"
if pgrep -f "gate-cache-trim.sh run $tmp/live2" > /dev/null; then echo "FAIL trim helper still running"; fail=1; else echo "ok   trim helper stopped with the probe"; fi
export GATE_CACHE_TRIM_MB=0
"$probe" start "$tmp/live3" > /dev/null
sleep 1.5
"$probe" stop "$tmp/live3" > "$tmp/live3.out"
if [ ! -e "$tmp/live3/cache-trim.log" ] && ! grep -q 'cache trims' "$tmp/live3.out"; then echo "ok   probe unchanged at GATE_CACHE_TRIM_MB=0"; else echo "FAIL probe at 0"; fail=1; fi
if [ "$fail" -eq 0 ]; then echo "gate_probe_selftest: ok"; else echo "gate_probe_selftest: FAIL"; fi
exit "$fail"
