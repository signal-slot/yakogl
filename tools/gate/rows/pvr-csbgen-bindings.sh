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
# gate-row: reads: **/*.rs **/Cargo.toml Cargo.lock driver/compat/** driver/rust/**
# gate-row:   driver/src/pvr/generated/** examples/triangle/** include/EGL/** include/GLES2/**
# gate-row:   include/GLES3/** rustfmt.toml src/** tests/reference/**
# gate-row:   third_party/mesa-26.2.1/src/imagination/**
# gate-row:   tools/gate/cargo.sh
# gate-row:   tools/precompile/** tools/shaders/internal/es/fbload.frag tools/yakogl-tools/**
set -u
. tools/gate/cargo.sh
cargo_state row
cargo run -q -p yakogl-tools -- csbgen-bindings --check
