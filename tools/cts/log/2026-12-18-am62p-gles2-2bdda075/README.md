<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin AM62P dEQP-GLES2 whole tree at 2bdda075

commit: 2bdda0758bb779706a953834beca37be7d421041

Every image was built from origin/main 2bdda075 by
`tools/cts/board-stage.sh am62p deqp` (the 17 images of
`tools/cts/am62p-full-tree.txt`) and run on the Verdin AM62P by
`tools/board.sh am62p tree` (U-Boot from the eMMC, the console captured from
the leased serial bridge). Record: `records/am62p/deqp-2bdda075` on the host.
Every row ran once; no row was rerun.

`imgNN.console.txt` is each row's `console.txt`, redacted with
`tools/cts/console-redact.py`; `cases.tsv` is `slices.py cases` over them.

## board.sh verdict lines

```
board.sh am62p img1-2bdda075 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=123s
board.sh am62p img2-2bdda075 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=115s
board.sh am62p img3-2bdda075 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=126s
board.sh am62p img4-2bdda075 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=120s
board.sh am62p img5-2bdda075 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=188s
board.sh am62p img6-2bdda075 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=140s
board.sh am62p img7-2bdda075 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=158s
board.sh am62p img8-2bdda075 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=102s
board.sh am62p img9-2bdda075 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=128s
board.sh am62p img10-2bdda075 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=95s
board.sh am62p img11-2bdda075 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=116s
board.sh am62p img12-2bdda075 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=181s
board.sh am62p img13-2bdda075 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=128s
board.sh am62p img14-2bdda075 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=118s
board.sh am62p img15-2bdda075 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=172s
board.sh am62p img16-2bdda075 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=102s
board.sh am62p img17-2bdda075 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=279s
```

## board-stage.sh summary lines

```
board-stage.sh: am62p deqp at 2bdda075 (2bdda0758)
board-stage-lossy: ok: no done_lossy row in 17 image row(s)
board-stage.sh: am62p deqp at 2bdda075 done
```
