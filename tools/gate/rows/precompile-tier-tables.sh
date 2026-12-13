#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The tables of the tier configurations: yakogl-precompile on the
# gl_test_es100 app for each GPU, into build/precompiled/check-<gpu>.rs. A
# configuration with the precompiled tier reads its GPU's through
# YAKOGL_PRECOMPILED_TABLE (build.rs).
#
# The row is made for the rows that read the tables (`uses: r:tier-tables`:
# the tier feature sets' rows, the rows without a compiler, the image
# target's check, the "no Mesa reference in the artefact" row): planned
# just before the first of them in the plan, under its scopes, so the
# tables are made exactly when a row of the run reads them.
# gate-row: row: gen     precompiled tables for the tier configurations
# gate-row: run: tools/gate/rows/precompile-tier-tables.sh
# gate-row: uses: w:precompile-bin w:tier-tables
# gate-row: for-readers: tier-tables
# gate-row: reads: **/*.rs .gitignore Cargo.lock Cargo.toml build.rs capi/Cargo.toml
# gate-row:   driver/.gitignore driver/compat/** driver/rust/Cargo.toml driver/rust/src/*
# gate-row:   driver/samples/zephyr/boot_stage2/loader/Cargo.toml driver/src/pvr/generated/**
# gate-row:   driver/tools/pvrlab/runner/Cargo.toml examples/femtovg/check/Cargo.toml
# gate-row:   examples/slint/check/Cargo.toml examples/triangle-rust/Cargo.toml examples/triangle/**
# gate-row:   src/* src/core/* src/gl/** src/mali/** src/msaa_hw/* src/osal/** src/pvr/**
# gate-row:   src/shaderc/* src/shaderc/online/* src/shaderc/online/mali/isa/Cargo.toml
# gate-row:   src/shaderc/online/powervr/** src/shaderc/online/select/**
# gate-row:   src/shaderc/online/vivante/** src/v3d/** src/vivante/** tests/fixtures/*.txt
# gate-row:   third_party/mesa-26.2.1/src/imagination/csbgen/*
# gate-row:   third_party/mesa-26.2.1/src/imagination/include/* tools/check_rustc_slot.py
# gate-row:   tools/gate/cargo.sh tools/mali/panthor/Cargo.toml tools/precompile/** tools/shaders/**
# gate-row:   tools/yakogl-tools/**
set -u
. tools/gate/cargo.sh
cargo_state row
for gpu in powervr gc7000; do
  feature=gpu-powervr
  [ "$gpu" = gc7000 ] && feature=gpu-vivante
  cargo run -q -p yakogl-precompile --features "$feature" -- --app gl_test_es100 \
    -o "build/precompiled/check-$gpu.rs" || exit 1
done
