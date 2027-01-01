<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: the 33 glmark2-es2 pictures, looked at one by one, at b4639cc2

Plan #598 item glmark2-onecommit-session, issue #7 (ROADMAP stage 5). Measured
on the NXP i.MX 8M Nano EVK (8MNANOD4-EVK, Vivante GC7000UL rev 0x6203) in the
night of 2026-12-31, from 22:45 UTC (host clock). The image sends each scene's
last frame over the serial console (`CONFIG_GLMARK2_FRAME_DUMP=y`); every frame
was decoded to a PNG and opened beside llvmpipe's. The timed run of the same
commit is `2026-12-31-imx8mn-glmark2-b4639cc2`.

**Result: 33 right, 0 wrong, 0 not judged.** `[shadow]`, wrong at 67fab7af,
is right: one clean horse-shaped shadow.

**The plain image's two boots at this commit were not clean**: the GPU hung in
`[loop] fragment-loop=false` and was reset (the other slice). Run 1 here drew
that scene without a hang, and its picture is right.

## Verdicts

Judged against Mesa llvmpipe's picture of the same scene
(`tools/cts/glmark2-host-ref.sh`, Mesa 26.2.1; side by side with
`tools/cts/glmark2-picdiff.py`). Animated scenes stop at another moment than
the reference, so they are judged by content. "Run" is the run the judged frame
came from, "crc32" the frame's as the board printed it, "lost" the rows of 600
that the console link lost (drawn magenta, never patched), "off" the share of
the other pixels more than 24 levels from llvmpipe's.

