<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: the short `[loop]` list at 36b01cd6 with all module clock gating off: the GPU hung in 3 of 3 boots

Plan #598 item loop-hang-gating, issues #7 and #36745. Measured on the NXP
i.MX 8M Nano EVK (8MNANOD4-EVK, i.MX8MN, Vivante GC7000UL rev 0x6203) on
2027-01-01 (UTC). **This is not a whole glmark2 run**: three scenes of the
default 33, repeated ten times.

**Option: `CONFIG_YAKOGL_IMX8MN_GC_MODULE_CG_OFF=y`**, PM_POWER_CONTROLS (0x100)
bit 0 left clear, so no GPU module is clock-gated. The control without an option
is `...-36b01cd6-gatingctl`, the image with only GPIPE clock gating off
`...-36b01cd6-gpipecgoff`, the same commit and scene list.

**Result: 3 hangs in 3 boots, one in each.** All are in `[loop]
fragment-uniform=false`, over 85316 frames of the two `[loop]` scenes. The option
was in force: every dump reads POWER_CONTROLS `0x00140020`, bit 0 clear (the
control reads `0x00140021`), and MODULE_STATUS `0x00200000`, with none of the
module-clock-gated bits 0 to 7 set (the control reads `0x00200070`: PA, SE and RA
gated). So the GPU hangs with no module clock-gated, and module clock gating is
not needed for the hang.

## The boots

The lines are the image's own and the runner's verdict. Every boot printed
`gc_power: rev6203 gating diagnosis: gpipe-cg-off off, module-cg-off on`.

Boot 1 (`console.txt`), 1 hang in 28398 frames of the two `[loop]` scenes:

```
glmark2: 800x600, shown yes, GPU resets 1, GL errors recorded 0
glmark2: FAIL the GPU was reset 1 time(s): a recovered hang, not a clean run
board.sh imx8mn modcgM1 rc=4 verdict=failed boot=uboot-loady row boot_verdict=done result=record:APP resets=absent record=594b020f,00000002,00000000,00000001 back_after=349s
```

Boot 2 (`console-2.txt`), 1 hang in 28440 frames:

```
glmark2: 800x600, shown yes, GPU resets 1, GL errors recorded 0
glmark2: FAIL the GPU was reset 1 time(s): a recovered hang, not a clean run
board.sh imx8mn modcgM2 rc=4 verdict=failed boot=uboot-loady row boot_verdict=done result=record:APP resets=absent record=594b020f,00000002,00000000,00000001 back_after=349s
```

Boot 3 (`console-3.txt`), 1 hang in 28478 frames:

```
glmark2: 800x600, shown yes, GPU resets 1, GL errors recorded 0
glmark2: FAIL the GPU was reset 1 time(s): a recovered hang, not a clean run
board.sh imx8mn modcgM3 rc=4 verdict=failed boot=uboot-loady row boot_verdict=done result=record:APP resets=absent record=594b020f,00000002,00000000,00000001 back_after=350s
```

## The stall dumps

Entries count from 0; FE and WAIT are ring words: where the front end stood
(DMA_ADDRESS) and the ring's idle WAIT.

| boot | entry | scene | fence | FE / WAIT / words short | busy units (IDLE_STATE) | MODULE_STATUS | POWER_CONTROLS | MODULE_CONTROLS |
|---|---|---|---|---|---|---|---|---|
| 1 | 29 | fragment-uniform=false | 37397 | 13652 / 13676 / 24 | `FE PE SH` (`0x7ffffff2`) | 0x00200000 | 0x00140020 | 0x00030080 |
| 2 | 17 | fragment-uniform=false | 22367 | 13028 / 13052 / 24 | `FE PE SH` (`0x7ffffff2`) | 0x00200000 | 0x00140020 | 0x00030080 |
| 3 | 11 | fragment-uniform=false | 14869 | 13124 / 13148 / 24 | `FE PE SH` (`0x7ffffff2`) | 0x00200000 | 0x00140020 | 0x00030080 |

All three show `FE PE SH` busy, the rarer of the two sets with gating on. The
front end stands 24 words before the idle WAIT, as in the control. No MMU fault,
no irq errors, INTR_ACKNOWLEDGE 0, 2 events in flight in each.

## What ran, against what

- Commit `36b01cd6` (`36b01cd692166ad1bb860c787851da84dce9a39a`), on origin/main.
- Image: as the control's (its README has the build and the scene list), with
  `-DCONFIG_YAKOGL_IMX8MN_GC_MODULE_CG_OFF=y`; that line is the only difference
  between the two `.config` files.
- `zephyr.bin` 13550360 bytes, sha256
  `e29e81aebf48e643708f7689689f63cf7b452e6500cdc5a11bf8460e3dd86d80`, CRC-32
  `b9bc8e08`. `tools/imx8mn-image-preflight.py zephyr.elf`: PASS.

## The boot route

`tools/board.sh imx8mn stage` once (sent as 8894889 gzip bytes, sha256 read
back), then per boot `IMX8MN_FROM=power tools/board.sh imx8mn run --staged` and a
power cycle. Never `arm`: no `/boot.scr`. After the last boot `disarm` removed
`/yakogl`, and a power cycle with no keys sent started the jog image.

## Files

- `slice.txt`, `cases.tsv`: the slice. A value is the scene's first pass in boot
  1; a scene with a recovered hang in any boot is a `Fail` without a value. The
  score is boot 1's, of this list only.
- `console.txt`, `console-2.txt`, `console-3.txt`: the consoles, from U-Boot SPL
  of the power cycle to the jog image after the image's own reset, without the
  runner's time column and escape bytes.
