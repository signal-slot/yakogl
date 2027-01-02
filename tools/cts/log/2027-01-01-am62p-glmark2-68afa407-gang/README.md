<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# 2027-01-01-am62p-glmark2-68afa407-gang

commit: 68afa407405f6fb0d2cf67db925f3088a9ea59bb

Verdin AM62P, plan #278 item am62p-reuse-gang-board (issue #1199): `CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE` (reuse) and `CONFIG_YAKOGL_DRV_GPU_PVR_FETCH_GANG` (gang), each off and on, from one commit.

Arm GANG, all 33 scenes. GPU recoveries 0, wait timeouts 0.

Pictures against both OFF runs, tolerance 8 levels a channel: 31 scenes within it at every probe and the mean. The others: `refract` `c` 724888 (OFF 523249, 513149), `conditionals vertex-steps=5` `tr` fdfdfd (OFF 000000, fdfdfd).
Why a probe can differ: these scenes are sampled at their last frame and move with the clock. `conditionals vertex-steps=5` differs between the two OFF runs themselves. The centre of `refract` lies on an edge of the turning model: in `off-repeat` and `both-repeat` (seven durations from 9.85 to 10.15 s) the OFF image itself goes from 2e40ad to 775fb3, both images give the same value at 9.90 s (4c2e48) and at 10.10 s (683d81), and option-free runs of earlier commits have both values at 10 s (523249-like in most, 724686 in `2026-12-30-am62p-glmark2-1e67474f-terrain-p1`); GANG changes no program of refract. `terrain` moves too: `off-repeat` has `br` from 718a1f to 758d21, and whole frames are compared in the `-fb` slices. Judged correct on that evidence. The panel was not looked at.

Terrain 45.313 ms a frame (OFF 46.602 and 46.594), 2.8 % less. It is the only scene that gets faster by 1 % or more, as the host test says (only terrain's program changes). None is slower by 2 % or more: the largest, `build use-vbo=false`, is 1.343 against 1.324 and 1.320 ms, and `ideas` 4.588 against 4.543 and 4.525. Refract 24.211, score 602, as OFF.

The session: `am62p-glmark2-68afa407-` `off`, `off-rerun`, `reuse`, `gang`, `both` (33 scenes), `off-repeat`, `both-repeat`, `off-fb`, `off-fb-rerun`, `both-fb`, `off-hwperf`, `both-hwperf`, `refract-hwperf`, and `am62p-gltest-68afa407-both`. Picture values were compared before any time was read as a result.

Built from origin/main `68afa407`, no source change, with `rustc 1.101.0-nightly (5d8fec066 2026-10-16)`. Image sha256 `1613be97e11f6c885ac6571b062f91cf4d999bbcd0e82e5e6e7b470a2021c3bf`.

```
PVR_ARM_CONF=<overlay> tools/cts/common-images.sh am62p tools/cts/common-tree.txt <img-dir> GM
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GM/zephyr/zephyr.bin <record dir> GM
```

The overlay, each option checked in the image's resolved `.config`:

```
CONFIG_YAKOGL_DRV_GPU_PVR_FETCH_GANG=y
```

```
board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f025a,6184003f,00258320 back_after=414s unsupported=0
```

Console captured by board.sh from the leased console, redacted by `tools/cts/console-redact.py`; `cases.tsv` is read from it by `tools/cts/slices.py cases`.
