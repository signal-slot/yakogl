<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# 2027-01-01-am62p-gles2-936bf8a2-tqoff

commit: 936bf8a2413d820511a077c28aedd1aa2aa87b85

Verdin AM62P, plan #278 item am62p-tq-default-board-2 (issue #1199). Arm off: the same commit with the transfer-queue mip chain switched off; the other arm is `2027-01-01-am62p-gles2-936bf8a2`. The case list is the one of `2026-12-27-am62p-gles2-ec2da300-tqmip-a` and `-tq`.

Built from origin/main `936bf8a2` in a detached worktree, no source change, with
`rustc 1.101.0-nightly (5d8fec066 2026-10-16)`.

- resolved .config: `# CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP is not set`
- image sha256 `6b4135c48f5fdc9f814afc6e9c1dd016bc28c486a44b911440b060fcc4d8f977`

```
# <filters.txt>: one line, dEQP-GLES2.functional.texture.mipmap.2d.generate.*
# DEQP_WORK: tools/cts/cts-build-zephyr.sh over VK-GL-CTS 93bca01
EXTRA_CONF_FILE=<conf with CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP=n> tools/cts/am62p-deqp-images.sh <filters.txt> <img-dir> 936bf8a2
BOARD_BOOT=uboot-mmc RUN_BOUND=600 RETURN_BOUND=240 TREE_IMAGE_DIR=<img-dir> TREE_TAG=936bf8a2 \
  tools/board.sh am62p tree <filters.txt> <record dir>
```

Console captured by board.sh from the leased bridge, redacted by
`tools/cts/console-redact.py`; `cases.tsv` is read from it by `tools/cts/slices.py cases`.

```
board.sh am62p img1-936bf8a2 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=88s
```
