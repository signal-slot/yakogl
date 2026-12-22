<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin AM62P dEQP-GLES2 1x tree at 0373acd3

commit: 0373acd34d20ea91b36e0e746346216d5a521122

BASE, the merge base of origin/main and pvr-slc-code (main as both branches were rebased on 2026-12-22). Board evidence for issue #29940 (pull requests #29957 and #29958): the same tree at BASE, CODE and DATA, compared case by case.

The 17 1x images of `tools/cts/am62p-full-tree.txt` were built from a worktree of that commit with no change by `tools/cts/am62p-deqp-images.sh` (the command `tools/cts/board-stage.sh am62p deqp` runs; DEQP_WORK built by `tools/cts/deps-env.sh --build DEQP_WORK --board am62p`) and run on the Verdin AM62P by `tools/board.sh am62p tree` (BOARD_BOOT=uboot-mmc, the serial bridge capture), with TREE_ROWS selecting the rows in two passes: first the rows of the groups that rewrite memory between draws (texture, uniform_api, fbo, vertex_arrays, buffer: TREE_ROWS=7-9,12-14,16), then the rest (TREE_ROWS=0-6,10-11,15).

Images whose capture was lossy (`verdict=done_lossy`: the image's own summary counted a result for every case it began, but the bridge capture spliced or dropped lines, so some result lines could not be read) were run once more alone, into a record of their own: img1 img11. Their `imgNN.console.txt` here is the rerun's console; the first run's verdict line is kept below.

`imgNN.console.txt` is the run's `console.txt` for image NN, redacted by `tools/cts/console-redact.py`; `cases.tsv` is read from them by `tools/cts/slices.py cases`.

## board.sh verdict lines

```
board.sh am62p img1-0373acd3 rc=4 verdict=done_lossy boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=133s lost=11
board.sh am62p img2-0373acd3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=131s
board.sh am62p img3-0373acd3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=122s
board.sh am62p img4-0373acd3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=133s
board.sh am62p img5-0373acd3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=194s
board.sh am62p img6-0373acd3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=147s
board.sh am62p img7-0373acd3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=163s
board.sh am62p img11-0373acd3 rc=4 verdict=done_lossy boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=114s lost=5
board.sh am62p img12-0373acd3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=199s
board.sh am62p img16-0373acd3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=93s
board.sh am62p img8-0373acd3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=104s
board.sh am62p img9-0373acd3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=138s
board.sh am62p img10-0373acd3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=115s
board.sh am62p img13-0373acd3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=124s
board.sh am62p img14-0373acd3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=119s
board.sh am62p img15-0373acd3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=171s
board.sh am62p img17-0373acd3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=280s
board.sh am62p img1-0373acd3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=133s
board.sh am62p img11-0373acd3 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=114s
```
