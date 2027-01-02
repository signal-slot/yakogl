<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P gltest at b1f8ef91

## What ran

Commit `b1f8ef91975c2d88be5205dd3ef7abc1a3219b4a` (on origin/main), the
board-common-am62p stage on the Verdin AM62P:
`tools/cts/board-stage.sh am62p common` (`BOARD_BOOT=uboot-mmc`).
GT image sha256 `1a6a9d968c2de7645fd559f53d2d2c6a4aeac5a5f47a2c2f0133a273ff5c133c`,
`YAKOGL_SAMPLE_TREE=b1f8ef919 YAKOGL_SAMPLE_TABLE=6c5b8a70`. The images were built
beforehand with `tools/cts/cts-common.sh am62p build`; the stage reused them.

`board.sh` captured the console from the leased serial bridge itself.
`cases.tsv` is read from the console by `tools/cts/slices.py cases`; the board's
serial numbers are replaced by `<serial>` in the console.

    board.sh am62p GT rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=87s

The stage ends with exit status 1 ("common run failed") because of the failing case.

## The failure

Case 14 `api` fails: `glTexSubImage2D` raises GL_INVALID_OPERATION (0x502) before
`draw 2`. `case_api` (driver/tools/pvrlab/gl_test.c) uploads `GL_RGB` sub-images into a
texture made as `GL_RGBA`, which the library refuses since 335324890 as
ES 3.0.6 tables 3.2 and 3.3 do (issue #24). The slice of 52fc624c
(tools/cts/log/2027-01-02-am62p-gltest-52fc624c) has the same failure.
