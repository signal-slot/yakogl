#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# pf_tri's frame against Mesa's on the host: Mesa's pandecode decodes both,
# tri_ref.py compares the two decodes and accepts only the differences
# tri/tri_ref.allow explains.
#
#   tools/mali/panfrost/tri_ref.sh <shim work dir> [out dir] [bundle]
#
# <shim work dir> is a Mesa 26.2.1 tree built by
# `tools/mali/drm_shim_ref.sh build <mesa-26.2.1.tar.xz> <work dir>` (it
# holds mesa-26.2.1/build and inst). The script
#   1. runs Mesa's reference: drm_shim_ref.sh run with tri/pf_tri.vert and
#      tri/pf_tri.frag on the shim's G31 (--gpu g31) -> <out>/ref.trace;
#      with [bundle] (a name: pf_tri, pf_mix), tri/<bundle>.vert and .frag;
#   2. builds pf_decode.c against the tree's pandecode and Bifrost
#      disassembler -> <out>/pf_decode;
#   3. packs pf_tri's frame at host addresses (`pf_tri --dump`; with
#      [bundle], `pf_tri --shaders tri/<bundle>.bundle --dump`: the programs
#      yakogl's compile wrote for those sources) and decodes it ->
#      <out>/pf_tri.dump, <out>/mine.trace;
#   4. tri_ref.py <out>/ref.trace <out>/mine.trace tri/tri_ref.allow.
# <out> defaults to build/tri under the checkout (gitignored), or
# build/tri-<bundle>.
#
# The last line is tri_ref.py's PASS or FAIL. A missing or unbuilt tree is
# reported as MISSING with exit 3, never as a pass; exit 2 is a step that
# could not run.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
work=${1:?usage: $0 <shim work dir> [out dir] [bundle]}
bundle=${3:-}
prog=${bundle:-pf_tri}
case $prog in
  *[!a-z0-9_]*) echo "tri_ref: a bundle is named by letters, digits and _: $prog"; exit 2 ;;
esac
out=${2:-$root/build/tri${bundle:+-$bundle}}
shaders=()
if [ -n "$bundle" ]; then
  shaders=(--shaders "$here/tri/$bundle.bundle")
fi
m=$work/mesa-26.2.1
b=$m/build
if [ ! -d "$work/inst" ] || [ ! -f "$b/src/panfrost/genxml/libpanfrost_decode.a" ]; then
  echo "tri_ref: MISSING reference tree: $work has no built Mesa 26.2.1 (inst/ and" \
       "mesa-26.2.1/build/src/panfrost/genxml/libpanfrost_decode.a);" \
       "build it with tools/mali/drm_shim_ref.sh build <mesa-26.2.1.tar.xz> $work"
  exit 3
fi
mkdir -p "$out"

if ! "$root/tools/mali/drm_shim_ref.sh" run "$work" "$here/tri/$prog.vert" "$here/tri/$prog.frag" \
     "$out/ref" --gpu g31 > "$out/ref.log" 2>&1; then
  echo "tri_ref: the reference run failed ($out/ref.log)"
  exit 2
fi

libs=("$b/src/panfrost/genxml/libpanfrost_decode.a")
for l in "$b"/src/panfrost/genxml/libpandecode-arch-v*.a; do libs+=("$l"); done
libs+=("$b/src/panfrost/compiler/bifrost/libpanfrost_bifrost_disasm.a"
       "$b/src/panfrost/model/libpanfrost_model_lib.a"
       "$b/src/panfrost/lib/libpanfrost_lib.a"
       "$b/src/util/libmesa_util.a"
       "$b/src/util/libmesa_util_simd.a"
       "$b/src/util/blake3/libblake3.a")
cc -std=gnu11 -O1 -Wall -I"$m/src" -I"$m/src/panfrost" -I"$m/include" "$here/pf_decode.c" \
  -o "$out/pf_decode" "${libs[@]}" -lm -lpthread -lz -lzstd

(cd "$root" && cargo run -q -p yakogl-mali-panfrost --bin pf_tri -- "${shaders[@]}" --dump "$out/pf_tri.dump")
PANDECODE_DUMP_FILE=stderr "$out/pf_decode" "$out/pf_tri.dump" 2> "$out/mine.trace"

python3 -I "$here/tri_ref.py" "$out/ref.trace" "$out/mine.trace" "$here/tri/tri_ref.allow"
