#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# One glmark2 scene on the PowerVR host build, the three runs of
# docs/notes/am62p-slow-terrain.md and docs/notes/am62p-shadow-refract.md:
# the profile (GM2_PROFILE), perf (GM2_PERF) and the per-draw kick log
# (GM2_KICKS), each through the glmark2 harness unchanged
# (tools/hostharness/glmark2/run.sh), then the kick table of the kick log
# (kicks.py). am62p-terrain/run.sh is the same for terrain alone.
#
# usage: run.sh <scene> <GLMARK2_SRC> [out] [profile|perf|kicks...]
#   scene  a glmark2 scene name (shadow, refract, terrain, texture, ...): every
#          default-list entry whose name before ':' is it, or one whole entry
#          as the list spells it (desktop:windows=4:effect=shadow)
#   out    work directory (default: build/am62p-scenes/<scene>); each run gets
#          its own subdirectory, out/prof, out/perf, out/kicks
#   runs   default: all three. perf is skipped, with a line saying why, when
#          perf is missing or kernel.perf_event_paranoid is above 2 (perf
#          record cannot open cpu-clock:u then); named alone it fails instead
# environment: GM2_FRAMES (default 20), as the harness's.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../../.." && pwd)"
[ $# -ge 2 ] || { sed -n '3,21p' "$0"; exit 2; }
SCENE="$1"
SRC="$2"
[ -n "$SCENE" ] || { echo "am62p-scenes/run.sh: empty scene name" >&2; exit 2; }
OUT="${3:-$ROOT/build/am62p-scenes/${SCENE//[^A-Za-z0-9._=-]/_}}"
shift $(( $# >= 3 ? 3 : 2 ))
RUNS=("$@")
NAMED=1
[ ${#RUNS[@]} -gt 0 ] || { RUNS=(profile perf kicks); NAMED=0; }
# the entry regex: the scene name with the extended-regex specials escaped
esc=$(printf '%s' "$SCENE" | sed 's/[][\.^$*+?(){}|/]/\\&/g')
case "$SCENE" in
  *:*) ENTRIES="^${esc}\$" ;;
  *) ENTRIES="^${esc}(:|\$)" ;;
esac
export GM2_WRITE=0 GM2_ENTRIES="$ENTRIES" GM2_FRAMES="${GM2_FRAMES:-20}"
# perf_why: why perf cannot sample here, empty when it can
perf_why() {
  command -v perf > /dev/null || { echo "no perf on PATH"; return; }
  local p
  p=$(cat /proc/sys/kernel/perf_event_paranoid 2> /dev/null || echo unknown)
  case "$p" in
    -1 | 0 | 1 | 2) ;;
    *) echo "kernel.perf_event_paranoid is $p (perf record needs 2 or lower)" ;;
  esac
}
mkdir -p "$OUT"
for r in "${RUNS[@]}"; do
  case "$r" in
    profile) GM2_PROFILE=1 "$ROOT/tools/hostharness/glmark2/run.sh" "$SRC" "$OUT/prof" powervr ;;
    perf)
      why=$(perf_why)
      if [ -n "$why" ]; then
        [ "$NAMED" = 0 ] || { echo "am62p-scenes/run.sh: perf: $why" >&2; exit 1; }
        echo "am62p-scenes/run.sh: perf skipped: $why" | tee "$OUT/perf-skipped.txt"
        continue
      fi
      GM2_PERF=1 "$ROOT/tools/hostharness/glmark2/run.sh" "$SRC" "$OUT/perf" powervr
      ;;
    kicks)
      GM2_KICKS=1 "$ROOT/tools/hostharness/glmark2/run.sh" "$SRC" "$OUT/kicks" powervr
      : > "$OUT/kicks/kicks.txt"
      i=0
      while IFS= read -r entry; do
        { echo "== [$entry] (logs/powervr/$i.log)"
          python3 -I "$HERE/kicks.py" "$OUT/kicks/logs/powervr/$i.log"; } | tee -a "$OUT/kicks/kicks.txt"
        i=$((i + 1))
      done < "$OUT/kicks/entries.txt"
      ;;
    *) echo "am62p-scenes/run.sh: unknown run '$r' (profile, perf, kicks)" >&2; exit 1 ;;
  esac
done
