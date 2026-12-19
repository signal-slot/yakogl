#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# One entry for the two AM62P slow scenes: runs the shadow harness
# (tools/hostharness/am62p-shadow/run.sh) and then the refract harness
# (tools/hostharness/am62p-refract/run.sh) with the same arguments.
#
# usage: run.sh <GLMARK2_SRC> [out] [profile|perf|kicks...]
#   out   work directory (default: build/am62p-shadow-refract); shadow goes
#         to out/shadow, refract to out/refract, each with prof, perf, kicks
#   runs  default: all three, as the per-scene harnesses
# environment: GM2_FRAMES (default 20), as the per-scene harnesses.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../../.." && pwd)"
[ $# -ge 1 ] || { sed -n '5,13p' "$0"; exit 2; }
SRC="$1"
OUT="${2:-$ROOT/build/am62p-shadow-refract}"
shift $(( $# >= 2 ? 2 : 1 ))
for scene in shadow refract; do
  "$ROOT/tools/hostharness/am62p-$scene/run.sh" "$SRC" "$OUT/$scene" "$@"
done
