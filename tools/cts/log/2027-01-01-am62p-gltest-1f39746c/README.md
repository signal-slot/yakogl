<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P gltest at 1f39746c

## What ran

Commit `1f39746c504b7790acb0bbd18478eb45fc9feca9` (origin/main), the board-common-am62p
stage on the Verdin AM62P: `tools/cts/board-stage.sh am62p common`
(`BOARD_BOOT=uboot-mmc`, the console captured by board.sh from the leased bridge).
GT image sha256 `9fad7eef15ff0bfc526a667b42b06fea5e4ff471f2c6bad402e31ae0f0f2540a`,
`YAKOGL_SAMPLE_TREE=1f39746c5 YAKOGL_SAMPLE_TABLE=6c5b8a70`,
`CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y`.

    board.sh am62p GT rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=102s
