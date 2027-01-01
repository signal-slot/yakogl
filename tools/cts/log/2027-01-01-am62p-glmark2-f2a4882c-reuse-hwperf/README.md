<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# 2027-01-01-am62p-glmark2-f2a4882c-reuse-hwperf

commit: f2a4882c056650800e032a14fe366185c22abf5f

Verdin AM62P, plan #278 item am62p-heavy-kick-board (issue #1199): CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE (reuse) and CONFIG_YAKOGL_DRV_GPU_PVR_TWIDDLED_MAPS (twiddled), each off and on, from one commit.

Arm REUSE, terrain alone, the HWPerf drain of its first 8 frames. The frame time is not a score: the drains print between frames. `verdict=failed` is the score, which rounds to 0 because the list's frame and the drains leave too few frames in 10 s; scenes failed 0. GPU recoveries 0, wait timeouts 0.

Mean of frames 4 to 7, ms of GPU time (`hwperf-decode.txt`; the terrain draw is the kick with the longest `ta`, the noise pass is two kicks before it):

| terrain draw ta | terrain draw 3d | noise ta | noise 3d | all lanes busy |
|---|---|---|---|---|
| 5.359 | 10.005 | 0.061 | 6.757 | 36.720 |

Every drain: `fw_drops=0 dropped=0 unmatched=0 open=0 overflow=0 err=None`. The chain's transfer-queue blits count as tasks. The list is there from frame 1 on: frame 0 still draws without it (`ta` 12.5 ms).

The slices of the session: `2027-01-01-am62p-glmark2-f2a4882c-` `off`, `off-rerun`, `reuse`, `twiddled`, `both` (33 scenes), `off-repeat`, `both-repeat` (jellyfish and terrain five times each), `off-fb`, `both-fb` (their last frames), `off-hwperf`, `reuse-hwperf`, `twiddled-hwperf`, `both-hwperf` (terrain alone), and `2027-01-01-am62p-gltest-f2a4882c-both`.

Built from origin/main `f2a4882c` in a detached worktree, no source change, with
`rustc 1.101.0-nightly (5d8fec066 2026-10-16)`; all images of the session come
from that one worktree, toolchain and `tools/board.sh`. Image sha256
`5e7afaf4779c2f45e3971346623bc3b01b4c1adfcc8ce87b37f72dd660c1fe94`.

```
PVR_ARM_CONF=<overlay> tools/cts/common-images.sh am62p tools/cts/common-tree.txt <img-dir> GM
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GM/zephyr/zephyr.bin records/am62p/glmark2-f2a4882c-reuse-hwperf GM
```

The overlay, each option checked in the image's resolved `.config`
(`CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP=y`, the default, in every arm):

```
CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE=y
CONFIG_YAKOGL_DRV_GPU_PVR_TWIDDLED_MAPS=n
CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF=y
CONFIG_GLMARK2_ARGS="-b terrain"
```

```
  GLMARK2 (18) seq 1: score 0 status 2 (fail) scenes ran 1 failed 0 unsupported 0 size 800x600 on-screen; first failed: none; unsupported: none, none; GL errors raised 0, draws that sampled an incomplete texture 0
board.sh am62p GM rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0000,6204003f,00258320 back_after=113s unsupported=0
```

Console captured by board.sh from the leased bridge, redacted by
`tools/cts/console-redact.py`; `cases.tsv` is read from it by `tools/cts/slices.py cases`.
