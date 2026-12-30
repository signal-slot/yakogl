<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin AM62P dEQP-GLES2 whole tree at f66f829c

commit: f66f829c1cbba3a69673df6eb367e9440aa56054

The 17 images of `tools/cts/am62p-full-tree.txt`, built from a clean checkout of
f66f829c (on origin/main) by `tools/cts/am62p-deqp-images.sh` and run on the
Verdin AM62P by `tools/board.sh am62p tree` (uboot-mmc, the console captured
from the leased serial bridge). These are the steps of
`tools/cts/board-stage.sh am62p deqp`, run one by one so that the board was
leased only while it was used. Record: `records/am62p/deqp-f66f829c`, and
`records/am62p/deqp-f66f829c-img1` for the second run of image 1.

**The stage's lossy check fails on image 1.** Both of its runs ended with every
case counted as passed by the image's own summary, but both captures lost
result lines (`done_lossy`). `img01.console.txt` is the first run and
`img01-rerun.console.txt` the second; `cases.tsv` is `slices.py cases` over all
the consoles, so image 1's cases are the union of the two, and no case of
`tools/cts/gles2-mustpass.txt` is without a result. Images 2 to 17 are
`verdict=done`.

The first start of image 1 was refused before any reboot (`verdict=refused`:
another client held the serial bridge).

The consoles are each run's `console.txt`, redacted with
`tools/cts/console-redact.py`.

## board.sh verdict lines

```
board.sh am62p img1-f66f829c rc=3 verdict=refused boot=uboot-mmc row boot_verdict=refused result=none resets=absent record=absent back_after=?s
board.sh am62p img1-f66f829c rc=4 verdict=done_lossy boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=120s lost=51
board.sh am62p img1-f66f829c rc=4 verdict=done_lossy boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=134s lost=8
```
