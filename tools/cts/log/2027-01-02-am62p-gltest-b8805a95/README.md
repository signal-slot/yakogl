<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P gltest at b8805a95

## What ran

Commit `b8805a9530925658625140d214f836888e042e7d` (on origin/main), the
board-common-am62p stage on the Verdin AM62P:
`tools/cts/board-stage.sh am62p common` (`BOARD_BOOT=uboot-mmc`).
GT image sha256 `f8397346cf0d432c6bd26c980ec879af8bdcd47eb512e5cd4f435c81832ccd0f`,
`YAKOGL_SAMPLE_TREE=b8805a953 YAKOGL_SAMPLE_TABLE=6c5b8a70`. The images were built
beforehand with `tools/cts/cts-common.sh am62p build`; the stage reused them.

The console was captured from the serial bridge by `board.sh` itself and redacted
with `tools/cts/console-redact.py`.
`cases.tsv` is read from the console by `tools/cts/slices.py cases`.

    board.sh am62p GT rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=88s

## The failure

Case 14 `api` fails: `glTexSubImage2D` raises GL_INVALID_OPERATION (0x502) before
`draw 2`. `case_api` (driver/tools/pvrlab/gl_test.c) uploads `GL_RGB` sub-images into a
texture made as `GL_RGBA`, which the library refuses since commit 335324890 (issue
#24). The case, not the refusal, disagrees with ES 3.0.6 tables 3.2 and 3.3.
