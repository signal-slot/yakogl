<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P gltest at 7ae199f0

## What ran

Commit `7ae199f0ce380afd4d51e7eb45eb5fb724cf5eaf` (on origin/main), the
board-common-am62p stage on the Verdin AM62P:
`tools/cts/board-stage.sh am62p common` (`BOARD_BOOT=uboot-mmc`).
GT image sha256 `d39e856b0730883b4f712a760499186d4f0550c17c8f4abc5acc5ae58e88cebf`,
`YAKOGL_SAMPLE_TREE=7ae199f0c YAKOGL_SAMPLE_TABLE=6c5b8a70`. The images were built
beforehand with `tools/cts/cts-common.sh am62p build`; the stage reused them.

The console was captured from the serial bridge by `board.sh` itself and redacted
with `tools/cts/console-redact.py`; the board's serial numbers are `<serial>`.
`cases.tsv` is read from the console by `tools/cts/slices.py cases`.

    board.sh am62p GT rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=87s

The stage ends with exit status 1 ("common run failed") because of the failing case.

## The failure

Case 14 `api` fails: `glTexSubImage2D` raises GL_INVALID_OPERATION (0x502) twice before
`draw 2`. `case_api` (driver/tools/pvrlab/gl_test.c) uploads `GL_RGB` sub-images into a
texture made as `GL_RGBA`, which the library refuses since 335324890 as
ES 3.0.6 tables 3.2 and 3.3 do (issue #24). The slice of 52fc624c
(tools/cts/log/2027-01-02-am62p-gltest-52fc624c) has the same failure.
