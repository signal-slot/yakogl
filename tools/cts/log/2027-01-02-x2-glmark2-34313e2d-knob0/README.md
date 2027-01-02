<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Armadillo-X2: the `[loop]` GPU hang at 34313e2d with today's vertex-window words (hang knob mode 0, the control): 25 hangs in 2 boots

Plan #598 item vs-window-x2, issues #7 and #36745. **Measured on the
Armadillo-X2** (Atmark Techno AX2210, i.MX 8M Plus, Vivante GC7000UL rev
0x6204), which stands in for the Verdin iMX8M Plus (same SoC and GPU), on
2027-01-02 (host clock, UTC). **This is not a whole glmark2 run**: two forms of
one scene, 60 entries a boot. One of two images of one commit that differ in the
mode of the `[loop]` hang knob: `...-34313e2d-knob0` (the control) and
`...-34313e2d-knob4`.

**Mode 0: the stream unchanged**, as an image without the
knob draws: `VS_HALTI5_OUTPUT_COUNT` (0x870) and `VS_HALTI5_UNK008A0` (0x8A0) have our
own values, which are the i.MX 8M Plus's default at this commit.

## Result

S is the scene with `vertex-steps=1`, C with `vertex-steps=5`.

| mode | boots | S: hangs in frames | C: hangs in frames | both |
|---|---|---|---|---|
| 0, control | 2 | 21 in 54950 | 4 in 13865 | 25 in 68815 |
| 4 | 3 | 0 in 86463 | 0 in 21603 | 0 in 108066 |

At the control's rate (one hang in 2752 frames) mode 4 would have hung about 39 times.
The chance of none is about 9e-18 with that rate taken as exact (exp(-expected)), and
about 6e-11 when the rate's own uncertainty is allowed for: (68815 / 176881)^25, the
chance that all 25 hangs fall in the control's frames. Both take the hangs as
independent. The control's two boots differ, 17 and 8 hangs; at the rate of the lower
one alone, mode 4 would have hung about 25 times, and the chance of none is about 2e-11.
C alone, where mode 4's expected count is 6.2: 0.002 and 0.02.

**This supports mode 4 on the i.MX 8M Plus**, as the same pair of images did on the
i.MX 8M Nano (`2027-01-01-imx8mn-glmark2-81136ca8-knob0` and `-knob4`). Limits:

- Mode 4 changes two words at once; which of them matters is not shown.
- One scene in two forms on one board. Nothing here says that other scenes draw right.

## Frame rate: the same, but held at the display's

Passes without a hang, without each boot's first entry (it carries the start-up),
microseconds a frame, weighted by frames:

| scene | mode 0 | mode 4 |
|---|---|---|
| S | 16694.7 (77 passes, 16683 to 16710) | 16694.6 (144 passes, 16683 to 16710) |
| C | 16694.8 (19 passes, 16683 to 16708) | 16694.6 (33 passes, 16684 to 16708) |

Both images run at 60 frames a second in every such pass. **This does not compare the speed
of the draws**: the swap waits for the 60 Hz display in both, and the image prints no GPU
time ("gpu job times: absent"). It says only that neither image misses a refresh.
glmark2's scores differ (55 and 57 against 59, three times) because a hang costs the
control two seconds.

## The boots

Boot 1 (`console.txt`): hangs in frames: S 14 in 27068, C 3 in 6798.

```
glmark2: gc_debug_set_loop_hang(0) in force: the stream unchanged (a measurement, not a score)
glmark2: score 55: 60 scenes ran, 0 failed, 0 unsupported (60 list entries)
glmark2: 800x600, shown yes, GPU resets 17, GL errors recorded 0
glmark2: FAIL the GPU was reset 17 time(s): a recovered hang, not a clean run
board.sh x2 m0-b1 rc=4 verdict=failed boot=kexec-dev DEV boot_verdict=complete result=record:APP resets=17 record=594b020f,00010002,00000000 back_after=681s (kexec-dev: a development run, never a row)
```

Boot 2 (`console-2.txt`): hangs in frames: S 7 in 27882, C 1 in 7067.

```
glmark2: gc_debug_set_loop_hang(0) in force: the stream unchanged (a measurement, not a score)
glmark2: score 57: 60 scenes ran, 0 failed, 0 unsupported (60 list entries)
glmark2: 800x600, shown yes, GPU resets 8, GL errors recorded 0
glmark2: FAIL the GPU was reset 8 time(s): a recovered hang, not a clean run
board.sh x2 m0-b2 rc=4 verdict=failed boot=kexec-dev DEV boot_verdict=complete result=record:APP resets=8 record=594b020f,00010002,00000000 back_after=680s (kexec-dev: a development run, never a row)
```

## The stall dumps

Entries count from 0; WAIT is the ring word of the idle WAIT, and "short" how many words
before it the front end stood.

