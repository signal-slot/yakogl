#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The gate host's load while tools/check.sh runs (the same rows took 2.6
# times longer on some 8-vCPU CI machines and the logs said nothing why).
#
#   gate-probe.sh start <dir>    record the machine's facts to <dir>/facts.txt,
#                                then sample every 30 s in the background into
#                                <dir>/samples.tsv
#   gate-probe.sh stop <dir>     end the sampler, print the summary
#   gate-probe.sh summary <dir>  print the summary of <dir>/samples.tsv
#
# samples.tsv, one line per sample, tab separated (the header names them):
# ts load1 dtotal dsteal diowait (jiffies since the last sample), PSI avg10
# some/full of cpu, memory and io, MemAvailable and swap used (kB), running
# rustc processes, rows check.sh is running. A row is running when
# build/check/tests-<pid>/rows/<n>.out exists and <n>.done does not (check.sh
# creates n.out when the row's command starts; run_row's last act is n.done).
# gate-cache-trim.sh runs beside the sampler (GATE_CACHE_TRIM_MB, default 3072,
# 0 = off and not started): above that much Cached it syncs and drops the clean
# file cache (echo 1 > drop_caches; dirty pages are written first, so no data
# is lost) and logs a line in <dir>/cache-trim.log. The trim shows in
# samples.tsv as memavail_kb jumping up between two samples, and the summary
# counts the trims; stop waits for the helper's trim in flight to be logged.
# facts.txt has the job's user as key=value lines: user=, uid= and sudo= (ok,
# or "fail <status>" of `sudo -n true` under a 5 s timeout, no prompt; 127 is
# no sudo, 124 the timeout), so an artifact says whether the cache trim can run.
# GATE_PROBE_INTERVAL (seconds, default 30) and GATE_PROBE_ROWS (the rows
# directory glob, default build/check/tests-*/rows) are for the self-test.
set -u

interval=${GATE_PROBE_INTERVAL:-30}
rows_glob=${GATE_PROBE_ROWS:-build/check/tests-*/rows}
header=$'ts\tload1\tdtotal\tdsteal\tdiowait\tcpu_some\tcpu_full\tmem_some\tmem_full\tio_some\tio_full\tmemavail_kb\tswap_used_kb\trustc\trows'

redact() {
  sed -E 's/[0-9]{1,3}(\.[0-9]{1,3}){3}/<ip>/g; s/\b([0-9a-fA-F]{1,4}:){2,7}[0-9a-fA-F]{0,4}\b/<ip6>/g'
}

sudo_fact() { # "ok", or "fail <exit status>"; never prompts, 5 s at most
  local rc
  if command -v timeout > /dev/null 2>&1; then
    timeout 5 sudo -n true < /dev/null > /dev/null 2>&1
  else
    sudo -n true < /dev/null > /dev/null 2>&1
  fi
  rc=$?
  if [ "$rc" -eq 0 ]; then echo ok; else echo "fail $rc"; fi
}

facts() {
  {
    echo "date: $(date -u +%FT%TZ)"
    echo "hostname: $(hostname 2>/dev/null)"
    echo "runner: ${RUNNER_NAME:-unset}"
    echo "user=$(id -un 2>/dev/null)"
    echo "uid=$(id -u 2>/dev/null)"
    echo "sudo=$(sudo_fact)"
    echo "nproc: $(nproc)"
    echo "MemTotal: $(awk '/^MemTotal/ {print $2" "$3}' /proc/meminfo)"
    echo "SwapTotal: $(awk '/^SwapTotal/ {print $2" "$3}' /proc/meminfo)"
    echo "swaps:"; cat /proc/swaps 2>/dev/null
    echo "lscpu:"
    lscpu 2>/dev/null | grep -E '^(Model name|Architecture|CPU\(s\)|Thread|Core|Socket|Hypervisor|Virtualization type|CPU max MHz|CPU MHz)' || true
    cgp=$(awk -F: '$1 == "0" {print $3}' /proc/self/cgroup 2>/dev/null)
    for f in cpu.max memory.max memory.high cpu.weight; do
      for d in "/sys/fs/cgroup$cgp" /sys/fs/cgroup; do
        [ -r "$d/$f" ] && { echo "cgroup $f ($d): $(cat "$d/$f")"; break; }
      done
    done
    echo "dmi:"
    for f in sys_vendor product_name product_version board_vendor bios_vendor bios_version chassis_vendor; do
      [ -r "/sys/class/dmi/id/$f" ] && echo "  $f: $(cat "/sys/class/dmi/id/$f" 2>/dev/null)"
    done
    [ -r /sys/hypervisor/type ] && echo "hypervisor: $(cat /sys/hypervisor/type)"
    echo "kernel: $(uname -r)"
    echo "disk (df of the working directory and HOME):"
    df -h --output=source,size,used,avail,pcent,target . "${HOME:-.}" 2>/dev/null
    echo "block devices:"
    lsblk -d -o NAME,SIZE,ROTA,TYPE,MODEL 2>/dev/null
    echo "mount of the working directory:"
    findmnt -no SOURCE,FSTYPE,OPTIONS -T . 2>/dev/null
  } 2>&1 | redact
}

cpu_jiffies() { # total, steal, iowait from the first line of /proc/stat
  awk '/^cpu / { t = 0; for (i = 2; i <= NF; i++) t += $i; print t, $9 + 0, $6 + 0; exit }' /proc/stat
}

psi() { # avg10 of the "some" or "full" line of a pressure file; 0 when absent
  local v
  v=$(awk -v want="$1" '$1 == want { for (i = 2; i <= NF; i++) if ($i ~ /^avg10=/) { sub("avg10=", "", $i); print $i } }' "/proc/pressure/$2" 2>/dev/null)
  echo "${v:-0}"
}

