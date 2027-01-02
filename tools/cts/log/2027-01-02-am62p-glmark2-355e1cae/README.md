<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P glmark2 at 355e1cae

## What ran

Commit `355e1caeac31867a1bc599a6efb4f963f86e3ddd` (on origin/main), the
board-common-am62p stage on the Verdin AM62P:
`tools/cts/board-stage.sh am62p common` (`BOARD_BOOT=uboot-mmc`).
GM image sha256 `8e6205edf1eb30089ad59c474969b0d2e357c62852eda3e85f2a0ec6698abef2`,
`YAKOGL_SAMPLE_TREE=355e1caea YAKOGL_SAMPLE_TABLE=6c5b8a70`.

`board.sh` captured the console from the leased serial bridge itself.
`cases.tsv` is read from the console by `tools/cts/slices.py cases`; the board's
serial numbers are replaced by `<serial>` in the console.

    board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0286,6184003f,00258320 back_after=434s unsupported=0

## Pictures

`common-tally.py` compares each scene's picture with column am62p; the scenes
it marks as mismatches are `desktop` `effect=blur`, both `buffer`
`update-method=map` scenes, `jellyfish`, `terrain` and `refract` (issue #1199).
A scene marked `Pass` in `cases.tsv` ran to its end; the picture is judged apart.
