<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P gltest at e240ea6c

## What ran

Commit `e240ea6c675dfb4dc1ba6a8f2f10cdf4155f972b` (origin/main), the board-common-am62p
stage on the Verdin AM62P: `tools/cts/board-stage.sh am62p common`
(`BOARD_BOOT=uboot-mmc`, the console captured by board.sh from the leased bridge).
GT image sha256 `57e974bed7a66633ebeccb1351776c060bcec52335cb8ebb86a1ff0d5d4bd20a`,
`YAKOGL_SAMPLE_TREE=e240ea6c6 YAKOGL_SAMPLE_TABLE=6c5b8a70`,
`CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y`.

    board.sh am62p GT rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=98s
