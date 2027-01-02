<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P glmark2 at 0c50e71c

## What ran

Commit `0c50e71c297f6ef3eda9bf0c272c14b6721e4c5a` (origin/main), the board-common-am62p
stage on the Verdin AM62P: `tools/cts/board-stage.sh am62p common`
(`BOARD_BOOT=uboot-mmc`, `BOARD_UART=file:`).
GM image sha256 `996b21b678512f61da76ad395ed69884d86b6050629d1190da5fba14705b2215`,
`YAKOGL_SAMPLE_TREE=0c50e71c2 YAKOGL_SAMPLE_TABLE=6c5b8a70`.

The console lease held the serial bridge, so `board.sh` read the console from a
file that `tools/cts/imx8mp-glmark2-console-relay.py --from-now` filled from the
lease (`lost 0`). Times in the console are the times of the appends.
`cases.tsv` is read from the console by `tools/cts/slices.py cases`.

    board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0285,6184003f,00258320 back_after=427s unsupported=0

## Pictures

`common-tally.py` compares each scene's picture with column am62p; the scenes
it marks as mismatches are `desktop` `effect=blur`, both `buffer`
`update-method=map` scenes, `jellyfish`, `terrain` and `refract`. A scene
marked `Pass` in `cases.tsv` ran to its end; the picture is judged apart.
