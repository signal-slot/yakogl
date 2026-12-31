#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# HOST-ONLY measure of the dEQP-GLES2 cases the Mali online compiler refused
# on the NanoPC-T6: every case whose refusals.tsv text in the board slices the
# board's extractor recorded (a compile refusal or a link refusal) is run
# through deqp-gles2 on THIS HOST against the Mali back
# end's library, which compiles and links every shader dEQP writes with the
# compiler at the current tip. The .qpa keeps the shader sources and the info
# logs; per case the first refusal is read from them, its family is named from
# the refusal text and its shape from the refusing shader's source.
#
#   tools/mali/deqp-host-measure.sh [--out DIR] [--cts DIR] [--jobs N] [--chunk N]
#                                   [--slice DIR]... [--cases FILE] [--filter STR]
#                                   [--refusals FILE]
#                                   [--stage all|build|deqp|lib|run|extract]
#
# GPU identity of the shim (environment, opt-in)
# ----------------------------------------------
#   MALI_HOST_GPU=g610     (default, also when unset) gpu_id 0xa8670005,
#                          core_features 0x0: the NanoPC-T6's Mali-G610
#   MALI_HOST_GPU=g310v2   gpu_id 0xacb41000, core_features 0x1: the
#                          OK3572-C's Mali-G310v2 (docs/notes/mali-g310-vs-g610.md)
# Any other value stops the script (exit 2). The run stage prints the identity
# and writes it to the 'gpu=' line of OUT/commit. The tiler features and the
# command stream register counts stay the G610's under both names. The shim
# answers OSAL_QUERY_MALI_THREADS too (THREAD_MAX_THREADS and SHADER_PRESENT:
# 2048 and 0x50005 for the g610, 1024 and 0x1 for the g310v2), which a program
# that uses thread-local storage needs.
#
# Shader NIR compiler path (environment)
# --------------------------------------
# A gpu-mali library takes the shader NIR path by default (issue #11251,
# docs/notes/mali-shader-nir.md 7.4); unset or MALI_SHADER_NIR=1 builds that
# library into build/host-deqp-mali/lib.
#   MALI_SHADER_NIR=0      builds the old walks alone instead (the cargo
#                          feature mali-old-walks; the name the image
#                          scripts use) into build/host-deqp-mali/lib-oldwalks
#                          (the default library in lib stays as it is), and
#                          writes 'shader_nir=0' to OUT/commit after the gpu= line.
# Any other value stops with exit 2.
#
# What it measures, and what it cannot
# ------------------------------------
# The library is the C pair (libGLESv2.so.2, libEGL.so.1) of the yakogl-capi
# crate with the Linux OSAL, gpu-mali, shaderc-online, no-shader-table and
# report-es2: the features of MALI_CONFIG in tools/check.sh with the C OSAL in
# place of host-test (host-test links std and is a compile error in the C
# archive). The top-level CMakeLists.txt takes powervr|vivante|v3d only, so
# the library is built here from a generated CMake project the way
# tools/hostharness/glmark2/mali/CMakeLists.txt builds its archive, plus the
# shared pair the top-level build links. src/osal/linux.c keeps the command
# stream instead of executing it and answers the PowerVR's contract, so a
# small C shim (host_osal.c, the GM2_MALI table of
# tools/hostharness/glmark2/shim.c) lends the compiler its scratch and keep
# regions and answers the Mali back end's OSAL queries. Nothing runs a
# stream: every glReadPixels reads black, every render verdict is
# meaningless, and every number this script prints is HOST-ONLY. What IS real
# is each shader's compile and each program's link outcome and our info log.
#
# Stages (--stage, default all):
#   build    deqp-gles2 for the host against the yakogl target (step 1 of
#            tools/cts/host-deqp-run.sh) and the Mali pair, both under
#            <repo>/build/host-deqp-mali/ (reused when present); `deqp` and
#            `lib` are its two halves alone. deqp-gles2 takes the boards'
#            multiply-add contraction (-mfma -ffp-contract=fast on x86-64,
#            tools/cts/host-fma-flags.sh, issue #28603) so shaders.random.*
#            generate the boards' text; a CPU without FMA stops the build
#   run      the case list from the slices' refusals.tsv (the cases whose
#            text the board's own extractor records: "refused" or one of the
#            library's link refusals, which lack that word; tools/cts/mali-deqp-run.sh),
#            or every case of --cases FILE (for example tools/cts/gles2-mustpass.txt,
#            the whole tree; the slices still give board.tsv), in
#            fresh-process chunks as host-deqp-run.sh runs them (a chunk whose
#            process stops early goes on in a fresh process), logs in OUT
#   extract  measure.tsv, summary.md, shapes/ and the other outputs below
#
# Output (OUT, default $TMPDIR/deqp-host-measure-<commit>; TMPDIR else /tmp):
#   cases.txt        the case list, in mustpass order
#   board.tsv        case, the board's status and its refusal text (the slices;
#                    a slice with a cases.tsv and no refusals.tsv, as the
#                    OK3572-C's, gives every not-pass case with the console's
#                    detail text instead, and the script says so)
#   c_NNN, c_NNN.qpa, c_NNN.out, c_NNN.r<k>.qpa  the chunks and their logs;
#                    a back-end refusal has no info log: its line is the
#                    "yakogl-mali-refusal:" one in c_NNN.out, and extract
#                    counts it (mali-deqp-tally.py's --per-case rule)
#   c_NNN.crashed    only after a crash: "case<TAB>exit=N" per case a process
#                    died in; the chunk goes on with the cases after it
#   measure.tsv      per case: board status, board family, host status, the
#                    refusing stage (vs, fs, link or the back end's line 'be'),
#                    host family, shape, the host refusal text
#   summary.md       HOST-ONLY: per family a table of shapes with case counts
#                    (Fail/NotSupported by the BOARD's status), an example case
#                    and the count by stage; the families' totals; the cases
#                    not reproduced on the host, by reason
#                    A case a process died in (the library SIGSEGV of
#                    docs/notes/mali-deqp-defects.md, a timeout) has its own
#                    row: host_status 'crash', host_refusal 'exit=N', no
#                    family; summary.md lists them under "### Crash" and
#                    not-reproduced.tsv as 'crash (exit=N)'. The rest of the
#                    chunk is measured (tools/mali/test_deqp_host_measure.py).
#   console-only.tsv  compile and link refusals that only the console has: the
#                    GL library's "yakogl-refusal:" lines in c_NNN.out
#                    (src/gl/refusal.rs; the 'form=1' line is none) that no
#                    refusing info log of the case holds, such as a refused
#                    support probe dEQP does not log. Per case and distinct
#                    line: "<case, or - before the first case><TAB><yes when the
#                    case has a first refusal, else no><TAB><vs|fs|link|-><TAB>
#                    <errno><TAB><text, cut where the console line ends>".
#                    summary.md lists them under "### Console-only refusals";
#                    they are in no family table, measure.tsv or count above it.
#   not-reproduced.tsv  cases whose host first refusal is not the board's
#   shapes/<family>_<shape>.vert|.frag  one representative pair per shape,
#                    verbatim from the .qpa (plus .case naming the case)
#   programs.tsv     every program of every case that logs both sources
#                    (whatever its outcome): "<program>\t<case>", one row per
#                    program and case, in case order; programs/<program>.vert
#                    and .frag hold the two sources (each ending in a newline),
#                    <program> the first 16 hex digits of the SHA-256 of
#                    "<vs>\0<fs>" of those texts (one file pair
#                    per distinct text). The input of tools/mali/corpus_diff.py.
#   --refusals FILE  (extract stage) one line per measured case, sorted by case
#                    name: "<case>\t<host refusal text, or PASS (dEQP passed it
#                    with no refusal), CRASH exit=N, NOTRUN or OK (no refusal
#                    on the host)>\t<file:line of the source site when the text
#                    names one, else empty>". FILE is written outside OUT.
#   commit           the tip, the CTS commit and the command line
#
# The CTS tree
# ------------
# The tree is DEQP_WORK, else --cts DIR, else <deps>/VK-GL-CTS-host (<deps> is
# $CONNECTED_DEPS_DIR, as tools/cts/deps-env.sh --layout prints it). Before the
# `build`/`deqp`/`all` stages the script makes it complete by itself, so a
# machine without it needs no hand work: a shallow (depth 1), blobless, sparse
# (no doc/, android/) fetch of VK-GL-CTS 93bca01 from GitHub, or from
# $DEPS/VK-GL-CTS when that has the commit; `python3 external/fetch_sources.py`;
# `git apply tools/cts/cts-yakogl-target.patch` (the one patch the host build
# needs; uncommitted, as cts-build.sh does). Each step is skipped when its
# result is there, so a half-made tree is finished, not redone. The last step
# writes the stamp <tree>/.yakogl-host-prepared (the commit and the patch's
# sha256); a tree with a matching stamp, or one that already has the yakogl
# target and the external sources (zlib, spirv-tools, glslang) (a hand-made DEQP_WORK), is reused untouched
# with no network access. A fresh tree needs git, python3 and network.
#
# Environment:
#   DEQP_WORK  VK-GL-CTS checkout with external sources and the yakogl target
#              (tools/cts/deps.toml); else <deps>/VK-GL-CTS-host, prepared as
#              above when missing or incomplete. --cts overrides.
#   JOBS       chunks in parallel (default nproc - 1); CHUNK cases per
#              process (default 100)
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
me=deqp-host-measure
CTS_COMMIT=93bca01861b0e3ef3c387027a9791e6d065f900c

usage() {
	sed -n '14,17p' "$0" | sed 's/^# \{0,1\}//' >&2
	exit 2
}

