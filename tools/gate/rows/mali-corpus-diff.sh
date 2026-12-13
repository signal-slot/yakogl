#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The corpus differential's tool (tools/mali/corpus_diff.py) checked
# without Mesa or the CTS: the pairing of single shaders and their
# partners, the dEQP and glmark2 inputs, the verdicts and the summary, and
# the tool as a command on four committed programs (it runs the Rust test
# on them). Our side, tests/mali_corpus_diff.rs, has its row in its own
# header. The row passes when the unittest run ends in OK.
# gate-row: row: run     mali corpus_diff self-test (four committed programs, no Mesa)
# gate-row: run: tools/gate/rows/mali-corpus-diff.sh
# gate-row: scope: mali local
# gate-row: reads: .gitignore Cargo.lock Cargo.toml build.rs capi/Cargo.toml driver/.gitignore
# gate-row:   driver/rust/Cargo.toml driver/rust/src/*
# gate-row:   driver/samples/zephyr/boot_stage2/loader/Cargo.toml
# gate-row:   driver/tools/pvrlab/runner/Cargo.toml examples/femtovg/check/Cargo.toml
# gate-row:   examples/slint/check/Cargo.toml examples/triangle-rust/Cargo.toml examples/triangle/**
# gate-row:   src/* src/core/* src/gl/** src/mali/** src/msaa_hw/* src/osal/** src/pvr/**
# gate-row:   src/shaderc/* src/shaderc/online/* src/shaderc/online/mali/**
# gate-row:   src/shaderc/online/powervr/** src/shaderc/online/vivante/** src/v3d/** src/vivante/**
# gate-row:   tests/* tests/mali_ref/* tools/check_rustc_slot.py tools/mali/*
# gate-row:   tools/mali/*/Cargo.toml tools/mali/*/fstex_cubeno_texcoord_rawtenth.expect.json
# gate-row:   tools/mali/*/fstex_cubeno_texcoord_rawtenth.frag
# gate-row:   tools/mali/*/fstex_cubeno_texcoord_rawtenth.vert tools/mali/*/tri.expect.json
# gate-row:   tools/mali/*/tri_varying.expect.json tools/mali/*/tri_varying.frag
# gate-row:   tools/mali/*/tri_varying.vert tools/precompile/Cargo.toml
# gate-row:   tools/yakogl-tools/Cargo.toml
set -u
out=$(PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/test_corpus_diff.py 2>&1) ||
  { printf '%s\n' "$out" | tail -30; exit 1; }
printf '%s\n' "$out" | tail -4
grep -q '^OK' <<<"$out" || { echo "corpus_diff: unittest did not end in OK"; exit 1; }
