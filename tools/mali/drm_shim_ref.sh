#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# drm_shim_ref.sh - the reference arm pan_shc is checked against on the host:
# Mesa's own GL driver for the Mali-G610 (gallium panfrost on panthor) or,
# with --gpu g31, for the Mali-G31 (gallium panfrost on panfrost, the job
# manager), run without a GPU on Mesa's drm-shim, compiling a program the way
# an application's draw makes it compile, with st/mesa's GLSL path.
#
# Usage:
#   tools/mali/drm_shim_ref.sh build <mesa-X.Y.Z.tar.xz> <work dir>
#       extract the tarball into <work dir>/mesa-X.Y.Z (deleted first), build
#       panfrost, EGL, GLES 2 and the drm-shim, and install into <work dir>/inst.
#       A 26.2.1 tree gets tools/mali/mesa-drm-shim-g31.patch (below).
#   tools/mali/drm_shim_ref.sh run <work dir> vs.vert fs.frag <out prefix> [--gpu G] [gl_ref.py options]
#       draw once with the program (tools/mali/gl_ref.py: --prim, --size,
#       --viewport, --depth-range) on the shim and keep
#       <out prefix>.trace (pandecode: the programs' bytes), .stdout and
#       .stderr (BIFROST_MESA_DEBUG=shaders,shaderdb: NIR and disassembly).
#       --gpu: the GPU the shim reports, g610 (default), g310v1 .. g310v5 or
#       g31.
#
# g610 and g310vN (arch 10, CSF): the shim presents panthor.
# The shim reports GPU_ID <PAN_GPU_ID> << 16 (panfrost_noop.c pan_get_gpu_id)
# and the variant after a colon as the low byte of CORE_FEATURES
# (pan_get_gpu_variant), revision 0; every other register it answers is the
# G610 dump of panfrost_noop.c:176-191, whatever the GPU id. g610 is
# PAN_GPU_ID=a867 (the board's GPU_ID is 0xa8670005; pan_shc's bytes are the
# same for 0xa8670000 and 0xa8670005, tools/mali/README-pan_shc.md). g310vN is
# PAN_GPU_ID=ac74:<N-1>: Mesa's model table (src/panfrost/model/pan_model.c:
# 91-99) names the Mali-G310 PAN_PROD_ID(10, 12, 4) (arch major 10, arch
# minor 12, product major 4) with variants 0..4, "G310v1".."G310v5". The arch
# revision nibble (7) is not in Mesa's table and nothing in Mesa reads it
# (PAN_ARCH_REV has no user); it is assumed (docs/notes/mali-g310-vs-g610.md).
# MESA_LOADER_DRIVER_OVERRIDE=panthor. Without an override the loader (25.0
# and 26.2.1: loader_get_driver_for_fd asks the PCI id before the kernel
# driver's name, src/loader/loader.c:779-806) takes the PCI id of the host's
# own render node for the shim's fd and loads that driver: on a virtio-gpu
# host 26.2.1 logs "pci id for fd 5: 1af4:1050, driver virtio_gpu" and makes
# no screen.
#
# g31 (arch 7, job manager) is PAN_GPU_ID=7093, the board's GPU_ID 0x70930000
# (Mali-G31 of the Allwinner H618, r0p0). In Mesa 26.2.1: pan_arch() of
# 0x70930000 is PAN_ARCH_MAJOR, 7 (src/panfrost/model/pan_model.h:25, 100-117);
# pan_prod_id() is PAN_PROD_ID(7, 0, 3) (arch major 7, arch minor 0, product
# major 3; pan_model.h:119-127; the arch revision nibble 9 is not part of it),
# which pan_model.c:79 names "G31" with variant 0. panfrost_noop.c is one shim
# for both kernels: an id whose arch (id >> 12) is 9 or less is presented as
# the platform device "panfrost" with panfrost's ioctls and DRM version 1.1
# (panfrost_noop.c:303-333); GPU_PROD_ID is PAN_GPU_ID and GPU_REVISION 0
# (:56-101), which panfrost_kmod.c:186-188 makes the gpu_id 0x70930000. The
# kmod back end is chosen by the DRM driver name the shim reports, not by
# the loader (pan_kmod.c:54-72), so the draw takes panfrost_kmod and
# gallium's job-manager path (pan_jm.c). MESA_LOADER_DRIVER_OVERRIDE=panfrost
# (needed for the reason above) names the gallium driver the board's loader
# takes from its kernel driver's name (loader.c:779-806); "panfrost" and
# "panthor" are one driver descriptor
# (src/gallium/auxiliary/target-helpers/drm_helper.h:332-333), so the trace
# is the same with either. The shim as
# 26.2.1 ships it answers no DRM_PANFROST_PARAM_L2_FEATURES, which
# panfrost_kmod.c:197-198 requires, so no job-manager id makes a screen;
# tools/mali/mesa-drm-shim-g31.patch answers it, and SHADER_PRESENT,
# TILER_FEATURES and MMU_FEATURES, with the board's registers for
# PAN_GPU_ID=7093 only (the panthor path and every other id are unchanged).
# The other registers Mesa reads (MEM_FEATURES, THREAD_*, MAX_THREADS,
# TEXTURE_FEATURES*) are the shim's defaults, not the board's.
# Mesa releases before the glibc that defines once_flag (25.0 here) do not
# build against it; tools/mali/mesa-glibc-once_flag.patch is the guard 26.2.1
# carries (src/c11/threads.h, src/c11/impl/threads_posix.c), applied only to a
# tree that lacks it. It touches no compiler or driver code.
# Needs what tools/mali/build_pan_shc.sh needs, and python3 for gl_ref.py.
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
LLVM_DIR="${LLVM_DIR:-/usr/lib/llvm/23}"
export PATH="$LLVM_DIR/bin:$PATH"
export PKG_CONFIG_PATH="$LLVM_DIR/lib64/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"

