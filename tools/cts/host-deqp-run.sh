#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# dEQP-GLES2 on THIS HOST against the in-process compiler: every generated
# shader dEQP writes, compiled and linked by our library, without a board.
#
#   tools/cts/host-deqp-run.sh                  # the whole mustpass list
#   tools/cts/host-deqp-run.sh shaders          # cases whose name contains this
#
# What it measures, and what it cannot
# ------------------------------------
# The library is built with the LINUX OSAL, which keeps the command stream
# instead of executing it: every glReadPixels reads black, so every render
# verdict here is meaningless and must never be quoted. What IS real is each
# case's compile and link outcome and our info log, which dEQP records in the
# .qpa with the shader sources -- exactly the population the .test corpus
# (tools/online_oracle.py) cannot reach: the C++-generated shaders.* groups,
# uniform_api, texture, fragment_ops and the rest. tools/cts/cts-refusals.py
# buckets the refusals, separating cases dEQP failed (gaps) from negative
# cases it passed (correct refusals). Label every number from this run
# HOST-ONLY.
#
# Why 100 cases per process
# -------------------------
# Until 2026-09-23 the compiler's keep arena had no free path: after about 200
# compiles in one process every compile refused with `Abi(OutOfMemory
# { left: 0 })` (a single long run gave 199 honest cases, then 7,299
# identical refusals). glDeleteShader and glDeleteProgram now give it back,
# and `CHUNK=100000 tools/cts/host-deqp-run.sh <filter>` runs a whole group in
# ONE process -- which is the check that the free path holds under a real
# application. Chunks stay the default because a crash costs one chunk rather
# than every case after it -- a panic that aborted the first single-process
# run silently removed 2,743 mustpass cases from its case list. The run prints how many
# cases BEGAN against how many were asked for, and every chunk that needed more
# than one process or lost cases (aborted.txt). A chunk goes on after its
# process stops (run_chunk): the exit status alone hid that, because a
# ResourceError ends dEQP's run with exit 1, and the first full gles3 run on
# the V3D (2026-10-09) lost 1,275 cases that way, each such chunk exiting 1
# like any chunk with a failing case.
#
# Environment:
#   CTS       VK-GL-CTS checkout with the yakogl target applied (cts-build.sh
#             applies it). Default: $HOST_DEQP_CTS when set (the deps.toml entry,
#             `tools/cts/deps-env.sh --build HOST_DEQP_CTS`; exported by
#             `set -a; eval "$(tools/cts/deps-env.sh am62p)"; set +a`), else
#             ~/com/github/KhronosGroup/VK-GL-CTS
#   GPU       vivante | powervr | v3d | v3d71: whose online back end compiles (default
#             vivante, the GC7000's); each GPU gets its own library directory.
#             v3d71 is the Pi 5's V3D 7.1 table (-DYAKOGL_GPU=v3d71, cargo gpu-v3d71),
#             otherwise the same host model as v3d (command stream kept, render
#             verdicts meaningless); its tiled-copy budget is v3d's.
#             v3d's tiled-copy budget is the library's runtime setting
#             YAKOGL_V3D_TILED_COPIES_BYTES (library default 8388608; the Pi 4
#             dEQP image sets 16777216). For GPU=v3d this script exports
#             16777216 unless the caller set it, so the host run matches the
#             image: at 8 MiB dEQP aborts chunk c_150 at
#             texture.size.cube.512x512_rgb888_mipmap
#   MODULE    gles2 | gles3 (default gles2). gles3 builds deqp-gles3 in its own
#             directory, runs tools/cts/gles3-mustpass.txt (the AM62P tree's
#             list; GLES3_MUSTPASS=android reads VK-GL-CTS's
#             android/cts/main/gles3-main-*.txt instead, the yearly increments),
#             and links a library that
#             reports OpenGL ES 3.0 (YAKOGL_REPORT_ES2=OFF), in its own
#             directories so the two modules never share a build
#   NATIVE_3D 0 | 1, GPU=powervr only: the PowerVR's native 3D texture
#             (pvr_native_3d, docs/notes/pvr-3d-native.md) off or on, the
#             library's runtime setting YAKOGL_PVR_NATIVE_3D (unset: the
#             library default, on). The library is the same build either way;
#             the run directory gets -n3d<v>, so the two arms never share one
#   LIB_CMAKE_ARGS  extra CMake options for the library's configure line, split on
#             blanks (e.g. LIB_CMAKE_ARGS="-DFOO=ON -DBAR=1"); --lib-cmake-arg=ARG
#             adds one more, repeatable (an ARG may hold blanks). The library gets
#             its own build directory keyed on the arguments (lib-<gpu>-x<cksum of
#             the list>), not a reconfigure of the shared one: a run's option can
#             never leak into a run without it, and each set keeps its own warm
#             build. Without any, the directory and the cmake line are unchanged.
#             The arguments are recorded in $OUT/commit ("lib-cmake-args=...")
#             and the default run directory name gets the same -x<cksum>.
#   EXTRA_FEATURES  extra cargo features for the library, comma separated
#             (EXTRA_FEATURES=pvr-instance-divisor): appended to the feature list
#             the CMake options give, passed as -DYAKOGL_EXTRA_FEATURES=... like a
#             LIB_CMAKE_ARGS entry (own build directory and run name suffix,
#             recorded in $OUT/commit).
#             Unset: nothing changes.
#   COMPARE   an earlier run directory (--compare=DIR): after the run (or --report)
#             each case's status in $OUT is compared with the same case in DIR
#             (the <Result StatusCode> of the c_*.qpa logs). One line per case
#             whose status changed ("case: old -> new"; "-" is a case absent from
#             that run), then the totals per status for both runs. Unset: nothing
#             printed. --compare-only=OLD,NEW prints this for two run directories
#             and builds and runs nothing. The <Result StatusCode= line is read
#             with its dEQP indentation. Either side parsing to no result at all
#             (no case with a StatusCode) is an error with a message, never a
#             silent "no changes".
#   OUT       run directory             (default <repo>/build/host-deqp/run-<commit>,
#             run-<commit>-powervr for the PowerVR)
#   JOBS      chunks in parallel         (default nproc - 2)
#   CHUNK     cases per process          (default 100)
#   CHUNK_TIMEOUT  seconds one dEQP process may run (--chunk-timeout=N; default
#             600, the value this script always used). A texture.filtering.3d
#             case whose picture is wrong is checked by dEQP's CPU search for
#             minutes (docs/notes/pvr-3d-mipmap-hang.md, #1285), so a chunk of
#             them can need more than 600 s on the host; raise it for that run.
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)

