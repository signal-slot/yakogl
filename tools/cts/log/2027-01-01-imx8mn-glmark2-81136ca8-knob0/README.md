<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: the `[loop]` GPU hang at 81136ca8, hang knob mode 0 (the control): 26 hangs in 2 boots

Plan #598 item hang-knobs-session, issues #7 and #36745. Measured on the NXP
i.MX 8M Nano EVK (8MNANOD4-EVK, i.MX8MN, Vivante GC7000UL rev 0x6203) on
2027-01-01 and 2027-01-02 (UTC). **This is not a whole glmark2 run**: two forms of
one scene, 60 entries a boot. One of two images of one commit that differ in the
mode of the `[loop]` hang knob: `...-81136ca8-knob0` (the control) and
`...-81136ca8-knob4`.

**Mode 0: the draw stream as it is today.**

**Result: 26 hangs in 130992 frames of S**, one in about 5000, and none in 34350
frames of C. The comparison with mode 4 is in the README of `...-knob4`.

C's 0 says little: at the one hang in about 21000 frames that
`2027-01-01-imx8mn-glmark2-a74637cb-looparms` saw for C, 1.6 were expected here.

**The place in the list.** That slice always ran its arms in one order, so it could
not tell the program's effect from the place's. Here the order changes. Hangs of S by
the number of entries since the last C, over both boots:

| entries since the last C | 1 | 2 | 3 | 4 | 5 |
|---|---|---|---|---|---|
| hangs | 6 | 4 | 3 | 6 | 7 |
| passes of S | 20 | 20 | 20 | 18 | 18 |

S hangs at every distance, so S does not need one certain scene before it. The
counts are too small to rule out a weak effect of the place.

## The boots

Boot 1 (`console.txt`): hangs in frames: S 16 in 64663, C 0 in 17178. Entry and fence of each hang, all S: 1 (1903), 7 (10957), 9 (12862), 10 (14620), 15 (20699), 15 (21273), 19 (26858), 22 (30058), 29 (39805), 30 (41681), 36 (49403), 38 (51929), 44 (60972), 47 (65195), 48 (65674), 57 (78309).

```
glmark2: gc_debug_set_loop_hang(0) in force: the stream unchanged (a measurement, not a score)
glmark2: score 134: 60 scenes ran, 0 failed, 0 unsupported (60 list entries)
glmark2: 800x600, shown yes, GPU resets 16, GL errors recorded 0
board.sh imx8mn mode0-B1-t1 rc=4 verdict=failed boot=uboot-loady row boot_verdict=done result=record:APP resets=absent record=594b020f,00000002,00000000,00000010 back_after=658s
```

Boot 2 (`console-2.txt`): hangs in frames: S 10 in 66329, C 0 in 17172. Entry and fence of each hang, all S: 4 (6271), 4 (6638), 11 (16470), 17 (24121), 17 (24448), 20 (28537), 27 (38287), 36 (50995), 39 (54291), 58 (81442).

```
glmark2: gc_debug_set_loop_hang(0) in force: the stream unchanged (a measurement, not a score)
glmark2: score 138: 60 scenes ran, 0 failed, 0 unsupported (60 list entries)
glmark2: 800x600, shown yes, GPU resets 10, GL errors recorded 0
board.sh imx8mn mode0-B2-t1 rc=4 verdict=failed boot=uboot-loady row boot_verdict=done result=record:APP resets=absent record=594b020f,00000002,00000000,0000000a back_after=657s
```

## The stall dumps

All 26 are the dump of the earlier slices: the front end 24 words before the ring's
idle WAIT, MODULE_STATUS 0x00200070, POWER_CONTROLS 0x00140021, MODULE_CONTROLS
0x00030080, PULSE_EATER 0x015d0880, no MMU fault. 24 have `FE PE SH PA SE RA` busy
(IDLE_STATE 0x7fffff82), two `FE PE SH` (0x7ffffff2; boot 1, fences 12862 and 65195).
Both shader instruction counters read 0 on this GPU when it is healthy too, so they
say nothing about the hang.

## What ran, against what

- Commit `81136ca8` (`81136ca8ff7ea05f151082e96c759f64b82aaba5`), origin/main's tip
  when the images were built.
- Image: `west build -p always -b imx8m_nano_evk/mimx8mn6/a53
  driver/samples/zephyr/glmark2`, with the arguments of `tools/cts/board-stage.sh
  imx8mn glmark2` and `CONFIG_YAKOGL_DRV_GPU_VIVANTE_COUNTER_CHECK=y`,
  `CONFIG_GLMARK2_GC_LOOP_HANG_MODE_0=y`, `CONFIG_GLMARK2_SIZE="800x600"` and
  `CONFIG_GLMARK2_ARGS` holding the list (3599 bytes, found whole in `zephyr.bin`).
  The two images' `.config` files differ in the mode line alone. `GLMARK2_SRC` at
  upstream `22c527cb0556f3a1ac4445aaa52cc532760928d5`, Zephyr `af17c0c8aa2a`,
  Zephyr SDK 1.0.1.
- `zephyr.bin` 13566448 bytes, CRC-32 `bc5885d1`, sha256
  `432e1a1848be3e2250e84c134363db87a7d1801d25a091b9e3ffd573cc13a9be`.
  `tools/imx8mn-image-preflight.py zephyr.elf`: PASS.

The list is 60 entries in 12 rounds of 5. Each round is four S and one C; C is at
place `round mod 5`, both counted from 0. Both scenes are
`-b loop:fragment-steps=5:fragment-loop=false` and the same vertex program; S adds
`:vertex-steps=1` (one pass of the loop), C adds `:vertex-steps=5`.

## The boot route

`tools/board.sh imx8mn stage`, then `IMX8MN_FROM=power tools/board.sh imx8mn run
--staged` and a power cycle; `disarm` before the next image and after the last.
Never `arm`: no `/boot.scr`. The order of the session's boots was mode 0, 4, 0, 4,
4; the third boot of mode 4 used the image staged for the second. The number of boots was
fixed before the first one: two of each, and a third of mode 4 only if its first two
were clean. Every start of an image worked at the first power cycle. Afterwards
`/yakogl` and `/boot.scr` were absent and the Jog Display started by itself after a
reboot.

## Files

- `slice.txt`, `cases.tsv`: the slice. `cases.tsv` is written by
  `tools/cts/slices.py cases`: a value is the scene's first pass in boot 1, a scene
  with a recovered hang in any boot is a `Fail` without a value. The score is boot
  1's, of this list only.
- `console*.txt`: the consoles, one a boot, from U-Boot SPL of the power cycle to the
  jog image after the image's own reset, without the runner's time column and escape
  bytes.
