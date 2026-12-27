<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin AM62P dEQP-GLES2 texture.mipmap.2d.generate, TQ mip-chain arm (knob on), at ec2da300

commit: ec2da30055e37e33b87508d61843209cb696b537

Plan #518, item `board-tq-mipmap-confirm-4` (issue #1199). The TQ mip-chain arm (knob on);
its pair is `2026-12-27-am62p-gles2-ec2da300-tqmip-a`,
the same commit and the same case filter. Measured on the Verdin AM62P.

## What ran

One dEQP-GLES2 image, built from origin/main `ec2da300` with no change by
`tools/cts/am62p-deqp-images.sh` (stage 1 from `tools/cts/deps-env.sh --build DEQP_WORK --board am62p`),
filter file of one line `dEQP-GLES2.functional.texture.mipmap.2d.generate.*`:

```
EXTRA_CONF_FILE=<conf with CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP=y> tools/cts/am62p-deqp-images.sh <filters.txt> <out-dir> ec2da300
```

- Kconfig: `CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP=y` (resolved .config). The script has no switch for this knob, so the one Kconfig line reached west through Zephyr's `EXTRA_CONF_FILE` environment variable (`zephyr_get` merges it); the image links the three `pvr_tq_mip` symbols (nm).
- image sha256 `faa724dfbed740524692d71d0638b22a51b2e505e77dd3ffa36a9adae505409d`, build stamp `YAKOGL_SAMPLE_TABLE=6c5b8a70 YAKOGL_SAMPLE_TREE=ec2da3005`, Zephyr `af17c0c8aa2a`.

Run by `tools/board.sh am62p tree <filters.txt> <record dir>` with
`BOARD_BOOT=uboot-mmc`, `TREE_IMAGE_DIR`, `TREE_TAG=ec2da300`,
`RUN_BOUND=600`, `RETURN_BOUND=240` and the console bridge of the farm's
console lease (no console file).

`img01.console.txt` is the run's `console.txt`, redacted by
`tools/cts/console-redact.py`; `cases.tsv` is read from it by
`tools/cts/slices.py cases`.

## board.sh verdict line

```
board.sh am62p img1-ec2da300 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=75s
```

Resets: 0 GPU recoveries (board.sh's `resets=0`).