# case_status DIR: "<case> <TAB> <status>" for every case the logs of run DIR
# began, sorted; a case that began and has no result is Incomplete. dEQP
# indents the <Result> element by its nesting level (a space per level, as in
# testdata/by-message.qpa), so the match allows leading whitespace: an
# anchored one parsed every real run into Incomplete and the compare then
# reported "no changes" over that (the control run of plan #350, 2026-11-12).
case_status() {
    cat "$1"/c_*.qpa 2>/dev/null | awk '
        /^#beginTestCaseResult /{c=$2; st[c]="Incomplete"}
        c != "" && /^[[:space:]]*<Result[[:space:]]+StatusCode="/{s=$0; sub(/^[[:space:]]*<Result[[:space:]]+StatusCode="/, "", s); sub(/".*/, "", s); st[c]=s}
        END{for (c in st) print c "\t" st[c]}' | sort
}

# compare_runs OLD NEW: the cases whose status differs, then the totals.
# A side with no parsed result at all is an error, not a comparison of zero
# changes: that is exactly what a .qpa the parser reads nothing of looks like
# (the indented <Result> line the anchored pattern used to miss). Both sides
# are materialised to files so this can be checked before anything prints.
compare_runs() {
    local old=$1 new=$2 f os ns rc n_old n_new
    for f in "$old" "$new"; do
        ls "$f"/c_*.qpa > /dev/null 2>&1 ||
            { echo "host-deqp-run: $f is not a run directory (no c_*.qpa)" >&2; return 1; }
    done
    os=$(mktemp) ns=$(mktemp)
    case_status "$old" > "$os"
    case_status "$new" > "$ns"
    n_old=$(awk -F'\t' '$2 != "Incomplete" {n++} END {print n + 0}' "$os")
    n_new=$(awk -F'\t' '$2 != "Incomplete" {n++} END {print n + 0}' "$ns")
    if [ "$n_old" -eq 0 ] || [ "$n_new" -eq 0 ]; then
        echo "host-deqp-run: $old parses to $n_old case result(s), $new to $n_new;" >&2
        echo "host-deqp-run:   a side without a single <Result StatusCode= is an empty run or an unreadable log, not \"no changes\"" >&2
        rm -f "$os" "$ns"
        return 1
    fi
    echo "host-deqp-run: compare $new with $old (HOST-ONLY)"
    rc=0
    awk -F'\t' '
        FNR == NR {o[$1] = $2; next}
        {n[$1] = $2}
        END {
            for (c in o) all[c] = 1
            for (c in n) all[c] = 1
            for (c in all) {
                a = (c in o) ? o[c] : "-"; b = (c in n) ? n[c] : "-"
                if (a != b) {print c ": " a " -> " b | "sort"; ch++}
                if (c in o) to[a]++
                if (c in n) tn[b]++
            }
            close("sort")
            print "host-deqp-run: " ch + 0 " case(s) changed"
            for (s in to) st[s] = 1
            for (s in tn) st[s] = 1
            printf "host-deqp-run: %-16s %10s %10s\n", "status", "old", "new"
            for (s in st) printf "host-deqp-run: %-16s %10d %10d\n", s, to[s], tn[s] | "sort"
        }' "$os" "$ns" || rc=$?
    rm -f "$os" "$ns"
    return $rc
}