out= cts=${DEQP_WORK:-} stage=all filter= caselist= refusals=
jobs=${JOBS:-$(( $(nproc) > 1 ? $(nproc) - 1 : 1 ))}
chunk=${CHUNK:-100}
slices=()
while [ $# -gt 0 ]; do
	case $1 in
	--out) out=${2:?--out needs a directory}; shift 2 ;;
	--cts) cts=${2:?--cts needs a directory}; shift 2 ;;
	--jobs) jobs=${2:?--jobs needs a number}; shift 2 ;;
	--chunk) chunk=${2:?--chunk needs a number}; shift 2 ;;
	--slice) slices+=("${2:?--slice needs a directory}"); shift 2 ;;
	--filter) filter=${2:?--filter needs a string}; shift 2 ;;
	--cases) caselist=$(realpath "${2:?--cases needs a file}"); shift 2 ;;
	--refusals) refusals=$(realpath -m "${2:?--refusals needs a file}"); shift 2 ;;
	--stage) stage=${2:?--stage needs all|build|run|extract}; shift 2 ;;
	-h | --help) # the header comment to its end, the shebang and SPDX lines left out
		awk 'NR == 1 || /^# SPDX-/ {next} !/^#/ {exit} !seen && /^#$/ {next}
		     {seen = 1; sub(/^# ?/, ""); print}' "$0"
		exit 0 ;;
	*) echo "$me: unknown argument '$1'" >&2; usage ;;
	esac
done
# the identity the shim reports (MALI_HOST_GPU); the numbers are the single
# source: exported for the shim (host_osal.c) and recorded in OUT/commit
case ${MALI_HOST_GPU:-g610} in
g610) gpu_name=g610 MALI_HOST_GPU_ID=0xa8670005 MALI_HOST_GPU_CORE_FEATURES=0x0
	MALI_HOST_GPU_MAX_THREADS=2048 MALI_HOST_GPU_SHADER_PRESENT=0x50005 ;;
# the thread counts are the boards' reads (docs/notes/mali-g310-vs-g610.md:
# the T6's THREAD_MAX_THREADS/SHADER_PRESENT; the OK3572-C's 0x400 and 0x1)
g310v2) gpu_name=g310v2 MALI_HOST_GPU_ID=0xacb41000 MALI_HOST_GPU_CORE_FEATURES=0x1
	MALI_HOST_GPU_MAX_THREADS=1024 MALI_HOST_GPU_SHADER_PRESENT=0x1 ;;
*) echo "$me: MALI_HOST_GPU must be g610 or g310v2, not '$MALI_HOST_GPU'" >&2; exit 2 ;;
esac
export MALI_HOST_GPU_ID MALI_HOST_GPU_CORE_FEATURES MALI_HOST_GPU_MAX_THREADS MALI_HOST_GPU_SHADER_PRESENT

# the library's cargo features (the shader NIR path); MALI_SHADER_NIR=0 adds
# mali-old-walks, the old walks alone
LIB_FEATURES="osal-linux gpu-mali shaderc-online no-shader-table report-es2"
old_walks=
case ${MALI_SHADER_NIR:-1} in
1) ;;
0)
	old_walks=1
	LIB_FEATURES="$LIB_FEATURES mali-old-walks"
	;;
*) echo "$me: MALI_SHADER_NIR must be 1 (the default, the shader NIR path) or 0 (the old walks alone), not '$MALI_SHADER_NIR'" >&2; exit 2 ;;
esac

case $stage in all | build | deqp | lib | run | extract) ;;
*) echo "$me: --stage must be all|build|deqp|lib|run|extract" >&2; exit 2 ;; esac

if [ -z "$cts" ]; then
	deps=$("$REPO/tools/cts/deps-env.sh" --layout 2>/dev/null || true)
	cts=${deps:-$HOME/.local/share/connected/deps/yakogl}/VK-GL-CTS-host
fi
[ "${#slices[@]}" -gt 0 ] || slices=("$REPO"/tools/cts/log/2026-11-15-t6-gles2-S{1,2,3,4}-37305608)
COMMIT=$(git -C "$REPO" describe --always --dirty 2>/dev/null || echo unknown)
BASE=$REPO/build/host-deqp-mali
DEQP_DIR=$BASE/deqp
LIB=$BASE/lib
[ -z "$old_walks" ] || LIB=$BASE/lib-oldwalks
out=${out:-${TMPDIR:-/tmp}/$me-$COMMIT}
MUSTPASS=$REPO/tools/cts/gles2-mustpass.txt
# 256x256 as tools/cts/mali-deqp-run.sh runs the board (DEQP_SURFACE): at
# 64x64 shaders.invariance ends NotSupported ("Render target size must be at
# least 256x256") before it compiles anything.
SURFACE=${DEQP_SURFACE:-256}

echo "$me: tip $COMMIT, CTS $cts, out $out (HOST-ONLY: compile and link outcomes only)"

# ---- 0. the CTS tree: prepared when missing or incomplete -------------------
prepare_cts() {
	local patch=$REPO/tools/cts/cts-yakogl-target.patch want
	want="$CTS_COMMIT $(sha256sum "$patch" | cut -d' ' -f1)"
	if [ -f "$cts/.yakogl-host-prepared" ] && [ "$(cat "$cts/.yakogl-host-prepared")" = "$want" ]; then
		return 0
	fi
	if [ -f "$cts/targets/yakogl/yakogl.cmake" ] && [ -d "$cts/external/zlib/src" ] &&
	   [ -d "$cts/external/spirv-tools/src/source" ] && [ -d "$cts/external/glslang/src" ]; then
		return 0	# a complete tree made by hand: untouched
	fi
	echo "$me: preparing $cts (VK-GL-CTS ${CTS_COMMIT:0:7})"
	mkdir -p "$cts"
	if [ ! -e "$cts/.git" ]; then
		local deps src=
		deps=$("$REPO/tools/cts/deps-env.sh" --layout 2>/dev/null || true)
		[ -z "$deps" ] || src=$deps/VK-GL-CTS
		git init -q "$cts"
		if [ -n "$src" ] && git -C "$src" cat-file -e "$CTS_COMMIT^{commit}" 2>/dev/null; then
			git -C "$cts" remote add origin "$src"
		else
			git -C "$cts" remote add origin https://github.com/KhronosGroup/VK-GL-CTS
		fi
	fi
	if ! git -C "$cts" cat-file -e "$CTS_COMMIT^{commit}" 2>/dev/null; then
		git -C "$cts" fetch -q --depth 1 --filter=blob:none origin "$CTS_COMMIT"
	fi
	git -C "$cts" sparse-checkout set --no-cone '/*' '!/doc' '!/android'
	git -C "$cts" checkout -q --detach "$CTS_COMMIT"
	# fetch_sources.py skips what is there, so a cut one is finished
	(cd "$cts" && python3 external/fetch_sources.py)
	if [ ! -f "$cts/targets/yakogl/yakogl.cmake" ]; then
		git -C "$cts" apply "$patch"
	fi
	echo "$want" > "$cts/.yakogl-host-prepared"
}

# ---- 1. deqp-gles2 for the host --------------------------------------------
build_deqp() {
	prepare_cts
	[ -f "$cts/targets/yakogl/yakogl.cmake" ] || {
		echo "$me: $cts has no yakogl target (tools/cts/cts-build.sh applies cts-yakogl-target.patch)" >&2; exit 1; }
	[ -d "$cts/external/zlib/src" ] || {
		echo "$me: $cts has no external sources (python3 external/fetch_sources.py in it)" >&2; exit 1; }
	# The boards' multiply-add contraction (tools/cts/host-fma-flags.sh, issue
	# #28603): the random shader generator then makes the boards' text. A build
	# made with other flags (its stamp differs) is configured and built again.
	. "$REPO/tools/cts/host-fma-flags.sh"
	host_fma_flags "$me"
	local fma_args=() stamp="fp-contract: ${HOST_FMA_FLAGS:-aarch64 default}"
	[ -z "$HOST_FMA_FLAGS" ] || fma_args=("-DCMAKE_C_FLAGS=$HOST_FMA_FLAGS" "-DCMAKE_CXX_FLAGS=$HOST_FMA_FLAGS")
	if [ ! -x "$DEQP_DIR/modules/gles2/deqp-gles2" ] ||
	   [ "$(cat "$DEQP_DIR/yakogl-fma-flags" 2>/dev/null)" != "$stamp" ]; then
		mkdir -p "$BASE"
		rm -f "$DEQP_DIR/yakogl-fma-flags"
		cmake -S "$cts" -B "$DEQP_DIR" -G Ninja -DCMAKE_BUILD_TYPE=Release ${fma_args[@]+"${fma_args[@]}"} \
			-DDEQP_TARGET=yakogl -DSELECTED_BUILD_TARGETS=deqp-gles2 > "$DEQP_DIR-build.log" 2>&1 ||
			{ tail -20 "$DEQP_DIR-build.log"; exit 1; }
		cmake --build "$DEQP_DIR" -- -j"$(nproc)" >> "$DEQP_DIR-build.log" 2>&1 ||
			{ tail -20 "$DEQP_DIR-build.log"; exit 1; }
		echo "$stamp" > "$DEQP_DIR/yakogl-fma-flags"
	fi
	echo "$me: deqp-gles2 at $DEQP_DIR/modules/gles2/deqp-gles2"
}

# ---- 2. the Mali pair on the Linux OSAL ------------------------------------
# A generated CMake project: the archive as tools/hostharness/glmark2/mali/
# CMakeLists.txt builds it, and the shared pair as the top-level
# CMakeLists.txt links it (--whole-archive, tools/yakogl.ver, -lm).
write_lib_project() {
	local src=$1
	mkdir -p "$src"
	cat > "$src/CMakeLists.txt" <<EOF
# Generated by tools/mali/deqp-host-measure.sh: the Mali pair on the Linux OSAL.
cmake_minimum_required(VERSION 3.20)
project(YakoGLDeqpHostMeasureMali C)
set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)
set(YAKOGL_DIR "$REPO")
include("\${YAKOGL_DIR}/capi/yakogl_capi.cmake")

add_library(yakogl_c OBJECT
    "\${YAKOGL_DIR}/src/osal/linux.c"
    "\${YAKOGL_DIR}/src/abi_layout_check.c"
    "\${YAKOGL_DIR}/capi/eh_personality.c"
    "\${CMAKE_CURRENT_SOURCE_DIR}/host_osal.c")
target_include_directories(yakogl_c PRIVATE
    "\${YAKOGL_DIR}/include"
    "\${YAKOGL_DIR}/src"
    "\${YAKOGL_DIR}/src/osal"
    "\${YAKOGL_DIR}/src/vivante"
    "\${YAKOGL_DIR}/driver/src")
target_compile_definitions(yakogl_c PRIVATE YAKOGL_OSAL_LINUX YAKOGL_GPU_MALI
    "GL_MAX_CONTEXTS=\${YAKOGL_MAX_CONTEXTS}" "GL_MAX_PROGRAMS=\${YAKOGL_MAX_PROGRAMS}"
    "GL_MAX_SHADERS=\${YAKOGL_MAX_SHADERS}")
