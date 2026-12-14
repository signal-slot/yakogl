<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-14-x2-gltest-cb2fcc91-mrt4knob

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin i.MX8MP.
Plan #497 item x2-mrt4-gltest: gl_test case 245 `mrt4` (the fourth colour
target, RC14) with the image knob `CONFIG_GC_GL_TEST_MRT4=y`, which calls
`gc_debug_set_draw_targets(4)` before `gl_test_run`
(docs/notes/gc-mrt4-board-check.md section 4).

- commit: cb2fcc9128c485f53b1c795060ed1f915afce8e4, the origin/main tip when the
  session ran. It has `gc_debug_set_draw_targets` (src/vivante/debug.rs) and
  `CONFIG_GC_GL_TEST_MRT4` (driver/samples/zephyr/gl_test/Kconfig).
  `DRAW_TARGETS` in that tree is still 3 on gpu-vivante: only this image asks
  for 4.
- How the image was built:
  `IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh mrt4-cb2fcc91 245 -DCONFIG_GC_GL_TEST_MRT4=y`
  (the sweep configuration: online compiler, first case 245). Its `.config` has
  `CONFIG_GC_GL_TEST_MRT4=y`, `CONFIG_GC_GL_TEST_SWEEP_FIRST=245` and
  `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`; the image carries `gc_wdog_arm: armed`
  (`grep -aF`, one hit). image sha256
  `07ef40b9b61e6384f651d1612739c0406654f9c01d0e696da7fca76b00cfe0c0`, size
  2996720 bytes, Zephyr af17c0c8aa2a, GC_BUILD_STAMP=2026-12-14T22:26:42Z.
- Run: `SEL=0 X2_KEEP_KEY=1 tools/board.sh x2 run <image> <logdir>` (kexec-dev,
  a development run). SEL=0 is case 245 - 245: case 245 ran alone and ended
  with its CASE record. Before the jump the board was settled with no
  container running; the lease key was persisted for the reset and the
  persisted authorized_keys was put back after the return (the runner's
  `key_restore=persisted copy back after the return`). ssh was back 21 s after
  the jump.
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

- `I: gc_gl_test: gc_debug_set_draw_targets(4) -> 3 (CONFIG_GC_GL_TEST_MRT4=y)`
- `gl_test:   mrt4 clear attachment 3 = 0xffff8080  want 0xffff8080`
- `gl_test:   mrt4 draw attachment 3 = 0xff00ffff  want 0xff00ffff`
- `gl_test:   mrt4 fail mask (0-3 clear, 4-7 draw, 8-11 none slot, 12-14 scissor, 15-23 register budget) = 0  want 0  ok  [check 1]`
- `gl_test: case 245 mrt4: PASS`
- `I: gc_gl_test: 1 of 1 cases passed; failures: first case -1, second case -1; 0 skipped, the first case -1`
- `I: gc_gl_test: PASS`
- SNVS record: `594b010e 00f5ff01 00000001` (case 245, check 255, status 1 = pass)
- `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=unread record=594b010e,00f5ff01,00000001 back_after=27s (kexec-dev: a development run, never a row)`

The image printed no per-case `gc_gl_test: CASE 245 arm=...` line: this sweep
image has no arm, and its summary for the one case is the
`gc_gl_test: 1 of 1 cases passed` line above.

## What the run shows

All four attachments were cleared and drawn with the wanted colours (parts 1
and 2), the GL_NONE slot kept attachment 1's clear while 0, 2 and 3 were drawn
(part 3), the scissored clear of draw buffer 3 hit only its rectangle and left
attachment 0 alone (part 4), and the RGBA16F+RGBA8+RGBA8 framebuffer was
complete and drawn (part 5 a). Part 5 b (the over-budget check) is for the
PowerVR and V3D only and printed "not checked" here.
