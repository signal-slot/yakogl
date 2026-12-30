<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin AM62P dEQP-GLES2, whole tree (17 images), at d1805d30

commit: d1805d300b8685f57238d65013fd5cc10e12ddbb

Plan #337 item rerun-es2-tree, issue #313: the stage-1 ES 2.0 tree after the
vertex.28 fix (f58b2c137, an ancestor of this commit). Measured on the Verdin
AM62P.

## What ran

The `am62p:deqp` arm of `tools/cts/board-stage.sh`, its two commands run one
after the other so that the board was not held during the build:
`tools/cts/am62p-deqp-images.sh tools/cts/am62p-full-tree.txt` (17 images of
d1805d30, stage 1 from `tools/cts/deps-env.sh --build --board am62p DEQP_WORK`),
then `tools/board.sh am62p tree` with `BOARD_BOOT=uboot-mmc`,
`TREE_IMAGE_DIR` and `TREE_TAG`, the stage's `clear_stale_once` before it and
`tools/cts/board-stage-lossy.py` after it. Image build stamp
`YAKOGL_SAMPLE_TABLE=6c5b8a70 YAKOGL_SAMPLE_TREE=d1805d300`, Zephyr `af17c0c8aa2a`.
`imgNN.console.txt` is each row's `console.txt`, redacted by
`tools/cts/console-redact.py`; `cases.tsv` is read from them by
`tools/cts/slices.py cases`.

The first run of image 1 was `done_lossy`: the console capture lost result
lines (one contiguous block, cut mid-line) although the image reported every
case with a result. `img01.console.txt` is that image's rerun
(`TREE_ROWS=0`, the same binary), which replaces it.

## Image sha256 (first 16 hex)

```
img1 rc=0 bin=3bc8b0604d79e707
img2 rc=0 bin=e953199f18297926
img3 rc=0 bin=8ee948e1f3f2d2c6
img4 rc=0 bin=dfbb6be370646a70
img5 rc=0 bin=29e2ba3de906581d
img6 rc=0 bin=a11f0999182e10dd
img7 rc=0 bin=f721e33c0c2f1506
img8 rc=0 bin=f9852ba556784478
img9 rc=0 bin=620df6a4aa11d0d3
img10 rc=0 bin=5a0e27feb6b2a38e
img11 rc=0 bin=5869f290262d1772
img12 rc=0 bin=df462f7599878d5c
img13 rc=0 bin=478d53033dae7e70
img14 rc=0 bin=4f613605db408ca9
img15 rc=0 bin=5f6f54f0d68cc17e
img16 rc=0 bin=16b30b7ca985ef3c
img17 rc=0 bin=2dc5a3b2171ea9d6
```

## board.sh verdict lines

The tree:

```
board.sh am62p img1-d1805d30 rc=4 verdict=done_lossy boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=132s lost=197
board.sh am62p img2-d1805d30 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=130s
board.sh am62p img3-d1805d30 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=117s
board.sh am62p img4-d1805d30 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=132s
board.sh am62p img5-d1805d30 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=193s
board.sh am62p img6-d1805d30 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=148s
board.sh am62p img7-d1805d30 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=159s
board.sh am62p img8-d1805d30 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=94s
board.sh am62p img9-d1805d30 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=136s
board.sh am62p img10-d1805d30 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=109s
board.sh am62p img11-d1805d30 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=113s
board.sh am62p img12-d1805d30 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=184s
board.sh am62p img13-d1805d30 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=129s
board.sh am62p img14-d1805d30 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=113s
board.sh am62p img15-d1805d30 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=174s
board.sh am62p img16-d1805d30 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=99s
board.sh am62p img17-d1805d30 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=288s
```

The rerun of image 1:

```
board.sh am62p img1-d1805d30 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=131s
```

`board-stage-lossy.py` over the tree named img1 (`done_lossy`, lost=197); over
the rerun: `board-stage-lossy: ok: no done_lossy row in 1 image row(s)`.
Resets: `resets=0` in every row. `back_after` is the span of each row.
