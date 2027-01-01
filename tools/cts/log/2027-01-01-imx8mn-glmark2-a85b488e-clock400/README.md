<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: the `[loop]` GPU hang at a85b488e with the GPU at 400 MHz: 12 hangs in 1 boot

Plan #598 item loop-hang-init-clock, issues #7 and #36745. Measured on the NXP
i.MX 8M Nano EVK (8MNANOD4-EVK, i.MX8MN, Vivante GC7000UL rev 0x6203) on
2027-01-01 (UTC). **This is not a whole glmark2 run**: two forms of one scene, in
turn, 15 times a boot. One of three images of one commit whose `.config` files
differ in one option line: `...-a85b488e-initctl` (no option),
`...-a85b488e-initgalcore` and `...-a85b488e-clock400`.

**Option: `CONFIG_YAKOGL_IMX8MN_GC_CLOCK_400=y`**, the GPU's core and shader clock at
400 MHz instead of 600 MHz.

**Result: 12 hangs in 34358 frames**, 1 in 18264 of C and 11 in 16094 of S. The
control (`...-a85b488e-initctl`) hung 9 times in 40505. The lower clock does not
stop the hang, so too high a clock is not its cause. Nor is it shown to hang more
often: 12 against 9 is within chance (two-sided p about 0.38 for the rate per
frame). A hang settles the option, so there is no second boot.

The option was in force: the console says `gc-clock-400 on`, both clock roots read
0x11000002 instead of the control's 0x11000001, and the driver took 400000000 Hz as
its core clock.

The scenes are two arms of `2027-01-01-imx8mn-glmark2-a74637cb-looparms`, both
`loop:fragment-steps=5:fragment-loop=false`, with the same vertex program: C adds
`vertex-steps=5`, S adds `vertex-steps=1`. S is there because it hung most in that
slice, 18 times in 81448 frames. The order is always C, S.

## The boots

Boot 1 (`console.txt`): hangs in frames: C 1 in 18264, S 11 in 16094.

```
gc_power: clk 30360064=0xa0000a00 30360068=0x0012c031 30388180=0x11000002 30388200=0x11000002
gc_power: clock diagnosis: gc-clock-400 on, gpu_core and gpu_shader roots set to 400000000 Hz
gc_power: rev6203 init diagnosis: init-as-galcore off
I: gc diag: after-init 3a8=0xdeaddeae 10c=0x015d0880
glmark2: score 113: 30 scenes ran, 0 failed, 0 unsupported (30 list entries)
glmark2: 800x600, shown yes, GPU resets 12, GL errors recorded 0
glmark2: FAIL the GPU was reset 12 time(s): a recovered hang, not a clean run
yk-record: 594b020f 00000002 00000000 0000000c
board.sh imx8mn clock400-B1 rc=4 verdict=failed boot=uboot-loady row boot_verdict=done result=record:APP resets=absent record=594b020f,00000002,00000000,0000000c back_after=349s
```

## The counters on the healthy GPU

The image's `I: counter` lines, once a boot, two reads 30 submits apart.

| boot | vertex shader instructions | pixel shader instructions | pixels drawn |
|---|---|---|---|
| 1 | 0, 0: constant | 0, 0: constant | 1190637, 2091842: rising |

Both shader counters read 0 on a GPU that draws, as in the control, so their
`constant` in the dumps below says nothing about the shaders. Only `pixels drawn`
moves here.

## The stall dumps

Entries count from 0. "short" is how many words before the ring's idle WAIT the
front end stood. The counters are the dump's two reads, 5 ms apart.

