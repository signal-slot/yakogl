<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# 2027-01-01-am62p-glmark2-68afa407-both-repeat

commit: 68afa407405f6fb0d2cf67db925f3088a9ea59bb

Verdin AM62P, plan #278 item am62p-reuse-gang-board (issue #1199): `CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE` (reuse) and `CONFIG_YAKOGL_DRV_GPU_PVR_FETCH_GANG` (gang), each off and on, from one commit.

Arm BOTH. `refract` at seven durations from 9.85 to 10.15 s, then `terrain` three times, to see how the probes move with the clock. GPU recoveries 0, wait timeouts 0.

| refract, duration (s) | OFF, centre | BOTH, centre |
|---|---|---|
| 9.85 | 2e40ad | 4248be |
| 9.90 | 4c2e48 | 4c2e48 |
| 9.95 | 543667 | 50355f |
| 10.00 | 52324c | 724788 |
| 10.05 | 6e54b2 | 6950aa |
| 10.10 | 683d81 | 683d81 |
| 10.15 | 775fb3 | 9d7cda |

The centre is another colour every 50 ms with the options off, and the same in both images where the last frame falls on the same moment; every other probe is black and the mean is within 1 level of the other image. Terrain, ms a frame: OFF 46.266, 45.431, 45.431; BOTH 38.213, 37.433, 37.496 (the 10 s average, the frames before the list included).

The session: `am62p-glmark2-68afa407-` `off`, `off-rerun`, `reuse`, `gang`, `both` (33 scenes), `off-repeat`, `both-repeat`, `off-fb`, `off-fb-rerun`, `both-fb`, `off-hwperf`, `both-hwperf`, `refract-hwperf`, and `am62p-gltest-68afa407-both`. Picture values were compared before any time was read as a result.

Built from origin/main `68afa407`, no source change, with `rustc 1.101.0-nightly (5d8fec066 2026-10-16)`. Image sha256 `acd00c477d1a6891c727f8c98102fe6e55a9cc81f3d22c4261776145e1255844`.

```
PVR_ARM_CONF=<overlay> tools/cts/common-images.sh am62p tools/cts/common-tree.txt <img-dir> GM
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GM/zephyr/zephyr.bin <record dir> GM
```

The overlay, each option checked in the image's resolved `.config`:

```
CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE=y
CONFIG_YAKOGL_DRV_GPU_PVR_FETCH_GANG=y
CONFIG_GLMARK2_ARGS="-b refract:duration=9.85 -b refract:duration=9.90 -b refract:duration=9.95 -b refract:duration=10.00 -b refract:duration=10.05 -b refract:duration=10.10 -b refract:duration=10.15 -b terrain -b terrain -b terrain"
```

```
board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0024,6128003f,00258320 back_after=209s unsupported=0
```

Console captured by board.sh from the leased console, redacted by `tools/cts/console-redact.py`; `cases.tsv` is read from it by `tools/cts/slices.py cases`.
