<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# NanoPC-T6 (RK3588, Mali-G610): the glmark2-es2 pictures, looked at by eye

Every default glmark2-es2 scene of the NanoPC-T6 was looked at as a frame dump
of its last frame, decoded to a PNG, and judged against what the scene should
draw. This note holds the verdict of each scene and how the pictures were read.
The `mali` column of `tools/cts/glmark2-pictures.txt` is made from the same
run, a row only for a scene found right (ROADMAP stage 5, issues #7 and #33).

## How

- The record is the slice `tools/cts/log/2027-01-01-t6-glmark2-18f31577/`. Its
  `README.md` has the build, the commands, the checksums of each dump and the
  comparison with llvmpipe; its `slice.txt` names the commit.
- The program is glmark2-es2 on the board's own Armbian over panthor, built
  from origin/main with the shader NIR path
  (`tools/cts/mali-glmark2-build.sh`). It draws into an off-screen 800x600 EGL
  pbuffer: nothing reached a display, and the board was not started from our
  image, so nothing here says what a display would show.
- `FB_DUMP=1 tools/cts/mali-glmark2-session.sh` ran all the scenes twice, run
  A and run B, and decoded one PNG a scene after checking every row's crc16,
  the frame's crc32 and the scene's picture line.
- The PNGs of both runs were opened one by one at full size. The references
  were the descriptions in `docs/notes/ok3572-glmark2-pictures-by-eye.md` (the
  nearest GPU, on the same back end) and the pictures Mesa's llvmpipe draws
  (`tools/cts/glmark2-host-pose.sh`, `tools/cts/glmark2-host-ref.sh`).
- The PNGs are not committed. The rows of the `mali` column are the lines of
  run A, the slice's `pictures-A.txt`.

## Verdicts

Each verdict holds for both runs; the record of every row is the slice above.

| Scene | Verdict | What the picture shows |
|---|---|---|
| `[build] use-vbo=false` | right | The rearing horse, smoothly lit grey on black, drawn from client arrays; whole, no stray triangle, llvmpipe's pose. |
| `[build] use-vbo=true` | right | The same horse from VBOs, same pose and light. |
| `[texture] texture-filter=nearest` | right | The wooden crate face with sharp, unfiltered grain, dimly lit and fading to black at the lower left. |
| `[texture] texture-filter=linear` | right | The same crate face filtered bilinearly: smooth grain, same light. |
| `[texture] texture-filter=mipmap` | right | The same crate face through its mipmaps: planks and nail heads, a little softer, no seam or wrong level. |
| `[shading] shading=gouraud` | right | The lying blue cat, smooth light on back, tail and paws, dark chin and belly, no highlight. |
| `[shading] shading=blinn-phong-inf` | right | The blue cat with white sheens on flank, face, ears and paws and dark grey shadowed sides. |
| `[shading] shading=phong` | right | The blue cat with small, sharp white highlights on flank, chest, foreleg and face. |
| `[shading] shading=cel` | right | The cat in flat green bands: dark patches under chin and tail, pale highlights, black outline parts as on llvmpipe. |
| `[bump] bump-render=high-poly` | right | The grey asteroid from the high-polygon mesh, fine relief, lit from the upper right, dark at the lower left, no hole. |
| `[bump] bump-render=normals` | right | The asteroid with flat low-polygon facets and the fine relief of its normal map. |
| `[bump] bump-render=height` | right | The asteroid with the grainy relief of its height map and weaker facet edges. |
| `[effect2d] kernel=0,1,0;1,-4,1;0,1,0;` | right | Black with the thin, faint outlines of the Linaro letters and squares (the Laplacian kernel). |
| `[effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;` | right | The Linaro logo on white, letters and coloured squares evenly softened by the box kernel. |
| `[pulsar] light=false:quads=5:texture=false` | right | The crossing quads with red, green, blue and white gradients, blended translucent over each other on black. |
| `[desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4` | right | The Linaro desktop with four translucent Tux windows; what lies behind each window is blurred, title bars and penguins are sharp. |
| `[desktop] effect=shadow:windows=4` | right | The same desktop and windows, each with a soft black drop shadow along its right and bottom edges. |
| `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map` | right | The rippled blue grid with its white wireframe, whole ridges from front to back, no spike or stale row. |
| `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata` | right | The same rippled grid updated through glBufferSubData, whole, no torn part. |
| `[buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map` | right | The same rippled grid from the interleaved buffer, colour and wire where they belong. |
| `[ideas] speed=duration` | right | The white "ideas in motion" lettering over the lit purple tube logo, on black. |
| `[jellyfish] <default>` | right | The orange jellyfish: translucent bell with caustic light, textured arms and thin dark tentacles over the blue gradient. |
| `[terrain] <default>` | right | Mossy green hills with orange-brown hollows under a pale cream sky, far and near parts blurred; the fine noise grain differs from llvmpipe's, hills, colours and light do not. |
| `[shadow] <default>` | right | The horse on the grey floor with one clean horse-shaped shadow on it. |
| `[refract] <default>` | right | The glass bunny, blue-violet with brown refractions, on black; no hole or stray part. |
| `[conditionals] fragment-steps=0:vertex-steps=0` | right | The waved tile grid, each tile a grey gradient, with curved light-to-dark bands; no tile missing. |
| `[conditionals] fragment-steps=5:vertex-steps=0` | right | The same grid with every tile filled with fine grey noise. |
| `[conditionals] fragment-steps=0:vertex-steps=5` | right | The banded grid with the tile columns folded by the vertex steps; no torn tile. |
| `[function] fragment-complexity=low:fragment-steps=5` | right | The waved grid, every tile filled with fine moire rings. |
| `[function] fragment-complexity=medium:fragment-steps=5` | right | The same ring-filled grid; no flat or black tile. Some ring values are a few levels off llvmpipe, as on the OK3572-C. |
| `[loop] fragment-loop=false:fragment-steps=5:vertex-steps=5` | right | The ring-filled grid with the columns moved by the vertex loop; no torn tile. |
| `[loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5` | right | The same picture with a constant loop bound. |
| `[loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5` | right | The same picture with the loop bound from a uniform. |

## What the values say beside the pictures

- The animated scenes are sampled at their last frame, so a window, a tentacle
  or the camera can sit elsewhere in another run. The `animated mali` lines of
  the table name those whose probes have moved beyond its tolerance between
  two runs of this board, with the runs that show it; they are judged by the
  size, not being black and the mean.
- Two of the three buffer scenes (`subdata`, and `interleave=true`) have no
  such line: no committed run of this board has moved their probes that far.
  They draw by elapsed time as the third does, so a centre probe off in
  another run is a reason to look at the picture, not yet a fault.
- `[function] fragment-complexity=medium` reads darker than llvmpipe in
  two probes and agrees with the `ok3572` column: both boards evaluate it in
  mediump (fp16).
- The fine noise grain of `[terrain]` differs from llvmpipe's, while the
  hills, the colours and the light agree. Mediump evaluation of the noise is
  the likely reason; that was not proven.
