#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# imx8mp-deqp-build.sh - dEQP stage 2 for the Verdin iMX8M Plus: one Zephyr image of the deqp sample
# (driver/samples/zephyr/deqp), from this checkout, linked against the stage-1 build.
#
#   tools/cts/imx8mp-deqp-build.sh <name> <default case filter> [<Kconfig fragment>]
#   tools/cts/imx8mp-deqp-build.sh <name> <default case filter> --table <table file>
#   tools/cts/imx8mp-deqp-build.sh fbo-1234abcd 'dEQP-GLES2.info.*' table.conf
#   tools/cts/imx8mp-deqp-build.sh wt-1234abcd 'dEQP-GLES2.info.*' --table tools/cts/imx8mp-full-tree.txt
#
# <Kconfig fragment> usually holds CONFIG_DEQP_CASE_TABLE="filterA;filterB,filterC;..." (the run-time
# selector picks entry i; a ';' inside a -D argument is eaten by CMake, hence a file) and any switches
# (CONFIG_DEQP_PROBE_POINTS, CONFIG_DEQP_SNVS_ADDRESS, CONFIG_YAKOGL_GC_CARVEOUT_FILL, ...; the
# GC7000's masked clear is the library's default now, its image switch is gone). A
# conformance image takes no switch: REPORT_ES2 on, the compiler, no precompiled table, as the
# sample's prj.conf and boards/*.conf leave them (tools/cts/check-deqp-images.py checks that).
# --table: one dEQP filter per line ('#' lines and blank lines skipped), the form of
# tools/cts/imx8mp-full-tree.txt: the lines joined with ';' become CONFIG_DEQP_CASE_TABLE in
# $IMX8MP_IMG_OUT/<name>.table.conf, the fragment then used. That image runs every row by its
# selector: `TREE_IMAGE=<image> tools/board.sh imx8mp tree <table> <outdir>` (the step the old
# i.MX8MP tree runner did before its jumps, moved here in Step 1 of driver/docs/one-method.md).
# DEQP_MODULE=gles3 builds the dEQP-GLES3 image (-DDEQP_MODULE=gles3 -DCONFIG_DEQP_REPORT_ES2=n
# -DCONFIG_YAKOGL_REPORT_ES2=n: the library reports ES 3.0; DEQP_STAGE1 must
# be a stage 1 built with DEQP_MODULE=gles3) and filters like dEQP-GLES3.info.*; the gles2 default is unchanged.
# tools/cts/imx8mp-gles3-tree.txt is the whole GLES3 mustpass as table rows (docs/es3/board-recipe-imx8mp.md).
# Name the image after the commit it is built from: a result is reported against that hash.
#
# Armadillo-X2: IMX8MP_BOARD=x2 builds armadillo_x2/mimx8ml8/a53 into $IMX8MP_OUT/x2/<name> (imx8mp-env.sh; the
# stage 1 is shared, DEQP_STAGE1 as before). The image has CONFIG_GC_BOARD_WDOG_SELF_ARM=y as the board's run needs
# (WDOG_SELF_ARM=0 turns it off). The console is UART2 from the sample's board conf: IMX8MP_CONSOLE=1 is refused.
# MSAA_FBO=1 adds driver/samples/zephyr/deqp/msaa-fbo.conf (the crate's msaa-fbo feature: 4x framebuffer objects) to
# the EXTRA_CONF_FILE list, after the fragment and the console file; MSAA_FBO=0 leaves it out. Unset, it is 1 for the
# X2's GLES3 image (IMX8MP_BOARD=x2 with DEQP_MODULE=gles3) and 0 for every other board and module. i.MX8MP images
# run on the Armadillo-X2 (IMX8MP_BOARD=x2) while the Verdin i.MX8MP is away.
# NXP i.MX 8M Nano EVK: IMX8MP_BOARD=imx8mn builds imx8m_nano_evk/mimx8mn6/a53 into $IMX8MP_OUT/imx8mn/<name> with the
# vivante-imx8mn profile (IMX8MN_ARGS of imx8mp-env.sh) and, as the sample has no file of its own for the board yet, the
# Armadillo-X2's board file (same SoC and GPU; the 256 MiB image RAM at 0x60000000 and the PSCI reset match). Same
# watchdog default and console rule as the X2.
# DRYRUN=1 prints the west command and builds nothing (the table form still writes its fragment only when not dry).
#
# Needs: the variables of imx8mp-env.sh (Zephyr part) and DEQP_STAGE1 (from imx8mp-deqp-stage1.sh).
# Output: $IMX8MP_IMG_OUT/<name>/zephyr/zephyr.bin, log $IMX8MP_IMG_OUT/<name>.log.
set -u
# absolute, resolved before the cd to the Zephyr workspace below: the script
# is documented as `tools/cts/imx8mp-deqp-build.sh ...` (a relative path that
# stops resolving after that cd), and it runs tools/cts/check-deqp-images.py
# after the build from here.
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/imx8mp-env.sh"
# leading --gles3: DEQP_MODULE=gles3 with the gles3 stage 1 of imx8mp-deqp-stage1.sh gles3
# ($DEQP_STAGE1_GLES3, default $IMX8MP_OUT/deqp-stage1-gles3), for callers that cannot set variables.
if [ "${1:-}" = --gles3 ]; then
	shift
	: "${IMX8MP_OUT:?IMX8MP_OUT is not set}"
	export DEQP_MODULE=gles3
	export DEQP_STAGE1=${DEQP_STAGE1_GLES3:-$IMX8MP_OUT/deqp-stage1-gles3}
