<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin AM62P dEQP-GLES2 1x tree at ee69ea0b

commit: ee69ea0bff7b0fece160c18b8500ff6c5ab74964

The 17 images of `tools/cts/am62p-full-tree.txt` were built from main
ee69ea0b by `tools/cts/board-stage.sh am62p deqp` and run on the Verdin AM62P
by `tools/board.sh am62p tree`. The MS4 image did not run.

The first stage run was cut off by a background time limit after image 9 and
during image 10; the stage was started again and reused the built images, so
images 1-9 come from the first run and 10-17 from the second. Image 10's first
attempt ended `scan_failed` (rc 4, a bridge capture timeout, no result) and
was run again with the same image; `img10.console.txt` is that rerun.

## board.sh verdict lines

```
board.sh am62p img8-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=103s
board.sh am62p img10-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=108s
board.sh am62p img11-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=110s
board.sh am62p img13-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=115s
board.sh am62p img16-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=116s
board.sh am62p img14-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=117s
board.sh am62p img3-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=121s
board.sh am62p img2-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=125s
board.sh am62p img4-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=133s
board.sh am62p img9-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=136s
board.sh am62p img1-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=137s
board.sh am62p img6-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=138s
board.sh am62p img7-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=165s
board.sh am62p img15-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=168s
board.sh am62p img5-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=188s
board.sh am62p img12-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=199s
board.sh am62p img17-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=280s
```
