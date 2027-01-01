<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# 2027-01-01-am62p-glmark2-f2a4882c-both-fb

commit: f2a4882c056650800e032a14fe366185c22abf5f

Verdin AM62P, plan #278 item am62p-heavy-kick-board (issue #1199): CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE (reuse) and CONFIG_YAKOGL_DRV_GPU_PVR_TWIDDLED_MAPS (twiddled), each off and on, from one commit.

Arm BOTH, jellyfish and terrain with CONFIG_GLMARK2_FRAME_DUMP=y, to compare with `off-fb`. 555 of 600 jellyfish rows and 584 of 600 terrain rows arrived good (tools/cts/glmark2-fb.py); the `glmark2-fb:` rows are left out of the console file here. GPU recoveries 0, wait timeouts 0.

Over the rows good in both dumps, per channel value:

| scene | rows compared | mean difference | beyond 8 levels | largest |
|---|---|---|---|---|
| jellyfish | 555 | 0.05 levels | 0.03 % | 252 (an edge) |
| terrain | 557 | 1.72 levels | 3.15 % | 97 |

The two frames are not at exactly the same moment. The PNGs of both dumps were looked at by eye, side by side: the same jellyfish and the same hills and grass, no blocks, no missing triangles, no wrong texels. What the dumps do not show: the lost rows, and the arms REUSE and TWIDDLED alone.

The slices of the session: `2027-01-01-am62p-glmark2-f2a4882c-` `off`, `off-rerun`, `reuse`, `twiddled`, `both` (33 scenes), `off-repeat`, `both-repeat` (jellyfish and terrain five times each), `off-fb`, `both-fb` (their last frames), `off-hwperf`, `reuse-hwperf`, `twiddled-hwperf`, `both-hwperf` (terrain alone), and `2027-01-01-am62p-gltest-f2a4882c-both`.

Built from origin/main `f2a4882c` in a detached worktree, no source change, with
`rustc 1.101.0-nightly (5d8fec066 2026-10-16)`; all images of the session come
from that one worktree, toolchain and `tools/board.sh`. Image sha256
`e886dcb0d9aece7da484d09eb855581b60e4b3c92d92fcb5d2f3af38c3308872`.

```
PVR_ARM_CONF=<overlay> tools/cts/common-images.sh am62p tools/cts/common-tree.txt <img-dir> GM
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GM/zephyr/zephyr.bin records/am62p/glmark2-f2a4882c-both-fb GM
```

The overlay, each option checked in the image's resolved `.config`
(`CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP=y`, the default, in every arm):

```
CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE=y
CONFIG_YAKOGL_DRV_GPU_PVR_TWIDDLED_MAPS=y
CONFIG_GLMARK2_FRAME_DUMP=y
CONFIG_GLMARK2_ARGS="-b jellyfish -b terrain"
```

```
  GLMARK2 (18) seq 1: score 21 status 1 (pass) scenes ran 2 failed 0 unsupported 0 size 800x600 on-screen; first failed: none; unsupported: none, none; GL errors raised 0, draws that sampled an incomplete texture 0
board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0015,6108003f,00258320 back_after=294s unsupported=0
```

Console captured by board.sh from the leased bridge, redacted by
`tools/cts/console-redact.py`; `cases.tsv` is read from it by `tools/cts/slices.py cases`.
