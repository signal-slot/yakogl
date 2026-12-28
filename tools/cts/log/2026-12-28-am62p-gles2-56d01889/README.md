<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Verdin AM62P dEQP-GLES2 whole tree (17 images) at 56d01889

commit: 56d018892057df024ee8409ccbb66fcc3804571c

Post-promote stage `deqp-tree-am62p` (`tools/cts/board-stage.sh am62p deqp`).
Measured on the Verdin AM62P (PowerVR BXS-4-64).

## What ran

The 17 images of `tools/cts/am62p-full-tree.txt`, built from origin/main
`56d01889` with no change by `tools/cts/am62p-deqp-images.sh` (stage 1
`DEQP_WORK` from `tools/cts/deps-env.sh --build --board am62p DEQP_WORK`) and
run one after the other by `tools/board.sh am62p run` with `BOARD_BOOT=uboot-mmc`
(the board-stage.sh default), the console bridge of the farm's console lease.
Build stamp `YAKOGL_SAMPLE_TABLE=6c5b8a70 YAKOGL_SAMPLE_TREE=56d018892`,
Zephyr `af17c0c8aa2a`.

The stage was run in three attempts. Images 1-10 ran in the first, which the
host's background time limit killed during image 11; its one-shot image was
left armed on the board, the next attempt refused (`rc=3 verdict=refused`) and
`tools/board.sh am62p disarm` cleared it. The third attempt ran images 1-17
again from the start; this slice holds that attempt's records
(`board-stage.sh: am62p deqp at 56d01889 done`, exit 0). Images 1-10 ran
once more in the first attempt with the same per-image counts.

`imgNN.console.txt` is each run's `console.txt`, redacted by
`tools/cts/console-redact.py`; `cases.tsv` is read from them by
`tools/cts/slices.py cases`.

## board.sh verdict lines

```
board.sh am62p img1-56d01889 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=124s
board.sh am62p img2-56d01889 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=125s
board.sh am62p img3-56d01889 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=122s
board.sh am62p img4-56d01889 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=132s
board.sh am62p img5-56d01889 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=220s
board.sh am62p img6-56d01889 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=148s
board.sh am62p img7-56d01889 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=163s
board.sh am62p img8-56d01889 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=103s
board.sh am62p img9-56d01889 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=138s
board.sh am62p img10-56d01889 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=107s
board.sh am62p img11-56d01889 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=114s
board.sh am62p img12-56d01889 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=186s
board.sh am62p img13-56d01889 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=132s
board.sh am62p img14-56d01889 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=117s
board.sh am62p img15-56d01889 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=165s
board.sh am62p img16-56d01889 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=103s
board.sh am62p img17-56d01889 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=267s
```

All 17 rows `verdict=done`, `resets=0` (no GPU recovery). Every row's
`deqp: summary` has every case begun with a result.

## Result

Not-pass cases (the rest passed): 8 `Fail`, 34 `NotSupported`, 5
`QualityWarning`; every name is in `cases.tsv`.

- `attribute_location.bind_aliasing.max_inactive_*` (7 cases, image 17):
  `Program link failed`.
- `shaders.random.all_features.vertex.28` (image 5): `Image comparison failed`.
