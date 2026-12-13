#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The back ends' own programs (the frame and clear quads' shaders; the list's
# `internal` lines), committed as src/pvr/internal.rs and
# src/vivante/internal.rs because every image binds them, compiler or not:
# made again by our compiler and required to be the committed bytes, so a
# compiler change that moves one of them moves the file in the same commit
# (and tests/internal_programs.rs runs the new programs against Mesa's).
# gate-row: row: gen     src/pvr/internal.rs == yakogl-precompile --internal (our compiler)
# gate-row: run: tools/gate/rows/precompile-internal.sh powervr
# gate-row: scope: precompile pvr vivante
# gate-row: uses: w:precompile-bin
# gate-row: reads: **/*.rs Cargo.lock Cargo.toml build.rs capi/Cargo.toml driver/compat/**
# gate-row:   driver/rust/Cargo.toml driver/rust/src/*
# gate-row:   driver/samples/zephyr/boot_stage2/loader/Cargo.toml driver/src/pvr/generated/**
# gate-row:   driver/tools/pvrlab/runner/Cargo.toml examples/femtovg/check/Cargo.toml
# gate-row:   examples/slint/check/Cargo.toml examples/triangle-rust/Cargo.toml examples/triangle/**
# gate-row:   src/* src/core/* src/gl/** src/mali/** src/msaa_hw/* src/osal/** src/pvr/**
# gate-row:   src/shaderc/* src/shaderc/online/* src/shaderc/online/mali/isa/Cargo.toml
# gate-row:   src/shaderc/online/powervr/** src/shaderc/online/vivante/** src/v3d/** src/vivante/**
# gate-row:   third_party/mesa-26.2.1/src/imagination/csbgen/*
# gate-row:   third_party/mesa-26.2.1/src/imagination/include/* tools/gate/cargo.sh
# gate-row:   tools/mali/panthor/Cargo.toml tools/precompile/** tools/shaders/internal/es/**
# gate-row:   tools/shaders/precompiled.list tools/yakogl-tools/**
#
# gate-row: row: gen     src/vivante/internal.rs == yakogl-precompile --internal (our compiler)
# gate-row: run: tools/gate/rows/precompile-internal.sh vivante
# gate-row: scope: precompile pvr vivante
# gate-row: uses: w:precompile-bin
# gate-row: reads: **/*.rs Cargo.lock Cargo.toml build.rs capi/Cargo.toml driver/rust/Cargo.toml
# gate-row:   driver/rust/src/* driver/samples/zephyr/boot_stage2/loader/Cargo.toml
# gate-row:   driver/tools/pvrlab/runner/Cargo.toml examples/femtovg/check/Cargo.toml
# gate-row:   examples/slint/check/Cargo.toml examples/triangle-rust/Cargo.toml examples/triangle/**
# gate-row:   src/* src/core/* src/gl/** src/mali/** src/msaa_hw/* src/osal/** src/pvr/**
# gate-row:   src/shaderc/* src/shaderc/online/* src/shaderc/online/mali/isa/Cargo.toml
# gate-row:   src/shaderc/online/powervr/** src/shaderc/online/select/**
# gate-row:   src/shaderc/online/vivante/** src/v3d/** src/vivante/** tools/gate/cargo.sh
# gate-row:   tools/mali/panthor/Cargo.toml tools/precompile/** tools/shaders/internal/es/*
# gate-row:   tools/shaders/precompiled.list tools/yakogl-tools/**
set -u
. tools/gate/cargo.sh
cargo_state row
case "${1-}" in
powervr) cargo run -q -p yakogl-precompile --features gpu-powervr -- --internal --verify src/pvr/internal.rs ;;
vivante) cargo run -q -p yakogl-precompile --features gpu-vivante -- --internal --verify src/vivante/internal.rs ;;
*) echo "usage: tools/gate/rows/precompile-internal.sh powervr|vivante" >&2; exit 2 ;;
esac
