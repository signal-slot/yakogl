<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin AM62P dEQP-GLES2, whole tree (17 images), at 4b6de4bf

commit: 4b6de4bfc0a3661f2e198e99dfb8a499d061d0d9

The post-promote stage deqp-tree-am62p (`tools/cts/board-stage.sh am62p deqp`).
Measured on the Verdin AM62P.

## What ran

Stage 1 from `tools/cts/deps-env.sh --build --board am62p DEQP_WORK`, then the
stage command in one pass. `imgNN.console.txt` is each row's `console.txt`,
redacted by `console-redact.py`; `cases.tsv` is read from them by
`slices.py cases` (both tools as on main; this commit predates them).

The stage exited 1: img1, img4 and img8 ended `done_lossy` (the UART capture
lost bytes). Their images' own summaries count every case begun with a result,
but a case whose line was lost or garbled has no result here: 87 of the 17371
cases begun are absent from `cases.tsv` (79 lines lost, 8 garbled and not read),
all from img1, img4 and img8. Nothing was rerun.

## Image sha256 (first 16 hex)

```
img1 rc=0 bin=430b9f7402f294dc
img2 rc=0 bin=a5923246e2cc5abe
img3 rc=0 bin=8df47b36858e1b74
img4 rc=0 bin=99207316a53336f6
img5 rc=0 bin=5e9735593590388f
img6 rc=0 bin=05196b8002c75e6d
img7 rc=0 bin=dc4c95cc659820d7
img8 rc=0 bin=1f502a7ece35cbba
img9 rc=0 bin=74d34208fb5aff6a
img10 rc=0 bin=871d7a2e518a3fe5
img11 rc=0 bin=2bd7107c93d6ebe9
img12 rc=0 bin=1816b7913ca3da66
img13 rc=0 bin=e82b98030c7ecf85
img14 rc=0 bin=a2b82ccbc9772b08
img15 rc=0 bin=519d56d8345862cc
img16 rc=0 bin=b7280b9248065b5f
img17 rc=0 bin=e3a52ce91b874790
```

## board.sh verdict lines

```
board.sh am62p img1-4b6de4bf rc=4 verdict=done_lossy boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=129s lost=11
board.sh am62p img2-4b6de4bf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=128s
board.sh am62p img3-4b6de4bf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=126s
board.sh am62p img4-4b6de4bf rc=4 verdict=done_lossy boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=126s lost=59
board.sh am62p img5-4b6de4bf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=182s
board.sh am62p img6-4b6de4bf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=142s
board.sh am62p img7-4b6de4bf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=158s
board.sh am62p img8-4b6de4bf rc=4 verdict=done_lossy boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=131s lost=9
board.sh am62p img9-4b6de4bf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=177s
board.sh am62p img10-4b6de4bf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=104s
board.sh am62p img11-4b6de4bf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=121s
board.sh am62p img12-4b6de4bf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=185s
board.sh am62p img13-4b6de4bf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=127s
board.sh am62p img14-4b6de4bf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=118s
board.sh am62p img15-4b6de4bf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=172s
board.sh am62p img16-4b6de4bf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=116s
board.sh am62p img17-4b6de4bf rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=282s
board-stage-lossy: FAIL: 3 of 17 image row(s) done_lossy
board-stage-lossy: done_lossy: img1-4b6de4bf lost=11
board-stage-lossy: done_lossy: img4-4b6de4bf lost=59
board-stage-lossy: done_lossy: img8-4b6de4bf lost=9
```
