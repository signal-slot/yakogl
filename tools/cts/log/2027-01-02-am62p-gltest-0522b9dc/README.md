<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P gltest at 0522b9dc

## What ran

Commit `0522b9dc5c8e7b76760cb5ed6c30f17678bb22e6` (on origin/main), the
board-common-am62p stage on the Verdin AM62P:
`tools/cts/board-stage.sh am62p common` (`BOARD_BOOT=uboot-mmc`).
GT image sha256 `3e02939fa61a56c1cf8637383d0770ba22aa940015ce68bb9a71039d7fa2de5f`,
`YAKOGL_SAMPLE_TREE=0522b9dc5 YAKOGL_SAMPLE_TABLE=6c5b8a70`. The images were built
beforehand with `tools/cts/cts-common.sh am62p build`; the stage reused them.

The console was captured from the serial bridge by `board.sh` itself and redacted
with `tools/cts/console-redact.py` (the board's host name is `<board-host>`).
`cases.tsv` is read from the console by `tools/cts/slices.py cases`.

    board.sh am62p GT rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=88s

## The failure

Case 14 `api` fails: `glTexSubImage2D` raises GL_INVALID_OPERATION (0x502) before
`draw 2`. `case_api` (driver/tools/pvrlab/gl_test.c) uploads `GL_RGB` sub-images into a
texture made as `GL_RGBA`. Commit 335324890 (on main, after the last run without this
failure, 8d778d6e) refuses that pair. The case, not the refusal, disagrees with
ES 3.0.6 tables 3.2 and 3.3.
