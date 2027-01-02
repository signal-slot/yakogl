<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P gltest at 29a00dfd

## What ran

Commit `29a00dfdd5064c25eaaa67087f3891a345c4919f` (on origin/main), the
board-common-am62p stage on the Verdin AM62P:
`tools/cts/board-stage.sh am62p common` (`BOARD_BOOT=uboot-mmc`).
GT image sha256 `02e625b993bd7409cc57bb2ad98b3552c348b30119aebcdd2f7a9b8544b4f680`,
`YAKOGL_SAMPLE_TREE=29a00dfdd YAKOGL_SAMPLE_TABLE=6c5b8a70`. The images were built
beforehand with `tools/cts/cts-common.sh am62p build`; the stage reused them.

The console was captured from the serial bridge by `board.sh` itself and redacted
with `tools/cts/console-redact.py`; the board's serial numbers are `<serial>`.
`cases.tsv` is read from the console by `tools/cts/slices.py cases`.

    board.sh am62p GT rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=97s

The stage ends with exit status 1 ("common run failed") because of the failing case.

## The failure

Case 14 `api` fails: `glTexSubImage2D` raises GL_INVALID_OPERATION (0x502) twice before
`draw 2`. `case_api` (driver/tools/pvrlab/gl_test.c) uploads `GL_RGB` sub-images into a
texture made as `GL_RGBA`, which the library refuses since 335324890 (issue #24).
The slice of 745ff644 (tools/cts/log/2027-01-02-am62p-gltest-745ff644) has the same
failure.
