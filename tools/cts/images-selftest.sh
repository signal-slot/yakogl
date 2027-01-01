#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/images-selftest.sh
#
# Host-only checks of tools/cts/am62p-deqp-images.sh and imx8mp-gltest-build.sh,
# the defects the round-1 board sessions found in them, and of
# tools/cts/pi4-deqp-images.sh (section 7: the gles2 path as it was, the
# gles3 path's arguments, the stage 1 check). No board, no Zephyr, no network:
# the scripts run from a scratch copy of the repository layout with a fake
# `west` that writes a zephyr.bin and a .config (it fails for a filter that
# contains "FAILME", and writes no image for one that contains "NOIMAGE"), and
# a fake `cmake` / `ninja` pair for the Pi 4 builder that records the cmake
# arguments it was given. The fake west runs under a fake python (its "#!"
# line): the interpreter deqp-tree-images.sh hands cmake as WEST_PYTHON. The
# fake python reports the modules named in FAKE_PY_MISSING as missing.
# gate-row: row: tools   images-selftest.sh (the image builders against a fake west)
# gate-row: run: selftest_row tools/cts/images-selftest.sh
set -u

# Hermetic: nothing the host exports reaches the scripts under test. Each
# check passes the variables it means to pass. (A worker's DEQP_STAGE1 changed
# imx8mp-deqp-build.sh's -DDEQP_SRC; a locale it lacks prints a warning into
# every captured output.)
unset BOARD BOARD_UART DEQP_MODULE DEQP_STAGE1 DEQP_STAGE1_GLES3 DEQP_WORK \
    DRYRUN GLMARK2_SRC GLSL2USC_CACHE GLSL2USC_KEEP GLSL2USC_NEW_REFERENCE \
    GLSL2USC_OPT GLSL2USC_OUT GLSL2USC_UNROLL HAL_NXP_DIR IMX8MP_BOARD \
    IMX8MP_CONSOLE IMX8MP_IMG_OUT IMX8MP_OUT MESA_PAN_TREE MESA_V3D_TREE \
    PCO_SHC PVR_FW_BLOB STAGE_FAKE TREE_IMAGE TREE_ROWS WDOG_SELF_ARM \
    WEST_LOG WEST_VENV YAKOGL_DIR ZEPHYR_BASE ZEPHYR_EXTRA_MODULES \
    ZEPHYR_MODULES ZEPHYR_SDK ZEPHYR_SDK_INSTALL_DIR ZEPHYR_TOOLCHAIN_VARIANT \
    ZEPHYR_VENV ZEPHYR_WORKSPACE ZEPHYR_WS LANGUAGE LC_CTYPE LC_MESSAGES GIT_DIR GIT_WORK_TREE GIT_TEMPLATE_DIR \
    FAKE_PY_MISSING
# what board-stage.sh and the Pi 4 builder read besides the above
unset BOARD_BOOT BOARD_HDMI_TIMINGS BOARD_HOST CTS CONNECTED_DEPS_DIR DEQP_WORK_GLES3 \
    DEQP_PVR_NATIVE_3D DEQP_PVR_INSTANCE_DIVISOR YAKOGL_MSAA_FBO GLES3_WORK RUSTUP_TOOLCHAIN BOARD_STAGE_SOURCE_ONLY
export LANG=C LC_ALL=C
# git: the host's ~/.gitconfig (commit.gpgsign, hooks, templates, safe.directory) must not reach the
# scratch repository; HOME is the scratch directory
export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null

HERE=$(cd "$(dirname "$0")" && pwd)
# Every check line must run (tools/selftest_checks.sh): ok, check and absent
# are the checks.
# shellcheck source=tools/selftest_checks.sh
. "$HERE/../selftest_checks.sh"
checks_sites ok check absent
fail=0
pass() { printf '  ok    %s\n' "$1"; }
ok()  { checks_ran; pass "$1"; }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }
# check NAME WANT GOT: GOT must contain WANT
check() { checks_ran; case "$3" in *"$2"*) pass "$1" ;; *) bad "$1: wanted '$2' in: $3" ;; esac; }
# absent NAME NOT GOT: GOT must not contain NOT
absent() { checks_ran; case "$3" in *"$2"*) bad "$1: found '$2' in: $3" ;; *) pass "$1" ;; esac; }

T=$(mktemp -d "${TMPDIR:-/tmp}/images-selftest.XXXXXX") || exit 2
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/home" && export HOME=$T/home
R=$T/repo
mkdir -p "$R/tools/cts" "$R/driver/src/fw" "$R/driver/samples/zephyr/deqp" \
    "$R/driver/samples/zephyr/gl_test" "$T/bin" "$T/ws/zephyr" \
    "$T/ws/modules/fs/fatfs" "$T/work/cts" "$T/work/build/modules/gles2" "$T/venv/bin"
cp "$HERE/am62p-deqp-images.sh" "$HERE/imx8mp-gltest-build.sh" "$HERE/imx8mp-deqp-build.sh" "$HERE/imx8mp-env.sh" \
    "$HERE/zephyr-modules.sh" "$HERE/pi4-deqp-images.sh" "$HERE/pi5-deqp-images.sh" "$HERE/t6-deqp-images.sh" "$HERE/imx95-deqp-images.sh" "$HERE/ok3572-deqp-images.sh" "$HERE/deqp-tree-images.sh" "$R/tools/cts/"
# t6-deqp-images.sh writes each row into the one image's case slot with
# mp2-deqp-slot.py, and reads the slot's room from the board's conf
cp "$HERE/mp2-deqp-slot.py" "$R/tools/cts/"
mkdir -p "$R/driver/samples/zephyr/deqp/boards"
cp "$HERE/../../driver/samples/zephyr/deqp/boards/nanopc_t6.conf" "$R/driver/samples/zephyr/deqp/boards/"
# ok3572-deqp-images.sh does the same with boards/ok3572_c.conf
cp "$HERE/../../driver/samples/zephyr/deqp/boards/ok3572_c.conf" "$R/driver/samples/zephyr/deqp/boards/"
# the fake conformance check passes, and appends its arguments to $CHECK_LOG
# when that is set (section 7 reads which flags the Pi 4 builder gave it)
printf 'import os, sys\nwith open(os.environ.get("CHECK_LOG", os.devnull), "a") as f:\n    f.write(" ".join(sys.argv[1:]) + "\\n")\nsys.exit(0)\n' \
    > "$R/tools/cts/check-deqp-images.py"
: > "$R/driver/src/fw/pvr_fw_blob.h"
: > "$T/work/build/modules/gles2/libdeqp-gles2-package.a"
cat > "$T/bin/west" <<'EOF'
#!/bin/bash
# fake west: "list" prints nothing; "build" honours -d DIR and the filter in CONFIG_DEQP_CASE;
# the .config carries CONFIG_YAKOGL_MSAA_FBO=y when the last -D of it is y (NOMSAA in the
# filter: a Kconfig dependency that drops it)
[ "$1" = list ] && exit 0
args="$*"
while [ $# -gt 0 ]; do [ "$1" = -d ] && { d=$2; break; }; shift; done
mkdir -p "$d/zephyr"
case "$args" in *FAILME*) echo "fake west: failing" >&2; exit 1 ;; esac
case "$args" in *NOIMAGE*) exit 0 ;; esac
echo "$args" > "$d/zephyr/zephyr.bin"
echo "${ZEPHYR_BASE:-}" > "$d/zephyr/zephyr_base"
msaa=$(printf '%s\n' "$args" | grep -o 'CONFIG_YAKOGL_MSAA_FBO=[yn]' | tail -n 1)
case "$msaa:$args" in
*=y:*NOMSAA*) : > "$d/zephyr/.config" ;;
*=y:*) echo CONFIG_YAKOGL_MSAA_FBO=y > "$d/zephyr/.config" ;;
*) : > "$d/zephyr/.config" ;;
esac
EOF
# west's interpreter: a fake python (deqp-tree-images.sh reads it from the
# first line and checks its modules with -c)
mkdir -p "$T/fakepy"
cat > "$T/fakepy/python" <<'EOF'
#!/bin/bash
# fake python: -c CODE MOD... prints the MODs named in FAKE_PY_MISSING (the
# builder's module check); anything else runs the script with bash (west)
if [ "${1:-}" = -c ]; then
    shift 2; m=
    for x in "$@"; do case " ${FAKE_PY_MISSING:-} " in *" $x "*) m="$m $x" ;; esac; done
    echo "${m# }"; exit 0
fi
exec bash "$@"
EOF
chmod +x "$T/fakepy/python"
sed -i "1s|.*|#!$T/fakepy/python|" "$T/bin/west"
chmod +x "$T/bin/west"
cp "$T/bin/west" "$T/west.fake"   # section 6 removes it; section 7 puts it back
printf 'export PATH=%s:$PATH\n' "$T/bin" > "$T/venv/bin/activate"
S=$R/tools/cts/am62p-deqp-images.sh
# the caller's environment must not reach the scripts under test (the node sets WEST_VENV, a
# TREE_ROWS in the shell would select rows, a node's IMX8MP_OUT / DEQP_STAGE1_GLES3 would replace
# the stage 1 path the X2 checks expect, ...)
unset WEST_VENV TREE_ROWS DEQP_MODULE ZEPHYR_BASE CLUSTER_DIR DEQP_GL_CONFIG_NAME BOARD IMX8MP_BOARD \
    IMX8MP_OUT DEQP_STAGE1 DEQP_STAGE1_GLES3 DEQP_PVR_NATIVE_3D DEQP_PVR_INSTANCE_DIVISOR YAKOGL_MSAA_FBO \
    IMX8MP_CONSOLE WDOG_SELF_ARM DRYRUN ZEPHYR_MODULES MUSTPASS
export ZEPHYR_WS=$T/ws DEQP_WORK=$T/work PATH="$T/bin:$PATH"
git init -q "$R" 2>/dev/null

# a table of 4 unlabelled images, the last two failing and writing no image
printf 'dEQP-GLES2.a.*\ndEQP-GLES2.FAILME.*\n# comment\n\ndEQP-GLES2.c.*\n' > "$T/plain.txt"

echo
echo "== 1. --dry-run honours TREE_ROWS (rows count from 0)"
out=$(TREE_ROWS=1-2 "$S" --dry-run "$T/plain.txt" "$T/o" t 2>&1)
check "row 1 listed" "2 img2-t dEQP-GLES2.FAILME.*" "$out"
check "row 2 listed" "3 img3-t dEQP-GLES2.c.*" "$out"
absent "row 0 not listed" "img1-t" "$out"
out=$(TREE_ROWS=3- "$S" --dry-run "$T/plain.txt" "$T/o" t 2>&1); rc=$?
[ "$rc" = 2 ] && ok "open range 3- refused (rc 2)" || bad "TREE_ROWS=3-: rc=$rc: $out"
out=$(TREE_ROWS=x "$S" --dry-run "$T/plain.txt" "$T/o" t 2>&1); rc=$?
[ "$rc" = 2 ] && ok "bad TREE_ROWS refused (rc 2)" || bad "bad TREE_ROWS: rc=$rc: $out"

out=$(TREE_ROWS=0,x "$S" "$T/plain.txt" "$T/o0" t 2>&1); rc=$?
[ "$rc" = 2 ] && [ ! -e "$T/o0/img1-t" ] && ok "bad spec refused before image 1 is built" || bad "TREE_ROWS=0,x: rc=$rc: $out"

echo
echo "== 2. a failed image: exit 1 and the image named; the sweep stops there unless --keep-going"
# defects: bin=$(sha256sum missing | cut) under set -e -o pipefail killed the loop on the first
# failed build; an unlabelled last row left the loop with the status of a false test; and the
# script then exited 0 with images not built (#25311: 76 of 76 images failed, exit 0)
out=$("$S" "$T/plain.txt" "$T/o1" t 2>"$T/o1.err"); rc=$?
err=$(cat "$T/o1.err")
[ "$rc" = 1 ] && ok "rc 1" || bad "rc=$rc: $out"
check "image 1 built" "img1 rc=0 bin=" "$out"
check "image 2 failed, still reported" "img2 rc=1 bin=none" "$out"
check "image 3 after the failure: stopped" "img3 rc=stopped bin=none" "$out"
[ ! -e "$T/o1/img3-t" ] && ok "image 3 not built" || bad "image 3 built after the failure"
check "BUILD-EXIT printed" "BUILD-EXIT" "$out"
check "stderr counts the images not built" "am62p-deqp-images: 2 image(s) not built:" "$err"
check "stderr names the failed image and its log" "img2 img2-t rc=1 log $T/o1/img2-t.log" "$err"
check "stderr says where it stopped" "stopped at img2" "$err"
out=$("$S" --keep-going "$T/plain.txt" "$T/o1k" t 2>"$T/o1k.err"); rc=$?
err=$(cat "$T/o1k.err")
[ "$rc" = 1 ] && ok "--keep-going: rc 1 still" || bad "--keep-going: rc=$rc: $out"
check "--keep-going: image 3 built after the failure" "img3 rc=0 bin=" "$out"
check "--keep-going: stderr names image 2 only" "am62p-deqp-images: 1 image(s) not built:" "$err"
check "--keep-going: BUILD-EXIT printed" "BUILD-EXIT" "$out"
# every image failing (the shape of 2026-12-06: all 76 failed): rc 1, each named
printf 'dEQP-GLES2.FAILME.a\ndEQP-GLES2.FAILME.b\n' > "$T/allfail.txt"
out=$("$S" --keep-going "$T/allfail.txt" "$T/o1a" t 2>"$T/o1a.err"); rc=$?
[ "$rc" = 1 ] && check "every image failing: rc 1, both named" "2 image(s) not built" "$(cat "$T/o1a.err")" || bad "every image failing: rc=$rc: $out"
# west exits 0 without an image: not a built image
printf 'dEQP-GLES2.NOIMAGE.*\n' > "$T/noimg.txt"
out=$("$S" "$T/noimg.txt" "$T/o1n" t 2>/dev/null); rc=$?
[ "$rc" = 1 ] && check "west rc 0 without zephyr.bin: rc=no_image, exit 1" "img1 rc=no_image bin=none" "$out" || bad "no image: rc=$rc: $out"