running_rows() {
  local d n c=0
  for d in $rows_glob; do
    [ -d "$d" ] || continue
    for n in "$d"/*.out; do
      [ -e "$n" ] || continue
      [ -e "${n%.out}.done" ] || c=$((c + 1))
    done
  done
  echo "$c"
}

sample_loop() {
  local out=$1 t s w t2 s2 w2
  read -r t s w < <(cpu_jiffies)
  while :; do
    sleep "$interval" || exit 0
    read -r t2 s2 w2 < <(cpu_jiffies)
    printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' \
      "$(date +%s)" "$(cut -d' ' -f1 /proc/loadavg)" \
      $((t2 - t)) $((s2 - s)) $((w2 - w)) \
      "$(psi some cpu)" "$(psi full cpu)" "$(psi some memory)" "$(psi full memory)" \
      "$(psi some io)" "$(psi full io)" \
      "$(awk '/^MemAvailable/ {print $2}' /proc/meminfo)" \
      "$(awk '/^SwapTotal/ {t=$2} /^SwapFree/ {f=$2} END {print t - f}' /proc/meminfo)" \
      "$(pgrep -xc rustc 2>/dev/null || true)" "$(running_rows)" >> "$out"
    t=$t2; s=$s2; w=$w2
  done
}

summary() {
  local f=$1/samples.tsv
  # The trims are counted below whether or not a sample was taken.
  if [ ! -s "$f" ] || [ "$(wc -l < "$f")" -lt 2 ]; then
    echo "gate-probe: no samples in $f"
  else
    awk -F'\t' '
      NR == 1 { next }
      { n++; tot += $3; st += $4; io += $5; cs += $6; cf += $7; ms += $8; mf += $9; is += $10; if_ += $11
        if ($13 > sw) sw = $13
        if (mn == 0 || $12 < mn) mn = $12
        if ($2 > lmax) lmax = $2
        rows += $15; ru += $14; sl += $2 }
      END {
        printf "gate-probe: %d samples\n", n
        printf "steal %.2f %%, iowait %.2f %% of cpu time\n", tot ? 100 * st / tot : 0, tot ? 100 * io / tot : 0
        printf "psi cpu some avg %.2f, full avg %.2f; memory some %.2f, full %.2f; io some %.2f, full %.2f (avg10, %%)\n", cs/n, cf/n, ms/n, mf/n, is/n, if_/n
        printf "load1 mean %.2f, max %.2f\n", sl/n, lmax
        printf "min MemAvailable %d MiB, max swap used %d MiB\n", mn / 1024, sw / 1024
        printf "rows at once: mean %.2f; rustc: mean %.2f\n", rows/n, ru/n
      }' "$f"
  fi
  if [ -e "$1/cache-trim.log" ]; then
    printf 'cache trims: %d' "$(grep -c "$(printf '\ttrim\t')" "$1/cache-trim.log")"
    grep -q "$(printf '\tno-op\t')" "$1/cache-trim.log" && printf ' (drop_caches not writable: no-op)'
    echo
  fi
}

cmd=${1:-}
dir=${2:-}
case "$cmd" in
  start)
    [ -n "$dir" ] || { echo "usage: $0 start <dir>" >&2; exit 2; }
    mkdir -p "$dir" || exit 2
    facts > "$dir/facts.txt"
    printf '%s\n' "$header" > "$dir/samples.tsv"
    # A session of its own, so the step that starts it can end.
    setsid bash "$0" _loop "$dir" > /dev/null 2>&1 < /dev/null &
    if [ "${GATE_CACHE_TRIM_MB:-3072}" != 0 ]; then
      setsid bash "$(dirname "$0")/gate-cache-trim.sh" run "$dir" > /dev/null 2>&1 < /dev/null &
      echo $! > "$dir/trim.pid"
    fi
    echo "gate-probe: facts in $dir/facts.txt, sampling every ${interval}s into $dir/samples.tsv"
    ;;
  _loop)
    echo $$ > "$dir/pid"
    sample_loop "$dir/samples.tsv"
    ;;
  stop)
    [ -n "$dir" ] || { echo "usage: $0 stop <dir>" >&2; exit 2; }
    if [ -s "$dir/pid" ]; then
      pid=$(cat "$dir/pid")
      case "$pid" in ''|*[!0-9]*) ;; *) pkill -TERM -P "$pid" 2>/dev/null; kill "$pid" 2>/dev/null ;; esac
      rm -f "$dir/pid"
    fi
    if [ -s "$dir/trim.pid" ]; then
      tpid=$(cat "$dir/trim.pid")
      # SIGTERM to the helper alone (not to its sync or drop): it ends the
      # trim in flight with its log line, then exits and frees its lock.
      case "$tpid" in ''|*[!0-9]*) ;; *) kill -TERM "$tpid" 2>/dev/null ;; esac
      flock "$dir/cache-trim.lock" true
      rm -f "$dir/trim.pid" "$dir/cache-trim.lock"
    fi
    # A job that failed before the start step (it was skipped) has no
    # directory: say so, and do not add a red step of its own to that job.
    if [ ! -d "$dir" ]; then
      echo "gate-probe: not started (no $dir): nothing sampled"
      exit 0
    fi
    summary "$dir" | tee "$dir/summary.txt"
    ;;
  summary)
    [ -n "$dir" ] || { echo "usage: $0 summary <dir>" >&2; exit 2; }
    summary "$dir"
    ;;
  *) echo "usage: $0 start|stop|summary <dir>" >&2; exit 2 ;;
esac
