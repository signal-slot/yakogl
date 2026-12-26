<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin AM62P dEQP-GLES2, whole tree (17 images), at 194c1738

commit: 194c17389ebf713927c3072031d1702cf873016a

Post-promote stage `deqp-tree-am62p`. Measured on the Verdin AM62P.

## What ran

```
tools/cts/board-stage.sh am62p deqp
```

17 images of `tools/cts/am62p-full-tree.txt` built from origin/main `194c1738`
(stage 1 from `tools/cts/deps-env.sh --build --board am62p DEQP_WORK`), run by
`tools/board.sh am62p tree` with `BOARD_BOOT=uboot-mmc`. Image build stamp
`YAKOGL_SAMPLE_TABLE=6c5b8a70 YAKOGL_SAMPLE_TREE=194c17389`, Zephyr `af17c0c8aa2a`.
`imgNN.console.txt` is each run's `console.txt`, redacted by
`tools/cts/console-redact.py`; `cases.tsv` is read from them by
`tools/cts/slices.py cases`.

## board.sh verdict lines

```
board.sh am62p img1-194c1738 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=130s
board.sh am62p img2-194c1738 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=120s
board.sh am62p img3-194c1738 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=117s
board.sh am62p img4-194c1738 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=131s
board.sh am62p img5-194c1738 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=197s
board.sh am62p img6-194c1738 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=146s
board.sh am62p img7-194c1738 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=151s
board.sh am62p img8-194c1738 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=105s
board.sh am62p img9-194c1738 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=134s
board.sh am62p img10-194c1738 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=110s
board.sh am62p img11-194c1738 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=133s
board.sh am62p img12-194c1738 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=189s
board.sh am62p img13-194c1738 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=130s
board.sh am62p img14-194c1738 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=113s
board.sh am62p img15-194c1738 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=175s
board.sh am62p img16-194c1738 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=103s
board.sh am62p img17-194c1738 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=266s
```

Resets: 0 in every row (`resets=0`); no row `done_with_resets`, `done_lossy`
(`board-stage-lossy: ok: no done_lossy row in 17 image row(s)`) or stopped.
`back_after` is the span of each row. Every row ended `verdict=done`.
