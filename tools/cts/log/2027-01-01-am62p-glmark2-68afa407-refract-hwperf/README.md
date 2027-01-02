<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# 2027-01-01-am62p-glmark2-68afa407-refract-hwperf

commit: 68afa407405f6fb0d2cf67db925f3088a9ea59bb

Verdin AM62P, plan #278 item am62p-reuse-gang-board (issue #1199): `CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE` (reuse) and `CONFIG_YAKOGL_DRV_GPU_PVR_FETCH_GANG` (gang), each off and on, from one commit.

Both options off, refract alone, HWPerf drains of its first 8 frames with `CONFIG_GLMARK2_PVR_ONE_KICK_IN_FLIGHT=y`: each swap waits for its own frame, so the main pass's `3d` task completes inside its frame's drain (`open=0 unmatched=0` in every frame; in `2027-01-01-am62p-glmark2-46cebc48-hwperf-refract` it never did). Not a score. GPU recoveries 0, wait timeouts 0.

GPU time, ms:

| frame | depth pass ta | depth pass 3d | chain (10 blits) | main pass ta | **main pass 3d** |
|---|---|---|---|---|---|
| 0 | 13.22 | 7.09 | 3.88 | 3.08 | 6.97 |
| 1 | 13.76 | 7.62 | 3.87 | 3.08 | 5.87 |
| 2 | 13.22 | 7.66 | 3.92 | 3.03 | 5.59 |
| 3 | 12.50 | 7.65 | 3.97 | 2.97 | 5.35 |
| 4 | 11.94 | 7.54 | 3.94 | 2.92 | 5.12 |
| 5 | 11.37 | 7.54 | 3.92 | 2.91 | 4.98 |
| 6 | 10.73 | 7.41 | 3.95 | 2.91 | 4.98 |
| 7 | 9.40 | 7.30 | 3.94 | 2.93 | 4.90 |

The main pass's fragment time is 5.26 ms, the mean of frames 1 to 7, falling from 5.87 to 4.90 as the model turns. Every kick starts on an idle GPU here, so this is its cost alone, not beside the next frame's depth pass.

The session: `am62p-glmark2-68afa407-` `off`, `off-rerun`, `reuse`, `gang`, `both` (33 scenes), `off-repeat`, `both-repeat`, `off-fb`, `off-fb-rerun`, `both-fb`, `off-hwperf`, `both-hwperf`, `refract-hwperf`, and `am62p-gltest-68afa407-both`. Picture values were compared before any time was read as a result.

Built from origin/main `68afa407`, no source change, with `rustc 1.101.0-nightly (5d8fec066 2026-10-16)`. Image sha256 `3f81c1f5a154e3561eff8c4ccd515a903c4e3b023ebf62c27f839c56925764ca`.

```
PVR_ARM_CONF=<overlay> tools/cts/common-images.sh am62p tools/cts/common-tree.txt <img-dir> GM
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GM/zephyr/zephyr.bin <record dir> GM
```

The overlay, each option checked in the image's resolved `.config`:

```
CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF=y
CONFIG_GLMARK2_PVR_HWPERF_SCENE="refract"
CONFIG_GLMARK2_PVR_ONE_KICK_IN_FLIGHT=y
CONFIG_GLMARK2_ARGS="-b refract"
```

```
board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0019,6104003f,00258320 back_after=88s unsupported=0
```

Console captured by board.sh from the leased console, redacted by `tools/cts/console-redact.py`; `cases.tsv` is read from it by `tools/cts/slices.py cases`.
