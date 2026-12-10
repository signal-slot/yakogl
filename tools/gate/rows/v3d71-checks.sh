#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The V3D 7.1 (Raspberry Pi 5) host checks: tools/v3d/check71.sh runs each
# script of tools/v3d/check71.d (its README is the convention). Exit 77 is a
# missing input (it prints `gap: <names>`): the row is a gap, not a pass and
# not a failure of the code. The scripts build the same Mesa reference as
# the v3d rows (tools/v3d/mesa_ref.sh rewrites build/v3d-check/mesa in
# place), so the row is in their lane, after them.
# gate-row: row: run     v3d71 host checks (tools/v3d/check71.sh)
# gate-row: run: tools/gate/rows/v3d71-checks.sh
# gate-row: scope: v3d71
# gate-row: uses: w:v3d-mesa
set -u
. tools/gate/lib.sh
tools/v3d/check71.sh
status=$?
[ "$status" -eq 77 ] && row_gap
exit "$status"