| boot | entry | arm | fence | short | busy units (IDLE_STATE) | POWER_CONTROLS | MODULE_CONTROLS | PULSE_EATER | MODULE_STATUS | vertex shader instructions | pixel shader instructions | pixels drawn |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 1 | S | 1261 | 24 | `FE PE SH PA SE RA (0x7fffff82)` | 0x00140021 | 0x00030080 | 0x015d0880 | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091866, 2091866: constant |
| 1 | 2 | C | 2433 | 24 | `FE PE SH (0x7ffffff2)` | 0x00140021 | 0x00030080 | 0x015d0880 | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091862, 2091862: constant |
| 1 | 3 | S | 4068 | 24 | `FE PE SH PA SE RA (0x7fffff82)` | 0x00140021 | 0x00030080 | 0x015d0880 | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091870, 2091870: constant |
| 1 | 5 | S | 5480 | 24 | `FE PE SH PA SE RA (0x7fffff82)` | 0x00140021 | 0x00030080 | 0x015d0880 | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091862, 2091862: constant |
| 1 | 9 | S | 10256 | 24 | `FE PE SH PA SE RA (0x7fffff82)` | 0x00140021 | 0x00030080 | 0x015d0880 | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091866, 2091866: constant |
| 1 | 11 | S | 13084 | 24 | `FE PE SH PA SE RA (0x7fffff82)` | 0x00140021 | 0x00030080 | 0x015d0880 | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091846, 2091846: constant |
| 1 | 13 | S | 15445 | 24 | `FE PE SH PA SE RA (0x7fffff82)` | 0x00140021 | 0x00030080 | 0x015d0880 | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091854, 2091854: constant |
| 1 | 15 | S | 16890 | 24 | `FE PE SH PA SE RA (0x7fffff82)` | 0x00140021 | 0x00030080 | 0x015d0880 | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091850, 2091850: constant |
| 1 | 17 | S | 19130 | 24 | `FE PE SH PA SE RA (0x7fffff82)` | 0x00140021 | 0x00030080 | 0x015d0880 | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091842, 2091842: constant |
| 1 | 17 | S | 19521 | 24 | `FE PE SH PA SE RA (0x7fffff82)` | 0x00140021 | 0x00030080 | 0x015d0880 | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091854, 2091854: constant |
| 1 | 19 | S | 21092 | 24 | `FE PE SH PA SE RA (0x7fffff82)` | 0x00140021 | 0x00030080 | 0x015d0880 | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091842, 2091842: constant |
| 1 | 25 | S | 28394 | 24 | `FE PE SH PA SE RA (0x7fffff82)` | 0x00140021 | 0x00030080 | 0x015d0880 | 0x00200070 | 0, 0: constant | 0, 0: constant | 2091842, 2091842: constant |

The dumps are the control's. No MMU fault, no irq errors, INTR_ACKNOWLEDGE 0 in
each.

## What ran, against what

- Commit `a85b488e` (`a85b488ef3b222d31ca72c198864b54fe5b58c3b`), on origin/main.
- Image: `west build -p always -b imx8m_nano_evk/mimx8mn6/a53
  driver/samples/zephyr/glmark2`, with the arguments of `tools/cts/board-stage.sh
  imx8mn glmark2` and `CONFIG_YAKOGL_DRV_GPU_VIVANTE_COUNTER_CHECK=y`,
  `CONFIG_GLMARK2_SIZE="800x600"` and `CONFIG_GLMARK2_ARGS` holding this, 15 times
  on one line (1799 bytes, found whole in `zephyr.bin`). The option line of this image: `CONFIG_YAKOGL_IMX8MN_GC_CLOCK_400=y`. `GLMARK2_SRC` at
  upstream `22c527cb0556f3a1ac4445aaa52cc532760928d5`, Zephyr `af17c0c8aa2a`,
  Zephyr SDK 1.0.1.

```
-b loop:fragment-steps=5:fragment-loop=false:vertex-steps=5 -b loop:fragment-steps=5:fragment-loop=false:vertex-steps=1
```

- `zephyr.bin` 13499120 bytes, CRC-32 `3994cc69`, sha256
  `0025b2c5e229a66ba95becf504b302cd4445a8e918ddf39da4abcef7d72d51d1`.
  `tools/imx8mn-image-preflight.py zephyr.elf`: PASS.

## The boot route

`tools/board.sh imx8mn stage` once an image, then per boot `IMX8MN_FROM=power
tools/board.sh imx8mn run --staged` and a power cycle; `disarm` before the next
image and after the last. Never `arm`: no `/boot.scr`.

## Files

- `slice.txt`, `cases.tsv`: the slice. `cases.tsv` is written by
  `tools/cts/slices.py cases`: a value is the scene's first pass in boot 1, a
  scene with a recovered hang in any boot is a `Fail` without a value. The score
  is boot 1's, of this list only.
- `console*.txt`: the consoles, one a boot, from U-Boot SPL of the power cycle to
  the jog image after the image's own reset, without the runner's time column and
  escape bytes.
