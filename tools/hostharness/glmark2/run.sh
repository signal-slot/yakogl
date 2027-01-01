#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# glmark2-es2's default benchmark set on the host, against YakoGL built for
# each GPU with the Linux OSAL (nothing is rendered; the GL core, the
# in-process compiler and the back end's command generation run), recording
# every shader text, compile/link failure, GL error, refused draw,
# incomplete-texture line and the EGL config (README.md).
#
# usage: run.sh <GLMARK2_SRC> [out] [gpu...]
#   GLMARK2_SRC  glmark2 at 22c527cb0556f3a1ac4445aaa52cc532760928d5 (a git
#                checkout, which is verified, or the GitHub archive of that
#                commit, which cannot be)
#   out          work directory (default: build/glmark2-host)
#   gpu          powervr vivante v3d (default: those three), mali (opt-in:
#                its archive is built by mali/CMakeLists.txt, and shim.c
#                answers its OSAL contract, README.md "GPUs"), v3d71 (opt-in:
#                the Pi 5's 7.1 table, cmake -DYAKOGL_GPU=v3d71, cargo
#                gpu-v3d71, on the same host model of the V3D; README.md
#                "The V3D 7.1")
#
# environment:
#   GM2_FRAMES=3     frames per scene (glmark2's nframes option)
#   GM2_OFFSCREEN=1  run every entry with glmark2's --off-screen (the Pi 5
#                    image's CONFIG_GLMARK2_ARGS); unset or 0: windowed
#   GM2_SIZE=800x600 window size (glmark2's default, and the boards')
#   GM2_WRITE=1      write FINDINGS.md (powervr, vivante), FINDINGS-v3d.md
#                    (v3d) and FINDINGS-mali-allscenes.md (mali) from the run
#                    (default); 0 leaves the tree alone.
#                    The shader corpus is written to <out>/shaders either
#                    way (powervr, vivante runs); it is GPL-3.0 text and is
#                    never committed (tools/shaders/glmark2/README.md)
#   GM2_JOBS         parallel scene runs (default: nproc; 1 with GM2_PROFILE)
#   GM2_KICKS=1      on the PowerVR, log after every draw the framebuffer it
#                    rendered into and the kick holding it ("gm2: draw",
#                    shim.c), to read a scene's pass order in logs/powervr/
#   GM2_ENTRIES=RE   run only the list entries matching the extended regex RE
#                    (e.g. '^(terrain|shadow|refract)$'); needs GM2_WRITE=0
#   GM2_MALI_SHADER_NIR=0  the Mali's archive with the crate feature
#                    mali-old-walks (the old walks alone, without the shader
#                    NIR compile path, docs/notes/mali-shader-nir.md section
#                    7.4); mali only, in a work directory of its own (the
#                    feature set differs). Unset or 1: mali-shader-nir, the
#                    default of every Mali build
#   GM2_REATTACH=1   turn on the gl re-attach guard (gl_set_reattach_same_keeps,
#                    shim.c) before the first GL call; "gm2: reattach guard on"
#                    in each log. Default off, as the library's.
#   GM2_DK_POOL=1    on the Vivante (the only GPU then, GM2_WRITE=0): the
#                    STM32MP257F-DK's library (the vivante-st profile, the
#                    test knobs for its kick log) over that board's glmark2
#                    carve-out, pool, deferred frees and window, so that every
#                    buffer has its address on the board, and one line per kick
#                    and per allocation with them (README.md, "The
#                    STM32MP257F-DK's addresses"). Unset or 0: off
#   GM2_PROFILE=1    time every GL and EGL call per entry point and phase
#                    (shim.c "gm2: gl-time" lines) and write
#                    <out>/profile-<gpu>.md (report.py --profile)
#   GM2_PERF=1       also sample each entry's counted frames with perf record
#                    (implies GM2_PROFILE=1): logs/<gpu>/<i>.perf-self.txt and
#                    .perf-children.txt, per function; GM2_PERF_FREQ=2000 Hz
#   YAKOGL_V3D_*     the V3D's settings (src/osal/linux.c, "the V3D"); each
#                    one not set is taken from the Pi 4's glmark2 image,
#                    driver/samples/zephyr/glmark2/boards/rpi_4b.conf (its
#                    CONFIG_YAKOGL_V3D_* lines: the 96 MiB carve-out);
#                    for v3d71 from the Pi 5's, boards/rpi_5.conf
#   YAKOGL_GC_CARVEOUT_BYTES  the GC7000's GPU memory (src/osal/linux.c);
#                    unset, the i.MX8MP glmark2 image's carve-out less the
#                    board's window and screen (below; gc-settings.txt)
#   CFLAGS           C flags appended to the harness's own -Os -g for the
#                    library's C (the state generators, the OSAL), so a
#                    later flag wins (CFLAGS=-O2, the Zephyr glmark2
#                    image's level)
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../../.." && pwd)"
COMMIT=22c527cb0556f3a1ac4445aaa52cc532760928d5
VERSION=2023.01 # meson.build's project version at that commit