| boot | entry | scene | fence | DMA_ADDRESS | words short | busy units (IDLE_STATE) | AXI_STATUS |
|---|---|---|---|---|---|---|---|
| 1 | 0 | C | 112 | 0x80046a00 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x000000d1 |
| 1 | 2 | S | 1158 | 0x8004c810 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x000000d1 |
| 1 | 3 | S | 1551 | 0x8004d300 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x000000d1 |
| 1 | 9 | S | 5311 | 0x8004c2d0 | 24 | `FE PE SH` (`0x7ffffff2`) | 0x000000d1 |
| 1 | 11 | S | 6166 | 0x80048070 | 24 | `FE PE SH` (`0x7ffffff2`) | 0x000000d1 |
| 1 | 17 | S | 10129 | 0x80050ef0 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x000000d1 |
| 1 | 19 | S | 10862 | 0x800452b0 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x000000d1 |
| 1 | 19 | S | 10984 | 0x80046d60 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x000000d1 |
| 1 | 32 | S | 18306 | 0x8004fbd0 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x000000d1 |
| 1 | 34 | S | 19678 | 0x80044290 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x000000d1 |
| 1 | 36 | S | 20419 | 0x800455b0 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x000000d1 |
| 1 | 37 | C | 20889 | 0x8004efe0 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x000000d1 |
| 1 | 39 | S | 21967 | 0x8004d410 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x000000d1 |
| 1 | 46 | S | 26029 | 0x80053410 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x000000d1 |
| 1 | 51 | S | 28888 | 0x800470b0 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x000000d1 |
| 1 | 54 | S | 30966 | 0x80044b90 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x000000d1 |
| 1 | 56 | C | 31634 | 0x80053a20 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x000000d1 |
| 2 | 3 | S | 1816 | 0x8004e970 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x000000d1 |
| 2 | 23 | S | 13781 | 0x8004cab0 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x000000d1 |
| 2 | 29 | S | 17511 | 0x8004b790 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x000000d1 |
| 2 | 43 | C | 25782 | 0x80046030 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x000000d1 |
| 2 | 45 | S | 26497 | 0x80044bf0 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x000000d1 |
| 2 | 45 | S | 26728 | 0x80049640 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x000000d1 |
| 2 | 46 | S | 26829 | 0x80046580 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x000000d1 |
| 2 | 48 | S | 28017 | 0x8004fd50 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x000000d1 |

Each: fence timeout, no MMU fault, irq errors 0, MODULE_STATUS 0x002000f0. The same
picture as in `2027-01-01-x2-glmark2-0f58fdfb-gpipectl`: the same hang. The dumps'
shader and pixel-engine progress counters do not count on this GPU (that slice's
README.md), so nothing is drawn from the counter lines.

## What ran, against what

- Commit `34313e2d` (`34313e2d3c8c310b3c649a668d6ed5b862d3fc47`), on origin/main (its tip when the
  session's workspace was made).
- Image: `west build -p always -b armadillo_x2/mimx8ml8/a53
  driver/samples/zephyr/glmark2`, the arguments of `tools/cts/board-stage.sh x2 common`
  (`CONFIG_GC_BOARD_WDOG_SELF_ARM=y`) and
  `CONFIG_YAKOGL_DRV_GPU_VIVANTE_COUNTER_CHECK=y`,
  `CONFIG_GLMARK2_GC_LOOP_HANG_MODE_0=y`, `CONFIG_GLMARK2_SIZE="800x600"` and
  `CONFIG_GLMARK2_ARGS` holding the list (3599 bytes, found whole in `zephyr.bin`).
  The two images' `.config` files differ in the mode line alone. `GLMARK2_SRC` at
  upstream `22c527cb0556f3a1ac4445aaa52cc532760928d5`, Zephyr `af17c0c8aa2a`,
  Zephyr SDK 1.0.1.
- `zephyr.bin` 13611592 bytes, sha256
  `427af2d4c81339b536191f3832ba87c227037b60d74d16a73237b2251ed7ed47`.
- Each boot: `X2_KEEP_KEY=1 X2_STOP_CONTAINERS=1 X2_TOOLS=... BOARD_HOST=...
  BOARD_UART=... tools/board.sh x2 run <zephyr.bin> records/x2 <name>` (kexec-dev,
  development runs). No container was running.

The list is 60 entries in 12 rounds of 5, the one of the i.MX 8M Nano's session. Each
round is four S and one C; C is at place `round mod 5`, both counted from 0. Both
scenes are `-b loop:fragment-steps=5:fragment-loop=false`; S adds `:vertex-steps=1`
(one pass of the vertex loop), C adds `:vertex-steps=5`.

The order of the session's boots was mode 0, 4, 0, 4, 4. It was fixed before the first
one: two of each, and a third of mode 4 only if its first two were clean. These are all
the boots made of the two images. After the last the board was on its Linux.

## Files

- `slice.txt`, `cases.tsv`: the slice. `cases.tsv` is written by
  `tools/cts/slices.py cases`: a value is the scene's first pass in boot 1, a scene
  with a recovered hang in any boot is a `Fail` without a value. The score is boot 1's,
  of this list only.
- `console*.txt`: the consoles, one a boot, from the image's first line to U-Boot's
  `reset cause:`, without the runner's time column.
