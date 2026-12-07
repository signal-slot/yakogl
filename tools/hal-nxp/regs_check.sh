#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# regs_check.sh <imx8mp|imx95>: driver/rust/src/soc/<soc>/regs.rs is what
# gen_regs.py makes from NXP's BSD-3 hal_nxp headers, byte for byte (it is
# generated, never edited). The generator refuses inputs whose sha256 is not
# the pinned one (hal_nxp 1e91007b), so a different hal_nxp fails here
# rather than drifting silently. HAL_NXP_DIR is the hal_nxp checkout
# (Zephyr's modules/hal/nxp); the rows' blocks (check.rows here) make each
# a gap without it.
set -u
cd "$(dirname "$0")/../.." || exit 2
hal=${HAL_NXP_DIR:-$HOME/com/github/zephyrproject-rtos/modules/hal/nxp}
case "${1-}" in
imx8mp) python3 tools/hal-nxp/gen_regs.py "$hal" | cmp - driver/rust/src/soc/imx8mp/regs.rs ;;
imx95) python3 tools/hal-nxp/gen_regs.py --soc imx95 "$hal" | cmp - driver/rust/src/soc/imx95/regs.rs ;;
*) echo "usage: tools/hal-nxp/regs_check.sh <imx8mp|imx95>" >&2; exit 2 ;;
esac