echo
echo "== 3. TREE_ROWS builds only the named rows (resume)"
out=$(TREE_ROWS=2 "$S" "$T/plain.txt" "$T/o2" t 2>/dev/null); rc=$?
[ "$rc" = 0 ] && ok "rc 0" || bad "rc=$rc"
check "row 2 built" "img3 rc=0" "$out"
absent "row 0 not built" "img1" "$out"
[ ! -e "$T/o2/img1-t" ] && [ -d "$T/o2/img3-t" ] && ok "only img3-t exists" || bad "directories: $(ls "$T/o2")"

echo
echo "== 4. a labelled table writes <LABEL>.built, also for a failed or stopped image; exit 1"
printf '# image A1: x\ndEQP-GLES2.a.*\n# image B2: y (with DEQP_GL_CONFIG_NAME=rgba8888d24s8ms4)\ndEQP-GLES2.FAILME.*\n# image C3: z\ndEQP-GLES2.c.*\n' > "$T/lab.txt"
out=$("$S" "$T/lab.txt" "$T/o3" t 2>/dev/null); rc=$?
[ "$rc" = 1 ] && ok "rc 1" || bad "rc=$rc: $out"
check "A1.built" "A1 rc=0 sha256=" "$(cat "$T/o3/A1.built" 2>&1)"
check "B2.built" "B2 rc=1 sha256=none" "$(cat "$T/o3/B2.built" 2>&1)"
check "C3.built: stopped after B2 (a tree waiting for it goes on)" "C3 rc=stopped sha256=none" "$(cat "$T/o3/C3.built" 2>&1)"
# the MRT4 marker: -DCONFIG_PVR_DEQP_MRT4=y for the row that carries it, not for the others
printf '# image M1: x (with CONFIG_PVR_DEQP_MRT4=y)\ndEQP-GLES2.a.*\n# image M2: y\ndEQP-GLES2.c.*\n' > "$T/mrt4.txt"
out=$("$S" --dry-run "$T/mrt4.txt" "$T/o3m" t 2>&1)
check "dry-run shows MRT4 for M1" "1 M1 dEQP-GLES2.a.* [CONFIG_PVR_DEQP_MRT4=y]" "$out"
absent "dry-run: no MRT4 for M2" "M2 dEQP-GLES2.c.* [" "$out"
"$S" "$T/mrt4.txt" "$T/o3m" t >/dev/null 2>&1
check "M1 west gets MRT4" "-DCONFIG_PVR_DEQP_MRT4=y" "$(cat "$T/o3m/M1/zephyr/zephyr.bin" 2>&1)"
absent "M2 west has no MRT4" "CONFIG_PVR_DEQP_MRT4" "$(cat "$T/o3m/M2/zephyr/zephyr.bin" 2>&1)"

echo
echo "== 5. missing tools are named, not a cryptic failure mid-sweep"
mkdir "$T/nopy"
for t in awk cut sha256sum git dirname mkdir cat sed grep tr env bash west; do
    p=$(command -v "$t") && ln -s "$p" "$T/nopy/$t"
done
out=$(PATH="$T/nopy" "$S" "$T/plain.txt" "$T/o4" t 2>&1); rc=$?
[ "$rc" = 2 ] && ok "no python3: rc 2" || bad "no python3: rc=$rc: $out"
check "names python3" "python3 not on PATH" "$out"
mkdir "$T/nowest"
for t in awk cut sha256sum git dirname mkdir cat sed grep tr env bash python3; do
    p=$(command -v "$t") && ln -s "$p" "$T/nowest/$t"
done
out=$(PATH="$T/nowest" "$S" "$T/plain.txt" "$T/o5" t 2>&1); rc=$?
[ "$rc" = 2 ] && ok "no west: rc 2" || bad "no west: rc=$rc: $out"
check "names west" "west not on PATH" "$out"

echo
echo "== 6. imx8mp-gltest-build.sh"
G=$R/tools/cts/imx8mp-gltest-build.sh
export ZEPHYR_WS=$T/ws ZEPHYR_VENV=$T/venv ZEPHYR_SDK_INSTALL_DIR=$T/sdk IMX8MP_OUT=$T/imx
mkdir -p "$T/sdk"   # imx8mp-env.sh refuses an SDK directory that does not exist
out=$("$G" sweep1 96 2>&1); rc=$?
[ "$rc" = 0 ] && ok "build rc 0" || bad "rc=$rc: $out"
check "rc line" "rc=0" "$out"
check "first case passed on" "CONFIG_GC_GL_TEST_SWEEP_FIRST=96" "$(cat "$T/imx/sweep1/zephyr/zephyr.bin" 2>&1)"
# defect: without the self-arm flag board.sh refuses the image (rc=3), imx8mp-plan1.md Step 3
check "WDOG self-arm flag passed on" "-DCONFIG_GC_BOARD_WDOG_SELF_ARM=y" "$(cat "$T/imx/sweep1/zephyr/zephyr.bin" 2>&1)"
out=$("$G" ../x 96 2>&1); rc=$?
[ "$rc" = 2 ] && ok "path in <name> refused" || bad "path in name: rc=$rc: $out"
out=$("$G" n1 9x 2>&1); rc=$?
[ "$rc" = 2 ] && ok "non-numeric <first case> refused" || bad "first case: rc=$rc: $out"
out=$("$G" n2 96 -DFAILME 2>&1); rc=$?
[ "$rc" = 1 ] && ok "failed build: rc 1" || bad "failed build: rc=$rc: $out"
check "failed build reported" "rc=1" "$out"
out=$("$G" n3 96 -DNOIMAGE 2>&1); rc=$?
[ "$rc" = 1 ] && ok "build without image: rc 1" || bad "no image: rc=$rc: $out"
check "no_image reported" "rc=no_image" "$out"
# a ZEPHYR_BASE preset for another workspace is replaced by the selected workspace's zephyr/, with one line
mkdir -p "$T/other/zephyr"
out=$(ZEPHYR_BASE=$T/other/zephyr "$G" zb1 96 2>&1); rc=$?
[ "$rc" = 0 ] && ok "bogus ZEPHYR_BASE: build rc 0" || bad "bogus ZEPHYR_BASE: rc=$rc: $out"
check "bogus ZEPHYR_BASE: west got the workspace's zephyr" "$(cd "$T/ws/zephyr" && pwd -P)" "$(cat "$T/imx/zb1/zephyr/zephyr_base" 2>&1)"
check "bogus ZEPHYR_BASE: the override is said" "preset ZEPHYR_BASE=$T/other/zephyr is not in ZEPHYR_WS" "$out"
out=$(ZEPHYR_BASE=$T/nonexistent "$G" zb2 96 2>&1)
check "missing ZEPHYR_BASE dir: the override is said" "preset ZEPHYR_BASE=$T/nonexistent" "$out"
out=$(ZEPHYR_BASE=$T/ws/zephyr "$G" zb3 96 2>&1)
absent "matching ZEPHYR_BASE: silent" "preset ZEPHYR_BASE" "$out"
out=$(ZEPHYR_WS=$T/nows "$G" zb4 96 2>&1); rc=$?
[ "$rc" = 2 ] && ok "workspace without zephyr/: rc 2" || bad "no zephyr dir: rc=$rc: $out"
# the old name alone still selects the workspace
out=$(env -u ZEPHYR_WS ZEPHYR_WORKSPACE=$T/ws "$G" old1 96 2>&1); rc=$?
[ "$rc" = 0 ] && ok "only ZEPHYR_WORKSPACE: build rc 0" || bad "only ZEPHYR_WORKSPACE: rc=$rc: $out"
check "only ZEPHYR_WORKSPACE: west got the workspace's zephyr" "$(cd "$T/ws/zephyr" && pwd -P)" "$(cat "$T/imx/old1/zephyr/zephyr_base" 2>&1)"
# the Armadillo-X2: IMX8MP_BOARD=x2 selects its Zephyr board and its own output directory; unset, the Verdin
V=verdin_imx8mp/mimx8ml8/a53 X=armadillo_x2/mimx8ml8/a53
D=$R/tools/cts/imx8mp-deqp-build.sh
out=$(DRYRUN=1 IMX8MP_OUT=/o "$G" s1 96 2>&1)
check "Verdin dry run: the Verdin board" "-b $V -d /o/s1 " "$out"
check "Verdin dry run: the watchdog" "-DCONFIG_GC_BOARD_WDOG_SELF_ARM=y" "$out"
out=$(DRYRUN=1 IMX8MP_BOARD=x2 IMX8MP_OUT=/o "$G" s1 96 2>&1); rc=$?
[ "$rc" = 0 ] && ok "X2 gl_test dry run rc 0" || bad "X2 gl_test dry run: rc=$rc: $out"
check "X2 gl_test: the board" "-b $X -d /o/x2/s1 " "$out"
check "X2 gl_test: the watchdog" "CONFIG_GC_BOARD_WDOG_SELF_ARM=y" "$out"
check "X2 gl_test: sweep first case" "CONFIG_GC_GL_TEST_SWEEP_FIRST=96" "$out"
absent "X2 gl_test: not the Verdin" "$V" "$out"
out=$(DRYRUN=1 IMX8MP_BOARD=x2 WDOG_SELF_ARM=0 IMX8MP_OUT=/o "$G" s1 96 2>&1)
absent "X2 gl_test: WDOG_SELF_ARM=0 drops the watchdog" "WDOG_SELF_ARM" "$out"
out=$(DRYRUN=1 IMX8MP_BOARD=x2 BOARD=other/b IMX8MP_OUT=/o "$G" s1 96 2>&1)
check "X2 gl_test: an explicit BOARD wins" "-b other/b -d /o/x2/s1 " "$out"
out=$(IMX8MP_BOARD=foo "$G" s1 96 2>&1); rc=$?
[ "$rc" = 2 ] && ok "IMX8MP_BOARD=foo refused (rc 2)" || bad "IMX8MP_BOARD=foo: rc=$rc: $out"
check "IMX8MP_BOARD=foo named" "IMX8MP_BOARD must be empty or x2" "$out"
out=$(IMX8MP_BOARD=x2 "$G" x2a 96 2>&1); rc=$?
[ "$rc" = 0 ] && ok "X2 gl_test builds into x2/ (rc 0)" || bad "X2 gl_test build: rc=$rc: $out"
check "X2 gl_test: image under x2/" "-b $X" "$(cat "$T/imx/x2/x2a/zephyr/zephyr.bin" 2>&1)"
[ ! -e "$T/imx/x2a" ] && ok "X2 gl_test: nothing beside the Verdin images" || bad "X2 image dir at the Verdin place"
out=$(DRYRUN=1 IMX8MP_BOARD=x2 IMX8MP_OUT=/o DEQP_STAGE1=/s "$D" d 'dEQP-GLES2.info.*' 2>&1); rc=$?
[ "$rc" = 0 ] && ok "X2 deqp GLES2 dry run rc 0" || bad "X2 deqp GLES2 dry run: rc=$rc: $out"
check "X2 deqp GLES2: the board" "-b $X -d /o/x2/d " "$out"
check "X2 deqp GLES2: the watchdog" "-DCONFIG_GC_BOARD_WDOG_SELF_ARM=y" "$out"
check "X2 deqp GLES2: the filter" "dEQP-GLES2.info" "$out"
out=$(DRYRUN=1 IMX8MP_BOARD=x2 IMX8MP_OUT=/o "$D" --gles3 d 'dEQP-GLES3.info.*' 2>&1); rc=$?
[ "$rc" = 0 ] && ok "X2 deqp GLES3 dry run rc 0" || bad "X2 deqp GLES3 dry run: rc=$rc: $out"
check "X2 deqp GLES3: the board" "-b $X -d /o/x2/d " "$out"
check "X2 deqp GLES3: the watchdog" "-DCONFIG_GC_BOARD_WDOG_SELF_ARM=y" "$out"
check "X2 deqp GLES3: the module" "-DDEQP_MODULE=gles3" "$out"
check "X2 deqp GLES3: stage 1 stays in IMX8MP_OUT" "-DDEQP_SRC=/o/deqp-stage1-gles3/cts" "$out"
out=$(DRYRUN=1 IMX8MP_BOARD=x2 IMX8MP_OUT=/o DEQP_STAGE1=/s "$D" d 'x' --table "$T/plain.txt" 2>&1)
check "X2 deqp table: the fragment under x2/" "/o/x2/d.table.conf" "$out"
[ ! -e /o/x2/d.table.conf ] && ok "dry run writes no table fragment" || bad "dry run wrote a fragment"
out=$(DRYRUN=1 IMX8MP_BOARD=x2 IMX8MP_CONSOLE=1 IMX8MP_OUT=/o DEQP_STAGE1=/s "$D" d 'x' 2>&1); rc=$?
[ "$rc" = 2 ] && ok "X2 deqp with the Verdin's UART3 console refused" || bad "X2 + IMX8MP_CONSOLE: rc=$rc: $out"
out=$(DRYRUN=1 IMX8MP_OUT=/o DEQP_STAGE1=/s "$D" d 'dEQP-GLES2.info.*' 2>&1)
check "Verdin deqp dry run: the Verdin board" "-b $V -d /o/d " "$out"
absent "Verdin deqp dry run: no watchdog option of its own" "WDOG_SELF_ARM" "$out"
out=$(DRYRUN=1 IMX8MP_OUT=/o "$D" --gles3 d 'dEQP-GLES3.info.*' 2>&1)
check "Verdin deqp GLES3 dry run: the Verdin board" "-b $V -d /o/d " "$out"
rm "$T/bin/west"
out=$(PATH="$T/nowest" "$G" n4 96 2>&1); rc=$?
[ "$rc" = 2 ] && ok "no west: rc 2" || bad "no west: rc=$rc: $out"
check "names west" "west not on PATH" "$out"

