#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# glmark2 shadow on the PowerVR host build, the three runs of
# docs/notes/am62p-slow-shadow.md: the profile (GM2_PROFILE), perf
# (GM2_PERF) and the per-draw kick log (GM2_KICKS), as
# tools/hostharness/am62p-refract/run.sh does for refract. It is
# tools/hostharness/am62p-scenes/run.sh with the scene fixed to 'shadow':
# each run goes through the glmark2 harness unchanged
# (tools/hostharness/glmark2/run.sh), then the per-frame kicks and the kick
# table of the kick log. The reader is tools/hostharness/am62p-scenes/
# kicks.py, not terrain's: shadow draws into the window twice a frame (the
# ground, then the horse), so its frame ends at the last draw into fb 0, and
# glmark2 prints the scene name without a newline, so the log's first draw
# line starts '[shadow] <default>:gm2: draw 1', which that reader reads from
# the marker.
#
# usage: run.sh <GLMARK2_SRC> [out] [profile|perf|kicks...]
#   out   work directory (default: build/am62p-shadow); each run gets its
#         own subdirectory, out/prof, out/perf, out/kicks
#   runs  default: all three. perf is skipped, with a line saying why, when
#         perf is missing or kernel.perf_event_paranoid is above 2 (perf
#         record cannot open cpu-clock:u then); named, it fails instead
# environment: GM2_FRAMES (default 20), as the harness's.
#   GM2_REATTACH=1  turn on the gl re-attach guard (gl_set_reattach_same_keeps)
#                   for the run; the kick log then shows the frame without the
#                   guard's dead clear kick. Default off.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../../.." && pwd)"
[ $# -ge 1 ] || { sed -n '3,28p' "$0"; exit 2; }
SRC="$1"
OUT="${2:-$ROOT/build/am62p-shadow}"
shift $(( $# >= 2 ? 2 : 1 ))
exec "$ROOT/tools/hostharness/am62p-scenes/run.sh" shadow "$SRC" "$OUT" "$@"
