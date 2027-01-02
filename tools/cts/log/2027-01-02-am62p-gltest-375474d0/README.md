<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P gltest at 375474d0

## What ran

Commit `375474d007f1472e57df5b1f4608c63ec066ade7` (on origin/main), the
board-common-am62p stage on the Verdin AM62P:
`tools/cts/board-stage.sh am62p common` (`BOARD_BOOT=uboot-mmc`).
GT image sha256 `a34238f7e080963ced6fe62018f5801f9fa0a51bccb6bad126011309d29a1a72`,
`YAKOGL_SAMPLE_TREE=375474d00 YAKOGL_SAMPLE_TABLE=6c5b8a70`. The images were built
beforehand with `tools/cts/cts-common.sh am62p build`; the stage reused them.

The console was captured from the serial bridge by `board.sh` itself and redacted
with `tools/cts/console-redact.py`.
`cases.tsv` is read from the console by `tools/cts/slices.py cases`.

    board.sh am62p GT rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=90s

## The failure

Case 14 `api` fails: `glTexSubImage2D` raises GL_INVALID_OPERATION (0x502), and
the case reports it after `draw 2`. `case_api` (driver/tools/pvrlab/gl_test.c)
uploads `GL_RGB` sub-images into a texture made as `GL_RGBA`, which the library
refuses since commit 335324890 (issue #24). The case, not the refusal, disagrees
with ES 3.0.6 tables 3.2 and 3.3.