die() { echo "glmark2/run.sh: $*" >&2; exit 1; }

[ $# -ge 1 ] || { sed -n '3,78p' "$0"; exit 2; }
# The physical path: the tree is often reached through a symlink (the
# dependency layout's glmark2-src, tools/cts/deps-env.sh --layout, is one), and git reports its top level resolved, so the comparison below
# must see the same spelling on both sides.
GM_ROOT="$(cd "$1" && pwd -P)" || die "no directory $1"
OUT="${2:-$ROOT/build/glmark2-host}"
shift $(( $# >= 2 ? 2 : 1 ))
GPUS=("$@")
[ ${#GPUS[@]} -gt 0 ] || GPUS=(powervr vivante v3d)
FRAMES="${GM2_FRAMES:-3}"
SIZE="${GM2_SIZE:-800x600}"
case "${GM2_OFFSCREEN:-0}" in
  0) OFFSCREEN="" ;;
  1) OFFSCREEN="--off-screen" ;;
  *) die "GM2_OFFSCREEN must be 0 or 1, not '${GM2_OFFSCREEN}'" ;;
esac
case "${GM2_MALI_SHADER_NIR:-1}" in
  0 | 1) ;;
  *) die "GM2_MALI_SHADER_NIR must be 0 (the old walks alone) or 1 (the default), not '${GM2_MALI_SHADER_NIR}'" ;;
esac
DK_POOL="${GM2_DK_POOL:-0}"
case "$DK_POOL" in
  0) ;;
  1) [ "${GPUS[*]}" = vivante ] || die "GM2_DK_POOL=1 is the STM32MP257F-DK's: name vivante as the only gpu"
     [ "${GM2_WRITE:-1}" = 0 ] || die "GM2_DK_POOL=1 is not the findings' run: set GM2_WRITE=0" ;;
  *) die "GM2_DK_POOL must be 0 or 1, not '$DK_POOL'" ;;
esac
[ "${GM2_PERF:-0}" = 1 ] && GM2_PROFILE=1
PROFILE="${GM2_PROFILE:-0}"
# one run at a time when timing, so the runs do not share the CPU
[ "$PROFILE" = 1 ] && JOBS="${GM2_JOBS:-1}" || JOBS="${GM2_JOBS:-$(nproc)}"
[ -z "${GM2_ENTRIES:-}" ] || [ "${GM2_WRITE:-1}" = 0 ] ||
  die "GM2_ENTRIES runs part of the list: set GM2_WRITE=0 (the findings files list every entry)"
if [ "${GM2_PERF:-0}" = 1 ]; then
  command -v perf > /dev/null || die "GM2_PERF=1 needs perf"
fi

[ -f "$GM_ROOT/src/default-benchmarks.h" ] || die "$GM_ROOT is not a glmark2 tree (no src/default-benchmarks.h)"
# a git checkout of its own (not a directory inside another tree)
if [ "$(git -C "$GM_ROOT" rev-parse --show-toplevel 2>/dev/null)" = "$GM_ROOT" ]; then
  head=$(git -C "$GM_ROOT" rev-parse HEAD)
  dirty=$(git -C "$GM_ROOT" status --porcelain --untracked-files=no)
  [ "$head" = "$COMMIT" ] && [ -z "$dirty" ] ||
    die "$GM_ROOT is at $head (local changes: '${dirty}'), not the pinned $COMMIT without local changes"
  provenance="git checkout at $COMMIT"
else
  case "$(basename "$GM_ROOT")" in
    "glmark2-$COMMIT") provenance="GitHub archive glmark2-$COMMIT (not a git tree: the commit is the archive's name)" ;;
    *) die "$GM_ROOT is neither a git checkout nor the archive directory glmark2-$COMMIT" ;;
  esac
