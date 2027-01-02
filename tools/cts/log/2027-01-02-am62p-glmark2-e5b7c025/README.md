<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P glmark2 at e5b7c025

## What ran

Commit `e5b7c0256d8fefbe1f4321733a082bec80aa82d0` (on origin/main), the
board-common-am62p stage on the Verdin AM62P:
`tools/cts/board-stage.sh am62p common` (`BOARD_BOOT=uboot-mmc`).
GM image sha256 `ac76e357ef957e31dcbcca3454f84e8f474a7d00288998d50104c4b0a972d3f9`,
`YAKOGL_SAMPLE_TREE=e5b7c0256 YAKOGL_SAMPLE_TABLE=6c5b8a70`.

`board.sh` captured the console from the leased serial bridge itself.
`cases.tsv` is read from the console by `tools/cts/slices.py cases`; the board's
serial numbers are replaced by `<serial>` in the console.

    board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0286,6184003f,00258320 back_after=431s unsupported=0

## Pictures

`common-tally.py` compares each scene's picture with column am62p; the scenes
it marks as mismatches are `desktop` `effect=blur`, both `buffer`
`update-method=map` scenes, `jellyfish`, `terrain`, `refract` (issue #1199) and
`conditionals` `fragment-steps=0:vertex-steps=5`. The last one's top-right
probe read black (`000000`, reference `fdfdfd`, crc16 `29e9`). Earlier slices
show the same scene's probe black in some runs and white in others, including
two runs of one commit (`2027-01-01-am62p-glmark2-f2a4882c-off` and
`-off-rerun`).
A scene marked `Pass` in `cases.tsv` ran to its end; the picture is judged apart.
