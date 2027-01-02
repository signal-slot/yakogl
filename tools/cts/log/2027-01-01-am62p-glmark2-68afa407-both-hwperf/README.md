<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# 2027-01-01-am62p-glmark2-68afa407-both-hwperf

commit: 68afa407405f6fb0d2cf67db925f3088a9ea59bb

Verdin AM62P, plan #278 item am62p-reuse-gang-board (issue #1199): `CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE` (reuse) and `CONFIG_YAKOGL_DRV_GPU_PVR_FETCH_GANG` (gang), each off and on, from one commit.

Arm BOTH, terrain alone, HWPerf drains of its first 64 frames and of the stretch after them. Not a score: the drains print between frames. GPU recoveries 0, wait timeouts 0. Every drain in tables: `python3 -I tools/pvr-hwperf/decode.py --core-mhz 800 --open-questions GM.console.txt`.

GPU time of terrain's passes, ms, frames 8 to 63 (the mean of the frames whose 16 task lines all arrived on the console; OFF 51, BOTH 49), by the order of the kicks; `ta` geometry, `3d` fragment:

| pass | OFF ta | OFF 3d | GANG, list not ready (BOTH's first 64 frames) ta | 3d |
|---|---|---|---|---|
| 1, noise | 0.061 | 6.741 | 0.062 | 6.745 |
| 2, normal map | 0.132 | 0.238 | 0.123 | 0.262 |
| 3, the terrain draw | 12.483 | 10.541 | 12.485 | 9.161 |
| 4 | 0.059 | 0.435 | 0.059 | 0.436 |
| 5 | 0.059 | 0.284 | 0.059 | 0.285 |
| 6 | 0.106 | 2.270 | 0.107 | 2.270 |
| 7 | 0.098 | 2.987 | 0.099 | 2.987 |
| 8, window | 0.101 | 2.967 | 0.101 | 2.967 |
| the mipmap chains (43 blits) | | 4.2 | | 4.2 |

**With the list.** It is whole after 67 draws, later than the 64 frames that can be drained one by one (the option's largest number). So terrain runs twice: the second scene's start drain holds what the firmware wrote after frame 63, until its buffer was full: lane totals of OFF 286 and BOTH 291 render kicks, about 36 frames (`err=Some(Truncated ...)` is the packet the buffer ended in). Less the other passes above, and for BOTH less the three frames still drawn in order, the terrain draw is:

| | ta | 3d |
|---|---|---|
| OFF | 12.5 to 12.9 | 11.0 to 11.3 |
| BOTH | 5.4 to 5.6 | 7.6 to 7.8 |

The ranges are whether the incomplete last frame holds its terrain draw. OFF read this way is 0 to 3 % above its own per-kick `ta` and 4 to 7 % above its `3d` (the camera has moved on).

**Frame times.** `frame_us` of each drained frame, its drain left out (the GPU is idle at its start): frames 1 to 63 at most 48.0 ms in OFF and 52.1 in BOTH, where frames 1 to 7 take 51.9 to 52.1 and frames 8 on 45.3 to 45.9 (two of its 64 lines were lost on the console). Frame 0 is 267 and 292 ms, set-up included: a program that qualifies for shared waits is built more than once. All 150 s: OFF 46.988 ms over 2089 frames, BOTH 36.736 over 2673; the frames after the list is whole 36.4 (computed).

The session: `am62p-glmark2-68afa407-` `off`, `off-rerun`, `reuse`, `gang`, `both` (33 scenes), `off-repeat`, `both-repeat`, `off-fb`, `off-fb-rerun`, `both-fb`, `off-hwperf`, `both-hwperf`, `refract-hwperf`, and `am62p-gltest-68afa407-both`. Picture values were compared before any time was read as a result.

Built from origin/main `68afa407`, no source change, with `rustc 1.101.0-nightly (5d8fec066 2026-10-16)`. Image sha256 `b09ef7f5de895168b15520fa4d2a2ba2c1ff3dee39b05208b58d6dba6d5b7015`.

```
PVR_ARM_CONF=<overlay> tools/cts/common-images.sh am62p tools/cts/common-tree.txt <img-dir> GM
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GM/zephyr/zephyr.bin <record dir> GM
```

The overlay, each option checked in the image's resolved `.config`:

```
CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE=y
CONFIG_YAKOGL_DRV_GPU_PVR_FETCH_GANG=y
CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF=y
CONFIG_GLMARK2_PVR_HWPERF_SCENE="none"
CONFIG_GLMARK2_HWPERF_SCENE="terrain"
CONFIG_GLMARK2_HWPERF_FRAMES=64
CONFIG_GLMARK2_ARGS="-b terrain:duration=150 -b terrain:duration=1"
```

```
board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0008,6108003f,00258320 back_after=242s unsupported=0
```

Console captured by board.sh from the leased console, redacted by `tools/cts/console-redact.py`; `cases.tsv` is read from it by `tools/cts/slices.py cases`.