set_target_properties(yakogl_c PROPERTIES POSITION_INDEPENDENT_CODE ON)

set(YAKOGL_ARCHIVE "\${CMAKE_CURRENT_BINARY_DIR}/libyakogl.a")
yakogl_add_rust_archive(
  CRATE yakogl-capi
  MANIFEST "\${YAKOGL_DIR}/capi/Cargo.toml"
  LIB_NAME yakogl_capi
  FEATURES $LIB_FEATURES
  OUTPUT "\${YAKOGL_ARCHIVE}"
  TARGET_NAME yakogl_archive
  C_OBJECT_LIBRARY yakogl_c)

set(YAKOGL_VERSION_SCRIPT "\${YAKOGL_DIR}/tools/yakogl.ver")
file(WRITE "\${CMAKE_CURRENT_BINARY_DIR}/yakogl_shared_tu.c"
"/* Generated: the anchor translation unit of libGLESv2.so.2. */\n"
"__attribute__((visibility(\"hidden\")))\n"
"const char yakogl_shared_build[] = \"yakogl\";\n")
add_library(GLESv2_shared SHARED "\${CMAKE_CURRENT_BINARY_DIR}/yakogl_shared_tu.c")
set_target_properties(GLESv2_shared PROPERTIES
    OUTPUT_NAME GLESv2 VERSION 2.0.0 SOVERSION 2
    LINK_DEPENDS "\${YAKOGL_VERSION_SCRIPT};\${YAKOGL_ARCHIVE}")
add_dependencies(GLESv2_shared yakogl_archive)
target_link_options(GLESv2_shared PRIVATE
    "-Wl,--whole-archive" "\${YAKOGL_ARCHIVE}" "-Wl,--no-whole-archive"
    "-Wl,--version-script=\${YAKOGL_VERSION_SCRIPT}")
target_link_libraries(GLESv2_shared PRIVATE m)

file(WRITE "\${CMAKE_CURRENT_BINARY_DIR}/egl_forward.c"
"/* Generated: libEGL.so.1 forwards to libGLESv2.so.2 (one state). */\n"
"extern unsigned int eglGetError(void);\n"
"__attribute__((visibility(\"hidden\")))\n"
"unsigned int (*const yakogl_egl_anchor)(void) = eglGetError;\n")
add_library(EGL_shared SHARED "\${CMAKE_CURRENT_BINARY_DIR}/egl_forward.c")
set_target_properties(EGL_shared PROPERTIES OUTPUT_NAME EGL VERSION 1.0.0 SOVERSION 1)
target_link_options(EGL_shared PRIVATE "-Wl,--no-as-needed")
target_link_libraries(EGL_shared PRIVATE GLESv2_shared)
EOF
	# The OSAL shim: the GM2_MALI table of tools/hostharness/glmark2/shim.c
	# without its crash trace and counters. linux.c answers the PowerVR's
	# contract on a build that is neither the GC7000's nor the V3D's and
	# refuses heap label 0, the one the Mali back end allocates from; this
	# table goes in front of it before the library's first call and gives the
	# back end what src/core/osal/mali.rs asks (the T6's counts as
	# src/mali/backend_tests.rs's mock answers them, a tiler heap in linux.c's
	# general heap, a submit that completes at once). The build has no
	# built-in compiler regions (no-shader-table without host-test): the shim
	# lends them at the library's sizes (src/shaderc/online/store.rs).
	cat > "$src/host_osal.c" <<'EOF'
/* Generated by tools/mali/deqp-host-measure.sh: the Mali back end's OSAL
 * contract on the Linux OSAL, after tools/hostharness/glmark2/shim.c
 * (GM2_MALI). Nothing runs the stream: HOST-ONLY. */
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <gles_osal.h>

extern int shc_online_lend_scratch(unsigned char *buf, size_t len);
extern int shc_online_lend_keep(unsigned char *buf, size_t len);
extern void osal_set_ops(const struct osal_ops *ops);
#define HM_SCRATCH_BYTES (4u << 20)
#define HM_KEEP_BYTES (512u << 10)
#define OSAL_QUERY_MALI_GPU 15u
#define OSAL_QUERY_MALI_TILER_HEAP 16u
#define OSAL_QUERY_MALI_THREADS 23u
/* src/osal/osal_internal.h's layout (20 bytes since core_features) */
struct osal_mali_gpu {
	uint32_t gpu_id, tiler_features, cs_reg_count, unpreserved_cs_reg_count, core_features;
};
struct osal_mali_threads {
	uint32_t max_threads, reserved;
	uint64_t shader_present;
};
struct osal_mali_heap {
	uint64_t ctx_gpu, first_chunk_gpu;
	uint32_t chunk_size, reserved;
};
struct osal_mali_kick {
	uint64_t stream_gpu;
	uint32_t stream_bytes, reserved;
};
#define HM_HEAP_LABEL 0x8000000000ULL /* linux.c's HEAP_GENERAL */
#define HM_CHUNK_BYTES (2u << 20)

static const struct osal_ops *hm_real;
static struct osal_ops hm_ops;
static int64_t hm_fence;
static struct osal_gpu_mem hm_heap_ctx, hm_heap_chunk;

static int hm_alloc(uint64_t heap_base, size_t size, uint32_t flags, struct osal_gpu_mem *out)
{
	return hm_real->gpu_alloc(heap_base ? heap_base : HM_HEAP_LABEL, size, flags, out);
}

static int64_t hm_submit(const void *desc, size_t len)
{
	const struct osal_mali_kick *k = desc;

	if (!desc || len != sizeof(*k) || k->stream_bytes == 0 || k->stream_bytes % 8 ||
	    k->stream_gpu % 64)
		return -22;
	return ++hm_fence;
}

static int hm_wait(int64_t fence, int64_t timeout_us)
{
	(void)timeout_us;
	return (fence <= 0 || fence > hm_fence) ? -22 : 0;
}

static int64_t hm_completed(void)
{
	return hm_fence;
}

static int hm_query(uint32_t what, void *out, size_t out_sz)
{
	if (what == OSAL_QUERY_MALI_GPU) {
		/* the identity: MALI_HOST_GPU_ID and MALI_HOST_GPU_CORE_FEATURES, which
		 * the script exports from MALI_HOST_GPU; unset gives the G610 */
		const char *id = getenv("MALI_HOST_GPU_ID");
		const char *cf = getenv("MALI_HOST_GPU_CORE_FEATURES");
		struct osal_mali_gpu gpu = {
			.gpu_id = id ? (uint32_t)strtoul(id, NULL, 0) : 0xa8670005u, .tiler_features = 0x809,
			.cs_reg_count = 96, .unpreserved_cs_reg_count = 4,
			.core_features = cf ? (uint32_t)strtoul(cf, NULL, 0) : 0,
		};

		if (!out || out_sz != sizeof(gpu))
			return -22;
		memcpy(out, &gpu, sizeof(gpu));
		return 0;
	}
	if (what == OSAL_QUERY_MALI_THREADS) {
		/* THREAD_MAX_THREADS and SHADER_PRESENT of MALI_HOST_GPU (exported by
		 * the script); unset gives the G610's */
		const char *mt = getenv("MALI_HOST_GPU_MAX_THREADS");
		const char *sp = getenv("MALI_HOST_GPU_SHADER_PRESENT");
		struct osal_mali_threads t = {
			.max_threads = mt ? (uint32_t)strtoul(mt, NULL, 0) : 2048u,
			.shader_present = sp ? strtoull(sp, NULL, 0) : 0x50005ull,
		};

		if (!out || out_sz != sizeof(t))
			return -22;
		memcpy(out, &t, sizeof(t));
		return 0;
	}
	if (what == OSAL_QUERY_MALI_TILER_HEAP) {
		struct osal_mali_heap *h = out;

		if (!out || out_sz != sizeof(*h))
			return -22;
		if (!hm_heap_ctx.cpu &&
		    (hm_alloc(0, 4096, OSAL_MEM_DATA, &hm_heap_ctx) != 0 ||
		     hm_alloc(0, HM_CHUNK_BYTES, OSAL_MEM_DATA, &hm_heap_chunk) != 0))
			return -12;
		memset(h, 0, sizeof(*h));
		h->ctx_gpu = hm_heap_ctx.gpu;
		h->first_chunk_gpu = hm_heap_chunk.gpu;
		h->chunk_size = HM_CHUNK_BYTES;
		return 0;
	}
	return hm_real->query(what, out, out_sz);
}

__attribute__((constructor(200))) static void hm_init(void)
{
	static uint64_t scratch[HM_SCRATCH_BYTES / 8], keep[HM_KEEP_BYTES / 8];
	int rs = shc_online_lend_scratch((unsigned char *)scratch, sizeof(scratch));
	int rk = shc_online_lend_keep((unsigned char *)keep, sizeof(keep));

	if (rs || rk)
		fprintf(stderr, "deqp-host-measure: the compiler refused its regions (scratch %d, keep %d)\n", rs, rk);
	if (!g_osal)
		return;
	hm_real = g_osal;
	hm_ops = *hm_real;
	hm_ops.gpu_alloc = hm_alloc;
	hm_ops.submit = hm_submit;
	hm_ops.wait = hm_wait;
	hm_ops.completed = hm_completed;
	hm_ops.query = hm_query;
	osal_set_ops(&hm_ops);
}
EOF
}

build_lib() {
	local src=$BASE/lib-src
	[ -z "$old_walks" ] || src=$BASE/lib-oldwalks-src
	mkdir -p "$BASE"
	write_lib_project "$src"
	cmake -S "$src" -B "$LIB" > "$LIB-build.log" 2>&1 || { tail -20 "$LIB-build.log"; exit 1; }
	cmake --build "$LIB" -j"$(nproc)" >> "$LIB-build.log" 2>&1 || { tail -20 "$LIB-build.log"; exit 1; }
	[ -e "$LIB/libGLESv2.so.2" ] && [ -e "$LIB/libEGL.so.1" ] ||
		{ echo "$me: no libGLESv2.so.2 and libEGL.so.1 in $LIB" >&2; exit 1; }
	echo "$me: the Mali pair at $LIB ($LIB_FEATURES)"
}

