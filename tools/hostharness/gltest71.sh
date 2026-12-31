#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gl_test's next Pi 5 case set on the host, through the V3D 7.1 table
# (gpu-v3d71): builds the host harness's gltest program (gltest.c and
# driver/tools/pvrlab/gl_test.c, neither changed) against a gpu-v3d71 library
# and runs each case alone, as the board's list would walk it. Fails unless
# every case gives the verdict listed in CASES below; a case that must be
# refused is expected under its refusal name (the line the table logs) and a
# plain PASS fails it, so a lifted refusal is noticed.
#
# tools/hostharness/run.sh does not build gl_test for a V3D library (its V3D
# arm is the Zephyr image's); this script does that build for gpu-v3d71 with
# the Linux OSAL's host model of the carve-out.
#
# gate-row: row: tools   hostharness gltest71.sh (Pi 5 gl_test cases through the 7.1 table)
# gate-row: run: no_board_env tools/hostharness/gltest71.sh
#
# usage: gltest71.sh [out dir]      (default: a fresh directory under $TMPDIR)
# environment: GLTEST71_REUSE=1 keeps an existing out dir's build;
#              CARGO_TOOLCHAIN (default: the default toolchain, as the gate's
#              cargo rows use it; the build needs no sanitizer).
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
DRV="$ROOT/driver"

# The case set and what each must give, as data: <case> <verdict> [refusal name].
# Verdict is what gl_test prints after the case name: PASS, FAIL or SKIP; a
# refusal is `REFUSED` followed by the table's log text that must appear in
# the case's output; NOVERDICT expects that the case prints no verdict line
# (any other case without one is reported and fails). Cases 59 and 67 (read-lost stencil) are drawn since
# lift59, so they are listed as PASS; a refusal returns here by editing the row.
CASES='
5   PASS
58  PASS
59  PASS
66  PASS
67  PASS
102 PASS
8   PASS
9   PASS
10  PASS
47  PASS
269 PASS
'

die() { echo "gltest71.sh: $*" >&2; exit 1; }

out="${1:-}"
if [ -z "$out" ]; then out="$(mktemp -d "${TMPDIR:-/tmp}/gltest71.XXXXXX")"; fi
mkdir -p "$out"/{obj,lib,gen,bin,logs}
out="$(cd "$out" && pwd)"

build() {
  local features=osal-linux,gpu-v3d,gpu-v3d71,shaderc-online,test-knobs,gl-test-runner tc=()
  [ -n "${CARGO_TOOLCHAIN:-}" ] && tc=("+$CARGO_TOOLCHAIN")
  cargo "${tc[@]}" build --manifest-path "$ROOT/Cargo.toml" --target-dir "$out/cargo" -p yakogl-capi \
    --no-default-features --features "$features" --profile dev-lto 2> "$out/cargo.log" \
    || { tail -20 "$out/cargo.log"; die "cargo build failed"; }
  cp "$out/cargo/dev-lto/libyakogl_capi.a" "$out/lib/libyakogl.a"
  chmod u+w "$out/lib/libyakogl.a"

  local m="$ROOT/third_party/mesa-26.2.1"
  local inc=(-I"$ROOT/include" -I"$ROOT/src" -I"$ROOT/src/osal" -I"$ROOT/src/pvr" -I"$DRV/src"
             -I"$ROOT/src/v3d" -I"$DRV/src/v3d" -I"$DRV/src/v3d/generated" -I"$ROOT/tools/v3d"
             -I"$m/src/broadcom" -I"$m/src" -I"$m/include")
  local cflags=(-g -O1 -std=gnu11 -DYAKOGL_OSAL_LINUX -DYAKOGL_GPU_V3D -DYAKOGL_GPU_V3D71)
  # the 7.1 builder and the frame builder at V3D_CL_VER=71; the 4.2 builder,
  # texture layout and tiling stay at 42 for what the host OSAL references
  # (CMakeLists.txt's v3d71 arm lists the same)
  local f o objs=()
  for f in "$ROOT/src/osal/linux.c" "$DRV/src/v3d/v3d_job.c" "$DRV/src/v3d/v3d_tex.c" "$DRV/src/v3d/v3d_tiling_mesa.c" \
           "$ROOT/src/v3d/ffi_layout_check.c" "$ROOT/src/abi_layout_check.c" \
           "$DRV/src/v3d/v3d_frame.c" "$DRV/src/v3d/v3d_job71.c" "$DRV/src/v3d/v3d_tex71.c" "$DRV/src/v3d/v3d_tfu71.c" "$ROOT/src/v3d/ffi71_layout_check.c" \
           "$ROOT/capi/eh_personality.c"; do
    local def=()
    case "$f" in */v3d_frame.c|*/v3d_job71.c|*/ffi71_layout_check.c) def=(-DV3D_CL_VER=71) ;; esac
    o="$out/obj/lib-$(basename "${f%.c}").o"
    local eh=""
    [ "$(basename "$f")" = eh_personality.c ] && eh="-DYAKOGL_EH_PERSONALITY=$(nm -u "$out/lib/libyakogl.a" 2>/dev/null |
      awk '$NF ~ /^(_R[0-9A-Za-z_]*)?rust_eh_personality$/ { print $NF }' | sort -u | head -1)"
    gcc "${cflags[@]}" "${def[@]}" ${eh:+"$eh"} "${inc[@]}" -c "$f" -o "$o" 2>> "$out/cc.log" \
      || { tail -30 "$out/cc.log"; die "compiling $f failed"; }
    objs+=("$o")
  done
  ar qs "$out/lib/libyakogl.a" "${objs[@]}"

  # What gl_test.c's V3D arm takes from the Zephyr image and the host does
  # not have: four symbols (the OSAL's init argument, the allocator's
  # counter, its bin-overflow count, k_msleep) and their declarations, which
  # a 7.1 build of gl_test.c does not get from zephyr_v3d.h. The 7.1 TFU
  # entry is linux.c's own, so it is not stubbed.
  cat > "$out/gen/pre.h" <<'H'
