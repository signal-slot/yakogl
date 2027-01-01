<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: four `[loop]` vertex programs at a74637cb: the GPU hung only in the two whose vertex shader has the loop

Plan #598 item loop-hang-arms, issues #7 and #36745. Measured on the NXP
i.MX 8M Nano EVK (8MNANOD4-EVK, i.MX8MN, Vivante GC7000UL rev 0x6203) on
2027-01-01 (UTC). **This is not a whole glmark2 run**: four forms of one scene,
in turn, 15 times a boot, in 4 boots. The number of boots was fixed before the
first one. Clock gating is the driver's default (both diagnosis options off).

## The arms

Every arm is `loop:fragment-steps=5:fragment-loop=false`; the fragment shader is
the same in all four (16 instructions, no branch). Each adds:

| arm | adds | vertex program | run per vertex |
|---|---|---|---|
| C, control | `vertex-steps=5` | 23 instructions, 6 of them branches | 67 instructions, 23 branches |
| S, the same program, one pass | `vertex-steps=1` | C's, word for word; only the uniform `VertexLoops` differs | 27 instructions, 7 branches |
| N, no branch, short | `vertex-steps=5:vertex-loop=false` | 19 instructions, no branch | 19, 0 |
| L, no branch, C's length | `vertex-steps=29:vertex-loop=false` | 67 instructions, no branch | 67, 0 |

The programs were compiled on the host with the crate's `vivante-imx8mn` profile
from the shader texts that glmark2 passed to `glShaderSource` in the host harness
(`tools/hostharness/glmark2/run.sh`). The run-time counts are read from the
listing; branches are included in the instruction counts.

## Result

| arm | frames | hangs | expected at C's rate | chance of 0 at C's rate | chance of 0 at the rate of C and S together |
|---|---|---|---|---|---|
| C | 84786 | 4 | | | |
| S | 81448 | 18 | 3.8 | | |
| N | 87273 | 0 | 4.1 | 0.016 (0.059) | 0.00009 |
| L | 85896 | 0 | 4.1 | 0.017 (0.061) | 0.0001 |

The chance of 0 is exp(-expected), which takes C's rate as exact. In brackets and
in the last column it is (frames of the hanging arms / frames of both)^hangs,
which allows for the few hangs the rate comes from. For N and L together it is
0.012 against C alone, 0.00000015 against C and S together.

- The loop's program hung 22 times in 166234 frames, the programs without a
  branch never in 173169. This supports H1, the branches or
  the loop, within the limit below.
- L runs as many instructions per vertex as C and did not hang, and S, with 27
  instead of 67, hung more often than C (18 to 4; 0.002 by chance). This speaks
  against H2, a long vertex stage with a short fragment stage.
- More branches per vertex did not mean more hangs: S runs 7, C 23.

**What this does not settle.** The order was always C, S, N, L, so each arm had the
same place in the list and the same arm before it; an effect of the place cannot be
told from one of the program. Such an effect is possible: in
`2027-01-01-imx8mn-glmark2-36b01cd6-gpipecgoff` two `[loop]` scenes with C's vertex
program took turns, and one hung 7 times in 83821 frames, the other never in 86021.
So a clean arm, and the 18 to 4 between S and C, are weaker evidence than the
numbers alone say. A list with the order changed from round to round would settle
it. Which part of the loop matters (a branch, the guard counter, the exit) is not
shown either.

**When in a pass.** Not at the start: one hang came 0.1 s after the scene's setup
line, the others 1.2 s to 9.1 s after it (the 2 s timeout taken off). The scene turns
its grid by 36 degrees a second. All 18 hangs of S came at 68 to 147 degrees modulo
180, C's four at 5, 43, 85 and 148. This was seen afterwards, not looked for, and the
angles are from the console's times, good to a few degrees.

## The boots

Boot 1 (`console.txt`): C 0 in 21473, S 2 in 21169, N 0 in 21820, L 0 in 21477 (hangs in frames).

```
glmark2: 800x600, shown yes, GPU resets 2, GL errors recorded 0
glmark2: FAIL the GPU was reset 2 time(s): a recovered hang, not a clean run
board.sh imx8mn armsB1 rc=4 verdict=failed boot=uboot-loady row boot_verdict=done result=record:APP resets=absent record=594b020f,00000002,00000000,00000002 back_after=656s
```

Boot 2 (`console-2.txt`): C 0 in 21465, S 6 in 19787, N 0 in 21812, L 0 in 21466 (hangs in frames).

```
glmark2: 800x600, shown yes, GPU resets 6, GL errors recorded 0
glmark2: FAIL the GPU was reset 6 time(s): a recovered hang, not a clean run
board.sh imx8mn armsB2 rc=4 verdict=failed boot=uboot-loady row boot_verdict=done result=record:APP resets=absent record=594b020f,00000002,00000000,00000006 back_after=657s
```

Boot 3 (`console-3.txt`): C 1 in 21149, S 3 in 20723, N 0 in 21821, L 0 in 21477 (hangs in frames).

```
glmark2: 800x600, shown yes, GPU resets 4, GL errors recorded 0
glmark2: FAIL the GPU was reset 4 time(s): a recovered hang, not a clean run
board.sh imx8mn armsB3 rc=4 verdict=failed boot=uboot-loady row boot_verdict=done result=record:APP resets=absent record=594b020f,00000002,00000000,00000004 back_after=656s
```

Boot 4 (`console-4.txt`): C 3 in 20699, S 7 in 19769, N 0 in 21820, L 0 in 21476 (hangs in frames).

