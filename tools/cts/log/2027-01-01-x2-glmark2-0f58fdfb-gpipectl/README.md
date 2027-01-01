<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2: glmark2-es2, the short [loop] list at 0f58fdfb, the control image (no GPIPE option): 3 hangs in 2 boots

Plan #598 item x2-loop-hang-gpipe, issues #7 and #36745. **Measured on the
Armadillo-X2** (Atmark Techno AX2210, i.MX 8M Plus, Vivante GC7000UL rev
0x6204), which stands in for the Verdin iMX8M Plus (same SoC and GPU), on
2027-01-01 (host clock, UTC). **This is not a whole glmark2 run**: three scenes
of the default 33, repeated twenty times.

**Option: none.** `CONFIG_YAKOGL_IMX8MP_GC_GPIPE_CG_OFF` is unset. It is the control of
`2027-01-01-x2-glmark2-0f58fdfb-gpipecgoff`, the image with that option, from the
same commit and with the same scene list.

**Result: 3 hangs in 2 boots**, all in the two `[loop]` scenes, over 47655 frames of the
two: one in 15885 frames. None in `[function]` (24022 frames). The
series was to stop at the second hang; the last boot had two. The setting was as
meant: each boot says `gpipe-cg-off off`, and each dump reads MODULE_CONTROLS
`0x00030000`, bit 22 clear.

## The boots

The lines are the image's own and the runner's verdict.

Boot 1 (`console.txt`), 1 hang in 23894 frames of the two `[loop]` scenes:

```
gc_power: rev6204 gating diagnosis: gpipe-cg-off off
glmark2: score 58: 60 scenes ran, 0 failed, 0 unsupported (60 list entries)
glmark2: 800x600, shown yes, GPU resets 1, GL errors recorded 0
glmark2: FAIL the GPU was reset 1 time(s): a recovered hang, not a clean run
board.sh x2 N1 rc=4 verdict=failed boot=kexec-dev DEV boot_verdict=complete result=record:APP resets=1 record=594b020f,00010002,00000000 back_after=680s (kexec-dev: a development run, never a row)
```

Boot 2 (`console-2.txt`), 2 hangs in 23761 frames of the two `[loop]` scenes:

```
gc_power: rev6204 gating diagnosis: gpipe-cg-off off
glmark2: score 58: 60 scenes ran, 0 failed, 0 unsupported (60 list entries)
glmark2: 800x600, shown yes, GPU resets 2, GL errors recorded 0
glmark2: FAIL the GPU was reset 2 time(s): a recovered hang, not a clean run
board.sh x2 N2 rc=4 verdict=failed boot=kexec-dev DEV boot_verdict=complete result=record:APP resets=2 record=594b020f,00010002,00000000 back_after=680s (kexec-dev: a development run, never a row)
```

## The stall dumps

Entries count from 0; WAIT is the ring word of the idle WAIT, and "short" how many
words before it the front end stood.

| boot | entry | scene | fence | DMA_ADDRESS | WAIT / words short | busy units (IDLE_STATE) | MODULE_STATUS | POWER_CONTROLS | MODULE_CONTROLS | AXI_STATUS |
|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 59 | fragment-uniform=false | 35782 | 0x8004b730 | 7652 / 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x002000f0 | 0x00140021 | 0x00030000 | 0x000000dd |
| 2 | 23 | fragment-uniform=false | 14237 | 0x80051fd0 | 14348 / 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x002000f0 | 0x00140021 | 0x00030000 | 0x000000d5 |
| 2 | 58 | fragment-loop=false | 34724 | 0x800449b0 | 644 / 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x002000f0 | 0x00140021 | 0x00030000 | 0x000000d5 |

No MMU fault, irq errors 0, INTR_ACKNOWLEDGE 0, 2 events in flight in each. Apart
from MODULE_CONTROLS, which earlier dumps did not print, these are the dumps of
`2027-01-01-x2-glmark2-28c17af1-loophang`: the same hang.