LIB_ARGS=()
# shellcheck disable=SC2206  # LIB_CMAKE_ARGS is split on blanks on purpose
[ -z "${LIB_CMAKE_ARGS:-}" ] || LIB_ARGS=($LIB_CMAKE_ARGS)
# Extra cargo features of the library: -DYAKOGL_EXTRA_FEATURES (capi/yakogl_capi.cmake)
# is one more library option, so the library gets its own build directory.
[ -z "${EXTRA_FEATURES:-}" ] || LIB_ARGS+=("-DYAKOGL_EXTRA_FEATURES=$EXTRA_FEATURES")
# Options equal to the environment variables below, for callers that cannot set
# them: --gpu=G --module=M --cts=DIR --out=DIR --chunk=N --jobs=N --native-3d=V
# --chunk-timeout=N
# (before the filter); --gpu=pvr is --gpu=powervr.
# --lib-cmake-arg=ARG (repeatable) is LIB_CMAKE_ARGS, --compare=DIR is COMPARE.
# --report=DIR builds and runs nothing: it prints step 4's report of the
# finished run in DIR again (and rewrites its aborted.txt and summary.txt).
# --build-only builds deqp-<module> and the library (steps 1 and 2) and stops
# before the case list (tools/cts/deqp-es2-programs.sh --stage build).
while [ $# -gt 0 ]; do
    case "$1" in
        --gpu=*) GPU=${1#*=} ;;
        --module=*) MODULE=${1#*=} ;;
        --cts=*) CTS=${1#*=} ;;
        --out=*) OUT=${1#*=} ;;
        --chunk=*) CHUNK=${1#*=} ;;
        --jobs=*) JOBS=${1#*=} ;;
        --chunk-timeout=*) CHUNK_TIMEOUT=${1#*=} ;;
        --native-3d=*) NATIVE_3D=${1#*=} ;;
        --lib-cmake-arg=*) LIB_ARGS+=("${1#*=}") ;;
        --compare=*) COMPARE=${1#*=} ;;
        --compare-only=*) compare_runs "$(a=${1#*=}; echo "${a%%,*}")" "${1##*,}"; exit ;;
        --report=*) OUT=${1#*=}; REPORT=1 ;;
        --build-only) BUILD_ONLY=1 ;;
        *) break ;;
    esac
    shift
