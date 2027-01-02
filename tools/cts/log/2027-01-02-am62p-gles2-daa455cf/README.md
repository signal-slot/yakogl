<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin AM62P dEQP-GLES2, whole tree (17 images), at daa455cf

commit: daa455cfad3a643af6007d5364f3035bbe67679e

The post-promote stage deqp-tree-am62p (`tools/cts/board-stage.sh am62p deqp`)
on main. Measured on the Verdin AM62P.

## What ran

Stage 1 from `tools/cts/deps-env.sh --build DEQP_WORK --board am62p`. The
stage's commands were run one by one, not through `board-stage.sh`, so the
board was free during the image build:
`tools/cts/am62p-deqp-images.sh tools/cts/am62p-full-tree.txt`, then
`tools/board.sh am62p tree` (`BOARD_BOOT=uboot-mmc`, `TREE_IMAGE_DIR`,
`TREE_TAG`), then `tools/cts/board-stage-lossy.py`.

The console lost result lines of img7 and img13 in the first pass, so
`TREE_ROWS=6,12` ran those two images again. Their consoles here are the
rerun's.

## Image sha256 (first 16 hex)

```
img1 rc=0 bin=3d58a488978e7c86
img2 rc=0 bin=5f286826cfa4c67a
img3 rc=0 bin=95dcabcb74875f70
img4 rc=0 bin=c0dc10cc95eabfaf
img5 rc=0 bin=53fcdff97a3cfc70
img6 rc=0 bin=8afe57a862b5b82b
img7 rc=0 bin=8bff8d1caacfe29f
img8 rc=0 bin=193018f3de9a470d
img9 rc=0 bin=5c2d080c30a4f624
img10 rc=0 bin=ed1645a613f016f5
img11 rc=0 bin=a2f01681b907bdc7
img12 rc=0 bin=1233d476ed4d6371
img13 rc=0 bin=4cce3aaa8c460e19
img14 rc=0 bin=6023d7d5dc409f14
img15 rc=0 bin=17ed0ed7503d0905
img16 rc=0 bin=274622c3cd911407
img17 rc=0 bin=cad67194192307cf
```

## board.sh verdict lines, first pass

```
board.sh am62p img1-daa455cf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=134s
board.sh am62p img2-daa455cf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=122s
board.sh am62p img3-daa455cf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=129s
board.sh am62p img4-daa455cf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=134s
board.sh am62p img5-daa455cf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=189s
board.sh am62p img6-daa455cf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=131s
board.sh am62p img7-daa455cf rc=4 verdict=not_armed boot=uboot-mmc row boot_verdict=not_armed result=none resets=0 record=absent back_after=149s lost=267
board.sh am62p img8-daa455cf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=95s
board.sh am62p img9-daa455cf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=123s
board.sh am62p img10-daa455cf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=108s
board.sh am62p img11-daa455cf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=115s
board.sh am62p img12-daa455cf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=172s
board.sh am62p img13-daa455cf rc=4 verdict=done_lossy boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=136s lost=13
board.sh am62p img14-daa455cf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=116s
board.sh am62p img15-daa455cf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=178s
board.sh am62p img16-daa455cf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=94s
board.sh am62p img17-daa455cf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=280s
board-stage-lossy: FAIL: 1 of 17 image row(s) done_lossy
board-stage-lossy: done_lossy: img13-daa455cf lost=13 (records/am62p/deqp-daa455cf/20270102-1910-img13-daa455cf-4cce3aaa/INDEX.txt)
```

## Rerun of img7 and img13

```
board.sh am62p img7-daa455cf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=159s
board.sh am62p img13-daa455cf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=122s
board-stage-lossy: ok: no done_lossy row in 2 image row(s)
```
