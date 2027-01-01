<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# 2027-01-01-am62p-glmark2-f2a4882c-off-repeat

commit: f2a4882c056650800e032a14fe366185c22abf5f

Verdin AM62P, plan #278 item am62p-heavy-kick-board (issue #1199): CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE (reuse) and CONFIG_YAKOGL_DRV_GPU_PVR_TWIDDLED_MAPS (twiddled), each off and on, from one commit.

Arm OFF, jellyfish and terrain five times in turn in one boot: how far the picture of these two scenes moves with both options off. GPU recoveries 0, wait timeouts 0. `glmark2-picture` in the order of the runs:

| run | jellyfish c | jellyfish tr | terrain c | terrain tr | terrain bl | terrain br |
|---|---|---|---|---|---|---|
| 1 | 363552 | 578ef9 | 575c10 | 758d24 | 546014 | 708b21 |
| 2 | 292b44 | 2a2d32 | 565c0f | 758d24 | 556013 | 7d9927 |
| 3 | 3b2f42 | 110a00 | 575c0f | 768d25 | 545f12 | 7d9927 |
| 4 | 332e45 | 2a322e | 565b0f | 758d24 | 576214 | 7d9927 |
| 5 | 757431 | 578ef9 | 565c0f | 758d24 | 556013 | 7d9927 |

Terrain 48.681 ms a frame in run 1, 47.77 ms in runs 2 to 5. `both-repeat` is the same list with both options on.

The slices of the session: `2027-01-01-am62p-glmark2-f2a4882c-` `off`, `off-rerun`, `reuse`, `twiddled`, `both` (33 scenes), `off-repeat`, `both-repeat` (jellyfish and terrain five times each), `off-fb`, `both-fb` (their last frames), `off-hwperf`, `reuse-hwperf`, `twiddled-hwperf`, `both-hwperf` (terrain alone), and `2027-01-01-am62p-gltest-f2a4882c-both`.

Built from origin/main `f2a4882c` in a detached worktree, no source change, with
`rustc 1.101.0-nightly (5d8fec066 2026-10-16)`; all images of the session come
from that one worktree, toolchain and `tools/board.sh`. Image sha256
`c5ad5bf7b9a9eeae8756c0485f33d0087ce8c135a3c313afa054c23ebec439a6`.

```
PVR_ARM_CONF=<overlay> tools/cts/common-images.sh am62p tools/cts/common-tree.txt <img-dir> GM
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GM/zephyr/zephyr.bin records/am62p/glmark2-f2a4882c-off-repeat GM
```

The overlay, each option checked in the image's resolved `.config`
(`CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP=y`, the default, in every arm):

```
CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE=n
CONFIG_YAKOGL_DRV_GPU_PVR_TWIDDLED_MAPS=n
CONFIG_GLMARK2_ARGS="-b jellyfish -b terrain -b jellyfish -b terrain -b jellyfish -b terrain -b jellyfish -b terrain -b jellyfish -b terrain"
```

```
  GLMARK2 (18) seq 1: score 115 status 1 (pass) scenes ran 10 failed 0 unsupported 0 size 800x600 on-screen; first failed: none; unsupported: none, none; GL errors raised 0, draws that sampled an incomplete texture 0
board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0073,6128003f,00258320 back_after=185s unsupported=0
```

Console captured by board.sh from the leased bridge, redacted by
`tools/cts/console-redact.py`; no `cases.tsv`, since each scene ran five times.
