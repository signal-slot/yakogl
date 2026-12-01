#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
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

# running rows: n.out without n.done (rows 2 and 3 of 4)
mkdir -p "$tmp/b/tests-1/rows"
touch "$tmp/b/tests-1/rows/1.out" "$tmp/b/tests-1/rows/1.done" "$tmp/b/tests-1/rows/2.out" \
  "$tmp/b/tests-1/rows/3.out" "$tmp/b/tests-1/rows/4.label"
export GATE_PROBE_ROWS="$tmp/b/tests-*/rows" GATE_PROBE_INTERVAL=1
"$probe" start "$tmp/live" > /dev/null
sleep 3.5
"$probe" stop "$tmp/live" > "$tmp/live.out"
check "facts name nproc" "nproc: " "$(cat "$tmp/live/facts.txt")"
check "running rows counted" "rows at once: mean 2.00" "$(cat "$tmp/live.out")"
check "summary file written" "samples" "$(cat "$tmp/live/summary.txt")"
n=$(wc -l < "$tmp/live/samples.tsv")
if [ "$n" -ge 3 ]; then echo "ok   sampler wrote $((n - 1)) samples"; else echo "FAIL sampler wrote too few samples"; fail=1; fi
if grep -qE '[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+' "$tmp/live/facts.txt"; then
  echo "FAIL facts hold an IPv4 address"; fail=1
else echo "ok   facts hold no IPv4 address"; fi
if [ "$fail" -eq 0 ]; then echo "gate_probe_selftest: ok"; else echo "gate_probe_selftest: FAIL"; fi
exit "$fail"