#include <stdint.h>
void osal_v3d_mem_used(uint32_t *used, uint32_t *high, uint32_t *total);
void k_msleep(int ms);
H
  cat > "$out/gen/stubs.c" <<'C'
#include <stdint.h>
void *gl_test_v3d_osal_arg(void) { return 0; }
uint32_t osal_v3d_bin_oom_jobs(void) { return 0; }
void osal_v3d_mem_used(uint32_t *u, uint32_t *h, uint32_t *t) { if (u) *u = 0; if (h) *h = 0; if (t) *t = 0; }
void k_msleep(int ms) { (void)ms; }
C

  # gltest.c takes the recording OSAL (rec.c) and the call interposer only
  # for the PowerVR and 4.2 heaps; the 7.1 table allocates with its own heap
  # label, which rec.c refuses, so this build runs on linux.c's host model
  # of the carve-out (the library's own OSAL, YAKOGL_V3D_* from the Pi 5
  # image's conf) and the two functions gltest.c calls of rec.c do nothing.
  cat >> "$out/gen/stubs.c" <<'C'
void hh_install(void) {}
unsigned hh_errors(void) { return 0; }
C
  gcc -c "$out/gen/stubs.c" -o "$out/obj/stubs.o"
  local hflags=(-g -O1 -std=gnu11 -DYAKOGL_OSAL_LINUX -DYAKOGL_GPU_V3D -DYAKOGL_TEST_KNOBS=1 -DGL_TEST_ES100
                -DPVR_HEAP_GENERAL=GLES_HEAP_DATA -I"$HERE" -I"$HERE/shim" "${inc[@]}" -I"$DRV/tools/pvrlab")
  : > "$out/hcc.log"
  gcc "${hflags[@]}" -Wall -c "$HERE/gltest.c" -o "$out/obj/gltest.o" 2>> "$out/hcc.log" || { tail -30 "$out/hcc.log"; die "gltest.c failed"; }
  # gl_test.c is the board image's file: its Zephyr branch, the V3D 7.1 arm
  # No GPU runs the recorded jobs, so the tiles hold nothing: the pixel
  # checks (every one goes through gl_test_check) report and pass, as run.sh's
  # copy does for the other GPUs. A case's verdict here is whether the table
  # took its calls (no refusal, no GL error, the case's own call checks).
  python3 - "$DRV/tools/pvrlab/gl_test.c" "$out/gen/gl_test_host.c" <<'PY'
