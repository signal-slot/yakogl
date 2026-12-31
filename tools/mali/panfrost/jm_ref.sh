#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# jm_ref.sh - Mesa 26.2.1's own frames for the jm_ref scenes
# (jm_ref/scenes.txt), the references tests/jm_ref.rs compares the
# library's arch-7 frame builder (src/mali/jm/) with field by field.
#
#   tools/mali/panfrost/jm_ref.sh <shim work dir> [--check] [scene ...]
#
# <shim work dir> is a Mesa 26.2.1 tree built by
# `tools/mali/drm_shim_ref.sh build <mesa-26.2.1.tar.xz> <work dir>` (with
# tools/mali/mesa-drm-shim-g31.patch, which the build form applies). For
# each scene (all of scenes.txt unless named) the script draws the scene's
# GL calls (tools/mali/gl_ref.py with the scene's arguments) with Mesa's
# GL driver on the shim presenting the board's G31 (PAN_GPU_ID=7093, the
# job-manager path), with PAN_MESA_DEBUG=linear,nocrc,trace,dump: linear
# surfaces and no CRC buffers, as the Mali back end draws, the decoded jobs
# and the memory pandecode dumps after each chain. jm_ref_cut walks that
# memory (src/jm_walk.rs) and keeps the 16-byte rows the walk read:
# jm_ref/<scene>.mem, byte for byte the same on every run (no host
# pointer, no shader disassembly is kept; a 32-bit word that differs
# between three runs, each with another fill of what Mesa leaves unwritten,
# is kept as not defined).
#
# Without --check the excerpts are written; with --check each is compared
# with the committed one and the script fails on any difference in a byte
# both define (the gate row tools/gate/rows/mali-jm-ref.sh). Then
# `cargo test -p yakogl-mali-panfrost --test jm_ref` compares the builder
# with every committed excerpt (it needs no shim).
#
# The full traces stay in build/jm_ref/ under the checkout (gitignored).
# Exit 0 equal or written, 1 a difference or a failed run, 2 a usage
# error, 3 a missing shim tree.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
work=${1:?usage: $0 <shim work dir> [--check] [scene ...]}
shift
check=
if [ "${1-}" = --check ]; then check=1; shift; fi
inst=$work/inst/lib64
[ -d "$inst" ] || inst=$work/inst/lib/$(gcc -dumpmachine)
if [ ! -f "$inst/libpanfrost_noop_drm_shim.so" ] ||
   ! grep -qs YAKOGL_STACK_FILL "$work"/mesa-*/src/gallium/drivers/panfrost/pan_cmdstream.c; then
  echo "jm_ref: MISSING shim tree: $work has no drm-shim build with tools/mali/mesa-drm-shim-g31.patch" \
       "(tools/mali/drm_shim_ref.sh build <mesa-26.2.1.tar.xz> $work)"
  exit 3
fi
out=$root/build/jm_ref
mkdir -p "$out"
(cd "$root" && cargo build -q -p yakogl-mali-panfrost --bin jm_ref_cut)
cut=${CARGO_TARGET_DIR:-$root/target}/debug/jm_ref_cut
# JM_REF_DIR: another directory of scenes.txt, shaders and excerpts
# (jm_ref/gl, the GL path's own scenes, tests/gl_ref.rs)
jdir=${JM_REF_DIR:-$here/jm_ref}
scenes=$jdir/scenes.txt
names=("$@")
if [ ${#names[@]} -eq 0 ]; then
  mapfile -t names < <(grep -v '^\s*\(#\|$\)' "$scenes" | awk '{print $1}')
fi
fail=0
for name in "${names[@]}"; do
  line=$(awk -v n="$name" '$1 == n' "$scenes")
  [ -n "$line" ] || { echo "jm_ref: no scene $name in $scenes"; exit 2; }
  read -r _ vs fs rest <<< "$line"
  read -r -a args <<< "$rest"
  t=$out/$name
  # three runs: a word Mesa leaves unwritten is told from a written one by
  # differing between them, and is kept as `..` (src/jm_walk.rs). It holds
  # what Mesa's stack held, which may be the same in every run (an address
  # half of a program linked at a fixed address), so each run fills it with
  # another byte (YAKOGL_STACK_FILL, tools/mali/mesa-drm-shim-g31.patch)
  ok=1
  for run in 1 2 3; do
    rm -f "$t.$run".trace*
    # pandecode appends .<process>.ctx-<n>.<frame> to the dump file name
    if ! LD_PRELOAD=$inst/libpanfrost_noop_drm_shim.so LD_LIBRARY_PATH=$inst \
         PAN_GPU_ID=7093 YAKOGL_STACK_FILL=$((run * 53)) MESA_LOADER_DRIVER_OVERRIDE=panfrost MESA_SHADER_CACHE_DISABLE=true \
         BIFROST_MESA_DEBUG=shaderdb PAN_MESA_DEBUG=linear,nocrc,trace,dump PANDECODE_DUMP_FILE="$t.$run.trace" \
         python3 -I -u "$root/tools/mali/gl_ref.py" "$inst" "$jdir/$vs" "$jdir/$fs" \
         ${args[@]+"${args[@]}"} > "$t.stdout" 2> "$t.stderr"; then
      tail -5 "$t.stderr"
      echo "jm_ref: $name: the draw failed"
      ok=
      break
    fi
    traces=("$t.$run".trace.*)
    [ -f "${traces[0]}" ] || { echo "jm_ref: $name: no trace was written"; ok=; break; }
    cat "${traces[@]}" > "$t.$run.trace"
    rm -f "${traces[@]}"
  done
  [ -n "$ok" ] || { fail=1; continue; }
  "$cut" "$name" "$t.1.trace" "$t.2.trace" "$t.3.trace" > "$t.mem"
  if [ -n "$check" ]; then
    # the same chains and rows, every byte equal where both excerpts define
    # it: whether three runs happen to leave an undefined word (a stack
    # slot) the same differs from one set of runs to the next, so a byte
    # `..` in either is not compared
    if python3 -I - "$t.mem" "$jdir/$name.mem" <<'PY'
import sys
def read(path):
    with open(path) as f:
        return [l.split() for l in f if l.strip() and not l.startswith('#')]
a, b = read(sys.argv[1]), read(sys.argv[2])
def same(x, y):
    if x[:-1] != y[:-1] or x[0] != 'row':
        return x == y
    return len(x[-1]) == len(y[-1]) and all(
        p == q or '..' in (p, q)
        for p, q in zip((x[-1][i:i + 2] for i in range(0, len(x[-1]), 2)),
                        (y[-1][i:i + 2] for i in range(0, len(y[-1]), 2))))
sys.exit(0 if len(a) == len(b) and all(same(x, y) for x, y in zip(a, b)) else 1)
PY
    then
      echo "jm_ref: $name: the excerpt is the committed one (where both define a byte)"
    else
      echo "jm_ref: $name: the excerpt differs from $jdir/$name.mem ($t.mem)"
      fail=1
    fi
  else
    cp "$t.mem" "$jdir/$name.mem"
    echo "jm_ref: $name: $jdir/$name.mem ($(grep -c '^row' "$t.mem") rows)"
  fi
done
exit $fail