fi
for g in "${GPUS[@]}"; do
  case "$g" in
    powervr | vivante | v3d | v3d71 | mali) ;;
    *) die "unknown gpu '$g' (powervr, vivante, v3d, v3d71, mali)" ;;
  esac
done

# The V3D's settings as the Pi 4's glmark2 image has them: each
# CONFIG_YAKOGL_V3D_<NAME> of its board file becomes YAKOGL_V3D_<NAME> for
# src/osal/linux.c (y = 1, n = 0), unless the environment sets it already.
# The values are listed in v3d-settings.txt.
PI4_CONF="$ROOT/driver/samples/zephyr/glmark2/boards/rpi_4b.conf"
[ -f "$PI4_CONF" ] || die "no $PI4_CONF"
# v3d71 (the Pi 5's 7.1 table) takes the Pi 5 image's lines instead, read
# here before the Pi 4's are exported: one NAME=value per line, the
# environment's value where it sets one. run_entry runs the v3d71 entries
# with exactly these (the Pi 4 values of names the file lacks unset).
PI5_CONF="$ROOT/driver/samples/zephyr/glmark2/boards/rpi_5.conf"
V3D71_SETTINGS=()
for g in "${GPUS[@]}"; do
  [ "$g" = v3d71 ] || continue
  [ -f "$PI5_CONF" ] || die "no $PI5_CONF"
  for name in $(env | sed -n 's/^\(YAKOGL_V3D_[A-Z0-9_]*\)=.*/\1/p'); do
    V3D71_SETTINGS+=("$name=${!name}")
  done
  while IFS='=' read -r name value; do
    name="${name#CONFIG_}"
    case "$value" in y) value=1 ;; n) value=0 ;; esac
    [ -n "${!name+x}" ] || V3D71_SETTINGS+=("$name=$value")
  done < <(grep -E '^CONFIG_YAKOGL_V3D_[A-Z0-9_]+=' "$PI5_CONF")
  grep -q '^YAKOGL_V3D_CARVEOUT_BYTES=' <<<"$(printf '%s\n' "${V3D71_SETTINGS[@]}")" ||
    die "$PI5_CONF sets no CONFIG_YAKOGL_V3D_CARVEOUT_BYTES"
done
while IFS='=' read -r name value; do
  name="${name#CONFIG_}"
  case "$value" in y) value=1 ;; n) value=0 ;; esac
  [ -n "${!name+x}" ] || export "$name=$value"
done < <(grep -E '^CONFIG_YAKOGL_V3D_[A-Z0-9_]+=' "$PI4_CONF")
[ -n "${YAKOGL_V3D_CARVEOUT_BYTES:-}" ] || die "$PI4_CONF sets no CONFIG_YAKOGL_V3D_CARVEOUT_BYTES"

# The GC7000's GPU memory as the i.MX8MP's glmark2 image has it (issue
# #814): the size of the gpu-carveout node of the image's board overlay, else
# of the board's own device tree, less what the board layer keeps there
# itself (the 800x600 window and the 1280x800 panel-sized screen copy,
# driver/zephyr/lib/board/imx8mp/board_imx8mp.c). src/osal/linux.c refuses an
# allocation past it (YAKOGL_GC_CARVEOUT_BYTES), as the board's pool does.
# The environment's value wins; the one used is in gc-settings.txt.
# carveout_bytes FILE: the reg size of FILE's gpu-carveout node, empty if none
carveout_bytes() {
  sed -n '/gpu-carveout@/,/;/p' "$1" | grep -m1 -E '^\s*reg\s*=' |
    sed -E 's/.*<\s*[^ ]+\s+([^>]+)>.*/\1/; s/^DT_SIZE_M\(([0-9]+)\)\s*$/\1 MiB/' | {
    read -r size unit || exit 0
    case "$unit:$size" in
      MiB:[0-9]*) echo $((size << 20)) ;;
      :0x* | :[0-9]*) echo $((size)) ;;
    esac
  }
}
if [ "$DK_POOL" = 1 ]; then
  # the DK image's own pool refuses what does not fit, not linux.c's budget
  export YAKOGL_GC_CARVEOUT_BYTES=0
