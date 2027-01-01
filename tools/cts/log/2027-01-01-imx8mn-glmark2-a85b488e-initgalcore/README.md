<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: the `[loop]` GPU hang at a85b488e with galcore's register init: 8 hangs in 1 boot

Plan #598 item loop-hang-init-clock, issues #7 and #36745. Measured on the NXP
i.MX 8M Nano EVK (8MNANOD4-EVK, i.MX8MN, Vivante GC7000UL rev 0x6203) on
2027-01-01 (UTC). **This is not a whole glmark2 run**: two forms of one scene, in
turn, 15 times a boot. One of three images of one commit whose `.config` files
differ in one option line: `...-a85b488e-initctl` (no option),
`...-a85b488e-initgalcore` and `...-a85b488e-clock400`.

**Option: `CONFIG_YAKOGL_IMX8MN_GC_INIT_AS_GALCORE=y`**, the register writes NXP's
galcore makes on this chip, all at once.

**Result: 8 hangs in 40557 frames**, 1 in 21132 of C and 7 in 19425 of S. The
control (`...-a85b488e-initctl`) hung 9 times in 40505. The register init is not
what makes the GPU hang, and galcore's is not the fix. A hang settles the option,
so there is no second boot.

The option was in force: the console says `init-as-galcore on`, 0x104
(MODULE_CONTROLS) reads 0x00430080 after the init and in every dump, and 0x10C
(PULSE_EATER) 0x015b0880 instead of the control's 0x015d0880. So bit 17, which
galcore sets, reads back as 1 on this board.

The scenes are two arms of `2027-01-01-imx8mn-glmark2-a74637cb-looparms`, both
`loop:fragment-steps=5:fragment-loop=false`, with the same vertex program: C adds
`vertex-steps=5`, S adds `vertex-steps=1`. S is there because it hung most in that
slice, 18 times in 81448 frames. The order is always C, S.

## The boots

Boot 1 (`console.txt`): hangs in frames: C 1 in 21132, S 7 in 19425.

```
gc_power: clk 30360064=0xa0000a00 30360068=0x0012c031 30388180=0x11000001 30388200=0x11000001
gc_power: clock diagnosis: gc-clock-400 off, gpu_core and gpu_shader roots set to 600000000 Hz
gc_power: rev6203 init diagnosis: init-as-galcore on
I: hw init: as galcore (rev 0x6203 diagnosis): 100=0x00140021 104=0x00430080 090=0x00000381 414=0x3c000000 55c=0x00ffffff
I: gc diag: after-init 3a8=0xdeaddeae 10c=0x015b0880
glmark2: score 134: 30 scenes ran, 0 failed, 0 unsupported (30 list entries)
glmark2: 800x600, shown yes, GPU resets 8, GL errors recorded 0
glmark2: FAIL the GPU was reset 8 time(s): a recovered hang, not a clean run
yk-record: 594b020f 00000002 00000000 00000008
board.sh imx8mn galcore-B1 rc=4 verdict=failed boot=uboot-loady row boot_verdict=done result=record:APP resets=absent record=594b020f,00000002,00000000,00000008 back_after=350s
```

## The counters on the healthy GPU

The image's `I: counter` lines, once a boot, two reads 30 submits apart.

| boot | vertex shader instructions | pixel shader instructions | pixels drawn |
|---|---|---|---|
| 1 | 5557248, 11731968: rising | 125929499, 187218592: rising | 2793, 2091842: rising |

**All three counters rise here**; in the control image both shader counters read 0 on a
drawing GPU. So with this option they can be read. Which of its writes does that is
not separated.

## The stall dumps

Entries count from 0. "short" is how many words before the ring's idle WAIT the
front end stood. The counters are the dump's two reads, 5 ms apart.

