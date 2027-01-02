<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin AM62P dEQP-GLES2, whole tree (17 images), at a74637cb

commit: a74637cb41fcfa23a0cc69acda9a3f5d8b28ed12

The post-promote stage deqp-tree-am62p (`tools/cts/board-stage.sh am62p deqp`)
on main. Measured on the Verdin AM62P.

## What ran

Stage 1 from `tools/cts/deps-env.sh --build --board am62p DEQP_WORK`, then the
stage command, in one pass. Image build stamp `YAKOGL_SAMPLE_TABLE=6c5b8a70 YAKOGL_SAMPLE_TREE=a74637cb4; zephyr: af17c0c8aa2a`.
`imgNN.console.txt` is each row's `console.txt`, redacted by
`tools/cts/console-redact.py`; `cases.tsv` is read from them by
`tools/cts/slices.py cases`.

## Image sha256 (first 16 hex)

```
img1 rc=0 bin=f5ab22a197928628
img2 rc=0 bin=83ae85abc74d23ee
img3 rc=0 bin=b228db7509af7ba3
img4 rc=0 bin=43646dda43cff6f3
img5 rc=0 bin=4ee7cb121719d16e
img6 rc=0 bin=9d60982dcae94926
img7 rc=0 bin=f558ed1fa13fa5b7
img8 rc=0 bin=482ddc4799c08941
img9 rc=0 bin=f93d785d55385018
img10 rc=0 bin=649066a893e698f2
img11 rc=0 bin=10bc7ae315b47e1f
img12 rc=0 bin=9be2cb7b0ca9f247
img13 rc=0 bin=90c5976b43123125
img14 rc=0 bin=affeb72781d33937
img15 rc=0 bin=a7965993750c9a53
img16 rc=0 bin=18673083531753b3
img17 rc=0 bin=7afc47c64b647fc1
```

## board.sh verdict lines

```
board.sh am62p img1-a74637cb rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=125s
board.sh am62p img2-a74637cb rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=122s
board.sh am62p img3-a74637cb rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=131s
board.sh am62p img4-a74637cb rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=134s
board.sh am62p img5-a74637cb rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=196s
board.sh am62p img6-a74637cb rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=144s
board.sh am62p img7-a74637cb rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=154s
board.sh am62p img8-a74637cb rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=103s
board.sh am62p img9-a74637cb rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=123s
board.sh am62p img10-a74637cb rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=111s
board.sh am62p img11-a74637cb rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=114s
board.sh am62p img12-a74637cb rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=184s
board.sh am62p img13-a74637cb rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=132s
board.sh am62p img14-a74637cb rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=121s
board.sh am62p img15-a74637cb rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=202s
board.sh am62p img16-a74637cb rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=95s
board.sh am62p img17-a74637cb rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=273s
board-stage-lossy: ok: no done_lossy row in 17 image row(s)
```
