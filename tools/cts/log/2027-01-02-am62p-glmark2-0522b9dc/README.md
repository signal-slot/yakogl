<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P glmark2 at 0522b9dc

## What ran

Commit `0522b9dc5c8e7b76760cb5ed6c30f17678bb22e6` (on origin/main), the
board-common-am62p stage on the Verdin AM62P:
`tools/cts/board-stage.sh am62p common` (`BOARD_BOOT=uboot-mmc`).
GM image sha256 `8bce9ddb186d0567244b2cea8a31909d1ac82b3666c90ad4dc2970567dd4830f`,
`YAKOGL_SAMPLE_TREE=0522b9dc5 YAKOGL_SAMPLE_TABLE=6c5b8a70`. The images were built
beforehand with `tools/cts/cts-common.sh am62p build`; the stage reused them.

The console was captured from the serial bridge by `board.sh` itself and redacted
with `tools/cts/console-redact.py` (the board's host name is `<board-host>`).
`cases.tsv` is read from the console by `tools/cts/slices.py cases`.

    board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0286,6184003f,00258320 back_after=426s unsupported=0

## Pictures

`common-tally.py` compares each scene's picture with column am62p; the scenes
it marks as mismatches are `desktop` `effect=blur`, both `buffer`
`update-method=map` scenes, `jellyfish`, `terrain`, `refract` and `conditionals`
`fragment-steps=0:vertex-steps=5` (issue #1199). A scene marked `Pass` in `cases.tsv`
ran to its end; the picture is judged apart.
