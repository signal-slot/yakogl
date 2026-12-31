<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin AM62P dEQP-GLES2, whole tree (17 images), at 81d4371c

commit: 81d4371cfbdd7b87a5b85630158672f9b7b3f2e2

The post-promote stage deqp-tree-am62p (`tools/cts/board-stage.sh am62p deqp`)
on main. Measured on the Verdin AM62P.

## What ran

The `am62p:deqp` arm of `tools/cts/board-stage.sh`, its steps run one after
the other so that the board was not held during the build: stage 1 from
`tools/cts/deps-env.sh --build DEQP_WORK --board am62p`;
`tools/cts/am62p-deqp-images.sh tools/cts/am62p-full-tree.txt` (17 images);
then the stage's `clear_stale_once`, `tools/board.sh am62p tree` with
`BOARD_BOOT=uboot-mmc`, `TREE_IMAGE_DIR` and `TREE_TAG`, and
`tools/cts/board-stage-lossy.py` over the record. Image build stamp
`YAKOGL_SAMPLE_TABLE=6c5b8a70 YAKOGL_SAMPLE_TREE=81d4371cf`, Zephyr `af17c0c8aa2a`.
`imgNN.console.txt` is each row's `console.txt`, redacted by
`tools/cts/console-redact.py`; `cases.tsv` is read from them by
`tools/cts/slices.py cases`.

The first run of image 11 was `done_lossy`: the console capture lost result
lines although the image reported every case with a result. The stage's
lossy check failed on it. Image 11 was then run once more
(`tools/board.sh am62p run`, the same binary, into the same record), and
`img11.console.txt` is that rerun.

## Image sha256 (first 16 hex)

```
img1 rc=0 bin=2e48bbd792fb80e3
img2 rc=0 bin=5636ea4330fe37ff
img3 rc=0 bin=81c8499dd8e02c66
img4 rc=0 bin=bc1dc0f5c813623c
img5 rc=0 bin=c6b4c2b472ceebae
img6 rc=0 bin=44827e4ce2c88d70
img7 rc=0 bin=5d90f6888cc7a46f
img8 rc=0 bin=c32d90442ce54231
img9 rc=0 bin=072702b60bcf4224
img10 rc=0 bin=c01ce009691cf60d
img11 rc=0 bin=151da9669dbb64ed
img12 rc=0 bin=afc087eae0dff53d
img13 rc=0 bin=91aaab5a5c8a60de
img14 rc=0 bin=43b9886cdf9b72b3
img15 rc=0 bin=fe49a507d40fc7c2
img16 rc=0 bin=f675a920dcf0492b
img17 rc=0 bin=477d207a8fdc54ff
```

## board.sh verdict lines

The tree:

```
board.sh am62p img1-81d4371c rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=133s
board.sh am62p img2-81d4371c rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=121s
board.sh am62p img3-81d4371c rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=120s
board.sh am62p img4-81d4371c rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=129s
board.sh am62p img5-81d4371c rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=186s
board.sh am62p img6-81d4371c rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=144s
board.sh am62p img7-81d4371c rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=153s
board.sh am62p img8-81d4371c rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=107s
board.sh am62p img9-81d4371c rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=121s
board.sh am62p img10-81d4371c rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=108s
board.sh am62p img11-81d4371c rc=4 verdict=done_lossy boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=110s lost=28
board.sh am62p img12-81d4371c rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=185s
board.sh am62p img13-81d4371c rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=123s
board.sh am62p img14-81d4371c rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=118s
board.sh am62p img15-81d4371c rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=173s
board.sh am62p img16-81d4371c rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=133s
board.sh am62p img17-81d4371c rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=269s
```

The rerun of image 11:

```
board.sh am62p img11-81d4371c rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=125s
```

`board-stage-lossy.py` over the tree named img11 (`done_lossy`, lost=28); after
the rerun: `board-stage-lossy: ok: no done_lossy row in 17 image row(s)`.
Resets: `resets=0` in every row. `back_after` is the span of each row. Session:
2026-12-31 15:13 to 16:09 (UTC, the clock of the machine that ran the runner).