fi
IMX8MP_OVERLAY="$ROOT/driver/samples/zephyr/glmark2/boards/verdin_imx8mp_mimx8ml8_a53.overlay"
IMX8MP_DTS="$ROOT/driver/boards/toradex/verdin_imx8mp/verdin_imx8mp_mimx8ml8_a53.dts"
if [ -z "${YAKOGL_GC_CARVEOUT_BYTES:-}" ]; then
  gc_carve=$(carveout_bytes "$IMX8MP_OVERLAY" || true)
  gc_from="$IMX8MP_OVERLAY"
  if [ -z "$gc_carve" ]; then
    gc_carve=$(carveout_bytes "$IMX8MP_DTS" || true)
    gc_from="$IMX8MP_DTS"
  fi
  [ -n "$gc_carve" ] || die "no gpu-carveout size in $IMX8MP_OVERLAY or $IMX8MP_DTS"
  GC_BOARD_BYTES=$(( 800 * 600 * 4 + 1280 * 800 * 4 ))
  export YAKOGL_GC_CARVEOUT_BYTES=$(( gc_carve - GC_BOARD_BYTES ))
  gc_note="the carve-out of ${gc_from#"$ROOT"/}, $gc_carve bytes, less $GC_BOARD_BYTES for the board's window and screen"
elif [ "$DK_POOL" = 1 ]; then
  gc_note="no budget: GM2_DK_POOL=1 has the STM32MP257F-DK's pool"
else
  gc_note="from the environment"
fi

mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
GM="$GM_ROOT/src"
echo "glmark2: $provenance" | tee "$OUT/provenance.txt"
env | grep -E '^YAKOGL_V3D_' | sort > "$OUT/v3d-settings.txt" || true
if [ ${#V3D71_SETTINGS[@]} -gt 0 ]; then
  printf '%s\n' "${V3D71_SETTINGS[@]}" | sort > "$OUT/v3d71-settings.txt"
fi
echo "YAKOGL_GC_CARVEOUT_BYTES=$YAKOGL_GC_CARVEOUT_BYTES ($gc_note)" | tee "$OUT/gc-settings.txt"

# ---------------------------------------------------------------------------
# glmark2: upstream's sources, unchanged (src/meson.build's common_sources,
# the GLESv2 glad loader, the EGL state, the bundled image libraries), as
# driver/samples/zephyr/glmark2/CMakeLists.txt lists them, with upstream's
# own libmatrix/util.cc (the host reads the data files from GLMARK2_SRC/data).
# GPU-independent: built once.
# ---------------------------------------------------------------------------
GMO="$OUT/glmark2-obj"
mkdir -p "$GMO"
cxx_src=(benchmark-collection.cpp benchmark.cpp canvas-generic.cpp gl-headers.cpp
  gl-visual-config.cpp image-reader.cpp
  libmatrix/log.cc libmatrix/mat.cc libmatrix/program.cc libmatrix/shader-source.cc libmatrix/util.cc
  main-loop.cpp mesh.cpp model.cpp options.cpp results-file.cpp
  scene-buffer.cpp scene-build.cpp scene-bump.cpp scene-clear.cpp scene-conditionals.cpp
  scene.cpp scene-default-options.cpp scene-desktop.cpp scene-effect-2d.cpp
  scene-function.cpp scene-grid.cpp
  scene-ideas/a.cc scene-ideas.cpp scene-ideas/d.cc scene-ideas/e.cc scene-ideas/i.cc
  scene-ideas/lamp.cc scene-ideas/logo.cc scene-ideas/m.cc scene-ideas/n.cc
  scene-ideas/o.cc scene-ideas/s.cc scene-ideas/splines.cc scene-ideas/table.cc
  scene-ideas/t.cc
  scene-jellyfish.cpp scene-loop.cpp scene-pulsar.cpp scene-refract.cpp
  scene-shading.cpp scene-shadow.cpp
  scene-terrain/base-renderer.cpp scene-terrain/blur-renderer.cpp
  scene-terrain/copy-renderer.cpp scene-terrain.cpp scene-terrain/luminance-renderer.cpp
  scene-terrain/normal-from-height-renderer.cpp scene-terrain/overlay-renderer.cpp
  scene-terrain/renderer-chain.cpp scene-terrain/simplex-noise-renderer.cpp
  scene-terrain/terrain-renderer.cpp scene-terrain/texture-renderer.cpp
  scene-texture.cpp shared-library.cpp text-renderer.cpp texture.cpp
  gl-state-egl.cpp)
c_src=(glad/src/gles2.c glad/src/egl.c)
for f in adler32 compress crc32 deflate gzclose gzlib gzread gzwrite infback inffast inflate \
  inftrees trees uncompr zutil; do c_src+=("zlib/$f.c"); done
for f in png pngerror pnggccrd pngget pngmem pngpread pngread pngrio pngrtran pngrutil pngset \
  pngtrans pngvcrd pngwio pngwrite pngwtran pngwutil; do c_src+=("libpng/$f.c"); done
for f in jcapimin jcapistd jccoefct jccolor jcdctmgr jchuff jcinit jcmainct jcmarker jcmaster \
  jcomapi jcparam jcphuff jcprepct jcsample jdapimin jdapistd jdatadst jdatasrc jdcoefct jdcolor \
  jddctmgr jdhuff jdinput jdmainct jdmarker jdmaster jdmerge jdphuff jdpostct jdsample jerror \
  jfdctflt jfdctfst jfdctint jidctflt jidctfst jidctint jidctred jmemmgr jmemnobs jquant1 jquant2 \
  jsimd_none jutils; do c_src+=("libjpeg-turbo/$f.c"); done
# YakoGL's include/ first: glad's EGL header then takes <EGL/eglplatform.h>
# from there (EGLNativeWindowType is struct gles_native_window *).
gm_inc=(-I"$ROOT/include" -I"$GM/glad/include" -I"$GM" -I"$GM/libmatrix" -I"$GM/scene-ideas"
  -I"$GM/scene-terrain" -I"$GM/libpng" -I"$GM/zlib" -I"$GM/libjpeg-turbo")
gm_def=(-D_GNU_SOURCE -DGLMARK2_USE_GLESv2 -DGLMARK2_USE_EGL -DUSE_EXCEPTIONS
  "-DGLMARK_VERSION=\"$VERSION\"" "-DGLMARK_DATA_PATH=\"$GM_ROOT/data\""
  '-DGLMARK2_EXECUTABLE="glmark2-es2"')
# one object per source, rebuilt when the source is newer
export GM GMO
export GM_INC="${gm_inc[*]}" GM_DEF_FILE="$GMO/defs"
printf '%s\n' "${gm_def[@]}" > "$GM_DEF_FILE"
echo "glmark2: compiling upstream (${#cxx_src[@]} C++, ${#c_src[@]} C sources)"
: > "$GMO/cc.log"
printf '%s\n' "${cxx_src[@]}" "${c_src[@]}" |
  xargs -P "${GM2_JOBS:-$(nproc)}" -I{} bash -c '
    f="{}"; o="$GMO/$(echo "${f%.*}" | tr / _).o"
    [ "$o" -nt "$GM/$f" ] && exit 0
    mapfile -t defs < "$GM_DEF_FILE"
    case "$f" in
      *.c) gcc -O1 -g -w -DZ_HAVE_UNISTD_H $GM_INC "${defs[@]}" -c "$GM/$f" -o "$o" ;;
      *) g++ -O1 -g -w -std=c++17 $GM_INC "${defs[@]}" -c "$GM/$f" -o "$o" ;;
    esac' >> "$GMO/cc.log" 2>&1 || { tail -30 "$GMO/cc.log"; die "compiling glmark2 failed"; }
# shared-library.o's dlopen/dlsym are shim.c's (the library is linked in)
objcopy --redefine-sym dlopen=gm2_dlopen --redefine-sym dlsym=gm2_dlsym \
  --redefine-sym dlclose=gm2_dlclose --redefine-sym dlerror=gm2_dlerror \
  "$GMO/shared-library.o" "$GMO/shared-library.gm2.o"
gm_objs=()
for f in "${cxx_src[@]}" "${c_src[@]}"; do
  o="$GMO/$(echo "${f%.*}" | tr / _).o"
  [ "$f" = shared-library.cpp ] && o="$GMO/shared-library.gm2.o"
  gm_objs+=("$o")
