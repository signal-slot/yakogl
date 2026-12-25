#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Stage 2 of dEQP on Zephyr for a board whose tree runs one image per row:
# one driver/samples/zephyr/deqp image per "# image <LABEL>:" block of a
# table, from this checkout as it is (Step 1 of driver/docs/one-method.md:
# running and tallying the images is tools/board.sh <board> tree). The
# per-board names call it with their board:
#   tools/cts/pi4-deqp-images.sh   rpi_4b     (Raspberry Pi 4, V3D)
#   tools/cts/pi5-deqp-images.sh   rpi_5      (Raspberry Pi 5, V3D 7.1)
#   tools/cts/t6-deqp-images.sh    nanopc_t6  (NanoPC-T6, Mali-G610: it gives
#                                  this script a one-row table, the one image
#                                  whose case slot it writes per row)
#   tools/cts/imx95-deqp-images.sh verdin_imx95/mimx9596/a55  (Verdin iMX95,
#                                  Mali-G310)
#   tools/cts/ok3572-deqp-images.sh ok3572_c  (Forlinx OK3572-C, Mali-G310:
#                                  as the T6, a one-row table, the one image
#                                  whose case slot it writes per row)
# The AM62P has its own builder (am62p-deqp-images.sh): its filter files may
# have rows without a label, and it reports on stdout (build.out).
#
#   tools/cts/deqp-tree-images.sh <board> [--dry-run] [--keep-going] <table> <img-dir> [LABEL...]
#
# <board>    rpi_4b, rpi_5, nanopc_t6, verdin_imx95/mimx9596/a55 or ok3572_c,
#            the Zephyr board (the arms below)
# <table>    tools/cts/pi4-full-tree.txt's form: each CONFIG_DEQP_CASE line is
#            preceded by "# image <LABEL>: ..."; a marker saying
#            "(with texture-2048.conf)" adds -DEXTRA_CONF_FILE=texture-2048.conf;
#            "(with ms4.conf)" adds ms4.conf, the 4x multisampled render
#            config rgba8888d24s8ms4 (the image is then checked as a
#            multisample image: check-deqp-images.py --ms4).
#            A marker "(with CONFIG_V3D_DEQP_MRT4=y)" (rpi_4b only, as the
#            AM62P tables' "(with CONFIG_PVR_DEQP_MRT4=y)" in
#            am62p-deqp-images.sh) builds that image with
#            -DCONFIG_V3D_DEQP_MRT4=y, the four-draw-buffer knob
#            (driver/samples/zephyr/deqp/Kconfig); --dry-run shows it as
#            [-DCONFIG_V3D_DEQP_MRT4=y]. A row without the marker is built as before.
#            tools/cts/pi4-gles3-tree.txt is the Pi 4's dEQP-GLES3 tree
#            (DEQP_MODULE=gles3), tools/cts/pi5-full-tree.txt the Pi 5's
#            dEQP-GLES2 tree, tools/cts/mali-gles2-tree.txt the T6's
#            dEQP-GLES2 tree (the Verdin iMX95 builds the same rows: the
#            back end and its compiler are the T6's).
# <img-dir>  one build directory per label, <img-dir>/<LABEL>/ (cmake -GNinja,
#            ninja, the board above). A directory that exists is refused, never
#            reused. After each image the line
#            "<LABEL> rc=<rc> sha256=<hash or none> build=<string in the image>"
#            goes to <img-dir>/<LABEL>.built: the file `board.sh <board> tree`
#            waits for (TREE_IMAGE_DIR=<img-dir>), so a tree can start while
#            later images still build.
# LABEL...   build only these images (all when none).
# --keep-going  build every selected image even after one failed. Without it
#            the build stops at the first image that failed (below).
# V3D_DEQP_MRT4=1 (environment, rpi_4b only): every image gets
#            -DCONFIG_V3D_DEQP_MRT4=y, as if each row carried the marker above
#            (unset or 0: only the marked rows get it). Other boards refuse it.
# MSAA_FBO=1 (environment): every image also gets msaa-fbo.conf
#            (driver/samples/zephyr/deqp/msaa-fbo.conf: the crate's msaa-fbo
#            feature), in the same -DEXTRA_CONF_FILE list as
#            texture-2048.conf ("texture-2048.conf;msaa-fbo.conf"). Unset: 1 for
#            rpi_4b with DEQP_MODULE=gles3 (the V3D 4.2 dEQP-GLES3 images, the
#            Pi 4 and the reTerminal / CM4: the 4x framebuffer path,
#            docs/notes/v3d-msaa-es3.md), 0 for every other board and for
#            gles2. 0: the image is built without msaa-fbo (GL_MAX_SAMPLES 0).
#            A table for it: tools/cts/msaa-gles3-tree.txt.
#            (i.MX8MP images run on the Armadillo-X2 while the Verdin i.MX8MP is
#            away: imx8mp-deqp-build.sh, not this script.)
# MALI_SHADER_NIR=1|0 (environment, Mali boards only: nanopc_t6,
#            verdin_imx95/mimx9596/a55, ok3572_c): the Mali compile path.
#            Unset: nothing changes, the image has the Kconfig default
#            (CONFIG_YAKOGL_MALI_SHADER_NIR=y, the shader NIR path). 1: every
#            image also gets mali-shader-nir.conf (the same symbol =y, named);
#            0: every image gets mali-old-walks.conf (=n, the crate's
#            mali-old-walks: the old walks alone, until they are removed), in
#            the same -DEXTRA_CONF_FILE list. Another value, or 0/1 on another
#            board: refused (exit 2). t6-deqp-images.sh passes it to its one
#            image and records it for the slice.
# --dry-run  print "<LABEL> <filter>" per selected image, followed by
#            " [<the cmake arguments this image gets beyond the common ones>]"
#            when there are any (texture-2048.conf's, DEQP_MODULE=gles3's), and
#            build nothing; needs none of the environment below.
#
# Environment (nothing defaults to a path on one machine):
#   ZEPHYR_WS   the west workspace ($ZEPHYR_WS/zephyr is ZEPHYR_BASE)
#   DEQP_WORK   stage 1 for the board (tools/cts/cts-build-zephyr.sh WORK=,
#               BOARD=<board>, MODULE=$DEQP_MODULE): $DEQP_WORK/cts and
#               $DEQP_WORK/build
#   DEQP_MODULE gles2 (default) or gles3: the dEQP package, as for
#               am62p-deqp-images.sh. gles3 needs a stage 1 built with
#               MODULE=gles3 as DEQP_WORK (each module its own WORK) and builds
#               every image with -DDEQP_MODULE=gles3 -DCONFIG_DEQP_REPORT_ES2=n
#               -DCONFIG_YAKOGL_REPORT_ES2=n: the context reports ES 3.0
#               (deqp/Kconfig says DEQP_REPORT_ES2=y for dEQP-GLES2; a
#               command-line CONFIG_ is merged after prj.conf and wins), and
#               the post-build conformance check runs with --gles3. gles2 adds
#               no argument and checks for ES 2.0, as before.
#   ZEPHYR_SDK_INSTALL_DIR as for any Zephyr sample; RUSTUP_TOOLCHAIN as for
#               any V3D sample (rpi_4b, rpi_5)
#   WEST_VENV   optional: a venv whose bin/ holds west (zephyr-modules.sh)
#
# Python: the images are built with cmake and ninja, not `west build`, so
# this script does what `west build` does: it gives cmake the interpreter
# west runs with as WEST_PYTHON (zephyr/scripts/west_commands/build.py passes
# its sys.executable; zephyr/cmake/modules/python.cmake takes it). That is the
# interpreter of the `west` found on PATH after WEST_VENV/bin, read from the
# script's first lines: the venv of tools/cts/deps.toml (WEST_VENV, with
# Zephyr's scripts/requirements-base.txt) when that is set. Without
# WEST_PYTHON cmake takes the first "python" on PATH, which can be another
# interpreter: on 2026-12-06 it had no jsonschema and all 76 images failed
# (#25311). Before the first image the script checks that this interpreter
# imports what the Zephyr build imports (west, yaml, jsonschema, elftools);
# if not, it stops (exit 2) and names the interpreter and the missing modules.
#
# Exit status: 0 when every selected image was built (rc=0); 2 when the build
# was refused before the first image (usage, the environment, the python
# above); 1 when an image was not built. An image is not built when its
# .built line says anything but rc=0: cmake or ninja failed (rc=<their
# code>), the conformance check failed (rc=not-conformance), no zephyr.bin
# came out (rc=no_image), its directory existed (rc=exists), its .built file
# could not be written (rc=no_record), or an earlier image failed and
# --keep-going was not given (rc=stopped: each selected image after the failed
# one gets this line, so a tree that waits for its .built file goes on). At
# the end the script prints on stderr "<name>: <n> of <m> image(s) not built:"
# and one line per such image, "<LABEL> rc=<rc> log <img-dir>/<LABEL>.log"
# ("<LABEL> rc=stopped (not tried)" for an image after the failed one).
# --keep-going changes only how far the build goes, never the exit status.
# The Mali boards (nanopc_t6, verdin_imx95/mimx9596/a55) also need
# driver/src/fw/mali_csffw_blob.h in this checkout (made from the board's CSF
# firmware by driver/tools/mkmalifw.sh, never committed; the G310's is the
# G610's file, tools/cts/deps.toml MALI_CSFFW), and build with
# -DYAKOGL_WERROR=ON, as the gate's Mali rows do. The OK3572-C (ok3572_c)
# is a Mali board whose image build makes that header itself, in the image's
# build directory, from the file MALI_CSFFW names or the dependency layout's
# (driver/zephyr/lib/board/CMakeLists.txt): nothing is asked of the checkout,
# and an image without a firmware fails with cmake's message in its log.
# The Pi 5 (rpi_5) builds
# with -DYAKOGL_WERROR=ON too: its V3D 7.1 branch of the deqp sample is new
# and held to -Werror from the start (docs/notes/rpi5-deqp-glmark2.md, 3.2).
#
# What an image is and how it is started are separate: this script builds
# zephyr.bin and writes the .built line, nothing else. The boot route is the
# run script's (tools/board.sh <board> tree): a kexec out of Armbian on the
# NanoPC-T6, U-Boot's `go` at the image's load address on the Verdin iMX95
# (0xd0000000, zephyr,sram of the board's devicetree) and on the OK3572-C
# (0x60000000). Nothing here depends on any of them.
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
ZBOARD=${1:-}
# Per board: NAME prefixes every message; BOARD_ARGS go to every image's
# cmake; BUILD_DEF is the define in build.ninja that carries the build string
# the image prints (the .built line's build= field); MALI_FW=1: every image
# embeds the Mali's CSF firmware header from the checkout
# (driver/src/fw/mali_csffw_blob.h), which must be there before the first.
case "$ZBOARD" in
rpi_4b) NAME=pi4-deqp-images BOARD_ARGS=() BUILD_DEF=V3D_BUILD MALI_FW=0 ;;
rpi_5) NAME=pi5-deqp-images BOARD_ARGS=(-DYAKOGL_WERROR=ON) BUILD_DEF=V3D_BUILD MALI_FW=0 ;;
nanopc_t6) NAME=t6-deqp-images BOARD_ARGS=(-DYAKOGL_WERROR=ON) BUILD_DEF=T6_DEQP_BUILD MALI_FW=1 ;;
verdin_imx95/mimx9596/a55) NAME=imx95-deqp-images BOARD_ARGS=(-DYAKOGL_WERROR=ON) BUILD_DEF=VI95_DEQP_BUILD MALI_FW=1 ;;
ok3572_c) NAME=ok3572-deqp-images BOARD_ARGS=(-DYAKOGL_WERROR=ON) BUILD_DEF=OK3572_DEQP_BUILD MALI_FW=0 ;;
*) echo "deqp-tree-images: the board must be rpi_4b, rpi_5, nanopc_t6, verdin_imx95/mimx9596/a55 or ok3572_c, not '$ZBOARD'" >&2; exit 2 ;;
esac
shift
die() { echo "$NAME: $*" >&2; exit 2; }
DRY=0 KEEP=0
while [ $# -gt 0 ]; do
	case "$1" in
	--dry-run) DRY=1; shift ;;
	--keep-going) KEEP=1; shift ;;
	--*) die "unknown option $1" ;;
	*) break ;;
	esac
