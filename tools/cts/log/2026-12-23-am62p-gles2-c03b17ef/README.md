<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin AM62P dEQP-GLES2 1x tree at c03b17ef

commit: c03b17ef61c5da0c85526ae92b1d6d7953e24845

The post-promote stage `deqp-tree-am62p` at main commit c03b17ef. The 17 1x images of `tools/cts/am62p-full-tree.txt` were built from that commit with no change by `tools/cts/am62p-deqp-images.sh` (the command `tools/cts/board-stage.sh am62p deqp` runs; DEQP_WORK built by `tools/cts/deps-env.sh --build DEQP_WORK --board am62p`) and run on the Verdin AM62P by `tools/board.sh am62p tree` (BOARD_BOOT=uboot-mmc, the serial bridge capture). No capture was lossy: every image ended with verdict=done and resets=0.

`imgNN.console.txt` is the run's `console.txt` for image NN, redacted by `tools/cts/console-redact.py`; `cases.tsv` is read from them by `tools/cts/slices.py cases`.

## board.sh verdict lines

```
board.sh am62p img1-c03b17ef rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=137s
board.sh am62p img2-c03b17ef rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=118s
board.sh am62p img3-c03b17ef rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=123s
board.sh am62p img4-c03b17ef rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=131s
board.sh am62p img5-c03b17ef rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=186s
board.sh am62p img6-c03b17ef rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=149s
board.sh am62p img7-c03b17ef rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=155s
board.sh am62p img8-c03b17ef rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=100s
board.sh am62p img9-c03b17ef rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=138s
board.sh am62p img10-c03b17ef rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=107s
board.sh am62p img11-c03b17ef rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=122s
board.sh am62p img12-c03b17ef rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=182s
board.sh am62p img13-c03b17ef rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=120s
board.sh am62p img14-c03b17ef rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=118s
board.sh am62p img15-c03b17ef rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=165s
board.sh am62p img16-c03b17ef rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=95s
board.sh am62p img17-c03b17ef rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=279s
```