| # | scene | verdict | seen | run | crc32 | lost | off |
|---|---|---|---|---|---|---|---|
| 1 | `[build] use-vbo=false` | **right** | The rearing horse, lit grey on black, drawn from client-side arrays, in llvmpipe's pose; no missing or stray triangle. | 2 | `34db4551` | 0 | 0.0% |
| 2 | `[build] use-vbo=true` | **right** | The same horse from VBOs, in llvmpipe's pose; no hole. | 2 | `15038077` | 0 | 0.0% |
| 3 | `[texture] texture-filter=nearest` | **right** | The wood crate sampled by nearest texel: planks, frame and nails as on llvmpipe; the difference is single pixels at texel boundaries. | 2 | `8d26b85e` | 0 | 0.4% |
| 4 | `[texture] texture-filter=linear` | **right** | The same crate filtered bilinearly: smooth grain, no texel blocks. | 2 | `3bfc2d5a` | 0 | 0.0% |
| 5 | `[texture] texture-filter=mipmap` | **right** | The crate through its mipmap chain: even grain, no seam, band or wrong-level tile. | 2 | `b7543db7` | 0 | 0.0% |
| 6 | `[shading] shading=gouraud` | **right** | The blue cat lit per vertex, as on llvmpipe; the lost rows are black background above it. | 1 | `cdbd4c79` | 79 | 0.0% |
| 7 | `[shading] shading=blinn-phong-inf` | **right** | The glossy cat with its white specular spots where llvmpipe has them. | 1 | `cbca384c` | 0 | 0.0% |
| 8 | `[shading] shading=phong` | **right** | The cat lit per pixel, small sharp highlights, smooth falloff. | 1 | `8ea09ed3` | 27 | 0.1% |
| 9 | `[shading] shading=cel` | **right** | The green cat in flat tones with pale highlight bands and the dark shadow bands of llvmpipe's picture. | 1 | `4f5861d2` | 0 | 0.2% |
| 10 | `[bump] bump-render=high-poly` | **right** | The grey rock from the high-polygon model, fine relief, no crack or hole. | 1 | `7c94c60d` | 3 | 0.0% |
| 11 | `[bump] bump-render=normals` | **right** | The low-polygon rock with the relief of its normal map; the lost rows are background. | 1 | `01e7f712` | 23 | 0.0% |
| 12 | `[bump] bump-render=height` | **right** | The low-polygon rock with the relief of its height map; the lost rows are background. | 1 | `0939117c` | 16 | 0.0% |
| 13 | `[effect2d] kernel=0,1,0;1,-4,1;0,1,0;` | **right** | Black with the thin outlines of the lettering and squares (the 3x3 Laplacian), as on llvmpipe. | 1 | `ea61874c` | 0 | 0.0% |
| 14 | `[effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;` | **right** | The Linaro logo on white, letters and squares softened evenly by the blur. | 1 | `bc738248` | 38 | 0.0% |
| 15 | `[pulsar] light=false:quads=5:texture=false` | **right** | The spinning quads with their colour gradients blended over each other on black; a rotation step from llvmpipe. | 1 | `7957297b` | 13 | 3.1% |
| 16 | `[desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4` | **right** | The Linaro desktop with four translucent windows, the desktop behind each blurred; the windows stand elsewhere than llvmpipe's. | 1 | `ad36fbef` | 0 | 8.2% |
| 17 | `[desktop] effect=shadow:windows=4` | **right** | The same desktop and windows, each with its soft drop shadow; the windows stand elsewhere than llvmpipe's. | 1 | `fb421358` | 13 | 8.2% |
| 18 | `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map` | **right** | The corrugated 200-column grid, blue with white wireframe, whole ridges; an animation step from llvmpipe. | 1 | `8340719b` | 31 | 10.6% |
| 19 | `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata` | **right** | The same grid updated through glBufferSubData, no torn or stale part; an animation step from llvmpipe. | 1 | `8f06d810` | 0 | 8.5% |
| 20 | `[buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map` | **right** | The same grid from the interleaved buffer, colours and wire where they belong; an animation step from llvmpipe. | 2 | `430f074a` | 0 | 9.1% |
| 21 | `[ideas] speed=duration` | **right** | The white "ideas in motion" lettering over the lit purple tube logo, tubes smooth, as on llvmpipe; the background is 010101 where llvmpipe has 000000, not visible. | 2 | `12ee0ac5` | 0 | 0.0% |
| 22 | `[jellyfish] <default>` | **right** | The translucent bell with its caustic light, arms and tentacles over the blue gradient; an animation step from llvmpipe. | 1 | `9f95c08c` | 0 | 15.9% |
| 23 | `[terrain] <default>` | **right** | The textured hills under the cream sky, no hole and no garbage tile; another moment than llvmpipe's. | 1 | `5fb9fe3a` | 40 | 35.2% |
| 24 | `[shadow] <default>` | **right** | The horse and one clean horse-shaped shadow on the floor, as on llvmpipe: none of the scattered dark blocks of 67fab7af. | 1 | `6fe0a97a` | 1 | 0.1% |
| 25 | `[refract] <default>` | **right** | The glass bunny with the lit environment refracted through its body; an animation step from llvmpipe. | 1 | `24d07852` | 8 | 3.1% |
| 26 | `[conditionals] fragment-steps=0:vertex-steps=0` | **right** | The waved grey grid with black cell borders and light-to-dark arcs; no missing cell. | 1 | `4cbf95f0` | 25 | 0.2% |
| 27 | `[conditionals] fragment-steps=5:vertex-steps=0` | **right** | The waved grid, every cell filled with the fine grey noise as on llvmpipe; no flat or black cell. | 1 | `e24a9026` | 7 | 3.6% |
| 28 | `[conditionals] fragment-steps=0:vertex-steps=5` | **right** | The grid with the shaded arcs and cell borders, vertices displaced into llvmpipe's wave; the lost rows are single ones, the cells show between them. | 1 | `b791d525` | 67 | 5.0% |
| 29 | `[function] fragment-complexity=low:fragment-steps=5` | **right** | The waved grid, every cell filled with the ring pattern; no flat or black cell. The fine rings alias differently from llvmpipe. | 2 | `e394b645` | 0 | 5.7% |
| 30 | `[function] fragment-complexity=medium:fragment-steps=5` | **right** | The waved grid, every cell filled with the ring pattern; no flat or black cell. The fine rings alias differently from llvmpipe. | 1 | `be1d2482` | 40 | 7.4% |
| 31 | `[loop] fragment-loop=false:fragment-steps=5:vertex-steps=5` | **right** | The ring cells with the vertices displaced; no torn or black cell. No hang in this boot (the plain run's two boots hung in this scene). | 1 | `3897873d` | 40 | 7.8% |
| 32 | `[loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5` | **right** | The same cells with a constant loop bound; no black cell. | 1 | `21d498b4` | 40 | 6.5% |
| 33 | `[loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5` | **right** | The same cells with a uniform loop bound; in the lower quarter most rows are lost, the cells are visible in the rows between. | 1 | `964bbc73` | 138 | 9.2% |

Where "lost" is 0 the decoded frame has the board's crc32. Where it is not, the
verdict covers the rows that arrived.

## What ran

Commit `b4639cc2ee3bf1499d0143c9ee1982407542759b` (origin/main's tip when the
work started; `6ebef51dc`, the `[shadow]` fix, is its ancestor), Zephyr
`af17c0c8aa2a`, Zephyr SDK 1.0.1, glmark2 `22c527cb0556` (2023.01). Both images:
the options of `tools/cts/board-stage.sh imx8mn glmark2`, plus
`CONFIG_GLMARK2_FRAME_DUMP=y`, `CONFIG_GC_BOARD_WDOG_UNBOUNDED=y` and a
devicetree overlay outside the tree that sets `&uart2`'s `current-speed`.
`tools/imx8mn-image-preflight.py`: PASS for each.

| run | `CONFIG_GLMARK2_ARGS` | console | build stamp | `zephyr.bin` sha256 |
|---|---|---|---|---|
| 1 | empty (the default 33) | 230400 | `b4639cc2e` | `9d4d48126c1396c00b8dcc69619e314f6e8ccc260324817bede4c8176c08a7e5` |
| 2 | the 8 scenes whose frames run 1 had lost too much of, two rounds | 115200 | `7b8dea329` | `ba95332798566dc6867a9a54101a55a371d1ecfe705a71d64077d24019744b5f` |

Run 2's stamp is not `b4639cc2e` because it was built after the plain slice had
been committed: `7b8dea329` is b4639cc2 plus the directory
`tools/cts/log/2026-12-31-imx8mn-glmark2-b4639cc2/` and nothing else
(`git diff --stat b4639cc2 7b8dea329`), so the sources built are b4639cc2's.

Run 1's end lines and the runner's verdict line:

```
glmark2: score 14: 33 scenes ran, 0 failed, 0 unsupported (33 list entries)
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0
glmark2: GL errors raised 0, draws that sampled an incomplete texture 0
glmark2: PASS
board.sh imx8mn glmark2-dump3 rc=0 verdict=done boot=uboot-loady row boot_verdict=done result=record:GLMARK2 resets=absent record=594b120e,fc3f000e,6184003f,00258320 back_after=3139s unsupported=0
```

Run 2 was stopped on purpose by a power cycle after its first round: all eight
frames had arrived whole. It therefore has no end lines, and the runner's
verdict line is that of a cut run (its record is the image's render step
marker, not a fault):

```
board.sh imx8mn glmark2-repeat rc=4 verdict=died_after=render_step_enter boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b050d,00000101,00000135,0000000d back_after=1459s
```


**The score and upstream's FrameTime are no result**: the dump's time counts in
them, which makes this slice a variant (`variant=framedump`). `cases.tsv` has
the image's own `glmark2-frame:` time of the judged run and the by-eye verdict
as status.

## The dump and the link

The dump is the raw one, a base64 line a row (about 1.9 MB a scene). The
compressed rows (b85d652fe) are not in b4639cc2: they were reverted
(6cfc45fe8). The frames were decoded with the decoder of b85d652fe, which reads
the raw form too and decodes all dumps of one log (`--all`).

The runner talked to the adapter through a relay on the session machine, which
switched the adapter's rate after the runner's `go` and sent the runner's keys
from before the power came on. Short patterns lost nothing at 57600, 115200 and
230400, but in run 1 the network path to the adapter stalled for seconds at a
time and whole blocks of rows were lost, most in the first five scenes.

## Boot route and cleanup

**Both images were read from the board's eMMC, and their start was typed at
U-Boot's prompt**; neither started by itself. Per image: NXP's Linux by
`tools/board.sh imx8mn linux` and a power cycle, `tools/board.sh imx8mn stage
<zephyr.bin>` (the sha256 read back is the table's), then
`IMX8MN_FROM=power tools/board.sh imx8mn run --staged <zephyr.bin>
records/imx8mn <name>` and a power cycle; the runner typed `fatload`, `crc32`,
`dcache off`, `icache off`, `go 0x60000000`. Never `arm`.

At the end: NXP's Linux, `tools/board.sh imx8mn disarm` (`disarm done`), a
listing of the FAT partition (no `yakogl`, no `boot.scr`), and a power cycle
with no key sent: the console showed `jog: the Jog Display at 800x800` and its
frames. Nothing else was written to the eMMC, and nothing to U-Boot's
environment. Before the plain run the partition still held a frame-dump image of
tree 787f64b9f, taken to be from this item's first, interrupted session; it was
removed the same way.

## Files

- `slice.txt`, `cases.tsv`: the slice.
- `console.txt`, `console-2.txt`: the consoles of runs 1 and 2 without the
  dump's rows, begin and end lines and without the pieces of rows a loss left;
  control bytes removed. The few garbled lines after `go` in `console.txt` are
  the switch to 230400. The dumps and the PNG files are not committed.
