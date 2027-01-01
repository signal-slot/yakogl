<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P glmark2 at 7ddd238d

## What ran

Commit `7ddd238d00ed066d1050fdb4b947cc4d0c669e70` (origin/main), the board-common-am62p
stage on the Verdin AM62P: `tools/cts/board-stage.sh am62p common`
(`BOARD_BOOT=uboot-mmc`, the console captured by board.sh from the leased bridge).
GM image sha256 `a76e85b93a9f666feedc31caf601a764c3a4eef400daadd637310c7511e81b3b`,
`YAKOGL_SAMPLE_TREE=7ddd238d0 YAKOGL_SAMPLE_TABLE=6c5b8a70`,
`CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y`.

    board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0239,6184003f,00258320 back_after=427s unsupported=0

## Pictures

`common-tally.py` compares each scene's picture with column am62p; the scenes
it marks as mismatches are the two `desktop` scenes, both `buffer`
`update-method=map` scenes, `terrain` and `refract`. A scene
marked `Pass` in `cases.tsv` ran to its end; the picture is judged apart.
