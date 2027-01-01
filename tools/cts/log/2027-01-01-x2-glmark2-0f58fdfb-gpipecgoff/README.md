<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2: glmark2-es2, the short [loop] list at 0f58fdfb with GPIPE clock gating off: 5 hangs in 3 boots

Plan #598 item x2-loop-hang-gpipe, issues #7 and #36745. **Measured on the
Armadillo-X2** (Atmark Techno AX2210, i.MX 8M Plus, Vivante GC7000UL rev
0x6204), which stands in for the Verdin iMX8M Plus (same SoC and GPU), on
2027-01-01 (host clock, UTC). **This is not a whole glmark2 run**: three scenes
of the default 33, repeated twenty times.

**Option: `CONFIG_YAKOGL_IMX8MP_GC_GPIPE_CG_OFF=y`**, PM_MODULE_CONTROLS (0x104)
bit 22, "disable GPIPE clock gating", as NXP's galcore sets it on this chip. The
control without it is `2027-01-01-x2-glmark2-0f58fdfb-gpipectl`, from the same
commit and with the same scene list.

**Result: 5 hangs in 3 boots**, all in the two `[loop]` scenes, over 71417 frames of the
two; none in `[function]` (36033 frames). The option was in force: each boot says
`gpipe-cg-off on`, and each dump reads MODULE_CONTROLS `0x00430000`, bit 22 set (the
control reads `0x00030000`). **So bit 22 alone does not stop the hang on revision
0x6204**, as it does not on the i.MX 8M Nano's 0x6203
(`2027-01-01-imx8mn-glmark2-36b01cd6-gpipecgoff`).

The control hung 3 times in 47655 `[loop]` frames, one in 15885; this image one in
14283. At the control's rate 4.5 hangs are expected in 71417 frames. 5 or fewer come
by chance with a probability of 70 % (rate taken as exact) or 69 % (the control's
own uncertainty allowed for). So nothing here says that the option makes the hang rarer
either. The series ended with the boot of the second hang; that boot had four.

## The boots

The lines are the image's own and the runner's verdict.

Boot 1 (`console.txt`), 1 hang in 23894 frames of the two `[loop]` scenes:

```
gc_power: rev6204 gating diagnosis: gpipe-cg-off on
glmark2: score 58: 60 scenes ran, 0 failed, 0 unsupported (60 list entries)
glmark2: 800x600, shown yes, GPU resets 1, GL errors recorded 0
glmark2: FAIL the GPU was reset 1 time(s): a recovered hang, not a clean run
board.sh x2 G1 rc=4 verdict=failed boot=kexec-dev DEV boot_verdict=complete result=record:APP resets=1 record=594b020f,00010002,00000000 back_after=679s (kexec-dev: a development run, never a row)
```

Boot 2 (`console-2.txt`), no hang in 24028 frames of the two `[loop]` scenes:

```
gc_power: rev6204 gating diagnosis: gpipe-cg-off on
glmark2: score 59: 60 scenes ran, 0 failed, 0 unsupported (60 list entries)
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0
glmark2: PASS
board.sh x2 G2 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:GLMARK2 resets=0 record=594b120e,fc3f003b,61f0003f back_after=654s unsupported=0 (kexec-dev: a development run, never a row)
```

Boot 3 (`console-3.txt`), 4 hangs in 23495 frames of the two `[loop]` scenes:

```
gc_power: rev6204 gating diagnosis: gpipe-cg-off on
glmark2: score 58: 60 scenes ran, 0 failed, 0 unsupported (60 list entries)
glmark2: 800x600, shown yes, GPU resets 4, GL errors recorded 0
glmark2: FAIL the GPU was reset 4 time(s): a recovered hang, not a clean run
board.sh x2 G3 rc=4 verdict=failed boot=kexec-dev DEV boot_verdict=complete result=record:APP resets=4 record=594b020f,00010002,00000000 back_after=679s (kexec-dev: a development run, never a row)
```

