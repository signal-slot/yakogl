<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-19-x2-gltest-e630b07b

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin
i.MX8MP. Issue #29797: `CONFIG_FPU_SHARING=y` in the i.MX8MP board layer and
sample confs. Three of our GL images built with `=y` ran on the X2, and one
control image built with `=n` (the tree before the change).

## What ran, against what

- commit: `e630b07be2f875b6d3776711c85dd5aa7e3a93cc`, the change of issue
  #29797, on top of `38fdc5abcc` (issue #29796, the X2's board-layer entry
  for the examples), on top of origin/main `9d979d9764`.
- Every image was built with `west build -p always -b armadillo_x2/mimx8ml8/a53
  <sample> -- -DZEPHYR_MODULES=<the gate's list> -DYAKOGL_DIR=<checkout>
  -DYAKOGL_WERROR=ON`, and its `.config` has `CONFIG_FPU_SHARING=y`,
  `CONFIG_SMP=y`, `CONFIG_MP_MAX_NUM_CPUS=4` and the `gc_wdog_arm: armed`
  marker:
  - gl_test, default case list (`driver/samples/zephyr/gl_test`, with
    `-DCONFIG_GC_BOARD_WDOG_SELF_ARM=y`): sha256
    `5798ecb43a5fff330c8d59db0d39b1f9ea0f222cc02507ce53db4bdc81d4453a`,
    3095272 bytes, GC_BUILD_STAMP=2026-12-19T12:50:44Z.
  - `examples/triangle` (through the X2's board-layer entry): sha256
    `4396e126042b0a4645bdd1134d0aed02550273ee4363b43c63f20384b285a4c0`,
    1714960 bytes, build tree `v0.1.0-7671-ge630b07be2`.
  - glmark2, default scene list (`driver/samples/zephyr/glmark2`,
    `-DGLMARK2_SRC=<glmark2 source>`): sha256
    `8dc099debc59f84de8253bce9feea32fdbd1c06736b0a1a707b1d23466e65bf5`,
    13316904 bytes, build tree `v0.1.0-7671-ge630b07be2`.
- Control: the same gl_test build at `11ca599335` (the #29796 branch: the
  same code as `38fdc5abcc`, `CONFIG_FPU_SHARING` not set): sha256
  `10d8fd6f83edf2b25766854f6a3267076a3a690823ef8d5141c5da4e60d88caa`,
  3091176 bytes, GC_BUILD_STAMP=2026-12-19T13:02:34Z.
- Run: `BOARD_UART=... tools/board.sh x2 run <image> <logdir>` for each
  (kexec-dev, a development run), on a farm lease of the board, its console
  and its KVM, in this order: triangle, gl_test, glmark2, the `=n` control,
  gl_test again (a reproduction of the `=y` run). Before each jump the board
  was settled with no container running.
- `console.txt` is the image's part of the first `=y` gl_test run's console
  (from the first line after the crash kernel's start to the reset);
  `control-fpu-sharing-n.txt` the same part of the `=n` control's.
  `cases.tsv` was written by `tools/cts/slices.py cases` from `console.txt`.
  The runner's own files stay under `records/` on the host; what they say is
  quoted here.

## Verdict lines (verbatim)

`CONFIG_FPU_SHARING=y`:

- triangle: `triangle: check PASS (every pixel read back)`, `triangle: PASS`,
  `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:PICTURE resets=0 record=594b0414,ff403f80,35706c4e back_after=89s (kexec-dev: a development run, never a row)`
- gl_test: `gl_test: all: 0 of 49 cases failed (49 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 1 skipped, first skip case 16); precompiled hits 0, compiler runs 216`,
  `I: gc_gl_test: PASS`,
  `board.sh x2 zephyr rc=4 verdict=bad_record boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,ffff0107,ffff0031 back_after=36s (kexec-dev: a development run, never a row)`
- gl_test again: the same `gl_test: all: 0 of 49 cases failed ...` line,
  `I: gc_gl_test: PASS` and the same verdict line and record.
- glmark2: `glmark2: score 47: 33 scenes ran, 0 failed, 0 unsupported (33 list entries)`,
  `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:GLMARK2 resets=0 record=594b120e,fc3f002f,6184003f back_after=388s unsupported=0 (kexec-dev: a development run, never a row)`

`CONFIG_FPU_SHARING=n` (control):

- `gl_test: case 2 texture: FAIL`, `gl_test: case 17 ctx2: FAIL`,
  `gl_test: all: 2 of 49 cases failed (47 passed; 0 timed out; first failure case 2 at index 1; second failure case 17; 1 skipped, first skip case 16); precompiled hits 0, compiler runs 216`,
  `board.sh x2 zephyr rc=4 verdict=bad_record boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,00020107,0011002f back_after=37s (kexec-dev: a development run, never a row)`

The gl_test `bad_record` is the runner, not the run: the default gl_test
image's CASE record has status 7, which the runner's tally reads as "passed
or failed: not readable without cases run". The console's own end lines are
the result.

## What the runs show

- No fault: no image printed a fatal error, an exception or an ESR, and each
  ended with its own SoC reset (`resets=0`).
- triangle: the same PICTURE record (`ff403f80`, `35706c4e`) as the `=n`
  image of `2026-12-19-x2-examples-38fdc5ab`.
- glmark2: 33 scenes, none failed, as in `2026-12-15-x2-glmark2-02d37ba7`.
- gl_test: with `=n`, cases 2 (`texture`) and 17 (`ctx2`) fail, with the
  same record (`00020107,0011002f`) as `2026-12-14-x2-gltest-02d37ba7` and
  `2026-12-09-imx8mp-gltest-07d901c6`. With `=y` both pass, in two runs of
  the same image, and all 49 cases pass. The image differs only in
  `CONFIG_FPU_SHARING` (and the comments), so the two long-standing
  failures on the i.MX8MP came from `=n`: more than one thread uses the
  FPU, and without sharing their FP registers are not saved across a
  switch.
