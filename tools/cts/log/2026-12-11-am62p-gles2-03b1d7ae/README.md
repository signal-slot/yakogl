<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin AM62P dEQP-GLES2 whole tree, 1x and ms4, at 03b1d7ae

commit: 03b1d7ae2ef9e600478fd2cacdb45503653389e2

Every image was built from origin/main 03b1d7ae by
`tools/cts/board-stage.sh am62p deqp` (the 17 images of
`tools/cts/am62p-full-tree.txt`) and `tools/cts/board-stage.sh am62p ms4`
(the MS4 image of `tools/cts/am62p-ms4-tree.txt`, config rgba8888d24s8ms4),
and run on the Verdin AM62P by `tools/board.sh am62p tree`.

`slices.py cases` reads the consoles in name order. `ms4.console.txt` comes
last, so its 16 `multisample.*` results replace the NotSupported answers of
the 1x image 17.

The tree's own run of image 13 ended `done_lossy`: 20 result lines were lost in
the serial capture, while the image's own counters show 1267 of 1267 Pass.
That image was run once more, with the same build and the same image sha256
(ac4f954e). `img13.console.txt` is that rerun. The first run is kept as
`img13.run1-lossy.txt`, and no result is read from it.

## board.sh verdict lines

1x tree (`board-stage.sh am62p deqp`):

```
board.sh am62p img1-03b1d7ae rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=128s
board.sh am62p img2-03b1d7ae rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=130s
board.sh am62p img3-03b1d7ae rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=124s
board.sh am62p img4-03b1d7ae rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=117s
board.sh am62p img5-03b1d7ae rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=190s
board.sh am62p img6-03b1d7ae rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=144s
board.sh am62p img7-03b1d7ae rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=160s
board.sh am62p img8-03b1d7ae rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=132s
board.sh am62p img9-03b1d7ae rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=181s
board.sh am62p img10-03b1d7ae rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=103s
board.sh am62p img11-03b1d7ae rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=124s
board.sh am62p img12-03b1d7ae rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=185s
board.sh am62p img13-03b1d7ae rc=4 verdict=done_lossy boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=116s lost=20
board.sh am62p img14-03b1d7ae rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=120s
board.sh am62p img15-03b1d7ae rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=166s
board.sh am62p img16-03b1d7ae rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=104s
board.sh am62p img17-03b1d7ae rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=276s
```

The rerun of image 13 (`TREE_ROWS=12 tools/board.sh am62p tree`):

```
board.sh am62p img13-03b1d7ae rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=124s
```

ms4 (`board-stage.sh am62p ms4`):

```
board.sh am62p MS4 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=81s
```

## board-stage.sh summary lines

am62p deqp:

```
board-stage.sh: am62p deqp at 03b1d7ae (03b1d7ae2)
board-stage-lossy: FAIL: 1 of 17 image row(s) done_lossy
board-stage-lossy: done_lossy: img13-03b1d7ae lost=20 (records/am62p/deqp-03b1d7ae/20261211-2003-img13-03b1d7ae-ac4f954e/INDEX.txt)
board-stage.sh: tree record has done_lossy rows or is unreadable (board-stage-lossy.py exit 1)
```

am62p ms4:

```
board-stage.sh: am62p ms4 at 03b1d7ae (03b1d7ae2)
board-stage-lossy: ok: no done_lossy row in 1 image row(s)
board-stage.sh: am62p ms4 at 03b1d7ae done
```
