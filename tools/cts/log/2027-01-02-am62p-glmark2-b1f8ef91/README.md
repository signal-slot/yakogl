<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P glmark2 at b1f8ef91

## What ran

Commit `b1f8ef91975c2d88be5205dd3ef7abc1a3219b4a` (on origin/main), the
board-common-am62p stage on the Verdin AM62P:
`tools/cts/board-stage.sh am62p common` (`BOARD_BOOT=uboot-mmc`).
GM image sha256 `d5a29aaa5e0169d90160f325663ca6c86ad0de35a2ea763757a09f786fc39e4e`,
`YAKOGL_SAMPLE_TREE=b1f8ef919 YAKOGL_SAMPLE_TABLE=6c5b8a70`. The images were built
beforehand with `tools/cts/cts-common.sh am62p build`; the stage reused them.

`board.sh` captured the console from the leased serial bridge itself.
`cases.tsv` is read from the console by `tools/cts/slices.py cases`; the board's
serial numbers are replaced by `<serial>` in the console.

    board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0285,6184003f,00258320 back_after=428s unsupported=0

## Pictures

`common-tally.py` compares each scene's picture with column am62p; the scenes
it marks as mismatches are `desktop` `effect=blur`, both `buffer`
`update-method=map` scenes, `jellyfish`, `terrain`, `refract` (issue #1199) and
`conditionals` `fragment-steps=0:vertex-steps=5`, whose top-right probe read
black (`000000`, reference `fdfdfd`), as it did at e5b7c025.
A scene marked `Pass` in `cases.tsv` ran to its end; the picture is judged apart.
