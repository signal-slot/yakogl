#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The gate job's host as a public notice (plan #374, goal item 2). Job logs
# and probe artifacts need a token; only notices are readable on the public
# pages, so the host of each run, its cores, memory, swap, CPU pressure and
# CPU steal are published as one ::notice line at the job's start and one at
# its end.
#
#   tools/ci/host_notice.sh start [STATE]   one notice; saves the PSI totals,
#                                           the time and the CPU counters to
#                                           STATE
#   tools/ci/host_notice.sh end [STATE]     one notice; adds the deltas since
#                                           start and the job's wall time
# STATE defaults to ${RUNNER_TEMP:-/tmp}/host-notice.state.
#
# Fields: runner name, image stamp (<deps layout>/.gate-generation, the file
# gate-warm-check.sh --stamp writes; first field, else "none"), nproc, cgroup cpu.max quota, MemTotal, SwapTotal and
# SwapFree, PSI cpu and memory "some" avg60 and total, loadavg, the free
# space of the work disk. Names and stamps only: no address is read or
# printed. End adds cpu_wait_share = delta of cpu some total (us) over
# wall time (us).
#
# End also adds, after cpu_wait_share, two figures from the first "cpu " line
# of /proc/stat, as deltas since start. PSI cannot tell a busy host from a busy
# guest; steal is the time this machine's CPUs were ready to run and the
# hypervisor ran something else.
#   steal_share      steal / total CPU time
#   cores_used_mean  busy share of total CPU time x the number of CPUs, i.e.
#                    busy CPU time over the job's wall time, in cores
# Total is user nice system idle iowait irq softirq steal. Busy is user nice
# system irq softirq: not idle, iowait or steal. guest and guest_nice are
# already inside user and nice and are not added again. The number of CPUs is
# the count of cpuN lines in the same file (what the "cpu " line sums; nproc
# may be fewer), so no clock tick rate is needed. Both figures are of the whole
# machine as its kernel sees it, not of the job alone.
# After cores_used_mean, end adds the rest of the same deltas, over the same
# total:
#   idle_share       idle / total CPU time (iowait not included)
#   iowait_share     iowait / total CPU time
# The kernel's iowait counter may go backwards; a negative delta prints "?".
# STATE line 1 is "time cpu_total_us mem_total_us"; line 2 is "total steal
# busy idle iowait" in ticks. A STATE without line 2 gives "?" for all four
# figures; one whose line 2 ends at busy gives "?" for the last two.
#
# Start also ends with the CPU of the first "model name" and "cpu MHz" lines of
# cpuinfo (many arm64 kernels have neither: "?"):
#   cpu_model        the name, spaces and other unusual characters as "_"
#   cpu_mhz          the clock at that moment, as that line says
# No other line of cpuinfo is read, so no serial number is printed.
#
# Environment (the self-test points them at fixtures): HOST_NOTICE_PROC
# (default /proc), HOST_NOTICE_CGROUP (cpu.max file, default
# /sys/fs/cgroup/cpu.max), HOST_NOTICE_STAMP (stamp file), HOST_NOTICE_DISK
# (a directory for df, default $GITHUB_WORKSPACE or .), HOST_NOTICE_NOW
# (epoch seconds, default now), RUNNER_NAME.
# It never fails the job: every unreadable value prints "?" and exit is 0
# (only a bad mode exits 2).
set -u
mode=${1:-}
case "$mode" in start | end) ;; *) echo "usage: host_notice.sh start|end [STATE]" >&2; exit 2 ;; esac
state=${2:-${RUNNER_TEMP:-/tmp}/host-notice.state}
proc=${HOST_NOTICE_PROC:-/proc}
now=${HOST_NOTICE_NOW:-$(date +%s)}

# psi FILE: "avg60 total" of the some line
psi() {
  awk '$1=="some"{for(i=2;i<=NF;i++){split($i,a,"=");v[a[1]]=a[2]}print v["avg60"],v["total"]}' "$1" 2>/dev/null
}
meminfo() { awk -v k="$1:" '$1==k{print $2}' "$proc/meminfo" 2>/dev/null; }
# cpuinfo KEY: the value of the first "KEY : value" line, spaces and other
# unusual characters as "_"
cpuinfo() {
  awk -F: -v k="$1" '{key=$1; sub(/[ \t]+$/,"",key)}
    key==k{v=$2; gsub(/^[ \t]+|[ \t]+$/,"",v); gsub(/[^A-Za-z0-9().@+\/-]+/,"_",v); print v; exit}' \
    "$proc/cpuinfo" 2>/dev/null
}
# cpustat FILE: "total steal busy cpus idle iowait" in ticks; nothing without a
# steal column
cpustat() {
  awk '$1=="cpu" && !seen {seen=1; if (NF>=9) {b=$2+$3+$4+$7+$8; t=b+$5+$6+$9; s=$9; i=$5; w=$6; ok=1}}
    /^cpu[0-9]/{n++}
    END{if (ok) printf "%.0f %.0f %.0f %d %.0f %.0f\n", t, s, b, n, i, w}' "$1" 2>/dev/null
}

