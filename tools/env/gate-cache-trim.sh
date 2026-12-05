#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Frees a gate VM's clean file cache when it grows past a threshold, so the
# VM stops pressing on its host's memory (started by gate-probe.sh).
#
#   gate-cache-trim.sh run <dir>    loop until killed; log to <dir>/cache-trim.log
#   gate-cache-trim.sh once <dir>   one check (what the loop does)
#
# When Cached in /proc/meminfo exceeds GATE_CACHE_TRIM_MB (default 3072; 0 =
# off) it runs `sync; echo 1 > /proc/sys/vm/drop_caches` (through sudo -n if
# not root) and logs one line: "<unix ts>\ttrim\t<cached MiB before>\t<after>".
# When it may not write drop_caches it logs one "no-op" line and does nothing.
# Checks at most every GATE_CACHE_TRIM_INTERVAL seconds (default 60).
# GATE_CACHE_TRIM_MEMINFO and GATE_CACHE_TRIM_DROP replace the two /proc paths
# (for the self-test).
set -u

limit=${GATE_CACHE_TRIM_MB:-3072}
interval=${GATE_CACHE_TRIM_INTERVAL:-60}
meminfo=${GATE_CACHE_TRIM_MEMINFO:-/proc/meminfo}
dropf=${GATE_CACHE_TRIM_DROP:-/proc/sys/vm/drop_caches}

cached_mb() { awk '/^Cached:/ {print int($2 / 1024); exit}' "$meminfo" 2>/dev/null; }

drop() { # 0 when the cache was dropped
  if [ "$(id -u)" -eq 0 ]; then
    echo 1 > "$dropf" 2>/dev/null
  else
    { echo 1 > "$dropf"; } 2>/dev/null || sudo -n sh -c 'echo 1 > "$1"' sh "$dropf" 2>/dev/null
  fi
}

once() {
  local dir=$1 log=$1/cache-trim.log before after
  case "$limit" in ''|*[!0-9]*) return 0 ;; esac
  [ "$limit" -gt 0 ] || return 0
  before=$(cached_mb)
  [ -n "$before" ] || return 0
  [ "$before" -gt "$limit" ] || return 0
  [ -e "$dir/cache-trim.noop" ] && return 0
  sync
  if drop; then
    after=$(cached_mb)
    printf '%s\ttrim\t%s\t%s\n' "$(date +%s)" "$before" "${after:-?}" >> "$log"
  else
    : > "$dir/cache-trim.noop"
    printf '%s\tno-op\t%s\tdrop_caches not writable\n' "$(date +%s)" "$before" >> "$log"
  fi
}

case "${1:-}" in
  run)
    [ -n "${2:-}" ] || { echo "usage: $0 run|once <dir>" >&2; exit 2; }
    mkdir -p "$2" || exit 2
    while :; do once "$2"; sleep "$interval" || exit 0; done
    ;;
  once)
    [ -n "${2:-}" ] || { echo "usage: $0 run|once <dir>" >&2; exit 2; }
    mkdir -p "$2" || exit 2
    once "$2"
    ;;
  *) echo "usage: $0 run|once <dir>" >&2; exit 2 ;;
esac
