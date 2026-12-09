<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin AM62P: common row GM (glmark2-es2 800x600, 33 scenes) at 07d901c6

commit: 07d901c6157861e1b6f8b847923a4c64433641ee

Item run-am62p-slices-07d901c6 of plan #362 (issue #1196). Row GM of
`tools/cts/common-tree.txt` on the Toradex Verdin AM62P (PowerVR BXS-4-64),
run day 2026-12-09, board clock (JST). Its twin is the GT row,
`../2026-12-09-am62p-gltest-07d901c6/`, of the same session and images.

## What ran, against what

- Commit `07d901c6` (`07d901c6157861e1b6f8b847923a4c64433641ee`, on
  `origin/main`), checked out detached in a worktree of its own; nothing on
  top of it.
- Image `driver/samples/zephyr/glmark2` (common-tree.txt's GM line: the
  sample's default benchmark set, 800x600), built by
  `tools/cts/common-images.sh` through `cts-common.sh am62p build`:
  `GM rc=0 sha256=95e17e3e3db5b2ea23394632b980303daf6523e25c4bc6aeecf7d783b974bc3e
  build=YAKOGL_SAMPLE_TABLE=6c5b8a70,YAKOGL_SAMPLE_TREE=07d901c61`;
  13,784,816 bytes, footprint 157,622,272 bytes; Zephyr `af17c0c8aa2a`.
  Staged on the board and read back equal before the reboot.

## The commands

One command, from the worktree, the board and console from the farm's
leases of `target:am62p` and `target:am62p-console` (`RESOURCE_AM62P_SSH`,
`RESOURCE_AM62P_CONSOLE_HOST`/`_PORT`; names only):

    tools/cts/board-stage.sh am62p common

It ran `tools/cts/cts-common.sh am62p build build/common/am62p-07d901c6`,
then `tools/cts/cts-common.sh am62p run build/common/am62p-07d901c6
records/am62p/common-07d901c6` (`tools/board.sh am62p tree`,
`BOARD_BOOT=uboot-mmc`, the U-Boot one-shot route), and left the dated
record `records/am62p/20261209-0809-common-07d901c6` (gitignored, on the
host). The stage ended `board-stage.sh: am62p common at 07d901c6 done`,
exit 0.

## Verdict

The row's verdict line, verbatim as `tools/board.sh` printed it:

    board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f01e9,6184003f,00258320 back_after=426s unsupported=0

The run's summary lines, verbatim from `GM.console.txt`:

    glmark2 Score: 489
    glmark2: score 489: 33 scenes ran, 0 failed, 0 unsupported (33 list entries)
    glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0
    glmark2: GL errors raised 0, draws that sampled an incomplete texture 0
    I: render freelists: reserve refills refused 0 (0 KiB); firmware UPDATE_STATS: partial renders 0, out of memory 0, TA stores 0, 3D stores 0, CDM stores 0, TDM stores 0, other 0
    yakogl: draws refused 0
    glmark2: PASS

`tools/cts/common-tally.py` (run by the stage) printed for the row:

    glmark2 score 489; scenes ran 33, failed 0, unsupported 0; status 1 (pass); first failed: none; unsupported: none, none; GL errors raised 0, draws that sampled an incomplete texture 0
    glmark2 cell amber; scenes in the console 33, clean 33, with known-bad lines 0
    glmark2 pictures against column am62p: 33 scenes, match 29, mismatch 4

The four scenes it printed as picture mismatches against
`tools/cts/glmark2-pictures.txt`: `[desktop] blur-radius=5:...`,
`[jellyfish] <default>`, `[terrain] <default>` and `[refract] <default>`
(the probes are in the console's `glmark2-picture:` lines). They are recorded
here, not judged.

## Slow scenes (#1199, #1006, #1198): recorded, not judged

From the console (`FrameTime` lines; `glmark2-counters` for re-posts):

- `[terrain] <default>`: FPS 13, 79.951 ms a frame; 126 frames, 126
  re-posted kicks (`fence ... not moved at 20 ms`), 0 wait timeouts.
- `[shadow] <default>`: FPS 95, 10.588 ms a frame; 947 frames, 0 re-posts.
- `[refract] <default>`: FPS 29, 34.920 ms a frame; 288 frames, 1 re-post.

## Resets and span

- GPU resets 0 (the console's own line; `resets=0` in the verdict line). The
  board reboots by design into the image and back to Linux
  (`back_after=426s`, Linux answered ssh again).
- Zephyr boot 08:10:12, score 08:15:53, SoC reset 08:16:13 (JST).

## Files

- `GM.console.txt`: the run's console from `*** Booting Zephyr OS build` to
  the SoC reset (U-Boot and Linux left out: they carry the module's serial
  number). The figures above and `cases.tsv` are read from it.
- `cases.tsv`: written by `python3 -I tools/cts/slices.py cases` (33 scenes
  and `glmark2 score`, value in ms a frame).