## The progress counters: they do not count on this GPU, hung or not

The stall dump reads three counters twice, 5 ms apart. The image also reads them
from a healthy GPU, over 30 submits of the first scene, half a second
(`CONFIG_YAKOGL_DRV_GPU_VIVANTE_COUNTER_CHECK=y`):

| | vertex shader instructions | pixel shader instructions | pixels drawn |
|---|---|---|---|
| boot 1, healthy | 0 then 0: constant | 0 then 0: constant | 2091842 then 2091842: constant |
| boot 2, healthy | 0 then 0: constant | 0 then 0: constant | 2091842 then 2091842: constant |
| boot 1, hang at entry 59 | 0 then 0: constant | 0 then 0: constant | 2091866 then 2091866: constant |
| boot 2, hang at entry 23 | 0 then 0: constant | 0 then 0: constant | 2091870 then 2091870: constant |
| boot 2, hang at entry 58 | 0 then 0: constant | 0 then 0: constant | 2091858 then 2091858: constant |

- **The healthy GPU reads `constant` too**, while it draws 30 frames. So `constant` in a dump
  does not say that a stage stands still, and these dumps do not tell the
  vertex from the fragment stage.
- "pixels drawn" is no count here: after minutes of drawing it reads within 28 of
  its value in the first seconds.
- It was so before this commit: in the X2's
  `2026-12-21-x2-gltest-9a0f677b-vsfscost` the two shader counters read 0 and the
  pixel engine's did not follow the work. The rasterizer's counters in the
  same records did (`ra_px`, `ra_quads`, `ra_prims`).
- Why they do not count is not known. galcore turns module clock gating off while it
  profiles; our driver does not.

## What ran

- Commit `0f58fdfb` (`0f58fdfb8661e451685ea2980fae8476edc08219`), the tip of origin/main
  when built.
- Image: the glmark2 image of `tools/cts/board-stage.sh x2 common` with these
  settings added (`west build -p always -b armadillo_x2/mimx8ml8/a53
  driver/samples/zephyr/glmark2`, `GLMARK2_SRC` at upstream
  `22c527cb0556f3a1ac4445aaa52cc532760928d5`), Zephyr `af17c0c8aa2a`, Zephyr SDK
  1.0.1. Kconfig: `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, `CONFIG_GLMARK2_SIZE="800x600"`,
  `CONFIG_YAKOGL_DRV_GPU_VIVANTE_COUNTER_CHECK=y` and
  `CONFIG_GLMARK2_ARGS` holding this, twenty times on one line:

```
-b function:fragment-steps=5:fragment-complexity=medium -b loop:vertex-steps=5:fragment-steps=5:fragment-loop=false -b loop:vertex-steps=5:fragment-steps=5:fragment-uniform=false
```

- The `.config` files of the two images differ in the GPIPE line only. A run takes
  611 s of the image's 900 s lifetime (`CONFIG_YAKOGL_BOARD_LIFETIME_S`).
- `zephyr.bin` 13579120 bytes, sha256
  `743c3a530c270697ff577ba2c28989c8628b67692b9f475eccc401b45676eb9e`.
- Each boot: `X2_KEEP_KEY=1 X2_STOP_CONTAINERS=1 BOARD_HOST=... BOARD_UART=...
  tools/board.sh x2 run <zephyr.bin> records/x2 <name>` (kexec-dev, development
  runs). No container was running. These are all the boots made of this image.

## Files

- `slice.txt`, `cases.tsv`: the slice. A value is the scene's first pass in boot
  1, as `tools/cts/slices.py cases` reads it. A scene with a recovered hang in any
  boot is a `Fail` without a value; the detail of those lines, over all boots, was
  written by hand; so was the `Fail` of
  `fragment-loop=false`, which hung in boot 2 only (the tool reads boot 1). The score is boot 1's, of this list only.
- `console.txt` and `console-2.txt`: the consoles, from the image's first line to
  U-Boot's `reset cause:`, without the runner's time column.
