#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# driver/rust/src/soc/imx95/regs.rs: the i.MX 95 display's registers
# (soc::imx95::dpu, ::display, ::combo_phy), generated from NXP's BSD-3
# hal_nxp headers by tools/hal-nxp/gen_regs.py --soc imx95 with the same
# pin as the i.MX8MP's (hal_nxp 1e91007b), never edited: regenerate and
# compare. Without a hal_nxp at HAL_NXP_DIR the row is a gap (--probe).
# gate-row: row: gen     driver/rust imx95 regs.rs == gen_regs.py --soc imx95 on hal_nxp 1e91007b
# gate-row: run: tools/gate/rows/drivers-imx95-regs.sh
# gate-row: gap-unless: tools/gate/rows/drivers-imx95-regs.sh --probe
# gate-row: scope: drivers
# gate-row: reads: driver/rust/src/soc/imx95/** tools/hal-nxp/gen_regs.py
set -u
hal_nxp_dir=${HAL_NXP_DIR:-$HOME/com/github/zephyrproject-rtos/modules/hal/nxp}
if [ "${1-}" = --probe ]; then
  [ -d "$hal_nxp_dir/mcux/mcux-sdk-ng/devices/i.MX/i.MX95/periph" ] && exit 0
  echo "imx95 regs.rs: no hal_nxp at $hal_nxp_dir (set HAL_NXP_DIR): the generated registers were NOT checked"
  exit 1
fi
python3 tools/hal-nxp/gen_regs.py --soc imx95 "$hal_nxp_dir" | cmp - driver/rust/src/soc/imx95/regs.rs
