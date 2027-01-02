<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P glmark2 at a8a113eb

## What ran

Commit `a8a113ebe65c7b37012beecb3703a96977fd631d` (on origin/main), the
board-common-am62p stage on the Verdin AM62P:
`tools/cts/board-stage.sh am62p common` (`BOARD_BOOT=uboot-mmc`).
GM image sha256 `c4bce5bd3d4d15be59f646a7ad1885774f9a84fea36d431a6f4a2611a1ff09f5`,
`YAKOGL_SAMPLE_TREE=a8a113ebe YAKOGL_SAMPLE_TABLE=6c5b8a70`.

`board.sh` captured the console from the leased serial bridge itself.
`cases.tsv` is read from the console by `tools/cts/slices.py cases`; the console
is redacted by `tools/cts/console-redact.py`.

    board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0285,6184003f,00258320 back_after=417s unsupported=0

## Pictures

`common-tally.py` compares each scene's picture with column am62p; the scenes
it marks as mismatches are `desktop` `effect=blur`, both `buffer`
`update-method=map` scenes, `jellyfish`, `terrain` and `refract` (issue #1199).
`conditionals` `fragment-steps=0:vertex-steps=5`, a mismatch at b1f8ef91
(tools/cts/log/2027-01-02-am62p-glmark2-b1f8ef91), matches in this run.
A scene marked `Pass` in `cases.tsv` ran to its end; the picture is judged apart.