echo
echo "== 7. pi4-deqp-images.sh, t6-deqp-images.sh and imx95-deqp-images.sh: the gles2 path as it was, the gles3 path's arguments, the stage 1 check, the T6 and Verdin iMX95 arms"
# The Pi 4 builder runs cmake -GNinja and ninja itself (no west build). The
# fake cmake records its arguments in <B>/cmake.args and writes a build.ninja
# carrying V3D_BUILD, T6_DEQP_BUILD, VI95_DEQP_BUILD and OK3572_DEQP_BUILD (the .built line's build= field reads
# the board's own one); the fake ninja writes zephyr/zephyr.bin and
# zephyr/.config. The fake west (section 6 removed it) serves
# zephyr-modules.sh's `west list`.
P=$R/tools/cts/pi4-deqp-images.sh
cp "$T/west.fake" "$T/bin/west"; chmod +x "$T/bin/west"
cat > "$T/bin/cmake" <<'EOF'
#!/bin/bash
# fake cmake: honours -B DIR, records every argument, writes a build.ninja
while [ $# -gt 0 ]; do [ "$1" = -B ] && { d=$2; break; }; shift; done
mkdir -p "$d"
printf '%s\n' "$@" > "$d/cmake.args"
printf 'build zephyr/zephyr.elf: link\n  DEFINES = -DV3D_BUILD=\\"fake-1\\" -DT6_DEQP_BUILD=\\"fake-t6\\" -DVI95_DEQP_BUILD=\\"fake-vi95\\" -DOK3572_DEQP_BUILD=\\"fake-ok3572\\"\n' > "$d/build.ninja"
case "$*" in *FAILME*) echo "fake cmake: failing" >&2; exit 1 ;; esac
EOF
cat > "$T/bin/ninja" <<'EOF'
#!/bin/bash
# fake ninja: honours -C DIR, writes the image and its resolved .config
while [ $# -gt 0 ]; do [ "$1" = -C ] && { d=$2; break; }; shift; done
mkdir -p "$d/zephyr"
cp "$d/cmake.args" "$d/zephyr/zephyr.bin"
# a nanopc_t6 image carries the case slot (boards/nanopc_t6.conf), laid out as
# src/main.cpp lays it out: t6-deqp-images.sh writes each row's filter in it
# (an ok3572_c image too: ok3572-deqp-images.sh does the same)
if grep -qx -e -DBOARD=nanopc_t6 -e -DBOARD=ok3572_c "$d/cmake.args"; then
    python3 -I -c 'import struct, sys
open(sys.argv[1], "ab").write(struct.pack("<24sIiI", b"yakogl-deqp-case-slot/1\0", 4096, -1, 0) + bytes(4096) + b"end")' "$d/zephyr/zephyr.bin"
fi
# a Mali board's resolved .config has the shader NIR path, on by default
# (zephyr/Kconfig YAKOGL_MALI_SHADER_NIR, default y), off with old-walks.conf
if grep -qx -e -DBOARD=nanopc_t6 -e -DBOARD=ok3572_c -e -DBOARD=verdin_imx95/mimx9596/a55 "$d/cmake.args" &&
    ! grep -q -- '-DEXTRA_CONF_FILE=.*old-walks.conf' "$d/cmake.args"; then
    echo CONFIG_YAKOGL_MALI_SHADER_NIR=y > "$d/zephyr/.config"
else
    : > "$d/zephyr/.config"
fi
EOF
chmod +x "$T/bin/cmake" "$T/bin/ninja"
# a gles3 stage 1 beside the gles2 one ($T/work): each module its own WORK
mkdir -p "$T/work3/cts" "$T/work3/build/modules/gles3"
: > "$T/work3/build/modules/gles3/libdeqp-gles3-package.a"
GLES3_ARGS='-DDEQP_MODULE=gles3 -DCONFIG_DEQP_REPORT_ES2=n -DCONFIG_YAKOGL_REPORT_ES2=n'
printf '# image A1: x\ndEQP-GLES2.a.*\n# comment\n\n# image T5: y (with texture-2048.conf)\ndEQP-GLES2.t.*\n' > "$T/pi4-es2.txt"
printf '# image A1: x\ndEQP-GLES3.a.*,dEQP-GLES3.b.*\n# image S01: y\ndEQP-GLES3.s.*\n' > "$T/pi4-es3.txt"

# 7a. the dry runs need none of the environment, and the gles2 one adds nothing
out=$(env -u ZEPHYR_WS -u DEQP_WORK "$P" --dry-run "$T/pi4-es2.txt" "$T/p0" 2>&1); rc=$?
want=$(printf 'A1 dEQP-GLES2.a.*\nT5 dEQP-GLES2.t.* [-DEXTRA_CONF_FILE=texture-2048.conf]')
[ "$rc" = 0 ] && [ "$out" = "$want" ] && ok "gles2 dry run: rc 0, exactly the two lines, texture-2048.conf's argument on T5 only" \
    || bad "gles2 dry run: rc=$rc: $out"
out=$(env -u ZEPHYR_WS -u DEQP_WORK DEQP_MODULE=gles3 MSAA_FBO=0 "$P" --dry-run "$T/pi4-es3.txt" "$T/p0" 2>&1); rc=$?
want=$(printf 'A1 dEQP-GLES3.a.*,dEQP-GLES3.b.* [%s]\nS01 dEQP-GLES3.s.* [%s]' "$GLES3_ARGS" "$GLES3_ARGS")
[ "$rc" = 0 ] && [ "$out" = "$want" ] && ok "gles3 dry run: rc 0, every line carries [$GLES3_ARGS]" \
    || bad "gles3 dry run: rc=$rc: $out"
out=$(DEQP_MODULE=gles3 MSAA_FBO=0 "$P" --dry-run "$T/pi4-es3.txt" "$T/p0" S01 2>&1)
[ "$out" = "S01 dEQP-GLES3.s.* [$GLES3_ARGS]" ] && ok "gles3 dry run with a label lists that image only" || bad "gles3 dry run S01: $out"
out=$(DEQP_MODULE=gles4 "$P" --dry-run "$T/pi4-es3.txt" "$T/p0" 2>&1); rc=$?
[ "$rc" = 2 ] && ok "DEQP_MODULE=gles4 refused (rc 2)" || bad "DEQP_MODULE=gles4: rc=$rc: $out"
check "the refusal names the two modules" "DEQP_MODULE must be gles2 or gles3" "$out"
[ ! -e "$T/p0" ] && ok "the dry runs wrote nothing" || bad "a dry run wrote $T/p0"

# 7b. the repository's own tables: gles2 adds nothing, gles3 adds its three arguments to every image
out=$("$P" --dry-run "$HERE/pi4-full-tree.txt" "$T/p0" 2>&1); rc=$?
n=$(printf '%s\n' "$out" | grep -c .); m=$(grep -c '^# image ' "$HERE/pi4-full-tree.txt")
[ "$rc" = 0 ] && [ "$n" = "$m" ] && ok "pi4-full-tree.txt: one line per image ($n)" || bad "pi4-full-tree.txt: rc=$rc, $n lines for $m images"
absent "pi4-full-tree.txt: no DEQP_MODULE argument" "DEQP_MODULE" "$out"
absent "pi4-full-tree.txt: no REPORT_ES2 argument" "REPORT_ES2" "$out"
[ "$(printf '%s\n' "$out" | grep -c '\[-DEXTRA_CONF_FILE=texture-2048.conf\]$')" = 1 ] \
    && ok "pi4-full-tree.txt: texture-2048.conf's argument on one image" || bad "pi4-full-tree.txt: texture-2048.conf lines: $out"
out=$(DEQP_MODULE=gles3 MSAA_FBO=0 "$P" --dry-run "$HERE/pi4-gles3-tree.txt" "$T/p0" 2>&1); rc=$?
n=$(printf '%s\n' "$out" | grep -c .); m=$(grep -c '^# image ' "$HERE/pi4-gles3-tree.txt")
# the images whose '# image' line carries '(with texture-2048.conf)' (the
# 8_units labels, board-recipe-pi4.md section 6) add that conf after the three
k=$(printf '%s\n' "$out" | grep -c " dEQP-GLES3\..* \[$GLES3_ARGS\( -DEXTRA_CONF_FILE=texture-2048\.conf\)\{0,1\}\]$")
c=$(printf '%s\n' "$out" | grep -c " \[$GLES3_ARGS -DEXTRA_CONF_FILE=texture-2048\.conf\]$")
w=$(grep -c '^# image [A-Za-z0-9]*:.*(with texture-2048\.conf)' "$HERE/pi4-gles3-tree.txt")
[ "$rc" = 0 ] && [ "$n" = "$m" ] && [ "$k" = "$m" ] && [ "$c" = "$w" ] &&
    ok "pi4-gles3-tree.txt: one line per image ($n), each a GLES3 filter with [$GLES3_ARGS], texture-2048.conf on the $w marked" \
    || bad "pi4-gles3-tree.txt: rc=$rc, $n lines, $k with the gles3 arguments, $c with texture-2048.conf of $w marked, for $m images"

# 7c. the gles2 build: BOARD rpi_4b, the filter, no module argument, the ES 2.0 conformance check
out=$(CHECK_LOG=$T/check2.log "$P" "$T/pi4-es2.txt" "$T/p2" 2>/dev/null); rc=$?
[ "$rc" = 0 ] && ok "gles2 build: rc 0" || bad "gles2 build: rc=$rc: $out"
absent "gles2 build: no DEQP_MODULE header line" "DEQP_MODULE" "$out"
check "A1.built" "A1 rc=0 sha256=" "$(cat "$T/p2/A1.built" 2>&1)"
check "A1.built carries the image's V3D_BUILD" "build=fake-1" "$(cat "$T/p2/A1.built" 2>&1)"
a=$(cat "$T/p2/A1/cmake.args" 2>&1)
check "gles2 cmake: -DBOARD=rpi_4b" "-DBOARD=rpi_4b" "$a"
check "gles2 cmake: the filter" '-DCONFIG_DEQP_CASE="dEQP-GLES2.a.*"' "$a"
check "gles2 cmake: WEST_PYTHON is the interpreter west runs with" "-DWEST_PYTHON=$T/fakepy/python" "$a"
absent "gles2 cmake: no DEQP_MODULE" "DEQP_MODULE" "$a"
absent "gles2 cmake: no REPORT_ES2" "REPORT_ES2" "$a"
check "gles2 cmake, T5: texture-2048.conf" "-DEXTRA_CONF_FILE=texture-2048.conf" "$(cat "$T/p2/T5/cmake.args" 2>&1)"
absent "gles2 cmake, A1: no EXTRA_CONF_FILE" "EXTRA_CONF_FILE" "$a"
c=$(cat "$T/check2.log" 2>&1)
check "gles2: the conformance check ran on the resolved .config" "--config $T/p2/A1/zephyr/.config" "$c"
absent "gles2: the conformance check without --gles3" "--gles3" "$c"

# 7c2. the V3D draw-target knob (the AM62P PQ1/PN1 shape): the marked row, or every row with
# V3D_DEQP_MRT4=1, gets -DCONFIG_V3D_DEQP_MRT4=y; a default image never does
printf '# image K1: x (with CONFIG_V3D_DEQP_MRT4=y)\ndEQP-GLES2.a.*\n# image K2: y\ndEQP-GLES2.c.*\n' > "$T/pi4-mrt4.txt"
out=$("$P" --dry-run "$T/pi4-mrt4.txt" "$T/p0" 2>&1)
check "pi4 dry-run shows the knob for K1" "K1 dEQP-GLES2.a.* [-DCONFIG_V3D_DEQP_MRT4=y]" "$out"
check "pi4 dry-run: K2 plain" "K2 dEQP-GLES2.c.*" "$out"
absent "pi4 dry-run: no knob for K2" "K2 dEQP-GLES2.c.* [" "$out"
out=$(V3D_DEQP_MRT4=1 "$P" --dry-run "$T/pi4-mrt4.txt" "$T/p0" 2>&1)
check "pi4 dry-run, V3D_DEQP_MRT4=1: the knob for K2" "K2 dEQP-GLES2.c.* [-DCONFIG_V3D_DEQP_MRT4=y]" "$out"
"$P" "$T/pi4-mrt4.txt" "$T/pk" >/dev/null 2>&1
check "pi4 cmake, K1: the knob" "-DCONFIG_V3D_DEQP_MRT4=y" "$(cat "$T/pk/K1/cmake.args" 2>&1)"
absent "pi4 cmake, K2: knob-free" "V3D_DEQP_MRT4" "$(cat "$T/pk/K2/cmake.args" 2>&1)"
out=$(env -u ZEPHYR_WS "$R/tools/cts/t6-deqp-images.sh" --dry-run "$T/pi4-mrt4.txt" "$T/t0" 2>&1); rc=$?
[ "$rc" = 2 ] && check "the knob marker is refused on another board" "rpi_4b" "$out" || bad "t6 with the V3D marker: rc=$rc: $out"
# the V3D 4.2 gles3 images build with msaa-fbo unless MSAA_FBO=0; gles2 and other boards do not
printf '# image G1: x\ndEQP-GLES3.a.*\n' > "$T/pi4-msaa.txt"
check "pi4 gles3 dry-run: msaa-fbo on by default" "-DEXTRA_CONF_FILE=msaa-fbo.conf" "$(DEQP_MODULE=gles3 "$P" --dry-run "$T/pi4-msaa.txt" "$T/p0" 2>&1)"
absent "pi4 gles3 dry-run, MSAA_FBO=0: msaa-fbo off" "msaa-fbo.conf" "$(DEQP_MODULE=gles3 MSAA_FBO=0 "$P" --dry-run "$T/pi4-msaa.txt" "$T/p0" 2>&1)"
absent "pi4 gles2 dry-run: msaa-fbo off" "msaa-fbo.conf" "$("$P" --dry-run "$T/pi4-msaa.txt" "$T/p0" 2>&1)"
for tbl in pi4-full-tree.txt pi4-gles3-tree.txt; do
    out=$("$P" --dry-run "$HERE/$tbl" "$T/p0" 2>&1)
    absent "$tbl: default rows are knob-free" "V3D_DEQP_MRT4" "$out"
done

# 7d. the gles3 build: the three arguments, the --gles3 check, the header line
out=$(CHECK_LOG=$T/check3.log DEQP_MODULE=gles3 DEQP_WORK=$T/work3 "$P" "$T/pi4-es3.txt" "$T/p3" A1 2>/dev/null); rc=$?
[ "$rc" = 0 ] && ok "gles3 build: rc 0" || bad "gles3 build: rc=$rc: $out"
check "gles3 build: the header names the module and its arguments" "pi4-deqp-images: DEQP_MODULE=gles3 ($GLES3_ARGS)" "$out"
check "A1.built" "A1 rc=0 sha256=" "$(cat "$T/p3/A1.built" 2>&1)"
[ ! -e "$T/p3/S01.built" ] && ok "gles3 build, A1 named: S01 not built" || bad "S01 built: $(cat "$T/p3/S01.built")"
a=$(cat "$T/p3/A1/cmake.args" 2>&1)
for arg in -DBOARD=rpi_4b $GLES3_ARGS "-DDEQP_SRC=$T/work3/cts" "-DDEQP_BUILD=$T/work3/build"; do
    check "gles3 cmake: $arg" "$arg" "$a"
done
check "gles3 cmake: the filter" '-DCONFIG_DEQP_CASE="dEQP-GLES3.a.*,dEQP-GLES3.b.*"' "$a"
check "gles3: the conformance check ran with --gles3" "--config $T/p3/A1/zephyr/.config --gles3" "$(cat "$T/check3.log" 2>&1)"

# 7e. the stage 1 check and the no-reuse rule
out=$(DEQP_MODULE=gles3 "$P" "$T/pi4-es3.txt" "$T/p4" 2>&1); rc=$?
[ "$rc" = 2 ] && [ ! -e "$T/p4" ] && ok "gles3 against the gles2 stage 1: rc 2, nothing built" || bad "gles3 on gles2 stage 1: rc=$rc: $out"
check "the refusal names the stage 1 command" "cts-build-zephyr.sh MODULE=gles3 BOARD=rpi_4b" "$out"
out=$(DEQP_WORK=$T/work3 "$P" "$T/pi4-es2.txt" "$T/p5" 2>&1); rc=$?
[ "$rc" = 2 ] && ok "gles2 against the gles3 stage 1: rc 2" || bad "gles2 on gles3 stage 1: rc=$rc: $out"
out=$("$P" "$T/pi4-es2.txt" "$T/p2" A1 2>"$T/p2.err"); rc=$?
[ "$rc" = 1 ] && ok "an existing image directory: rc 1 (this call built no image for it)" || bad "existing directory: rc=$rc: $out"
check "an existing image directory is reported, not reused" "A1 rc=exists sha256=none" "$(cat "$T/p2/A1.built" 2>&1)"
check "an existing image directory is named on stderr" "A1 rc=exists log $T/p2/A1.log" "$(cat "$T/p2.err")"

# 7f. t6-deqp-images.sh: the same builder (deqp-tree-images.sh) with the board
# nanopc_t6. The dry run over the repository's own Mali table names every
# "# image" label once, in table order, each with the filter line under it and
# no extra argument; the expected list is read from the table here, so no row
# or count is kept by hand.
P6=$R/tools/cts/t6-deqp-images.sh
MT=$HERE/mali-gles2-tree.txt
out=$(env -u ZEPHYR_WS -u DEQP_WORK "$P6" --dry-run "$MT" "$T/t0" 2>&1); rc=$?
want=$(awk '/^# image / { l = $3; sub(/:$/, "", l); getline f; print l " " f }' "$MT")
[ "$rc" = 0 ] && [ -n "$want" ] && [ "$out" = "$want" ] \
    && ok "mali-gles2-tree.txt dry run: rc 0, every label with the filter of its row, in table order ($(grep -c . <<< "$out") images)" \
    || bad "mali-gles2-tree.txt dry run: rc=$rc: $(diff <(printf '%s\n' "$want") <(printf '%s\n' "$out") | head -4 | paste -sd';' -)"
dup=$(printf '%s\n' "$out" | cut -d' ' -f1 | sort | uniq -d)
[ -z "$dup" ] && ok "mali-gles2-tree.txt dry run: no label twice" || bad "labels twice: $dup"
[ ! -e "$T/t0" ] && ok "the T6 dry run wrote nothing" || bad "the T6 dry run wrote $T/t0"
# a filter line under no "# image" line of its own is refused, never given the
# label of the row above (the runner would run that row's image for it)
printf '# image A1: x\ndEQP-GLES2.a.*\ndEQP-GLES2.b.*\n' > "$T/nolabel.txt"
out=$("$P6" --dry-run "$T/nolabel.txt" "$T/t0" 2>&1); rc=$?
[ "$rc" = 2 ] && [[ $out == *"filter line without a label: dEQP-GLES2.b.*"* ]] \
    && ok "a filter line without its own label: rc 2, the line named" || bad "a filter line without its own label: rc=$rc: $out"
# the build: refused without the CSF firmware header, before any image
out=$("$P6" "$T/pi4-es2.txt" "$T/t1" A1 2>&1); rc=$?
[ "$rc" = 2 ] && [ ! -e "$T/t1" ] && ok "nanopc_t6 without mali_csffw_blob.h: rc 2, nothing built" \
    || bad "nanopc_t6 without the firmware header: rc=$rc: $out"
check "the refusal names the header" "driver/src/fw/mali_csffw_blob.h missing: make it from the board's CSF firmware with " "$out"
check "the refusal names mkmalifw.sh" "/mkmalifw.sh" "$out"
# with the header: board nanopc_t6, -Werror on our files, the board's own
# build string; one image (base) for the tree, the row's filter written into
# its case slot (t6-deqp-images.sh, its own self-test has the details)
: > "$R/driver/src/fw/mali_csffw_blob.h"
out=$(CHECK_LOG=$T/check6.log "$P6" "$T/pi4-es2.txt" "$T/t2" A1 2>/dev/null); rc=$?
[ "$rc" = 0 ] && ok "nanopc_t6 build: rc 0" || bad "nanopc_t6 build: rc=$rc: $out"
check "nanopc_t6 build: the header line names the T6 builder" "t6-deqp-images: build from " "$out"
check "nanopc_t6: base.built says rc 0" "base rc=0 sha256=" "$(cat "$T/t2/base.built" 2>&1)"
check "nanopc_t6: A1.built says rc 0" "A1 rc=0 sha256=" "$(cat "$T/t2/A1.built" 2>&1)"
check "A1.built: build= is T6_DEQP_BUILD's" "build=fake-t6" "$(cat "$T/t2/A1.built" 2>&1)"
a=$(cat "$T/t2/base/cmake.args" 2>&1)
check "nanopc_t6 cmake: -DBOARD=nanopc_t6" "-DBOARD=nanopc_t6" "$a"
check "nanopc_t6 cmake: -DYAKOGL_WERROR=ON" "-DYAKOGL_WERROR=ON" "$a"
check "nanopc_t6 cmake: the unwritten slot's filter" '-DCONFIG_DEQP_CASE="dEQP-GLES2.info.*"' "$a"
[ ! -e "$T/t2/A1/cmake.args" ] && ok "nanopc_t6: no cmake run for the row" || bad "nanopc_t6: the row A1 was built on its own"
check "nanopc_t6: A1's image holds its filter in the slot" "  dEQP-GLES2.a.*" "$(python3 -I "$R/tools/cts/mp2-deqp-slot.py" show "$T/t2/A1/zephyr/zephyr.bin" 2>&1)"
check "nanopc_t6: the conformance check ran on the resolved .config" "--config $T/t2/base/zephyr/.config" "$(cat "$T/check6.log" 2>&1)"
rm -f "$R/driver/src/fw/mali_csffw_blob.h"
# 7g. imx95-deqp-images.sh: the same builder with the board
# verdin_imx95/mimx9596/a55: the T6's table and dry run, the firmware refusal,
# -Werror, and its own build string
PV=$R/tools/cts/imx95-deqp-images.sh
out=$(env -u ZEPHYR_WS -u DEQP_WORK "$PV" --dry-run "$MT" "$T/v0" 2>&1); rc=$?
[ "$rc" = 0 ] && [ "$out" = "$want" ] && ok "verdin_imx95 dry run of mali-gles2-tree.txt: the T6's lines exactly" \
    || bad "verdin_imx95 dry run: rc=$rc: $(diff <(printf '%s\n' "$want") <(printf '%s\n' "$out") | head -4 | paste -sd';' -)"
out=$("$PV" "$T/pi4-es2.txt" "$T/v1" 2>&1); rc=$?
[ "$rc" = 2 ] && [ ! -e "$T/v1" ] && ok "verdin_imx95 without mali_csffw_blob.h: rc 2, nothing built" \
    || bad "verdin_imx95 without the firmware header: rc=$rc: $out"
check "verdin_imx95: the refusal names the header" "driver/src/fw/mali_csffw_blob.h missing" "$out"
: > "$R/driver/src/fw/mali_csffw_blob.h"
out=$(CHECK_LOG=$T/checkv.log "$PV" "$T/pi4-es2.txt" "$T/v2" A1 2>/dev/null); rc=$?
[ "$rc" = 0 ] && ok "verdin_imx95 build: rc 0" || bad "verdin_imx95 build: rc=$rc: $out"
check "verdin_imx95 build: the header line names its builder" "imx95-deqp-images: build from " "$out"
check "verdin_imx95: A1.built says rc 0" "A1 rc=0 sha256=" "$(cat "$T/v2/A1.built" 2>&1)"
check "verdin_imx95: A1.built's build= is VI95_DEQP_BUILD's" "build=fake-vi95" "$(cat "$T/v2/A1.built" 2>&1)"
a=$(cat "$T/v2/A1/cmake.args" 2>&1)
check "verdin_imx95 cmake: -DBOARD=verdin_imx95/mimx9596/a55" "-DBOARD=verdin_imx95/mimx9596/a55" "$a"
check "verdin_imx95 cmake: -DYAKOGL_WERROR=ON" "-DYAKOGL_WERROR=ON" "$a"
check "verdin_imx95: the conformance check ran on the resolved .config" "--config $T/v2/A1/zephyr/.config" "$(cat "$T/checkv.log" 2>&1)"
check "nanopc_t6: A1.built's build= is still T6_DEQP_BUILD's" "build=fake-t6" "$(cat "$T/t2/A1.built" 2>&1)"
rm -f "$R/driver/src/fw/mali_csffw_blob.h"
# 7g2. ok3572-deqp-images.sh: the same builder with the board ok3572_c: the
# T6's table and dry run, -Werror, its own build string; and no firmware
# header asked of the checkout (the image's own build makes it). As the T6,
# one image (base) for the tree, each row's filter written into its case
# slot (ok3572-tree-selftest.sh has the details); its dry run's row lines are
# the T6's, each followed by its slot write
PO=$R/tools/cts/ok3572-deqp-images.sh
out=$(env -u ZEPHYR_WS -u DEQP_WORK "$PO" --dry-run "$MT" "$T/o0" 2>&1); rc=$?
outr=$(grep -v -e '^  ' -e '^base ' -e '^ok3572-deqp-images: ' <<< "$out")
[ "$rc" = 0 ] && [ "$outr" = "$want" ] && ok "ok3572_c dry run of mali-gles2-tree.txt: the T6's lines exactly, one base image" \
    || bad "ok3572_c dry run: rc=$rc: $(diff <(printf '%s\n' "$want") <(printf '%s\n' "$outr") | head -4 | paste -sd';' -)"
[ ! -e "$R/driver/src/fw/mali_csffw_blob.h" ] || bad "the ok3572_c build case starts with a firmware header in the checkout"
out=$(CHECK_LOG=$T/checko.log "$PO" "$T/pi4-es2.txt" "$T/ok2" A1 2>/dev/null); rc=$?
[ "$rc" = 0 ] && ok "ok3572_c build without mali_csffw_blob.h in the checkout: rc 0" || bad "ok3572_c build: rc=$rc: $out"
check "ok3572_c build: the header line names its builder" "ok3572-deqp-images: build from " "$out"
check "ok3572_c: A1.built says rc 0" "A1 rc=0 sha256=" "$(cat "$T/ok2/A1.built" 2>&1)"
check "ok3572_c: A1.built's build= is OK3572_DEQP_BUILD's" "build=fake-ok3572" "$(cat "$T/ok2/A1.built" 2>&1)"
a=$(cat "$T/ok2/base/cmake.args" 2>&1)
check "ok3572_c cmake: -DBOARD=ok3572_c" "-DBOARD=ok3572_c" "$a"
check "ok3572_c cmake: -DYAKOGL_WERROR=ON" "-DYAKOGL_WERROR=ON" "$a"
check "ok3572_c cmake: the unwritten slot's filter" '-DCONFIG_DEQP_CASE="dEQP-GLES2.info.*"' "$a"
[ ! -e "$T/ok2/A1/cmake.args" ] && ok "ok3572_c: no cmake run for the row" || bad "ok3572_c: the row A1 was built on its own"
check "ok3572_c: A1's image holds its filter in the slot" "  dEQP-GLES2.a.*" "$(python3 -I "$R/tools/cts/mp2-deqp-slot.py" show "$T/ok2/A1/zephyr/zephyr.bin" 2>&1)"
check "ok3572_c: the conformance check ran on the resolved .config" "--config $T/ok2/base/zephyr/.config" "$(cat "$T/checko.log" 2>&1)"
# the Pi 4 arm does not get the T6's arguments
absent "rpi_4b cmake: no -DYAKOGL_WERROR" "YAKOGL_WERROR" "$(cat "$T/p2/A1/cmake.args" 2>&1)"
out=$("$R/tools/cts/deqp-tree-images.sh" rpi_3 --dry-run "$T/pi4-es2.txt" "$T/t3" 2>&1); rc=$?
[ "$rc" = 2 ] && ok "deqp-tree-images.sh: a board without an arm is refused (rc 2)" || bad "board rpi_3: rc=$rc: $out"
# 7h. pi5-deqp-images.sh: the same builder with the board rpi_5 (V3D 7.1).
# The dry run over the repository's pi5-full-tree.txt names every "# image"
# label once, in table order, with the filter of its row; only T5 carries
# texture-2048.conf's argument (the expected list is read from the table).
PP=$R/tools/cts/pi5-deqp-images.sh
PT=$HERE/pi5-full-tree.txt
out=$(env -u ZEPHYR_WS -u DEQP_WORK "$PP" --dry-run "$PT" "$T/q0" 2>&1); rc=$?
want=$(awk '/^# image / { l = $3; sub(/:$/, "", l); c = ($0 ~ /\(with texture-2048\.conf\)/) ? " [-DEXTRA_CONF_FILE=texture-2048.conf]" : ""; getline f; print l " " f c }' "$PT")
[ "$rc" = 0 ] && [ -n "$want" ] && [ "$out" = "$want" ] \
    && ok "pi5-full-tree.txt dry run: rc 0, every label with the filter of its row, in table order ($(grep -c . <<< "$out") images)" \
    || bad "pi5-full-tree.txt dry run: rc=$rc: $(diff <(printf '%s\n' "$want") <(printf '%s\n' "$out") | head -4 | paste -sd';' -)"
[ "$(grep -c . <<< "$out")" = "$(grep -c '^# image ' "$PT")" ] && ok "pi5-full-tree.txt dry run: one line per image" \
    || bad "pi5-full-tree.txt dry run: $(grep -c . <<< "$out") lines for $(grep -c '^# image ' "$PT") images"
dup=$(printf '%s\n' "$out" | cut -d' ' -f1 | sort | uniq -d)
[ -z "$dup" ] && ok "pi5-full-tree.txt dry run: no label twice" || bad "pi5 labels twice: $dup"
[ "$(printf '%s\n' "$out" | grep -c '\[-DEXTRA_CONF_FILE=texture-2048.conf\]$')" = 1 ] && check "pi5-full-tree.txt: texture-2048.conf's argument on T5 only" \
    "T5 dEQP-GLES2.functional.texture.size.2d.2048x2048_l8," "$(printf '%s\n' "$out" | grep 'texture-2048.conf\]$')" \
    || bad "pi5-full-tree.txt: texture-2048.conf lines: $(printf '%s\n' "$out" | grep -c 'texture-2048')"
absent "pi5-full-tree.txt: no DEQP_MODULE argument" "DEQP_MODULE" "$out"
[ ! -e "$T/q0" ] && ok "the Pi 5 dry run wrote nothing" || bad "the Pi 5 dry run wrote $T/q0"
# the build: no Mali firmware needed, -Werror, BOARD rpi_5, the V3D build string
out=$(CHECK_LOG=$T/check5.log "$PP" "$T/pi4-es2.txt" "$T/q1" A1 2>/dev/null); rc=$?
[ "$rc" = 0 ] && ok "rpi_5 build without mali_csffw_blob.h: rc 0" || bad "rpi_5 build: rc=$rc: $out"
check "rpi_5 build: the header line names the Pi 5 builder" "pi5-deqp-images: build from " "$out"
check "rpi_5: A1.built says rc 0" "A1 rc=0 sha256=" "$(cat "$T/q1/A1.built" 2>&1)"
check "rpi_5: A1.built's build= is V3D_BUILD's" "build=fake-1" "$(cat "$T/q1/A1.built" 2>&1)"
[ ! -e "$T/q1/T5.built" ] && ok "rpi_5 build, A1 named: T5 not built" || bad "rpi_5: T5 built: $(cat "$T/q1/T5.built")"
a=$(cat "$T/q1/A1/cmake.args" 2>&1)
check "rpi_5 cmake: -DBOARD=rpi_5" "-DBOARD=rpi_5" "$a"
check "rpi_5 cmake: -DYAKOGL_WERROR=ON" "-DYAKOGL_WERROR=ON" "$a"
check "rpi_5 cmake: the filter" '-DCONFIG_DEQP_CASE="dEQP-GLES2.a.*"' "$a"
absent "rpi_5 cmake: no DEQP_MODULE" "DEQP_MODULE" "$a"
check "rpi_5: the conformance check ran on the resolved .config" "--config $T/q1/A1/zephyr/.config" "$(cat "$T/check5.log" 2>&1)"
out=$(DEQP_MODULE=gles3 "$PP" "$T/pi4-es3.txt" "$T/q2" 2>&1); rc=$?
[ "$rc" = 2 ] && [ ! -e "$T/q2" ] && check "rpi_5 gles3 against the gles2 stage 1: rc 2, names the board" "BOARD=rpi_5" "$out" \
    || bad "rpi_5 gles3 on gles2 stage 1: rc=$rc: $out"

echo
echo "== 8. a rerun resumes: common-images.sh reuses a complete build, rebuilds an interrupted one; board-stage.sh clears a stale once-*.bin"
cp "$HERE/common-images.sh" "$R/tools/cts/"
mkdir -p "$T/bin8"
g8() { git -C "$R" -c user.name=t -c user.email=t@t commit -q --allow-empty -m "$1" 2>/dev/null; }
g8 one
# a west that writes an image with the i.MX8MP's arm line and logs each build
cat > "$T/bin8/west" <<'EOS'
#!/bin/bash
[ "$1" = list ] && exit 0
while [ $# -gt 0 ]; do [ "$1" = -d ] && { d=$2; break; }; shift; done
mkdir -p "$d/zephyr"
echo "gc_wdog_arm: armed" > "$d/zephyr/zephyr.bin"
echo "$d" >> "$WEST_LOG"
EOS
chmod +x "$T/bin8/west"
printf '# image GT: gl_test\ngl_test\n# image GU: gl_test\ngl_test\n' > "$T/two.txt"
CI=$R/tools/cts/common-images.sh
export WEST_LOG=$T/west8.log; : > "$WEST_LOG"
out=$(PATH="$T/bin8:$PATH" "$CI" imx8mp "$T/two.txt" "$T/c8" 2>&1); rc=$?
[ "$rc" = 0 ] && [ "$(wc -l < "$WEST_LOG")" = 2 ] && ok "first build: rc 0, two images built" || bad "first build: rc=$rc: $out"
[ -s "$T/c8/GT/.complete" ] && ok "the completion marker is written" || bad "no $T/c8/GT/.complete"
sha=$(sha256sum "$T/c8/GT/zephyr/zephyr.bin" | cut -d' ' -f1)
# complete directories are reused: no build, the same .built line, rc 0
: > "$WEST_LOG"
out=$(PATH="$T/bin8:$PATH" "$CI" imx8mp "$T/two.txt" "$T/c8" 2>&1); rc=$?
[ "$rc" = 0 ] && ok "rerun over a complete set: rc 0" || bad "rerun: rc=$rc: $out"
[ ! -s "$WEST_LOG" ] && ok "a complete directory is reused, west not run" || bad "west ran on a complete set: $(cat "$WEST_LOG")"
check "reuse is said" "GT: $T/c8/GT is complete at this commit with these arguments, reused" "$out"
check "the reused row reports its sha256" "GT rc=0 sha256=$sha" "$(cat "$T/c8/GT.built")"
# an interrupted build (no marker) is rebuilt
rm "$T/c8/GU/.complete"; echo junk > "$T/c8/GU/zephyr/stale"
: > "$WEST_LOG"
out=$(PATH="$T/bin8:$PATH" "$CI" imx8mp "$T/two.txt" "$T/c8" 2>&1); rc=$?
[ "$rc" = 0 ] && [ "$(cat "$WEST_LOG")" = "$T/c8/GU" ] && ok "an incomplete directory is rebuilt, the complete one is not" || bad "incomplete: rc=$rc log=$(cat "$WEST_LOG"): $out"
[ ! -e "$T/c8/GU/zephyr/stale" ] && ok "the rebuild starts from an empty directory" || bad "stale file survived the rebuild"
check "the rebuild is said" "GU: $T/c8/GU is an interrupted build" "$out"
# an image that changed since the marker is not trusted
echo changed > "$T/c8/GT/zephyr/zephyr.bin"
out=$(PATH="$T/bin8:$PATH" "$CI" imx8mp "$T/two.txt" "$T/c8" GT 2>&1); rc=$?
[ "$rc" = 1 ] && check "an image that no longer matches its marker is refused" "GT rc=exists" "$(cat "$T/c8/GT.built")" || bad "changed image: rc=$rc: $out"
# a complete directory from another commit is refused
g8 two
: > "$WEST_LOG"
out=$(PATH="$T/bin8:$PATH" "$CI" imx8mp "$T/two.txt" "$T/c8" GU 2>&1); rc=$?
[ "$rc" = 1 ] && [ ! -s "$WEST_LOG" ] && ok "a directory from another commit: rc 1, not built" || bad "other commit: rc=$rc: $out"
check "another commit's directory is rc=exists" "GU rc=exists sha256=none" "$(cat "$T/c8/GU.built")"

# board-stage.sh: the stale once-*.bin is removed, in one line; a clean directory says nothing
cat > "$T/bin8/ssh" <<'EOS'
#!/bin/bash
# fake ssh: the board's stage directory is $STAGE_FAKE; the remote command is the last argument
cmd=${*: -1}
cmd=${cmd//\/var\/yakogl/$STAGE_FAKE}
eval "${cmd#sudo -n }"
EOS
chmod +x "$T/bin8/ssh"
export STAGE_FAKE=$T/stage; mkdir -p "$STAGE_FAKE"
touch "$STAGE_FAKE/once-a.bin" "$STAGE_FAKE/once-b.bin" "$STAGE_FAKE/keep.txt"
stage() { PATH="$T/bin8:$PATH" BOARD_STAGE_SOURCE_ONLY=1 BOARD_HOST=u@h bash -c ". '$HERE/board-stage.sh'; clear_stale_once" 2>&1; }
out=$(stage)
check "stale one-shot images are named in one line" "removed stale one-shot image(s)" "$out"
check "both names are in the line" "once-a.bin once-b.bin" "$out"
[ -z "$(ls "$STAGE_FAKE" | grep '^once-')" ] && [ -e "$STAGE_FAKE/keep.txt" ] && ok "once-*.bin gone, other files kept" || bad "stage dir: $(ls "$STAGE_FAKE")"
out=$(stage)
[ -z "$out" ] && ok "a clean stage directory says nothing" || bad "clean stage dir printed: $out"

# board-stage.sh: only the entries the board and the set read are required.
# The real deps.toml against a scratch layout: every marker present except
# the ones a case removes.
REPO_ROOT=$(cd "$HERE/../.." && pwd)
L=$T/deps-layout; mkdir -p "$L"
CONNECTED_DEPS_DIR=$L "$REPO_ROOT/tools/cts/deps-env.sh" --check am62p > /dev/null 2>&1
for lay in am62p imx8mp rpi_4b; do
    # touch every marker the layout names under $L (a command entry is outside it)
    while read -r mark; do
        case "$mark" in "$L"/*) mkdir -p "$(dirname "$mark")"; [ -e "$mark" ] || : > "$mark" ;; esac
    done < <(CONNECTED_DEPS_DIR=$L "$REPO_ROOT/tools/cts/deps-env.sh" --check "$lay" 2> /dev/null | awk '$1 == "missing" { print $3 }')
done
deps_check() { # deps_check LAYOUT WHAT: output and rc of board-stage.sh's check_deps
    (cd "$REPO_ROOT" && CONNECTED_DEPS_DIR=$L BOARD_STAGE_SOURCE_ONLY=1 bash -c ". tools/cts/board-stage.sh; check_deps $1 $2" 2>&1)
}
for t in "am62p common" "imx8mp common" "rpi_4b common"; do
    # the trees only the gate reads are absent: the check passes
    rm -rf "$L/mesa-pan" "$L/PCO_SHC" "$L/glsl2usc-cache"
    out=$(deps_check $t); rc=$?
    [ "$rc" = 0 ] && [ -z "$out" ] && ok "$t: passes without MESA_PAN_TREE and PCO_SHC" || bad "$t without MESA_PAN_TREE: rc=$rc: $out"
done
rm -f "$L/zephyr-ws/modules/hal/nxp/zephyr/module.yml"
out=$(deps_check imx8mp common); rc=$?
[ "$rc" = 0 ] && ok "imx8mp common passes without HAL_NXP_DIR (the gate's register check only)" || bad "imx8mp without HAL_NXP_DIR: rc=$rc: $out"
# a tree the board does read, missing: the same stop, naming it
mv "$L/pvr_fw_blob.h" "$L/pvr_fw_blob.h.off"
out=$(deps_check am62p common); rc=$?
[ "$rc" = 1 ] && check "am62p common without PVR_FW_BLOB fails and names it" "PVR_FW_BLOB" "$out" || bad "am62p without PVR_FW_BLOB: rc=$rc: $out"
out=$(deps_check imx8mp common); rc=$?
[ "$rc" = 0 ] && ok "imx8mp common does not read PVR_FW_BLOB" || bad "imx8mp without PVR_FW_BLOB: rc=$rc: $out"
mv "$L/pvr_fw_blob.h.off" "$L/pvr_fw_blob.h"
mv "$L/glmark2-src/src/default-benchmarks.h" "$L/gm.off"
out=$(deps_check rpi_4b common); rc=$?
[ "$rc" = 1 ] && check "pi4 common without GLMARK2_SRC fails and names it" "GLMARK2_SRC" "$out" || bad "pi4 without GLMARK2_SRC: rc=$rc: $out"
out=$(deps_check rpi_4b deqp); rc=$?
[ "$rc" = 0 ] && ok "pi4 deqp does not read GLMARK2_SRC" || bad "pi4 deqp without GLMARK2_SRC: rc=$rc: $out"
mv "$L/gm.off" "$L/glmark2-src/src/default-benchmarks.h"
rm -rf "$L/deqp-stage1-rpi_4b/build"
out=$(deps_check rpi_4b deqp); rc=$?
[ "$rc" = 1 ] && check "pi4 deqp without its stage 1 fails and names DEQP_WORK" "DEQP_WORK" "$out" || bad "pi4 deqp without stage 1: rc=$rc: $out"

# board-stage.sh x2 gles3: the X2's GLES3 table image (build only). Its stage 1
# is DEQP_STAGE1_GLES3, no deps.toml entry, so needed_deps leaves DEQP_STAGE1 out
nd() { BOARD_STAGE_SOURCE_ONLY=1 bash -c ". '$HERE/board-stage.sh'; needed_deps $*" | paste -sd' '; }
out=$(nd imx8mp gles3 x2)
check "x2 gles3 needs IMX8MP_OUT" "IMX8MP_OUT" "$out"
absent "x2 gles3 does not need DEQP_STAGE1" "DEQP_STAGE1" "$out"
# x2 common builds gl_test and glmark2: GLMARK2_SRC is needed, nothing else changes
check "x2 common needs GLMARK2_SRC" "GLMARK2_SRC" "$(nd imx8mp common x2)"
absent "x2 common does not need DEQP_STAGE1" "DEQP_STAGE1" "$(nd imx8mp common x2)"
absent "x2 deqp does not need GLMARK2_SRC" "GLMARK2_SRC" "$(nd imx8mp deqp x2)"
# the DK's common builds gl_test and glmark2 too
check "dk common needs GLMARK2_SRC" "GLMARK2_SRC" "$(nd imx8mp common stm32mp257f-dk)"
out=$(cd "$REPO_ROOT" && BOARD_STAGE_DRY_RUN=1 tools/cts/board-stage.sh x2 common 2>&1); rc=$?
[ "$rc" = 0 ] && ok "x2 common dry run: rc 0" || bad "x2 common dry run: rc=$rc: $out"
check "x2 common dry run: the gl_test image" "\$IMX8MP_OUT/x2/gltest-" "$out"
check "x2 common dry run: the glmark2 image" "\$IMX8MP_OUT/x2/glmark2-" "$out"
check "x2 common dry run: GLMARK2_SRC" "-DGLMARK2_SRC=\$GLMARK2_SRC" "$out"
check "x2 common dry run: the watchdog" "CONFIG_GC_BOARD_WDOG_SELF_ARM=y" "$out"
check "x2 common dry run: the marker" "gc_wdog_arm: armed" "$out"
check "x2 deqp still needs DEQP_STAGE1" "DEQP_STAGE1" "$(nd imx8mp deqp x2)"
absent "am62p gles3 does not need DEQP_WORK (its gles3 stage 1 alone)" "DEQP_WORK" "$(nd am62p gles3)"
out=$(cd "$REPO_ROOT" && BOARD_STAGE_DRY_RUN=1 tools/cts/board-stage.sh x2 gles3 2>&1); rc=$?
[ "$rc" = 0 ] && ok "x2 gles3 dry run: rc 0" || bad "x2 gles3 dry run: rc=$rc: $out"
check "x2 gles3 dry run: the build" "IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3 es3-" "$out"
check "x2 gles3 dry run: the table" "--table tools/cts/imx8mp-gles3-tree.txt" "$out"
check "x2 gles3 dry run: the output under x2/" "\$IMX8MP_OUT/x2/es3-" "$out"
check "x2 gles3 dry run: the stage 1" "DEQP_STAGE1_GLES3" "$out"
for t in "x2 ms4" "imx8mp gles3" "pi5 gles3"; do
    out=$(cd "$REPO_ROOT" && BOARD_STAGE_DRY_RUN=1 tools/cts/board-stage.sh $t 2>&1); rc=$?
    [ "$rc" = 2 ] && ok "$t refused (rc 2)" || bad "$t: rc=$rc: $out"
done

# board-stage.sh stm32mp257f-dk: gl_test and glmark2 for the DK, build only. It
# needs the three entries of every image and GLMARK2_SRC (no IMX8MP_OUT), prints
# the west commands in a dry run, and refuses the other sets with exit 2.
out=$(nd imx8mp common stm32mp257f-dk)
check "dk common needs ZEPHYR_WS" "ZEPHYR_WS" "$out"
absent "dk common does not need IMX8MP_OUT" "IMX8MP_OUT" "$out"
check "dk common needs GLMARK2_SRC beside them" "GLMARK2_SRC" "$out"
out=$(cd "$REPO_ROOT" && BOARD_STAGE_DRY_RUN=1 tools/cts/board-stage.sh stm32mp257f-dk common 2>&1); rc=$?
[ "$rc" = 0 ] && ok "dk common dry run: rc 0" || bad "dk common dry run: rc=$rc: $out"
check "dk common dry run: the board" "-b stm32mp257f_dk/stm32mp257fxx/a35" "$out"
check "dk common dry run: the sample" "driver/samples/zephyr/gl_test" "$out"
check "dk common dry run: the output" "build/common/stm32mp257f-dk-" "$out"
check "dk common dry run: the watchdog marker" "gc_wdog_arm: armed" "$out"
for t in "stm32mp257f-dk ms4" "stm32mp257f-dk gles3"; do
    out=$(cd "$REPO_ROOT" && BOARD_STAGE_DRY_RUN=1 tools/cts/board-stage.sh $t 2>&1); rc=$?
    [ "$rc" = 2 ] && ok "$t refused (rc 2)" || bad "$t: rc=$rc: $out"
done

# board-stage.sh pi5 common / deqp: the dry run lists the images (no deps layout,
# no board), needed_deps asks the Pi 5 the Pi 4's entries, ms4 and gles3 are
# refused, and common-images.sh builds rpi_5 with no arm of its own.
out=$(nd rpi_5 deqp pi5); check "pi5 deqp needs DEQP_WORK" "DEQP_WORK" "$out"; absent "pi5 deqp does not need IMX8MP_OUT" "IMX8MP_OUT" "$out"
out=$(nd rpi_5 common pi5); absent "pi5 common (GM a gap) does not need GLMARK2_SRC" "GLMARK2_SRC" "$out"; absent "pi5 common does not need DEQP_WORK" "DEQP_WORK" "$out"
check "pi5 common needs ZEPHYR_WS" "ZEPHYR_WS" "$out"
out=$(PI5_COMMON_GM=1 nd rpi_5 common pi5); check "pi5 common with PI5_COMMON_GM=1 needs GLMARK2_SRC" "GLMARK2_SRC" "$out"
out=$(cd "$REPO_ROOT" && BOARD_STAGE_DRY_RUN=1 tools/cts/board-stage.sh pi5 deqp 2>&1); rc=$?
[ "$rc" = 0 ] && ok "pi5 deqp dry run: rc 0" || bad "pi5 deqp dry run: rc=$rc: $out"
check "pi5 deqp dry run: the builder" "tools/cts/pi5-deqp-images.sh tools/cts/pi5-full-tree.txt build/deqp/pi5-" "$out"
check "pi5 deqp dry run: the runner" "tools/board.sh pi5 tree tools/cts/pi5-full-tree.txt records/pi5/deqp-" "$out"
check "pi5 deqp dry run: tryboot, nothing cleared" "the Pi 5 boots by tryboot" "$out"
want=$(awk '/^# image [A-Za-z0-9]+:/ { l = $3; sub(/:$/, "", l); print l }' "$HERE/pi5-full-tree.txt")
n=0; miss=
for l in $want; do n=$((n + 1)); grep -q "^  $l dEQP-GLES2" <<< "$out" || miss="$miss $l"; done
[ -z "$miss" ] && [ "$n" -gt 0 ] && ok "pi5 deqp dry run: every image of pi5-full-tree.txt is listed ($n)" || bad "pi5 deqp dry run: not listed:$miss"
absent "pi5 deqp dry run: no pi4 tree" "pi4-full-tree" "$out"
out=$(cd "$REPO_ROOT" && BOARD_STAGE_DRY_RUN=1 tools/cts/board-stage.sh pi5 common 2>&1); rc=$?
[ "$rc" = 0 ] && ok "pi5 common dry run: rc 0" || bad "pi5 common dry run: rc=$rc: $out"
check "pi5 common dry run: the builder, GT alone" "tools/cts/cts-common.sh pi5 build build/common/pi5-$(git -C "$REPO_ROOT" rev-parse --short=8 HEAD) GT" "$out"
check "pi5 common dry run: gl_test for rpi_5, -Werror (the board71 build line)" "GT gl_test -b rpi_5 -DYAKOGL_DIR=$REPO_ROOT -DYAKOGL_WERROR=ON" "$out"
absent "pi5 common dry run: no glmark2 image" "GM glmark2" "$out"
check "pi5 common dry run: GM is a named gap" "pi5 common: gap: GM (glmark2) is not built or run" "$out"
check "pi5 common dry run: the gap names its cause" "the 7.1 table samples no texture yet (P10)" "$out"
absent "pi5 common dry run: GL_OES_depth24 is no longer a cause (report-es2 lists it)" "GL_OES_depth24" "$out"
check "pi5 common dry run: the run takes GT's row only" "env TREE_ROWS=1 tools/cts/cts-common.sh pi5 run build/common/pi5-" "$out"
check "pi5 common dry run: the runner" "tools/board.sh pi5 tree tools/cts/common-tree.txt records/pi5/common-" "$out"
out=$(cd "$REPO_ROOT" && BOARD_STAGE_DRY_RUN=1 BOARD_CONSOLE_LOG="$T/pi5.console" tools/cts/board-stage.sh pi5 deqp 2>&1); rc=$?
[ "$rc" = 0 ] && check "pi5 deqp dry run: BOARD_CONSOLE_LOG alone reaches board.sh as BOARD_UART=file:" "BOARD_UART=file:$T/pi5.console" "$out" || bad "pi5 console log dry run: rc=$rc: $out"
out=$(cd "$REPO_ROOT" && BOARD_STAGE_DRY_RUN=1 BOARD_UART=file:$T/own BOARD_CONSOLE_LOG="$T/pi5.console" tools/cts/board-stage.sh pi5 deqp 2>&1); rc=$?
[ "$rc" = 0 ] && check "pi5 deqp dry run: an explicit BOARD_UART stays" "BOARD_UART=file:$T/own" "$out" || bad "pi5 explicit uart dry run: rc=$rc: $out"
out=$(cd "$REPO_ROOT" && PI5_COMMON_GM=1 BOARD_STAGE_DRY_RUN=1 tools/cts/board-stage.sh pi5 common 2>&1); rc=$?
[ "$rc" = 0 ] && ok "pi5 common PI5_COMMON_GM=1 dry run: rc 0" || bad "pi5 common PI5_COMMON_GM=1 dry run: rc=$rc: $out"
check "pi5 common PI5_COMMON_GM=1: glmark2 for rpi_5, -Werror" "GM glmark2 -b rpi_5 -DYAKOGL_DIR=$REPO_ROOT -DYAKOGL_WERROR=ON -DGLMARK2_SRC=" "$out"
check "pi5 common PI5_COMMON_GM=1: gl_test too" "GT gl_test -b rpi_5 " "$out"
absent "pi5 common PI5_COMMON_GM=1: no gap line" "gap: GM" "$out"
check "pi5 common PI5_COMMON_GM=1: every row runs" "env TREE_ROWS= tools/cts/cts-common.sh pi5 run" "$out"
out=$(cd "$REPO_ROOT" && PI5_COMMON_GM=2 BOARD_STAGE_DRY_RUN=1 tools/cts/board-stage.sh pi5 common 2>&1); rc=$?
[ "$rc" = 2 ] && ok "pi5 common PI5_COMMON_GM=2 refused (rc 2)" || bad "pi5 common PI5_COMMON_GM=2: rc=$rc: $out"
for t in "pi5 ms4" "pi5 gles3"; do
    out=$(cd "$REPO_ROOT" && BOARD_STAGE_DRY_RUN=1 tools/cts/board-stage.sh $t 2>&1); rc=$?
    [ "$rc" = 2 ] && ok "$t refused (rc 2)" || bad "$t: rc=$rc: $out"
done
out=$("$REPO_ROOT/tools/cts/cts-common.sh" --dry-run pi5 build "$T/pi5c" GT 2>&1); rc=$?
[ "$rc" = 0 ] && ok "cts-common.sh --dry-run pi5 build: rc 0" || bad "cts-common.sh pi5 build: rc=$rc: $out"
check "cts-common.sh pi5 build: one gl_test image for rpi_5" "GT gl_test -b rpi_5" "$out"
absent "cts-common.sh pi5 build: no glmark2 row when only GT is named" "GM glmark2" "$out"
# cts-common.sh run with TREE_ROWS asks only those rows' .built (it stops
# before board.sh when one is missing, so nothing is run here)
mkdir -p "$T/pi5r"
out=$(TREE_ROWS=1 "$REPO_ROOT/tools/cts/cts-common.sh" pi5 run "$T/pi5r" "$T/pi5r-out" 2>&1); rc=$?
[ "$rc" = 2 ] && ok "cts-common.sh pi5 run TREE_ROWS=1 without images: rc 2" || bad "cts-common.sh pi5 run TREE_ROWS=1: rc=$rc: $out"
check "cts-common.sh pi5 run TREE_ROWS=1: asks for GT's image" "no $T/pi5r/GT.built" "$out"
absent "cts-common.sh pi5 run TREE_ROWS=1: does not ask for GM's" "GM.built" "$out"
out=$("$REPO_ROOT/tools/cts/cts-common.sh" pi5 run "$T/pi5r" "$T/pi5r-out" 2>&1)
check "cts-common.sh pi5 run, every row: asks for GM's image first" "no $T/pi5r/GM.built" "$out"

# the reTerminal (cm4): the Pi 4's images, run through board.sh reterminal; cm4 is its alias
for b in reterminal cm4; do
    out=$("$REPO_ROOT/tools/cts/cts-common.sh" --dry-run $b build "$T/rtc" GT 2>&1); rc=$?
    [ "$rc" = 0 ] && ok "cts-common.sh --dry-run $b build: rc 0" || bad "cts-common.sh $b build: rc=$rc: $out"
    check "cts-common.sh $b build: gl_test for rpi_4b (the Pi 4's image)" "GT gl_test -b rpi_4b" "$out"
    out=$("$REPO_ROOT/tools/cts/cts-common.sh" --dry-run $b run "$T/rtc" "$T/rtc-out" 2>&1); rc=$?
    [ "$rc" = 0 ] && ok "cts-common.sh --dry-run $b run: rc 0" || bad "cts-common.sh $b run: rc=$rc: $out"
    check "cts-common.sh $b run: board.sh reterminal tree" "board.sh reterminal: tree: " "$out"
    out=$("$REPO_ROOT/tools/cts/cts-baseline.sh" --dry-run $b build "$T/rtb" 2>&1); rc=$?
    [ "$rc" = 0 ] && ok "cts-baseline.sh --dry-run $b build: rc 0" || bad "cts-baseline.sh $b build: rc=$rc: $out"
    check "cts-baseline.sh $b build: the first group image" "BI: info" "$out"
    out=$("$REPO_ROOT/tools/cts/cts-baseline.sh" --dry-run $b run "$T/rtb" "$T/rtb-out" 2>&1); rc=$?
    [ "$rc" = 0 ] && ok "cts-baseline.sh --dry-run $b run: rc 0" || bad "cts-baseline.sh $b run: rc=$rc: $out"
    check "cts-baseline.sh $b run: board.sh reterminal tree" "board.sh reterminal: tree: " "$out"
done
mkdir -p "$T/rtr"
out=$(TREE_ROWS=1 "$REPO_ROOT/tools/cts/cts-common.sh" reterminal run "$T/rtr" "$T/rtr-out" 2>&1); rc=$?
[ "$rc" = 2 ] && ok "cts-common.sh reterminal run TREE_ROWS=1 without images: rc 2" || bad "cts-common.sh reterminal run: rc=$rc: $out"
check "cts-common.sh reterminal run TREE_ROWS=1: asks for GT's image" "no $T/rtr/GT.built" "$out"

# board-stage.sh stm32mp257f-dk deqp: the whole GLES2 table as one image, build
# only. No DEQP_STAGE1 entry (the DK's stage 1 is DEQP_STAGE1_DK, checked by the
# stage); the built image is held to the runner's limits (bootfs's free space,
# the load window) with exit 2.
out=$(nd imx8mp deqp stm32mp257f-dk)
check "dk deqp needs ZEPHYR_WS" "ZEPHYR_WS" "$out"
absent "dk deqp does not need DEQP_STAGE1" "DEQP_STAGE1" "$out"
absent "dk deqp does not need GLMARK2_SRC" "GLMARK2_SRC" "$out"
absent "dk deqp does not need IMX8MP_OUT" "IMX8MP_OUT" "$out"
out=$(cd "$REPO_ROOT" && BOARD_STAGE_DRY_RUN=1 tools/cts/board-stage.sh stm32mp257f-dk deqp 2>&1); rc=$?
[ "$rc" = 0 ] && ok "dk deqp dry run: rc 0" || bad "dk deqp dry run: rc=$rc: $out"
check "dk deqp dry run: the board" "-b stm32mp257f_dk/stm32mp257fxx/a35" "$out"
check "dk deqp dry run: the sample" "driver/samples/zephyr/deqp" "$out"
check "dk deqp dry run: the table" "tools/cts/imx8mp-full-tree.txt" "$out"
check "dk deqp dry run: the output" "build/deqp/stm32mp257f-dk-" "$out"
check "dk deqp dry run: the stage 1" "DEQP_STAGE1_DK" "$out"
check "dk deqp dry run: the limits" "0xa0000000..0xb0000000" "$out"
# dk_limits against a canned readelf: a footprint inside the window, one past it
cat > "$T/bin/readelf" <<'EOF2'
#!/bin/sh
echo "Section Headers:"
echo "  [Nr] Name              Type            Address          Off    Size   ES Flg Lk Inf Al"
echo "  [ 0]                   NULL            0000000000000000 000000 000000 00      0   0  0"
echo "  [ 1] text              PROGBITS        00000000a0000000 001000 100000 00  AX  0   0  4"
echo "  [ 2] noinit            NOBITS          00000000a0100000 101000 $READELF_NOINIT 00  WA  0   0  8"
echo "  [ 3] .comment          PROGBITS        0000000000000000 101000 000020 01  MS  0   0  1"
EOF2
chmod +x "$T/bin/readelf"
mkdir -p "$T/dkb/zephyr"
sed -n -e '/^dk_limits() {/,/^}/p' -e '/^dk_window() {/,/^}/p' "$HERE/board-stage.sh" > "$T/dk_limits.sh"
dk_lim() { # <bin size> <noinit size hex>: dk_limits of board-stage.sh on a fake build
    head -c "$1" /dev/zero > "$T/dkb/zephyr/zephyr.bin"
    : > "$T/dkb/zephyr/zephyr.elf"
    PATH=$T/bin:$PATH READELF_NOINIT=$2 DK_BUILD=$T/dkb DK_BIN_MAX=$((34 * 1024 * 1024)) \
        DK_WIN_LO=$((0xa0000000)) DK_WIN_HI=$((0xb0000000)) \
        bash -c 'die() { echo "board-stage.sh: $1" >&2; exit "${2:-2}"; }; . "$1"; dk_limits' _ "$T/dk_limits.sh" 2>&1
}
out=$(dk_lim 1000 0d000000); rc=$?
[ "$rc" = 0 ] && ok "dk limits: a footprint of 209 MiB fits (rc 0)" || bad "dk limits fit: rc=$rc: $out"
check "dk limits: the footprint line" "DK footprint: 0xa0000000..0xad100000" "$out"
out=$(dk_lim 1000 11000000); rc=$?
[ "$rc" = 2 ] && check "dk limits: the window is named, rc 2" "outside the runner's load window" "$out" || bad "dk limits window: rc=$rc: $out"
out=$(dk_lim $((35 * 1024 * 1024)) 0d000000); rc=$?
[ "$rc" = 2 ] && check "dk limits: bootfs is named, rc 2" "over bootfs's free space" "$out" || bad "dk limits bootfs: rc=$rc: $out"

# needed_deps against the builders: a board stage runs the image builders, and
# board-stage.sh stops only for what needed_deps lists. So every deps.toml
# entry a builder reads (${NAME or $NAME, comment lines left out) must be in
# some row of the table, or board-stage.sh would not stop for a missing one
# and the build would fail later.
# unlisted_deps <dir> <file...>: the deps.toml names those builders read that
# no board and set lists, as "NAME file" lines.
unlisted_deps() {
    local dir=$1 b name all_needed hits=
    shift
    for b in "$@"; do
        [ -e "$dir/$b" ] || hits="$hits builder-missing $b"$'\n'
    done
    all_needed=$(for lay in am62p imx8mp rpi_4b; do for what in common deqp ms4; do
        BOARD_STAGE_SOURCE_ONLY=1 bash -c ". '$HERE/board-stage.sh'; needed_deps $lay $what"
    done; done | sort -u)
    for name in $(sed -n 's/^name = "\(.*\)"/\1/p' "$HERE/deps.toml"); do
        for b in "$@"; do
            [ -e "$dir/$b" ] || continue
            if grep -v '^[[:space:]]*#' "$dir/$b" | grep -qE "[$]\{?$name\b" &&
                ! grep -qx "$name" <<< "$all_needed"; then
                hits="$hits$name $b"$'\n'
            fi
        done
    done
    printf '%s' "$hits"
}
builders="cts-common.sh common-images.sh zephyr-modules.sh am62p-deqp-images.sh deqp-tree-images.sh pi4-deqp-images.sh t6-deqp-images.sh imx95-deqp-images.sh ok3572-deqp-images.sh cts-build-zephyr.sh imx8mp-deqp-build.sh imx8mp-deqp-stage1.sh imx8mp-env.sh imx8mp-gltest-build.sh imx8mp-gles3-board.sh imx8mp-gles3-artefacts.sh"
out=$(unlisted_deps "$HERE" $builders)
[ -z "$out" ] && ok "every deps.toml entry a builder reads is in a needed_deps row" \
    || bad "read by a builder, in no needed_deps row: $(paste -sd';' <<< "$out")"
# the guard itself, not only its input: a scratch builder that reads
# SLINT_NOSTD_DIR (a deps.toml entry in no row; the Slint demo image is not a
# board stage) must be named, as the real builders would be.
cp "$HERE/common-images.sh" "$R/tools/cts/broken-images.sh"
echo ': "${SLINT_NOSTD_DIR:-}"' >> "$R/tools/cts/broken-images.sh"
out=$(unlisted_deps "$R/tools/cts" broken-images.sh)
check "a builder reading an entry in no row is named" "SLINT_NOSTD_DIR broken-images.sh" "$out"

echo
echo "== 9. DEQP_PVR_INSTANCE_DIVISOR: the PowerVR hardware instance-divisor arm"
# (P3, docs/notes/instanceid-per-draw.md row "P3 (full path)"): the arm reaches
# west as -DCONFIG_YAKOGL_PVR_INSTANCE_DIVISOR=y/n, the conformance check runs
# with --pvr-instance-divisor when it is 1, and board-stage.sh names it in the
# gles3 build and record directories (the fake west records its whole command
# line in zephyr.bin, the fake conformance check its arguments in CHECK_LOG).
printf 'dEQP-GLES2.a.*\n' > "$T/idiv.txt"
out=$(CHECK_LOG=$T/idiv-un.log "$S" "$T/idiv.txt" "$T/idivu" t 2>/dev/null); rc=$?
[ "$rc" = 0 ] && ok "arm unset: sweep rc 0" || bad "arm unset: rc=$rc: $out"
absent "arm unset: west gets no instance-divisor argument" "CONFIG_YAKOGL_PVR_INSTANCE_DIVISOR" "$(cat "$T/idivu/img1-t/zephyr/zephyr.bin")"
absent "arm unset: the conformance check runs without the flag" "--pvr-instance-divisor" "$(cat "$T/idiv-un.log")"
out=$(DEQP_PVR_INSTANCE_DIVISOR=1 CHECK_LOG=$T/idiv-on.log "$S" "$T/idiv.txt" "$T/idivo" t 2>/dev/null); rc=$?
[ "$rc" = 0 ] && ok "arm 1: sweep rc 0" || bad "arm 1: rc=$rc: $out"
check "arm 1: west gets the Kconfig on" "-DCONFIG_YAKOGL_PVR_INSTANCE_DIVISOR=y" "$(cat "$T/idivo/img1-t/zephyr/zephyr.bin")"
check "arm 1: the conformance check runs with the flag" "--pvr-instance-divisor" "$(cat "$T/idiv-on.log")"
out=$(DEQP_PVR_INSTANCE_DIVISOR=0 CHECK_LOG=$T/idiv-off.log "$S" "$T/idiv.txt" "$T/idivz" t 2>/dev/null); rc=$?
[ "$rc" = 0 ] && ok "arm 0: sweep rc 0" || bad "arm 0: rc=$rc: $out"
check "arm 0: west gets the Kconfig off" "-DCONFIG_YAKOGL_PVR_INSTANCE_DIVISOR=n" "$(cat "$T/idivz/img1-t/zephyr/zephyr.bin")"
absent "arm 0: the conformance check runs without the flag" "--pvr-instance-divisor" "$(cat "$T/idiv-off.log")"
out=$(DEQP_PVR_INSTANCE_DIVISOR=2 "$S" "$T/idiv.txt" "$T/idivx" t 2>&1); rc=$?
# (the die is after mkdir -p "$OUT", like DEQP_PVR_NATIVE_3D's: the refusal is
# before the row loop, so no image directory is ever made)
[ "$rc" = 2 ] && [ ! -e "$T/idivx/img1-t" ] && ok "arm 2: rc 2 before image 1 is built" || bad "arm 2: rc=$rc: $out"
check "arm 2 names the variable" "DEQP_PVR_INSTANCE_DIVISOR must be 0 or 1" "$out"
# board-stage.sh am62p gles3: the arm in the directories, the dry run, the refusals
out=$(cd "$REPO_ROOT" && BOARD_STAGE_DRY_RUN=1 tools/cts/board-stage.sh am62p gles3 2>&1); rc=$?
[ "$rc" = 0 ] && ok "gles3 dry run, arm unset: rc 0" || bad "gles3 dry run, arm unset: rc=$rc: $out"
absent "arm unset: no idiv directory in the dry run" "-idiv" "$out"
out=$(cd "$REPO_ROOT" && BOARD_STAGE_DRY_RUN=1 DEQP_PVR_INSTANCE_DIVISOR=1 tools/cts/board-stage.sh am62p gles3 2>&1); rc=$?
[ "$rc" = 0 ] && ok "gles3 dry run, arm 1: rc 0" || bad "gles3 dry run, arm 1: rc=$rc: $out"
n=$(printf '%s\n' "$out" | grep -c 'idiv1')
[ "$n" = 2 ] && ok "arm 1: build and record directory name it" || bad "arm 1 idiv1 lines: $n: $out"
check "arm 1: the dry run echoes the arm on the command" "DEQP_PVR_INSTANCE_DIVISOR=1 DEQP_WORK" "$out"
check "arm 1: the dry run prints the arm" "instance divisors: 1" "$out"
out=$(cd "$REPO_ROOT" && BOARD_STAGE_DRY_RUN=1 DEQP_PVR_NATIVE_3D=0 DEQP_PVR_INSTANCE_DIVISOR=1 tools/cts/board-stage.sh am62p gles3 2>&1); rc=$?
[ "$rc" = 0 ] && check "both arms compose (-n3d0-idiv1)" "-n3d0-idiv1" "$out" || bad "both arms: rc=$rc: $out"
out=$(cd "$REPO_ROOT" && BOARD_STAGE_DRY_RUN=1 DEQP_PVR_INSTANCE_DIVISOR=2 tools/cts/board-stage.sh am62p gles3 2>&1); rc=$?
[ "$rc" = 2 ] && check "board-stage refuses arm 2 (rc 2)" "DEQP_PVR_INSTANCE_DIVISOR must be 0 or 1" "$out" || bad "board-stage arm 2: rc=$rc: $out"

echo
echo "== 10. YAKOGL_MSAA_FBO: the 4x MSAA framebuffer-object arm"
# unset keeps the west arguments (gles2: no -D of it, gles3: the module's =y); 0/1 give
# one -DCONFIG_YAKOGL_MSAA_FBO=n/y, are printed, and are checked against the resolved
# .config (rc=not-msaa-config); board-stage.sh names the arm last in its directories
printf 'dEQP-GLES2.a.*\n' > "$T/msaa.txt"
out=$("$S" "$T/msaa.txt" "$T/msaau" t 2>&1); rc=$?
[ "$rc" = 0 ] && ok "arm unset: sweep rc 0" || bad "arm unset: rc=$rc: $out"
absent "arm unset: west gets no msaa argument (gles2)" "CONFIG_YAKOGL_MSAA_FBO" "$(cat "$T/msaau/img1-t/zephyr/zephyr.bin")"
check "arm unset: the default is printed" "am62p-deqp-images: YAKOGL_MSAA_FBO=0 (default)" "$out"
check "arm unset: the resolved value in the image's log" "CONFIG_YAKOGL_MSAA_FBO resolved 0 (asked 0)" "$(cat "$T/msaau/img1-t.log")"
out=$(YAKOGL_MSAA_FBO=1 "$S" "$T/msaa.txt" "$T/msaa1" t 2>&1); rc=$?
[ "$rc" = 0 ] && ok "arm 1: sweep rc 0" || bad "arm 1: rc=$rc: $out"
check "row 1 of an unlabelled table: west gets its filter" '-DCONFIG_DEQP_CASE="dEQP-GLES2.a.*"' "$(cat "$T/msaa1/img1-t/zephyr/zephyr.bin")"
absent "row 1 of an unlabelled table: no MRT4" "CONFIG_PVR_DEQP_MRT4" "$(cat "$T/msaa1/img1-t/zephyr/zephyr.bin")"
check "row 1 of an unlabelled table: the dry run shows its filter" "1 img1-t dEQP-GLES2.a.*" "$("$S" --dry-run "$T/msaa.txt" "$T/msaa1" t 2>&1)"
check "arm 1: west gets the Kconfig on" "-DCONFIG_YAKOGL_MSAA_FBO=y" "$(cat "$T/msaa1/img1-t/zephyr/zephyr.bin")"
check "arm 1: printed" "am62p-deqp-images: YAKOGL_MSAA_FBO=1 (set)" "$out"
check "arm 1: built" "img1 rc=0 bin=" "$out"
check "arm 1: the resolved value in the image's log" "CONFIG_YAKOGL_MSAA_FBO resolved 1 (asked 1)" "$(cat "$T/msaa1/img1-t.log")"
out=$(YAKOGL_MSAA_FBO=0 "$S" "$T/msaa.txt" "$T/msaa0" t 2>&1); rc=$?
[ "$rc" = 0 ] && ok "arm 0: sweep rc 0" || bad "arm 0: rc=$rc: $out"
check "arm 0: west gets the Kconfig off" "-DCONFIG_YAKOGL_MSAA_FBO=n" "$(cat "$T/msaa0/img1-t/zephyr/zephyr.bin")"
check "arm 0: built" "img1 rc=0 bin=" "$out"
mkdir -p "$T/work3m/cts" "$T/work3m/build/modules/gles3" && : > "$T/work3m/build/modules/gles3/libdeqp-gles3-package.a"
printf 'dEQP-GLES3.a.*\n' > "$T/msaa3.txt"
# gles3 images are built from mustpass cases only (am62p-deqp-images.sh): a small list stands in
printf 'dEQP-GLES3.a.one\ndEQP-GLES3.a.two\ndEQP-GLES3.b.three\n' > "$T/mp3.txt"
export MUSTPASS=$T/mp3.txt
out=$(DEQP_MODULE=gles3 DEQP_WORK=$T/work3m "$S" "$T/msaa3.txt" "$T/msaa3u" t 2>&1); rc=$?
a=$(cat "$T/msaa3u/img1-t/zephyr/zephyr.bin" 2>&1)
[ "$rc" = 0 ] && [ "$(printf '%s\n' "$a" | grep -o 'CONFIG_YAKOGL_MSAA_FBO=[yn]')" = CONFIG_YAKOGL_MSAA_FBO=y ] \
    && ok "gles3 arm unset: the module's one =y" || bad "gles3 arm unset: rc=$rc: $a"
out=$(DEQP_MODULE=gles3 DEQP_WORK=$T/work3m YAKOGL_MSAA_FBO=0 "$S" "$T/msaa3.txt" "$T/msaa30" t 2>&1); rc=$?
a=$(cat "$T/msaa30/img1-t/zephyr/zephyr.bin" 2>&1)
[ "$rc" = 0 ] && [ "$(printf '%s\n' "$a" | grep -o 'CONFIG_YAKOGL_MSAA_FBO=[yn]')" = CONFIG_YAKOGL_MSAA_FBO=n ] \
    && ok "gles3 arm 0: one =n, the 1x arm" || bad "gles3 arm 0: rc=$rc: $a"
check "gles3 arm 0: built" "img1 rc=0 bin=" "$out"
check "gles3: the image's cases are the mustpass cases its row matches, as a Kconfig fragment" \
    'CONFIG_DEQP_CASE="dEQP-GLES3.a.one,dEQP-GLES3.a.two"' "$(cat "$T/msaa30/case-conf/img1-t.conf" 2>&1)"
check "gles3 --cases: '<N> <case>' per mustpass case, none outside the list" "$(printf '1 dEQP-GLES3.a.one\n1 dEQP-GLES3.a.two')" \
    "$(DEQP_MODULE=gles3 "$S" --cases "$T/msaa3.txt" "$T/msaa3c" t 2>&1)"
printf 'dEQP-GLES3.none.*\n' > "$T/msaa3n.txt"
out=$(DEQP_MODULE=gles3 DEQP_WORK=$T/work3m "$S" "$T/msaa3n.txt" "$T/msaa3n" t 2>&1); rc=$?
[ "$rc" = 2 ] && [ ! -e "$T/msaa3n/img1-t" ] && check "gles3: a row matching no mustpass case is refused, nothing built" \
    "matches no case of" "$out" || bad "gles3 row without mustpass cases: rc=$rc: $out"
unset MUSTPASS
printf 'dEQP-GLES2.NOMSAA.*\n' > "$T/msaad.txt"
out=$(YAKOGL_MSAA_FBO=1 "$S" "$T/msaad.txt" "$T/msaad" t 2>&1); rc=$?
[ "$rc" = 1 ] && check "arm 1, symbol dropped by Kconfig: rc=not-msaa-config, exit 1" "img1 rc=not-msaa-config" "$out" || bad "arm 1 dropped: rc=$rc: $out"
out=$(YAKOGL_MSAA_FBO=2 "$S" "$T/msaa.txt" "$T/msaax" t 2>&1); rc=$?
[ "$rc" = 2 ] && [ ! -e "$T/msaax/img1-t" ] && ok "arm 2: rc 2 before image 1 is built" || bad "arm 2: rc=$rc: $out"
check "arm 2 names the variable" "YAKOGL_MSAA_FBO must be 0 or 1" "$out"
out=$(cd "$REPO_ROOT" && BOARD_STAGE_DRY_RUN=1 tools/cts/board-stage.sh am62p gles3 2>&1); rc=$?
[ "$rc" = 0 ] && absent "board-stage, arm unset: no msaa directory" "-msaa" "$out" || bad "board-stage arm unset: rc=$rc: $out"
out=$(cd "$REPO_ROOT" && BOARD_STAGE_DRY_RUN=1 DEQP_PVR_INSTANCE_DIVISOR=1 YAKOGL_MSAA_FBO=1 tools/cts/board-stage.sh am62p gles3 2>&1); rc=$?
n=$(printf '%s\n' "$out" | grep -c -- '-idiv1-msaa1')
[ "$rc" = 0 ] && [ "$n" = 2 ] && ok "board-stage arm 1: build and record directory end in -idiv1-msaa1" || bad "board-stage msaa1: rc=$rc n=$n: $out"
check "board-stage arm 1: the dry run echoes the arm on the command" "YAKOGL_MSAA_FBO=1 DEQP_PVR_NATIVE_3D" "$out"
check "board-stage arm 1: the dry run prints the arm" "msaa-fbo: 1" "$out"
out=$(cd "$REPO_ROOT" && BOARD_STAGE_DRY_RUN=1 YAKOGL_MSAA_FBO=2 tools/cts/board-stage.sh am62p gles3 2>&1); rc=$?
[ "$rc" = 2 ] && check "board-stage refuses msaa arm 2 (rc 2)" "YAKOGL_MSAA_FBO must be 0 or 1" "$out" || bad "board-stage msaa 2: rc=$rc: $out"

echo
checks_end || fail=$((fail + 1))
if [ "$fail" = 0 ]; then echo "images-selftest: all checks passed"; else echo "images-selftest: $fail check(s) FAILED"; exit 1; fi