done
CTS=${CTS:-${HOST_DEQP_CTS:-$HOME/com/github/KhronosGroup/VK-GL-CTS}}
BASE=$REPO/build/host-deqp
COMMIT=$(git -C "$REPO" describe --always --dirty 2>/dev/null || echo unknown)
GPU=${GPU:-vivante}
[ "$GPU" != pvr ] || GPU=powervr
case "$GPU" in
    vivante) LIB=$BASE/lib; SUFFIX= ;;
    powervr) LIB=$BASE/lib-powervr; SUFFIX=-powervr ;;
    v3d) LIB=$BASE/lib-v3d; SUFFIX=-v3d
         export YAKOGL_V3D_TILED_COPIES_BYTES=${YAKOGL_V3D_TILED_COPIES_BYTES:-16777216} ;;
    v3d71) LIB=$BASE/lib-v3d71; SUFFIX=-v3d71
         export YAKOGL_V3D_TILED_COPIES_BYTES=${YAKOGL_V3D_TILED_COPIES_BYTES:-16777216} ;;
    *) echo "host-deqp-run: GPU must be vivante, powervr, v3d or v3d71, not '$GPU'" >&2; exit 1 ;;
esac
MODULE=${MODULE:-gles2}
case "$MODULE" in
    gles2) DEQP_DIR=$BASE/deqp; MUSTPASS=$HERE/gles2-mustpass.txt; REPORT_ES2=ON; SURFACE=64 ;;
    # 256x256 as the Android mustpass runs it: at 64x64 about 2,000 gles3 cases
    # (all of clipping, most of texture.specification) end NotSupported on the
    # surface size ("Too small viewport", "Render target size must be at least
    # 200x200") before they compile anything (first full run, 2026-10-09).
    # The case list is the one the AM62P tree and the Zephyr tally use,
    # tools/cts/gles3-mustpass.txt, not only the checkout's android/cts/main
    # lists: a group with cases that only that list names (aosp_mustpass) was
    # silently left out. Without the file (or with GLES3_MUSTPASS=android) the
    # android lists are read, as before.
    gles3) DEQP_DIR=$BASE/deqp-gles3
           if [ "${GLES3_MUSTPASS:-}" = android ] || [ ! -f "$HERE/gles3-mustpass.txt" ]; then
               MUSTPASS=$CTS/android/cts/main/gles3-main-*.txt; LIST_SRC=android
           else
               MUSTPASS=$HERE/gles3-mustpass.txt; LIST_SRC=gles3-mustpass.txt
           fi
           REPORT_ES2=OFF; LIB=$LIB-es3; SUFFIX=$SUFFIX-gles3; SURFACE=256 ;;
    *) echo "host-deqp-run: MODULE must be gles2 or gles3, not '$MODULE'" >&2; exit 1 ;;
esac
case "${NATIVE_3D:-}" in
    "") ;;
    0 | 1) [ "$GPU" = powervr ] ||
               { echo "host-deqp-run: NATIVE_3D is the PowerVR's switch, not $GPU's" >&2; exit 1; }
           export YAKOGL_PVR_NATIVE_3D=$NATIVE_3D; SUFFIX=$SUFFIX-n3d$NATIVE_3D ;;
    *) echo "host-deqp-run: NATIVE_3D must be 0 or 1, not '$NATIVE_3D'" >&2; exit 1 ;;
esac
# The AM62P gles3 image sets CONFIG_YAKOGL_MSAA_FBO=y (am62p-deqp-images.sh), so the
# host gles3 PowerVR library has the crate's msaa-fbo feature too, unless the caller
# gave YAKOGL_MSAA_FBO itself. Not part of the directory key: -es3 is this library's own.
MSAA_ARGS=()
if [ "$GPU" = powervr ] && [ "$MODULE" = gles3 ] &&
   ! grep -q '^-DYAKOGL_MSAA_FBO=' <<<"$(printf '%s\n' ${LIB_ARGS[@]+"${LIB_ARGS[@]}"})"; then
    MSAA_ARGS=(-DYAKOGL_MSAA_FBO=ON)
fi
if [ "${#LIB_ARGS[@]}" -gt 0 ]; then
    XKEY=-x$(printf '%s\n' "${LIB_ARGS[@]}" | cksum | cut -d' ' -f1)
    LIB=$LIB$XKEY; SUFFIX=$SUFFIX$XKEY
