<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P gltest at 24c33f95

## What ran

Commit `24c33f952b3441c6674b97c0d631304495630a40` (on origin/main), the
board-common-am62p stage on the Verdin AM62P:
`tools/cts/board-stage.sh am62p common` (`BOARD_BOOT=uboot-mmc`).
GT image sha256 `468ee8f55b9d724e7526bcddfc21093c098d303659e1cc7271bbafc514ce0851`,
`YAKOGL_SAMPLE_TREE=24c33f952 YAKOGL_SAMPLE_TABLE=6c5b8a70`. The images were built
beforehand with `tools/cts/cts-common.sh am62p build`; the stage reused them.

The console was captured from the serial bridge by `board.sh` itself and redacted
with `tools/cts/console-redact.py`; the board's serial numbers are `<serial>`.
`cases.tsv` is read from the console by `tools/cts/slices.py cases`.

    board.sh am62p GT rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=85s

All 50 cases passed (0 failed, 0 timed out, 0 skipped). Case 14 `api`, which
failed in the slice of 29a00dfd (tools/cts/log/2027-01-02-am62p-gltest-29a00dfd),
passes here: 63d567043 makes the case put its RGB sub-images into a GL_RGB
texture (issue #24).