## The stall dumps

Entries count from 0; WAIT is the ring word of the idle WAIT, and "short" how many
words before it the front end stood.

| boot | entry | scene | fence | DMA_ADDRESS | WAIT / words short | busy units (IDLE_STATE) | MODULE_STATUS | POWER_CONTROLS | MODULE_CONTROLS | AXI_STATUS |
|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 16 | fragment-loop=false | 10038 | 0x8004f7b0 | 11780 / 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x002000f0 | 0x00140021 | 0x00430000 | 0x000000dd |
| 3 | 10 | fragment-loop=false | 6058 | 0x800521b0 | 14468 / 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x002000f0 | 0x00140021 | 0x00430000 | 0x000000d5 |
| 3 | 11 | fragment-uniform=false | 6878 | 0x80047350 | 3308 / 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x002000f0 | 0x00140021 | 0x00430000 | 0x000000d5 |
| 3 | 44 | fragment-uniform=false | 26165 | 0x80048730 | 4580 / 24 | `FE PE SH` (`0x7ffffff2`) | 0x002000f0 | 0x00140021 | 0x00430000 | 0x000000d5 |
| 3 | 53 | fragment-uniform=false | 31441 | 0x8004fbd0 | 12044 / 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x002000f0 | 0x00140021 | 0x00430000 | 0x000000d5 |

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
| boot 3, healthy | 0 then 0: constant | 0 then 0: constant | 2091842 then 2091842: constant |
| boot 1, hang at entry 16 | 0 then 0: constant | 0 then 0: constant | 2091846 then 2091846: constant |
| boot 3, hang at entry 10 | 0 then 0: constant | 0 then 0: constant | 2091854 then 2091854: constant |
| boot 3, hang at entry 11 | 0 then 0: constant | 0 then 0: constant | 2091850 then 2091850: constant |
| boot 3, hang at entry 44 | 0 then 0: constant | 0 then 0: constant | 2091858 then 2091858: constant |
| boot 3, hang at entry 53 | 0 then 0: constant | 0 then 0: constant | 2091850 then 2091850: constant |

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
  `CONFIG_YAKOGL_DRV_GPU_VIVANTE_COUNTER_CHECK=y`, `CONFIG_YAKOGL_IMX8MP_GC_GPIPE_CG_OFF=y` and
  `CONFIG_GLMARK2_ARGS` holding this, twenty times on one line:

```
-b function:fragment-steps=5:fragment-complexity=medium -b loop:vertex-steps=5:fragment-steps=5:fragment-loop=false -b loop:vertex-steps=5:fragment-steps=5:fragment-uniform=false
```

- The `.config` files of the two images differ in the GPIPE line only. A run takes
  611 s of the image's 900 s lifetime (`CONFIG_YAKOGL_BOARD_LIFETIME_S`).
- `zephyr.bin` 13579120 bytes, sha256
  `947a7c96325a4a2b769ec93a0f889876fc1ffdeeb7f1446c5daaef1733b3facf`.
- Each boot: `X2_KEEP_KEY=1 X2_STOP_CONTAINERS=1 BOARD_HOST=... BOARD_UART=...
  tools/board.sh x2 run <zephyr.bin> records/x2 <name>` (kexec-dev, development
  runs). No container was running. These are all the boots made of this image.

## Files

- `slice.txt`, `cases.tsv`: the slice. A value is the scene's first pass in boot
  1, as `tools/cts/slices.py cases` reads it. A scene with a recovered hang in any
  boot is a `Fail` without a value; the detail of those lines, over all boots, was
  written by hand; so was the `Fail` of
  `fragment-uniform=false`, which hung in boot 3 only (the tool reads boot 1). The score is boot 1's, of this list only.
- `console.txt`, `console-2.txt` and `console-3.txt`: the consoles, from the image's first line to
  U-Boot's `reset cause:`, without the runner's time column.
