<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-22-x2-gltest-513d1469-mrt4flip

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.
Plan #497 item x2-mrt4flip-gltest: gl_test case 245 `mrt4` (the fourth colour
target, RC14) after the `DRAW_TARGETS` flip, without any knob: the image does
not set `CONFIG_GC_GL_TEST_MRT4`, so it draws with the build's default
(docs/notes/gc-mrt4-board-check.md section 4). The knob run before the flip is
tools/cts/log/2026-12-14-x2-gltest-cb2fcc91-mrt4knob.

- commit: 513d1469ed9c0cdcf0228e4315f8c893f905e422, the origin/main tip when the
  session ran. It contains the flip a00c5fb9f: `DRAW_TARGETS` in
  src/core/backend.rs is 4 on gpu-vivante (3 under `report-es2`).
- How the image was built:
  `IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh mrt4flip-test 245`
  (the sweep configuration: online compiler, first case 245; no extra `-D`).
  Its `.config` has `# CONFIG_GC_GL_TEST_MRT4 is not set`,
  `CONFIG_GC_GL_TEST_SWEEP_FIRST=245` and `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`;
  the image carries `gc_wdog_arm: armed` (`grep -aF`, one hit). image sha256
  `09c3fce6c59e7f497cd7526cb4cb921bb3c6a1aedd5502863c1e5fb36d8c183a`, size
  3257408 bytes, Zephyr af17c0c8aa2a, GC_BUILD_STAMP=2026-12-22T21:47:04Z.
- Run: `SEL=0 X2_KEEP_KEY=1 tools/board.sh x2 run <image> <logdir>` (kexec-dev,
  a development run), with tools/cts/x2-ping first in PATH and the runner's
  kexec_zephyr and snvs_lpgpr built in its checkout of the same commit. SEL=0
  is case 245 - 245: case 245 ran alone and ended with its CASE record. Before
  the jump the board was settled with no container running; the lease key was
  persisted for the reset and the persisted authorized_keys was put back after
  the return (the runner's `key_restore=persisted copy back after the
  return`). ssh was back 24 s after the jump.
- Display: Linux was scanning out 1920x1080 on HDMI before the jump, so this
  image adopted the LCDIF (`x2 display: adopt`, "cropped" inside the
  devicetree's 1920x1200 buffer); the knob run started cold. Case 245 reads
  its attachments back and does not judge the screen.
- console.txt is the console of the run (target:x2-console, read only: no
  character was sent), read through the leased console from the start of the
  jump. It runs from the image's first line through U-Boot to the first Linux
  line after the reset; the Linux crash-route panic before it and the Linux
  boot after it are left out. CR LF became LF, the byte the reset garbled is
  U+FFFD and U-Boot's countdown backspaces were dropped. board.sh itself ran
  without BOARD_UART (the bridge was held by the lease's console), so its
  record says `build line printed at boot: absent`; the image's lines are in
  console.txt.
- The runner's own record files (meta.txt, INDEX.txt, snvs.txt, kexec.log)
  stay under `records/` on the host; what they say is quoted here.
  cases.tsv was written by `tools/cts/slices.py cases` from console.txt.

## Verdict lines (verbatim)

- `gl_test:   mrt4 clear attachment 3 = 0xffff8080  want 0xffff8080`
- `gl_test:   mrt4 draw attachment 3 = 0xff00ffff  want 0xff00ffff`
- `gl_test:   mrt4 fail mask (0-3 clear, 4-7 draw, 8-11 none slot, 12-14 scissor, 15-23 register budget) = 0  want 0  ok  [check 1]`
- `gl_test: case 245 mrt4: PASS`
- `I: gc_gl_test: 1 of 1 cases passed; failures: first case -1, second case -1; 0 skipped, the first case -1`
- `I: gc_gl_test: PASS`
- SNVS record: `594b010e 00f5ff01 00000001` (case 245, check 255, status 1 = pass)
- `CASE (1) seq 14: case 245 check 255 status 1 got 0x00000001 want -`
- `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,00f5ff01,00000001 back_after=27s (kexec-dev: a development run, never a row)`

The image printed no `gc_gl_test: gc_debug_set_draw_targets(...)` line: no
knob was built in, and the four targets come from the default.

## What the run shows

With the default of the flipped build, all four attachments were cleared and
drawn with the wanted colours (parts 1 and 2), the GL_NONE slot kept
attachment 1's clear while 0, 2 and 3 were drawn (part 3), the scissored clear
of draw buffer 3 hit only its rectangle and left attachment 0 alone (part 4),
and the RGBA16F+RGBA8+RGBA8 framebuffer was complete and drawn (part 5 a).
Every read-back value is the one the knob run read. Part 5 b (the over-budget
check) is for the PowerVR and V3D only and printed "not checked" here.
