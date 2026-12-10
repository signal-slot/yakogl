<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree, rows 1-6 at 5b557b96, native 3D (PowerVR default)

One board session on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-10.
Plan #400, item tip-r0a: rows 1-6 of `tools/cts/am62p-gles3-tree.txt`
(`TREE_ROWS=0-5`, labels `img1-5b557b96` .. `img6-5b557b96`), `RUN_BOUND=900`,
`RETURN_BOUND=240`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`;
`YAKOGL_MSAA_FBO` and `DEQP_PVR_NATIVE_3D` unset. Images built from a clean
detached worktree at 5b557b96d with the gles3 stage 1 (VK-GL-CTS 93bca01).

commit: 5b557b96

Every image ended by its own `deqp: summary` with 0 cases without a result
(`complete=1`), so no console line was lost. Row numbers are the 1-based table
positions check-tree-log.py reads.

## Verdict lines (tools/board.sh, verbatim)

row 1: board.sh am62p img1-5b557b96 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=175s
row 2: board.sh am62p img2-5b557b96 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=211s
row 3: board.sh am62p img3-5b557b96 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=190s
row 4: board.sh am62p img4-5b557b96 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=275s
row 5: board.sh am62p img5-5b557b96 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=154s
row 6: board.sh am62p img6-5b557b96 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=205s

## Totals per row (cases dEQP reported)

| row | image | Pass | Fail | NotSupported | QualityWarning |
|---|---|---|---|---|---|
| 1 | img1-5b557b96 | 1701 | 0 | 0 | 0 |
| 2 | img2-5b557b96 | 1640 | 10 | 255 | 0 |
| 3 | img3-5b557b96 | 1598 | 17 | 68 | 0 |
| 4 | img4-5b557b96 | 1975 | 0 | 0 | 0 |
| 5 | img5-5b557b96 | 1330 | 156 | 157 | 0 |
| 6 | img6-5b557b96 | 1532 | 16 | 0 | 9 |
