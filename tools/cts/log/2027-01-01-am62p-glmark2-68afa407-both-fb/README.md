<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# 2027-01-01-am62p-glmark2-68afa407-both-fb

commit: 68afa407405f6fb0d2cf67db925f3088a9ea59bb

Verdin AM62P, plan #278 item am62p-reuse-gang-board (issue #1199): `CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE` (reuse) and `CONFIG_YAKOGL_DRV_GPU_PVR_FETCH_GANG` (gang), each off and on, from one commit.

Arm BOTH, terrain with CONFIG_GLMARK2_FRAME_DUMP=y: its whole last frame. 599 of 600 rows arrived good (tools/cts/glmark2-fb.py); the `glmark2-fb:` rows are left out of the console file here. Not a score. GPU recoveries 0, wait timeouts 0.

Per channel value, over the rows good in both dumps:

| compared | rows good in both | mean difference | channel values beyond 8 levels | largest | 8x8 block means: median, 99 %, largest |
|---|---|---|---|---|---|
| `off-fb` with `off-fb-rerun` (one image, twice) | 467 | 12.04 | 41.19 % | 170 | 3.92, 26.16, 44.38 |
| `off-fb` with `both-fb` | 538 | 7.81 | 27.96 % | 162 | 2.05, 13.39, 23.83 |
| `off-fb-rerun` with `both-fb` | 515 | 10.03 | 34.97 % | 174 | 2.70, 17.70, 32.61 |

The last frames are not at the same moment and the grass is one texel fine, so two runs of the OFF image differ from each other by more than BOTH differs from either. `off-fb` and `both-fb` were also looked at by eye as PNGs: the same hills and grass, no blocks, no missing triangles, no wrong texture. Not shown by the dumps: the lost rows, and the arms REUSE and GANG alone.

The session: `am62p-glmark2-68afa407-` `off`, `off-rerun`, `reuse`, `gang`, `both` (33 scenes), `off-repeat`, `both-repeat`, `off-fb`, `off-fb-rerun`, `both-fb`, `off-hwperf`, `both-hwperf`, `refract-hwperf`, and `am62p-gltest-68afa407-both`. Picture values were compared before any time was read as a result.

Built from origin/main `68afa407`, no source change, with `rustc 1.101.0-nightly (5d8fec066 2026-10-16)`. Image sha256 `3a293acf191113f7e5498fbdb8449caed4b0e02bb5843ffa44876dada62fc0ad`.

```
PVR_ARM_CONF=<overlay> tools/cts/common-images.sh am62p tools/cts/common-tree.txt <img-dir> GM
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GM/zephyr/zephyr.bin <record dir> GM
```

The overlay, each option checked in the image's resolved `.config`:

```
CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE=y
CONFIG_YAKOGL_DRV_GPU_PVR_FETCH_GANG=y
CONFIG_GLMARK2_FRAME_DUMP=y
CONFIG_GLMARK2_ARGS="-b terrain"
```

```
board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0001,6104003f,00258320 back_after=245s unsupported=0
```

Console captured by board.sh from the leased console, redacted by `tools/cts/console-redact.py`; `cases.tsv` is read from it by `tools/cts/slices.py cases`.