fi
[ $# -ge 2 ] || { echo "usage: $0 [--gles3] <name> <case filter> [<Kconfig fragment> | --table <table file>]" >&2; exit 2; }
dry=${DRYRUN:-0}
if [ "$dry" != 1 ]; then
	imx8mp_zephyr_env
	imx8mp_need DEQP_STAGE1
fi
name=$1; filter=$2; frag=${3:-}
if [ "$frag" = --table ]; then
	table=${4:?--table needs a table file}
	[ -f "$table" ] || { echo "imx8mp: $table not found" >&2; exit 2; }
	frag=$IMX8MP_IMG_OUT/$name.table.conf
	[ "$dry" = 1 ] || printf 'CONFIG_DEQP_CASE_TABLE="%s"\n' "$(grep -vE '^[[:space:]]*(#|$)' "$table" | paste -sd';' -)" > "$frag"
	echo "imx8mp: $(grep -cvE '^[[:space:]]*(#|$)' "$table") table rows -> $frag"
fi
extra=()
if [ -n "$frag" ]; then
	frag=$(cd "$(dirname "$frag")" && pwd)/$(basename "$frag")
	[ -f "$frag" ] || [ "$dry" = 1 ] || { echo "imx8mp: $frag not found" >&2; exit 2; }
	extra=(-DEXTRA_CONF_FILE="$frag")
fi
# IMX8MP_CONSOLE=1: the UART3 console fragment (the board devicetree already makes uart3 the console)
if [ "${IMX8MP_CONSOLE:-}" = 1 ] && [ "${IMX8MP_BOARD:-}" = x2 ]; then
	echo "imx8mp: IMX8MP_CONSOLE=1 is the Verdin's UART3; the X2's console is UART2 (the sample's board conf)" >&2; exit 2
fi
if [ "${IMX8MP_CONSOLE:-}" = 1 ] && [ "${IMX8MP_BOARD:-}" = imx8mn ]; then
	echo "imx8mp: IMX8MP_CONSOLE=1 is the Verdin's UART3; the i.MX 8M Nano EVK's console is UART2 (its devicetree)" >&2; exit 2
fi
if [ "${IMX8MP_BOARD:-}" = imx8mn ]; then
	nanoconf=$YAKOGL_DIR/driver/samples/zephyr/deqp/boards/imx8m_nano_evk_mimx8mn6_a53.conf
	if [ ${#extra[@]} -gt 0 ]; then
		extra=(-DEXTRA_CONF_FILE="${extra[0]#-DEXTRA_CONF_FILE=};$nanoconf")
	else
		extra=(-DEXTRA_CONF_FILE="$nanoconf")
	fi
fi
if [ "${IMX8MP_CONSOLE:-}" = 1 ]; then
	con=$HERE/imx8mp-console.conf
	[ -f "$con" ] || { echo "imx8mp: $con not found" >&2; exit 2; }
	if [ ${#extra[@]} -gt 0 ]; then
		extra=(-DEXTRA_CONF_FILE="$frag;$con")
	else
		extra=(-DEXTRA_CONF_FILE="$con")
	fi
fi
msaa_fbo=${MSAA_FBO:-}
if [ -z "$msaa_fbo" ] && [ "${IMX8MP_BOARD:-}" = x2 ] && [ "${DEQP_MODULE:-gles2}" = gles3 ]; then msaa_fbo=1; fi
if [ "$msaa_fbo" = 1 ]; then
	msaa=$YAKOGL_DIR/driver/samples/zephyr/deqp/msaa-fbo.conf
	if [ ${#extra[@]} -gt 0 ]; then
		extra=(-DEXTRA_CONF_FILE="${extra[0]#-DEXTRA_CONF_FILE=};$msaa")
	else
		extra=(-DEXTRA_CONF_FILE="$msaa")
	fi
fi
modargs=()
case "${DEQP_MODULE:-gles2}" in
	gles2) ;;
	gles3)
		# both: YAKOGL_REPORT_ES2 is default y, so DEQP_REPORT_ES2=n alone (no select) still reports ES 2.0
		modargs=(-DDEQP_MODULE=gles3 -DCONFIG_DEQP_REPORT_ES2=n -DCONFIG_YAKOGL_REPORT_ES2=n)
		[ "$dry" = 1 ] || [ -f "$DEQP_STAGE1/build/modules/gles3/libdeqp-gles3-package.a" ] || { echo "imx8mp: $DEQP_STAGE1 has no gles3 stage 1 (DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh)" >&2; exit 2; } ;;
	*) echo "imx8mp: DEQP_MODULE must be gles2 or gles3, not '$DEQP_MODULE'" >&2; exit 2 ;;
esac
unset DEQP_GL_CONFIG_NAME   # the Kconfig default reads it; a fragment says it explicitly
# the X2's run needs "gc_wdog_arm: armed" (tools/board.sh x2); the Verdin's sample conf has its own setting
if { [ "${IMX8MP_BOARD:-}" = x2 ] || [ "${IMX8MP_BOARD:-}" = imx8mn ]; } && [ "${WDOG_SELF_ARM:-1}" != 0 ]; then modargs+=(-DCONFIG_GC_BOARD_WDOG_SELF_ARM=y); fi
if [ "${IMX8MP_BOARD:-}" = imx8mn ]; then modargs+=("${IMX8MN_ARGS[@]}"); fi
cmd=(west build -p always -b "$BOARD" -d "$IMX8MP_IMG_OUT/$name" "$YAKOGL_DIR/driver/samples/zephyr/deqp" --
	-DZEPHYR_MODULES="${ZEPHYR_MODULES:-}"
	-DDEQP_SRC="${DEQP_STAGE1:-}/cts" -DDEQP_BUILD="${DEQP_STAGE1:-}/build"
	-DCONFIG_DEQP_CASE="\"$filter\"" ${modargs[@]+"${modargs[@]}"} ${extra[@]+"${extra[@]}"})
if [ "$dry" = 1 ]; then printf '%q ' "${cmd[@]}"; echo; exit 0; fi
cd "$ZEPHYR_WS" || exit 1
"${cmd[@]}" > "$IMX8MP_IMG_OUT/$name.log" 2>&1
rc=$?
echo "rc=$rc"
grep -E " error|Error" "$IMX8MP_IMG_OUT/$name.log" | head -10
if [ "${DEQP_MODULE:-gles2}" = gles3 ]; then
	# conformance for GLES3: the compiler, no precompiled tier, neither REPORT_ES2 y (Kconfig writes "# CONFIG_X is not set")
	python3 "$HERE/check-deqp-images.py" --config "$IMX8MP_IMG_OUT/$name/zephyr/.config" --gles3 2>&1 || echo "imx8mp: warning: not a conformance image"
	exit $rc
fi
grep -E "DEQP_REPORT_ES2=y" "$IMX8MP_IMG_OUT/$name/zephyr/.config" 2>/dev/null || echo "imx8mp: warning: the image does not report ES 2.0"
# conformance: the compiler, REPORT_ES2, no precompiled tier (a fragment that asks for another is a measurement image)
python3 "$HERE/check-deqp-images.py" --config "$IMX8MP_IMG_OUT/$name/zephyr/.config" 2>&1 || echo "imx8mp: warning: not a conformance image"
exit $rc
