# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# imx8mp-env.sh - sourced by the i.MX8MP build scripts (imx8mp-deqp-stage1.sh, imx8mp-deqp-build.sh,
# imx8mp-gltest-build.sh): checks the Zephyr build environment they need and fails with a clear message
# when something is unset. Not meant to be run on its own. Running the images on the board is
# tools/board.sh imx8mp (its board half, BOARD_HOST and the kexec loader, went there in Step 1).
#
# Needs (export them; nothing here has a machine-specific default):
#   ZEPHYR_WS               the west workspace top (the directory holding zephyr/ and .west/); the old
#                           name ZEPHYR_WORKSPACE is still read when ZEPHYR_WS is unset
#   ZEPHYR_VENV             a Python venv with west installed (its bin/activate is sourced)
#   ZEPHYR_SDK_INSTALL_DIR  the Zephyr SDK (1.0.1 was used; the aarch64-zephyr-elf toolchain)
#   IMX8MP_OUT              where images and logs are written (one sub-directory per image)
# Optional:
#   CLUSTER_DIR              ignored: the Verdin iMX8M Plus A53 board is in driver/boards (a warning is printed)
#   ZEPHYR_BASE             ignored when it is not $ZEPHYR_WS/zephyr: it is set from the workspace (a line is printed)
#   BOARD                   Zephyr board (default verdin_imx8mp/mimx8ml8/a53)
#   IMX8MP_BOARD            x2: the Armadillo-X2 (armadillo_x2/mimx8ml8/a53, same SoC and GPU) instead of the Verdin.
#                           Default BOARD becomes that board (an explicit BOARD still wins), and the gl_test/deqp
#                           images and logs go to $IMX8MP_OUT/x2/ (IMX8MP_IMG_OUT), so X2 and Verdin images never
#                           mix; the deqp stage 1 stays in $IMX8MP_OUT (it is board independent). Console: UART2,
#                           from the sample's board conf, so IMX8MP_CONSOLE=1 (the Verdin's UART3) is refused.
#                           imx8mn: the NXP i.MX 8M Nano EVK (imx8m_nano_evk/mimx8mn6/a53, driver/boards/nxp/imx8mn_evk;
#                           the Vivante profile of the crate's vivante-imx8mn feature, Kconfig YAKOGL_VIVANTE_IMX8MN). Its
#                           images and logs go to $IMX8MP_OUT/imx8mn/ and nowhere else, so an imx8mn build never writes the
#                           Verdin's or the X2's directories. The board's own devicetree sets the UART2 console; its sample
#                           settings are IMX8MN_ARGS (CMake arguments, below), and IMX8MP_CONSOLE=1 is refused.
#                           Unset or empty: nothing changes. Any other value is refused.
# No credentials are read or written by these scripts.

imx8mp_need() {
	for v in "$@"; do
		eval "val=\${$v:-}"
		if [ -z "$val" ]; then
			echo "imx8mp: $v is not set -- see tools/cts/imx8mp-env.sh for what each variable is" >&2
			exit 2
		fi
	done
}

# The repository root, from this file's location (tools/cts/).
YAKOGL_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
case "${IMX8MP_BOARD:-}" in
'')
	BOARD=${BOARD:-verdin_imx8mp/mimx8ml8/a53}
	IMX8MP_IMG_OUT=${IMX8MP_OUT:-} ;;
x2)
	BOARD=${BOARD:-armadillo_x2/mimx8ml8/a53}
	IMX8MP_IMG_OUT=${IMX8MP_OUT:-}/x2 ;;
imx8mn)
	BOARD=${BOARD:-imx8m_nano_evk/mimx8mn6/a53}
	IMX8MP_IMG_OUT=${IMX8MP_OUT:-}/imx8mn
	# What the board needs beyond the samples' files (none of them has a board file for it yet): the GC7000UL
	# profile of the i.MX 8M Nano, the Vivante driver without the display and the panel console (the console is
	# UART2, the board's chosen one). driver/boards/check.rows builds the board's gl_test with the same settings.
	IMX8MN_ARGS=(-DCONFIG_YAKOGL_VIVANTE_IMX8MN=y -DCONFIG_YAKOGL_DRV_DISPLAY_IMX8MP=n
		-DCONFIG_GC_COMMON_PANEL_CONSOLE=n -DCONFIG_UART_CONSOLE=y) ;;
*) echo "imx8mp: IMX8MP_BOARD must be empty or x2 (or imx8mn), not '$IMX8MP_BOARD'" >&2; exit 2 ;;
esac

imx8mp_zephyr_env() {
	ZEPHYR_WS=${ZEPHYR_WS:-${ZEPHYR_WORKSPACE:-}}
	export ZEPHYR_WS
	imx8mp_need ZEPHYR_WS ZEPHYR_VENV ZEPHYR_SDK_INSTALL_DIR IMX8MP_OUT
	[ -n "${CLUSTER_DIR:-}" ] && echo "imx8mp: CLUSTER_DIR is ignored (the board support is in driver/)" >&2
	[ -f "$ZEPHYR_VENV/bin/activate" ] || { echo "imx8mp: $ZEPHYR_VENV/bin/activate not found" >&2; exit 2; }
	# shellcheck disable=SC1091
	. "$ZEPHYR_VENV/bin/activate"
	# ZEPHYR_BASE always follows the workspace: a value preset for another workspace would build the
	# wrong Zephyr tree, so it is replaced (one line says so).
	[ -d "$ZEPHYR_WS/zephyr" ] || { echo "imx8mp: $ZEPHYR_WS/zephyr not found (ZEPHYR_WS must be the west workspace top)" >&2; exit 2; }
	zb=$(cd "$ZEPHYR_WS/zephyr" && pwd -P)
	if [ -n "${ZEPHYR_BASE:-}" ] && [ "$(cd "$ZEPHYR_BASE" 2>/dev/null && pwd -P)" != "$zb" ]; then
		echo "imx8mp: preset ZEPHYR_BASE=$ZEPHYR_BASE is not in ZEPHYR_WS; using $zb" >&2
	fi
	export ZEPHYR_BASE=$zb
	# The SDK in its real spelling too, as ZEPHYR_BASE above: the path may go through a symlink.
	[ -d "$ZEPHYR_SDK_INSTALL_DIR" ] || { echo "imx8mp: ZEPHYR_SDK_INSTALL_DIR=$ZEPHYR_SDK_INSTALL_DIR is not a directory (the Zephyr SDK)" >&2; exit 2; }
	ZEPHYR_SDK_INSTALL_DIR=$(cd "$ZEPHYR_SDK_INSTALL_DIR" && pwd -P) || exit 2
	export ZEPHYR_SDK_INSTALL_DIR
	mkdir -p "$IMX8MP_OUT" "$IMX8MP_IMG_OUT"
	# The module list, explicitly: a workspace whose manifest is a checkout of the full platform would otherwise
	# define the Verdin boards twice (see zephyr-modules.sh).
	ZEPHYR_MODULES=$("$YAKOGL_DIR/tools/cts/zephyr-modules.sh" "$ZEPHYR_WS") || exit 2
	export ZEPHYR_MODULES
}
