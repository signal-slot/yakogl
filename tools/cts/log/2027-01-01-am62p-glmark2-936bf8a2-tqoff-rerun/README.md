<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# 2027-01-01-am62p-glmark2-936bf8a2-tqoff-rerun

commit: 936bf8a2413d820511a077c28aedd1aa2aa87b85

Verdin AM62P, plan #278 item am62p-tq-default-board-2 (issue #1199). Arm off, run 2 of 2: the same commit with the transfer-queue mip chain switched off; run 1 is `2027-01-01-am62p-glmark2-936bf8a2-tqoff`, the same image.

A run of this image just before it is not recorded: the console bridge gave no bytes for the
first 37 s after the reboot, so its record lacks the boot and the first scene and board.sh
called it `not_armed`. Its image ran all 33 scenes (score 570, pass); this run replaces it.

Built from origin/main `936bf8a2` in a detached worktree, no source change, with
`rustc 1.101.0-nightly (5d8fec066 2026-10-16)`.

- resolved .config: `# CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP is not set`
- image sha256 `8993318328a0bd89a511246d50a6f6154d5fa072d2c6e25d4ec1c29c106a59be`

```
tools/cts/common-images.sh am62p tools/cts/common-tree.txt <img-dir> GM   # PVR_ARM_CONF=<conf with CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP=n>
BOARD_BOOT=uboot-mmc tools/board.sh am62p run <img-dir>/GM/zephyr/zephyr.bin <record dir> GM
```

Console captured by board.sh from the leased bridge, redacted by
`tools/cts/console-redact.py`; `cases.tsv` is read from it by `tools/cts/slices.py cases`.

```
board.sh am62p GM rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=record:GLMARK2 resets=0 record=594b1201,fc3f023a,6184003f,00258320 back_after=426s unsupported=0
```
