<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: the `[loop]` GPU hang is gone at 81136ca8 with NXP's vertex-window words (hang knob mode 4): 0 hangs in 3 boots

Plan #598 item hang-knobs-session, issues #7 and #36745. Measured on the NXP
i.MX 8M Nano EVK (8MNANOD4-EVK, i.MX8MN, Vivante GC7000UL rev 0x6203) on
2027-01-01 and 2027-01-02 (UTC). **This is not a whole glmark2 run**: two forms of
one scene, 60 entries a boot. One of two images of one commit that differ in the
mode of the `[loop]` hang knob: `...-81136ca8-knob0` (the control) and
`...-81136ca8-knob4`.

**Mode 4: `VS_HALTI5_OUTPUT_COUNT` (0x870) and `VS_HALTI5_UNK008A0` (0x8A0) get the
values NXP's driver writes on this board**, from `src/core/gpu/vivante/vs_window.rs`.
Without it, our 0x8A0 word asks for a result window of 272 for one output, where the
chip's limit is 16 (`docs/notes/gc-vs-output-unk008a0.md`).

## Result

| mode | boots | S: hangs in frames | C: hangs in frames |
|---|---|---|---|
| 0, control | 2 | 26 in 130992 | 0 in 34350 |
| 4 | 3 | 0 in 207777 | 0 in 51140 |

At the control's rate for S, mode 4 would have hung about 41 times. The chance of none
is about 1e-18 with that rate taken as exact (exp(-expected)), and about 2e-11 when
the rate's own uncertainty is allowed for: (130992 / 338769)^26, the chance that all
26 hangs fall in the control's frames. Both take the hangs as independent.

**This supports mode 4 as the fix for this hang**, and the vertex-window words as
where its cause lies. Limits:

- Mode 4 changes two words at once. Which of them matters, and which field of 0x8A0
  (the window, the batch size, the attribute cache size), is not shown. The window
  above the chip's limit is the likely one, not a proven one.
- C did not hang in the control either, so only S carries the result.
- One scene on one board. Nothing here says that other scenes draw right or run as
  fast with the words, or what the i.MX8MP does.

Modes 1, 2, 3, 5, 6, 7 and 8 were built but not run: the plan asked for them only if
mode 4 hung.

## Frame time

Passes without a hang, all boots, microseconds a frame, weighted by frames:

| scene | mode 0 | mode 4 | difference |
|---|---|---|---|
| S | 6911.1 (73 passes, 6909 to 6913) | 6925.6 (144 passes, 6923 to 6927) | +14.5, 0.21 % slower |
| C | 6981.2 (24 passes, 6979 to 6986) | 7034.4 (36 passes, 7031 to 7039) | +53.1, 0.76 % slower |

The ranges do not overlap, so the cost is real in these two scenes, and small. The
list's score is higher with mode 4 (142, 142, 143 against 134, 138) because a hang
costs the control two seconds.

## The boots

Boot 1 (`console.txt`): hangs in frames: S 0 in 69245, C 0 in 17044.

```
glmark2: gc_debug_set_loop_hang(4) in force: NXP's vertex-window words (a measurement, not a score)
glmark2: score 142: 60 scenes ran, 0 failed, 0 unsupported (60 list entries)
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0
board.sh imx8mn mode4-B1-t1 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:GLMARK2 resets=absent record=594b120e,fc3f008e,61f0003f,00258320 back_after=634s unsupported=0
```

Boot 2 (`console-2.txt`): hangs in frames: S 0 in 69247, C 0 in 17045.

```
glmark2: gc_debug_set_loop_hang(4) in force: NXP's vertex-window words (a measurement, not a score)
glmark2: score 142: 60 scenes ran, 0 failed, 0 unsupported (60 list entries)
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0
board.sh imx8mn mode4-B2-t1 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:GLMARK2 resets=absent record=594b120e,fc3f008e,61f0003f,00258320 back_after=634s unsupported=0
```

Boot 3 (`console-3.txt`): hangs in frames: S 0 in 69285, C 0 in 17051.

```
glmark2: gc_debug_set_loop_hang(4) in force: NXP's vertex-window words (a measurement, not a score)
glmark2: score 143: 60 scenes ran, 0 failed, 0 unsupported (60 list entries)
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0
board.sh imx8mn mode4-B3-t1 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:GLMARK2 resets=absent record=594b120e,fc3f008f,61f0003f,00258320 back_after=634s unsupported=0
```

## What ran, against what

- Commit `81136ca8` (`81136ca8ff7ea05f151082e96c759f64b82aaba5`), origin/main's tip
  when the images were built.
- Image: `west build -p always -b imx8m_nano_evk/mimx8mn6/a53
  driver/samples/zephyr/glmark2`, with the arguments of `tools/cts/board-stage.sh
  imx8mn glmark2` and `CONFIG_YAKOGL_DRV_GPU_VIVANTE_COUNTER_CHECK=y`,
  `CONFIG_GLMARK2_GC_LOOP_HANG_MODE_4=y`, `CONFIG_GLMARK2_SIZE="800x600"` and
  `CONFIG_GLMARK2_ARGS` holding the list (3599 bytes, found whole in `zephyr.bin`).
  The two images' `.config` files differ in the mode line alone. `GLMARK2_SRC` at
  upstream `22c527cb0556f3a1ac4445aaa52cc532760928d5`, Zephyr `af17c0c8aa2a`,
  Zephyr SDK 1.0.1.
- `zephyr.bin` 13566448 bytes, CRC-32 `0c446f9a`, sha256
  `796f70867c8196817971fdc5732e3fc11c18b2a1a959e10f1f8c0e04553029f9`.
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