import sys
s = open(sys.argv[1]).read()
i = s.index("static bool gl_test_check(")
j = s.index("return ok;", i)
open(sys.argv[2], "w").write("#include <errno.h>\n" + s[:j] + "(void)ok; return true;" + s[j + len("return ok;"):])
PY
  gcc "${hflags[@]}" -w -Wno-error=incompatible-pointer-types -include "$out/gen/pre.h" -I"$DRV/tools/pvrlab" \
      -DCONFIG_YAKOGL_GPU_V3D -DCONFIG_YAKOGL_GPU_V3D71 -c "$out/gen/gl_test_host.c" -o "$out/obj/gl_test.o" 2>> "$out/hcc.log" \
    || { tail -30 "$out/hcc.log"; die "gl_test.c does not build for gpu-v3d71"; }
  gcc -o "$out/bin/gltest" "$out/obj/gltest.o" "$out/obj/gl_test.o" "$out/obj/stubs.o" \
      "$out/lib/libyakogl.a" -lm -lpthread -ldl 2>> "$out/hcc.log" || { tail -30 "$out/hcc.log"; die "link gltest failed"; }
}

if [ "${GLTEST71_REUSE:-}" = 1 ] && [ -x "$out/bin/gltest" ]; then :; else build; fi

# the Pi 5 image's V3D settings (CONFIG_YAKOGL_V3D_<NAME>=y|n|N becomes
# YAKOGL_V3D_<NAME>=1|0|N for linux.c), the environment's value winning
while IFS='=' read -r name value; do
  name="${name#CONFIG_}"
  case "$value" in y) value=1 ;; n) value=0 ;; esac
  [ -n "${!name+x}" ] || export "$name=$value"
done < <(grep -E '^CONFIG_YAKOGL_V3D_[A-Z0-9_]+=' "$DRV/samples/zephyr/gl_test/boards/rpi_5.conf")

# A case's detail lines that a pixel check would have failed: this build
# neutralises gl_test_check, so they print but cannot change the verdict.
# Listed after the case's own line, verdict and exit status untouched.
note_unchecked() {
  local c="$1" got="$2" lines
  lines="$(grep -E 'FAIL|differ' "$log" | grep -vE "gl_test: case $c [^:]*: [A-Z]+( \\([^)]*\\))?\\s*$" || true)"
  [ -n "$lines" ] || return 0
  echo "case $c: ${got:-no verdict} on host; pixel-check lines unchecked on host (gl_test_check is neutralised):"
  head -8 <<< "$lines" | sed 's/^/    /'
  local n; n="$(wc -l <<< "$lines")"
  [ "$n" -le 8 ] || echo "    ... and $((n - 8)) more in $log"
}

fail=0
while read -r c verdict why; do
  [ -n "$c" ] || continue
  log="$out/logs/case$c.log"
  rc=0
  (cd "$out/logs" && HH_SHADERS="$ROOT/tools/shaders" timeout "${HH_TIMEOUT:-600}" \
     "$out/bin/gltest" "$c" 0) > "$log" 2>&1 || rc=$?
  got="$(grep -o "gl_test: case $c [^:]*: [A-Z]*\( ([^)]*)\)\?" "$log" | tail -1 | sed 's/^[^:]*: case [0-9]* [^:]*: //' || true)"
  # a case may print no verdict line (a meta case, a "no case" vendor case, a
  # case skipped by name): report it, count it failed unless the row says
  # NOVERDICT, and go on
  if [ -z "$got" ]; then
    if [ "$verdict" = NOVERDICT ]; then echo "case $c: no verdict line (rc=$rc), as expected"
    else echo "case $c: no verdict line (rc=$rc)"; fail=1; fi
    note_unchecked "$c" ""
    continue
  fi
  if [ "$verdict" = REFUSED ]; then
    if [ "$got" = FAIL ] && grep -qF -- "$why" "$log"; then
      echo "case $c: REFUSED ($why)"
    else echo "case $c: expected REFUSED ($why), got $got"; fail=1; fi
  elif [ "$got" = "$verdict" ] && grep -qE 'yakogl/v3d71: (draw refused|.*was not recorded)' "$log"; then
    echo "case $c: $got, but the table logged a refusal: $(grep -E 'yakogl/v3d71: (draw refused|.*was not recorded)' "$log" | head -1)"; fail=1
  elif [ "$got" = "$verdict" ]; then
    echo "case $c: $got"
  else
    echo "case $c: expected $verdict, got $got"; fail=1
  fi
  note_unchecked "$c" "$got"
done <<< "$CASES"
[ $fail = 0 ] && echo "gltest71: every case gave its expected verdict" || echo "gltest71: FAILED (logs in $out/logs)" >&2
exit $fail
