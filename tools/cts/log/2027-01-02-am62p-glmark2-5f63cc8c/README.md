<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P glmark2 at 5f63cc8c

## What ran

Commit `5f63cc8c99df58a1bbb5da0201a2e3d4f88211e6` (on origin/main), the
board-common-am62p stage on the Verdin AM62P:
`tools/cts/board-stage.sh am62p common` (`BOARD_BOOT=uboot-mmc`).
GM image sha256 `37230af5c1f47e2385fb27839668667204336851887efcc4cca3f1048935dd0f`,
`YAKOGL_SAMPLE_TREE=5f63cc8c9 YAKOGL_SAMPLE_TABLE=6c5b8a70`.

The console was captured from the serial bridge by `board.sh` itself and redacted
with `tools/cts/console-redact.py`.
`cases.tsv` is read from the console by `tools/cts/slices.py cases`.

    board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0286,6184003f,00258320 back_after=427s unsupported=0

## Pictures

`common-tally.py` compares each scene's picture with column am62p; the scenes
it marks as mismatches are `desktop` `effect=blur`, the two `buffer`
`update-method=map` scenes, `jellyfish`, `terrain` and `refract`
(issue #1199). A scene marked `Pass` in `cases.tsv` ran to its end; the picture
is judged apart.
