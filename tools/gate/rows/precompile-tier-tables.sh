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
# gate-row: reads: **/*.rs **/Cargo.toml .gitignore Cargo.lock driver/.gitignore driver/compat/**
# gate-row:   driver/rust/** driver/src/pvr/generated/** examples/triangle/** src/**
# gate-row:   tests/fixtures/*.txt third_party/mesa-26.2.1/src/imagination/**
# gate-row:   tools/check_rustc_slot.py
# gate-row:   tools/gate/cargo.sh tools/precompile/** tools/shaders/** tools/yakogl-tools/**
set -u
. tools/gate/cargo.sh
cargo_state row
for gpu in powervr gc7000; do
  feature=gpu-powervr
  [ "$gpu" = gc7000 ] && feature=gpu-vivante
  cargo run -q -p yakogl-precompile --features "$feature" -- --app gl_test_es100 \
    -o "build/precompiled/check-$gpu.rs" || exit 1
done
