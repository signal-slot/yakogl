<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P glmark2 at dd94cba6

## What ran

Commit `dd94cba630e30a17009a8ee9ac86fa101fe270d7` (origin/main), the board-common-am62p
stage on the Verdin AM62P: `tools/cts/board-stage.sh am62p common`
(`BOARD_BOOT=uboot-mmc`, the console captured by board.sh from the leased bridge).
GM image sha256 `d29c3f3b4e9287c6027388e0f674a6921dd0330786a64c2c4742d5be726bf959`,
`YAKOGL_SAMPLE_TREE=dd94cba63 YAKOGL_SAMPLE_TABLE=6c5b8a70`.

    board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f024b,6184003f,00258320 back_after=425s unsupported=0

## Pictures

`common-tally.py` compares each scene's picture with column am62p; the scenes
it marks as mismatches are `desktop` `effect=shadow`, both `buffer`
`update-method=map` scenes and `refract`. A scene marked `Pass` in `cases.tsv`
ran to its end; the picture is judged apart.
