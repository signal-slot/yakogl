<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin AM62P dEQP-GLES2 1x tree at 3476b1e5 (slc-code)

commit: 3476b1e5c308e64807102e26718d15de87d1df87

CODE, the head of branch pvr-slc-code (pull request #29957: the render pool maps its PDS and USC heaps through the SLC). Board evidence for issue #29940 (pull requests #29957 and #29958): the same tree at BASE, CODE and DATA, compared case by case.

The 17 1x images of `tools/cts/am62p-full-tree.txt` were built from a worktree of that commit with no change by `tools/cts/am62p-deqp-images.sh` (the command `tools/cts/board-stage.sh am62p deqp` runs; DEQP_WORK built by `tools/cts/deps-env.sh --build DEQP_WORK --board am62p`) and run on the Verdin AM62P by `tools/board.sh am62p tree` (BOARD_BOOT=uboot-mmc, the serial bridge capture), with TREE_ROWS selecting the rows in two passes: first the rows of the groups that rewrite memory between draws (texture, uniform_api, fbo, vertex_arrays, buffer: TREE_ROWS=7-9,12-14,16), then the rest (TREE_ROWS=0-6,10-11,15).

Images whose capture was lossy (`verdict=done_lossy`: the image's own summary counted a result for every case it began, but the bridge capture spliced or dropped lines, so some result lines could not be read) were run once more alone, into a record of their own: img4. Their `imgNN.console.txt` here is the rerun's console; the first run's verdict line is kept below.

`imgNN.console.txt` is the run's `console.txt` for image NN, redacted by `tools/cts/console-redact.py`; `cases.tsv` is read from them by `tools/cts/slices.py cases`.

## board.sh verdict lines

```
board.sh am62p img1-3476b1e5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=132s
board.sh am62p img2-3476b1e5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=128s
board.sh am62p img3-3476b1e5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=121s
board.sh am62p img4-3476b1e5 rc=4 verdict=done_lossy boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=133s lost=7
board.sh am62p img5-3476b1e5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=196s
board.sh am62p img6-3476b1e5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=141s
board.sh am62p img7-3476b1e5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=161s
board.sh am62p img11-3476b1e5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=113s
board.sh am62p img12-3476b1e5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=184s
board.sh am62p img16-3476b1e5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=93s
board.sh am62p img8-3476b1e5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=95s
board.sh am62p img9-3476b1e5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=138s
board.sh am62p img10-3476b1e5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=108s
board.sh am62p img13-3476b1e5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=137s
board.sh am62p img14-3476b1e5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=118s
board.sh am62p img15-3476b1e5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=173s
board.sh am62p img17-3476b1e5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=270s
board.sh am62p img4-3476b1e5 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=132s
```
