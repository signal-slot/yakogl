#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# deqp_ref.sh - one command from a GLSL ES 1.00 shader pair to a Mesa 26.2.1
# reference of the gm2_* kind (tools/mali/testdata/gm2_*): <prefix>.vert,
# <prefix>.frag and <prefix>.expect.json (trace, secondary_offset, regions).
# Used for the deqp_<family>_<shape> references (tools/mali/README-deqp_ref.md).
#
# Usage:
#   tools/mali/deqp_ref.sh <in.vert> <in.frag> <out-prefix> [--instrument pan_shc|shim] [--prim triangles|points]
#                          [--attrib-bindings L] [--zero-uniforms]
#
#   Example (the pair under testdata/deqp_shapes/, the reference beside it):
#     tools/mali/deqp_ref.sh tools/mali/testdata/deqp_shapes/intval_1.vert \
#         tools/mali/testdata/deqp_shapes/intval_1.frag tools/mali/testdata/deqp_intval_1
#
#   deqp_ref.sh --prepare-shim
#                         build the drm-shim once (Mesa extracted and built under
#                         the lock) and exit. A caller that runs many references
#                         at once (corpus_diff.py --stage ref) does this first,
#                         so no parallel job extracts the tarball itself.
#
#   deqp_ref.sh --print-llvm
#                         print the LLVM a Mesa build would use and exit (non-zero
#                         naming LLVM_DIR when there is none).
#
#   --instrument shim     Mesa's gallium panfrost on drm-shim, one draw with
#                         --uniform-values, expect.json by
#                         `pan_ref_diff.py extract --draw` (the gm2_* method).
#   --instrument pan_shc  pan_shc through glsl2pan.py (the same regions and
#                         facts, from pan_shc's JSON; a FAU word the driver
#                         fills is null, a constant is its hex). The trace
#                         field names <prefix>.pan_shc.json.
#   default               shim when the fragment shader has a mediump or lowp
#                         value (a precision statement, a qualifier) or reads
#                         gl_FragCoord (README-pan_shc.md, Known gaps: the GLSL
#                         path lowers those to fp16 and pan_shc's SPIR-V path
#                         does not); pan_shc otherwise.
#   --prim                triangles (default) or points.
#   --attrib-bindings L   NAME=LOC,... : glBindAttribLocation before the link
#                         (gl_ref.py; aliased locations allowed). Shim only:
#                         the default instrument is then shim.
#   --zero-uniforms       the shim draw without --uniform-values: every
#                         uniform word is 0 (for a program whose uniforms
#                         gl_ref.py cannot set, a uvec2 or a struct with a
#                         sampler). Shim only, as --attrib-bindings.
#
# Environment (each is built the documented way into $CONNECTED_DEPS_DIR when
# absent: the tarball of third_party/mesa-26.2.1/UPSTREAM, fetched there once):
#   MESA_PAN_TREE  a Mesa 26.2.1 tree from build_pan_shc.sh
#                  (default $CONNECTED_DEPS_DIR/mesa-pan/mesa-26.2.1)
#   PAN_SHC        its pan_shc binary (default $MESA_PAN_TREE/build-pan/src/panfrost/pan_shc/pan_shc)
#   MESA_SHIM_WORK drm_shim_ref.sh's work dir (default $CONNECTED_DEPS_DIR/mesa-shim);
#                  needed by the shim instrument only
#   LLVM_DIR       the LLVM for a Mesa build (default: found, see find_llvm)
#   GLSLANG        glslangValidator (pan_shc instrument only)
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"

usage() { sed -n '9,12p' "$0" >&2; exit 2; }
die() { echo "deqp_ref: $*" >&2; exit 1; }


