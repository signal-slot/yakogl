<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P gltest at 5f63cc8c

## What ran

Commit `5f63cc8c99df58a1bbb5da0201a2e3d4f88211e6` (on origin/main), the
board-common-am62p stage on the Verdin AM62P:
`tools/cts/board-stage.sh am62p common` (`BOARD_BOOT=uboot-mmc`).
GT image sha256 `6ab5591f7de23f8e6beb7e3db75db9fc3333abbfe3244f48e25d57233b21e4ab`,
`YAKOGL_SAMPLE_TREE=5f63cc8c9 YAKOGL_SAMPLE_TABLE=6c5b8a70`.

The console was captured from the serial bridge by `board.sh` itself and redacted
with `tools/cts/console-redact.py`.
`cases.tsv` is read from the console by `tools/cts/slices.py cases`.

    board.sh am62p GT rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=98s

The GT row was refused twice before this run, with no reboot, because the
capture found the console bridge held by another client. The stage was run
again once the bridge was free; the GM row of the first run was kept.
The stage ends with exit status 1 ("common run failed") because of the failing case.

## The failure

Case 14 `api` fails: `glTexSubImage2D` raises GL_INVALID_OPERATION (0x502) before
`draw 2`. `case_api` (driver/tools/pvrlab/gl_test.c) uploads `GL_RGB` sub-images into a
texture made as `GL_RGBA`, which the library refuses as ES 3.0.6 tables 3.2 and
3.3 do (issue #24).