runner=${RUNNER_NAME:-?}
stampf=${HOST_NOTICE_STAMP:-}
if [ -z "$stampf" ]; then
  if [ -n "${CONNECTED_DEPS_DIR:-}" ]; then stampf=$CONNECTED_DEPS_DIR/.gate-generation
  else
    # deps_env.layout(): ~/.local/share/connected/deps/yakogl, else the old
    # ccfarm one when only that exists
    lay=$HOME/.local/share/connected/deps/yakogl
    [ -d "$lay" ] || ! [ -d "$HOME/.local/share/ccfarm/deps/yakogl" ] || lay=$HOME/.local/share/ccfarm/deps/yakogl
    stampf=$lay/.gate-generation
  fi
fi
stamp=$(awk 'NR==1{print $1}' "$stampf" 2>/dev/null)
stamp=${stamp:-none}
cores=$(nproc 2>/dev/null || echo ?)
[ -n "${HOST_NOTICE_NPROC:-}" ] && cores=$HOST_NOTICE_NPROC
quota=$(awk '{print $1"/"$2}' "${HOST_NOTICE_CGROUP:-/sys/fs/cgroup/cpu.max}" 2>/dev/null)
quota=${quota:-none}
memt=$(meminfo MemTotal); swt=$(meminfo SwapTotal); swf=$(meminfo SwapFree)
read -r cpu60 cputot <<<"$(psi "$proc/pressure/cpu")"
read -r mem60 memtot <<<"$(psi "$proc/pressure/memory")"
read -r total steal busy cpus idle iowait <<<"$(cpustat "$proc/stat")"
load=$(awk '{print $1","$2","$3}' "$proc/loadavg" 2>/dev/null)
disk=$(df -Pk "${HOST_NOTICE_DISK:-${GITHUB_WORKSPACE:-.}}" 2>/dev/null | awk 'NR==2{printf "%d", $4/1024}')

msg="$mode runner=$runner stamp=$stamp nproc=$cores cpu.max=$quota"
msg="$msg MemTotal_kB=${memt:-?} SwapTotal_kB=${swt:-?} SwapFree_kB=${swf:-?}"
msg="$msg cpu_some_avg60=${cpu60:-?} cpu_some_total_us=${cputot:-?}"
msg="$msg mem_some_avg60=${mem60:-?} mem_some_total_us=${memtot:-?}"
msg="$msg loadavg=${load:-?} work_disk_free_MiB=${disk:-?}"

if [ "$mode" = start ]; then
  model=$(cpuinfo 'model name'); mhz=$(cpuinfo 'cpu MHz')
  msg="$msg cpu_model=${model:-?} cpu_mhz=${mhz:-?}"
  mkdir -p "$(dirname "$state")" 2>/dev/null
  printf '%s\n' "$now ${cputot:-} ${memtot:-}" "${total:-} ${steal:-} ${busy:-} ${idle:-} ${iowait:-}" >"$state" 2>/dev/null
else
  [ -r "$state" ] && { read -r t0 c0 m0; read -r total0 steal0 busy0 idle0 iowait0; } <"$state"
  wall="?" dc="?" dm="?" share="?"
  if [ -n "${t0:-}" ]; then
    wall=$((now - t0))
    if [ -n "${c0:-}" ] && [ -n "${cputot:-}" ]; then dc=$((cputot - c0)); fi
    if [ -n "${m0:-}" ] && [ -n "${memtot:-}" ]; then dm=$((memtot - m0)); fi
    if [ "$dc" != "?" ] && [ "$wall" -gt 0 ]; then
      share=$(awk -v d="$dc" -v w="$wall" 'BEGIN{printf "%.4f", d/(w*1000000)}')
    fi
  fi
  stolen="?" used="?"
  if [ -n "${busy0:-}" ] && [ -n "${total:-}" ]; then
    read -r stolen used <<<"$(awk -v t="$((total - total0))" -v s="$((steal - steal0))" \
      -v b="$((busy - busy0))" -v n="$cpus" 'BEGIN{
        if (t>0 && s>=0 && b>=0) printf "%.4f %s\n", s/t, (n>0 ? sprintf("%.2f", b/t*n) : "?")
        else print "? ?"}')"
  fi
  msg="$msg wall_s=$wall cpu_some_delta_us=$dc mem_some_delta_us=$dm cpu_wait_share=$share"
  idles="?" waits="?"
  if [ -n "${iowait0:-}" ] && [ -n "${total:-}" ]; then
    read -r idles waits <<<"$(awk -v t="$((total - total0))" -v i="$((idle - idle0))" \
      -v w="$((iowait - iowait0))" 'function share(d){return t>0 && d>=0 ? sprintf("%.4f", d/t) : "?"}
        BEGIN{print share(i), share(w)}')"
  fi
  msg="$msg steal_share=${stolen:-?} cores_used_mean=${used:-?}"
  msg="$msg idle_share=${idles:-?} iowait_share=${waits:-?}"
fi
echo "::notice title=gate host ($mode)::$msg"
exit 0
