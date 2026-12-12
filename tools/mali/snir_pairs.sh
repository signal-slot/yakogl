#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# snir_pairs.sh - the shader NIR translation measure on the committed
# reference pairs, in one command. Makes Mesa 26.2.1's NIR texts of every
# pair in a scratch directory (tools/mali/nir_refs.sh --texts, on the
# drm-shim build), then runs the library test
# pipeline_tests::the_translation_on_mesa_texts (src/shaderc/online/mali/
# snir/) with SNIR_XLATE_TEXTS naming them, and prints its counts at the
# current sha: per stage and per point the equal / differ / refused numbers
# (the test's nir-equal level is its "NIR at selection" line) with each
# reason's count and one example. A tool for planning: it pins no count and
# fails on nothing the test does not fail on.
#
#   tools/mali/snir_pairs.sh [--build-dir <shim work dir>] [--jobs <n>] [--verbose] [<pair name prefix>,...]
#
# --build-dir: the drm-shim build of tools/mali/drm_shim_ref.sh (default
#   $MESA_SHIM_WORK, else $CONNECTED_DEPS_DIR/mesa-shim, as nir_refs.sh).
# --verbose: also the test's per-stage verdict lines (SNIR_XLATE_VERBOSE).
# The pair list (SNIR_PIPELINE_PAIRS) is the optional argument: a comma
# separated list of name prefixes; default every pair. Features:
# YAKOGL_SNIR_PAIRS_FEATURES (default those of the Mali family row).
set -euo pipefail
top=$(git -C "$(dirname "$0")" rev-parse --show-toplevel)
features=${YAKOGL_SNIR_PAIRS_FEATURES:-host-test,gpu-mali,shaderc-online,no-shader-table}
test=the_translation_on_mesa_texts
build=() jobs=8 verbose=0 pairs=
while [ $# -gt 0 ]; do
  case "$1" in
    --build-dir) [ $# -ge 2 ] || { echo "usage: $0 [--build-dir D] [--jobs N] [--verbose] [prefixes]" >&2; exit 2; }
      build=(--build-dir "$2"); shift 2 ;;
    --jobs) [ $# -ge 2 ] || { echo "usage: $0 [--build-dir D] [--jobs N] [--verbose] [prefixes]" >&2; exit 2; }
      jobs=$2; shift 2 ;;
    --verbose) verbose=1; shift ;;
    -*) echo "usage: $0 [--build-dir D] [--jobs N] [--verbose] [prefixes]" >&2; exit 2 ;;
    *) pairs=$1; shift ;;
  esac
done
tmp=$(mktemp -d "${TMPDIR:-/tmp}/snir_pairs.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
cd "$top"
echo "snir_pairs: sha $(git rev-parse --short=8 HEAD)" >&2
# nir_refs.sh also writes tools/mali/testdata/<name>.nir.sha; this tool
# measures and leaves the tree as it was: the .nir.sha set is put back.
data=tools/mali/testdata
mkdir -p "$tmp.sha"
(cd "$data" && for f in *.nir.sha; do [ -e "$f" ] && cp -p "$f" "$tmp.sha/$f"; done) || true
restore() {
  (cd "$data" && for f in *.nir.sha; do [ -e "$f" ] && { [ -e "$tmp.sha/$f" ] || rm -f "$f"; }; done
   for f in "$tmp.sha"/*.nir.sha; do [ -e "$f" ] && cp -p "$f" "${f##*/}"; done) || true
  rm -rf "$tmp" "$tmp.sha" "$tmp.log"
}
trap restore EXIT
# nir_refs.sh exits 1 for a pair with no draw; the test skips a pair
# without texts, so that is not fatal here.
tools/mali/nir_refs.sh ${build[@]+"${build[@]}"} --texts "$tmp" --jobs "$jobs" >"$tmp.log" 2>&1 || true
tail -1 "$tmp.log" >&2
rm -f "$tmp.log"
export SNIR_XLATE_TEXTS=$tmp
[ -n "$pairs" ] && export SNIR_PIPELINE_PAIRS=$pairs
[ "$verbose" = 1 ] && export SNIR_XLATE_VERBOSE=1
cargo test -p yakogl-shaderc-mali --lib --features "$features" "$test" -- --nocapture --test-threads=1 2>&1 |
  grep -v '^\(warning\|   Compiling\|    Finished\|     Running\)' || true
