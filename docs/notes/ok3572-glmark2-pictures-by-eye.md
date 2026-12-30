<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Forlinx OK3572-C (RK3572, Mali-G310): the glmark2-es2 pictures, looked at by eye

Every default glmark2-es2 scene of the OK3572-C's Zephyr image was looked at as a
frame dump of its last frame, decoded to a PNG, and judged against what the
scene should draw and against the other boards' columns of
`tools/cts/glmark2-pictures.txt`. This note holds the verdict of each scene, the
record it rests on and how the pictures were read. The `ok3572` column of that
table is made from the same runs, a row only for a scene found right (issue
#27010; ROADMAP stage 5, issue #7).

## How

- One image per scene, built from the origin/main commit that the `ok3572` rows
  of `tools/cts/glmark2-pictures.txt` name (the commit of the board's glmark2
  slice `tools/cts/log/2026-12-27-ok3572-glmark2-6ca37a73-snir/` and of the
  default run) by `tools/cts/ok3572-glmark2-dumps.sh --build --src <clean
  checkout of that commit>`: board `ok3572_c`,
  `CONFIG_GLMARK2_FRAME_DUMP=y` and the scene alone in `CONFIG_GLMARK2_ARGS`
  (`driver/docs/glmark2.md`, "The frame dump"). Every scene is from the
  default compile path except `[terrain]`, whose fragment shader the default
  path refuses at this commit: its image is the shader NIR one
  (`--snir`, `CONFIG_YAKOGL_MALI_SHADER_NIR=y`, checked in its `.config`).
- The image brings no display up (`board_ok3572_c.c`: 'screen none'), so the
  HDMI capture of the board cannot show a scene. The picture is the dump the
  image prints on the debug UART after the scene's last `update()`.
- Each image ran through `tools/cts/ok3572-glmark2-dumps.sh --run --batch 1`,
  that is `tools/board.sh ok3572-c chain` with one row a chain: the image is
  staged under `/userdata/yakogl`, Linux reboots, the helper types the
  one-shot at U-Boot's prompt (`docs/notes/ok3572-c-uboot-route.md`), the
  image ends in its PSCI reset and Linux comes back; the stage is removed.
  Nothing was written on the board outside `/userdata`, nothing was stored in
  U-Boot, and the board was left on its Linux with `/userdata/yakogl` empty,
  as it was found. The console was the raw bridge (`BOARD_UART`), not the
  farm's serial server.
- `tools/cts/ok3572-glmark2-dumps.sh --png` decoded each run's `console.txt`
  with `tools/cts/glmark2-fb.py`. For a clean dump it checks every row's
  crc16 and the frame's crc32, then recomputes the probes, crc16, crc16q and
  mean from the pixels and compares them with the image's own
  `glmark2-picture:` line.
- The PNGs were read one by one. With no llvmpipe build on the session's
  machine (`tools/cts/glmark2-host-ref.sh` needs the host's EGL and GLES
  development files), the references were what each scene draws and the
  values of the other boards' columns (`mali`, the NanoPC-T6's Mali-G610 on
  the same back end; `am62p`, looked at on its panel; `pi4`, `pi5`, and
  `imx8mp`, looked at by eye on the X2), with the verdicts of
  `docs/notes/imx8mp-glmark2-pictures-by-eye.md` and
  `docs/notes/pi4-glmark2-pictures-by-eye.md` for the look of each scene.
- The records are `records/ok3572-c/gm-dumps-6ca37a73/<YYYYMMDD-HHMM>-<label>-<sha8>/`
  (gitignored, kept on the session machine); the `meta.txt` of each names
  the image's tree. No board address, UART path or credential is
  written here or in a row.

## Dumps the console bridge cut

The bridge that carries the board's 1500000-baud console lost a short
stretch of output at a time during the dumps: in a damaged dump the
`glmark2-fb:` rows stop for a moment and resume with the rows of that
stretch missing, while the dump's total time is unchanged; so
the bytes were dropped before they reached the session machine, not
delayed. The cut rows fail their own crc16 or are absent, and
`glmark2-fb.py` paints them magenta and refuses the dump. A damaged scene
was run again (no pixel was ever patched); cuts were frequent while the
session machine was also building the images and rarer once it was not.

