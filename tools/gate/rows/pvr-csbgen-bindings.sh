#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The PowerVR backend's view of Mesa's csbgen packers (src/pvr/csbgen.rs and
# the C wrappers build.rs compiles, driver/src/pvr/generated/csbgen_wrap.c)
# is bindgen's output over driver/compat/pvr_csbgen_rs.h, committed so that no
# build needs libclang: regenerated here, and required to be the committed
# bytes. bindgen loads libclang at run time (clang-sys: LIBCLANG_PATH, else
# the usual places); a gate host without it is a red row.
# gate-row: row: gen     src/pvr/csbgen.rs + csbgen_wrap.c == bindgen
# gate-row: run: tools/gate/rows/pvr-csbgen-bindings.sh
# gate-row: scope: pvr toolscrate
# gate-row: reads: **/*.rs Cargo.lock Cargo.toml build.rs capi/Cargo.toml driver/compat/**
# gate-row:   driver/rust/Cargo.toml driver/rust/src/* driver/rust/src/board/*
# gate-row:   driver/samples/zephyr/boot_stage2/loader/Cargo.toml driver/src/pvr/generated/**
# gate-row:   driver/tools/pvrlab/runner/Cargo.toml examples/femtovg/check/Cargo.toml
# gate-row:   examples/slint/check/Cargo.toml examples/triangle-rust/Cargo.toml examples/triangle/**
# gate-row:   include/EGL/** include/GLES2/** include/GLES3/** rustfmt.toml src/* src/core/*
# gate-row:   src/gl/** src/mali/** src/msaa_hw/* src/osal/** src/pvr/** src/shaderc/*
# gate-row:   src/shaderc/online/* src/shaderc/online/mali/isa/Cargo.toml
# gate-row:   src/shaderc/online/powervr/** src/shaderc/online/vivante/** src/v3d/** src/vivante/**
# gate-row:   tests/reference/** third_party/mesa-26.2.1/src/imagination/csbgen/*
# gate-row:   third_party/mesa-26.2.1/src/imagination/include/* tools/gate/cargo.sh
# gate-row:   tools/mali/panthor/Cargo.toml tools/precompile/**
# gate-row:   tools/shaders/internal/es/fbload.frag tools/yakogl-tools/**
set -u
. tools/gate/cargo.sh
cargo_state row
cargo run -q -p yakogl-tools -- csbgen-bindings --check
