#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# driver/rust/src/soc/imx8mp/regs.rs and driver/rust/src/ip/dw_hdmi_tx/regs.rs
# (the HDMI TX controller other SoCs share) are generated from NXP's BSD-3
# hal_nxp headers of the i.MX 8M Plus (tools/hal-nxp/gen_regs.py), never
# edited: regenerate and compare.
# The generator refuses inputs whose sha256 is not the pinned one (hal_nxp
# 1e91007b), so a different hal_nxp fails here rather than drifting
# silently. HAL_NXP_DIR is the hal_nxp checkout (Zephyr's modules/hal/nxp);
# without one the row is a gap (--probe).
# gate-row: row: gen     driver/rust imx8mp and dw_hdmi_tx regs.rs == gen_regs.py on hal_nxp 1e91007b
# gate-row: run: tools/gate/rows/vivante-imx8mp-regs.sh
# gate-row: gap-unless: tools/gate/rows/vivante-imx8mp-regs.sh --probe
set -u
hal_nxp_dir=${HAL_NXP_DIR:-$HOME/com/github/zephyrproject-rtos/modules/hal/nxp}
if [ "${1-}" = --probe ]; then
  [ -d "$hal_nxp_dir/mcux/mcux-sdk-ng/devices/i.MX/i.MX8MP/periph" ] && exit 0
  echo "imx8mp regs.rs: no hal_nxp at $hal_nxp_dir (set HAL_NXP_DIR): the generated registers were NOT checked"
  exit 1
fi
set -o pipefail
python3 tools/hal-nxp/gen_regs.py "$hal_nxp_dir" | cmp - driver/rust/src/soc/imx8mp/regs.rs &&
  python3 tools/hal-nxp/gen_regs.py --soc dw_hdmi_tx "$hal_nxp_dir" | cmp - driver/rust/src/ip/dw_hdmi_tx/regs.rs
