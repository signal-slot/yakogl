<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Raspberry Pi 5: the glmark2-es2 pictures, looked at by eye

The Pi 5's column of `tools/cts/glmark2-pictures.txt` was judged by value only.
This note is the record of looking at each scene picture of the Raspberry Pi 5
(BCM2712, V3D 7.1, back end `gpu-v3d71`), without a camera, from the image's
own frame dump, as `pi4-glmark2-pictures-by-eye.md` does for the Pi 4. A scene
without a row below has not been looked at yet.

## How

- Every image is built from one origin/main commit,
  `f521b3ae963c37312a16561a3e1b209ea62800c8`; the sessions that add rows use
  the same commit.
- `tools/cts/pi5-glmark2-dumps.sh` builds and runs them: a Pi 5 GM image with
  `CONFIG_GLMARK2_FRAME_DUMP=y` and one scene in `CONFIG_GLMARK2_ARGS`, one
  image and one reboot per scene (`tools/board.sh pi5 run`, the one-shot
  tryboot; the watchdog brings the board back to Linux). The Pi 5 image has no
  window: it runs `--off-screen`, and the dump is glmark2's own 800x600
  framebuffer, so nothing here says what a display would show.
- The frame is printed as `glmark2-fb:` lines on the UART
  (`driver/docs/glmark2.md`, "The frame dump") and decoded with
  `tools/cts/glmark2-fb.py`, which checks the row crc16s, the frame crc32 and
  the scene's `glmark2-picture` line. Only a dump with every row good is
  judged; a damaged dump is rerun, pixels are never patched.
