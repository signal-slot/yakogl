<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: glmark2's `[shadow]` picture again, at 5ee5dd6e

Plan #628 item shadow-recheck, issue #7 (ROADMAP stage 5). Measured on the NXP
i.MX 8M Nano EVK (8MNANOD4-EVK, Vivante GC7000UL rev 0x6203) on 2026-12-30,
from 20:16 UTC (host clock).

**`[shadow]` is still wrong at this commit.** The horse is right, its cast
shadow is missing and the floor is covered with scattered dark blocks, in every
frame of four boots: the picture of `2026-12-30-imx8mn-glmark2-67fab7af-pictures`.
`[refract]`, the other scene that samples a depth texture it has rendered, is right.

The commit contains the four changes of the Vivante depth path made since
67fab7af: 7eb1c94c1, 6d001ee36, 33ce0f7c0 and 5c31b72b0
(`git merge-base --is-ancestor`). They do not cure this picture.

## The frames

Each frame was decoded with `tools/cts/glmark2-fb.py`, opened, and compared
with Mesa llvmpipe's picture of the scene (`tools/cts/glmark2-host-ref.sh
--scenes shadow,refract`, Mesa 26.2.1) by `tools/cts/glmark2-picdiff.py`.
"Rows" is how many of the 600 arrived whole; "end crc32" is the board's own;
"off" the share of the pixels in the whole rows more than 24 levels from llvmpipe's.

| boot | dump | scene | verdict | rows | end crc32 | off |
|---|---|---|---|---|---|---|
| 1 | 1 | `[shadow]` | **wrong** | 550 | `65029299` | 11.7% |
| 1 | 2 | `[refract]` | **right** | 581 | `a010b659` | 8.5% |
| 1 | 3 | `[shadow]` | **wrong** | 575 | `9647aeec` | 11.3% |
| 1 | 4 | `[refract]` | **right** | 600 | `280b9d37` | 6.7% |
| 2 | 1 | `[shadow]` | **wrong** | 582 | `0e0957c8` | 11.1% |
| 2 | 2 | `[refract]` | **right** | 519 | lost | 4.8% |
| 2 | 3 | `[shadow]` | **wrong** | 597 (600, below) | `0213b00d` | 10.9% |
| 3 | 1 | `[shadow]` | **wrong** | 580 | `315b2982` | 9.3% |
| 3 | 2 | `[refract]` | **right** | 550 | `5b3d3d77` | 3.9% |
| 3 | 3 | `[shadow]` | **wrong** | 512 | `841e3e5d` | 8.6% |
| 4 | 1 | `[shadow]` | **wrong** | 538 | `3d49c5b1` | 9.4% |

- `[shadow]`: the rearing horse in llvmpipe's pose and light; no silhouette
  anywhere on the floor; dark blocks over all of it.
- `[refract]`: the glass bunny with the lit environment refracted through its
  body on black, as on llvmpipe, a step apart in the animation. That step is
  what "off" counts.

Only one dump came whole, and one `[shadow]` frame can be shown whole by its
crc32 (below). `glmark2-fb.py` on the whole one:

```
[refract] <default>: 800x600, 600 of 600 rows good      (boot 1, dump 4)
frame crc32 280b9d37 agrees
picture value agrees: probes, crc16, crc16q and mean of the dump match the board's line
```

Boot 2, dump 3: the link was silent for about a minute and lost the end of
`[refract]`, its `end` and picture lines, and the `begin` line and rows 0 to 2
of the next `[shadow]`. Read as it stands, the log gives those rows to
`[refract]`, whose own rows 0 to 2 (all black) are still there, and
`glmark2-fb.py` prints `600 of 600 rows good` and `frame crc32 0213b00d
agrees`: the board's crc32 of the `[shadow]` frame, so its three lost rows are
all black too. The picture was judged on the 597 rows that arrived.

The other `[shadow]` frames lost rows that nothing can vouch for:
`glmark2-fb.py` prints how many are good and no crc line, and the crc32 in the
table is only what the board printed.

The `[shadow]` picture lines of the boots:

```
boot 1: glmark2-picture: [shadow] <default>: 800x600; probes c a0a0a0ff, tl 000000ff, tr 000000ff, bl 4c4c4cff, br 4c4c4cff; crc16 3235, crc16q 8ba7; mean 35 35 35; black no
boot 1: glmark2-picture: [shadow] <default>: 800x600; probes c a0a0a0ff, tl 000000ff, tr 000000ff, bl 4c4c4cff, br 4c4c4cff; crc16 798c, crc16q e000; mean 35 35 35; black no
boot 2: glmark2-picture: [shadow] <default>: 800x600; probes c a0a0a0ff, tl 000000ff, tr 000000ff, bl 4c4c4cff, br 4c4c4cff; crc16 a040, crc16q 3b1b; mean 35 35 35; black no
boot 2: glmark2-picture: [shadow] <default>: 800x600; probes c a0a0a0ff, tl 000000ff, tr 000000ff, bl 4c4c4cff, br 4c4c4cff; crc16 1f11, crc16q e000; mean 35 35 35; black no
boot 3: glmark2-picture: [shadow] <default>: 800x600; probes c a0a0a0ff, tl 000000ff, tr 000000ff, bl 4c4c4cff, br 4c4c4cff; crc16 6fa9, crc16q 3b1b; mean 35 35 35; black no
boot 3: glmark2-picture: [shadow] <default>: 800x600; probes c a0a0a0ff, tl 000000ff, tr 000000ff, bl 4c4c4cff, br 4c4c4cff; crc16 9d22, crc16q ac82; mean 35 35 35; black no
boot 4: glmark2-picture: [shadow] <default>: 800x600; probes c a0a0a0ff, tl 000000ff, tr 000000ff, bl 4c4c4cff, br 4c4c4cff; crc16 1968, crc16q 3b1b; mean 35 35 35; black no
```

The right picture has mean 34 (llvmpipe here, and the other boards). The five
probes miss the fault, and the image counts the scene as passed.

## The blocks

Every floor pixel was mapped to the texel of the 1600x1200 shadow map its
fragment reads, with the matrices of glmark2's `scene-shadow.cpp`. The mapping
puts the floor's corners where llvmpipe draws them. The numbers are of boot 1,
dump 1; the other frames give the same within a percent or so.

- **Size and alignment.** The dark areas are blocks of 4x4 texels on multiples
  of 4 from the map's origin: 99.2 % of the texels agree with their block, and
  every shifted 4x4 grid fits worse. They mostly come as whole 8x8 groups on
  multiples of 8: the neighbour of a dark block inside its 8x8 group is dark
  in 86 to 88 % of the cases, the one across the group's edge in 46 % (beside)
  and 32 % (below). At 4 bytes a texel these are 64 and 256 bytes.
- **No trace of the horse.** The floor is as dark inside llvmpipe's silhouette
  (16.1 %) as outside it (14.9 %).
- **Always the same blocks.** About 14 % of the blocks are dark, and they are
  the same ones in every frame and boot: of about 2980 dark blocks in boot 1,
  dump 1, 2972 are dark in boot 2, dump 1, where chance gives 417.

So what the floor's draw reads there is neither the horse's depth nor the
clear's 1.0 all over (a cleared map gives no dark texel), and it does not change
with the frame or the boot. Why is not known from this session.

`[refract]` differs in one way that may matter: its depth texture has the same
size and format (1600x1200, `GL_DEPTH_COMPONENT` / `GL_UNSIGNED_INT`), but its
framebuffer has a colour texture too. `[shadow]`'s has the depth texture alone,
and it draws with the colour mask off.

gl_test cases at this commit that sample a rendered depth texture
(`driver/tools/pvrlab/gl_test.c`):

- 177 `zonly`: `[shadow]`'s target, a depth texture alone at twice the window;
- 215 `shadowmap`: the same at 1600x1200, 20 frames;
- 179 `retile`: two frames with no `glFinish` between them;
- 178 `heldfree`: case 177's steps at 1600x1200 after a filled pool;
- 169 `dstex`: depth and stencil beside a colour texture, `[refract]`'s kind of target.

218 `shadowcmp` samples an uploaded one, and 222 `dtpu` is retired (SKIP). None
of them has a committed run on this board: its gl_test slices ran case 266
only. They were not run here.

## What ran

Commit `5ee5dd6e59abb5fcdf7704c0afaac252c3d2fb5f` (origin/main), Zephyr
`af17c0c8aa2a`, Zephyr SDK 1.0.1, glmark2 `22c527cb0556` (2023.01). All images:
`west build -p always -b imx8m_nano_evk/mimx8mn6/a53 driver/samples/zephyr/glmark2`
with the options of `board-stage.sh imx8mn glmark2`, plus
`CONFIG_GLMARK2_FRAME_DUMP=y`, `CONFIG_GC_BOARD_WDOG_UNBOUNDED=y`,
`CONFIG_GLMARK2_ARGS` and a devicetree overlay outside the tree that sets
`&uart2`'s `current-speed`. `tools/imx8mn-image-preflight.py`: PASS for each.
Build stamp on the console: `sample: build tree=5ee5dd6e5 table=6c5b8a70`.

| boot | `CONFIG_GLMARK2_ARGS` | console rate | `zephyr.bin` sha256 |
|---|---|---|---|
| 1 | `-b shadow -b refract -b shadow -b refract` | 57600 | `48ffede231695401bcde3ad049d318a7a6c3faef6fb7f27b5a93a5171518c38d` |
| 2, 3 | `-b shadow -b refract -b shadow` | 38400 | `372dd7e09ae2e142bef376464abd741737ad83ec5d313631f9fc7d2a85f86af0` |
| 4 | `-b shadow` | 19200 | `5a865641e0ed03e41ecc5e5d73172b847851fc7855a2c971d83cc94e824fecf0` |

The runner's verdict lines and the phases of each boot:

```
board.sh imx8mn glmark2-shadowB rc=4 verdict=died_after=render_step_carveout boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0506,00000103,00000001,00000006 back_after=1430s
board.sh imx8mn glmark2-shadowC rc=4 verdict=died_after=kernel_up boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0502,000000a1,00000001,00000002 back_after=1598s
board.sh imx8mn glmark2-shadowD rc=4 verdict=died_after=render_step_hw boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0507,00000104,00000001,00000007 back_after=1598s
board.sh imx8mn glmark2-shadowE rc=4 verdict=died_after=kernel_up boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0502,000000a1,00000001,00000002 back_after=1072s
```

`died_after` is the jog image's own records, scanned after the reset. Every
boot: all scenes ran, 0 failed, GPU resets 0, GL errors 0, draws refused 0.
Boots 2 to 4 end `glmark2: FAIL rc=-5`: the image asks for a score above 0,
and the dump's minutes, which count in it, bring it to 0. The score is no
result, which is why this slice is a variant (`variant=framedump`).
`cases.tsv` has the image's `glmark2-frame:` time of boot 1.

## The console link

The link stalls. Rows were lost when a slow stretch (1 to 3 kB/s for 10 to 30
s) outlasted the adapter's buffer, at 57600 and at 38400. At 19200 stalls of up
to 18 s lost nothing, but three of 41 to 60 s did (two of them 60.1 and 60.2 s),
so no UART rate gives a whole dump while the link does that. Repeating boots
until one came whole was not continued: the verdict does not depend on it.

U-Boot stays at 115200. `tools/board.sh` ran unmodified, behind a small relay
on the session machine that put `sleep 8; ` in front of its `go` (visible in
the consoles) and switched the adapter's rate by RFC 2217, and back while the
image held before its reset. The relay also sent the runner's own keys (space,
Ctrl-C) from before the power came on: output reached this machine too late for
the keys to follow U-Boot SPL in time.

## Boot route and cleanup

`IMX8MN_FROM=power tools/board.sh imx8mn linux` and a power cycle,
`tools/board.sh imx8mn stage <zephyr.bin>`, then per boot
`IMX8MN_FROM=power RUN_BOUND=3600 tools/board.sh imx8mn run --staged <zephyr.bin> records/imx8mn <name>`
and a power cycle. Several cycles started the jog image instead
(`jog_started`) and were repeated. Between images the staged
`/yakogl/zephyr.bin` was changed in place from NXP's Linux (same size, only the
differing pages sent) and its sha256 read back: the table's. Never `arm`.

At the end `tools/board.sh imx8mn disarm` (`disarm done`), a listing of the
FAT partition (no `yakogl`, no `boot.scr`) and a power cycle with nothing typed:
the console showed the jog image's frames again (`jog: frames=300`). Nothing
else was written to the eMMC and nothing to U-Boot's environment.

## Files

- `slice.txt`, `cases.tsv`: the slice.
- `console.txt`, `console-2.txt`, `console-3.txt`, `console-4.txt`: the
  consoles of boots 1 to 4 without the dump's rows and the pieces of rows a
  loss left; the dump's `begin` and `end` lines that arrived are kept. The
  dumps, the PNG files and the noise bytes of the rate changes are not committed.
