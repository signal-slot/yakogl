#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The Mesa table from the precompiled list: tools/glsl2usc.sh, which reads
# its inputs and variants from tools/shaders/precompiled.list, regenerates
# tests/reference/blobs.rs byte for byte with the toolchain the table
# records (PCO_SHC; GLSLANG; GLSL2USC_CACHE keeps a rerun at about 3.5
# minutes). Without an executable PCO_SHC the row is a gap (--probe): the
# list's PowerVR half was not shown to be the committed table's. Not in
# --quick. Its input key is key_mesa_table (tools/check.sh).
# gate-row: row: gen     tests/reference/blobs.rs == tools/glsl2usc.sh on precompiled.list (pco_shc)
# gate-row: run: tools/gate/rows/pvr-mesa-table.sh
# gate-row: gap-unless: tools/gate/rows/pvr-mesa-table.sh --probe
# gate-row: scope: pvr precompile
# gate-row: rowkey: key_mesa_table
# gate-row: quick: no
# gate-row: reads: Cargo.lock Cargo.toml build.rs capi/Cargo.toml driver/compat/**
# gate-row:   driver/rust/Cargo.toml driver/rust/src/* driver/rust/src/board/*
# gate-row:   driver/samples/zephyr/boot_stage2/loader/Cargo.toml driver/src/pvr/generated/**
# gate-row:   driver/tools/pvrlab/runner/Cargo.toml examples/femtovg/check/Cargo.toml
# gate-row:   examples/slint/check/Cargo.toml examples/triangle-rust/Cargo.toml examples/triangle/**
# gate-row:   include/EGL/** include/GLES2/** include/GLES3/** src/* src/core/* src/gl/**
# gate-row:   src/mali/** src/msaa_hw/* src/osal/** src/pvr/** src/shaderc/* src/shaderc/online/*
# gate-row:   src/shaderc/online/mali/isa/Cargo.toml src/shaderc/online/powervr/**
# gate-row:   src/shaderc/online/vivante/** src/v3d/** src/vivante/** tests/reference/**
# gate-row:   third_party/mesa-26.2.1/src/imagination/csbgen/*
# gate-row:   third_party/mesa-26.2.1/src/imagination/include/* tools/glsl2usc.sh
# gate-row:   tools/mali/panthor/Cargo.toml tools/precompile/** tools/shaders/**
# gate-row:   tools/yakogl-tools/**
set -u
if [ "${1-}" = --probe ]; then
  [ -n "${PCO_SHC-}" ] && [ -x "${PCO_SHC-}" ] && exit 0
  echo "tests/reference/blobs.rs from precompiled.list: no pco_shc at PCO_SHC='${PCO_SHC-}' (set PCO_SHC, GLSLANG, GLSL2USC_CACHE): the list was NOT shown to make the committed table"
  exit 1
fi
out=build/mesa-repro/blobs.rs
log=build/mesa-repro/glsl2usc.log
mkdir -p build/mesa-repro && rm -f "$out"
if ! env -u GLSL2USC_NEW_REFERENCE GLSL2USC_OUT="$PWD/$out" tools/glsl2usc.sh >"$log" 2>&1; then
  tail -20 "$log"
  exit 1
fi
# The rows are the reference. The header's `// toolchain:` line names the
# pco_shc and glslang binaries (the first 12 hex digits of their SHA-256),
# and two hosts' builds of one Mesa source differ in that hash while every
# USC row is the same (tools/pco_shc/build_pco_shc.sh). So the ids are
# printed as provenance and the rows are compared byte for byte; a pco_shc
# whose rows differ still fails here.
recorded=$(grep -m1 '^// toolchain: ' tests/reference/blobs.rs | cut -c15-)
here=$(grep -m1 '^// toolchain: ' "$out" | cut -c15-)
cmp <(grep -v '^// toolchain: ' "$out") <(grep -v '^// toolchain: ' tests/reference/blobs.rs) || {
  echo "the table glsl2usc.sh makes from precompiled.list is not tests/reference/blobs.rs (log: $log)"
  echo "  recorded toolchain: $recorded"
  echo "  this host:          $here"
  exit 1
}
echo "$(grep -c '^    ShcBlob {$' "$out") rows, byte for byte (recorded $recorded; this host $here)"
