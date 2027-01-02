<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P gltest at c48646de

## What ran

Commit `c48646de0cccef06f1bcbedd42ef2681a2acdc1f` (origin/main), the board-common-am62p
stage on the Verdin AM62P: `tools/cts/board-stage.sh am62p common`
(`BOARD_BOOT=uboot-mmc`).
GT image sha256 `cca1d6eec4e137c145a111e7dca5fc8ddd92f9c2c6610faa3168a7727e50c3d7`,
`YAKOGL_SAMPLE_TREE=c48646de0 YAKOGL_SAMPLE_TABLE=6c5b8a70`.

`board.sh` captured the console from the leased serial bridge itself.
`cases.tsv` is read from the console by `tools/cts/slices.py cases`.

    board.sh am62p GT rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=97s
