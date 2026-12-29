#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/ci/host_notice.sh on fixture /proc files: the start notice, the end
# notice with PSI deltas, wall time and share, steal share and mean cores used
# from /proc/stat, idle and iowait shares, the CPU model and MHz of cpuinfo,
# missing files ("?"), state files of the old one-line form and without idle
# and iowait, a bad mode, and that no serial number or address-like text is
# printed.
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
# /proc/stat of 4 CPUs: user nice system idle iowait irq softirq steal guest
# guest_nice. Over 100 s: total 40000 ticks (guest and guest_nice are inside
# user and nice), busy 8000, steal 1000, idle 30000, iowait 1000.
cpus4() { printf '%s 1 1 1 1 1 1 1 1 1 1\n' cpu0 cpu1 cpu2 cpu3; }
{ echo 'cpu  10000 1000 5000 80000 2000 100 200 1000 3000 500'; cpus4; echo 'intr 1'; } >"$t/p1/stat"
{ echo 'cpu  15000 1500 7000 110000 3000 300 500 2000 6000 900'; cpus4; echo 'intr 2'; } >"$t/p2/stat"
printf 'processor\t: 0\nmodel name\t: Fixture(R) CPU X-1 @ 2.40GHz\ncpu MHz\t\t: 2394.454\nSerial\t\t: 00000000deadbeef\nmodel name\t: second\n' >"$t/p1/cpuinfo"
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
  'loadavg=0.52,0.40,0.30' 'work_disk_free_MiB=' \
  'cpu_model=Fixture(R)_CPU_X-1_@_2.40GHz cpu_mhz=2394.454'; do has start "$out" "$n"; done
case "$out" in *deadbeef*) echo "FAIL start: serial number printed"; bad=1 ;; esac
[ "$(printf '%s\n' "$out" | wc -l)" = 1 ] || { echo "FAIL start: not one line"; bad=1; }
out=$(HOST_NOTICE_PROC="$t/p2" HOST_NOTICE_NOW=1100 bash tools/ci/host_notice.sh end "$t/state")
for n in 'title=gate host (end)' 'wall_s=100' 'cpu_some_delta_us=30000000' 'mem_some_delta_us=1000' \
  'cpu_wait_share=0.3000 steal_share=0.0250 cores_used_mean=0.80' \
  'idle_share=0.7500 iowait_share=0.0250'; do has end "$out" "$n"; done
# no stat file, at end and then at start: "?" for both, the rest as before
cp -r "$t/p1" "$t/nostat1"; cp -r "$t/p2" "$t/nostat2"; rm "$t/nostat1/stat" "$t/nostat2/stat"
for pair in "p1 nostat2" "nostat1 p2"; do
  read -r a b <<<"$pair"
  HOST_NOTICE_PROC="$t/$a" HOST_NOTICE_NOW=1000 bash tools/ci/host_notice.sh start "$t/s3" >/dev/null
  out=$(HOST_NOTICE_PROC="$t/$b" HOST_NOTICE_NOW=1100 bash tools/ci/host_notice.sh end "$t/s3"); rc=$?
  [ "$rc" = 0 ] || { echo "FAIL nostat $pair: exit $rc"; bad=1; }
  for n in 'wall_s=100' 'mem_some_delta_us=1000' 'cpu_wait_share=0.3000 steal_share=? cores_used_mean=?' \
    'idle_share=? iowait_share=?'; do
    has "nostat $pair" "$out" "$n"; done
done
# a state file of the old form (one line, three fields)
echo '1000 1000000 500' >"$t/old"
out=$(HOST_NOTICE_PROC="$t/p2" HOST_NOTICE_NOW=1100 bash tools/ci/host_notice.sh end "$t/old" 2>&1); rc=$?
[ "$rc" = 0 ] || { echo "FAIL old state: exit $rc"; bad=1; }
[ "$(printf '%s\n' "$out" | wc -l)" = 1 ] || { echo "FAIL old state: not one line"; bad=1; }
for n in 'wall_s=100' 'cpu_some_delta_us=30000000' 'mem_some_delta_us=1000' \
  'cpu_wait_share=0.3000 steal_share=? cores_used_mean=?' 'idle_share=? iowait_share=?'; do has "old state" "$out" "$n"; done
