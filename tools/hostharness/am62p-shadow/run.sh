#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# glmark2 shadow on the PowerVR host build: the profile (GM2_PROFILE), perf
# (GM2_PERF) and per-draw kick log (GM2_KICKS) runs, as
# tools/hostharness/am62p-refract/run.sh does for refract. It is
# tools/hostharness/am62p-scenes/run.sh with the scene fixed to 'shadow'.
#
# usage: run.sh <GLMARK2_SRC> [out] [profile|perf|kicks...]
#   out   work directory (default: build/am62p-shadow); each run gets its
#         own subdirectory, out/prof, out/perf, out/kicks
#   runs  default: all three (perf is skipped when it cannot run, see
#         am62p-scenes/run.sh)
# environment: GM2_FRAMES (default 20), as the harness's.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../../.." && pwd)"
[ $# -ge 1 ] || { sed -n '5,15p' "$0"; exit 2; }
SRC="$1"
OUT="${2:-$ROOT/build/am62p-shadow}"
shift $(( $# >= 2 ? 2 : 1 ))
exec "$ROOT/tools/hostharness/am62p-scenes/run.sh" shadow "$SRC" "$OUT" "$@"
