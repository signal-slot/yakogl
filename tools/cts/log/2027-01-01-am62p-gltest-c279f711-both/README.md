<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# 2027-01-01-am62p-gltest-c279f711-both

commit: c279f71121bbfbff281598927ec4b0538c88e5ca

Verdin AM62P, plan #278 item am62p-heavy-kick-board (issue #1199): CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE (reuse) and CONFIG_YAKOGL_DRV_GPU_PVR_TWIDDLED_MAPS (twiddled), each off and on, from one commit.

Arm BOTH, the default case list: 50 of 50 pass, GPU recoveries 0.

The slices of the session: `2027-01-01-am62p-glmark2-c279f711-` `off`, `off-rerun`, `reuse`, `twiddled`, `both` (33 scenes), `off-fb`, `both-fb` (terrain's last frame), `off-hwperf`, `reuse-hwperf`, `twiddled-hwperf`, `both-hwperf` (terrain alone), and `2027-01-01-am62p-gltest-c279f711-both`.

Built from origin/main `c279f711` in a detached worktree, no source change, with
`rustc 1.101.0-nightly (5d8fec066 2026-10-16)`; all images of the session come
from that one worktree, toolchain and `tools/board.sh`. Image sha256
`77a018b374f194dd414383f9b01b16ea831ce3a97d6562cc8ce1ce54cd084041`.

```
PVR_ARM_CONF=<overlay> tools/cts/common-images.sh am62p tools/cts/common-tree.txt <img-dir> GT
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GT/zephyr/zephyr.bin records/am62p/gltest-c279f711-both GT
```

The overlay, each option checked in the image's resolved `.config`
(`CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP=y`, the default, in every arm):

```
CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE=y
CONFIG_YAKOGL_DRV_GPU_PVR_TWIDDLED_MAPS=y
```

```
  gl_test: all: 0 of 50 cases failed (50 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 0 skipped, first skip case -1); precompiled hits 0, compiler runs 392
board.sh am62p GT rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=110s
```

Console captured by board.sh from the leased bridge, redacted by
`tools/cts/console-redact.py`; `cases.tsv` is read from it by `tools/cts/slices.py cases`.