done
dk_def=()
[ "$DK_POOL" = 1 ] && dk_def=(-DGM2_DK_POOL)
g++ -O1 -g -Wall -std=c++17 "${gm_inc[@]}" "${gm_def[@]}" "${dk_def[@]}" -I"$HERE" -c "$HERE/host_main.cpp" -o "$GMO/host_main.o"
# shim.c's timing wrappers (GM2_PROFILE): one per entry point of YakoGL's
# GLES2 and EGL headers
python3 -I "$HERE/gen_timed.py" "$ROOT/include/GLES2/gl2.h" "$ROOT/include/GLES2/gl2ext.h" \
  "$ROOT/include/EGL/egl.h" "$ROOT/include/EGL/eglext.h" > "$GMO/gm2-timed.h"
gcc -O1 -g -Wall -std=gnu11 "${dk_def[@]}" -I"$ROOT/include" -I"$HERE" -I"$GMO" -c "$HERE/shim.c" -o "$GMO/shim.o"
# GM2_DK_POOL: the DK image's allocator, OSAL and board layer (dk-build.sh)
dk_objs=()
if [ "$DK_POOL" = 1 ]; then
  dk_carve=$("$HERE/dk-build.sh" "$GMO") || die "dk-build.sh failed"
  echo "GM2_DK_POOL=1: carve-out $dk_carve" | tee -a "$OUT/gc-settings.txt"
  dk_objs=("$GMO"/dk-{render,osal,pool,board}.o)
fi
# the Mali's: with the table that answers its OSAL contract (shim.c GM2_MALI)
for g in "${GPUS[@]}"; do
  if [ "$g" = mali ]; then
    gcc -O1 -g -Wall -std=gnu11 -DGM2_MALI -I"$ROOT/include" -I"$HERE" -I"$GMO" -c "$HERE/shim.c" -o "$GMO/shim-mali.o"
  fi
done

# ---------------------------------------------------------------------------
# Per GPU: the library (the top-level CMake host build: Linux OSAL, the
# in-process compiler, OpenGL ES 2.0 reported, release, as the board images
# take it), the program, and one process per benchmark-list entry (so each
# scene's once-per-process lines, e.g. the incomplete-texture warning, are
# its own).
# ---------------------------------------------------------------------------
# capi/yakogl_capi.cmake takes the rustc next to cargo: the first cargo on
# PATH that has one (a wrapper such as a build cache's shim may not)
CARGO_BIN=""
IFS=: read -r -a path_dirs <<< "$PATH"
for d in "${path_dirs[@]}"; do
  if [ -x "$d/cargo" ] && [ -x "$d/rustc" ]; then CARGO_BIN="$d/cargo"; break; fi
done
[ -n "$CARGO_BIN" ] || die "no cargo on PATH with a rustc next to it (capi/yakogl_capi.cmake needs one)"
# The C that CMake compiles into the library (the back ends' state generators,
# the OSAL): optimised, with debug lines (no build type is set here, which
# alone would leave it unoptimised). -Os is Zephyr's default level (gl_test
# and images that set nothing); the glmark2 and deqp images are built with -O2
# because of C++ exceptions, which CFLAGS=-O2 gives here. The caller's CFLAGS
# come after. The C the crates compile themselves (cargo's cc) follows the
# release profile.
LIB_CFLAGS="-Os -g${CFLAGS:+ $CFLAGS}"
# build_lib <gpu>: the GPU's library and program. The GPUs build at once,
# each in its own CMake and cargo target directory: the release profile's
# fat LTO with one codegen unit ends each build on one core for minutes, so
# one after the other they took the sum of those tails (issue #25946).
build_lib() {
  local g=$1 B="$OUT/lib-$1" src="$ROOT" shim="$GMO/shim.o" dk_lib=OFF
  echo "glmark2: libyakogl.a for $g ($CARGO_BIN)"
  # the DK's library: its profile, and the test knobs for its kick log, as an
  # image with CONFIG_GLMARK2_KICK_SERIES has them
  [ "$DK_POOL" = 1 ] && dk_lib=ON
  # the Mali: the top-level CMake takes powervr|vivante|v3d|v3d71 only, so its
  # archive comes from mali/CMakeLists.txt (the same crate and assembly,
  # MALI_CONFIG's features of tools/check.sh on the Linux OSAL)
  [ "$g" = mali ] && src="$HERE/mali" shim="$GMO/shim-mali.o"
  cmake -S "$src" -B "$B" -DCMAKE_C_FLAGS="$LIB_CFLAGS" -DYAKOGL_OSAL=linux -DYAKOGL_GPU="$g" -DYAKOGL_SHADERC=online \
    -DYAKOGL_REPORT_ES2=ON -DYAKOGL_TEST_KNOBS="$dk_lib" -DYAKOGL_VIVANTE_ST="$dk_lib" -DYAKOGL_CARGO_PROFILE=release -DYAKOGL_CARGO="$CARGO_BIN" \
    -DYAKOGL_MALI_SHADER_NIR="$([ "${GM2_MALI_SHADER_NIR:-1}" = 0 ] && echo OFF || echo ON)" > "$B.cmake.log" 2>&1 ||
    { tail -20 "$B.cmake.log"; die "cmake ($g) failed"; }
  cmake --build "$B" --target yakogl_archive -j "$(nproc)" >> "$B.cmake.log" 2>&1 ||
    { tail -30 "$B.cmake.log"; die "building libyakogl.a ($g) failed"; }
  g++ -o "$OUT/glmark2-host-$g" "$GMO/host_main.o" "$shim" "${dk_objs[@]}" "${gm_objs[@]}" "$B/libyakogl.a" \
    -lm -lpthread -ldl || die "linking glmark2-host-$g failed"
}
# Each build's lines are printed after it ends, in the order of GPUS; any
# failed build fails the run.
lib_pids=()
for g in "${GPUS[@]}"; do
  build_lib "$g" > "$OUT/lib-$g.out" 2>&1 &
  lib_pids+=($!)
