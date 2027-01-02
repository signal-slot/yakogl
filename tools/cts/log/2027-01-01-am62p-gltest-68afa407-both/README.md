<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# 2027-01-01-am62p-gltest-68afa407-both

commit: 68afa407405f6fb0d2cf67db925f3088a9ea59bb

Verdin AM62P, plan #278 item am62p-reuse-gang-board (issue #1199): `CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE` (reuse) and `CONFIG_YAKOGL_DRV_GPU_PVR_FETCH_GANG` (gang), each off and on, from one commit.

Arm BOTH, the default case list: 50 of 50 pass, GPU recoveries 0.

The session: `am62p-glmark2-68afa407-` `off`, `off-rerun`, `reuse`, `gang`, `both` (33 scenes), `off-repeat`, `both-repeat`, `off-fb`, `off-fb-rerun`, `both-fb`, `off-hwperf`, `both-hwperf`, `refract-hwperf`, and `am62p-gltest-68afa407-both`. Picture values were compared before any time was read as a result.

Built from origin/main `68afa407`, no source change, with `rustc 1.101.0-nightly (5d8fec066 2026-10-16)`. Image sha256 `01685177bf85a72eb33641fb0038f39a2bb50c3501a3bc7a79522ffcbd55cc05`.

```
PVR_ARM_CONF=<overlay> tools/cts/common-images.sh am62p tools/cts/common-tree.txt <img-dir> GT
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GT/zephyr/zephyr.bin <record dir> GT
```

The overlay, each option checked in the image's resolved `.config`:

```
CONFIG_YAKOGL_DRV_GPU_PVR_VERTEX_REUSE=y
CONFIG_YAKOGL_DRV_GPU_PVR_FETCH_GANG=y
```

```
gl_test: all: 0 of 50 cases failed (50 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 0 skipped, first skip case -1); precompiled hits 0, compiler runs 396
board.sh am62p GT rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=95s
```

Console captured by board.sh from the leased console, redacted by `tools/cts/console-redact.py`; `cases.tsv` is read from it by `tools/cts/slices.py cases`.
