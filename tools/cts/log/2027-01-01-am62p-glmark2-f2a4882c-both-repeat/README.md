<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# 2027-01-01-am62p-glmark2-f2a4882c-both-repeat

commit: f2a4882c056650800e032a14fe366185c22abf5f

Verdin AM62P, plan #278 item am62p-heavy-kick-board (issue #1199): CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE (reuse) and CONFIG_YAKOGL_DRV_GPU_PVR_TWIDDLED_MAPS (twiddled), each off and on, from one commit.

Arm BOTH, jellyfish and terrain five times in turn in one boot, to compare with `off-repeat`. GPU recoveries 0, wait timeouts 0. `glmark2-picture` in the order of the runs:

| run | jellyfish c | jellyfish tr | terrain c | terrain tr | terrain bl | terrain br |
|---|---|---|---|---|---|---|
| 1 | 363652 | 578ef9 | 575d11 | 778e25 | 556115 | 728d23 |
| 2 | 2b2c44 | 2a2e31 | 565c0f | 768e24 | 4f5a12 | 7a9525 |
| 3 | 382f43 | 130b00 | 585c10 | 778e24 | 525d12 | 728c22 |
| 4 | 3a3146 | 313339 | 585e11 | 7a9225 | 5c6918 | 728f22 |
| 5 | 716f2e | 578ef9 | 595e11 | 7a9225 | 5d6a18 | 749123 |

Against the same run of `off-repeat` the jellyfish probes are within 11 levels (`tr` of run 4; the centre within 7), while they move by more than 70 from run to run in either arm. Terrain's are within 13 (`br` of run 3).
In every jellyfish run all `reuse.` and `twid.` counters are 0; in every terrain run `reuse.builds 1`, `twid.copies 3`. Terrain 60.7 to 63.0 ms a frame, the list and the copies made anew in each run.

The slices of the session: `2027-01-01-am62p-glmark2-f2a4882c-` `off`, `off-rerun`, `reuse`, `twiddled`, `both` (33 scenes), `off-repeat`, `both-repeat` (jellyfish and terrain five times each), `off-fb`, `both-fb` (their last frames), `off-hwperf`, `reuse-hwperf`, `twiddled-hwperf`, `both-hwperf` (terrain alone), and `2027-01-01-am62p-gltest-f2a4882c-both`.

Built from origin/main `f2a4882c` in a detached worktree, no source change, with
`rustc 1.101.0-nightly (5d8fec066 2026-10-16)`; all images of the session come
from that one worktree, toolchain and `tools/board.sh`. Image sha256
`1fac26f483b62c54ec4db42fa35c23f6fea5532a19f0f75417a0169c65c16286`.

```
PVR_ARM_CONF=<overlay> tools/cts/common-images.sh am62p tools/cts/common-tree.txt <img-dir> GM
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GM/zephyr/zephyr.bin records/am62p/glmark2-f2a4882c-both-repeat GM
```

The overlay, each option checked in the image's resolved `.config`
(`CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP=y`, the default, in every arm):

```
CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE=y
CONFIG_YAKOGL_DRV_GPU_PVR_TWIDDLED_MAPS=y
CONFIG_GLMARK2_ARGS="-b jellyfish -b terrain -b jellyfish -b terrain -b jellyfish -b terrain -b jellyfish -b terrain -b jellyfish -b terrain"
```

```
  GLMARK2 (18) seq 1: score 113 status 1 (pass) scenes ran 10 failed 0 unsupported 0 size 800x600 on-screen; first failed: none; unsupported: none, none; GL errors raised 0, draws that sampled an incomplete texture 0
board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0071,6128003f,00258320 back_after=193s unsupported=0
```

Console captured by board.sh from the leased bridge, redacted by
`tools/cts/console-redact.py`; no `cases.tsv`, since each scene ran five times.