fi
OUT=${OUT:-$BASE/run-$COMMIT$SUFFIX}
JOBS=${JOBS:-$(( $(nproc) > 3 ? $(nproc) - 2 : 1 ))}
CHUNK=${CHUNK:-100}
CHUNK_TIMEOUT=${CHUNK_TIMEOUT:-600}
case "$CHUNK_TIMEOUT" in
    '' | *[!0-9]* | 0) echo "host-deqp-run: CHUNK_TIMEOUT must be a positive number of seconds, not '$CHUNK_TIMEOUT'" >&2; exit 1 ;;
esac
FILTER=${1:-}

# The case list: $MUSTPASS (a file or a glob of increments) without duplicates,
# narrowed to the lines that contain FILTER. $1 = the output directory.
write_case_list() {
    mkdir -p "$1"
    # shellcheck disable=SC2086  # MUSTPASS may be a glob of increments
    cat $MUSTPASS | tr -d '\r' | awk 'NF && !/^#/ && !seen[$0]++' > "$1/mustpass.txt"
    if [ -n "$FILTER" ]; then
        grep -F -- "$FILTER" "$1/mustpass.txt" > "$1/all.txt" || true
    else
        cp "$1/mustpass.txt" "$1/all.txt"
    fi
}
# LIST_ONLY=1: write the case list to $OUT/all.txt and stop (no CTS, no build).
if [ -n "${LIST_ONLY:-}" ]; then
    write_case_list "$OUT"
    echo "host-deqp-run: case list from ${LIST_SRC:-$MUSTPASS}: $(wc -l < "$OUT/all.txt") cases in $OUT/all.txt"
    exit 0
fi

[ -f "$CTS/targets/yakogl/yakogl.cmake" ] || {
    echo "host-deqp-run: $CTS has no yakogl target (tools/cts/cts-build.sh applies it)" >&2; exit 1; }

if [ -n "${REPORT:-}" ]; then
    [ -f "$OUT/all.txt" ] || { echo "host-deqp-run: $OUT is not a run directory" >&2; exit 1; }
    echo "host-deqp-run: report of $OUT, run from $(cat "$OUT/commit" 2>/dev/null) (HOST-ONLY)"
else
echo "host-deqp-run: library and harness from $COMMIT, GPU $GPU, $MODULE (HOST-ONLY: compile/link outcomes only)"
case "$GPU" in v3d | v3d71)
    echo "host-deqp-run: YAKOGL_V3D_TILED_COPIES_BYTES=$YAKOGL_V3D_TILED_COPIES_BYTES (the Pi 4 image uses 16777216)" ;;
esac
[ -z "${NATIVE_3D:-}" ] ||
    echo "host-deqp-run: YAKOGL_PVR_NATIVE_3D=$NATIVE_3D (the PowerVR's native 3D texture)"

# 1. deqp-<module> for the host, against the YakoGL target (dlopen()s our libs).
# Built with the boards' multiply-add contraction (tools/cts/host-fma-flags.sh,
# issue #28603), so the random shader generator makes the boards' text; a
# build made with other flags (its stamp differs) is configured and built again.
. "$HERE/host-fma-flags.sh"
host_fma_flags host-deqp-run
FMA_ARGS=()
[ -z "$HOST_FMA_FLAGS" ] || FMA_ARGS=("-DCMAKE_C_FLAGS=$HOST_FMA_FLAGS" "-DCMAKE_CXX_FLAGS=$HOST_FMA_FLAGS")
FMA_STAMP="fp-contract: ${HOST_FMA_FLAGS:-aarch64 default}"
if [ ! -x "$DEQP_DIR/modules/$MODULE/deqp-$MODULE" ] ||
   [ "$(cat "$DEQP_DIR/yakogl-fma-flags" 2>/dev/null)" != "$FMA_STAMP" ]; then
    mkdir -p "$BASE"
    rm -f "$DEQP_DIR/yakogl-fma-flags"
    cmake -S "$CTS" -B "$DEQP_DIR" -G Ninja -DCMAKE_BUILD_TYPE=Release ${FMA_ARGS[@]+"${FMA_ARGS[@]}"} \
        -DDEQP_TARGET=yakogl -DSELECTED_BUILD_TARGETS=deqp-$MODULE > "$DEQP_DIR-build.log" 2>&1 ||
        { tail -20 "$DEQP_DIR-build.log"; exit 1; }
    cmake --build "$DEQP_DIR" -- -j"$(nproc)" >> "$DEQP_DIR-build.log" 2>&1 ||
        { tail -20 "$DEQP_DIR-build.log"; exit 1; }
    echo "$FMA_STAMP" > "$DEQP_DIR/yakogl-fma-flags"
