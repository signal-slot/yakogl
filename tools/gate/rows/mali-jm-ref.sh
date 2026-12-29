#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The jm_ref references (tools/mali/panfrost/jm_ref/<scene>.mem) are Mesa
# 26.2.1's frames for the jm_ref scenes: tools/mali/panfrost/jm_ref.sh
# --check draws every scene again with Mesa's GL driver on the drm-shim's
# G31 (MESA_SHIM_WORK, drm_shim_ref.sh's work dir, as tools/mali/deqp_ref.sh
# names it) and fails when a committed excerpt is not what Mesa makes. The
# comparison of the arch-7 frame builder with those excerpts is the
# yakogl-mali-panfrost test row's (tests/jm_ref.rs), which needs no shim.
# Without MESA_SHIM_WORK the row is a gap (--probe).
# gate-row: row: run     mali jm_ref excerpts == Mesa 26.2.1 on the drm-shim's G31 (MESA_SHIM_WORK)
# gate-row: run: tools/gate/rows/mali-jm-ref.sh
# gate-row: gap-unless: tools/gate/rows/mali-jm-ref.sh --probe
set -u
if [ "${1-}" = --probe ]; then
  [ -n "${MESA_SHIM_WORK:-}" ] && exit 0
  echo "mali jm_ref excerpts against Mesa: no MESA_SHIM_WORK (tools/mali/drm_shim_ref.sh build makes one)"
  exit 1
fi
rc=0
tools/mali/panfrost/jm_ref.sh "$MESA_SHIM_WORK" --check || rc=1
# the GL path's own scenes (tests/gl_ref.rs)
JM_REF_DIR=$PWD/tools/mali/panfrost/jm_ref/gl tools/mali/panfrost/jm_ref.sh "$MESA_SHIM_WORK" --check || rc=1
exit $rc
