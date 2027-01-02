<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P gltest at a8a113eb

## What ran

Commit `a8a113ebe65c7b37012beecb3703a96977fd631d` (on origin/main), the
board-common-am62p stage on the Verdin AM62P:
`tools/cts/board-stage.sh am62p common` (`BOARD_BOOT=uboot-mmc`).
GT image sha256 `4840932aa08e22e18d215452cf68dd6978b3339be0fa6008d63f6beb23afc7e0`,
`YAKOGL_SAMPLE_TREE=a8a113ebe YAKOGL_SAMPLE_TABLE=6c5b8a70`.

`board.sh` captured the console from the leased serial bridge itself.
`cases.tsv` is read from the console by `tools/cts/slices.py cases`; the console
is redacted by `tools/cts/console-redact.py`.

    board.sh am62p GT rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=93s

The stage ends with exit status 1 ("common run failed") because of the failing case.

## The failure

Case 14 `api` fails: `glTexSubImage2D` raises GL_INVALID_OPERATION (0x502) before
`draw 2`. `case_api` (driver/tools/pvrlab/gl_test.c) uploads `GL_RGB` sub-images into a
texture made as `GL_RGBA`, which the library refuses since 335324890 as
ES 3.0.6 tables 3.2 and 3.3 do (issue #24). The slice of b1f8ef91
(tools/cts/log/2027-01-02-am62p-gltest-b1f8ef91) has the same failure.
