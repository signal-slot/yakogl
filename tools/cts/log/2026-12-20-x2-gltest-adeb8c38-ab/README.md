<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-20-x2-gltest-adeb8c38-ab

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.
Plan #304/#355 item x2-gltest-ab-2: gl_test cases 3 `depth` and 44 `es3hdr`
with `gc_tiled_rt` off and then on, in one boot (docs/notes/gc-tiled-wire.md,
session A). It replaces the written stop `2026-12-11-x2-gltest-36e658e4-ab`.

- commit: adeb8c38eb8e0fc9da16ba7a04c4e8d9ea1e3611, the origin/main tip when
  the session ran.
- How the image was built:
  `IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh ab-gltest-adeb8c38 0 -DCONFIG_GL_TEST_GC_TILED_RT_AB=y -DCONFIG_GC_GL_TEST_SWEEP_LISTS=3,44`
  (the sweep configuration, first case 0). Its `.config` has
  `CONFIG_GL_TEST_GC_TILED_RT_AB=y`, `CONFIG_YAKOGL_TEST_KNOBS=y` (so
  `gc_debug_set_tiled_rt` exists), `CONFIG_GC_GL_TEST_SWEEP_LISTS="3,44"` and
  `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`; the image carries `gc_wdog_arm: armed`
  (`grep -aF`, one hit). image sha256
  `0aa130eb5d90007ec99e42d272b9f9d6c9a4310d0c798bc27bd64942fd0a2a44`, size
  3140336 bytes, Zephyr af17c0c8aa2a, GC_BUILD_STAMP=2026-12-20T23:09:55Z.
- Run: `X2_STOP_APPS=1 X2_KEEP_KEY=1 SEL=512 tools/board.sh x2 run <image> <logdir>`
  (kexec-dev, a development run). SEL=512 is the first list of
  `CONFIG_GC_GL_TEST_SWEEP_LISTS`, "3,44": both cases ran with
  `gc_debug_set_tiled_rt(0)`, then the image switched the knob on and ran both
  again on the same context. No container was running. `X2_KEEP_KEY=1`
  persisted the lease's ssh key only for the reset and put the persisted
  `authorized_keys` back byte for byte after the return (its checksum before
  and after the run is the same). ssh was back 29 s after the jump.
- console.txt is the console of the run (target:x2-console, read only: no
  character was sent), from the image's first line through U-Boot to the first
  Linux line after the reset; the Linux crash-route panic before it and the
  Linux boot after it are left out. CR LF became LF, the byte the reset
  garbled is U+FFFD and U-Boot's countdown backspaces were dropped. The line
  `gc_wdog_arm: armed` is not on the console: it is printed at PRE_KERNEL_1,
  before the console's first line (as on every X2 run); the marker was
  checked in the image and board.sh checked it before the jump.
- The runner's own record files (meta.txt, INDEX.txt, snvs.txt, kexec.log)
  stay under `records/` on the host; what they say is quoted here.
  cases.tsv was written by hand from console.txt: `slices.py cases` reads the
  `gl_test: case N name: PASS` lines, which carry no arm, so it would fold
  the two arms of a case into one line.

## Verdict lines (verbatim)

- `I: gc_gl_test: gc_tiled_rt A/B: 2 cases, arm off first (gc_tiled_rt=0)`
- `I: gc_gl_test: CASE 3 arm=off PASS`
- `I: gc_gl_test: CASE 44 arm=off PASS`
- `I: gc_gl_test: AB arm=off: 2 of 2 passed`
- `I: gc_gl_test: gc_tiled_rt=1 (arm on)`
- `I: gc_gl_test: CASE 3 arm=on PASS`
- `I: gc_gl_test: CASE 44 arm=on PASS`
- `I: gc_gl_test: AB arm=on: 2 of 2 passed`
- `gl_test: all: 0 of 4 cases failed (4 passed; 0 timed out; first failure case -1 at index -1; second failure case -1; 0 skipped, first skip case -1); precompiled hits 0, compiler runs 30`
- `I: gc_gl_test: 4 of 4 cases passed; failures: first case -1, second case -1; 0 skipped, the first case -1`
- `I: gc_gl_test: PASS`
- SNVS record: `594b07ff 00000000 1000ff00` (the SWEEP counters page: lost
  work 0, GPU resets 0, fence timeouts 0, no leaker)
- `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:SWEEP resets=0 record=594b07ff,00000000,1000ff00 back_after=29s (kexec-dev: a development run, never a row)`

## What the run shows

Both cases pass in both arms, with the same pixel words: case 3's eleven depth
checks (depth test on and off, GL_GREATER, polygon offset -4 and +4) and its
pixel map, and case 44's seven RGBA16F checks and six HDR probe arms, read the
same values with `gc_tiled_rt` on as off. The SWEEP record keeps a case's
first arm that did not pass; it says pass for both cases, and the counters
page has no lost work, GPU reset or fence timeout.