done
[ $# -ge 2 ] || die "usage: $0 $ZBOARD [--dry-run] [--keep-going] <table> <img-dir> [LABEL...]"
TREE=$1 OUT=$2
shift 2
[ -f "$TREE" ] || die "no table $TREE"
DEQP_MODULE=${DEQP_MODULE:-gles2}
case "$DEQP_MODULE" in
	gles2) MODARGS=() ;;
	gles3) MODARGS=(-DDEQP_MODULE=gles3 -DCONFIG_DEQP_REPORT_ES2=n -DCONFIG_YAKOGL_REPORT_ES2=n) ;;
	*) die "DEQP_MODULE must be gles2 or gles3, not '$DEQP_MODULE'" ;;
esac
# MSAA_FBO: unset is on for the V3D 4.2 gles3 images and off elsewhere
if [ "$ZBOARD" = rpi_4b ] && [ "$DEQP_MODULE" = gles3 ]; then MSAA_FBO=${MSAA_FBO:-1}; else MSAA_FBO=${MSAA_FBO:-0}; fi
case "$MSAA_FBO" in 0 | 1) ;; *) die "MSAA_FBO must be 0 or 1, not '$MSAA_FBO'" ;; esac
# "<LABEL>\t<conf or ->\t<filter>" per image, in file order.
images() {
	awk '/^# image [A-Za-z0-9]+:/ { l = $3; sub(/:$/, "", l); c = ($0 ~ /\(with texture-2048\.conf\)/) ? "texture-2048.conf" : ($0 ~ /\(with ms4\.conf\)/) ? "ms4.conf" : "-"
	       m = ($0 ~ /\(with CONFIG_V3D_DEQP_MRT4=y\)/) ? "y" : "-"; next }
	     /^[[:space:]]*(#|$)/ { next }
	     { if (l == "") { print "filter line without a label: " $0 > "/dev/stderr"; exit 1 }
	       print l "\t" c "\t" m "\t" $0; l = ""; m = "-" }' "$TREE"
}
selected() { # the images, narrowed to the labels given (all when none)
	local want=" $* "
	images | while IFS=$'\t' read -r l c m f; do
		# an if, not an && list: under pipefail the loop's status was the last
		# row's failed test, so a selective build exited 1 with every image
		# built (found by the Pi 4 stage 1 session, 2026-10-08)
		if [ $# -eq 0 ] || [[ $want == *" $l "* ]]; then printf '%s\t%s\t%s\t%s\n' "$l" "$c" "$m" "$f"; fi
	done
}
# row_args CONF [MRT4]: EXTRA = the cmake arguments of one image beyond the common ones
row_args() {
	EXTRA=("${MODARGS[@]}")
	local confs=
	[ "$1" = - ] || confs=$1
	[ "$MSAA_FBO" != 1 ] || confs=${confs:+$confs;}msaa-fbo.conf
	case "${MALI_SHADER_NIR:-}" in
	1) confs=${confs:+$confs;}mali-shader-nir.conf ;;
	0) confs=${confs:+$confs;}mali-old-walks.conf ;;
	esac
	[ -z "$confs" ] || EXTRA+=("-DEXTRA_CONF_FILE=$confs")
	[ "${2:--}" = - ] && [ "${V3D_DEQP_MRT4:-0}" != 1 ] || EXTRA+=(-DCONFIG_V3D_DEQP_MRT4=y)
	return 0
}
# the knob is the Pi 4's (V3D): a marker or V3D_DEQP_MRT4=1 on another board is refused
if [ "$ZBOARD" != rpi_4b ]; then
	[ "${V3D_DEQP_MRT4:-0}" != 1 ] || die "V3D_DEQP_MRT4=1 is for rpi_4b, not $ZBOARD"
	! grep -q 'CONFIG_V3D_DEQP_MRT4' "$TREE" || die "$TREE names CONFIG_V3D_DEQP_MRT4, a knob of rpi_4b, not $ZBOARD"
