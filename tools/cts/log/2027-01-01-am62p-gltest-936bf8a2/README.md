<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# 2027-01-01-am62p-gltest-936bf8a2

commit: 936bf8a2413d820511a077c28aedd1aa2aa87b85

Verdin AM62P, plan #278 item am62p-tq-default-board-2 (issue #1199). Arm default: the image as the tree configures it, the transfer-queue mip chain on.

Built from origin/main `936bf8a2` in a detached worktree, no source change, with
`rustc 1.101.0-nightly (5d8fec066 2026-10-16)`.

- resolved .config: `CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP=y`
- image sha256 `48180b54924d50a87f2b272de82701b52eeb012ea8ede9ad977e938fd4fa6469`

```
tools/cts/common-images.sh am62p tools/cts/common-tree.txt <img-dir> GT
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GT/zephyr/zephyr.bin <record dir> GT
```

Console captured by board.sh from the leased bridge, redacted by
`tools/cts/console-redact.py`; `cases.tsv` is read from it by `tools/cts/slices.py cases`.

```
board.sh am62p GT rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=98s
```