# ---- 3. the case list and the run ------------------------------------------
# run_chunk as tools/cts/host-deqp-run.sh: a chunk whose process stops early
# (a crash, the timeout) goes on in a fresh process over the cases no process
# of it has begun (c_NNN.r<k>.qpa); a process that begins none of them is
# stopped by the first one before it begins, which goes to c_NNN.skipped.
# The case a process died in (begun, no #endTestCaseResult; or the one that
# went to .skipped) is also written to c_NNN.crashed as "case<TAB>exit=N":
# the extract stage turns it into a 'crash' row. DEQP_RUNNER (a test hook) is
# a command run as `$DEQP_RUNNER <caselist> <qpa>` in place of deqp-gles2.
run_chunk() {
	local c=$1 list=$1 log=$1.qpa k=0 left rest rc open
	left=$(wc -l < "$c")
	: > "$c.out"
	: > "$c.crashed"
	while :; do
		rc=0
		if [ -n "${DEQP_RUNNER:-}" ]; then
			"$DEQP_RUNNER" "$list" "$log" >> "$c.out" 2>&1 || rc=$?
		else
			(cd "$DEQP_DIR/modules/gles2" &&
			 LD_LIBRARY_PATH="$LIB" timeout 600 ./deqp-gles2 --deqp-caselist-file="$list" 				--deqp-log-filename="$log" --deqp-log-shader-sources=enable --deqp-log-images=disable 				--deqp-surface-type=pbuffer --deqp-surface-width="$SURFACE" --deqp-surface-height="$SURFACE" >> "$c.out" 2>&1) || rc=$?
		fi
		echo "exit=$rc" >> "$c.out"
		# the last case this process began, if it has no end
		open=$(awk '/^#beginTestCaseResult /{b=$2; open=1} /^#endTestCaseResult/{open=0} END{if (open) print b}' "$log" 2>/dev/null || true)
		if [ "$rc" -ne 0 ] && [ -n "$open" ]; then
			printf '%s\texit=%s\n' "$open" "$rc" >> "$c.crashed"
		fi
		grep -vxF -f <(cat "$c".qpa "$c".r*.qpa 2>/dev/null | sed -n 's/^#beginTestCaseResult //p'
		               cat "$c.skipped" 2>/dev/null) "$c" > "$c.rest" || true
		rest=$(wc -l < "$c.rest")
		if [ "$rest" -gt 0 ] && [ "$rest" -eq "$left" ]; then
			head -1 "$c.rest" >> "$c.skipped"
			printf '%s\texit=%s\n' "$(head -1 "$c.rest")" "$rc" >> "$c.crashed"
			sed -i 1d "$c.rest"
			rest=$((rest - 1))
		fi
		[ "$rest" -gt 0 ] || break
		left=$rest k=$((k + 1)) list=$c.rest log=$c.r$k.qpa
	done
	rm -f "$c.rest"
	[ -s "$c.crashed" ] || rm -f "$c.crashed"
}
export -f run_chunk
export DEQP_DIR LIB SURFACE DEQP_RUNNER

run_cases() {
	local s n
	rm -rf "$out"
	mkdir -p "$out"
	local legacy=() casesonly=()
	for s in "${slices[@]}"; do
		if [ -f "$s/refusals.tsv" ] && [ -f "$s/results.tsv" ]; then
			legacy+=("$s")
		elif [ -f "$s/cases.tsv" ]; then
			# an OK3572-C slice (tools/cts/slices.py): no refusals.tsv; its
			# not-pass cases are the lines of cases.tsv whose status is not Pass
			casesonly+=("$s")
			echo "$me: $s has no refusals.tsv; reading its not-pass cases from cases.tsv ($(awk -F'\t' '!/^#/ && $1 != "case" && $2 != "Pass"' "$s/cases.tsv" | wc -l) not-pass line(s))" >&2
		else
			echo "$me: $s is not a slice (no refusals.tsv and results.tsv, no cases.tsv)" >&2; exit 1
		fi
	done
	# board.tsv: case, status, refusal text, for every case the board's own
	# extractor refused: an info log with 'refused' or one of the library's
	# link refusals, which lack that word (the rule of mali-deqp-run.sh's
	# qpa_refusal; its LINK_REFUSAL forms, inlined here and as a pattern in
	# the extract below).
	: > "$out/board.tsv"
	if [ "${#legacy[@]}" -gt 0 ]; then
	awk -F'\t' -v OFS='\t' '
		FNR == 1 {next}
		FILENAME ~ /results\.tsv$/ {st[$1] = $2; next}
		index($2, "refused") || index($2, "is not lowered yet") ||
		index($2, "(a back-end defect)") || index($2, "Valhall back end defect") ||
		index($2, "Valhall: the scratch arena ran out") ||
		index($2, "Valhall: a shader with more than 65535 uniform rows") ||
		index($2, "not compiled by the in-process compiler") {ref[$1] = $2}
		END {for (c in ref) print c, (c in st ? st[c] : "?"), ref[c]}' \
		$(for s in "${legacy[@]}"; do echo "$s/results.tsv" "$s/refusals.tsv"; done) | sort > "$out/board.tsv"
	fi

	# cases.tsv slices: case, status, the console's detail text, for every case
	# whose status is not Pass (comment lines and the header are skipped)
	for s in "${casesonly[@]}"; do
		awk -F'\t' -v OFS='\t' '/^#/ || $1 == "case" {next} $2 != "Pass" {print $1, $2, $4}' "$s/cases.tsv" >> "$out/board.tsv"
	done
	if [ "${#casesonly[@]}" -gt 0 ]; then sort -o "$out/board.tsv" "$out/board.tsv"; fi
	# in mustpass order; --cases: that list as it is
	if [ -n "$caselist" ]; then
		[ -f "$caselist" ] || { echo "$me: no case list $caselist" >&2; exit 1; }
		grep -v '^[[:space:]]*\(#\|$\)' "$caselist" > "$out/cases.txt" || true
	else
		awk -F'\t' 'FNR == NR {want[$1] = 1; next} ($0 in want)' "$out/board.tsv" "$MUSTPASS" > "$out/cases.txt"
	fi
	if [ -n "$filter" ]; then
		grep -F -- "$filter" "$out/cases.txt" > "$out/cases.filtered" || true
		mv "$out/cases.filtered" "$out/cases.txt"
	fi
	n=$(wc -l < "$out/cases.txt")
	[ "$n" -gt 0 ] || { echo "$me: no case to run" >&2; exit 1; }
	echo "$me: $n case(s)${caselist:+ of $caselist} (${#slices[@]} slice(s), $(wc -l < "$out/board.tsv") refused cases in board.tsv)"
	(cd "$out" && split -l "$chunk" -d -a 3 cases.txt c_)
	{
		echo "tip=$COMMIT"
		echo "cts=$(git -C "$cts" rev-parse HEAD 2>/dev/null || echo "$CTS_COMMIT")"
		echo "command=$0 --out $out --cts $cts --jobs $jobs --chunk $chunk${caselist:+ --cases $caselist}${filter:+ --filter $filter}"
		echo "slices=${slices[*]}"
		echo "library=$LIB ($LIB_FEATURES)"
		echo "gpu=$gpu_name gpu_id=$MALI_HOST_GPU_ID core_features=$MALI_HOST_GPU_CORE_FEATURES"
		[ -z "$old_walks" ] || echo "shader_nir=0"
	} > "$out/commit"
	echo "$me: shim GPU identity $gpu_name (gpu_id $MALI_HOST_GPU_ID, core_features $MALI_HOST_GPU_CORE_FEATURES)"
	ls "$out"/c_??? | xargs -P "$jobs" -I{} bash -c 'run_chunk "$(realpath {})"' 2>/dev/null || true
	echo "$me: $(cat "$out"/c_*.qpa 2>/dev/null | grep -c '^#beginTestCaseResult' || true) of $n cases began; process exits:"
	grep -h '^exit=' "$out"/c_*.out | sort | uniq -c
}