fi
# the shader NIR switch is the Mali back end's (Kconfig: depends on YAKOGL_GPU_MALI)
case "${MALI_SHADER_NIR:-}" in
'' | 0 | 1) ;;
*) die "MALI_SHADER_NIR='$MALI_SHADER_NIR': 1 (mali-shader-nir.conf), 0 (mali-old-walks.conf) or unset (the Kconfig default)" ;;
esac
case "$ZBOARD" in
nanopc_t6 | verdin_imx95/mimx9596/a55 | ok3572_c) ;;
*) [ -z "${MALI_SHADER_NIR:-}" ] || die "MALI_SHADER_NIR=$MALI_SHADER_NIR is for the Mali boards, not $ZBOARD" ;;
esac

if [ "$DRY" = 1 ]; then
	images > /dev/null || exit 2
	selected "$@" | while IFS=$'\t' read -r l c m f; do
		row_args "$c" "$m"
		if [ ${#EXTRA[@]} -gt 0 ]; then echo "$l $f [${EXTRA[*]}]"; else echo "$l $f"; fi
	done
	exit 0
fi

# west_python: the interpreter the `west` on PATH runs with (the header's
# Python paragraph), from its first line: "#!/abs/python", "#!/usr/bin/env
# python3", or the "#!/bin/sh" trampoline pip writes for a long or spaced
# path, whose second line is: '''exec' "/abs/python" "$0" "$@"
west_python() {
	local w l1='' l2='' py=''
	w=$(command -v west) || die "west not on PATH (set WEST_VENV to the venv that holds west: tools/cts/deps.toml WEST_VENV)"
	{ IFS= read -r l1; IFS= read -r l2; } < "$w"
	case "$l1" in
	'#!/bin/sh'*) [[ $l2 =~ ^\'\'\'exec\'\ \"([^\"]+)\" ]] && py=${BASH_REMATCH[1]} ;;
	'#!'*)
		read -r py l2 <<< "${l1#\#!}"
		if [[ $py == */env ]]; then read -r py _ <<< "$l2"; py=$(command -v -- "$py"); fi ;;
	esac
	[ -n "$py" ] && [ -x "$py" ] ||
		die "cannot tell which python $w runs with (its first line: '$l1'); cmake must get the interpreter west runs with"
	echo "$py"
}
# The modules the Zephyr build imports from the interpreter cmake is given:
# west (cmake/modules/west.cmake), yaml and jsonschema (scripts/
# zephyr_module.py, list_boards.py, the devicetree scripts) and elftools
# (scripts/build/gen_offset_header.py, elf_parser.py). All of them come with
# zephyr/scripts/requirements-base.txt.
PY_MODULES=(west yaml jsonschema elftools)
# check_python PY: PY imports each of PY_MODULES, or exit 2 naming the missing ones
check_python() {
	local missing
	missing=$(cd / && "$1" -c 'import importlib.util, sys
print(" ".join(m for m in sys.argv[1:] if importlib.util.find_spec(m) is None))' "${PY_MODULES[@]}") ||
		die "the python west runs with ($1) does not run"
	[ -z "$missing" ] ||
		die "the python west runs with ($1) cannot import: $missing. Install zephyr/scripts/requirements-base.txt into it, or set WEST_VENV to the venv of tools/cts/deps.toml (WEST_VENV). Nothing was built."
}

cmd_build() {
	[ $# -ge 1 ] || die "usage: <img-dir> [LABEL...]"
	local OUT=$1; shift
	: "${ZEPHYR_WS:?set ZEPHYR_WS}"; : "${DEQP_WORK:?set DEQP_WORK (stage 1 for $ZBOARD)}"
	[ -d "$DEQP_WORK/cts" ] && [ -f "$DEQP_WORK/build/modules/$DEQP_MODULE/libdeqp-$DEQP_MODULE-package.a" ] ||
		die "$DEQP_WORK is not a $DEQP_MODULE stage 1 (cts-build-zephyr.sh MODULE=$DEQP_MODULE BOARD=$ZBOARD)"
	# the Mali's CSF firmware is embedded in every image of a Mali board;
	# without the header no image can build, so refuse before the first one
	if [ "$MALI_FW" = 1 ] && [ ! -f "$REPO/driver/src/fw/mali_csffw_blob.h" ]; then
		die "driver/src/fw/mali_csffw_blob.h missing: make it from the board's CSF firmware with driver/tools/mkmalifw.sh <mali_csffw.bin> (never commit it)"
	fi
	[ -n "${WEST_VENV:-}" ] && PATH=$WEST_VENV/bin:$PATH
	local PY
	PY=$(west_python) || exit 2
	check_python "$PY"
	export ZEPHYR_BASE=$ZEPHYR_WS/zephyr
	unset DEQP_GL_CONFIG_NAME   # the shared deqp Kconfig default reads it: no multisample config in a sweep image
	local MODS chk=() rows l c f B rc sha build line stop='' n=0 failed=()
	MODS=$("$HERE/zephyr-modules.sh" "$ZEPHYR_WS") || die "zephyr-modules.sh failed"
	[ "$DEQP_MODULE" = gles3 ] && chk=(--gles3)
	rows=$(selected "$@") || die "the rows of $TREE did not resolve"
	mkdir -p "$OUT" || die "cannot create $OUT"
	echo "$NAME: build from $(git -C "$REPO" describe --always --dirty) ($(git -C "$REPO" rev-parse HEAD))"
	echo "$NAME: python $PY (WEST_PYTHON: the interpreter of $(command -v west))"
	[ "$DEQP_MODULE" = gles2 ] || echo "$NAME: DEQP_MODULE=$DEQP_MODULE (${MODARGS[*]})"
	# fed from a here-string, not a pipeline: the loop runs in this shell, so
	# the images it counts as failed reach the exit status
	while IFS=$'\t' read -r l c m f; do
		[ -n "$l" ] || continue
		n=$((n + 1))
		B=$OUT/$l sha=none build=none
		if [ -n "$stop" ]; then
			rc=stopped
		elif [ -e "$B" ]; then
			echo "$l: $B exists, not reused" >&2
			rc=exists
		else
			row_args "$c" "$m"
			{ cmake -GNinja -S "$REPO/driver/samples/zephyr/deqp" -B "$B" "-DBOARD=$ZBOARD" "${BOARD_ARGS[@]}" \
				"-DWEST_PYTHON=$PY" "-DZEPHYR_MODULES=$MODS" "-DDEQP_SRC=$DEQP_WORK/cts" "-DDEQP_BUILD=$DEQP_WORK/build" \
				"${EXTRA[@]}" "-DCONFIG_DEQP_CASE=\"$f\"" && ninja -C "$B"; } > "$B.log" 2>&1 < /dev/null
			rc=$?
			# the resolved Kconfig must still be a conformance image (compiler, the
			# module's REPORT_ES2 answer, no table)
			if [ "$rc" = 0 ]; then
				python3 "$HERE/check-deqp-images.py" --config "$B/zephyr/.config" "${chk[@]}" $([ "$c" = ms4.conf ] && echo --ms4) >> "$B.log" 2>&1 || rc=not-conformance
			fi
			if [ -s "$B/zephyr/zephyr.bin" ]; then
				sha=$(sha256sum "$B/zephyr/zephyr.bin" | cut -d' ' -f1)
				build=$(grep -o "$BUILD_DEF=\\\\\"[^\\\\]*" "$B/build.ninja" | head -1 | sed 's/.*"//')
			elif [ "$rc" = 0 ]; then
				rc=no_image
			fi
		fi
		line="$l rc=$rc sha256=$sha build=${build:-none}"
		# the .built line is the record a tree waits for: one that cannot be
		# written is a failed image
		if ! printf '%s\n' "$line" > "$OUT/$l.built"; then
			rc=no_record line="$l rc=$rc sha256=$sha build=${build:-none}"
			echo "$NAME: cannot write $OUT/$l.built" >&2
		fi
		echo "$line"
		if [ "$rc" = stopped ]; then
			failed+=("$l rc=stopped (not tried)")
		elif [ "$rc" != 0 ]; then
			failed+=("$l rc=$rc log $B.log")
			# without --keep-going the first failure stops the build; the
			# images after it are recorded rc=stopped
			[ "$KEEP" = 1 ] || [ -n "$stop" ] || stop=$l
		fi
	done <<< "$rows"
	[ ${#failed[@]} -eq 0 ] && return 0
	{
		echo "$NAME: ${#failed[@]} of $n image(s) not built:"
		printf '  %s\n' "${failed[@]}"
		[ -z "$stop" ] || echo "$NAME: stopped at $stop (--keep-going builds the images after a failed one)"
	} >&2
	return 1
}

cmd_build "$OUT" "$@"
