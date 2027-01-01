<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P gltest at dd94cba6

## What ran

Commit `dd94cba630e30a17009a8ee9ac86fa101fe270d7` (origin/main), the board-common-am62p
stage on the Verdin AM62P: `tools/cts/board-stage.sh am62p common`
(`BOARD_BOOT=uboot-mmc`, the console captured by board.sh from the leased bridge).
GT image sha256 `dc188078c8422bc45c7b3f027252b233489c76ddaed3c9dce86aeaa84fb90756`,
`YAKOGL_SAMPLE_TREE=dd94cba63 YAKOGL_SAMPLE_TABLE=6c5b8a70`.

    board.sh am62p GT rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=95s
