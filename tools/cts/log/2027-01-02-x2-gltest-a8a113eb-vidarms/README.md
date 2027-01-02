<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2 gl_test case 285, all eight gl_VertexID arms, at a8a113eb

commit: a8a113ebe65c7b37012beecb3703a96977fd631d (on origin/main)

**Measured on the Armadillo-X2** (Atmark Techno AX2210, i.MX 8M Plus, Vivante GC7000UL), which stands in for the Verdin
iMX8M Plus (same SoC and GPU), off the farm. Plan #583, item x2-vertexid-arms2, issue #24.

## What ran

One image, one boot, 2027-01-02, from 17:19 UTC (the host's clock), built from a clean checkout of the commit: nightly
`rustc 1.101.0-nightly (5d8fec066 2026-10-16)`, Zephyr af17c0c8aa2a, Zephyr SDK 1.0.1, and
`CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, `CONFIG_YAKOGL_MSAA_FBO=y` in `.config`. `zephyr.bin` sha256
46b7980c40c318b4aab542f04d97343e75ac6e8945776f69939f6a21080cf2d9; `tools/x2-image-preflight.py` printed PASS.

```
export RUSTUP_TOOLCHAIN=nightly IMX8MP_BOARD=x2 MSAA_FBO=1
tools/cts/imx8mp-gltest-build.sh gt-285 285 '-DCONFIG_GC_GL_TEST_SWEEP_LISTS=285'
SEL=512 X2_KEEP_KEY=1 BOARD_HOST=... BOARD_UART=... X2_TOOLS=... tools/board.sh x2 run <image> records/x2 gt-285
```

kexec-dev, a development run. No container was running. `kexec_zephyr` and `snvs_lpgpr` were built from the same commit.

## Verdict line

```
board.sh x2 gt-285 rc=4 verdict=done_with_resets boot=kexec-dev DEV boot_verdict=complete result=record:SWEEP resets=4 record=594b07ff,00040404,0000ff00 back_after=387s (kexec-dev: a development run, never a row)
```

## The arms

| arm | what | result |
|---|---|---|
| C | position array, no `gl_VertexID` | pass |
| D | `gl_VertexID`, read array at location 0 | pass |
| F | `gl_VertexID`, read array at location 3 | fail, GPU reset |
| G | `gl_VertexID`, read constant at location 0 | pass |
| H | `gl_VertexID`, no attributes | fail, no reset: the target keeps the clear value |
| E | `float(gl_VertexID)` | fail, GPU reset |
| B | R32I target | fail, GPU reset |
| A | control | fail, GPU reset |

The case printed `meaning: none of the single causes`: its F/G reading is printed only when H passes or hangs, and H did
neither. F hangs and G passes, which is the case's `r0 not filled` branch.

## Cause

The arms that reset the GPU (F, E, B, A) are those in which no vertex element writes input register t0. The attribute
register is the attribute's location (`src/shaderc/online/select.rs`, `vs_id_reg` and its comment), so a shader whose
attributes start at location 1 leaves t0 unfilled. C, D and G fill t0 and pass; G has no strided stream, and F has one,
so a stride is not what separates them. The element-to-register maps were read from a host run of the GL core and the
Vivante back end on these shaders, not from the board.

H is a second, different failure: it draws nothing without a reset, and these arms do not explain it.

## Files

`gt-285.console.txt` is board.sh's console up to U-Boot's `reset cause:` line, with control and non-ASCII bytes removed.
`cases.tsv` is written by `tools/cts/slices.py cases`.
