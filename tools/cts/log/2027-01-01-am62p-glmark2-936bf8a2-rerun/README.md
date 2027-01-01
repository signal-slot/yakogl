<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# 2027-01-01-am62p-glmark2-936bf8a2-rerun

commit: 936bf8a2413d820511a077c28aedd1aa2aa87b85

Verdin AM62P, plan #278 item am62p-tq-default-board-2 (issue #1199). Arm default, run 2 of 2: the image as the tree configures it; run 1 is `2027-01-01-am62p-glmark2-936bf8a2`, the same image.

Built from origin/main `936bf8a2` in a detached worktree, no source change, with
`rustc 1.101.0-nightly (5d8fec066 2026-10-16)`.

- resolved .config: `CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP=y`
- image sha256 `6fe8d3144c18ba2a00b5375103f18dbae128488629202100336ec71a229cc1a5`

```
tools/cts/common-images.sh am62p tools/cts/common-tree.txt <img-dir> GM
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GM/zephyr/zephyr.bin <record dir> GM
```

Console captured by board.sh from the leased bridge, redacted by
`tools/cts/console-redact.py`; `cases.tsv` is read from it by `tools/cts/slices.py cases`.

```
board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f0239,6184003f,00258320 back_after=423s unsupported=0
```
