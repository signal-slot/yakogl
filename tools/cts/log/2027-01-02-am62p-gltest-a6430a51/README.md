<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P gltest at a6430a51

## What ran

Commit `a6430a5168385eb3163e1783a8c6f441105abc31` (on origin/main), the
board-common-am62p stage on the Verdin AM62P:
`tools/cts/board-stage.sh am62p common` (`BOARD_BOOT=uboot-mmc`).
GT image sha256 `53502b14f6f9cb8bde360313b8ee87f4efed67154632ba818fc6ed1da8102a4d`,
`YAKOGL_SAMPLE_TREE=a6430a516 YAKOGL_SAMPLE_TABLE=6c5b8a70`.

The console is the leased serial bridge's, in `board.sh`'s console-file mode
(`BOARD_CONSOLE_LOG`): the session appended the console server's replies to the
file in chunks, so the line times and the phase times are when a chunk arrived,
not when the board printed.
`cases.tsv` is read from the console by `tools/cts/slices.py cases`; the board's
serial numbers are replaced by `<serial>` in the console.

    board.sh am62p GT rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=226s