# a state file whose second line ends at busy: steal as before, the rest "?"
printf '%s\n' '1000 1000000 500' '99300 1000 16300' >"$t/old2"
out=$(HOST_NOTICE_PROC="$t/p2" HOST_NOTICE_NOW=1100 bash tools/ci/host_notice.sh end "$t/old2" 2>&1); rc=$?
[ "$rc" = 0 ] || { echo "FAIL state without idle: exit $rc"; bad=1; }
for n in 'steal_share=0.0250 cores_used_mean=0.80' 'idle_share=? iowait_share=?'; do has "state without idle" "$out" "$n"; done
# iowait going backwards: "?" for it alone
cp -r "$t/p2" "$t/back"; sed -i 's/^\(cpu  15000 1500 7000 110000\) 3000/\1 1000/' "$t/back/stat"
HOST_NOTICE_PROC="$t/p1" HOST_NOTICE_NOW=1000 bash tools/ci/host_notice.sh start "$t/s4" >/dev/null
out=$(HOST_NOTICE_PROC="$t/back" HOST_NOTICE_NOW=1100 bash tools/ci/host_notice.sh end "$t/s4")
has "iowait backwards" "$out" 'iowait_share=?'
case "$out" in *'idle_share=?'*) echo "FAIL iowait backwards: idle_share lost"; bad=1 ;; esac
# no state file, no proc files, no stamp, no cgroup: "?" and none, exit 0
out=$(HOST_NOTICE_PROC="$t/empty" HOST_NOTICE_STAMP="$t/none" HOST_NOTICE_CGROUP="$t/none" \
  bash tools/ci/host_notice.sh end "$t/nostate"); rc=$?
[ "$rc" = 0 ] || { echo "FAIL missing: exit $rc"; bad=1; }
for n in 'stamp=none' 'cpu.max=none' 'MemTotal_kB=?' 'cpu_some_avg60=?' 'wall_s=?' 'cpu_wait_share=?' 'steal_share=?' \
  'cores_used_mean=?' 'idle_share=? iowait_share=?'; do
  has missing "$out" "$n"; done
# no cpuinfo at start: "?" for both
out=$(HOST_NOTICE_PROC="$t/p2" bash tools/ci/host_notice.sh start "$t/s5")
has "no cpuinfo" "$out" 'cpu_model=? cpu_mhz=?'
# the real path: with HOST_NOTICE_STAMP and CONNECTED_DEPS_DIR unset, the stamp
# is <HOME>/.local/share/connected/deps/yakogl/.gate-generation (gate-warm-check.sh --stamp)
mkdir -p "$t/h/.local/share/connected/deps/yakogl" "$t/h2"
printf 'feedface0123 deps.toml=xyz\n' >"$t/h/.local/share/connected/deps/yakogl/.gate-generation"
out=$(env -u HOST_NOTICE_STAMP -u CONNECTED_DEPS_DIR HOME="$t/h" HOST_NOTICE_PROC="$t/p1" bash tools/ci/host_notice.sh start "$t/s2")
has realpath "$out" 'stamp=feedface0123'
# the old stamp path ($HOME/.gate-generation) is not read
printf 'oldoldold000\n' >"$t/h/.gate-generation"
case "$out" in *oldoldold000*) echo "FAIL realpath: read \$HOME/.gate-generation"; bad=1 ;; esac
# the layout connected gives a turn
mkdir -p "$t/d"; printf 'cafe00112233\n' >"$t/d/.gate-generation"
out=$(env -u HOST_NOTICE_STAMP CONNECTED_DEPS_DIR="$t/d" HOME="$t/h" HOST_NOTICE_PROC="$t/p1" bash tools/ci/host_notice.sh start "$t/s2")
has depsdir "$out" 'stamp=cafe00112233'
# an image without a stamp: stamp=none
out=$(env -u HOST_NOTICE_STAMP -u CONNECTED_DEPS_DIR HOME="$t/h2" HOST_NOTICE_PROC="$t/p1" bash tools/ci/host_notice.sh start "$t/s2")
has nostamp "$out" 'stamp=none'
bash tools/ci/host_notice.sh bogus >/dev/null 2>&1; [ "$?" = 2 ] || { echo "FAIL bad mode"; bad=1; }
if grep -Eq '[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+' <<<"$out"; then echo "FAIL address-like text"; bad=1; fi
[ "$bad" = 0 ] && echo "host_notice_selftest: ok"
exit "$bad"