# ---- 4. extract ---------------------------------------------------------------
extract() {
	[ -f "$out/board.tsv" ] || { echo "$me: $out is not a run directory (no board.tsv)" >&2; exit 1; }
	python3 -I - "$out" "$REPO" "$refusals" <<'PYEOF'
import html, os, re, sys
from collections import Counter, OrderedDict

out, repo, refusals_file = sys.argv[1], sys.argv[2], sys.argv[3]
REFUSED = 'online shaderc: the code generator refused'
# The board tools' refusal rules (tools/cts/mali-deqp-run.sh qpa_refusal and
# mali-deqp-tally.py --per-case; keep the three equal). A link refusal of the
# library carries no word 'refused' (#11309): LINK_REFUSAL names its forms
# after 'online shaderc: '. A back-end refusal reaches no info log at all:
# CASE_LINE and MALI_REFUSAL read its line from the chunk's c_NNN.out.
LINK_REFUSAL = re.compile(
    r"\bonline shaderc: [^\n]*?(?:\bis not lowered yet\b|\(a back-end defect\)"
    r"|\bValhall back end defect\b|\bValhall: the scratch arena ran out\b"
    r"|\bValhall: a shader with more than 65535 uniform rows\b"
    r"|\bnot compiled by the in-process compiler\b)")
LOG_REFUSAL = re.compile(r"\brefused\b")
CASE_LINE = re.compile(r"Test case '([^']+)'")
MALI_REFUSAL = re.compile(r"yakogl-mali-refusal:\s+(-?\d+)\s*(.*\S)?")
# the GL library's line for every refused compile or link (src/gl/refusal.rs)
GL_REFUSAL = re.compile(r"yakogl-refusal:\s+(.*\S)")
GL_FIELDS = re.compile(r"(?:compile|link) errno=(-?\d+) (?:shader=\d+ stage=(vertex|fragment) bytes=\d+"
                       r"|program=\d+): ?(.*)")

def normalize(detail):
    """mali-deqp-tally.py's normalize (a cause without the case's own parts);
    keep them equal."""
    d = re.sub(r"dEQP-[A-Za-z0-9_.]+", "<case>", detail)
    d = re.sub(r"'[^']*'|\"[^\"]*\"", "<name>", d)
    d = re.sub(r"0x[0-9a-fA-F]+", "<hex>", d)
    d = re.sub(r"-?\d+(?:\.\d+)?", "#", d)
    return re.sub(r"\s+", " ", d).strip() or "-"

def refused_in(text):
    """qpa_refusal's rule for an info or link log: the library's word 'refused'
    or one of its link forms."""
    return bool(text) and (LOG_REFUSAL.search(text) or LINK_REFUSAL.search(text))

# ---- the families: the refusal text's key, in the order of the plan ----------
# (family, taken by plan #377?, key substring of the Mali(Valhall: ...) text)
FAMILIES = [
    ('intval', True, 'an integer or boolean value'),
    ('varylink', True, 'two varying lanes of equal value'),
    ('varylink', True, 'a varying lane computed from no attribute'),
    ('varylink', True, 'a gl_Position lane left unwritten'),
    ('varylink', True, 'a varying lane left unwritten'),
    ('unitype', True, 'a uniform other than a float, vec2, vec3, vec4 or mat4'),
    ('unitype', True, 'a vertex shader uniform that is not highp'),
    ('unitype', True, 'a mediump fragment shader uniform other than'),
    ('uniarray', True, 'a uniform array is not lowered'),
    ('uniarray', True, 'a uniform read at a run-time index'),
    ('constop', True, 'a constant operation on or to a value that is not a finite normal float'),
    ('constop', True, 'a -0.0 that a comparison reads through a variable'),
    ('constop', True, 'a constant fp16 does not hold'),
    ('mixprec', True, 'a fragment shader that mixes highp and mediump or lowp'),
    ('mixprec', True, 'a fragment varying load or conversion of a form no reference draws'),
    ('colourpair', True, 'a colour pair of a constant then a varying lane'),
    ('colourpair', True, 'a colour pair of a varying lane and 0.0'),
    ('loops', True, 'a loop in a vertex shader'),
    ('loops', True, 'a loop Mesa keeps'),
    ('loops', True, 'a break or continue behind a run-time condition'),
    ('loops', True, "a loop past Mesa's unroll limits"),
    ('misc', True, 'an invariant output'),
    ('misc', True, "more than the split file's 32 work registers"),
    ('misc', True, 'a shader of more than 2048 IR values'),
    ('misc', True, 'a comparison other than'),
    ('misc', True, "a texture result's lanes"),
    ('misc', True, 'a built-in input'),
    ('misc', True, "a shape Mesa's algebraic rules rewrite without a reference"),
    # the glmark2 families (refusal texts tools/mali/corpus-verdicts.sh prints)
    ('367:ARITH', False, 'arithmetic other than +, -, *'),
    ('367:ARITH', False, 'three or more additions or multiplications in a chain'),
    ('367:ARITH', False, 'a fragment shader operand of a form or in a place no reference draws'),
    ('367:CONST_FOLD', False, "a constant product in a shape Mesa's algebraic rules move or fold"),
    ('367:FMA', False, 'a fused multiply-add other than'),
    ('367:LOCALS', False, 'local variables is not lowered yet'),
    ('367:FRAGCOLOR_LANE', False, "a gl_FragColor lane other than the varying's own lane"),
    ('367:TEX_COORD', False, 'a texture coordinate other than'),
    ('367:TEX_VERTEX', False, 'a texture look-up other than'),
    ('367:CONTROL_FLOW', False, 'control flow (if, a loop, a return before the end)'),
    # texts the tip emits that the slices' families did not name (first
    # ranked at 9ac31f30, docs/notes/mali-deqp-families.md section 18)
    ('new:DEFECT_IRINDEX', False, 'back end defect: an invariant of the pipeline did not hold (IrIndex'),
    ('new:DEFECT_ENCODE', False, 'back end defect: an invariant of the pipeline did not hold (Encode'),
    ('new:ATTR_LINK', False, 'the Valhall back end of a vertex shader at the link'),
    ('new:ATTR_FOLD', False, 'a vertex shader whose attribute numbering waits for a fold'),
    ('new:FRAGCOORD_FP16', False, 'fp16 arithmetic on gl_FragCoord'),
    ('new:DISCARD_FORM', False, 'a discard other than'),
    ('new:TEX_VS_FORM', False, 'a vertex shader texture look-up other than'),
    ('new:COLOUR_TOO_LARGE', False, 'a fragment colour of more than '),
    # texts the shader NIR path (mali-shader-nir, snir/) prints
    ('snir:TEX_ARRAY_ELEMENT', False, 'a cube map look-up through a sampler array element'),
    ('snir:FAU_UNIFORM', False, "a uniform past the FAU's 128 words"),
    ('snir:PRECISION_UNKNOWN', False, 'a value whose precision class the front end does not know'),
    ('snir:TEXCOORD_SHARED', False, 'a varying read both as a texture coordinate'),
]
TAKEN = OrderedDict()
for fam, taken, _ in FAMILIES:
    TAKEN.setdefault(fam, taken)

def family_of(text):
    """The family of a refusal text ('' when it is not a refusal): a compile
    family below, 'link' for the library's link refusals (they name no
    compile family) and 'other' for a refusal that names none. A back-end
    line's reason is 'back_end', named by the caller (family_of never sees
    it: it holds no 'online shaderc: ' text)."""
    if not text:
        return ''
    if REFUSED in text:
        for fam, _, key in FAMILIES:
            if key in text:
                return fam
        return 'other'
    if LINK_REFUSAL.search(text):
        return 'link'
    if LOG_REFUSAL.search(text):
        return 'other'
    return ''

def stage_of(text):
    m = re.search(r'refused this (vertex|fragment) shader', text or '')
    return m.group(1)[0] + 's' if m else ''

def short(text):
    """The Mali(Valhall: ...) part, cut at 'is not lowered' (a board text
    longer than the info log dEQP reads ends cut: same_refusal allows it).
    A link refusal ends in the case's own varying; the text groups without
    it (mali-deqp-tally.py's refusal_cause leaves it out)."""
    m = re.search(r'Mali\(Valhall: (.*)', text or '')
    t = m.group(1) if m else (text or '')
    t = re.sub(r" \('[^']*'\)\s*$", '', t)
    t = t.split(' is not lowered')[0].rstrip(')')
    return t.strip()

def link_why(text):
    """The reason of a link refusal, 'online shaderc: ' and the case's own
    varying left out (the tally's 'refused, link: <why>' cause)."""
    m = re.search(r'online shaderc: (.*)', text or '')
    w = (m.group(1) if m else (text or '')).split('\n')[0]
    return re.sub(r" \('[^']*'\)\s*$", '', w).strip() or 'link'

def same_refusal(host, board):
    """The host's and the board's texts name the same refusal of the same
    stage: equal, or one the cut prefix of the other."""
    if stage_of(host) != stage_of(board):
        return False
    h, b = short(host), short(board)
    return h == b or h.startswith(b) or b.startswith(h)

# ---- the shapes: the construct of the refusing shader that triggers the text ---
# Each family's rules are tried in order on (src, text, stage, case name,
# partner's src); the first that holds names the shape, else 'other'.
def has(src, pat):
    return re.search(pat, src) is not None

def decls(src, kind):
    """(precision, type, name, is_array) of every declared `kind`."""
    r = []
    for m in re.finditer(r'(?m)^\s*(?:invariant\s+)?' + kind + r'\s+(?:(lowp|mediump|highp)\s+)?(\w+)\s+([^;]+);', src):
        for name in m.group(3).split(','):
            r.append((m.group(1) or '', m.group(2), name.strip().split('[')[0].strip(), '[' in name))
    return r

def utypes(src):
    return [ty for _, ty, _, _ in decls(src, 'uniform')]

def uarrays(src):
    return [ty for _, ty, _, arr in decls(src, 'uniform') if arr]

INTISH = ('int', 'ivec2', 'ivec3', 'ivec4')
BOOLISH = ('bool', 'bvec2', 'bvec3', 'bvec4')
RELATIONAL = r'\b(lessThan|lessThanEqual|greaterThan|greaterThanEqual|equal|notEqual|any|all|not)\s*\('

def strip_harness(src):
    """The dEQP shader-library fragment harness taken out: `bool isOk (...)`,
    `bool RES = isOk(...)` and `gl_FragColor = vec4(RES, RES, RES, 1.0)`,
    with the precision statements and the preprocessor lines (an `#if`
    expression is the preprocessor's, not a shader value)."""
    return '\n'.join(l for l in src.split('\n')
                     if not re.search(r'bool isOk\s*\(|bool RES = isOk|vec4\(RES, RES, RES|^\s*precision\s|^\s*#', l))

def intish(src):
    """An integer or boolean value outside the harness."""
    s = strip_harness(src)
    return (has(s, r'\b(int|ivec[234]|bool|bvec[234])\b') or has(s, RELATIONAL)
            or has(s, r'&&|\|\||\^\^|[!=<>]=|[<>]|\?'))

def random_group(case):
    return '.functional.shaders.random.' in case or '.fragment_ops.interaction.' in case

RANDOM = r'^random_mixed$'
TRANSC = r'\b(exp2|exp|log2|log|pow|sqrt|inversesqrt|sin|cos|tan|asin|acos|atan|radians|degrees)\s*\('
COMMON = r'\b(abs|sign|floor|ceil|fract|mod|min|max|clamp|mix|step|smoothstep)\s*\('
GEOM = r'\b(length|distance|dot|cross|normalize|faceforward|reflect|refract|matrixCompMult)\s*\('
CONST_CALL = r'const\s+\w+\s+\w+\s*=\s*[^;]*\b\w+\s*\('

RULES = {
    'intval': [
        ('random_mixed', lambda s, t, st, c, o: random_group(c)),
        ('int_uniform', lambda s, t, st, c, o: any(ty in INTISH for ty in utypes(s))),
        ('bool_uniform', lambda s, t, st, c, o: any(ty in BOOLISH for ty in utypes(s))),
        ('int_loop_counter', lambda s, t, st, c, o: has(s, r'for\s*\(\s*(?:(?:lowp|mediump|highp)\s+)?int\b')),
        ('ivec_operator', lambda s, t, st, c, o: has(s, r'\b(?:lowp|mediump|highp)\s+(?:int|ivec[234])\s+(?:in0|res)\b') or has(s, r'\bivec[234]\s*\(')),
        ('bvec_relational', lambda s, t, st, c, o: has(s, RELATIONAL) or has(s, r'\bbvec[234]\b')),
        ('scalar_conversion', lambda s, t, st, c, o: has(s, r'\b(int|bool)\s*\(') or has(s, r'\bfloat\s*\(\s*(?:in0|res|a|b)\b')),
        ('harness_isok', lambda s, t, st, c, o: 'bool RES = isOk' in s and not intish(s)),
        ('step_sign', lambda s, t, st, c, o: has(s, r'\b(step|sign)\s*\(')),
        ('bool_literal', lambda s, t, st, c, o: has(strip_harness(s), r'\b(true|false)\b')),
        ('bool_logic', lambda s, t, st, c, o: has(strip_harness(s), r'&&|\|\||\^\^|\bbool\b|!\w')),
        ('float_compare', lambda s, t, st, c, o: has(strip_harness(s), r'[!=<>]=|[<>]|\?')),
    ],
    'varylink': [
        ('equal_lanes_broadcast', lambda s, t, st, c, o: 'two varying lanes of equal value' in t and has(s, r'\bvec[234]\s*\(\s*\w+\s*\)')),
        ('equal_lanes', lambda s, t, st, c, o: 'two varying lanes of equal value' in t),
        ('lane_no_attribute', lambda s, t, st, c, o: 'computed from no attribute' in t),
        ('position_unwritten', lambda s, t, st, c, o: 'gl_Position lane left unwritten' in t),
        ('varying_unwritten', lambda s, t, st, c, o: 'a varying lane left unwritten' in t),
    ],
    'unitype': [
        ('vs_struct_uniform', lambda s, t, st, c, o: 'a uniform other than' in t and has(s, r'\bstruct\b')),
        ('vs_mat_uniform', lambda s, t, st, c, o: 'a uniform other than' in t and any(ty in ('mat2', 'mat3') for ty in utypes(s))),
        ('vs_int_uniform', lambda s, t, st, c, o: 'a uniform other than' in t and any(ty in INTISH for ty in utypes(s))),
        ('vs_bool_uniform', lambda s, t, st, c, o: 'a uniform other than' in t and any(ty in BOOLISH for ty in utypes(s))),
        ('vs_sampler_uniform', lambda s, t, st, c, o: 'a uniform other than' in t and any(ty.startswith('sampler') for ty in utypes(s))),
        ('vs_other_type', lambda s, t, st, c, o: 'a uniform other than' in t),
        ('vs_mediump_struct', lambda s, t, st, c, o: 'a vertex shader uniform that is not highp' in t and has(s, r'\bstruct\b')),
        ('vs_mediump_array', lambda s, t, st, c, o: 'a vertex shader uniform that is not highp' in t and uarrays(s)),
        ('vs_mediump_basic', lambda s, t, st, c, o: 'a vertex shader uniform that is not highp' in t),
        ('fs_struct_uniform', lambda s, t, st, c, o: has(s, r'\bstruct\b')),
        ('fs_mat_uniform', lambda s, t, st, c, o: any(ty.startswith('mat') for ty in utypes(s))),
        ('fs_bool_uniform', lambda s, t, st, c, o: any(ty in BOOLISH for ty in utypes(s))),
        ('fs_int_uniform', lambda s, t, st, c, o: any(ty in INTISH for ty in utypes(s))),
        ('fs_vec_array', lambda s, t, st, c, o: any(ty.startswith('vec') for ty in uarrays(s))),
        ('fs_highp_uniform', lambda s, t, st, c, o: any(p == 'highp' for p, _, _, _ in decls(s, 'uniform'))),
        ('fs_other', lambda s, t, st, c, o: True),
    ],
    'uniarray': [
        ('runtime_index', lambda s, t, st, c, o: 'a uniform read at a run-time index' in t),
        ('array_in_struct', lambda s, t, st, c, o: has(s, r'\bstruct\b') and not uarrays(s)),
        ('struct_array', lambda s, t, st, c, o: has(s, r'\bstruct\b') and any(ty not in INTISH + BOOLISH and not ty.startswith(('vec', 'mat', 'float', 'sampler')) for ty in uarrays(s))),
        ('bool_array', lambda s, t, st, c, o: any(ty in BOOLISH for ty in uarrays(s))),
        ('int_array', lambda s, t, st, c, o: any(ty in INTISH for ty in uarrays(s))),
        ('mat_array', lambda s, t, st, c, o: any(ty.startswith('mat') for ty in uarrays(s))),
        ('sampler_array', lambda s, t, st, c, o: any(ty.startswith('sampler') for ty in uarrays(s))),
        ('float_array', lambda s, t, st, c, o: 'float' in uarrays(s)),
        ('vec_array', lambda s, t, st, c, o: any(ty.startswith('vec') for ty in uarrays(s))),
        ('other_array', lambda s, t, st, c, o: True),
    ],
    'constop': [
        ('neg_zero_variable', lambda s, t, st, c, o: 'a -0.0 that a comparison reads' in t),
        ('fp16_constant', lambda s, t, st, c, o: 'a constant fp16 does not hold' in t),
        ('random_mixed', lambda s, t, st, c, o: random_group(c)),
        ('const_call_transcendental', lambda s, t, st, c, o: has(s, CONST_CALL) and has(s, TRANSC)),
        ('const_call_common', lambda s, t, st, c, o: has(s, CONST_CALL) and has(s, COMMON)),
        ('const_call_geometric', lambda s, t, st, c, o: has(s, CONST_CALL) and has(s, GEOM)),
        ('const_call_other', lambda s, t, st, c, o: has(s, CONST_CALL)),
        ('neg_zero_literal', lambda s, t, st, c, o: '-0.0' in s),
        ('zero_operand', lambda s, t, st, c, o: has(s, r'\b0\.0\b')),
        ('const_other', lambda s, t, st, c, o: True),
    ],
    'mixprec': [
        ('fs_uniform_compare_harness', lambda s, t, st, c, o: 'mixes highp and mediump' in t and 'compare_float' in s),
        ('fs_highp_declared', lambda s, t, st, c, o: 'mixes highp and mediump' in t and has(s, r'\bhighp\b')),
        ('fs_mixed_other', lambda s, t, st, c, o: 'mixes highp and mediump' in t),
        ('fs_varying_rgb_one', lambda s, t, st, c, o: has(s, r'gl_FragColor\s*=\s*vec4\(\s*\w+\.rgb\s*,\s*1\.0\s*\)')),
        ('fs_varying_plain', lambda s, t, st, c, o: has(s, r'gl_FragColor\s*=\s*v_\w+\s*;')),
        ('fs_varying_other', lambda s, t, st, c, o: True),
    ],
    'colourpair': [
        ('constant_then_varying', lambda s, t, st, c, o: 'a constant then a varying lane' in t),
        ('varying_and_zero', lambda s, t, st, c, o: 'a varying lane and 0.0' in t),
    ],
    'loops': [
        ('vs_for_index', lambda s, t, st, c, o: 'a loop in a vertex shader' in t and has(s, r'\bfor\b') and '.shaders.indexing.' in c),
        ('vs_for_constant', lambda s, t, st, c, o: 'a loop in a vertex shader' in t and has(s, r'for\s*\([^;]*;\s*\w+(?:\.\w)?\s*<=?\s*\d+\s*;')),
        ('vs_for_uniform', lambda s, t, st, c, o: 'a loop in a vertex shader' in t and has(s, r'\bfor\b') and any(ty in INTISH for ty in utypes(s))),
        ('vs_for_dynamic', lambda s, t, st, c, o: 'a loop in a vertex shader' in t and has(s, r'\bfor\b')),
        ('vs_while', lambda s, t, st, c, o: 'a loop in a vertex shader' in t and has(s, r'\bwhile\b') and not has(s, r'\bdo\b')),
        ('vs_do_while', lambda s, t, st, c, o: 'a loop in a vertex shader' in t and has(s, r'\bdo\b')),
        ('vs_other', lambda s, t, st, c, o: 'a loop in a vertex shader' in t),
        ('fs_kept_for_index', lambda s, t, st, c, o: 'a loop Mesa keeps' in t and has(s, r'\bfor\b') and ('.shaders.indexing.' in c or '.shaders.struct.' in c)),
        ('fs_kept_for', lambda s, t, st, c, o: 'a loop Mesa keeps' in t and has(s, r'\bfor\b')),
        ('fs_kept_while', lambda s, t, st, c, o: 'a loop Mesa keeps' in t and has(s, r'\bwhile\b') and not has(s, r'\bdo\b')),
        ('fs_kept_do_while', lambda s, t, st, c, o: 'a loop Mesa keeps' in t and has(s, r'\bdo\b')),
        ('fs_kept_other', lambda s, t, st, c, o: 'a loop Mesa keeps' in t),
        ('fs_unrolled_break', lambda s, t, st, c, o: 'a break or continue behind a run-time condition' in t),
        ('fs_past_limits', lambda s, t, st, c, o: "past Mesa's unroll limits" in t),
    ],
    'misc': [
        ('invariant_output', lambda s, t, st, c, o: 'an invariant output' in t),
        ('work_registers', lambda s, t, st, c, o: 'work registers' in t),
        ('ir_values', lambda s, t, st, c, o: 'IR values' in t),
        ('comparison_form', lambda s, t, st, c, o: 'a comparison other than' in t),
        ('texture_lanes', lambda s, t, st, c, o: "a texture result's lanes" in t),
        ('builtin_input', lambda s, t, st, c, o: 'a built-in input' in t),
        ('algebraic_rewrite', lambda s, t, st, c, o: "algebraic rules rewrite without a reference" in t),
    ],
}

# Which shapes plan #367 holds through its glmark2 references (the gm2_*
# files under tools/mali/testdata; docs/notes/mali-glmark2-forecast.md):
# the int counter of a for loop and the loop forms with a constant or an
# int-uniform bound (gm2_intloop_*, gm2_cf_loop_*). Everything else in the
# taken families is this plan's; a shape named here with a reason is taken
# by this plan but overlaps a #367 reference.
OWNER = {
    ('intval', 'int_loop_counter'): '#367 (gm2_intloop_* int counters; the compare or return in the body is left)',
    ('loops', 'vs_for_constant'): '#367 (gm2_intloop_const_vs)',
    ('loops', 'vs_for_uniform'): '#367 (gm2_cf_loop_uni_vs, gm2_intloop_uniform_vs)',
    ('loops', 'fs_kept_for'): '#367 (gm2_cf_loop_uni_fs, gm2_intloop_uniform_fs)',
    ('intval', 'bool_logic'): 'this plan (#367 holds only && of two float compares in a one-armed if, gm2_cf_ifand_vs)',
}

def owner_of(fam, shape):
    if not TAKEN.get(fam, False):
        return '#367' if fam.startswith('367') else '-'
    return OWNER.get((fam, shape), 'this plan')

def shape_of(fam, src, text, stage, case, other):
    for shape, pred in RULES.get(fam, []):
        try:
            if pred(src, text, stage, case, other):
                return shape
        except Exception:
            pass
    return 'other'

# ---- the .qpa: per case its status, shaders and info logs ----------------------
RE_CASE = re.compile(r'^#beginTestCaseResult (\S+)', re.M)
RE_RESULT = re.compile(r'<Result\s+StatusCode="([^"]+)"')
# dEQP logs a program in two forms. glu::ShaderProgram (shaders.*, most
# groups): <ShaderProgram LinkStatus=..> with the program's <InfoLog> (the
# link log) FIRST, then <VertexShader CompileStatus=..> <ShaderSource>..
# </ShaderSource> <InfoLog>..</InfoLog> per shader. The attribute_location,
# shader_api and a few other groups log each shader as <Section Name="Vertex
# Shader Info"> with a <KernelSource> and an inner <Section Name="Info Log">
# <Text>, and the link as <Section Name="Program Link Info"> after them.
RE_UNIT = re.compile(
    r'<ShaderProgram\b[^>]*>\s*(?:<InfoLog>(?P<plog>.*?)</InfoLog>)?(?P<p>)'
    r'|<(?P<a>Vertex|Fragment)Shader\b[^>]*>(?P<ab>.*?)</(?P=a)Shader>'
    r'|(?P<e></ShaderProgram>)'
    r'|<Section Name="(?P<b>Vertex|Fragment) Shader Info"[^>]*>\s*<KernelSource>(?P<bsrc>.*?)</KernelSource>'
    r'\s*(?:<Section Name="Info Log"[^>]*>\s*<Text>(?P<blog>.*?)</Text>)?'
    r'|<Section Name="Program Link Info"[^>]*>\s*(?:<Section Name="Info Log"[^>]*>\s*<Text>(?P<dlog>.*?)</Text>)?(?P<d>)',
    re.S)
RE_SOURCE = re.compile(r'<ShaderSource>(.*?)</ShaderSource>', re.S)
RE_INFO = re.compile(r'<InfoLog>(.*?)</InfoLog>', re.S)

def unesc(s):
    return html.unescape(s)

def parse_case(block):
    """(status, [(vs_src, fs_src, vs_log, fs_log, link_log), ...]) of one
    case: one tuple per program, in order of appearance."""
    m = RE_RESULT.search(block)
    status = m.group(1) if m else 'NoResult'
    programs = []
    cur = {'vs': ('', ''), 'fs': ('', ''), 'link': ''}
    def flush():
        if cur['vs'][0] or cur['fs'][0] or cur['link']:
            programs.append((cur['vs'][0], cur['fs'][0], cur['vs'][1], cur['fs'][1], cur['link']))
        cur['vs'] = ('', ''); cur['fs'] = ('', ''); cur['link'] = ''
    for u in RE_UNIT.finditer(block):
        if u.group('p') is not None:
            flush()
            cur['link'] = unesc(u.group('plog') or '')
        elif u.group('a'):
            st = 'vs' if u.group('a') == 'Vertex' else 'fs'
            ms = RE_SOURCE.search(u.group('ab')); ml = RE_INFO.search(u.group('ab'))
            if cur[st][0]:
                flush()
            cur[st] = (unesc(ms.group(1)) if ms else '', unesc(ml.group(1)) if ml else '')
        elif u.group('e'):
            flush()
        elif u.group('b'):
            st = 'vs' if u.group('b') == 'Vertex' else 'fs'
            if cur[st][0]:
                flush()
            cur[st] = (unesc(u.group('bsrc')), unesc(u.group('blog') or ''))
        else:
            cur['link'] = unesc(u.group('dlog') or '')
            flush()
    flush()
    return status, programs

cases = {}
for q in sorted(f for f in os.listdir(out) if f.startswith('c_') and f.endswith('.qpa')):
    with open(os.path.join(out, q), errors='replace') as f:
        data = f.read()
    parts = RE_CASE.split(data)
    for i in range(1, len(parts), 2):
        cases[parts[i]] = parse_case(parts[i + 1])

# the back end's refusals: 'yakogl-mali-refusal: <errno> <reason>' lines in
# the chunks' c_NNN.out (stdout and stderr merged), each owned by the last
# dEQP "Test case '<case>'" line before it, the case's first line: the
# --per-case rule and patterns of mali-deqp-tally.py. A back-end refusal
# raises no GL error dEQP logs to an info log, so without this the case reads
# as 'no refusal on the host' (docs/es2-cts-failures.md M.1 row 17).
beref = {}
for q in sorted(f for f in os.listdir(out) if re.fullmatch(r'c_\d+\.out', f)):
    cur = None
    with open(os.path.join(out, q), errors='replace') as f:
        for ln in f:
            m = CASE_LINE.search(ln)
            if m:
                cur = m.group(1)
                continue
            m = MALI_REFUSAL.search(ln)
            if m and cur is not None and cur not in beref:
                why = (m.group(2) or 'errno').strip()
                beref[cur] = 'errno %s' % m.group(1) if why == 'errno' else why

# the library's refusals: per case (the last "Test case" line before the line;
# '-' before a process's first case, so a restarted chunk's early lines are not
# the crashed case's) the distinct (stage, errno, text) of its lines
glref = OrderedDict()
for q in sorted(f for f in os.listdir(out) if re.fullmatch(r'c_\d+\.out', f)):
    cur = '-'
    with open(os.path.join(out, q), errors='replace') as f:
        for ln in f:
            if re.match(r'exit=\d+$', ln):
                cur = '-'
                continue
            m = CASE_LINE.search(ln)
            if m:
                cur = m.group(1)
                continue
            m = GL_REFUSAL.search(ln)
            if not m or m.group(1).startswith('form='):
                continue
            g = GL_FIELDS.match(m.group(1))
            if g:
                key = (g.group(2)[0] + 's' if g.group(2) else 'link', g.group(1), g.group(3))
            else:
                key = ('-', '', m.group(1))  # not the form: kept as it is
            glref.setdefault(cur, OrderedDict())[key] = None

def flat(text):
    '''An info log, or a console line's text (newlines written as \n, the end
    possibly cut), with every run of blanks and newlines as one blank.'''
    return ' '.join(text.replace('\\n', ' ').replace('\\r', ' ').split()).rstrip('\\\ufffd ')

def in_case_log(case, stage, text):
    '''Whether an info log of the case that the measure reads as a refusal
    holds the console line's refusal (the line is the log, or its cut start).'''
    for _vs, _fs, vl, fl, link in cases.get(case, ('', []))[1]:
        log = {'vs': vl, 'fs': fl, 'link': link}.get(stage, '')
        if refused_in(log) and flat(log).startswith(flat(text)):
            return True
    return False

# the cases a process died in (run_chunk's c_NNN.crashed): their own 'crash' row
crashed = OrderedDict()
for q in sorted(f for f in os.listdir(out) if re.fullmatch(r'c_\d+\.crashed', f)):
    with open(os.path.join(out, q)) as f:
        for line in f:
            if line.strip():
                c, _, ex = line.rstrip('\n').partition('\t')
                crashed.setdefault(c, ex)

board = {}
with open(os.path.join(out, 'board.tsv')) as f:
    for line in f:
        c, st, text = line.rstrip('\n').split('\t', 2)
        board[c] = (st, text)
with open(os.path.join(out, 'cases.txt')) as f:
    order = [l.strip() for l in f if l.strip()]

def first_refusal(programs):
    """(stage, text, src, other_src, next_text) of the first refusal in the
    case's programs; next_text is the partner shader's own refusal when dEQP
    compiled it too (both shaders are compiled before the link), else ''."""
    for vs, fs, vl, fl, link in programs:
        for stage, log, src, other, olog in (('vs', vl, vs, fs, fl), ('fs', fl, fs, vs, vl)):
            if refused_in(log):
                return stage, log, src, other, (olog if refused_in(olog) else '')
        if refused_in(link):
            st = stage_of(link)
            return st or 'link', link, (vs if st == 'vs' else fs), (fs if st == 'vs' else vs), ''
    return '', '', '', '', ''

# every program that logs both sources, for tools/mali/corpus_diff.py:
# programs/<program>.vert|.frag once per distinct text, programs.tsv one row
# per program and case (a case's repeated program once)
import hashlib
pdir = os.path.join(out, 'programs')
os.makedirs(pdir, exist_ok=True)
with open(os.path.join(out, 'programs.tsv'), 'w') as ptsv:
    ptsv.write('program\tcase\n')
    written = set()
    for c in order:
        seen = set()
        for vs, fs, _vl, _fl, _link in cases.get(c, ('', []))[1]:
            if not vs or not fs:
                continue
            vs, fs = (s if s.endswith('\n') else s + '\n' for s in (vs, fs))
            key = hashlib.sha256((vs + '\0' + fs).encode()).hexdigest()[:16]
            if key not in written:
                for ext, s in (('.vert', vs), ('.frag', fs)):
                    with open(os.path.join(pdir, key + ext), 'w') as f:
                        f.write(s)
                written.add(key)
            if key not in seen:
                seen.add(key)
                ptsv.write('%s\t%s\n' % (key, c))

rows = []
shapes = OrderedDict()
notrep = []
srcdir = os.path.join(out, 'src')
os.makedirs(srcdir, exist_ok=True)
for c in order:
    bst, btext = board.get(c, ('?', ''))
    bfam = family_of(btext)
    if c in crashed:
        rows.append((c, bst, bfam, 'crash', '', '', '', crashed[c], ''))
        notrep.append((c, bst, bfam, 'crash (%s)' % crashed[c], short(btext)))
        continue
    if c not in cases:
        rows.append((c, bst, bfam, 'NotRun', '', '', '', '', ''))
        notrep.append((c, bst, bfam, 'not run on the host', short(btext)))
        continue
    status, programs = cases[c]
    stage, text, src, other, ntext = first_refusal(programs)
    if not text and c in beref:
        # the refusal raised no info log: it is the back end's line alone
        stage, text = 'be', beref[c]
    hfam = 'back_end' if stage == 'be' else family_of(text)
    if not text:
        rows.append((c, bst, bfam, status, '', '', '', '', ''))
        notrep.append((c, bst, bfam, 'no refusal on the host (dEQP %s)' % status, short(btext)))
        continue
    if hfam == 'link':
        shape = normalize(link_why(text))
    elif hfam == 'back_end':
        shape = normalize(text)
    elif TAKEN.get(hfam, False):
        shape = shape_of(hfam, src, text, stage, c, other)
    else:
        shape = '367' if hfam.startswith('367') else 'other'
    if not same_refusal(text, btext):
        notrep.append((c, bst, bfam, 'host refusal differs: %s %s' % (stage, short(text)), short(btext)))
    nfam = family_of(ntext)
    rows.append((c, bst, bfam, status, stage, hfam, shape, short(text), nfam))
    if stage in ('vs', 'fs'):
        for ext, s in (('.vert', src if stage == 'vs' else other),
                       ('.frag', src if stage == 'fs' else other)):
            with open(os.path.join(srcdir, c + ext), 'w') as f:
                f.write(s if not s or s.endswith('\n') else s + '\n')
    k = (hfam, shape)
    d = shapes.setdefault(k, {'cases': 0, 'Fail': 0, 'NotSupported': 0, 'other_status': 0,
                              'stages': Counter(), 'moved': 0, 'next': Counter(), 'groups': Counter(),
                              'first': {}})
    # the representative: the first case (mustpass order) of the shape's
    # largest dEQP group, chosen at the end
    grp = '.'.join(c.split('.')[2:4])
    d['first'].setdefault(grp, (c, other if stage == 'fs' else src, src if stage == 'fs' else other))
    d['cases'] += 1
    if bst in ('Fail', 'NotSupported'):
        d[bst] += 1
    else:
        d['other_status'] += 1
    d['stages'][stage] += 1
    d['next'][nfam or '-'] += 1
    d['groups']['.'.join(c.split('.')[2:4])] += 1
    if bfam != hfam:
        d['moved'] += 1

for d in shapes.values():
    d['example'], d['vs'], d['fs'] = d['first'][d['groups'].most_common(1)[0][0]]

with open(os.path.join(out, 'measure.tsv'), 'w') as f:
    f.write('case\tboard_status\tboard_family\thost_status\tstage\thost_family\tshape\thost_refusal\tnext_family\n')
    for r in rows:
        f.write('\t'.join(r) + '\n')
if refusals_file:
    SITE = re.compile(r'[\w./+-]+\.(?:rs|c|h|cpp|py):\d+')
    def refusal_line(r):
        if r[3] == 'crash':
            text = 'CRASH ' + r[7]
        elif r[3] == 'NotRun':
            text = 'NOTRUN'
        elif r[7]:
            text = r[7]
        else:
            text = 'PASS' if r[3] == 'Pass' else 'OK'
        m = SITE.search(text)
        return '%s\t%s\t%s\n' % (r[0], text.replace('\t', ' ').replace('\n', ' '), m.group(0) if m else '')
    with open(refusals_file, 'w') as f:
        f.writelines(refusal_line(r) for r in sorted(rows, key=lambda r: r[0]))
# the console-only refusals: apart from rows, shapes and every count above
refused_cases = {r[0] for r in rows if r[5]}
conly = [(c, 'yes' if c in refused_cases else 'no', stage, errno, text)
         for c in ['-'] + order for stage, errno, text in glref.get(c, ())
         if not in_case_log(c, stage, text)]
with open(os.path.join(out, 'console-only.tsv'), 'w') as f:
    f.write('case\trefused_otherwise\tstage\terrno\trefusal\n')
    for r in conly:
        f.write('\t'.join(x.replace('\t', ' ') for x in r) + '\n')
# one summary row per refusal: the console cuts a line at a length that depends
# on its fields, so a text that starts one longest other text counts with it
texts = {(stage, flat(text)) for _c, _r, stage, _e, text in conly}
def whole(stage, text):
    longer = [t for s, t in texts if s == stage and t != text and t.startswith(text)]
    tops = [t for t in longer if not any(u != t and u.startswith(t) for u in longer)]
    return tops[0] if len(tops) == 1 else text
corows = OrderedDict()  # (stage, cause) -> (cases not otherwise refused, also refused)
for c, refused, stage, _errno, text in conly:
    w = whole(stage, flat(text))
    cause = link_why(w) if stage == 'link' else short(w)
    corows.setdefault((stage, cause), ({}, {}))[refused == 'yes'][c] = None
co_new = len({r[0] for r in conly if r[1] == 'no'})
co_also = len({r[0] for r in conly if r[1] == 'yes'})

with open(os.path.join(out, 'not-reproduced.tsv'), 'w') as f:
    f.write('case\tboard_status\tboard_family\treason\tboard_refusal\n')
    for r in notrep:
        f.write('\t'.join(r) + '\n')

# the representative pairs: one per shape of a taken family (the first case
# of the shape in mustpass order), with its case name and an index
sd = os.path.join(out, 'shapes')
os.makedirs(sd, exist_ok=True)
with open(os.path.join(sd, 'index.tsv'), 'w') as idx:
    idx.write('family\tshape\towner\tcases\tfail\tnotsupported\texample\n')
    for (fam, shape), d in shapes.items():
        if not TAKEN.get(fam, False):
            continue
        base = os.path.join(sd, '%s_%s' % (fam, shape))
        for ext, s in (('.vert', d['vs']), ('.frag', d['fs'])):
            with open(base + ext, 'w') as f:
                f.write(s if not s or s.endswith('\n') else s + '\n')
        with open(base + '.case', 'w') as f:
            f.write(d['example'] + '\n')
        idx.write('%s\t%s\t%s\t%d\t%d\t%d\t%s\n' % (fam, shape, owner_of(fam, shape), d['cases'], d['Fail'], d['NotSupported'], d['example']))

# summary.md
# families the FAMILIES table does not list ('link', 'back_end', ...) come
# after them, in first-seen order
extra_fams = []
for (fam, _shape) in shapes:
    if fam not in TAKEN and fam != 'other' and fam not in extra_fams:
        extra_fams.append(fam)
fam_order = list(TAKEN.keys()) + extra_fams + ['other']
tot = Counter(); totF = Counter(); totN = Counter()
for (fam, shape), d in shapes.items():
    tot[fam] += d['cases']; totF[fam] += d['Fail']; totN[fam] += d['NotSupported']
def fmt_counter(cnt, n=3):
    return ', '.join('%s %d' % (k, v) for k, v in cnt.most_common(n))
with open(os.path.join(out, 'summary.md'), 'w') as f:
    f.write('HOST-ONLY: %d cases asked, %d began on the host, %d with a refusal on the host (compile, link or back end), %d not reproduced.\n\n'
            % (len(order), sum(1 for c in order if c in cases), sum(1 for r in rows if r[5]), len(notrep)))
    if conly:
        f.write('Console-only refusals, in none of the counts and tables of first refusals: %d case(s) not otherwise '
                'refused, %d case(s) also refused (see "Console-only refusals" below).\n\n' % (co_new, co_also))
    f.write('| Family | Owner | Cases (HOST-ONLY) | Fail (board) | NotSupported (board) |\n|---|---|---:|---:|---:|\n')
    for fam in fam_order:
        if tot[fam]:
            f.write('| %s | %s | %d | %d | %d |\n' % (fam, 'this plan' if TAKEN.get(fam) else ('#367' if fam.startswith('367') else '-'), tot[fam], totF[fam], totN[fam]))
    for fam in fam_order:
        items = [(k, d) for k, d in shapes.items() if k[0] == fam]
        if not items:
            continue
        f.write('\n### %s (HOST-ONLY)\n\n| Shape | Cases | Fail | NS | VS / FS | Owner | Example | dEQP groups | Next refusal (partner shader) |\n|---|---:|---:|---:|---|---|---|---|---|\n' % fam)
        for (_, shape), d in sorted(items, key=lambda kd: -kd[1]['cases']):
            f.write('| %s | %d | %d | %d | %d / %d | %s | `%s` | %s | %s |\n' % (
                shape, d['cases'], d['Fail'], d['NotSupported'], d['stages']['vs'], d['stages']['fs'],
                owner_of(fam, shape), d['example'], fmt_counter(d['groups']), fmt_counter(d['next'])))
    if crashed:
        f.write('\n### Crash (HOST-ONLY)\n\nThe process died in these cases (the rest of the chunk was run in a fresh process):\n\n| Case | Board | Exit |\n|---|---|---|\n')
        for c, ex in crashed.items():
            if c in board:
                f.write('| `%s` | %s | crash (%s) |\n' % (c, board[c][0], ex))
    if conly:
        f.write('\n### Console-only refusals (HOST-ONLY)\n\nRefused compiles and links that are on the console '
                '("yakogl-refusal:") and in no info log of the case (console-only.tsv lists them; "-" is before '
                'a process\'s first case):\n\n| Refusal | Stage | Cases not otherwise refused | Cases also refused | '
                'Example |\n|---|---|---:|---:|---|\n')
        for (stage, cause), (new, also) in sorted(corows.items(),
                                                  key=lambda kv: (-len(kv[1][0]), -len(kv[1][1]), kv[0])):
            f.write('| %s | %s | %d | %d | `%s` |\n' % (cause.replace('|', '\\|'), stage, len(new), len(also),
                                                      next(iter(new or also))))
    f.write('\n### Not reproduced (HOST-ONLY)\n\n')
    for reason, n in Counter(re.sub(r' \(exit=\d+\)', '', r[3].split(':')[0]) for r in notrep).most_common():
        f.write('- %s: %d\n' % (reason, n))
    if notrep:
        f.write('\nBy board family, host outcome and board refusal:\n\n')
        for (bf, reason, bref), n in Counter((r[2], r[3], r[4][:60]) for r in notrep).most_common():
            f.write('- %s -> %s (board: %s): %d\n' % (bf, reason, bref, n))
print('%s: %d cases, %d with a host refusal, %d with a console-only refusal and no other, %d shapes, '
      '%d not reproduced; see %s/summary.md (HOST-ONLY)'
      % ('deqp-host-measure', len(order), sum(1 for r in rows if r[5]), co_new, len(shapes), len(notrep), out))
PYEOF
}

case $stage in
all) build_deqp; build_lib; run_cases; extract ;;
build) build_deqp; build_lib ;;
deqp) build_deqp ;;
lib) build_lib ;;
run) run_cases ;;
extract) extract ;;
esac
echo "$me: results in $out (HOST-ONLY: never quote a render verdict from them)"
