<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# i.MX 8M Nano EVK: the 33 glmark2-es2 pictures, looked at one by one, at 67fab7af

Plan #598 item glmark2-pictures-session, issue #7 (ROADMAP stage 5). Measured
on the NXP i.MX 8M Nano EVK (8MNANOD4-EVK, Vivante GC7000UL rev 0x6203) on
2026-12-30, 11:23 to 17:18 UTC (host clock). The image sends each scene's last
frame over the serial console (`CONFIG_GLMARK2_FRAME_DUMP=y`); every frame was
decoded to a PNG and opened.

**Result: 32 right, 1 wrong, 0 not seen.** The wrong one is `[shadow]`: the
image counts it as passed, but the horse's cast shadow is missing and the
floor is covered with scattered dark blocks.

## Verdicts

"Seen" is what the picture shows, judged against Mesa llvmpipe's picture of the
same scene (`tools/cts/glmark2-host-ref.sh`, side by side with
`tools/cts/glmark2-picdiff.py`) and the descriptions in
`docs/notes/imx8mp-glmark2-pictures-by-eye.md` and
`docs/notes/pi4-glmark2-pictures-by-eye.md`. Animated scenes stop at another
moment than the reference, so they are judged by content. "Run" is the run the
judged frame came from, "crc32" the frame's, as the board printed it and as
decoded, "off" the share of pixels more than 24 levels from llvmpipe's.

