<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# 2027-01-01-am62p-glmark2-46cebc48-hwperf-refract

commit: 46cebc489c7d80826ae0582ced554f130672186f

Verdin AM62P, glmark2 `-b refract` with the PowerVR HWPerf drain of refract's first
8 frames, plan #278 item am62p-hwperf-baseline-board (issue #1199). Built from
origin/main `46cebc48`, no source change, with `rustc 1.101.0-nightly
(5d8fec066 2026-10-16)`. Resolved .config: `CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP=y`,
`CONFIG_YAKOGL_DRV_GPU_PVR_TQ_FENCE` not set. Image sha256
`9cd3f3b2ed1512d3fabb6bb3057ffccb91abe83d90934c5bb99f6af82b993c2c`.

```
PVR_ARM_CONF=<overlay> tools/cts/common-images.sh am62p tools/cts/common-tree.txt <img-dir> GM
# overlay: CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF=y
#          CONFIG_GLMARK2_PVR_HWPERF_SCENE="refract"
#          CONFIG_GLMARK2_ARGS="-b refract"
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GM/zephyr/zephyr.bin <record dir> GM
```

```
board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f001a,6104003f,00258320 back_after=101s unsupported=0
```

Files: `GM.console.txt` (board.sh's capture, through
`tools/cts/console-redact.py`), `hwperf-decode.txt` (`tools/pvr-hwperf/decode.py
--core-mhz 800 --open-questions` over it), `cases.tsv` (`slices.py cases`; its
time a frame includes the drains' console time, so it is not a score).

## A steady frame by pass

Mean (min to max) of frames 1 to 7, ms, from the kick lines' `start_ns` and
`end_ns`. A frame is two kicks and one chain of ten blits. No packet was
dropped. The log does not name passes: the names rest on the kick order.

| step | ta | 3d | 3dtq | start to end in the frame |
|---|---|---|---|---|
| depth pass (1600x1200) | 12.089 (9.948-13.925) | 11.169 (11.103-11.254) | | 0.00 to 23.43 |
| chain (10 levels) | | | 3.932 (3.885-3.956) | 23.56 to 28.26 |
| main pass (window) | 2.980 (2.920-3.089) | **no complete task**, at least 5.77 (5.33-6.31), see below | | 30.60 to |

The depth pass's `ta` falls in every frame, 13.925 to 9.948; its `3d` does not
move. Of the chain, level 1 (800x600) is 2.83 to 2.89 and level 2 is 0.51 to 0.52.

Sum of the complete tasks 30.170; with the bound for the main `3d`, about 36.
Nothing overlaps inside a drained frame. Idle up to the end of the main `ta`:
3.410, of which 2.337 before the main `ta`, 0.771 between blits (9 of 0.086),
0.170 from the depth `ta` to its `3d`, 0.132 before the chain.

**The main pass's `3d`.** The swap does not wait for its own frame, so this
task is still running when a frame is drained (`open=1`, 7 of 7 steady frames)
and its finish is an `unmatched=1` in the next drain. Its start is known: 0.17
after the end of its `ta` (`busy_open_ns` counts from it to the drain's last
packet). The next drain's first packet comes 6.31, 6.07, 5.86, 5.63, 5.43 and
5.33 after that start, for frames 1 to 6. The finish is in that drain, so each
is a lower bound; with nothing else submitted the first packet may be the finish
itself, but the log does not say so. Frame 0, where the task did complete, has
7.313; that frame is not steady (its depth `3d` is 7.066).

**The idle time before the main `ta` belongs to the drained frames.** The
driver prints its re-post line (113 to 115 characters, 9.8 to 10.0 ms at 115200
baud, logging is immediate) for the first 8 re-posts and then every 256th. In
each drained frame it prints 20 ms into the wait, and the main pass is posted
30.4 to 31.1 ms after the depth pass wherever the chain ended (26.2 to 30.2).
Later frames re-post without a line.

## Against the frame time

The run's `glmark2-frame` line, drains left out, says 29.686 ms a frame over
270 frames. The drained frames up to the end of the main `ta`, less the gap
before it, take 33.09 falling to 28.98 (mean 31.24) as the depth pass's `ta`
falls. That fits the frame time when the main `3d` runs beside the next frame's
depth `ta`; no undrained frame was measured, so that overlap is inferred.

## Transfer jobs

All 10 blits of a frame are on `lane=3dtq` with `post_ns=none` and `ctx=none`.
One line a frame has `ufo_fail` above 0: the first blit, which waits for the
depth pass.