# find_llvm: the LLVM the Mesa builds use (drm_shim_ref.sh, build_pan_shc.sh read
# LLVM_DIR; their default /usr/lib/llvm/23 is not on every machine). Order:
# LLVM_DIR when set; the old default when it exists; llvm-config on PATH; the
# newest /usr/lib/llvm-*/ with lib/cmake/llvm. Prints the directory.
find_llvm() {
  local d
  if [ -n "${LLVM_DIR-}" ]; then
    [ -d "$LLVM_DIR" ] || return 1
    echo "$LLVM_DIR"; return 0
  fi
  if [ -d /usr/lib/llvm/23 ]; then echo /usr/lib/llvm/23; return 0; fi
  if command -v llvm-config >/dev/null 2>&1; then
    d=$(llvm-config --prefix 2>/dev/null) && [ -d "$d" ] && { echo "$d"; return 0; }
  fi
  for d in $(ls -d /usr/lib/llvm-* 2>/dev/null | sort -V -r); do
    if [ -d "$d/lib/cmake/llvm" ]; then echo "$d"; return 0; fi
  done
  return 1
}
use_llvm() {
  local d
  d=$(find_llvm) || die "no LLVM found (LLVM_DIR unset or not a directory; no /usr/lib/llvm/23, no llvm-config on PATH, no /usr/lib/llvm-*/lib/cmake/llvm): set LLVM_DIR to an LLVM install"
  export LLVM_DIR="$d"
  export PKG_CONFIG_PATH="$d/lib/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
  echo "deqp_ref: LLVM_DIR=$d" >&2
}

if [ "${1-}" = --print-llvm ] && [ $# -eq 1 ]; then use_llvm; exit 0; fi

PREPARE=""
if [ "${1-}" = --prepare-shim ] && [ $# -eq 1 ]; then
  PREPARE=1 VS=/dev/null FS=/dev/null OUT=/dev/null
  set --
else
  [ $# -ge 3 ] || usage
  VS=$1 FS=$2 OUT=$3
  shift 3
fi
INSTRUMENT="" PRIM=triangles BINDINGS="" VALUES=--uniform-values
while [ $# -gt 0 ]; do
  case "$1" in
  --instrument) [ $# -ge 2 ] || usage; INSTRUMENT=$2; shift 2 ;;
  --prim) [ $# -ge 2 ] || usage; PRIM=$2; shift 2 ;;
  --attrib-bindings) [ $# -ge 2 ] || usage; BINDINGS=$2; shift 2 ;;
  --zero-uniforms) VALUES=""; shift ;;
  *) usage ;;
  esac
done
case "$INSTRUMENT" in ""|pan_shc|shim) ;; *) usage ;; esac
case "$PRIM" in triangles|points) ;; *) usage ;; esac
[ -n "$PREPARE" ] || { [ -f "$VS" ] && [ -f "$FS" ]; } || die "no such shader: $VS or $FS"

if [ -n "$BINDINGS" ] || [ -z "$VALUES" ]; then
  [ "${INSTRUMENT:-shim}" = shim ] || die "--attrib-bindings and --zero-uniforms need --instrument shim"
  INSTRUMENT=shim
fi
if [ -z "$INSTRUMENT" ]; then
  # comments do not count; the language has no mediump text outside them
  if sed -e 's://.*$::' "$FS" | tr '\n' ' ' | sed -e 's:/\*[^*]*\*\+\([^/*][^*]*\*\+\)*/::g' |
       grep -Eq '\b(mediump|lowp)\b|gl_FragCoord'; then
    INSTRUMENT=shim
  else
    INSTRUMENT=pan_shc
  fi
fi

DEPS="${CONNECTED_DEPS_DIR:-}"
TARBALL_SHA=$(sed -n 's/^tarball-sha256: *//p' "$ROOT/third_party/mesa-26.2.1/UPSTREAM")
TARBALL_URL=$(sed -n 's/^tarball: *//p' "$ROOT/third_party/mesa-26.2.1/UPSTREAM")

# tarball: the Mesa 26.2.1 tarball, fetched once and checked against UPSTREAM
tarball() {
  [ -n "$DEPS" ] || die "set CONNECTED_DEPS_DIR (or MESA_PAN_TREE/PAN_SHC/MESA_SHIM_WORK) to build Mesa"
  local t="$DEPS/mesa-tarball/mesa-26.2.1.tar.xz"
  if [ ! -f "$t" ]; then
    mkdir -p "$DEPS/mesa-tarball"
    curl -fsSL -o "$t.part" "$TARBALL_URL"
    echo "$TARBALL_SHA  $t.part" | sha256sum -c - >&2 || { rm -f "$t.part"; die "tarball sha256 differs from UPSTREAM"; }
    mv "$t.part" "$t"
  fi
  echo "$t"
}

