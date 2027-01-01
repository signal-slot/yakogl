<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2 gl_test with the 4x options at 768f4318

commit: 768f431814447a2022a96e85c51873e71d3e0a17 (on origin/main)

**Measured on the Armadillo-X2** (Atmark Techno AX2210, i.MX 8M Plus, Vivante GC7000UL), which stands in for the Verdin
iMX8M Plus (same SoC and GPU), off the farm. Plan #583, item x2-splitkick-check, issue #24. The commit is
"vivante: a 4x pbuffer keeps its samples between two kicks"; the question is gl_test 214 (splitkick).

## What ran

Three images, one boot each, 2027-01-01, 04:12 to 04:15 UTC (the host's clock). All were built from a clean checkout of
the commit: nightly `rustc 1.101.0-nightly (5d8fec066 2026-10-16)`, Zephyr af17c0c8aa2a, Zephyr SDK 1.0.1, and
`CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, `CONFIG_YAKOGL_MSAA_FBO=y`, `CONFIG_YAKOGL_TEST_KNOBS=y`,
`CONFIG_GC_GL_TEST_MSAA=y`, `CONFIG_GC_GL_TEST_MSAA_BITS=1` in each `.config`.

| label | cases | selector | zephyr.bin sha256 |
|---|---|---|---|
| gt-msaa-l176 | 177, 214, 223 | SEL=512 (list 0) | 3016ae987f90256ce29944039e1c0167757319393c90eabba9db923b71789fc4 |
| gt-msaa-l162 | 162, 177 | SEL=512 (list 0) | 1477512ffbc90f1b18a7da7905c13a5155a01c2b6b867f7c3331127930706f5c |
| gt-msaa-s0 | 0-47 (7 is no case; 25, 26, 39 skipped by Kconfig) | SEL=256 (the range) | 95f51c773c7961ab801e9fdcbed04858aafa8de63805523029874fbd5b90ab47 |

Each image is 3423888 bytes, and `tools/x2-image-preflight.py` printed PASS (the marker `gc_wdog_arm: armed` is there).

```
export RUSTUP_TOOLCHAIN=nightly IMX8MP_BOARD=x2 MSAA_FBO=1
K="-DCONFIG_YAKOGL_TEST_KNOBS=y -DCONFIG_GC_GL_TEST_MSAA=y"
tools/cts/imx8mp-gltest-build.sh gt-msaa-l176 176 -DCONFIG_GC_GL_TEST_SWEEP_LISTS=177,214,223 $K
tools/cts/imx8mp-gltest-build.sh gt-msaa-l162 162 -DCONFIG_GC_GL_TEST_SWEEP_LISTS=162,177 $K
tools/cts/imx8mp-gltest-build.sh gt-msaa-s0 0 $K
SEL=<selector> X2_KEEP_KEY=1 BOARD_HOST=... BOARD_UART=... X2_TOOLS=... tools/board.sh x2 run <image> records/x2 <label>
```

kexec-dev, a development run. No container was running. `kexec_zephyr` and `snvs_lpgpr` were built from the same commit.
An earlier boot of gt-msaa-l176 at 04:11 UTC (same image, same record, rc=0) has no console, because another client held
the serial bridge; it was run again for the console, and the second boot is the one here.

## Verdict lines

```
board.sh x2 gt-msaa-l176 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:SWEEP resets=0 record=594b07ff,00000000,8040ff00 back_after=28s (kexec-dev: a development run, never a row)
board.sh x2 gt-msaa-l162 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:SWEEP resets=0 record=594b07ff,00000000,0000ff00 back_after=29s (kexec-dev: a development run, never a row)
board.sh x2 gt-msaa-s0 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:SWEEP resets=0 record=594b07ff,00000000,ff7fff00 back_after=34s (kexec-dev: a development run, never a row)
```

## Result

Every case that ran passed; no GPU reset, no fence timeout.

- 214 splitkick: the diagonal reads 0xff7f7f7f at both pixels (want 0xff808080, tolerance 2), after two kicks.
- 16 msaa: the 4x half ran (GL_SAMPLES 4) and its edge reads 0xff7f007f. The line "x4 scratch: none allocated (the
  draw did not take the 4x path)" is the probe of the shared scratch. The half-covered edge shows that the draw was 4x.
- 162 dskeep: 33 of 33 framebuffers kept their depth, none refused.
- 177 zonly: both passes, in both lists. `cases.tsv` has it once.
- 223 msaarbo: the edge reads 0xff00007f, between red and black.

Against `2026-12-31-x2-gltest-22d5bd20` (cases 0-47, without the 4x options), the newest earlier X2 gl_test slice: each
case it lists has the same status here. It has no result for case 16 (no 4x config there), nor for 162, 177, 214 and 223.

## Files

`<label>.console.txt` is board.sh's console up to U-Boot's `reset cause:` line, with control and non-ASCII bytes removed.
`cases.tsv` is written by `tools/cts/slices.py cases`.
