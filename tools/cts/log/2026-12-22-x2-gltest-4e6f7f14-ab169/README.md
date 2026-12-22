<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-22-x2-gltest-4e6f7f14-ab169

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.
Plan #304/#355 item x2-gltest-169: gl_test case 169 `dstex` (the depth canary)
with `gc_tiled_rt` off and then on, in one boot (docs/notes/gc-tiled-wire.md,
session A). It adds the case that `2026-12-20-x2-gltest-adeb8c38-ab` could not
run: case 169 lies outside a first-case-0 sweep image.

- commit: 4e6f7f148c0f509b4190b78aed4e18ee46d16b42, the origin/main tip when
  the session ran.
- How the image was built:
  `IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh ab169-gltest-4e6f7f14 144 -DCONFIG_GL_TEST_GC_TILED_RT_AB=y -DCONFIG_GC_GL_TEST_SWEEP_LISTS=169`
  (the sweep configuration, first case 144). Its `.config` has
  `CONFIG_GL_TEST_GC_TILED_RT_AB=y`, `CONFIG_YAKOGL_TEST_KNOBS=y`,
  `CONFIG_GC_GL_TEST_SWEEP_FIRST=144`, `CONFIG_GC_GL_TEST_SWEEP_LISTS="169"`
  and `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`; the image carries
  `gc_wdog_arm: armed` (`grep -aF`, one hit). image sha256
  `cb1facb36716680f30a3bb8c090bb521382371c929a2f1a24fa176a19183ec98`, size
  3212352 bytes, Zephyr af17c0c8aa2a, GC_BUILD_STAMP=2026-12-22T03:34:53Z.
- Run: `X2_STOP_APPS=1 X2_KEEP_KEY=1 SEL=512 tools/board.sh x2 run <image> <logdir> ab169-4e6f7f14`
  (kexec-dev, a development run), with `X2_TOOLS` pointing at kexec_zephyr
  and snvs_lpgpr built from driver/tools/kexec-zephyr with the Zephyr SDK's
  aarch64-zephyr-elf-gcc (`-O2 -static -nostdlib -ffreestanding
  -fno-stack-protector`, a linker script at 0x400000). SEL=512 is the first
  list of `CONFIG_GC_GL_TEST_SWEEP_LISTS`, "169": the case ran with
  `gc_debug_set_tiled_rt(0)`, then the image switched the knob on and ran it
  again on the same context. No container was running. `X2_KEEP_KEY=1`
  persisted the lease's ssh key only for the reset and put the persisted
  `authorized_keys` back after the return (its sha256 before and after the
  run is the same). ssh was back 21 s after the jump (back_after=28s).
- console.txt is the console of the run (target:x2-console, read only: no
  character was sent), from the image's first line through U-Boot to the first
  Linux line after the reset; the Linux crash-route panic before it and the
  Linux boot after it are left out. CR LF became LF, the byte the reset
  garbled is U+FFFD and U-Boot's countdown backspaces were dropped. board.sh
  had no console of its own (BOARD_UART unset); the console was read through
  the lease's serial tool. The line `gc_wdog_arm: armed` is not on the
  console: it is printed at PRE_KERNEL_1, before the console's first line (as
  on every X2 run); the marker was checked in the image and board.sh checked
  it before the jump.
- The runner's own record files (meta.txt, INDEX.txt, snvs.txt, kexec.log)
  stay under `records/` on the host; what they say is quoted here.
  cases.tsv was written by hand from console.txt: `slices.py cases` reads the
  `gl_test: case N name: ...` lines, which carry no arm.

## Verdict lines (verbatim)

- `I: gc_gl_test: gc_tiled_rt A/B: 1 cases, arm off first (gc_tiled_rt=0)`
- `I: gc_gl_test: CASE 169 arm=off FAIL`
- `I: gc_gl_test: AB arm=off: 0 of 1 passed`
- `I: gc_gl_test: gc_tiled_rt=1 (arm on)`
- `I: gc_gl_test: CASE 169 arm=on FAIL`
- `I: gc_gl_test: AB arm=on: 0 of 1 passed`
- `gl_test: all: 2 of 2 cases failed (0 passed; 0 timed out; first failure case 169 at index 0; second failure case 169; 0 skipped, first skip case -1); precompiled hits 0, compiler runs 16`
- `I: gc_gl_test: 0 of 2 cases passed; failures: first case 169, second case 169; 0 skipped, the first case -1`
- `E: gc_gl_test: FAIL at least one case failed`
- SNVS record: `594b07ff 00000000 0000ff00` (the SWEEP counters page: lost
  work 0, GPU resets 0, fence timeouts 0, no leaker; pass bits 0000)
- `board.sh x2 ab169-4e6f7f14 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:SWEEP resets=0 record=594b07ff,00000000,0000ff00 back_after=28s (kexec-dev: a development run, never a row)`

## What the run shows

Case 169 fails in both arms, with the same pixel words in both: `gc_tiled_rt`
changes nothing in it. Checks 1-8 pass in both arms (the uploaded 4x1 depth
ramp sampled through its texels, and the FBO's colour after the stencil and
depth draws into the depth-stencil texture). Checks 9-12, the rendered depth
sampled from the texture, read the right depth bytes (0x80, 0x48, 0x4a, 0xb5)
in all four channels, (d, d, d, 1), where the case wants (d, 0, 0, 1): the
image's GL is ES 3.x, which samples a depth texture as RED. The console's
`vivante: dtpu mode 4: a 64x64 depth texture sampled from its depth surface`
names the path: the product default depth view (D24X8, swizzle (R, R, R, 1)).
src/vivante/depth_sample.rs's `view_binding` comment already states that an
ES 3.0 binding (`depth_luminance` 0) reads (d, d, d, 1) through the view where
its texels read (d, 0, 0, 1). The record has no lost work, GPU reset or fence
timeout; the run ended by itself and the board came back.
