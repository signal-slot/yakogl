<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P glmark2 at 29a00dfd

## What ran

Commit `29a00dfdd5064c25eaaa67087f3891a345c4919f` (on origin/main), the
board-common-am62p stage on the Verdin AM62P:
`tools/cts/board-stage.sh am62p common` (`BOARD_BOOT=uboot-mmc`).
GM image sha256 `1444e09a1a72eaaf04d92953fda82ae7a935ee2797074cf7d91ef1f43661646f`,
`YAKOGL_SAMPLE_TREE=29a00dfdd YAKOGL_SAMPLE_TABLE=6c5b8a70`. The images were built
beforehand with `tools/cts/cts-common.sh am62p build`; the stage reused them.

The console was captured from the serial bridge by `board.sh` itself and redacted
with `tools/cts/console-redact.py`; the board's serial numbers are `<serial>`.
`cases.tsv` is read from the console by `tools/cts/slices.py cases`.

    board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0285,6184003f,00258320 back_after=425s unsupported=0

## Pictures

`common-tally.py` compares each scene's picture with column am62p; the scenes
it marks as mismatches are `desktop` `effect=blur`, the two `buffer`
`update-method=map` scenes, `jellyfish`, `terrain` and `refract`
(issue #1199). A scene marked `Pass` in `cases.tsv` ran to its end; the picture
is judged apart.
