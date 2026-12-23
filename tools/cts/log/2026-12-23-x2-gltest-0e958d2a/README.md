<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2 gl_test at 0e958d2a (kexec-dev)

Plan #554 item x2-common-9, issue #1196. **Measured on the Armadillo-X2**
(Atmark Techno AX2210, NXP i.MX 8M Plus, Vivante GC7000UL), which stands in
for the Verdin iMX8M Plus (same SoC and GPU), off the farm. Run 2026-12-23,
about 06:21 UTC.

- Commit `0e958d2a8c345477560f54472be2256da21b9077`, the head of gate run
  51186703501 on main (green). Images built by `tools/cts/board-stage.sh x2
  common` from a clean worktree of exactly that commit: this slice's image is
  its gl_test (`IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh gltest-0e958d2a 0`,
  the sweep configuration, cases numbered from 0), `zephyr.bin` sha256
  `077acdf3f2b484edb863447ba7d91531b75e92aa59dcf12906d301e11260b22e`,
  Zephyr `af17c0c8aa2a`, watchdog marker present (board.sh refuses an image
  without it).
- Run: `SEL=256 BOARD_BOOT=kexec-dev X2_KEEP_KEY=1 X2_STOP_CONTAINERS=1
  tools/board.sh x2 run <image> records/x2 x2-gltest-0e958d2a` (SEL=256: the
  whole range, imx8mp-gltest-build.sh's header), the console captured by
  board.sh from the leased bridge. The image adopted Linux's HDMI scan-out
  (`x2 display: adopt (LCDIF3 scanning a frame buffer), 1920x1080`).
- The image skips cases 25, 26 and 39 on the GC7000UL by its build
  (`CONFIG_GC_GL_TEST_SKIP`) and case 16; `slices.py cases` lists the cases
  that ran.

Two earlier runs of the same image the same morning are not this record: the
first stopped before the jump (the loader tools were not built on the task
machine), the second ran with no selector (SEL unset: the image ran an empty
list and ended with its counters record). Both left the board on Linux.

Runner verdict line:

    board.sh x2 x2-gltest-0e958d2a rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:SWEEP resets=0 record=594b07ff,00000000,ff7fff00 back_after=39s (kexec-dev: a development run, never a row)