| boot | entry | arm | fence | short | busy units (IDLE_STATE) | POWER_CONTROLS | MODULE_CONTROLS | PULSE_EATER | MODULE_STATUS | vertex shader instructions | pixel shader instructions | pixels drawn |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 3 | S | 4703 | 24 | `FE PE SH PA SE RA (0x7fffff82)` | 0x00140021 | 0x00430080 | 0x015b0880 | 0x00200070 | 741923792, 741923792: constant | 1422321444, 1422321444: constant | 2091846, 2091846: constant |
| 1 | 4 | C | 6490 | 24 | `FE PE SH PA SE RA (0x7fffff82)` | 0x00140021 | 0x00430080 | 0x015b0880 | 0x00200070 | 280350428, 280350428: constant | 3801968932, 3801968932: constant | 2091854, 2091854: constant |
| 1 | 7 | S | 9832 | 24 | `FE PE SH (0x7ffffff2)` | 0x00140021 | 0x00430080 | 0x015b0880 | 0x00200070 | 453783804, 453783804: constant | 2821451744, 2821451744: constant | 2091850, 2091850: constant |
| 1 | 13 | S | 18837 | 24 | `FE PE SH PA SE RA (0x7fffff82)` | 0x00140021 | 0x00430080 | 0x015b0880 | 0x00200070 | 1274716500, 1274716500: constant | 1992225096, 1992225096: constant | 2091870, 2091870: constant |
| 1 | 17 | S | 23663 | 24 | `FE PE SH PA SE RA (0x7fffff82)` | 0x00140021 | 0x00430080 | 0x015b0880 | 0x00200070 | 752108928, 752108928: constant | 1683115964, 1683115964: constant | 2091846, 2091846: constant |
| 1 | 17 | S | 23952 | 24 | `FE PE SH PA SE RA (0x7fffff82)` | 0x00140021 | 0x00430080 | 0x015b0880 | 0x00200070 | 23868388, 23868388: constant | 613526200, 613526200: constant | 2091858, 2091858: constant |
| 1 | 19 | S | 25813 | 24 | `FE PE SH (0x7ffffff2)` | 0x00140021 | 0x00430080 | 0x015b0880 | 0x00200070 | 330231600, 330231600: constant | 3962209728, 3962209728: constant | 2091862, 2091862: constant |
| 1 | 23 | S | 31263 | 24 | `FE PE SH PA SE RA (0x7fffff82)` | 0x00140021 | 0x00430080 | 0x015b0880 | 0x00200070 | 803865984, 803865984: constant | 3012818752, 3012818752: constant | 2091862, 2091862: constant |

In every dump both shader counters are non-zero and `constant` over 5 ms, and so is
`pixels drawn`. On the healthy GPU of this image both shader counters rose. So
neither shader stage was executing instructions while the GPU hung: it does not
spin in a shader loop, it waits. What it waits for is not shown.

No MMU fault, no irq errors, INTR_ACKNOWLEDGE 0 in each.

## What ran, against what

- Commit `a85b488e` (`a85b488ef3b222d31ca72c198864b54fe5b58c3b`), on origin/main.
- Image: `west build -p always -b imx8m_nano_evk/mimx8mn6/a53
  driver/samples/zephyr/glmark2`, with the arguments of `tools/cts/board-stage.sh
  imx8mn glmark2` and `CONFIG_YAKOGL_DRV_GPU_VIVANTE_COUNTER_CHECK=y`,
  `CONFIG_GLMARK2_SIZE="800x600"` and `CONFIG_GLMARK2_ARGS` holding this, 15 times
  on one line (1799 bytes, found whole in `zephyr.bin`). The option line of this image: `CONFIG_YAKOGL_IMX8MN_GC_INIT_AS_GALCORE=y`. `GLMARK2_SRC` at
  upstream `22c527cb0556f3a1ac4445aaa52cc532760928d5`, Zephyr `af17c0c8aa2a`,
  Zephyr SDK 1.0.1.

```
-b loop:fragment-steps=5:fragment-loop=false:vertex-steps=5 -b loop:fragment-steps=5:fragment-loop=false:vertex-steps=1
```

- `zephyr.bin` 13499120 bytes, CRC-32 `0ad13026`, sha256
  `633ec50870669467eb96133cef23fb23f148ddfa8d2f5dc941b7020d7f072d35`.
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
