<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin AM62P dEQP-GLES2 whole tree at 0e958d2a

commit: 0e958d2a8c345477560f54472be2256da21b9077

Every image was built from a clean worktree of origin/main's 0e958d2a by
`tools/cts/board-stage.sh am62p deqp` (the 17 images of
`tools/cts/am62p-full-tree.txt`) and run on the Verdin AM62P by
`tools/board.sh am62p tree` (U-Boot from the eMMC, the console captured from
the leased serial bridge). Record: `records/am62p/deqp-0e958d2a` on the host.

Images 1 to 9 ran while the stage was still building the later images: the
same `tools/board.sh am62p tree` command and environment, with `TREE_ROWS`,
into the same record. The stage's own tree step then skipped images 1 to 8 as
finished and ran images 9 to 17. Two runs in the record are not used here:

- The first start of image 1 was refused before any reboot (`verdict=refused`:
  another client held the serial bridge).
- Image 9 ran twice. The stage's tree step started image 9 while the first run
  of it was still going, waited for the board lock and ran it again; that
  second capture has no start of the run (`verdict=not_armed`, `lost=158`),
  though the image's own summary counted every case as passed.
  `img09.console.txt` is the first run, `verdict=done` with nothing lost.

`imgNN.console.txt` is each row's `console.txt`, redacted with
`tools/cts/console-redact.py`; `cases.tsv` is `slices.py cases` over them.

## board.sh verdict lines

All runs of the record, as the stage's tally printed them:

```
board.sh am62p img1-0e958d2a rc=3 verdict=refused boot=uboot-mmc row boot_verdict=refused result=none resets=absent record=absent back_after=?s
board.sh am62p img1-0e958d2a rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=133s
board.sh am62p img2-0e958d2a rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=129s
board.sh am62p img3-0e958d2a rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=126s
board.sh am62p img4-0e958d2a rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=123s
board.sh am62p img5-0e958d2a rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=195s
board.sh am62p img6-0e958d2a rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=138s
board.sh am62p img7-0e958d2a rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=163s
board.sh am62p img8-0e958d2a rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=95s
board.sh am62p img9-0e958d2a rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=140s
board.sh am62p img9-0e958d2a rc=4 verdict=not_armed boot=uboot-mmc row boot_verdict=not_armed result=none resets=0 record=absent back_after=138s lost=158
board.sh am62p img10-0e958d2a rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=108s
board.sh am62p img11-0e958d2a rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=114s
board.sh am62p img12-0e958d2a rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=188s
board.sh am62p img13-0e958d2a rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=131s
board.sh am62p img14-0e958d2a rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=118s
board.sh am62p img15-0e958d2a rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=172s
board.sh am62p img16-0e958d2a rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=103s
board.sh am62p img17-0e958d2a rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=273s
```

## board-stage.sh summary lines

```
board-stage.sh: am62p deqp at 0e958d2a (0e958d2a8)
board-stage-lossy: ok: no done_lossy row in 17 image row(s)
board-stage.sh: am62p deqp at 0e958d2a done
```
