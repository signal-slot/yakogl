<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin AM62P dEQP-GLES2, whole tree (17 images), at 614034c1

commit: 614034c19848c02c0e1bc57664f13798fc42fca7

Plan #337 item rerun-es2-inactive, issue #313: the stage-1 ES 2.0 tree with the
max_inactive fix (ea0047fdb, an ancestor of this commit). Measured on the
Verdin AM62P.

## What ran

The `am62p:deqp` arm of `tools/cts/board-stage.sh`, its two commands run by hand
so that the board was not held during the build:
`tools/cts/am62p-deqp-images.sh tools/cts/am62p-full-tree.txt` (17 images, stage 1
from `tools/cts/deps-env.sh --build --board am62p DEQP_WORK`), then
`tools/board.sh am62p tree` with `BOARD_BOOT=uboot-mmc`, `TREE_IMAGE_DIR`,
`TREE_TAG` and `BOARD_UART` (the leased serial bridge), and
`tools/cts/board-stage-lossy.py` after it. The stage's `clear_stale_once` had
nothing to do (no `once-*.bin` on the board). `TREE_ROWS=16` ran first (the
image with `attribute_location.*`), then `TREE_ROWS=0-15`. Image build stamp
`YAKOGL_SAMPLE_TABLE=6c5b8a70 YAKOGL_SAMPLE_TREE=614034c19`, Zephyr `af17c0c8aa2a`.
`imgNN.console.txt` is each row's `console.txt`, redacted by
`tools/cts/console-redact.py`; `cases.tsv` is read from them by
`tools/cts/slices.py cases`.

The first run of image 13 was `done_lossy` (lost=13: the bridge capture lost
result lines). `img13.console.txt` is that image run once more alone
(`TREE_ROWS=12`, the same binary), which replaces it.

## Image sha256 (first 16 hex)

```
img1 rc=0 bin=63e2adae4db4175a
img2 rc=0 bin=d0b2b79ae25ee36a
img3 rc=0 bin=2a9b8c47da077101
img4 rc=0 bin=478cda5ecce5e66a
img5 rc=0 bin=39e2dada926d7e1e
img6 rc=0 bin=d0f945ee05add21b
img7 rc=0 bin=b153f7bc6ffff563
img8 rc=0 bin=9b1c8c4119349219
img9 rc=0 bin=56fddfca491c41ad
img10 rc=0 bin=166c7c5b54e0fe8b
img11 rc=0 bin=3aae5d6a2eb2c95f
img12 rc=0 bin=d8c919e408dd09cf
img13 rc=0 bin=905dd7147e78d002
img14 rc=0 bin=8c192387f2b21a6a
img15 rc=0 bin=172ff4ea4c51ee7e
img16 rc=0 bin=6c2213e0b3f3535b
img17 rc=0 bin=43290f164f223ce1
```

## board.sh verdict lines

The tree, in row order:

```
board.sh am62p img1-614034c1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=133s
board.sh am62p img2-614034c1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=123s
board.sh am62p img3-614034c1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=128s
board.sh am62p img4-614034c1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=132s
board.sh am62p img5-614034c1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=199s
board.sh am62p img6-614034c1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=144s
board.sh am62p img7-614034c1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=155s
board.sh am62p img8-614034c1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=103s
board.sh am62p img9-614034c1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=116s
board.sh am62p img10-614034c1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=108s
board.sh am62p img11-614034c1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=125s
board.sh am62p img12-614034c1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=184s
board.sh am62p img13-614034c1 rc=4 verdict=done_lossy boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=123s lost=13
board.sh am62p img14-614034c1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=118s
board.sh am62p img15-614034c1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=173s
board.sh am62p img16-614034c1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=90s
board.sh am62p img17-614034c1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=280s
```

The rerun of image 13:

```
board.sh am62p img13-614034c1 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=123s
```

`board-stage-lossy.py` over the tree named img13 (`done_lossy`, lost=13); over
the rerun: `board-stage-lossy: ok: no done_lossy row in 1 image row(s)`.
Resets: `resets=0` in every row.

## Board afterwards

Every file under `/boot` has the sha256 it had before the run, the U-Boot
environment prints the same, and `/boot/yakogl` does not exist.
