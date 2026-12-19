<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin AM62P dEQP-GLES2 1x tree at ee69ea0b

commit: ee69ea0bff7b0fece160c18b8500ff6c5ab74964

The 17 1x images of `tools/cts/am62p-full-tree.txt` were built from
origin/main ee69ea0b, in a worktree of that commit with no change, by
`tools/cts/board-stage.sh am62p deqp`, and run on the Verdin AM62P by
`tools/board.sh am62p tree`. DEQP_WORK (the stage-1 tree) was built by
`tools/cts/deps-env.sh --build DEQP_WORK --board am62p` from the same
worktree. The MS4 image of `tools/cts/am62p-ms4-tree.txt` did not run in this
slice. All 17 images ended `done`, with 0 GPU resets; no image was rerun.

Every image: image build YAKOGL_SAMPLE_TABLE=6c5b8a70
YAKOGL_SAMPLE_TREE=ee69ea0bf, Zephyr af17c0c8aa2a. Session window 2026-12-19
06:10 to 06:57 (host clock).

`imgNN.console.txt` is the run's `console.txt` for image NN, redacted by
`tools/cts/console-redact.py` (the Toradex SoM and carrier serials read
`<serial>`); `cases.tsv` is read from them by `tools/cts/slices.py cases`.

## board.sh verdict lines

```
board.sh am62p img1-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=135s
board.sh am62p img2-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=129s
board.sh am62p img3-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=127s
board.sh am62p img4-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=118s
board.sh am62p img5-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=192s
board.sh am62p img6-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=142s
board.sh am62p img7-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=159s
board.sh am62p img8-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=95s
board.sh am62p img9-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=138s
board.sh am62p img10-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=105s
board.sh am62p img11-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=123s
board.sh am62p img12-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=173s
board.sh am62p img13-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=128s
board.sh am62p img14-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=109s
board.sh am62p img15-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=167s
board.sh am62p img16-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=90s
board.sh am62p img17-ee69ea0b rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=279s
```

## board-stage.sh summary lines

```
board-stage.sh: am62p deqp at ee69ea0b (ee69ea0bf)
board-stage-lossy: ok: no done_lossy row in 17 image row(s)
board-stage.sh: am62p deqp at ee69ea0b done
```
