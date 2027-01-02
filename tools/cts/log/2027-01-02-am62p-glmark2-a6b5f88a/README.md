<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P glmark2 at a6b5f88a

## What ran

Commit `a6b5f88aa2d881c23a15cedb9b2d04111624a62f` (on origin/main), the
board-common-am62p stage on the Verdin AM62P:
`tools/cts/board-stage.sh am62p common` (`BOARD_BOOT=uboot-mmc`).
GM image sha256 `de5b41117c5e84a1ff5d34fb8852a55fa95842d138ab0e7b082da0bed1f1b963`,
`YAKOGL_SAMPLE_TREE=a6b5f88aa YAKOGL_SAMPLE_TABLE=6c5b8a70`.

`board.sh` captured the console from the leased serial bridge itself.
`cases.tsv` is read from the console by `tools/cts/slices.py cases`.

    board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0286,6184003f,00258320 back_after=430s unsupported=0

The verdict line is the one the tree's tally computed from the run's files.
The row's own `board.sh run` did not print it and wrote no `INDEX.txt`: after
the board was back it was still decoding the record, which first builds
`yakogl-tools`, when the board lock's watchdog (`HOLD_MAX` 900 s) ended it
(rc=143).

## Pictures

`common-tally.py` compares each scene's picture with column am62p; the scenes
it marks as mismatches are `desktop` `effect=blur`, both `buffer`
`update-method=map` scenes, `jellyfish`, `terrain` and `refract` (issue #1199).
A scene marked `Pass` in `cases.tsv` ran to its end; the picture is judged apart.