done
lib_failed=()
for i in "${!GPUS[@]}"; do
  wait "${lib_pids[$i]}" || lib_failed+=("${GPUS[$i]}")
  cat "$OUT/lib-${GPUS[$i]}.out"
done
[ ${#lib_failed[@]} -eq 0 ] || die "the library or program of ${lib_failed[*]} failed (above)"

mapfile -t ENTRIES < <("$OUT/glmark2-host-${GPUS[0]}" --gm2-list)
if [ -n "${GM2_ENTRIES:-}" ]; then
  mapfile -t ENTRIES < <(printf '%s\n' "${ENTRIES[@]}" | grep -E -- "$GM2_ENTRIES" || true)
  [ ${#ENTRIES[@]} -gt 0 ] || die "no list entry matches GM2_ENTRIES='$GM2_ENTRIES'"
fi
echo "glmark2: ${#ENTRIES[@]} default benchmarks, $FRAMES frames each, ${GPUS[*]}"
printf '%s\n' "${ENTRIES[@]}" > "$OUT/entries.txt"
jobs=()
for g in "${GPUS[@]}"; do
  rm -rf "$OUT/logs/$g" "$OUT/capture/$g"
  mkdir -p "$OUT/logs/$g" "$OUT/capture/$g"
  for i in "${!ENTRIES[@]}"; do jobs+=("$g $i"); done
done
# GM2_PERF=1: perf record starts with its events off (-D -1) and shim.c
# turns them on at the end of the first swap and off at the end of the last
# counted one, through the control fifos; cpu-clock, a software event, so it
# samples where the hardware counters are not open to the user
run_entry() {
  local g="$1" i="$2" entry rc=0 perf=() settings=()
  local base="$OUT/logs/$g/$i"
  entry=$(sed -n "$((i + 1))p" "$OUT/entries.txt")
  if [ "${GM2_PERF:-0}" = 1 ]; then
    rm -f "$base.perf-ctl" "$base.perf-ack"
    mkfifo "$base.perf-ctl" "$base.perf-ack"
    perf=(perf record -q -o "$base.perf.data" -e cpu-clock -F "${GM2_PERF_FREQ:-2000}" --call-graph dwarf
      --control "fifo:$base.perf-ctl,$base.perf-ack" -D -1 --)
  fi
  # v3d71: the Pi 5's settings only (v3d71-settings.txt), none of the Pi 4's
  if [ "$g" = v3d71 ]; then
    mapfile -t settings < "$OUT/v3d71-settings.txt"
    settings=(env $(env | sed -n 's/^\(YAKOGL_V3D_[A-Z0-9_]*\)=.*/-u \1/p') "${settings[@]}")
  fi
  ( cd "$OUT/logs/$g"
    YAKOGL_ERROR_LOG=1000000 GM2_CAPTURE="$OUT/capture/$g" GM2_PROFILE="$PROFILE" GM2_FRAMES="$FRAMES" \
      GM2_PERF_CTL="${perf:+$base.perf-ctl}" GM2_PERF_ACK="${perf:+$base.perf-ack}" \
      "${settings[@]}" timeout "${GM2_TIMEOUT:-600}" "${perf[@]}" \
      "$OUT/glmark2-host-$g" $OFFSCREEN --size "$SIZE" -b ":nframes=$FRAMES" -b "$entry" \
      > "$base.log" 2>&1 ) || rc=$?
  echo "$rc" > "$base.rc"
  if [ ${#perf[@]} -gt 0 ]; then
    rm -f "$base.perf-ctl" "$base.perf-ack"
    # per function: its own samples, and its samples with its callees'
    perf report -i "$base.perf.data" --stdio --no-children --sort symbol -g none --percent-limit 0.2 \
      > "$base.perf-self.txt" 2> /dev/null || true
    perf report -i "$base.perf.data" --stdio --children --sort symbol -g none --percent-limit 1 \
      > "$base.perf-children.txt" 2> /dev/null || true
  fi
}
export -f run_entry
export OUT SIZE FRAMES PROFILE OFFSCREEN
printf '%s\n' "${jobs[@]}" | xargs -P "$JOBS" -L1 bash -c 'run_entry $0 $1'
echo "glmark2: runs done in $OUT/logs"
if [ "$DK_POOL" = 1 ]; then
  # the logs are the result: report.py would list every address as a finding
  echo "glmark2: exit statuses: $(cat "$OUT"/logs/vivante/*.rc | sort | uniq -c | tr -s ' \n' ' ')(count status)"
  exit 0
fi
# the entries whose GC7000 allocations the carve-out refused (linux.c's
# "out of the N-byte GC carve-out" lines, the first 16 per process)
if [ -d "$OUT/logs/vivante" ]; then
  refused=$(grep -c 'GC carve-out:' "$OUT"/logs/vivante/*.log | grep -v ':0$' | sed "s|^$OUT/logs/vivante/||" || true)
  echo "glmark2: GC7000 allocations refused by the carve-out (entry.log:lines): ${refused:-none}" | tr '\n' ' '
  echo
fi

# Three reports: the PowerVR and the GC7000 in FINDINGS.md (with the shader
# corpus), the V3D in FINDINGS-v3d.md (its run models the Pi 4's carve-out,
# which the other two do not model for their boards), the Mali in
# FINDINGS-mali-allscenes.md. The V3D 7.1's is printed only: it has no
# findings file (its results go to docs/notes/rpi5-deqp-glmark2.md).
pvr_gc=() v3d=() mali=() v3d71=()
for g in "${GPUS[@]}"; do
  case "$g" in
    v3d) v3d=(v3d) ;;
    v3d71) v3d71=(v3d71) ;;
    mali) mali=(mali) ;;
    *) pvr_gc+=("$g") ;;
  esac
done
profile=()
[ "$PROFILE" = 1 ] && profile=(--profile)
report() {
  python3 -I "$HERE/report.py" "$OUT" --commit "$COMMIT" --size "$SIZE" --frames "$FRAMES" "${profile[@]}" "$@"
}
if [ ${#pvr_gc[@]} -gt 0 ]; then
  if [ "${GM2_WRITE:-1}" = 1 ]; then
    report --shaders "$OUT/shaders" --findings "$HERE/FINDINGS.md" "${pvr_gc[@]}"
  else
    report --shaders "$OUT/shaders" "${pvr_gc[@]}"
  fi
fi
if [ ${#v3d[@]} -gt 0 ]; then
  if [ "${GM2_WRITE:-1}" = 1 ]; then
    report --findings "$HERE/FINDINGS-v3d.md" --settings "$OUT/v3d-settings.txt" v3d
  else
    report --settings "$OUT/v3d-settings.txt" v3d
  fi
fi
if [ ${#v3d71[@]} -gt 0 ]; then
  report --settings "$OUT/v3d71-settings.txt" v3d71
fi
if [ ${#mali[@]} -gt 0 ]; then
  if [ "${GM2_WRITE:-1}" = 1 ]; then
    report --findings "$HERE/FINDINGS-mali-allscenes.md" mali
  else
    report mali
  fi
fi
