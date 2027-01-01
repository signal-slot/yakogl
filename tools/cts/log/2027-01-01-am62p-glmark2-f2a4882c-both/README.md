<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# 2027-01-01-am62p-glmark2-f2a4882c-both

commit: f2a4882c056650800e032a14fe366185c22abf5f

Verdin AM62P, plan #278 item am62p-heavy-kick-board (issue #1199): CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE (reuse) and CONFIG_YAKOGL_DRV_GPU_PVR_TWIDDLED_MAPS (twiddled), each off and on, from one commit.

Arm BOTH. GPU recoveries 0, wait timeouts 0.

Terrain 63.847 ms a frame on average, with the list (3.58 s) and the copies (0.25 s) made once; without them 39.5 ms (OFF 49.0). Refract 29.770 ms, without the list (0.99 s) 26.8 ms (OFF 28.0).
The options applied: terrain `reuse.builds 1 reuse.rejected 0 reuse.pieces 1092 reuse.dropped 0 twid.copies 3 twid.refused 0 twid.binds 3292` (three copies, and dropped at the teardown: see the `twiddled` slice).

Pictures (`glmark2-picture`: five probes and the mean, tolerance 8 levels a channel, against both OFF runs, `off` / `off-rerun`). Not every scene agrees: beyond 8 levels are

| scene, probe | this arm | off / off-rerun | levels off |
|---|---|---|---|
| desktop shadow, tr | c0c0c0 | 838383 / c0c0c0 | 61 / 0 |
| ideas, all probes and the mean | c 2a223b | 2a223b / 5d4a82 | 1 / up to 199 |
| jellyfish, c | 3f2419 | 552b1a / 512a1a | 22 / 18 |
| terrain, c | 565b0f | b4bb2c / aeb729 | 96 / 92 |
| terrain, tr | 768d25 | 7f9727 / 7d9626 | 10 / 9 |
| terrain, br | 7e9926 | 65801c / 63801c | 25 / 27 |
| conditionals vertex-steps=5, tr | 000000 | fdfdfd / 000000 | 253 / 0 |

Every other scene and probe is within 8 levels of both OFF runs. These scenes are sampled at their last frame and move with the clock, so the probe depends on the moment:

- desktop shadow, ideas, conditionals: the two OFF runs, one image, differ from each other by as much, and this arm equals one of them within 1 level. (conditionals turns its grid by 36 degrees a second, so a corner probe is on or off the grid.)
- jellyfish: the option counters of the scene are 0, so neither option changed a draw in it. In the runs of all 33 scenes 3f2419 is 18 to 22 levels of red, at most 7 of green and 1 of blue from the OFF values. An earlier run of all 33 scenes, `2027-01-01-am62p-glmark2-936bf8a2-tqoff`, without either option (index reuse is there and off by default, twiddled maps are not in that commit yet; its transfer-queue mipmaps are off too), gives 3f2419, darker than OFF here; this arm is equal to it. `off-repeat` does not cover the value: its five centres (363552, 292b44, 3b2f42, 332e45, 757431) come from another scene list, and 3f2419 is below every one of them in green (by at least 7) and blue (by at least 24); the two OFF runs of all 33 scenes are also below every one of them in blue (by at least 23). Run for run on that list, `both-repeat` is within 7 levels of `off-repeat` at the centre, with the counters 0.
- terrain: both options can act here. `off-repeat` has the centre at 565b0f to 575c10, `tr` 758d24 to 768d25, `bl` 545f12 to 576214 and `br` 708b21 to 7d9927 with both options off; this arm is within 3 levels of those ranges. The whole last frames of OFF and BOTH are compared in `both-fb`.

Judged correct on that evidence. The panel was not looked at.

The slices of the session: `2027-01-01-am62p-glmark2-f2a4882c-` `off`, `off-rerun`, `reuse`, `twiddled`, `both` (33 scenes), `off-repeat`, `both-repeat` (jellyfish and terrain five times each), `off-fb`, `both-fb` (their last frames), `off-hwperf`, `reuse-hwperf`, `twiddled-hwperf`, `both-hwperf` (terrain alone), and `2027-01-01-am62p-gltest-f2a4882c-both`.

Built from origin/main `f2a4882c` in a detached worktree, no source change, with
`rustc 1.101.0-nightly (5d8fec066 2026-10-16)`; all images of the session come
from that one worktree, toolchain and `tools/board.sh`. Image sha256
`ce11ee8ac2705feec57a32b7b7789f4ff81d9739455da24237ac32cb1577f4fb`.

```
PVR_ARM_CONF=<overlay> tools/cts/common-images.sh am62p tools/cts/common-tree.txt <img-dir> GM
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GM/zephyr/zephyr.bin records/am62p/glmark2-f2a4882c-both GM
```

The overlay, each option checked in the image's resolved `.config`
(`CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP=y`, the default, in every arm):

```
CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE=y
CONFIG_YAKOGL_DRV_GPU_PVR_TWIDDLED_MAPS=y
```

```
  GLMARK2 (18) seq 1: score 632 status 1 (pass) scenes ran 33 failed 0 unsupported 0 size 800x600 on-screen; first failed: none; unsupported: none, none; GL errors raised 0, draws that sampled an incomplete texture 0
board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0278,6184003f,00258320 back_after=423s unsupported=0
```

Console captured by board.sh from the leased bridge, redacted by
`tools/cts/console-redact.py`; `cases.tsv` is read from it by `tools/cts/slices.py cases`.
