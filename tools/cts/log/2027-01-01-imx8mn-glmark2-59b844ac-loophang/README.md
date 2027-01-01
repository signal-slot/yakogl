<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: glmark2-es2, a short list that repeats the `[loop]` scenes, at 59b844ac: the GPU hung in 2 of 3 boots

Plan #598 item loop-hang-session, issues #7 and #36745. Measured on the NXP
i.MX 8M Nano EVK (8MNANOD4-EVK, i.MX8MN, Vivante GC7000UL rev 0x6203) on
2027-01-01 (host clock, UTC). **This is not a whole glmark2 run**: three scenes
of the default 33, repeated ten times. The same list at the other commit is
`2027-01-01-imx8mn-glmark2-b4639cc2-loophang`; the run before it is
`2026-12-30-imx8mn-glmark2-59b844ac` (the same commit, the whole list, one boot, no reset).

**Result: 6 hangs in 3 boots, 2 of 3 boots with at least one.** All are in the two
`[loop]` scenes, 2 in `fragment-loop=false` and 4 in `fragment-uniform=false`, over
84249 frames of the two; none in `[function]`. The driver reset the GPU
each time and the list ran on to its end. So the hang is older than b4639cc2: it was there at 59b844ac, whose one recorded whole run had no reset. Boot 3 was clean; one clean boot of this list does not show that the hang is gone.

Both scenes give the GPU the same shader words and the same steady frame (the
report on issue #36745), so they count as one case here.

## The boots

The lines are the image's own and the runner's verdict.

Boot 1 (`console.txt`), 2 hang(s) in 27952 frames of the two `[loop]` scenes:

```
glmark2: score 122: 30 scenes ran, 0 failed, 0 unsupported (30 list entries)
glmark2: 800x600, shown yes, GPU resets 2, GL errors recorded 0
glmark2: FAIL the GPU was reset 2 time(s): a recovered hang, not a clean run
board.sh imx8mn loopB1 rc=4 verdict=failed boot=uboot-loady row boot_verdict=done result=record:APP resets=absent record=594b020f,00000002,00000000,00000002 back_after=349s
```

Boot 2 (`console-2.txt`), 4 hang(s) in 27657 frames of the two `[loop]` scenes:

```
glmark2: score 120: 30 scenes ran, 0 failed, 0 unsupported (30 list entries)
glmark2: 800x600, shown yes, GPU resets 4, GL errors recorded 0
glmark2: FAIL the GPU was reset 4 time(s): a recovered hang, not a clean run
board.sh imx8mn loopB2 rc=4 verdict=failed boot=uboot-loady row boot_verdict=done result=record:APP resets=absent record=594b020f,00000002,00000000,00000004 back_after=351s
```

Boot 3 (`console-3.txt`), 0 hang(s) in 28640 frames of the two `[loop]` scenes:

```
glmark2: score 124: 30 scenes ran, 0 failed, 0 unsupported (30 list entries)
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0
glmark2: PASS
board.sh imx8mn loopB3 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:GLMARK2 resets=absent record=594b120e,fc3f007c,6178003f,00258320 back_after=329s unsupported=0
```

## The stall dumps

The whole dumps are in the consoles. Entries count from 0; FE and WAIT are ring
words: where the front end stood (DMA_ADDRESS) and the ring's idle WAIT.

| boot | entry | scene | fence | FE / WAIT / words short | busy units (IDLE_STATE) | DMA_HIGH |
|---|---|---|---|---|---|---|
| 1 | 5 | fragment-uniform=false | 6354 | 5180 / 5204 / 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00000040 |
| 1 | 29 | fragment-uniform=false | 36059 | 9068 / 9092 / 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00000040 |
| 2 | 2 | fragment-uniform=false | 3657 | 5924 / 5948 / 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00000041 |
| 2 | 8 | fragment-uniform=false | 10755 | 6644 / 6668 / 24 | `FE PE SH` (`0x7ffffff2`) | 0x00000041 |
| 2 | 10 | fragment-loop=false | 12614 | 11852 / 11876 / 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00000041 |
| 2 | 19 | fragment-loop=false | 23932 | 9716 / 9740 / 24 | `FE PE SH PA SE RA` (`0x7fffff82`) | 0x00000040 |

The same in every one: the front end stopped 24 words before the idle WAIT
(DMA_LOW `0x08010e01`, the fence's EVENT), MODULE_STATUS `0x00200070`,
POWER_CONTROLS `0x00140021`, DMA_DEBUG_STATE `0x00000905`, no MMU fault, no irq
errors, INTR_ACKNOWLEDGE 0, nothing pending in the GIC, 2 events in flight.

Against the two dumps of `2026-12-31-imx8mn-glmark2-b4639cc2`: those values are
the same in both of them, and the busy units are one of its two sets (boot 1
`FE PE SH`, boot 2 `FE PE SH PA SE RA`). The console's `NOTHING PENDING` line
comes from the driver's write position and does not say that the front end took
everything.

## What ran, against what

- Commit `59b844ac` (`59b844ac02f4c82244257c85d8fa92bbb97de148`), on origin/main.
- Image: the glmark2 image of `tools/cts/board-stage.sh imx8mn glmark2` with the
  scene list added (`west build -p always -b imx8m_nano_evk/mimx8mn6/a53
  driver/samples/zephyr/glmark2`, `GLMARK2_SRC` at upstream
  `22c527cb0556f3a1ac4445aaa52cc532760928d5`), Zephyr `af17c0c8aa2a`, Zephyr SDK
  1.0.1. Kconfig: `CONFIG_GLMARK2_SIZE="800x600"`,
  `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, `CONFIG_YAKOGL_VIVANTE_IMX8MN=y`, and
  `CONFIG_GLMARK2_ARGS` holding this, ten times:

```
-b function:fragment-steps=5:fragment-complexity=medium -b loop:vertex-steps=5:fragment-steps=5:fragment-loop=false -b loop:vertex-steps=5:fragment-steps=5:fragment-uniform=false
```

- `zephyr.bin` 13540656 bytes, sha256
  `2ed48d18c42f46570052a08f89ba7df3455027c554ae05d3cf4ae58341ba0f68`, CRC-32 `19b0b403`.
  `tools/imx8mn-image-preflight.py zephyr.elf`: PASS.

## The boot route

`tools/board.sh imx8mn stage <zephyr.bin> 3` from NXP's Linux (sent as 8884742
gzip bytes, sha256 read back), then per boot `IMX8MN_FROM=power tools/board.sh
imx8mn run --staged <zephyr.bin> records/imx8mn <name>` and a power cycle. Never
`arm`: no `/boot.scr`. A small relay on the session machine sent the keys from
before the power came on until `jog: full U-Boot`. The console stayed at 115200.
After the last boot `disarm` removed `/yakogl`.

## Files

- `slice.txt`, `cases.tsv`: the slice. The tool lists a repeated scene once, so a
  value is the scene's first pass in boot 1. It reads a scene with a recovered
  hang as `Pass`; the `[loop]` lines were set to `Fail` by hand, over all three
  boots. The score is boot 1's, of this list only.
- `console.txt`, `console-2.txt`, `console-3.txt`: the consoles of the three
  boots, from U-Boot SPL of the power cycle to the jog image after the image's
  own reset, without the runner's time column and escape bytes.
