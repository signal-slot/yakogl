<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# 2027-01-01-am62p-glmark2-c279f711-both-fb

commit: c279f71121bbfbff281598927ec4b0538c88e5ca

Verdin AM62P, plan #278 item am62p-heavy-kick-board (issue #1199): CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE (reuse) and CONFIG_YAKOGL_DRV_GPU_PVR_TWIDDLED_MAPS (twiddled), each off and on, from one commit.

Arm BOTH, terrain alone with CONFIG_GLMARK2_FRAME_DUMP=y, to compare with `off-fb`. `verdict=failed` is not a fault of the GPU: the dump's console time is in the frame time (152 frames, 1054 ms on average), so the score rounds to 0 and the sample calls a score of 0 a failure. GPU recoveries 0, wait timeouts 0, scenes failed 0.

593 of 600 rows arrived good (tools/cts/glmark2-fb.py). Over the 555 rows good in both dumps the mean difference to `off-fb` is 4.8 levels a channel as they are and 3.8 with one picture shifted by one pixel; the terrain scrolls with the clock, and the two last frames are not at the same moment. By eye, side by side and enlarged: the same picture, the same blades of grass, no blocks, no wrong texels. The `glmark2-fb:` rows are left out of the console file here.

The slices of the session: `2027-01-01-am62p-glmark2-c279f711-` `off`, `off-rerun`, `reuse`, `twiddled`, `both` (33 scenes), `off-fb`, `both-fb` (terrain's last frame), `off-hwperf`, `reuse-hwperf`, `twiddled-hwperf`, `both-hwperf` (terrain alone), and `2027-01-01-am62p-gltest-c279f711-both`.

Built from origin/main `c279f711` in a detached worktree, no source change, with
`rustc 1.101.0-nightly (5d8fec066 2026-10-16)`; all images of the session come
from that one worktree, toolchain and `tools/board.sh`. Image sha256
`35f7724fb3b679a2f530f092c3b1350ade431e250f8d17a0ad5377550d76641c`.

```
PVR_ARM_CONF=<overlay> tools/cts/common-images.sh am62p tools/cts/common-tree.txt <img-dir> GM
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GM/zephyr/zephyr.bin records/am62p/glmark2-c279f711-both-fb GM
```

The overlay, each option checked in the image's resolved `.config`
(`CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP=y`, the default, in every arm):

```
CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE=y
CONFIG_YAKOGL_DRV_GPU_PVR_TWIDDLED_MAPS=y
CONFIG_GLMARK2_FRAME_DUMP=y
CONFIG_GLMARK2_ARGS="-b terrain"
```

```
  GLMARK2 (18) seq 1: score 0 status 2 (fail) scenes ran 1 failed 0 unsupported 0 size 800x600 on-screen; first failed: none; unsupported: none, none; GL errors raised 0, draws that sampled an incomplete texture 0
board.sh am62p GM rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0000,6204003f,00258320 back_after=263s unsupported=0
```

Console captured by board.sh from the leased bridge, redacted by
`tools/cts/console-redact.py`; `cases.tsv` is read from it by `tools/cts/slices.py cases`.
