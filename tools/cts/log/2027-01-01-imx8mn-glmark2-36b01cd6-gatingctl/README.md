<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: the short `[loop]` list at 36b01cd6, the control image (no clock-gating option): the GPU hung in 1 of 1 boot

Plan #598 item loop-hang-gating, issues #7 and #36745. Measured on the NXP
i.MX 8M Nano EVK (8MNANOD4-EVK, i.MX8MN, Vivante GC7000UL rev 0x6203) on
2027-01-01 (UTC). **This is not a whole glmark2 run**: three scenes of the
default 33, repeated ten times.

**Option: none.** `CONFIG_YAKOGL_IMX8MN_GC_GPIPE_CG_OFF` and
`CONFIG_YAKOGL_IMX8MN_GC_MODULE_CG_OFF` are both unset. It is the control of the
images with one option each: `...-36b01cd6-gpipecgoff` and
`...-36b01cd6-modulecgoff`, the same commit and scene list.

**Result: 3 hangs in 1 boot**, all in `[loop] fragment-loop=false`, over 28217
frames of the two `[loop]` scenes. So the hang of
`2027-01-01-imx8mn-glmark2-b4639cc2-loophang` is there at this commit too. The
control was to run until it hung, so there is no second boot.

## The boot

```
gc_power: rev6203 gating diagnosis: gpipe-cg-off off, module-cg-off off
glmark2: score 122: 30 scenes ran, 0 failed, 0 unsupported (30 list entries)
glmark2: 800x600, shown yes, GPU resets 3, GL errors recorded 0
glmark2: FAIL the GPU was reset 3 time(s): a recovered hang, not a clean run
yk-record: 594b020f 00000002 00000000 00000003
```

The runner's verdict line of this boot is not here: the machine that ran it was
replaced before the line was copied. The console is whole.

## The stall dumps

Entries count from 0; FE and WAIT are ring words: where the front end stood
(DMA_ADDRESS) and the ring's idle WAIT.

| boot | entry | scene | fence | FE / WAIT / words short | busy units (IDLE_STATE) | MODULE_STATUS | POWER_CONTROLS | MODULE_CONTROLS |
|---|---|---|---|---|---|---|---|---|
| 1 | 1 | fragment-loop=false | 2227 | 4340 / 4364 / 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0x00140021 | 0x00030080 |
| 1 | 13 | fragment-loop=false | 17238 | 140 / 164 / 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0x00140021 | 0x00030080 |
| 1 | 19 | fragment-loop=false | 24153 | 2252 / 2276 / 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0x00140021 | 0x00030080 |

POWER_CONTROLS bit 0 is set and MODULE_CONTROLS bit 22 is clear: clock gating is
on, as the driver has it by default. No MMU fault, no irq errors,
INTR_ACKNOWLEDGE 0, 2 events in flight in each.

## What ran, against what

- Commit `36b01cd6` (`36b01cd692166ad1bb860c787851da84dce9a39a`), on origin/main.
- Image: `west build -p always -b imx8m_nano_evk/mimx8mn6/a53
  driver/samples/zephyr/glmark2`, as `tools/cts/board-stage.sh imx8mn glmark2`
  builds it, with the scene list added. `GLMARK2_SRC` at upstream
  `22c527cb0556f3a1ac4445aaa52cc532760928d5`, Zephyr `af17c0c8aa2a`, Zephyr SDK
  1.0.1. Kconfig: `CONFIG_GLMARK2_SIZE="800x600"`,
  `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, `CONFIG_YAKOGL_VIVANTE_IMX8MN=y`, and
  `CONFIG_GLMARK2_ARGS` holding this, ten times on one line:

```
-b function:fragment-steps=5:fragment-complexity=medium -b loop:vertex-steps=5:fragment-steps=5:fragment-loop=false -b loop:vertex-steps=5:fragment-steps=5:fragment-uniform=false
```

- `zephyr.bin` 13550360 bytes, CRC-32 `5efe5d01` (U-Boot's `crc32` in the
  console). A second build of the commit on another machine gave the same CRC-32;
  its sha256 is
  `5abb0ea4d5e3abe4705b52f71ee81eb451c778ca0e4859cf4282abc4305ffcf6`, and
  `tools/imx8mn-image-preflight.py zephyr.elf` says PASS.

## The boot route

`tools/board.sh imx8mn stage`, then `IMX8MN_FROM=power tools/board.sh imx8mn run
--staged` and a power cycle. Never `arm`: no `/boot.scr`.

## Files

- `slice.txt`, `cases.tsv`: the slice. A value is the scene's first pass; a scene
  with a recovered hang is a `Fail` without a value. The score is of this list only.
- `console.txt`: the console, from U-Boot SPL of the power cycle to the jog image
  after the image's own reset, without the runner's time column and escape bytes.
