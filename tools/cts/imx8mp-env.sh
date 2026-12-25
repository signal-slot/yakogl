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
#                           imx8mn: the i.MX 8M Nano EVK (imx8m_nano_evk/mimx8mn6/a53, GC7000UL, feature
#                           vivante-imx8mn; Kconfig CONFIG_YAKOGL_VIVANTE_IMX8MN) instead; images and logs go to
#                           $IMX8MP_OUT/imx8mn/. The samples have no board conf for it yet, so the build scripts
#                           pass IMX8MN_CONFIG_BASE (and IMX8MN_CONFIG_DEQP) as -DCONFIG_ lines, the ones the
#                           board's gate row (driver/boards/check.rows) passes. Console: UART2; IMX8MP_CONSOLE=1 refused.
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
	IMX8MP_IMG_OUT=${IMX8MP_OUT:-}/imx8mn ;;
*) echo "imx8mp: IMX8MP_BOARD must be empty, x2 or imx8mn, not '$IMX8MP_BOARD'" >&2; exit 2 ;;
esac

# The i.MX 8M Nano's Kconfig overrides (the samples have no boards/imx8m_nano_evk conf): the Vivante driver and
# back end with the 8MN profile, the i.MX8M board layer, the console on UART2 (no panel console, no display
# driver: the dts has no display node). Used only by IMX8MP_BOARD=imx8mn.
IMX8MN_CONFIG_BASE=(-DCONFIG_YAKOGL_DRV_GPU_PVR=n -DCONFIG_YAKOGL_DRV_GPU_VIVANTE=y -DCONFIG_YAKOGL_GPU_VIVANTE=y
	-DCONFIG_YAKOGL_VIVANTE_IMX8MN=y -DCONFIG_YAKOGL_GC_BOARD=y -DCONFIG_YAKOGL_DRV_DISPLAY_IMX8MP=n
	-DCONFIG_GC_COMMON_PANEL_CONSOLE=n -DCONFIG_UART_CONSOLE=y)
# the dEQP image's: the X2's deqp conf, minus what is the X2's alone (SNVS record page layout)
IMX8MN_CONFIG_DEQP=(-DCONFIG_GC_BOARD_WDOG_SECONDS=600 -DCONFIG_GC_SAMPLE_FATAL_HANDLER=n -DCONFIG_YAKOGL_SAMPLE_HOLD_SECONDS=5
	-DCONFIG_YAKOGL_SAMPLE_REBOOT=y -DCONFIG_REBOOT=y -DCONFIG_PM_CPU_OPS=y -DCONFIG_PM_CPU_OPS_PSCI=y
	-DCONFIG_COMMON_LIBC_MALLOC_ARENA_SIZE=167772160 -DCONFIG_KERNEL_VM_SIZE=0x20000000)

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
	export ZEPHYR_SDK_INSTALL_DIR
	mkdir -p "$IMX8MP_OUT" "$IMX8MP_IMG_OUT"
	# The module list, explicitly: a workspace whose manifest is a checkout of the full platform would otherwise
	# define the Verdin boards twice (see zephyr-modules.sh).
	ZEPHYR_MODULES=$("$YAKOGL_DIR/tools/cts/zephyr-modules.sh" "$ZEPHYR_WS") || exit 2
	export ZEPHYR_MODULES
}