TMP="$(mktemp -d "${TMPDIR:-/tmp}/deqp_ref.XXXXXX")"
trap 'rm -rf "$TMP"' EXIT
NAME="$(basename "$OUT")"
mkdir -p "$(dirname "$OUT")"

if [ "$INSTRUMENT" = shim ] || [ -n "$PREPARE" ]; then
  WORK="${MESA_SHIM_WORK:-${DEPS:+$DEPS/mesa-shim}}"
  [ -n "$WORK" ] || die "set MESA_SHIM_WORK or CONNECTED_DEPS_DIR"
  # The first build runs once: jobs that start together (corpus_diff --jobs N)
  # wait on the lock beside the shim directory, then find the finished
  # install. drm_shim_ref.sh installs by rename, so a job that does not take
  # the lock never sees a half install either.
  shim_built() {
    [ -f "$WORK/inst/lib64/libpanfrost_noop_drm_shim.so" ] ||
      [ -f "$WORK/inst/lib/$(gcc -dumpmachine)/libpanfrost_noop_drm_shim.so" ]
  }
  if ! shim_built; then
    command -v flock >/dev/null || die "flock is needed for the first shim build"
    mkdir -p "$(dirname "$WORK")"
    exec 9> "$WORK.lock"
    flock 9
    shim_built || { use_llvm; "$HERE/drm_shim_ref.sh" build "$(tarball)" "$WORK" >&2; }
    flock -u 9
    exec 9>&-
  fi
  shim_built || die "no shim build at $WORK"
  [ -z "$PREPARE" ] || { echo "deqp_ref: shim ready in $WORK" >&2; exit 0; }
  "$HERE/drm_shim_ref.sh" run "$WORK" "$VS" "$FS" "$TMP/$NAME" --prim "$PRIM" ${VALUES:+"$VALUES"} ${BINDINGS:+--attrib-bindings "$BINDINGS"} >&2
  # the trace field is the trace's file name, so the trace carries <name>.trace
  python3 -I "$HERE/pan_ref_diff.py" extract "$TMP/$NAME.trace" --draw > "$TMP/expect.json"
else
  TREE="${MESA_PAN_TREE:-${DEPS:+$DEPS/mesa-pan/mesa-26.2.1}}"
  [ -n "$TREE" ] || die "set MESA_PAN_TREE or CONNECTED_DEPS_DIR"
  PAN_SHC="${PAN_SHC:-$TREE/build-pan/src/panfrost/pan_shc/pan_shc}"
  if [ ! -x "$PAN_SHC" ]; then
    use_llvm
    if [ -f "$TREE/build-pan/build.ninja" ]; then
      "$HERE/build_pan_shc.sh" --update "$TREE" >&2
    else
      "$HERE/build_pan_shc.sh" "$(tarball)" "$(dirname "$TREE")" >&2
    fi
  fi
  [ -x "$PAN_SHC" ] || die "no pan_shc at $PAN_SHC"
  export PAN_SHC
  python3 -I "$HERE/glsl2pan.py" "$VS" "$FS" --prim "$PRIM" > "$TMP/$NAME.pan_shc.json" 2> "$TMP/$NAME.disasm" ||
    { tail -5 "$TMP/$NAME.disasm" >&2; die "pan_shc failed"; }
  python3 -I - "$HERE" "$TMP/$NAME.pan_shc.json" "$NAME.pan_shc.json" > "$TMP/expect.json" <<'PY'
import json
import sys
sys.path.insert(0, sys.argv[1])
import pan_ref_diff as p
build, regions, position, sec = p.read_pan_shc(sys.argv[2])
out = {}
for name, r in regions.items():
    out[name] = {"va": r["va"], "found": True, "words": ["%016x" % w for w in r["words"]],
                 "text": [], "work_reg_count": r["work_reg_count"],
                 "preload": "0x%016x" % r["preload"],
                 "fau": [None if w is None else "%08x" % w for w in r["fau"]]}
json.dump({"trace": sys.argv[3], "secondary_offset": sec, "regions": out}, sys.stdout, indent=1)
print()
PY
fi

cp "$VS" "$OUT.vert"
cp "$FS" "$OUT.frag"
mv "$TMP/expect.json" "$OUT.expect.json"
echo "deqp_ref: $OUT.{vert,frag,expect.json} ($INSTRUMENT, $PRIM)"