```
glmark2: 800x600, shown yes, GPU resets 10, GL errors recorded 0
glmark2: FAIL the GPU was reset 10 time(s): a recovered hang, not a clean run
board.sh imx8mn armsB4 rc=4 verdict=failed boot=uboot-loady row boot_verdict=done result=record:APP resets=absent record=594b020f,00000002,00000000,0000000a back_after=659s
```

## The counters

On the healthy GPU (the image's `I: counter` lines, once a boot, reads 30 submits
apart):

| boot | vertex shader instructions | pixel shader instructions | pixels drawn |
|---|---|---|---|
| 1 | 0, 0: constant | 0, 0: constant | 2091846, 2091842: rising |
| 2 | 0, 0: constant | 0, 0: constant | 2267, 2091842: rising |
| 3 | 0, 0: constant | 0, 0: constant | 59645, 2091842: rising |
| 4 | 0, 0: constant | 0, 0: constant | 198769, 2091842: rising |

Both shader counters read 0 and `constant` on a GPU that draws. **So their
`constant` in the dumps below says nothing** about which shader stage is stuck.
Only `pixels drawn` moves on the healthy GPU. It is not a running total: it starts
again and ends near 2091850. In every dump it is `constant` over 5 ms, at such an
end value: the pixel engine was not drawing then. Whether the value belongs to the
hung job or to the one before it is not known.

## The stall dumps

Entries count from 0. "words short" is how far before the ring's idle WAIT the
front end stood. The counters are the dump's two reads, 5 ms apart.

| boot | entry | arm | fence | words short | busy units (IDLE_STATE) | MODULE_STATUS | vertex shader instructions | pixel shader instructions | pixels drawn |
|---|---|---|---|---|---|---|---|---|---|
| 1 | 21 | S | 31524 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091866, 2091866: constant |
| 1 | 29 | S | 42026 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091846, 2091846: constant |
| 2 | 5 | S | 8428 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091870, 2091870: constant |
| 2 | 9 | S | 13868 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091846, 2091846: constant |
| 2 | 13 | S | 18641 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091870, 2091870: constant |
| 2 | 29 | S | 41218 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091846, 2091846: constant |
| 2 | 33 | S | 46729 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091870, 2091870: constant |
| 2 | 53 | S | 75227 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091862, 2091862: constant |
| 3 | 5 | S | 7525 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091846, 2091846: constant |
| 3 | 33 | S | 48226 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091866, 2091866: constant |
| 3 | 37 | S | 53802 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091850, 2091850: constant |
| 3 | 40 | C | 56840 | 24 | `FE PE SH` (`0x7ffffff2`) | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091858, 2091858: constant |
| 4 | 17 | S | 25586 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091870, 2091870: constant |
| 4 | 21 | S | 31155 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091858, 2091858: constant |
| 4 | 24 | C | 35336 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091862, 2091862: constant |
| 4 | 29 | S | 42231 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091866, 2091866: constant |
| 4 | 37 | S | 53490 | 24 | `FE PE SH` (`0x7ffffff2`) | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091862, 2091862: constant |
| 4 | 40 | C | 56392 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091842, 2091842: constant |
| 4 | 41 | S | 57973 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091846, 2091846: constant |
| 4 | 41 | S | 58330 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091866, 2091866: constant |
| 4 | 45 | S | 63949 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091858, 2091858: constant |
| 4 | 48 | C | 67138 | 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091842, 2091842: constant |

All have POWER_CONTROLS 0x00140021 and MODULE_CONTROLS 0x00030080, no MMU fault, no
irq errors, INTR_ACKNOWLEDGE 0: the dumps of the earlier slices.

## What ran, against what

- Commit `a74637cb` (`a74637cb41fcfa23a0cc69acda9a3f5d8b28ed12`), on origin/main.
- Image: `west build -p always -b imx8m_nano_evk/mimx8mn6/a53
  driver/samples/zephyr/glmark2`, as `tools/cts/board-stage.sh imx8mn glmark2`
  builds it, with `CONFIG_YAKOGL_DRV_GPU_VIVANTE_COUNTER_CHECK=y`,
  `CONFIG_GLMARK2_SIZE="800x600"` and `CONFIG_GLMARK2_ARGS` holding this, 15 times
  on one line (4154 bytes, found whole in `zephyr.bin`). `GLMARK2_SRC` at upstream
  `22c527cb0556f3a1ac4445aaa52cc532760928d5`, Zephyr `af17c0c8aa2a`, Zephyr SDK
  1.0.1.

```
-b loop:fragment-steps=5:fragment-loop=false:vertex-steps=5 -b loop:fragment-steps=5:fragment-loop=false:vertex-steps=1 -b loop:fragment-steps=5:fragment-loop=false:vertex-steps=5:vertex-loop=false -b loop:fragment-steps=5:fragment-loop=false:vertex-steps=29:vertex-loop=false
```

- `zephyr.bin` 13554456 bytes, CRC-32 `d25835f5`, sha256
  `754674346a8918e294b0da28f363dc29cb6b8c300dd72c984f3cd07c4b0092e0`.
  `tools/imx8mn-image-preflight.py zephyr.elf`: PASS.

## The boot route

`tools/board.sh imx8mn stage` once, then per boot `IMX8MN_FROM=power
tools/board.sh imx8mn run --staged` and a power cycle, then `disarm`. Never `arm`:
no `/boot.scr`. Afterwards `/yakogl` and `/boot.scr` were absent and the jog image
started by itself after a reboot.

## Files

- `slice.txt`, `cases.tsv`: the slice. A value is the scene's first pass in boot 1;
  a scene with a recovered hang in any boot is a `Fail` without a value. The score
  is boot 1's, of this list only.
- `console.txt`, `console-2.txt` to `console-4.txt`: the consoles, from U-Boot SPL
  of the power cycle to the jog image after the image's own reset, without the
  runner's time column and escape bytes.
