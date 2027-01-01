<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# 2027-01-01-am62p-glmark2-46cebc48-hwperf-terrain

commit: 46cebc489c7d80826ae0582ced554f130672186f

Verdin AM62P, glmark2 `-b terrain` with the PowerVR HWPerf drain of terrain's first
8 frames, plan #278 item am62p-hwperf-baseline-board (issue #1199). Built from
origin/main `46cebc48`, no source change, with `rustc 1.101.0-nightly
(5d8fec066 2026-10-16)`. Resolved .config: `CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP=y`,
`CONFIG_YAKOGL_DRV_GPU_PVR_TQ_FENCE` not set. Image sha256
`96a18cc72c5479274da4cf9ffe0691e85269df3cb243774f6329a0107e633818`.

```
PVR_ARM_CONF=<overlay> tools/cts/common-images.sh am62p tools/cts/common-tree.txt <img-dir> GM
# overlay: CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF=y
#          CONFIG_GLMARK2_PVR_HWPERF_SCENE="terrain"
#          CONFIG_GLMARK2_ARGS="-b terrain"
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GM/zephyr/zephyr.bin <record dir> GM
```

```
board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0006,6104003f,00258320 back_after=88s unsupported=0
```

Files: `GM.console.txt` (board.sh's capture, through
`tools/cts/console-redact.py`), `hwperf-decode.txt` (`tools/pvr-hwperf/decode.py
--core-mhz 800 --open-questions` over it), `cases.tsv` (`slices.py cases`; its
time a frame includes the drains' console time, so it is not a score).

## A steady frame by pass

Mean (min to max) of frames 1 to 7, ms, from the kick lines' `start_ns` and
`end_ns`. All seven have the same 59 tasks; no packet was dropped and no task
is missing. The log does not name passes: the names rest on the kick order of
`tests/pvr_terrain_kicks.rs`.

| step | ta | 3d | 3dtq | start to end in the frame |
|---|---|---|---|---|
| height map | 0.061 | 6.757 (6.752-6.759) | | 0.00 to 6.98 |
| normal map | 0.138 (0.124-0.171) | 0.239 | | 0.41 to 7.35 |
| terrain draw | 12.513 (12.481-12.549) | 12.872 (12.511-13.105) | | 7.53 to 33.09 |
| chain 1 (9 levels) | | | 1.103 | 33.22 to 35.01 |
| bloom h | 0.059 | 0.435 | | 35.19 to 35.85 |
| chain 2 (8 levels) | | | 0.477 | 35.98 to 37.04 |
| bloom v | 0.060 | 0.305 | | 37.25 to 37.77 |
| chain 3 (8 levels) | | | 0.479 | 37.91 to 38.97 |
| overlay | 0.106 | 2.339 (2.327-2.350) | | 39.19 to 41.79 |
| chain 4 (9 levels) | | | 1.106 | 41.93 to 43.71 |
| tilt-shift h | 0.099 | 3.263 (3.256-3.278) | | 43.99 to 47.51 |
| chain 5 (9 levels) | | | 1.098 | 47.65 to 49.43 |
| tilt-shift v (window) | 0.101 | 3.272 (3.259-3.278) | | 49.63 to 53.17 |
| sum | 13.138 | 29.483 | 4.262 | 46.883 in all |

Busy 46.746, idle 6.420, span 53.165 (52.780-53.534). The run's own
`glmark2-frame` line, drains left out, says 53.812 ms a frame over 64 frames.

Only one pair overlaps: the normal map's `ta` runs inside the height map's `3d`
(0.138 ms). Idle time a frame:

| gap | times a frame | each | sum |
|---|---|---|---|
| between two blits of a chain | 38 | 0.085 | 3.223 |
| end of a pass's `ta` to its own `3d` | 7 | 0.161 | 1.130 |
| end of a chain to the next pass's `ta` | 5 | 0.217 | 1.083 |
| end of a `3d` to the first blit | 5 | 0.134 | 0.669 |
| normal map's `3d` to the terrain draw's `ta` | 1 | 0.182 | 0.182 |
| height map's `3d` to the normal map's `3d` | 1 | 0.133 | 0.133 |

## Transfer jobs

All 43 blits of a frame are on `lane=3dtq` with `post_ns=none` and `ctx=none`.
Five lines a frame have `ufo_fail` above 0: the first blit of each chain, which
waits for the render kick that made level 0.