fi

# 2. The library: linux OSAL, the chosen GPU's back end, the online compiler.
mkdir -p "$BASE"
cmake -S "$REPO" -B "$LIB" -DYAKOGL_OSAL=linux -DYAKOGL_GPU="$GPU" \
    -DYAKOGL_SHADERC=online -DYAKOGL_REPORT_ES2=$REPORT_ES2 -DYAKOGL_SHARED=ON ${MSAA_ARGS[@]+"${MSAA_ARGS[@]}"} ${LIB_ARGS[@]+"${LIB_ARGS[@]}"} > "$LIB-build.log" 2>&1 ||
    { tail -20 "$LIB-build.log"; exit 1; }
cmake --build "$LIB" -j"$(nproc)" >> "$LIB-build.log" 2>&1 ||
    { tail -20 "$LIB-build.log"; exit 1; }
[ -e "$LIB/libGLESv2.so.2" ] || { echo "host-deqp-run: no libGLESv2.so.2 in $LIB" >&2; exit 1; }
[ -z "${BUILD_ONLY:-}" ] || { echo "host-deqp-run: built $DEQP_DIR/modules/$MODULE/deqp-$MODULE and $LIB"; exit 0; }

# 3. The case list, in fresh-process chunks.
rm -rf "$OUT"
write_case_list "$OUT"
asked=$(wc -l < "$OUT/all.txt")
echo "host-deqp-run: case list from ${LIST_SRC:-$MUSTPASS}"
if [ "$MODULE" = gles3 ] && [ "$LIST_SRC" != android ] &&
   ls "$CTS"/android/cts/main/gles3-main-*.txt > /dev/null 2>&1; then
    cat "$CTS"/android/cts/main/gles3-main-*.txt | tr -d '\r' | awk 'NF && !seen[$0]++' > "$OUT/android.txt"
    grep -vxFf "$OUT/android.txt" "$OUT/all.txt" > "$OUT/list-only.txt" || true
    echo "host-deqp-run: $(wc -l < "$OUT/list-only.txt") of the $asked cases are not in the checkout's android lists (aosp_mustpass only; $OUT/list-only.txt)"
fi
[ "$asked" -gt 0 ] || { echo "host-deqp-run: no case matches '$FILTER'" >&2; exit 1; }
(cd "$OUT" && split -l "$CHUNK" -d -a 3 all.txt c_)
echo "$COMMIT $GPU $MODULE${NATIVE_3D:+ native-3d=$NATIVE_3D}${MSAA_ARGS[*]:+ ${MSAA_ARGS[*]}}${LIB_ARGS[*]:+ lib-cmake-args=${LIB_ARGS[*]}}" > "$OUT/commit"

# A chunk whose process stops early (a crash, the timeout, a ResourceError --
# which ends dEQP's whole run -- or a die() in a group's init) goes on in a
# fresh process with the cases no process of it has begun, logged to
# c_NNN.r<k>.qpa. A process that begins none of them is stopped by the first
# one before it begins (lifetime.*'s init dies with no case open): that case
# goes to c_NNN.skipped, never began, and the rest run. Bounded: every
# process either begins a case or skips one.
run_chunk() {
    local c=$1 list=$1 log=$1.qpa k=0 left rest
    left=$(wc -l < "$c")
    : > "$c.out"
    while :; do
        (cd "$DEQP_DIR/modules/$MODULE" &&
         LD_LIBRARY_PATH="$LIB" timeout "$CHUNK_TIMEOUT" ./deqp-$MODULE --deqp-caselist-file="$list" \
            --deqp-log-filename="$log" --deqp-log-shader-sources=enable --deqp-log-images=disable \
            --deqp-surface-type=pbuffer --deqp-surface-width="$SURFACE" --deqp-surface-height="$SURFACE" >> "$c.out" 2>&1)
        echo "exit=$?" >> "$c.out"
        # (Not awk's FNR==NR: with nothing begun yet its first input is empty
        # and the whole list would read as begun.)
        grep -vxF -f <(cat "$c".qpa "$c".r*.qpa 2>/dev/null | sed -n 's/^#beginTestCaseResult //p'
                       cat "$c.skipped" 2>/dev/null) "$c" > "$c.rest" || true
        rest=$(wc -l < "$c.rest")
        if [ "$rest" -gt 0 ] && [ "$rest" -eq "$left" ]; then
            head -1 "$c.rest" >> "$c.skipped"
            sed -i 1d "$c.rest"
            rest=$((rest - 1))
        fi
        [ "$rest" -gt 0 ] || break
        left=$rest k=$((k + 1)) list=$c.rest log=$c.r$k.qpa
    done
    rm -f "$c.rest"
}
export -f run_chunk
export BASE LIB DEQP_DIR MODULE SURFACE CHUNK_TIMEOUT
ls "$OUT"/c_??? | xargs -P "$JOBS" -I{} bash -c 'run_chunk "$(realpath {})"' 2>/dev/null || true