A scene with no clean dump after its reruns was judged on its least damaged
run in which the three probe rows (150, 300, 450) are whole: every row
shown was checked by its own crc16, the magenta bands are named in the
table, and the five probe pixels of the dump equal the probes of the image's
`glmark2-picture:` line (which the board computes from the whole frame
before the dump). Such a scene's row in the column is that line, from that
run.

## Verdicts

The commit of every image is in the `ok3572` rows of
`tools/cts/glmark2-pictures.txt`, beside the record. Route `dump` is a clean dump (every row
and the frame crc32 good, the picture line agreeing); `dump, rows N-M cut`
names the rows the bridge cut in the run that was looked at.

| Scene | Verdict | What the picture shows | Route | Record |
|---|---|---|---|---|
| `[build] use-vbo=false` | right | The rearing horse, grey, smooth diffuse light from the upper left, on black. | dump | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0246-gm01-build-9619f352` |
| `[build] use-vbo=true` | right | The same horse in the same pose and shading as use-vbo=false. | dump | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0312-gm02-build-507ca27c` |
| `[texture] texture-filter=nearest` | right | The wooden crate face, the grain sharp-edged, dimly lit, on black; probes as am62p and pi5. | dump | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0443-gm03-texture-78e5ec6c` |
| `[texture] texture-filter=linear` | right | The crate face linearly filtered, dimly lit, on black; probes within a level of am62p and pi5. | dump | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0444-gm04-texture-6196c064` |
| `[texture] texture-filter=mipmap` | right | The crate face with plank grain and nail heads, dimly lit, on black; probe tl lit as am62p, pi5 and the X2. | dump | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0317-gm05-texture-072db708` |
| `[shading] shading=gouraud` | right | The blue cat, smoothly Gouraud-shaded with no highlight, on black. | dump | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0446-gm06-shading-3425686c` |
| `[shading] shading=blinn-phong-inf` | right | The blue cat with a broad white specular sheen from the infinite light, on black. | dump, rows 55-80 cut | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0321-gm07-shading-196d9b4a` |
| `[shading] shading=phong` | right | The blue cat with small, sharp white Phong highlights on its flank and paws, on black. | dump, rows 123-148 cut | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0322-gm08-shading-501d2125` |
| `[shading] shading=cel` | right | The cat in flat green bands: a dark-green shadow band and pale highlight patches, on black. | dump | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0324-gm09-shading-8d27cee4` |
| `[bump] bump-render=high-poly` | right | The asteroid as the high-poly mesh, its small facets lit from the upper right, on black. | dump | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0452-gm10-bump-7cf771d6` |
| `[bump] bump-render=normals` | right | The asteroid lit through its normal map: the low-poly faceted outline with the map's fine relief, lit upper right and dark lower left; crc16q as am62p's. | dump, rows 30-57 and 103-128 cut | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0454-gm11-bump-72c7d32f` |
| `[bump] bump-render=height` | right | The asteroid with the height map's relief, lit from the upper right, on black. | dump | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0329-gm12-bump-8869b613` |
| `[effect2d] kernel=0,1,0;1,-4,1;0,1,0;` | right | The Laplacian edge picture: faint outlines of the Linaro letters and squares on black. | dump | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0456-gm13-effect2d-150a045c` |
| `[effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;` | right | The Linaro picture softened by the 5x5 box blur, on white. | dump | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0457-gm14-effect2d-9af456ff` |
| `[pulsar] light=false:quads=5:texture=false` | right | The spinning quads with their vertex-colour gradients, blended translucent over each other, on black; probes as mali and am62p. | dump, rows 30-56 and 121-147 cut | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0511-gm15-pulsar-a721fa10` |
| `[desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4` | right | The Linaro desktop with four translucent Tux windows; the background behind them blurred (the L soft through the left windows), title bars and penguins sharp. | dump | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0344-gm16-desktop-c65b81ae` |
| `[desktop] effect=shadow:windows=4` | right | The desktop with four Tux windows, each with a soft black drop shadow below and right of it. | dump, rows 95-121 cut | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0350-gm17-desktop-1d0cceaf` |
| `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map` | right | The rippled blue grid mesh with its white wireframe, ridges running front to back, on black. | dump | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0516-gm18-buffer-c946c855` |
| `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata` | right | The same rippled mesh as update-method=map. | dump | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0518-gm19-buffer-14516d20` |
| `[buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map` | right | The same rippled mesh as the interleave=false scenes. | dump | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0520-gm20-buffer-5c268e79` |
| `[ideas] speed=duration` | right | The "ideas in motion" lettering over the lit purple tube logo, the background near-black (a level of haze, as on the Pi 4 and the X2). | dump | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0521-gm21-ideas-1350c1d2` |
| `[jellyfish] <default>` | right | The orange jellyfish with its caustic light, translucent bell and tentacles and the dark line strands, over the blue gradient. | dump, rows 373-376, 380 and 391-429 cut | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0420-gm22-jellyfish-953f29be` |
| `[terrain] <default>` | right | Rolling green hills with noise-textured moss, orange-brown in the hollows, fading into a pale cream sky; the mean within a few levels of am62p, pi4, pi5 and imx8mp (the probes move with the camera). Shader NIR image. | dump | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0508-gm23-terrain-045a1b18` |
| `[shadow] <default>` | right | The horse standing on the grey floor plane with its shadow cast on the floor, on black. | dump | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0423-gm24-shadow-6a6164d6` |
| `[refract] <default>` | right | The glass bunny refracting the environment, blue-violet with brown, on black. | dump | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0525-gm25-refract-493e74ae` |
| `[conditionals] fragment-steps=0:vertex-steps=0` | right | The tiled grid, each tile shaded, in concentric grey bands from the lower left corner, on black; probes as am62p, mali and pi5. | dump | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0429-gm26-conditionals-887b3062` |
| `[conditionals] fragment-steps=5:vertex-steps=0` | right | The tiled grid filled with the fine grey noise the fragment steps make; probes and mean as mali, within a level of am62p and pi5. | dump | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0527-gm27-conditionals-c764c076` |
| `[conditionals] fragment-steps=0:vertex-steps=5` | right | The tiled grid in concentric grey bands, the tile edges wavy from the vertex steps; probes as am62p and pi5. | dump | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0435-gm28-conditionals-66d848bd` |
| `[function] fragment-complexity=low:fragment-steps=5` | right | The tiled grid with each tile's moire rings; probes and mean as mali (mediump fp16), off am62p in tr and br as mali is. | dump | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0439-gm29-function-ab364a10` |
| `[function] fragment-complexity=medium:fragment-steps=5` | right | The tiled grid with moire rings as function low; no mali row to compare, off am62p in tr, bl and br by the same mediump spread as function low. | dump | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0441-gm30-function-8ea35bac` |
| `[loop] fragment-loop=false:fragment-steps=5:vertex-steps=5` | right | The tiled grid with moire rings as function low; probes as mali (mediump). | dump, rows 49-82 and 85-88 cut | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0501-gm31-loop-ea44e92f` |
| `[loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5` | right | The tiled grid with moire rings as fragment-loop=false; probes as mali (mediump). | dump, rows 84-110 cut | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0503-gm32-loop-bd8c180a` |
| `[loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5` | right | The tiled grid with moire rings as the other loop scenes; probes as mali's loop rows (mediump). | dump | `records/ok3572-c/gm-dumps-6ca37a73/20261228-0506-gm33-loop-bdd56b33` |

## What the values say beside the pictures

- The function and loop scenes read the probes of the `mali` column, not those
  of am62p, pi4 and pi5: the T6's triage put this down to mediump (fp16)
  evaluation on the Mali back end, and the OK3572's Mali-G310 reads the same
  bytes. The pictures are the same moire grid.
- The animated scenes (buffer, jellyfish, desktop, terrain) are sampled at
  their last frame, so the window, column or camera can sit elsewhere in
  another run: judge them by content and by the mean, not by a probe alone.
  Against the `ok3572` column the shader NIR slice of the same commit
  differs only in probes of buffer and jellyfish.
- `[terrain]` and `[refract]` run very slowly on this board, so
  their one-scene images end with `glmark2: FAIL rc=-5` and `board.sh`
  reports `verdict=failed` for both: glmark2's result for a scene that
  slow rounds to nothing. The picture line and the dump of each are whole;
  the speed is a matter for the shader work, not for the picture.
