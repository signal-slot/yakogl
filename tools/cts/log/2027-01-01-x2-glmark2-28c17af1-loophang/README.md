<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2: glmark2-es2, the short list that hangs the i.MX 8M Nano, at 28c17af1: the GPU hung in 3 of 3 boots

Plan #598 item x2-loop-hang, issues #7 and #36745. **Measured on the
Armadillo-X2** (Atmark Techno AX2210, i.MX 8M Plus, Vivante GC7000UL rev
0x6204), which stands in for the Verdin iMX8M Plus (same SoC and GPU), on
2027-01-01 (host clock, UTC). **This is not a whole glmark2 run**: three scenes
of the default 33, repeated ten times, the list of
`2027-01-01-imx8mn-glmark2-b4639cc2-loophang` (the i.MX 8M Nano, rev 0x6203).

**Result: 3 hangs in 3 boots, one in each.** All are in the two `[loop]`
scenes, 1 in `fragment-loop=false` and 2 in `fragment-uniform=false`, over 35649
frames of the two; none in `[function]` (18027 frames). The driver reset the GPU
each time and the list ran on to its end. So the hang is not the i.MX 8M Nano's
alone.

## The boots

The lines are the image's own and the runner's verdict.

Boot 1 (`console.txt`), 1 hang in 11883 frames of the two `[loop]` scenes, in `fragment-uniform=false`:

```
glmark2: score 58: 30 scenes ran, 0 failed, 0 unsupported (30 list entries)
glmark2: 800x600, shown yes, GPU resets 1, GL errors recorded 0
glmark2: FAIL the GPU was reset 1 time(s): a recovered hang, not a clean run
board.sh x2 loop1 rc=4 verdict=failed boot=kexec-dev DEV boot_verdict=complete result=record:APP resets=1 record=594b020f,00010002,00000000 back_after=374s (kexec-dev: a development run, never a row)
```

Boot 2 (`console-2.txt`), 1 hang in 11883 frames of the two `[loop]` scenes, in `fragment-loop=false`:

```
glmark2: score 58: 30 scenes ran, 0 failed, 0 unsupported (30 list entries)
glmark2: 800x600, shown yes, GPU resets 1, GL errors recorded 0
glmark2: FAIL the GPU was reset 1 time(s): a recovered hang, not a clean run
board.sh x2 loop2 rc=4 verdict=failed boot=kexec-dev DEV boot_verdict=complete result=record:APP resets=1 record=594b020f,00010002,00000000 back_after=375s (kexec-dev: a development run, never a row)
```

Boot 3 (`console-3.txt`), 1 hang in 11883 frames of the two `[loop]` scenes, in `fragment-uniform=false`:

```
glmark2: score 58: 30 scenes ran, 0 failed, 0 unsupported (30 list entries)
glmark2: 800x600, shown yes, GPU resets 1, GL errors recorded 0
glmark2: FAIL the GPU was reset 1 time(s): a recovered hang, not a clean run
board.sh x2 loop3 rc=4 verdict=failed boot=kexec-dev DEV boot_verdict=complete result=record:APP resets=1 record=594b020f,00010002,00000000 back_after=371s (kexec-dev: a development run, never a row)
```

## The stall dumps

The whole dumps are in the consoles. Entries count from 0; FE and WAIT are ring
words: where the front end stood (DMA_ADDRESS) and the ring's idle WAIT.

| boot | entry | scene | fence | DMA_ADDRESS | FE / WAIT / words short | busy units (IDLE_STATE) | MODULE_STATUS | POWER_CONTROLS | AXI_STATUS |
|---|---|---|---|---|---|---|---|---|---|
| 1 | 20 | fragment-uniform=false | 12449 | 0x800480d0 | 4148 / 4172 / 24 | `FE PE SH` (`0x7ffffff2`) | 0x002000f0 | 0x00140021 | 0x000000d1 |
| 2 | 10 | fragment-loop=false | 6100 | 0x80053170 | 15452 / 15476 / 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x002000f0 | 0x00140021 | 0x000000dd |
| 3 | 29 | fragment-uniform=false | 17535 | 0x8004f5d0 | 11636 / 11660 / 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x002000f0 | 0x00140021 | 0x000000d5 |

Against the 17 dumps in the i.MX 8M Nano's glmark2 slices:

