<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2 gl_test cases 216, 218, 250, 277, 279, 285, 241 and 242 at 364693b5

commit: 364693b5311cfea7ac18fb8f56d59f6c6b8280a6 (on origin/main)

**Measured on the Armadillo-X2** (Atmark Techno AX2210, i.MX 8M Plus, Vivante GC7000UL), which stands in for the Verdin
iMX8M Plus (same SoC and GPU), off the farm. Plan #583, item x2-gltest-arms, issue #24.

## What ran

Two images, five boots, 2027-01-02, 12:27 to 12:44 UTC (the host's clock). Both were built from a clean checkout of the
commit: nightly `rustc 1.101.0-nightly (5d8fec066 2026-10-16)`, Zephyr af17c0c8aa2a, Zephyr SDK 1.0.1, and
`CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, `CONFIG_YAKOGL_MSAA_FBO=y` in each `.config`.

| image | first case | lists | zephyr.bin sha256 |
|---|---|---|---|
| gt-a | 216 | `216,218,250` | a3b4a5a8e55f6d4f6a3f8789586535e886a3b55751d221ab3d215ec2f0eeb366 |
| gt-b | 238 | `279;277;285;241,242` | 2b428d0a27d681b12fdb46dfdbc827b9edcf16b4737a062855abc6c0d543ab6d |

Each image is 3570312 bytes, and `tools/x2-image-preflight.py` printed PASS.

```
export RUSTUP_TOOLCHAIN=nightly IMX8MP_BOARD=x2 MSAA_FBO=1
tools/cts/imx8mp-gltest-build.sh gt-a 216 '-DCONFIG_GC_GL_TEST_SWEEP_LISTS=216,218,250'
tools/cts/imx8mp-gltest-build.sh gt-b 238 '-DCONFIG_GC_GL_TEST_SWEEP_LISTS=279;277;285;241,242'
SEL=<512 + list> X2_KEEP_KEY=1 BOARD_HOST=... BOARD_UART=... X2_TOOLS=... tools/board.sh x2 run <image> records/x2 <label>
```

kexec-dev, a development run. No container was running. `kexec_zephyr` and `snvs_lpgpr` were built from the same commit.
Case 285 had a boot of its own, and 241 and 242 ran in the boot after it.

## Verdict lines

```
board.sh x2 gt-216-218-250 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:SWEEP resets=0 record=594b07ff,00000000,0004ff00 back_after=29s (kexec-dev: a development run, never a row)
board.sh x2 gt-279 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:SWEEP resets=0 record=594b07ff,00000000,0200ff00 back_after=29s (kexec-dev: a development run, never a row)
board.sh x2 gt-277 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:SWEEP resets=0 record=594b07ff,00000000,0080ff00 back_after=28s (kexec-dev: a development run, never a row)
board.sh x2 gt-285 rc=4 verdict=done_with_resets boot=kexec-dev DEV boot_verdict=complete result=record:SWEEP resets=3 record=594b07ff,00030303,0000ff00 back_after=383s (kexec-dev: a development run, never a row)
board.sh x2 gt-241-242 rc=4 verdict=done_with_resets boot=kexec-dev DEV boot_verdict=complete result=record:SWEEP resets=18 record=594b07ff,00121212,0000ff00 back_after=388s (kexec-dev: a development run, never a row)
```

The two boots with a failed case ended by the image's watchdog bound, and Linux came back by itself.

## Result

- 216 mipchains, 218 shadowcmp (both the DEPTH_COMPONENT32F and the DEPTH_COMPONENT24 arm), 250 miplevels, 277
  imgdepth and 279 msdepth pass, with no GPU reset.
- 279: D24 depth, D24S8 depth, D24S8 stencil and S8 stencil, each at 64x64 and 200x120, have no wrong pixel.
- 285 vidarms: C (a position array, no `gl_VertexID`) and D (`gl_VertexID` plus a strided array) pass. E
  (`float(gl_VertexID)`), B (an R32I target) and A (the control) each reset the GPU once. The case's own line:
  `gl_test: vidarms: meaning: D passes while A and B hang: the missing per-vertex stream`. D also fills register r0
  and stream 0, so the stride and those two are not yet separated.
- 241 es3_precision_int and 242 es3_precision_uint fail: every draw hangs the GPU and reads back 0.

## Files

`<label>.console.txt` is board.sh's console up to U-Boot's `reset cause:` line, with control and non-ASCII bytes removed.
`cases.tsv` is written by `tools/cts/slices.py cases`.