| # | scene | verdict | seen | run | crc32 | off |
|---|---|---|---|---|---|---|
| 1 | `[build] use-vbo=false` | **right** | The rearing horse, lit grey on black, drawn from client-side arrays: whole body, legs, mane and tail in llvmpipe's pose, no missing or stray triangle. | 3 | `d7db5920` | 0.0% |
| 2 | `[build] use-vbo=true` | **right** | The same horse from VBOs, in llvmpipe's pose; no index or attribute mix-up, no hole. | 2 | `6128d338` | 0.0% |
| 3 | `[texture] texture-filter=nearest` | **right** | The wood crate sampled by nearest texel: planks, frame and nails as on llvmpipe; the difference is single pixels at texel boundaries. | 1 | `59981f02` | 0.1% |
| 4 | `[texture] texture-filter=linear` | **right** | The same crate filtered bilinearly: smooth grain, no texel blocks, no pixel more than 24 levels from llvmpipe. | 2 | `9e439b5f` | 0.0% |
| 5 | `[texture] texture-filter=mipmap` | **right** | The crate through its mipmap chain: slightly softer, even grain, no seam, band or wrong-level tile, no pixel more than 24 levels from llvmpipe. | 1 | `237a0876` | 0.0% |
| 6 | `[shading] shading=gouraud` | **right** | The blue cat lit per vertex: soft light on back, tail and paws, dark underside, eyes and ears in place. | 2 | `803485aa` | 0.0% |
| 7 | `[shading] shading=blinn-phong-inf` | **right** | The glossy cat with its white specular spots on flank, tail, cheek, ear and paws where llvmpipe has them. | 2 | `c7d74e0f` | 0.0% |
| 8 | `[shading] shading=phong` | **right** | The cat lit per pixel: small sharp highlights on flank, chest, foreleg and face, smooth falloff, no speckle. | 2 | `dfbecf87` | 0.1% |
| 9 | `[shading] shading=cel` | **right** | The green cat in flat tones: pale highlight bands, mid-green body, dark shadow band under chin and tail, the black outline parts of llvmpipe's picture. | 2 | `57330532` | 0.1% |
| 10 | `[bump] bump-render=high-poly` | **right** | The grey rock from the high-polygon model: fine relief, lit upper right, dark lower left, no crack or hole. | 2 | `41846db8` | 0.0% |
| 11 | `[bump] bump-render=normals` | **right** | The low-polygon rock with the relief of its normal map over the flat faces, in llvmpipe's pose and light; no stripes. | 2 | `2268fe92` | 0.0% |
| 12 | `[bump] bump-render=height` | **right** | The low-polygon rock with the relief of its height map; no steps or noise. | 2 | `aed95b3d` | 0.0% |
| 13 | `[effect2d] kernel=0,1,0;1,-4,1;0,1,0;` | **right** | Black with the thin dark outlines of the Linaro lettering and squares (the 3x3 Laplacian), as on llvmpipe. | 2 | `ea61874c` | 0.0% |
| 14 | `[effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;` | **right** | The Linaro logo on white, letters and coloured squares softened evenly by the 5x3 blur; no border, no shift. | 2 | `bc738248` | 0.0% |
| 15 | `[pulsar] light=false:quads=5:texture=false` | **right** | The spinning quads with their red, green, blue and white gradients blended over each other on black; a rotation step from llvmpipe. | 2 | `2435cb26` | 2.2% |
| 16 | `[desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4` | **right** | The Linaro desktop with four translucent Tux windows, the desktop behind each one blurred (the back Tux, the L, the purple square); the windows stand elsewhere than llvmpipe's. | 2 | `9139a20f` | 17.3% |
| 17 | `[desktop] effect=shadow:windows=4` | **right** | The same desktop and windows, each with its soft black drop shadow along the right and bottom edges; the windows stand elsewhere than llvmpipe's. | 2 | `5be75578` | 11.8% |
| 18 | `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map` | **right** | The corrugated 200-column grid, blue triangles with white wireframe, whole ridges; no spike, torn or stale row. | 1 | `908f807e` | 0.2% |
| 19 | `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata` | **right** | The same grid updated through glBufferSubData; no torn or stale vertices; an animation step from llvmpipe. | 2 | `2633e6c5` | 11.3% |
| 20 | `[buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map` | **right** | The same grid from the interleaved buffer; colours and wire where they belong; an animation step from llvmpipe. | 1 | `88db0efe` | 9.6% |
| 21 | `[ideas] speed=duration` | **right** | The white "ideas in motion" lettering over the lit purple tube logo, tubes smooth, as on llvmpipe. | 2 | `4b74fc20` | 0.0% |
| 22 | `[jellyfish] <default>` | **right** | The translucent bell with its caustic light, the textured arms and the line tentacles over the blue gradient; an animation step from llvmpipe. | 1 | `12bb5f1e` | 13.0% |
| 23 | `[terrain] <default>` | **right** | Grass and soil textured hills, far hills blurred and near ones sharp, cream sky; no seam, hole, black or garbage tile; another moment than llvmpipe's. | 2 | `d5d27d03` | 36.9% |
| 24 | `[shadow] <default>` | **wrong** | WRONG: the horse is right, but its cast shadow is missing: the floor is covered with scattered dark blocks where llvmpipe (and the X2 and Pi 4) show one clean horse-shaped shadow. | 1 | `dda865f6` | 10.9% |
| 25 | `[refract] <default>` | **right** | The glass bunny with the lit environment refracted through its body on black, as on llvmpipe; a step apart in the animation. | 2 | `df1b2aa6` | 5.2% |
| 26 | `[conditionals] fragment-steps=0:vertex-steps=0` | **right** | The waved grey grid with black cell borders and light-to-dark arcs from the lower left; no missing cell. | 1 | `fa7c2d63` | 1.4% |
| 27 | `[conditionals] fragment-steps=5:vertex-steps=0` | **right** | The waved grid, every cell filled with the fine grey noise and the darker diagonal patches as on llvmpipe; no flat or black cell; an animation step apart. | 2 | `7a6f9e5e` | 10.5% |
| 28 | `[conditionals] fragment-steps=0:vertex-steps=5` | **right** | The grid with the shaded arcs and cell borders, vertices displaced into llvmpipe's wave; no torn cell. | 2 | `3ab4aa49` | 0.5% |
| 29 | `[function] fragment-complexity=low:fragment-steps=5` | **right** | The waved grid, every cell filled with concentric rings and their moire; no flat or black cell; the fine rings alias differently from llvmpipe, as on the X2 and Pi 4. | 1 | `6befa3be` | 3.8% |
| 30 | `[function] fragment-complexity=medium:fragment-steps=5` | **right** | The same ring-and-moire cells; no flat or black cell, no triangle missing; a step from llvmpipe. | 1 | `fcdc7c96` | 6.7% |
| 31 | `[loop] fragment-loop=false:fragment-steps=5:vertex-steps=5` | **right** | The ring-and-moire cells with the vertices displaced by the vertex loop; no torn or black cell. | 2 | `c0e6d8b3` | 4.7% |
| 32 | `[loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5` | **right** | The same cells with a constant loop bound; no missing step, no black cell. | 1 | `58c3ff22` | 2.9% |
| 33 | `[loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5` | **right** | The same cells with a uniform loop bound: the picture of row 32; no black cell. | 1 | `22851670` | 4.7% |

`tools/cts/glmark2-fb.py --rundir` printed
`glmark2-fb: <#>.out: 800x600 crc32 <crc32> ok` for each of the 33: 600 of 600
rows good, the frame crc32 agrees, and the probes, crc16, crc16q and mean are
those of the scene's `glmark2-picture:` line. No pixel was patched.

## The wrong scene: `[shadow]`

- Drawn twice, in two boots (run 1 crc32 `dda865f6`, run 2 `c70dcb6e`), wrong
  the same way both times: the same kind of blocks on the floor, no silhouette.
- The probes miss it: all five are those of the i.MX8MP column. The mean is 35
  where the other boards of `tools/cts/glmark2-pictures.txt` have 34, and
  crc16q is `dad6` and `6080` where imx8mp, pi4 and mp2 have `afab`. The
  recorded run of this board (`2026-12-30-imx8mn-glmark2-59b844ac`) has mean 35
  and crc16q `3b1b`, so its shadow was probably wrong too.
- No GL error, no GPU reset, no refused draw.
- Not investigated here. The scene samples the depth buffer it has just
  rendered; the back end does that in place (the D24X8 view with a flush,
  `docs/notes/gc-depth-sample.md`), which was confirmed on the i.MX8MP's
  revision 0x6204 and not on this 0x6203. That is where to look first, not a
  finding.

