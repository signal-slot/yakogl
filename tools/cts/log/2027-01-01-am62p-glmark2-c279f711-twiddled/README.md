<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# 2027-01-01-am62p-glmark2-c279f711-twiddled

commit: c279f71121bbfbff281598927ec4b0538c88e5ca

Verdin AM62P, plan #278 item am62p-heavy-kick-board (issue #1199): CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE (reuse) and CONFIG_YAKOGL_DRV_GPU_PVR_TWIDDLED_MAPS (twiddled), each off and on, from one commit.

Arm TWIDDLED. No GPU recovery and no wait timeout. All 33 pictures (`glmark2-picture`: probes, mean, black) were compared with the OFF arm and agree within the spread of OFF runs.
Terrain 51.672 ms a frame on average, of which making the copies is 0.25 s once (`back textures` 1321 us a frame over 194 frames, 46 in OFF); without it 50.4 ms (OFF 51.2). Refract 28.030 ms: it has no copy.
The option applied: terrain `twid.copies 3 refused 0 binds 4069`. Three maps, not four: glmark2 draws the fourth 512x512 map (tSpecular) itself in its set-up, and `source_ok` leaves a texture that was rendered into alone (`target_kick`). `twid.dropped 3` and `twid.bytes 0` are the scene's teardown, which comes before the counters line; `binds` is 3 maps x 7 pieces a frame to the last frame.

The slices of the session: `2027-01-01-am62p-glmark2-c279f711-` `off`, `off-rerun`, `reuse`, `twiddled`, `both` (33 scenes), `off-fb`, `both-fb` (terrain's last frame), `off-hwperf`, `reuse-hwperf`, `twiddled-hwperf`, `both-hwperf` (terrain alone), and `2027-01-01-am62p-gltest-c279f711-both`.

Built from origin/main `c279f711` in a detached worktree, no source change, with
`rustc 1.101.0-nightly (5d8fec066 2026-10-16)`; all images of the session come
from that one worktree, toolchain and `tools/board.sh`. Image sha256
`25a70a0cae23d7db71a944e8b31ae3653c98ca4902f05e57a5899bdc9a22f234`.

```
PVR_ARM_CONF=<overlay> tools/cts/common-images.sh am62p tools/cts/common-tree.txt <img-dir> GM
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GM/zephyr/zephyr.bin records/am62p/glmark2-c279f711-twiddled GM
```

The overlay, each option checked in the image's resolved `.config`
(`CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP=y`, the default, in every arm):

```
CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE=n
CONFIG_YAKOGL_DRV_GPU_PVR_TWIDDLED_MAPS=y
```

```
  GLMARK2 (18) seq 1: score 593 status 1 (pass) scenes ran 33 failed 0 unsupported 0 size 800x600 on-screen; first failed: none; unsupported: none, none; GL errors raised 0, draws that sampled an incomplete texture 0
board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0251,6184003f,00258320 back_after=423s unsupported=0
```

Console captured by board.sh from the leased bridge, redacted by
`tools/cts/console-redact.py`; `cases.tsv` is read from it by `tools/cts/slices.py cases`.
