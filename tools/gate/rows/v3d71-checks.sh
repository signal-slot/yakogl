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
# gate-row: reads: driver/rust/include/** driver/samples/zephyr/gl_test/CMakeLists.txt
# gate-row:   driver/samples/zephyr/gl_test/src/** driver/src/v3d/**
# gate-row:   driver/zephyr/lib/board/common/** driver/zephyr/lib/board/include/**
# gate-row:   driver/zephyr/lib/board/rpi4/** driver/zephyr/lib/board/rpi5/**
# gate-row:   driver/zephyr/lib/board/rpi5_scanout/** driver/zephyr/lib/board/test/** include/EGL/**
# gate-row:   include/KHR/* third_party/mesa-26.2.1/include/**
# gate-row:   third_party/mesa-26.2.1/src/broadcom/** third_party/mesa-26.2.1/src/c11/**
# gate-row:   third_party/mesa-26.2.1/src/compiler/* third_party/mesa-26.2.1/src/gallium/**
# gate-row:   third_party/mesa-26.2.1/src/util/** tools/board.sh tools/gate/lib.sh
# gate-row:   tools/probes/rpi_5/common/tri_check/** tools/probes/rpi_5/rpi5_clear/src/**
# gate-row:   tools/v3d/** tools/vivante/es100.py tools/vivante/glsl2vivante.py
set -u
. tools/gate/lib.sh
tools/v3d/check71.sh
status=$?
[ "$status" -eq 77 ] && row_gap
exit "$status"
