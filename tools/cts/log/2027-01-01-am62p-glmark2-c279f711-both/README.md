<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# 2027-01-01-am62p-glmark2-c279f711-both

commit: c279f71121bbfbff281598927ec4b0538c88e5ca

Verdin AM62P, plan #278 item am62p-heavy-kick-board (issue #1199): CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE (reuse) and CONFIG_YAKOGL_DRV_GPU_PVR_TWIDDLED_MAPS (twiddled), each off and on, from one commit.

Arm BOTH. No GPU recovery and no wait timeout. All 33 pictures (`glmark2-picture`: probes, mean, black) were compared with the OFF arm and agree within the spread of OFF runs.
Terrain's corner probe tl is 3 levels from this session's two OFF runs of 33 scenes and equal to the one of `off-fb`; the whole frames are compared in `both-fb`.
Terrain 66.453 ms a frame on average, with the list (3.58 s) and the copies (0.25 s) made once; without them 41.1 ms (OFF 51.2). Refract 29.766 ms, without the list (0.99 s) 26.8 ms.
The options applied: terrain `reuse.builds 1 rejected 0 pieces 1050 dropped 0 twid.copies 3 refused 0 binds 3166` (three copies, and dropped at the teardown: see the `twiddled` slice).

The slices of the session: `2027-01-01-am62p-glmark2-c279f711-` `off`, `off-rerun`, `reuse`, `twiddled`, `both` (33 scenes), `off-fb`, `both-fb` (terrain's last frame), `off-hwperf`, `reuse-hwperf`, `twiddled-hwperf`, `both-hwperf` (terrain alone), and `2027-01-01-am62p-gltest-c279f711-both`.

Built from origin/main `c279f711` in a detached worktree, no source change, with
`rustc 1.101.0-nightly (5d8fec066 2026-10-16)`; all images of the session come
from that one worktree, toolchain and `tools/board.sh`. Image sha256
`3337b82588de7052403de8e8c85b7ec95c38029f362433580d7b13aba104c38e`.

```
PVR_ARM_CONF=<overlay> tools/cts/common-images.sh am62p tools/cts/common-tree.txt <img-dir> GM
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GM/zephyr/zephyr.bin records/am62p/glmark2-c279f711-both GM
```

The overlay, each option checked in the image's resolved `.config`
(`CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP=y`, the default, in every arm):

```
CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE=y
CONFIG_YAKOGL_DRV_GPU_PVR_TWIDDLED_MAPS=y
```

```
  GLMARK2 (18) seq 1: score 632 status 1 (pass) scenes ran 33 failed 0 unsupported 0 size 800x600 on-screen; first failed: none; unsupported: none, none; GL errors raised 0, draws that sampled an incomplete texture 0
board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0278,6184003f,00258320 back_after=439s unsupported=0
```

Console captured by board.sh from the leased bridge, redacted by
`tools/cts/console-redact.py`; `cases.tsv` is read from it by `tools/cts/slices.py cases`.
