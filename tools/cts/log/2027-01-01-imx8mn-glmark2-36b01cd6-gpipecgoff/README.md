<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: the short `[loop]` list at 36b01cd6 with GPIPE clock gating off: the GPU hung in 3 of 6 boots

Plan #598 item loop-hang-gating, issues #7 and #36745. Measured on the NXP
i.MX 8M Nano EVK (8MNANOD4-EVK, i.MX8MN, Vivante GC7000UL rev 0x6203) on
2027-01-01 (UTC). **This is not a whole glmark2 run**: three scenes of the
default 33, repeated ten times.

**Option: `CONFIG_YAKOGL_IMX8MN_GC_GPIPE_CG_OFF=y`**, PM_MODULE_CONTROLS (0x104)
bit 22, "disable GPIPE clock gating". The control without an option is
`...-36b01cd6-gatingctl`, the image with all module clock gating off
`...-36b01cd6-modulecgoff`, the same commit and scene list.

**Result: 7 hangs in 6 boots; boots 1, 3 and 4 hung, boots 2, 5 and 6 were
clean.** All are in `[loop] fragment-uniform=false`, over 169842 frames of the
two `[loop]` scenes. The option was in force: every dump reads MODULE_CONTROLS
`0x00430080`, bit 22 set (the control reads `0x00030080`). So bit 22 alone does
not stop the hang.

## The boots

The lines are the image's own and the runner's verdict. Every boot printed
`gc_power: rev6203 gating diagnosis: gpipe-cg-off on, module-cg-off off`.

Boot 1 (`console.txt`), 1 hang in 28421 frames of the two `[loop]` scenes:

```
glmark2: 800x600, shown yes, GPU resets 1, GL errors recorded 0
glmark2: FAIL the GPU was reset 1 time(s): a recovered hang, not a clean run
board.sh imx8mn gpipeG1 rc=4 verdict=failed boot=uboot-loady row boot_verdict=done result=record:APP resets=absent record=594b020f,00000002,00000000,00000001 back_after=349s
```

Boot 2 (`console-2.txt`), no hang in 28680 frames:

```
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0
glmark2: PASS
board.sh imx8mn gpipeG2 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:GLMARK2 resets=absent record=594b120e,fc3f007d,6178003f,00258320 back_after=329s unsupported=0
```

Boot 3 (`console-3.txt`), 2 hangs in 28014 frames:

```
glmark2: 800x600, shown yes, GPU resets 2, GL errors recorded 0
glmark2: FAIL the GPU was reset 2 time(s): a recovered hang, not a clean run
board.sh imx8mn gpipeG3 rc=4 verdict=failed boot=uboot-loady row boot_verdict=done result=record:APP resets=absent record=594b020f,00000002,00000000,00000002 back_after=350s
```

Boot 4 (`console-4.txt`), 4 hangs in 27391 frames:

```
glmark2: 800x600, shown yes, GPU resets 4, GL errors recorded 0
glmark2: FAIL the GPU was reset 4 time(s): a recovered hang, not a clean run
board.sh imx8mn gpipeG4 rc=4 verdict=failed boot=uboot-loady row boot_verdict=done result=record:APP resets=absent record=594b020f,00000002,00000000,00000004 back_after=350s
```

Boot 5 (`console-5.txt`), no hang in 28676 frames:

```
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0
glmark2: PASS
board.sh imx8mn gpipeG5 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:GLMARK2 resets=absent record=594b120e,fc3f007d,6178003f,00258320 back_after=329s unsupported=0
```

Boot 6 (`console-6.txt`), no hang in 28660 frames:

```
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0
glmark2: PASS
board.sh imx8mn gpipeG6 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:GLMARK2 resets=absent record=594b120e,fc3f007d,6178003f,00258320 back_after=329s unsupported=0
```

Two more starts of this image between boots 4 and 5 are not counted, because the
machine that held their consoles was lost:

- One ran to its end without a hang (`GPU resets 0`, the runner's `rc=0
  verdict=done`).
- The other had no hang in 15763 `[loop]` frames when the session was cut off
  (`rc=5 verdict=no_reset`).

## The stall dumps

Entries count from 0; FE and WAIT are ring words: where the front end stood
(DMA_ADDRESS) and the ring's idle WAIT.

| boot | entry | scene | fence | FE / WAIT / words short | busy units (IDLE_STATE) | MODULE_STATUS | POWER_CONTROLS | MODULE_CONTROLS |
|---|---|---|---|---|---|---|---|---|
| 1 | 5 | fragment-uniform=false | 7291 | 11300 / 11324 / 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0x00140021 | 0x00430080 |
| 3 | 8 | fragment-uniform=false | 10253 | 548 / 572 / 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0x00140021 | 0x00430080 |
| 3 | 29 | fragment-uniform=false | 36332 | 3884 / 3908 / 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0x00140021 | 0x00430080 |
| 4 | 2 | fragment-uniform=false | 2581 | 12836 / 12860 / 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0x00140021 | 0x00430080 |
| 4 | 11 | fragment-uniform=false | 13993 | 11972 / 11996 / 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00200070 | 0x00140021 | 0x00430080 |
| 4 | 17 | fragment-uniform=false | 21667 | 4100 / 4124 / 24 | `FE PE SH` (`0x7ffffff2`) | 0x00200070 | 0x00140021 | 0x00430080 |
| 4 | 20 | fragment-uniform=false | 25044 | 15548 / 15572 / 24 | `FE PE SH` (`0x7ffffff2`) | 0x00200070 | 0x00140021 | 0x00430080 |

Apart from bit 22 these are the control's dumps: the front end 24 words before
the idle WAIT, the same MODULE_STATUS, the same two sets of busy units as in
`2027-01-01-imx8mn-glmark2-b4639cc2-loophang`. No MMU fault, no irq errors,
INTR_ACKNOWLEDGE 0, 2 events in flight in each.

## What ran, against what

- Commit `36b01cd6` (`36b01cd692166ad1bb860c787851da84dce9a39a`), on origin/main.
- Image: as the control's (its README has the build and the scene list), with
  `-DCONFIG_YAKOGL_IMX8MN_GC_GPIPE_CG_OFF=y`; that line is the only difference
  between the two `.config` files.
- `zephyr.bin` 13550360 bytes, sha256
  `5ec27531f6a6cad80c6d8c6a44391e7d2f25b902326ece3d6543cd4b3872e1a8`, CRC-32
  `ef6e0bb4`. `tools/imx8mn-image-preflight.py zephyr.elf`: PASS.

## The boot route

`tools/board.sh imx8mn stage` once, then per boot `IMX8MN_FROM=power
tools/board.sh imx8mn run --staged` and a power cycle. Never `arm`: no
`/boot.scr`.

## Files

- `slice.txt`, `cases.tsv`: the slice. A value is the scene's first pass in boot
  1; a scene with a recovered hang in any boot is a `Fail` without a value. The
  score is boot 1's, of this list only.
- `console.txt`, `console-2.txt` to `console-6.txt`: the consoles, from U-Boot
  SPL of the power cycle to the jog image after the image's own reset, without the
  runner's time column and escape bytes.