usage() { sed -n '11,22p' "$0" >&2; exit 2; }

case "${1-}" in
build)
  [ $# -eq 3 ] || usage
  TARBALL="$(cd "$(dirname "$2")" && pwd)/$(basename "$2")"
  WORK="$(mkdir -p "$3" && cd "$3" && pwd)"
  NAME=$(basename "$TARBALL" .tar.xz)
  SRC="$WORK/$NAME"
  rm -rf "$SRC" "$WORK/inst" "$WORK"/inst.new.*
  tar -C "$WORK" -xf "$TARBALL"
  if ! grep -q __once_flag_defined "$SRC/src/c11/threads.h"; then
    patch -d "$SRC" -p1 < "$HERE/mesa-glibc-once_flag.patch"
  fi
  if [ "$(cat "$SRC/VERSION")" = 26.2.1 ]; then
    patch -d "$SRC" -p1 < "$HERE/mesa-drm-shim-g31.patch"
  fi
  meson setup "$SRC/build" "$SRC" -Dbuildtype=debug -Dgallium-drivers=panfrost \
    -Dvulkan-drivers= -Dtools=drm-shim -Dplatforms= -Dglx=disabled -Degl=enabled \
    -Dgbm=disabled -Dgles1=disabled -Dgles2=enabled -Dopengl=false -Dglvnd=disabled \
    -Dprefix="$WORK/inst"
  # install under DESTDIR, then rename into place: $WORK/inst appears whole
  # or not at all (the prefix is the final one, so nothing that records a
  # path moves)
  STAGE="$WORK/inst.new.$$"
  DESTDIR="$STAGE" ninja -C "$SRC/build" install
  mv "$STAGE$WORK/inst" "$WORK/inst"
  rm -rf "$STAGE"
  echo "drm_shim_ref: $NAME installed in $WORK/inst"
  ;;
run)
  [ $# -ge 5 ] || usage
  WORK="$(cd "$2" && pwd)"
  VS=$3 FS=$4 OUT=$5
  shift 5
  # --gpu is this script's option; the others go to gl_ref.py
  GPU=g610 ARGS=()
  while [ $# -gt 0 ]; do
    if [ "$1" = --gpu ]; then
      [ $# -ge 2 ] || usage
      GPU=$2
      shift 2
    else
      ARGS+=("$1")
      shift
    fi
  done
  case "$GPU" in
  g610) PAN_GPU_ID=a867 LOADER=panthor ;;
  g310v[1-5]) PAN_GPU_ID=ac74:$((${GPU#g310v} - 1)) LOADER=panthor ;;
  g31) PAN_GPU_ID=7093 LOADER=panfrost ;;
  *) echo "drm_shim_ref: unknown --gpu $GPU (g610, g310v1 .. g310v5, g31)" >&2; exit 2 ;;
  esac
  INST=$WORK/inst/lib64
  # Debian-style hosts install under lib/<multiarch> instead of lib64
  [ -d "$INST" ] || INST=$WORK/inst/lib/$(gcc -dumpmachine)
  [ -f "$INST/libpanfrost_noop_drm_shim.so" ] ||
    { echo "drm_shim_ref: $WORK has no build (run the build form)" >&2; exit 1; }
  if [ "$GPU" = g31 ] && ! grep -qs 'PAN_GPU_ID=7093' "$WORK"/mesa-*/src/panfrost/drm-shim/panfrost_noop.c; then
    echo "drm_shim_ref: $WORK's shim lacks tools/mali/mesa-drm-shim-g31.patch (run the build form again)" >&2
    exit 1
  fi
  rm -f "$OUT".trace*
  # pandecode appends .ctx-<n>.<frame> to the dump file name
  # python3 -u is unbuffered by itself, so no stdbuf is needed and the
  # process preloads only the shim.
  LD_PRELOAD=$INST/libpanfrost_noop_drm_shim.so LD_LIBRARY_PATH=$INST \
    PAN_GPU_ID=$PAN_GPU_ID MESA_LOADER_DRIVER_OVERRIDE=$LOADER MESA_SHADER_CACHE_DISABLE=true \
    BIFROST_MESA_DEBUG=shaders,shaderdb PAN_MESA_DEBUG=trace PANDECODE_DUMP_FILE="$OUT.trace" \
    python3 -u "$HERE/gl_ref.py" "$INST" "$VS" "$FS" ${ARGS[@]+"${ARGS[@]}"} > "$OUT.stdout" 2> "$OUT.stderr" || {
      tail -5 "$OUT.stderr" >&2
      echo "drm_shim_ref: the draw failed" >&2
      exit 1
    }
  traces=("$OUT".trace.*)
  [ -f "${traces[0]}" ] || { echo "drm_shim_ref: no trace was written" >&2; exit 1; }
  cat "${traces[@]}" > "$OUT.trace"
  rm -f "${traces[@]}"
  grep '^gl_ref:' "$OUT.stdout"
  echo "drm_shim_ref: $OUT.trace"
  ;;
*) usage ;;
esac