- The console reaches `tools/board.sh` as a file (`BOARD_CONSOLE_LOG`, "The pi5
  console file" in its header): while the farm leases the console, its serial
  MCP server holds the bridge's one client, so
  `tools/cts/imx8mp-glmark2-console-relay.py` reads that server about once a
  second and appends the bytes to the file. The forwarded bridge port answers
  "busy" once the MCP server is connected.
- Each decoded picture is opened and compared with the upstream glmark2
  picture on Mesa llvmpipe made by `tools/cts/glmark2-host-ref.sh` (Mesa
  26.2.1, built on the session machine), side by side and through
  `tools/cts/glmark2-picdiff.py`. Animated scenes are compared by content
  only.
- The records are `records/pi5/<YYYYMMDD-HHMM>-<label>-<sha8>/` (gitignored,
  kept on the session machine, which does not outlive the session); the
  record column names where each dump was kept, not a file in the tree.

## Verdicts

| scene | verdict | what was looked at | origin/main commit | record |
|---|---|---|---|---|
| [build] use-vbo=false | right | The rearing horse, lit grey on black, in the same pose and shading as llvmpipe: the mane, the raised forelegs, the tail and the hind legs whole; no missing or stray triangles from the client-side arrays, no holes. Against llvmpipe only single pixels on the silhouette and the shading edges are more than 24 levels off, and every probe is equal. | f521b3ae | records/pi5/20261229-1458-gm01-build-d40c87c1 |
| [build] use-vbo=true | right | The same horse drawn from VBOs: the same picture as use-vbo=false and as llvmpipe's (again only single pixels on the silhouette more than 24 levels off, every probe equal); no index or attribute mix-up. | f521b3ae | records/pi5/20261229-1508-gm02-build-a05e5129 |
| [texture] texture-filter=nearest | right | The wood crate (the plank front, the frame and the side panel) sampled by nearest texel: crisp grain, knots and nail heads where llvmpipe has them, no blur, no swapped, mirrored or missing face. Against llvmpipe a fine speckle lies over the whole crate, strongest at the plank gaps: nearest filtering picks the other of two texels at a tie, and most of the far-off pixels equal a neighbouring pixel of the reference. The five probes are the AM62P's (checked by eye) exactly; the Pi 4 takes llvmpipe's side of more of these ties. | f521b3ae | records/pi5/20261229-1515-gm03-texture-056670d3 |
| [texture] texture-filter=linear | right | The same crate bilinearly filtered: smooth grain, no texel blocks, no seam between the planks and the frame; no pixel more than 24 levels from llvmpipe's and every probe within one level. | f521b3ae | records/pi5/20261229-1522-gm04-texture-d4a5ce3a |
| [texture] texture-filter=mipmap | right | The crate through its mipmap chain: the grain as in the linear picture and even over the whole crate; no shimmer, no band, seam or tile of a wrong level, no garbage tile, no black face. The difference against llvmpipe is a uniform haze of under one level with a few single pixels at the plank gaps, so the level selection and the blend between levels agree with llvmpipe's. | f521b3ae | records/pi5/20261229-1530-gm05-texture-cea5488b |
| [shading] shading=gouraud | right | The blue cat lit per vertex: the soft highlight along the back and flank, the dark underside and chest, the eyes, nose and ears where they belong, the tail curled in front. The same pose as llvmpipe, only single pixels on the silhouette more than 24 levels off, the probes within one level. | f521b3ae | records/pi5/20261229-1537-gm06-shading-13b61a40 |
| [shading] shading=blinn-phong-inf | right | The glossy cat with the white specular spots on the ear, cheek, eye, back, flank, tail and paws in the same places and sizes as llvmpipe; the difference is faint speckle at the highlight fringes and the silhouette, the probes within four levels. The first run of this scene stopped before the reboot (an ssh timeout while the board was still booting; nothing was staged) and was started again once. | f521b3ae | records/pi5/20261229-1546-gm07-shading-a4ab4821 |
| [shading] shading=phong | right | The glossy cat lit per pixel: the bright specular spots on the flank, back, tail, ears, face and paws, with the smooth falloff around them; no banding, no black or saturated patch, no facets. The llvmpipe picture of this session stands one rotation step away (a thin rim along the whole silhouette and the highlights displaced by a few pixels; its top-right probe falls on the ear), so it is compared by content. The Pi 5's five probes are the Pi 4's (checked by eye) exactly. | f521b3ae | records/pi5/20261229-1554-gm08-shading-06e0fb14 |
| [shading] shading=cel | right | The green cat in flat tones: the pale highlight patches on the ears, eyes, nose, flank, tail and paws, the dark band under the chin, behind the back and inside the tail, the black outline gaps at the right ear and eye, all with the same band edges as llvmpipe; no missing step, no gradient where a step should be. Only single pixels on the band edges and the silhouette are more than 24 levels off, every probe is equal. | f521b3ae | records/pi5/20261229-1741-gm09-shading-2e267b2e |
| [bump] bump-render=high-poly | right | The grey rock drawn from the high-polygon model: the same fine relief, the lit upper right, the bright facet in the middle and the dark lower left, in llvmpipe's pose; no missing or stray triangles, no holes or cracks. The difference is a faint trace of the facet edges and single silhouette pixels, the probes within two levels. | f521b3ae | records/pi5/20261229-1754-gm10-bump-0c6a1c0e |
| [bump] bump-render=normals | right | The low-polygon rock lit through its normal map: the pitted relief over the flat faces, the lit upper right and the dark lower left; no flat-shaded rock (normal map not sampled), no inverted or noisy relief, no seam beyond the model's own facet edges. The first llvmpipe picture, drawn while the machine was building, stood one rotation step away; against a second one drawn on the idle machine the pose is the same, every probe is equal and next to no pixel is more than 24 levels off. | f521b3ae | records/pi5/20261229-1802-gm11-bump-d32fdea5 |
| [bump] bump-render=height | right | The low-polygon rock with its relief from the height map: the same bumps and pits, softer facet edges than the normals picture as on llvmpipe, the lit upper right and the dark lower left; no flat-shaded rock (height map not sampled), no stair steps or noise in the relief. Both llvmpipe pictures of the session stand a fraction of a rotation step away (a thin rim on the silhouette and the bright facet's edge, where the centre probe falls); the second, drawn on the idle machine, is the closer one. | f521b3ae | records/pi5/20261229-1809-gm12-bump-4e7878ad |
| [effect2d] kernel=0,1,0;1,-4,1;0,1,0; | right | The Linaro logo through the 3x3 Laplacian: black except the faint thin outlines of the lettering and the squares, as on llvmpipe; no unfiltered logo, no white or saturated edge, no shift. No pixel is more than 24 levels from llvmpipe's and the mean difference rounds to nothing. The dump script passes the kernel's `;` escaped, so the image runs this kernel (its info string on the console says so). | f521b3ae | records/pi5/20261229-1820-gm13-effect2d-11094cec |
| [effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1; | right | The Linaro logo on white through the box blur: the grey lettering, the green squares and the red, pink and purple squares with softened edges, as on llvmpipe; no shift, no dark or bright border, no unblurred band. No pixel is more than 24 levels from llvmpipe's, every probe is equal. | f521b3ae | records/pi5/20261229-1827-gm14-effect2d-e31c0f2e |
| [pulsar] light=false:quads=5:texture=false | right | The five spinning quads with their red, green, blue and white vertex-colour gradients blended over each other on black, as on llvmpipe; no missing quad, no wrong blend order, no opaque quad. Animated: the quads stand within a rotation step of llvmpipe's two pictures, the difference lies on the quad edges and the thin edge-on quad only, the probes within one level. | f521b3ae | records/pi5/20261229-1834-gm15-pulsar-c280b3ca |
| [desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4 | right | The Linaro desktop with the four translucent "Tux" windows, and the desktop blurred behind each of them: the "n", "a" and "r" through the upper right window, the back window's edge, its Tux and the "L" through the front left one, the red, purple, pink and green squares through the lower one, and the back left window over plain white; the same edges are sharp outside the windows. No unblurred, black or garbage window background, no seam at a window's border. Animated, so compared by content. The blur is narrower across horizontal edges than across vertical ones; llvmpipe's is too, and the edge profiles of a green square agree within a few levels in both directions. The bottom-left probe falls on the white belly of the lower window's Tux and the area around it is that window, clean. | f521b3ae | records/pi5/20261229-1841-gm16-desktop-8b1604ca |
| [desktop] effect=shadow:windows=4 | right | The same desktop and four translucent windows, the desktop sharp behind them as on llvmpipe, each window with its soft black drop shadow along the right and bottom edges, also where the front left window lies over the back one; no missing, hard-edged or misplaced shadow. Animated, so compared by content; the shadow falls from black to white over the same distance as llvmpipe's to the right and downwards. The bottom-left probe falls on the white belly of the lower window's Tux and the area around it is that window, clean. | f521b3ae | records/pi5/20261229-1849-gm17-desktop-1fcf8138 |
