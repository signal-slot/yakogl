<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin AM62P dEQP-GLES2 1x tree at 9cc39b82 (slc-data)

commit: 9cc39b822c8a7bd37e23b73181561cf1c483ee75

DATA, the head of branch pvr-slc-data (pull request #29958, stacked on #29957: the GENERAL heap through the SLC too). Board evidence for issue #29940 (pull requests #29957 and #29958): the same tree at BASE, CODE and DATA, compared case by case.

The 17 1x images of `tools/cts/am62p-full-tree.txt` were built from a worktree of that commit with no change by `tools/cts/am62p-deqp-images.sh` (the command `tools/cts/board-stage.sh am62p deqp` runs; DEQP_WORK built by `tools/cts/deps-env.sh --build DEQP_WORK --board am62p`) and run on the Verdin AM62P by `tools/board.sh am62p tree` (BOARD_BOOT=uboot-mmc, the serial bridge capture), with TREE_ROWS selecting the rows in two passes: first the rows of the groups that rewrite memory between draws (texture, uniform_api, fbo, vertex_arrays, buffer: TREE_ROWS=7-9,12-14,16), then the rest (TREE_ROWS=0-6,10-11,15).

Images whose capture was lossy (`verdict=done_lossy`: the image's own summary counted a result for every case it began, but the bridge capture spliced or dropped lines, so some result lines could not be read) were run once more alone, into a record of their own: img15 img13. Their `imgNN.console.txt` here is the rerun's console; the first run's verdict line is kept below.

For image 13 the first rerun could not reach the serial bridge (`capture: cannot reach` the bridge, `verdict=scan_failed`, no console kept; the board came back to Linux); it was run once more, into a third record, and that run's console is `img13.console.txt` here.

One result line of image 4 (`dEQP-GLES2.functional.shaders.preprocessor.predefined_macros.file_fragment`) was cut by the capture and is not in `cases.tsv`; that image was not rerun. Its own line `deqp: done: 1100 passed, 0 failed, 0 not supported, 0 warnings` (in `img04.console.txt`) counts every case of the image as passed.

`imgNN.console.txt` is the run's `console.txt` for image NN, redacted by `tools/cts/console-redact.py`; `cases.tsv` is read from them by `tools/cts/slices.py cases`.

## board.sh verdict lines

```
board.sh am62p img1-9cc39b82 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=125s
board.sh am62p img2-9cc39b82 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=120s
board.sh am62p img3-9cc39b82 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=121s
board.sh am62p img4-9cc39b82 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=118s
board.sh am62p img5-9cc39b82 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=184s
board.sh am62p img6-9cc39b82 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=148s
board.sh am62p img7-9cc39b82 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=163s
board.sh am62p img11-9cc39b82 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=114s
board.sh am62p img12-9cc39b82 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=181s
board.sh am62p img16-9cc39b82 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=113s
board.sh am62p img8-9cc39b82 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=106s
board.sh am62p img9-9cc39b82 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=143s
board.sh am62p img10-9cc39b82 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=112s
board.sh am62p img13-9cc39b82 rc=4 verdict=done_lossy boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=124s lost=47
board.sh am62p img14-9cc39b82 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=117s
board.sh am62p img15-9cc39b82 rc=4 verdict=done_lossy boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=174s lost=83
board.sh am62p img17-9cc39b82 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=293s
board.sh am62p img13-9cc39b82 rc=4 verdict=scan_failed boot=uboot-mmc row boot_verdict=scan_failed result=none resets=absent record=absent back_after=785s
board.sh am62p img15-9cc39b82 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=173s
board.sh am62p img13-9cc39b82 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=123s
```