fi

# 4. What happened, and the refusals by reason.
asked=$(wc -l < "$OUT/all.txt")
begun=$(cat "$OUT"/c_*.qpa 2>/dev/null | grep -c '^#beginTestCaseResult' || true)
echo "host-deqp-run: $begun of $asked cases began; process exits (a resumed chunk has several):"
grep -h '^exit=' "$OUT"/c_*.out | sort | uniq -c
grep -h -A1 'panic' "$OUT"/c_*.out 2>/dev/null | grep panicked | sort | uniq -c || true
# Every chunk that needed more than one process or lost cases: each process's
# exit and where it stopped -- "in X" for a case that began and has no end
# (a crash or the timeout), "after X" for one that ended (a ResourceError
# ends dEQP's run there; so does die() in the next group's init) -- and the
# cases skipped because they stopped every process before they began. Exit 1
# alone is dEQP's "not every case passed".
for c in "$OUT"/c_???; do
    # Runs of the same exit or stop are folded: "137 x56".
    exits=$(sed -n 's/^exit=//p' "$c.out" | uniq -c | awk '{print ($1 > 1 ? $2 " x" $1 : $2)}' | paste -sd,)
    listed=$(wc -l < "$c")
    began=$(cat "$c".qpa "$c".r*.qpa 2>/dev/null | grep -c '^#beginTestCaseResult' || true)
    case "$exits" in 0|1) [ "${began:-0}" -eq "$listed" ] && continue ;; esac
    stops=$(for q in $(ls "$c".qpa "$c".r*.qpa 2>/dev/null | sort -V); do
        awk '/^#beginTestCaseResult/{n=$2; open=1} /^#endTestCaseResult|^#terminateTestCaseResult/{open=0}
             END{print (n == "" ? "before any case" : (open ? "in " : "after ") n)}' "$q"
    done | uniq -c | awk '{n = $1; sub(/^ *[0-9]+ /, ""); print (n > 1 ? $0 " x" n : $0)}' |
        paste -sd';' | sed 's/;/; /g' || true)
    skipped=$(cat "$c.skipped" 2>/dev/null | wc -l || true)
    echo "host-deqp-run: chunk $(basename "$c"): exits $exits; ${began:-0} of $listed began; stopped: $stops; never began: $skipped$( [ "$skipped" -gt 0 ] && echo " ($(head -1 "$c.skipped") ..)")"
done | tee "$OUT/aborted.txt"
python3 "$HERE/cts-refusals.py" --cases 2 "$OUT"
# The per-group table, the failures by message and every failing case, kept
# beside the logs (HOST-ONLY: a render verdict in them means nothing).
CTS="$CTS" python3 "$HERE/cts-summary.py" --mustpass "$OUT/all.txt" --by-group 3 \
    --by-message 100000 --list-failures 0 --failures-file "$OUT/failures.tsv" \
    "$OUT" > "$OUT/summary.txt" 2>&1 || true
echo "host-deqp-run: groups, failures by message: $OUT/summary.txt"
echo "host-deqp-run: results in $OUT (HOST-ONLY: never quote a render verdict from them)"
[ -z "${COMPARE:-}" ] || compare_runs "$COMPARE" "$OUT"
