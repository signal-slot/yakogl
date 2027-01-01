<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P glmark2 at e240ea6c

## What ran

Commit `e240ea6c675dfb4dc1ba6a8f2f10cdf4155f972b` (origin/main), the board-common-am62p
stage on the Verdin AM62P: `tools/cts/board-stage.sh am62p common`
(`BOARD_BOOT=uboot-mmc`, the console captured by board.sh from the leased bridge).
GM image sha256 `c939f39d49fa027da54ba158b6c17134b3e0130829f3b06b38bd7ec43b6318f1`,
`YAKOGL_SAMPLE_TREE=e240ea6c6 YAKOGL_SAMPLE_TABLE=6c5b8a70`,
`CONFIG_YAKOGL_AM62P_RTI_SELF_ARM=y`.

    board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f023a,6184003f,00258320 back_after=423s unsupported=0

## Pictures

`common-tally.py` compares each scene's picture with column am62p; the scenes
it marks as mismatches are the two `desktop` scenes, both `buffer`
`update-method=map` scenes, `jellyfish`, `terrain` and `refract`. A scene
marked `Pass` in `cases.tsv` ran to its end; the picture is judged apart.
