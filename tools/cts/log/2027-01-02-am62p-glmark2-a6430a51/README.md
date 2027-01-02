<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P glmark2 at a6430a51

## What ran

Commit `a6430a5168385eb3163e1783a8c6f441105abc31` (on origin/main), the
board-common-am62p stage on the Verdin AM62P:
`tools/cts/board-stage.sh am62p common` (`BOARD_BOOT=uboot-mmc`).
GM image sha256 `995084c89ed56e9eff4e7f685bb319ac7675d00b688393c049853a9c2147136a`,
`YAKOGL_SAMPLE_TREE=a6430a516 YAKOGL_SAMPLE_TABLE=6c5b8a70`.

The console is the leased serial bridge's, in `board.sh`'s console-file mode
(`BOARD_CONSOLE_LOG`): the session appended the console server's replies to the
file in chunks, so the line times and the phase times are when a chunk arrived,
not when the board printed.
`cases.tsv` is read from the console by `tools/cts/slices.py cases`; the board's
serial numbers are replaced by `<serial>` in the console.

    board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0285,6184003f,00258320 back_after=425s unsupported=0

## Pictures

`common-tally.py` compares each scene's picture with column am62p; the scenes
it marks as mismatches are `desktop` `effect=blur`, both `buffer`
`update-method=map` scenes, `jellyfish`, `terrain` and `refract` (issue #1199).
A scene marked `Pass` in `cases.tsv` ran to its end; the picture is judged apart.
