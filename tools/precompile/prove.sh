#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# prove.sh FEATURES - what tools/check.sh requires of yakogl-precompile for one
# build (FEATURES: gpu-powervr or gpu-vivante, optionally ,report-es2):
#
#   1. the whole list's table, made twice by two processes, is the same bytes;
#   2. `--verify`: each of its rows is what the compiler makes for that row
#      alone, in a fresh cache (and the table is the regeneration);
#   3. each source's row count in the whole list's table and
#      in two applications' sublists (femtovg, as Slint and the cluster link
#      it; gl_test's ES 1.00 build) are the run's file under
#      tests/fixtures/precompile_counts/, byte for byte (one line per source;
#      PRECOMPILE_PIN_WRITE=1 writes the three files of this build);
#   4. the table compiles against the library it was made for (rustc, the
#      library's own rlib, -D warnings; metadata only, which const-evaluates
#      every static).
#
# Everything is written under build/precompiled/prove/. Prints the counts.
#
# prove.sh --artefacts FEATURES builds the tool and prints the paths of the
# tool and of the rlib it links, and stops: tools/check.sh keys the row by
# their bytes.
#
# The gate's rows, one per build. Not in --quick: the tool's build for each
# feature set takes minutes on a warm tree. Their input key is key_prove
# (tools/check.sh).
# gate-row: row: gen     precompiled table gpu-powervr: deterministic, rows == fresh compiles, counts pinned, compiles
# gate-row: run: tools/precompile/prove.sh gpu-powervr
# gate-row: scope: pvr precompile
# gate-row: uses: w:precompile-bin
# gate-row: rowkey: key_prove gpu-powervr
# gate-row: quick: no
# gate-row: reads: **/*.rs Cargo.lock Cargo.toml build.rs capi/Cargo.toml driver/compat/**
# gate-row:   driver/rust/Cargo.toml driver/rust/src/*
# gate-row:   driver/samples/zephyr/boot_stage2/loader/Cargo.toml driver/src/pvr/generated/**
# gate-row:   driver/tools/pvrlab/runner/Cargo.toml examples/femtovg/check/Cargo.toml
# gate-row:   examples/slint/check/Cargo.toml examples/triangle-rust/Cargo.toml examples/triangle/**
# gate-row:   src/* src/core/* src/gl/** src/mali/** src/msaa_hw/* src/osal/** src/pvr/**
# gate-row:   src/shaderc/* src/shaderc/online/* src/shaderc/online/mali/isa/Cargo.toml
# gate-row:   src/shaderc/online/powervr/** src/shaderc/online/vivante/** src/v3d/** src/vivante/**
# gate-row:   tests/fixtures/online_refused_powervr.txt tests/fixtures/precompile_counts/**
# gate-row:   tests/fixtures/precompile_refused_powervr.txt
# gate-row:   third_party/mesa-26.2.1/src/imagination/csbgen/*
# gate-row:   third_party/mesa-26.2.1/src/imagination/include/* tools/check_rustc_slot.py
# gate-row:   tools/mali/panthor/Cargo.toml tools/precompile/** tools/shaders/**
# gate-row:   tools/yakogl-tools/**
#
# gate-row: row: gen     precompiled table gpu-vivante: deterministic, rows == fresh compiles, counts pinned, compiles
# gate-row: run: tools/precompile/prove.sh gpu-vivante
# gate-row: scope: vivante precompile
# gate-row: uses: w:precompile-bin
# gate-row: rowkey: key_prove gpu-vivante
# gate-row: quick: no
# gate-row: reads: **/*.rs Cargo.lock Cargo.toml build.rs capi/Cargo.toml driver/rust/Cargo.toml
# gate-row:   driver/rust/src/* driver/samples/zephyr/boot_stage2/loader/Cargo.toml
# gate-row:   driver/tools/pvrlab/runner/Cargo.toml examples/femtovg/check/Cargo.toml
# gate-row:   examples/slint/check/Cargo.toml examples/triangle-rust/Cargo.toml examples/triangle/**
# gate-row:   src/* src/core/* src/gl/** src/mali/** src/msaa_hw/* src/osal/** src/pvr/**
# gate-row:   src/shaderc/* src/shaderc/online/* src/shaderc/online/mali/isa/Cargo.toml
# gate-row:   src/shaderc/online/powervr/** src/shaderc/online/select/**
# gate-row:   src/shaderc/online/vivante/** src/v3d/** src/vivante/**
# gate-row:   tests/fixtures/online_refused_gc7000.txt tests/fixtures/precompile_counts/**
# gate-row:   tests/fixtures/precompile_refused_gc7000.txt tools/check_rustc_slot.py
# gate-row:   tools/mali/panthor/Cargo.toml tools/precompile/** tools/shaders/**
# gate-row:   tools/yakogl-tools/**
#
# gate-row: row: gen     precompiled table gpu-powervr,report-es2: deterministic, rows == fresh compiles, counts pinned, compiles
# gate-row: run: tools/precompile/prove.sh gpu-powervr,report-es2
# gate-row: scope: pvr precompile
# gate-row: uses: w:precompile-bin
# gate-row: rowkey: key_prove gpu-powervr,report-es2
# gate-row: quick: no
# gate-row: reads: **/*.rs Cargo.lock Cargo.toml build.rs capi/Cargo.toml driver/compat/**
# gate-row:   driver/rust/Cargo.toml driver/rust/src/*
# gate-row:   driver/samples/zephyr/boot_stage2/loader/Cargo.toml driver/src/pvr/generated/**
# gate-row:   driver/tools/pvrlab/runner/Cargo.toml examples/femtovg/check/Cargo.toml
# gate-row:   examples/slint/check/Cargo.toml examples/triangle-rust/Cargo.toml examples/triangle/**
# gate-row:   src/* src/core/* src/gl/** src/mali/** src/msaa_hw/* src/osal/** src/pvr/**
# gate-row:   src/shaderc/* src/shaderc/online/* src/shaderc/online/mali/isa/Cargo.toml
# gate-row:   src/shaderc/online/powervr/** src/shaderc/online/vivante/** src/v3d/** src/vivante/**
# gate-row:   tests/fixtures/online_refused_powervr_es2.txt tests/fixtures/precompile_counts/**
# gate-row:   tests/fixtures/precompile_refused_powervr_es2.txt
# gate-row:   third_party/mesa-26.2.1/src/imagination/csbgen/*
# gate-row:   third_party/mesa-26.2.1/src/imagination/include/* tools/check_rustc_slot.py
# gate-row:   tools/mali/panthor/Cargo.toml tools/precompile/** tools/shaders/**
# gate-row:   tools/yakogl-tools/**
#
# gate-row: row: gen     precompiled table gpu-vivante,report-es2: deterministic, rows == fresh compiles, counts pinned, compiles
# gate-row: run: tools/precompile/prove.sh gpu-vivante,report-es2
# gate-row: scope: vivante precompile
# gate-row: uses: w:precompile-bin
# gate-row: rowkey: key_prove gpu-vivante,report-es2
# gate-row: quick: no
# gate-row: reads: **/*.rs Cargo.lock Cargo.toml build.rs capi/Cargo.toml driver/rust/Cargo.toml
# gate-row:   driver/rust/src/* driver/samples/zephyr/boot_stage2/loader/Cargo.toml
# gate-row:   driver/tools/pvrlab/runner/Cargo.toml examples/femtovg/check/Cargo.toml
# gate-row:   examples/slint/check/Cargo.toml examples/triangle-rust/Cargo.toml examples/triangle/**
# gate-row:   src/* src/core/* src/gl/** src/mali/** src/msaa_hw/* src/osal/** src/pvr/**
# gate-row:   src/shaderc/* src/shaderc/online/* src/shaderc/online/mali/isa/Cargo.toml
# gate-row:   src/shaderc/online/powervr/** src/shaderc/online/select/**
# gate-row:   src/shaderc/online/vivante/** src/v3d/** src/vivante/**
# gate-row:   tests/fixtures/online_refused_gc7000_es2.txt tests/fixtures/precompile_counts/**
# gate-row:   tests/fixtures/precompile_refused_gc7000_es2.txt tools/check_rustc_slot.py
# gate-row:   tools/mali/panthor/Cargo.toml tools/precompile/** tools/shaders/**
# gate-row:   tools/yakogl-tools/**
set -euo pipefail

