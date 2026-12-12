#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# run.sh KINDS: one constructed struct-member chain through Mesa 26.2.1's
# drm-shim (tools/mali/drm_shim_ref.sh), prints Mesa's fmax tree.
# KINDS: f float, 2 vec2, v vec4, a mat2, b mat4 (source order).
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"; ROOT="$HERE/../../.."
K=$1; D=${TMPDIR:?}/probes/$K
python3 -I "$HERE/probe.py" "$K" "$D" "$ROOT/tools/mali/testdata/deqp_fclane2_struct_basic_float.vert"
NIR_DEBUG=print_fs "$ROOT/tools/mali/drm_shim_ref.sh" run "${MESA_SHIM_WORK:-$CONNECTED_DEPS_DIR/mesa-shim}" "$D/p.vert" "$D/p.frag" "$D/o" --uniform-values > "$D/run.log" 2>&1 || { echo "$K FAIL"; exit 0; }
echo "$K $(python3 -I "$HERE/tree.py" "$D/o.stdout")"
