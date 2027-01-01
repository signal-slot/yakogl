<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P glmark2 at 1f39746c

## What ran

Commit `1f39746c504b7790acb0bbd18478eb45fc9feca9` (origin/main), the board-common-am62p
stage on the Verdin AM62P: `tools/cts/board-stage.sh am62p common`
(`BOARD_BOOT=uboot-mmc`, the console captured by board.sh from the leased bridge).
GM image sha256 `522cd3a8fb26f891af98ca38331143df5dbf594017e3eae12dbc2c77843e6d8c`,
`YAKOGL_SAMPLE_TREE=1f39746c5 YAKOGL_SAMPLE_TABLE=6c5b8a70`,
`CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y`.

    board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0250,6184003f,00258320 back_after=439s unsupported=0

## Pictures

`common-tally.py` compares each scene's picture with column am62p; the scenes
it marks as mismatches are `desktop` `effect=blur`, both `buffer`
`update-method=map` scenes, `terrain` and `refract`. A scene marked `Pass` in
`cases.tsv` ran to its end; the picture is judged apart.