## What ran

Commit `67fab7af7e56c4ad8fcc0ad0911d02b5822a9a9f` (origin/main), Zephyr
`af17c0c8aa2a`, Zephyr SDK 1.0.1, glmark2 `22c527cb0556` (2023.01). All images:
`west build -p always -b imx8m_nano_evk/mimx8mn6/a53 driver/samples/zephyr/glmark2`
with the options of `board-stage.sh imx8mn glmark2`, plus
`CONFIG_GLMARK2_FRAME_DUMP=y`, `CONFIG_GC_BOARD_WDOG_UNBOUNDED=y`, and a
devicetree overlay outside the tree that sets `&uart2` to
`current-speed = <57600>`. `tools/imx8mn-image-preflight.py`: PASS for each.
Build stamp on the console: `sample: build tree=67fab7af7 table=6c5b8a70`.

| run | `CONFIG_GLMARK2_ARGS` | `zephyr.bin` sha256 | how it ended |
|---|---|---|---|
| 1 | empty (the default 33) | `61b49fae8a401f45f43cae5b5d070eed851d98a9c5a035c40ba3b226f69f4e50` | by itself, all 33 scenes |
| 2 | the scenes run 1 had not brought over whole, and shadow, three rounds | `ed0d13ba5b47e93838a37593614b9f5cd6c797a7ab67228519e9871fdaae182a` | stopped by hand in the last scene of the first round |
| 3 | `[build] use-vbo=false`, three times | `ea94f3f4d4688c79b2b57f80e4b4bc812974b9c8b46e25149bc07b5c465784ad` | stopped by hand after the first dump |

The end lines of run 1, and the runner's verdict and phase lines:

```
glmark2: score 3: 33 scenes ran, 0 failed, 0 unsupported (33 list entries)
glmark2: 800x600, shown yes, GPU resets 0, GL errors recorded 0
glmark2: GL errors raised 0, draws that sampled an incomplete texture 0
glmark2: PASS
board.sh imx8mn glmark2 rc=4 verdict=died_after=render_step_carveout boot=uboot-loady row boot_verdict=done result=record:PROGRESS resets=absent record=594b0506,00000103,00000001,00000006 back_after=11456s
imx8mn-scan: verdict=done phases=console_open,waiting,spl_seen,prompt,typed,size_ok,crc_ok,go,end_line,reset_seen,jog_back
```

The `died_after` is the jog image's own records, scanned after the reset
(`2026-12-30-imx8mn-glmark2-59b844ac`). Runs 2 and 3 were cut, so theirs is
`rc=5 verdict=no_reset ... boot_verdict=no_reset`.

**The score and upstream's FrameTime are no result**: the dump's minutes count
in them, which makes this slice a variant (`variant=framedump`). `cases.tsv`
has the image's own `glmark2-frame:` time (run 1's, or the judged run's where
run 1's line was lost) and the by-eye verdict as status.

## The console link, and why 57600

At 115200 a first run (image sha256 `121e54ae...`, stopped after two and a
half scenes, no picture used) lost about a third of its rows. The farm's own
serial server, reading the same dump, lost a similar share, so the loss is at
the console adapter or its network, not in the runner. A pattern sent from
NXP's Linux lost 0 of 2851 lines in 50 s at 57600 and about 18 % in 30 s at
115200. Hence 57600: a scene then takes about 336 s, and run 1 took 3 h 11 min.
The link still had bad spells (stalls, twice of 61 s), which damaged 22 scenes
of run 1; runs 2 and 3 repeated those.

U-Boot stays at 115200. `tools/board.sh` ran unmodified, behind a small relay
on the session machine that put `sleep 8; ` in front of its `go` (visible in
the consoles) and switched the adapter's rate in that time by RFC 2217, and
back to 115200 while the image held before its reset.

## Boot route and cleanup

`IMX8MN_FROM=power tools/board.sh imx8mn linux` and a power cycle,
`tools/board.sh imx8mn stage <zephyr.bin>`, then per run
`IMX8MN_FROM=power RUN_BOUND=<s> tools/board.sh imx8mn run --staged <zephyr.bin> records/imx8mn glmark2`
and a power cycle. Between images the staged `/yakogl/zephyr.bin` was changed
in place from NXP's Linux (same size, only the differing bytes sent) and its
sha256 read back: the table's. Never `arm`.

At the end `tools/board.sh imx8mn disarm` (`disarm done`), a listing of the FAT
partition (no `yakogl`, no `boot.scr`) and a power cycle: the console showed
`jog: the Jog Display at 800x800` and its frames. Nothing else was written to
the eMMC and nothing to U-Boot's environment.

## Files

- `slice.txt`, `cases.tsv`: the slice.
- `console.txt`, `console-2.txt`, `console-3.txt`: the consoles of runs 1 to 3
  without the dump's rows, `begin` and `end` lines and without the pieces of
  rows a loss left; every `glmark2-picture:` line that arrived is kept. The
  dumps and the PNG files are not committed.