ARTEFACTS=0
if [ "${1-}" = --artefacts ]; then
  ARTEFACTS=1
  shift
fi
FEATURES="${1:?usage: prove.sh [--artefacts] gpu-powervr|gpu-vivante[,report-es2]}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"
TAG="${FEATURES//,/-}"
OUT="build/precompiled/prove"
mkdir -p "$OUT"
COUNTS="tests/fixtures/precompile_counts"

# The tool and the library's rlib it links, from cargo's own account.
json=$(cargo build -q -p yakogl-precompile --features "$FEATURES" --message-format=json)
# LIBDIRS: every directory holding a build artefact of the graph (cargo's
# own account; <profile>/deps in the old layout, per-crate directories under
# build-dir's new layout), one per line, for rustc's -L.
{ read -r TOOL; read -r RLIB; mapfile -t LIBDIRS; } < <(printf '%s\n' "$json" | python3 -c '
import json, os, sys
tool = rlib = None
dirs = []
for line in sys.stdin:
    m = json.loads(line)
    if m.get("reason") != "compiler-artifact":
        continue
    for f in m.get("filenames", []):
        d = os.path.dirname(f)
        if d not in dirs:
            dirs.append(d)
    if m["target"]["name"] == "yakogl-precompile" and m.get("executable"):
        tool = m["executable"]
    if m["target"]["name"] == "yakogl":
        rlib = [f for f in m["filenames"] if f.endswith(".rlib")][0]
if not tool or not rlib:
    sys.exit("prove.sh: cargo named no yakogl-precompile executable or yakogl rlib")
print(tool)
print(rlib)
print("\n".join(dirs))')
if [ "$ARTEFACTS" = 1 ]; then
  echo "$TOOL $RLIB"
  exit 0
fi

# 1. twice, two processes, the same bytes
"$TOOL" -o "$OUT/$TAG.rs" --pin "$COUNTS"
"$TOOL" -o "$OUT/$TAG.again.rs" >/dev/null
cmp "$OUT/$TAG.rs" "$OUT/$TAG.again.rs"
echo "prove.sh: $TAG: made twice, the same $(wc -c <"$OUT/$TAG.rs") bytes"

# 2. each row is what the compiler makes for it alone
"$TOOL" --verify "$OUT/$TAG.rs" | grep 'verify:'

# 3. the two applications' sublists, each source's counts pinned
for app in femtovg gl_test_es100; do
  "$TOOL" --app "$app" -o "$OUT/$TAG.$app.rs" --pin "$COUNTS" | grep -v '^yakogl-precompile: wrote'
done

# 4. the table compiles against the library: the generated file is a module
# under `shaderc` in the library (`use super::...`, `crate::util::cname`),
# which this crate root stands in for.
cat >"$OUT/$TAG.check.rs" <<EOF
#![no_std]
#![allow(dead_code)]
pub use yakogl::shaderc::*;
mod util {
    pub use yakogl::util::cname;
}
#[path = "$ROOT/$OUT/$TAG.rs"]
mod table;
EOF
# The library's metadata for rustc: the .rmeta beside the rlib. A nightly
# since 2026-10 no longer embeds the full metadata in the rlib (cargo's
# no-embed-metadata), and rustc then refuses the rlib alone ("only metadata
# stub found for rlib dependency"); the .rmeta is what --emit=metadata reads.
RMETA="${RLIB%.rlib}.rmeta"
[ -f "$RMETA" ] || RMETA="$RLIB"
LFLAGS=()
for d in "${LIBDIRS[@]}"; do LFLAGS+=(-L "dependency=$d"); done
rustc --edition 2021 --crate-type lib --crate-name precompiled_check --emit=metadata -C panic=abort -D warnings \
  "${LFLAGS[@]}" --extern "yakogl=$RMETA" -o "$OUT/$TAG.check.rmeta" "$OUT/$TAG.check.rs"
echo "prove.sh: $TAG: the table compiles against the library (rustc -D warnings)"
