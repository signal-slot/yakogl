<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-22-x2-gltest-bd2f1a43

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin
i.MX8MP. Pull request #30778 (branch `vivante/unk008a0`): the
`VS_HALTI5_UNK008A0` word with field C at `0x44 / vs_output_count` from two
outputs on (Mesa etnaviv's `0x110 / vs_output_count` before). The gl_test
half of the check whether the word is safe for vertex shaders with ten or
more outputs; the dEQP-GLES3 half is `2026-12-22-x2-gles3-bd2f1a43-rows118-122`
(this commit) against `2026-12-22-x2-gles3-525facb7-rows118-122` (main).

## What ran, against what

- commit: `bd2f1a43570ee64244464aa82d5f5683523792db`, the pull request's
  head (one commit on `9447dce3`), built in a worktree of it.
- Images, Zephyr `af17c0c8aa2a`, both with `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`
  and the `gc_wdog_arm: armed` marker:
  - gl_test, the default case list: `west build -p always -b
    armadillo_x2/mimx8ml8/a53 driver/samples/zephyr/gl_test --
    -DZEPHYR_MODULES=<the gate's list> -DYAKOGL_DIR=<checkout>
    -DCONFIG_GC_BOARD_WDOG_SELF_ARM=y`: sha256
    `9f325e3dc2e6c8c7358dfa013433ffc136774e330d84b6276f7dff86ad7a04a7`,
    3204160 bytes, GC_BUILD_STAMP=2026-12-22T00:02:53Z.
  - gl_test case 97 `varyings15` (fifteen vec4 varyings, so sixteen
    outputs and C = 4): `IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh
    <name> 97`: sha256
    `7f1d46629bbce7f781743097303ed26ea8e324dd2d24e544cdbd1d674e8474ad`,
    3204160 bytes, GC_BUILD_STAMP=2026-12-21T23:58:17Z.
- Run: `X2_PING=ssh X2_KEEP_KEY=1 BOARD_UART=$BOARD_UART tools/board.sh x2
  run <image> <logdir>` for the default list, and the same with `SEL=0` for
  case 97 (kexec-dev, a development run; `BOARD_HOST` from the lease's
  environment, `BOARD_UART` the console bridge's RFC 2217 address,
  values never written). No container ran on the board; nothing was typed
  into the console.
- `console.txt` is the default list run's console from the image's first
  line to its reset (the reset line's non-ASCII byte kept as `?`);
  `case97.console.txt` the case's lines of the case 97 run. `cases.tsv` was
  written by `tools/cts/slices.py cases` from both.

## Verdict lines (verbatim)

- default list: `gl_test: all: 0 of 49 cases failed (49 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 1 skipped, first skip case 16); precompiled hits 0, compiler runs 216`,
  `I: gc_gl_test: PASS`,
  `board.sh x2 zephyr rc=4 verdict=bad_record boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,ffff0107,ffff0031 back_after=40s (kexec-dev: a development run, never a row)`
- case 97: `gl_test: case 97 varyings15: PASS` (all four probes `0xff00ff00`),
  `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,0061ff01,00000004 back_after=30s (kexec-dev: a development run, never a row)`

The default list's `bad_record` is the runner, not the run: that image's
CASE record has status 7, which the runner's tally does not read (the same
verdict and record as `2026-12-19-x2-gltest-e630b07b`). The console's own
end lines are the result.

## What the runs show

- No fault: neither image printed a fatal error, an exception or an ESR;
  `resets=0` on both, no GPU recovery on either console; each ended with
  its own SoC reset and the board came back on ssh by itself.
- The default list passes as on main (`2026-12-19-x2-gltest-e630b07b`: 49
  passed, 1 skipped, the same record).
- Case 97, sixteen vertex outputs with the new word, passes with the same
  record as image G of `2026-12-21-x2-gltest-9a0f677b-vsfscost`.
