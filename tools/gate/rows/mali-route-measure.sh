#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/mali/route.sh measure over the reference directory: the tool runs
# and gives one row per pair (it compares the two counts itself). The rows
# are not judged here: the landing rules are `compare` of two trees.
# gate-row: row: run     mali route.sh measure on tools/mali/testdata (one row per pair)
# gate-row: run: tools/gate/rows/mali-route-measure.sh
# gate-row: scope: mali local
# gate-row: reads: Cargo.lock Cargo.toml build.rs capi/Cargo.toml driver/rust/Cargo.toml
# gate-row:   driver/rust/src/* driver/samples/zephyr/boot_stage2/loader/Cargo.toml
# gate-row:   driver/tools/pvrlab/runner/Cargo.toml examples/femtovg/check/Cargo.toml
# gate-row:   examples/slint/check/Cargo.toml examples/triangle-rust/Cargo.toml examples/triangle/**
# gate-row:   src/* src/core/* src/gl/** src/mali/** src/msaa_hw/* src/osal/** src/pvr/**
# gate-row:   src/shaderc/* src/shaderc/online/* src/shaderc/online/mali/**
# gate-row:   src/shaderc/online/powervr/** src/shaderc/online/vivante/** src/v3d/** src/vivante/**
# gate-row:   tests/* tests/mali_ref/* tools/check_rustc_slot.py tools/mali/panthor/Cargo.toml
# gate-row:   tools/mali/route.sh tools/mali/testdata/** tools/precompile/Cargo.toml
# gate-row:   tools/yakogl-tools/Cargo.toml
set -u
out=$(tools/mali/route.sh measure tools/mali/testdata) || exit 1
printf '%s\n' "$out" | cut -f2 | LC_ALL=C sort | uniq -c