| | Armadillo-X2 (rev 0x6204) | i.MX 8M Nano (rev 0x6203) |
|---|---|---|
| front end | 24 words before the idle WAIT, after the fence's EVENT | the same |
| DMA_LOW / DMA_HIGH | `0x08010e01` / `0x00000040` | `0x08010e01` / `0x00000040` or `0x00000041` |
| busy units | the two sets above | the same two sets |
| POWER_CONTROLS | `0x00140021` | the same |
| MODULE_STATUS | `0x002000f0` | `0x00200070` |
| DMA_DEBUG_STATE | `0x00000005` | `0x00000905` |
| AXI_STATUS | `0x000000d1`, `0x000000dd`, `0x000000d5` | `0x000000c4` (15), `0x000000e4` (2) |
| MMU fault, irq errors, INTR_ACKNOWLEDGE, GIC pending | none, 0, 0, 0 | the same |
| events in flight | 2 | 2 |

MODULE_STATUS differs in bit 7, TX clock gated (`state_hi.xml.h`): the driver
turns TX gating off on rev 0x6203 and not on 0x6204 (`clock_gate_workaround` in
`driver/rust/src/gpu/vivante/hw.rs`). So the hang comes with TX gating on and
off. Bits 4 to 6 say PA, SE and RA are gated; in boots 2 and 3 IDLE_STATE
says the same units are busy, in boot 1 it does not. The console's
`NOTHING PENDING` line comes from the driver's write position and does not say
that the front end took everything.

## What is not the same as on the i.MX 8M Nano

- The frames are paced. This image shows the 800x600 window by a copy into one
  1920x1080 screen buffer and waits for the panel: 60 frames a second, 16.7 ms a
  frame, where the Nano's image ran the `[loop]` scenes at 7.0 ms. The one GPU wait
  a scene reports is about 4.2 ms, so the GPU is idle for most of each frame.
- So a boot has fewer `[loop]` frames (11883 against about 28000). Per frame the
  counts are close: 3 hangs in 35649 here, 15 in 168190 in the two Nano
  `loophang` slices. Three hangs are too few to call the rates equal.
- The GPU core clock is 800 MHz here, 600 MHz on the Nano.
- The commit is later (28c17af1, not b4639cc2). Nothing under
  `driver/rust/src/gpu/vivante` differs between the two.

This run does not test the PM_MODULE_CONTROLS bit 22 that galcore sets on both
revisions; the driver sets it on neither.

## What ran

- Commit `28c17af1` (`28c17af157c20127237c032ebb7df84b614050d4`), on origin/main.
- Image: the glmark2 image of `tools/cts/board-stage.sh x2 common` with the size
  and the scene list added (`west build -p always -b armadillo_x2/mimx8ml8/a53
  driver/samples/zephyr/glmark2`, `GLMARK2_SRC` at upstream
  `22c527cb0556f3a1ac4445aaa52cc532760928d5`), Zephyr `af17c0c8aa2a`, Zephyr SDK
  1.0.1. Kconfig: `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`,
  `CONFIG_GLMARK2_SIZE="800x600"` (the X2 drew at it) and `CONFIG_GLMARK2_ARGS`
  holding this, ten times:

```
-b function:fragment-steps=5:fragment-complexity=medium -b loop:vertex-steps=5:fragment-steps=5:fragment-loop=false -b loop:vertex-steps=5:fragment-steps=5:fragment-uniform=false
```

- `zephyr.bin` 13579120 bytes, sha256
  `df39c4eeb469619572ad3247637c172c0d257171f63199976f185d2d002fa3fd`.
- Each boot: `X2_KEEP_KEY=1 X2_STOP_CONTAINERS=1 BOARD_HOST=... BOARD_UART=...
  tools/board.sh x2 run <zephyr.bin> records/x2 <name>` (kexec-dev, development
  runs). No container was running. These three are all the boots made.

## Files

- `slice.txt`, `cases.tsv`: the slice. The tool lists a repeated scene once, so a
  value is the scene's first pass in boot 1. It does not see a hang in a later
  pass; the `[loop]` lines were set to `Fail` by hand, over all three boots. The
  score is boot 1's, of this list only.
- `console.txt`, `console-2.txt`, `console-3.txt`: the consoles of the three
  boots, from the image's first line to U-Boot's `reset cause:`, without the
  runner's time column.
