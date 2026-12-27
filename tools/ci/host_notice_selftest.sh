#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/ci/host_notice.sh on fixture /proc files: the start notice, the end
# notice with PSI deltas, wall time and share, missing files ("?"), a bad
# mode, and that no address-like text is printed.
# gate-row: row: tools   gate host notice: fields, deltas and missing files
# gate-row: run: bash tools/ci/host_notice_selftest.sh
set -u
cd "$(dirname "$0")/../.." || exit 2
bad=0
t=$(mktemp -d) || exit 2
trap 'rm -rf "$t"' EXIT
mkdir -p "$t/p1/pressure" "$t/p2/pressure" "$t/empty"
mk() { # dir cpu_total mem_total
  printf 'MemTotal:       12000000 kB\nSwapTotal:       2000000 kB\nSwapFree:        1500000 kB\n' >"$1/meminfo"
  printf '0.52 0.40 0.30 1/200 999\n' >"$1/loadavg"
  printf 'some avg10=1.00 avg60=12.50 avg300=3.00 total=%s\nfull avg10=0.00 avg60=0.00 avg300=0.00 total=0\n' "$2" >"$1/pressure/cpu"
  printf 'some avg10=0.00 avg60=0.25 avg300=0.00 total=%s\nfull avg10=0.00 avg60=0.00 avg300=0.00 total=0\n' "$3" >"$1/pressure/memory"
}
mk "$t/p1" 1000000 500
mk "$t/p2" 31000000 1500
printf '8c1d2e3f4a5b deps.toml=abc\n' >"$t/stamp"
printf '200000 100000\n' >"$t/cpu.max"
export RUNNER_NAME=ci-test-3 HOST_NOTICE_STAMP="$t/stamp" HOST_NOTICE_CGROUP="$t/cpu.max" \
  HOST_NOTICE_NPROC=8 HOST_NOTICE_DISK="$t"
has() { # name, text, needle
  case "$2" in *"$3"*) ;; *) echo "FAIL $1: lacks '$3' in: $2"; bad=1 ;; esac
}
out=$(HOST_NOTICE_PROC="$t/p1" HOST_NOTICE_NOW=1000 bash tools/ci/host_notice.sh start "$t/state")
for n in '::notice title=gate host (start)::' 'runner=ci-test-3' 'stamp=8c1d2e3f4a5b' 'nproc=8' \
  'cpu.max=200000/100000' 'MemTotal_kB=12000000' 'SwapTotal_kB=2000000' 'SwapFree_kB=1500000' \
  'cpu_some_avg60=12.50' 'cpu_some_total_us=1000000' 'mem_some_avg60=0.25' 'mem_some_total_us=500' \
  'loadavg=0.52,0.40,0.30' 'work_disk_free_MiB='; do has start "$out" "$n"; done
[ "$(printf '%s\n' "$out" | wc -l)" = 1 ] || { echo "FAIL start: not one line"; bad=1; }
out=$(HOST_NOTICE_PROC="$t/p2" HOST_NOTICE_NOW=1100 bash tools/ci/host_notice.sh end "$t/state")
for n in 'title=gate host (end)' 'wall_s=100' 'cpu_some_delta_us=30000000' 'mem_some_delta_us=1000' \
  'cpu_wait_share=0.3000'; do has end "$out" "$n"; done
# no state file, no proc files, no stamp, no cgroup: "?" and none, exit 0
out=$(HOST_NOTICE_PROC="$t/empty" HOST_NOTICE_STAMP="$t/none" HOST_NOTICE_CGROUP="$t/none" \
  bash tools/ci/host_notice.sh end "$t/nostate"); rc=$?
[ "$rc" = 0 ] || { echo "FAIL missing: exit $rc"; bad=1; }
for n in 'stamp=none' 'cpu.max=none' 'MemTotal_kB=?' 'cpu_some_avg60=?' 'wall_s=?' 'cpu_wait_share=?'; do
  has missing "$out" "$n"; done
bash tools/ci/host_notice.sh bogus >/dev/null 2>&1; [ "$?" = 2 ] || { echo "FAIL bad mode"; bad=1; }
if grep -Eq '[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+' <<<"$out"; then echo "FAIL address-like text"; bad=1; fi
[ "$bad" = 0 ] && echo "host_notice_selftest: ok"
exit "$bad"
