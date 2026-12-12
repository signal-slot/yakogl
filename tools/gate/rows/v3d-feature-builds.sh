#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# A feature that one GPU's back end reads builds with each GPU's host
# configuration (`cargo check --lib`), so the other back ends keep compiling
# with it on: `msaa-fbo`; `color-buffer-float` (its test rows are those of
# tests/es3_color_buffer_float.rs and tests/es3_color_buffer_float_v3d.rs:
# the claim lands on the V3D alone); and `pvr-instance-divisor` (PowerVR
# hardware instance divisors up to 0xffff, inert on the other GPUs; the rows
# of src/pvr/check.rows clippy it and run its tests).
# gate-row: row: check   msaa-fbo on the four GPUs' host configurations
# gate-row: run: tools/gate/rows/v3d-feature-builds.sh msaa-fbo
# gate-row: scope: v3d
#
# gate-row: row: check   color-buffer-float on the four GPUs' host configurations
# gate-row: run: tools/gate/rows/v3d-feature-builds.sh color-buffer-float
# gate-row: scope: v3d
#
# gate-row: row: check   pvr-instance-divisor on the four GPUs' host configurations
# gate-row: run: tools/gate/rows/v3d-feature-builds.sh pvr-instance-divisor
# gate-row: scope: v3d
set -u
case "${1-}" in
msaa-fbo | color-buffer-float | pvr-instance-divisor) ;;
*) echo "usage: tools/gate/rows/v3d-feature-builds.sh msaa-fbo|color-buffer-float|pvr-instance-divisor" >&2; exit 2 ;;
esac
. tools/gate/cargo.sh
cargo_state row
for c in host-test,gpu-v3d,shaderc-online,no-shader-table host-test,gpu-powervr,shaderc-online \
  host-test,gpu-vivante,shaderc-online host-test,gpu-mali,shaderc-online,no-shader-table; do
  cargo check --no-default-features --features "$c,$1" --lib || exit 1
done
