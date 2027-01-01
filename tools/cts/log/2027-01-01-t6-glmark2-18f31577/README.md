<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-01-t6-glmark2-18f31577: the 33 glmark2-es2 pictures of the NanoPC-T6, looked at one by one

commit: 18f31577b7d53c7f93de4aed5f0cfecf743e49e1

Plan #640 item t6-glmark2-run, issues #7 (ROADMAP stage 5) and #33. Measured on
the second NanoPC-T6 of the farm (RK3588, Mali-G610 MC4) on 2027-01-01 (UTC),
under its own Armbian over panthor (kernel 6.18.65-current-rockchip64). The
scenes draw into an off-screen 800x600 EGL pbuffer: nothing reached a display,
and the board was not booted from our image.

**Result: 33 right, 0 wrong, 0 unsure, in both runs.**

## What ran

- Build, in a clean checkout of the commit (an origin/main commit):
  `tools/cts/mali-glmark2-build.sh <outdir>`. `BUILD-INFO`: `dev=no`,
  `shader_nir=yes`, `features=report-es2 mali-shader-nir`, `gl_report=es2`,
  glmark2 `22c527cb0556f3a1ac4445aaa52cc532760928d5`.
- Two sessions, one after the other, of all 33 default scenes:
  `FB_DUMP=1 tools/cts/mali-glmark2-session.sh <build> <outdir>`, run A and
  run B (`BOARD_HOST` from the lease). `MALI_GLMARK2_MAIN_REF` named the
  clone's copy of main.
- `cases.tsv` is run A, its value glmark2's FrameTime in ms. The table below
  has both runs.

Last lines of run A:

```
mali-glmark2: 33/33 scenes ok, failed 0, commit 18f31577
mali-board-state: /boot unchanged (431 files, sha256 43bd376ead5c663c1bdf2328ddb3695375b6a941526fa1e1d3fefaf8c4281176)
mali-board-state: modules unchanged (116 modules, sha256 48a3893c1b1e2de3eb237ed24f5c21abd1d0e1a3cf75bece5cf186f82d9c0f7d)
mali-board-state: U-Boot env unavailable in both snapshots (fw_printenv missing or needs root; not compared)
mali-board-state: boot_id unchanged (c09922c8-4043-4c4b-bfd9-3c3042e22ff3)
mali-glmark2-session: board reachable over ssh, boot_id same
mali-glmark2-session: exit 0 (all clean, board left as found)
```

Last lines of run B:

```
mali-glmark2: 33/33 scenes ok, failed 0, commit 18f31577
mali-board-state: /boot unchanged (431 files, sha256 43bd376ead5c663c1bdf2328ddb3695375b6a941526fa1e1d3fefaf8c4281176)
mali-board-state: modules unchanged (116 modules, sha256 48a3893c1b1e2de3eb237ed24f5c21abd1d0e1a3cf75bece5cf186f82d9c0f7d)
mali-board-state: U-Boot env unavailable in both snapshots (fw_printenv missing or needs root; not compared)
mali-board-state: boot_id unchanged (c09922c8-4043-4c4b-bfd9-3c3042e22ff3)
mali-glmark2-session: board reachable over ssh, boot_id same
mali-glmark2-session: exit 0 (all clean, board left as found)
```

## Verdicts

`FB_DUMP=1` sends each scene's last frame; the runner decoded it to a PNG and
checked every row's crc16, the frame's crc32 and the picture line. All 66 PNGs
were opened at full size. They were judged against the descriptions in
`docs/notes/ok3572-glmark2-pictures-by-eye.md` and against Mesa llvmpipe's
pictures (Mesa 26.2.1).

"off" is the share of pixels more than 24 levels from llvmpipe's picture
(`tools/cts/glmark2-picdiff.py`), a help for the eye and not a verdict. The
reference is:

- most scenes: `tools/cts/glmark2-host-pose.sh --dt 16.9776` (the scene's clock
  at 9999.8 ms, where a fast board ends too);
- buffer: the same tool at run A's frame time (0.949 ms; 0.629 ms for
  `interleave=true`). The `subdata` scene is compared with the
  `interleave=false` `map` picture, its frame time being the same;
- terrain and refract: the same tool at three end times from 9995 to 9999.8 ms,
  the smallest share given;
- desktop, ideas and jellyfish: `tools/cts/glmark2-host-ref.sh`. These follow a
  wall clock the tool does not fix, so the windows and the jellyfish stand
  elsewhere and the share is large; they are judged by content.

| # | scene | verdict | what the picture shows | ms A | ms B | crc32 A | crc32 B | off A | off B |
|---|---|---|---|---|---|---|---|---|---|
| 1 | `[build] use-vbo=false` | **right** | The rearing horse, smoothly lit grey on black, drawn from client arrays; whole, no stray triangle, llvmpipe's pose. | 0.279 | 0.277 | `4a07c584` | `6ae2a32b` | 0.0% | 0.0% |
| 2 | `[build] use-vbo=true` | **right** | The same horse from VBOs, same pose and light. | 0.241 | 0.239 | `d0192574` | `97679f59` | 0.0% | 0.0% |
| 3 | `[texture] texture-filter=nearest` | **right** | The wooden crate face with sharp, unfiltered grain, dimly lit and fading to black at the lower left. | 0.352 | 0.342 | `21889828` | `15b678cb` | 0.0% | 0.0% |
| 4 | `[texture] texture-filter=linear` | **right** | The same crate face filtered bilinearly: smooth grain, same light. | 0.349 | 0.354 | `efc9aefd` | `8079ca88` | 0.0% | 0.0% |
| 5 | `[texture] texture-filter=mipmap` | **right** | The same crate face through its mipmaps: planks and nail heads, a little softer, no seam or wrong level. | 0.327 | 0.316 | `05d60e9e` | `26b7ef37` | 0.0% | 0.0% |
| 6 | `[shading] shading=gouraud` | **right** | The lying blue cat, smooth light on back, tail and paws, dark chin and belly, no highlight. | 0.301 | 0.300 | `c54492c4` | `fbeabe2a` | 0.0% | 0.0% |
| 7 | `[shading] shading=blinn-phong-inf` | **right** | The blue cat with white sheens on flank, face, ears and paws and dark grey shadowed sides. | 0.296 | 0.298 | `65459a69` | `416c38f7` | 0.0% | 0.0% |
| 8 | `[shading] shading=phong` | **right** | The blue cat with small, sharp white highlights on flank, chest, foreleg and face. | 0.329 | 0.332 | `fa66f2fc` | `f31e9b61` | 0.1% | 0.1% |
| 9 | `[shading] shading=cel` | **right** | The cat in flat green bands: dark patches under chin and tail, pale highlights, black outline parts as on llvmpipe. | 0.331 | 0.334 | `73cc01f3` | `1ad063ce` | 0.0% | 0.0% |
| 10 | `[bump] bump-render=high-poly` | **right** | The grey asteroid from the high-polygon mesh, fine relief, lit from the upper right, dark at the lower left, no hole. | 0.521 | 0.526 | `1f40baeb` | `8ea208eb` | 0.0% | 0.0% |
| 11 | `[bump] bump-render=normals` | **right** | The asteroid with flat low-polygon facets and the fine relief of its normal map. | 0.273 | 0.264 | `326ea672` | `44784f8a` | 0.0% | 0.0% |
| 12 | `[bump] bump-render=height` | **right** | The asteroid with the grainy relief of its height map and weaker facet edges. | 0.275 | 0.278 | `be00ffb9` | `c73f11e9` | 0.0% | 0.0% |
| 13 | `[effect2d] kernel=0,1,0;1,-4,1;0,1,0;` | **right** | Black with the thin, faint outlines of the Linaro letters and squares (the Laplacian kernel). | 0.297 | 0.304 | `42c3933f` | `42c3933f` | 0.0% | 0.0% |
| 14 | `[effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;` | **right** | The Linaro logo on white, letters and coloured squares evenly softened by the box kernel. | 0.371 | 0.372 | `290a3eb7` | `290a3eb7` | 0.0% | 0.0% |
| 15 | `[pulsar] light=false:quads=5:texture=false` | **right** | The crossing quads with red, green, blue and white gradients, blended translucent over each other on black. | 0.190 | 0.195 | `fd66bcaf` | `61f5dd79` | 0.0% | 0.1% |
| 16 | `[desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4` | **right** | The Linaro desktop with four translucent Tux windows; what lies behind each window is blurred, title bars and penguins are sharp. | 1.266 | 1.277 | `67248702` | `29d66cf9` | 17.6% | 17.5% |
| 17 | `[desktop] effect=shadow:windows=4` | **right** | The same desktop and windows, each with a soft black drop shadow along its right and bottom edges. | 0.762 | 0.767 | `b7678752` | `b2f39531` | 10.7% | 10.6% |
| 18 | `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map` | **right** | The rippled blue grid with its white wireframe, whole ridges from front to back, no spike or stale row. | 0.949 | 0.940 | `1e4aa86f` | `b1482967` | 0.0% | 0.0% |
| 19 | `[buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata` | **right** | The same rippled grid updated through glBufferSubData, whole, no torn part. | 0.950 | 0.937 | `df60785c` | `7bab5736` | 0.0% | 0.0% |
| 20 | `[buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map` | **right** | The same rippled grid from the interleaved buffer, colour and wire where they belong. | 0.629 | 0.639 | `84cb3e99` | `cd02373c` | 0.0% | 0.0% |
| 21 | `[ideas] speed=duration` | **right** | The white "ideas in motion" lettering over the lit purple tube logo, on black. | 2.343 | 2.262 | `57199a55` | `6007a5f3` | 0.0% | 0.0% |
| 22 | `[jellyfish] <default>` | **right** | The orange jellyfish: translucent bell with caustic light, textured arms and thin dark tentacles over the blue gradient. | 0.263 | 0.261 | `fd186512` | `e7f2319a` | 16.2% | 17.7% |
| 23 | `[terrain] <default>` | **right** | Mossy green hills with orange-brown hollows under a pale cream sky, far and near parts blurred; the fine noise grain differs from llvmpipe's, hills, colours and light do not. | 6.782 | 6.667 | `b9bcd956` | `0d13149a` | 3.6% | 3.9% |
| 24 | `[shadow] <default>` | **right** | The horse on the grey floor with one clean horse-shaped shadow on it. | 0.801 | 0.802 | `0fc2b00f` | `428756ae` | 0.1% | 0.1% |
| 25 | `[refract] <default>` | **right** | The glass bunny, blue-violet with brown refractions, on black; no hole or stray part. | 4.334 | 4.367 | `c92b2930` | `89319365` | 0.9% | 0.5% |
| 26 | `[conditionals] fragment-steps=0:vertex-steps=0` | **right** | The waved tile grid, each tile a grey gradient, with curved light-to-dark bands; no tile missing. | 0.208 | 0.211 | `3437daa0` | `12f82876` | 0.1% | 0.1% |
| 27 | `[conditionals] fragment-steps=5:vertex-steps=0` | **right** | The same grid with every tile filled with fine grey noise. | 0.216 | 0.209 | `d967ce0c` | `fef88ccc` | 0.2% | 0.1% |
| 28 | `[conditionals] fragment-steps=0:vertex-steps=5` | **right** | The banded grid with the tile columns folded by the vertex steps; no torn tile. | 0.210 | 0.211 | `151b5f6b` | `5d18b39c` | 0.2% | 0.0% |
| 29 | `[function] fragment-complexity=low:fragment-steps=5` | **right** | The waved grid, every tile filled with fine moire rings. | 0.206 | 0.207 | `d683474b` | `30fc1764` | 0.1% | 0.1% |
| 30 | `[function] fragment-complexity=medium:fragment-steps=5` | **right** | The same ring-filled grid; no flat or black tile. Some ring values are a few levels off llvmpipe, as on the OK3572-C. | 0.214 | 0.212 | `088dde14` | `6c342bea` | 0.9% | 0.9% |
| 31 | `[loop] fragment-loop=false:fragment-steps=5:vertex-steps=5` | **right** | The ring-filled grid with the columns moved by the vertex loop; no torn tile. | 0.208 | 0.209 | `44609f8b` | `937b6eda` | 0.0% | 0.1% |
| 32 | `[loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5` | **right** | The same picture with a constant loop bound. | 0.209 | 0.209 | `689a450a` | `4b612463` | 0.1% | 0.1% |
| 33 | `[loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5` | **right** | The same picture with the loop bound from a uniform. | 0.216 | 0.215 | `d631e8dc` | `11f8e0fa` | 0.0% | 0.2% |

## Notes

- terrain: the share does not fall at other end times (9993.2 to 9997 ms were
  drawn as well). The difference image shows only the fine noise grain, spread
  evenly over the hills; the outline, colours, light and mean agree. Mediump
  (fp16) evaluation of the noise is the likely reason; this was not proven.
- function medium: the probes tr and bl read 353535 and 595959 where llvmpipe
  has 424242 and 5e5e5e. Both are the values of the `ok3572` column of
  `tools/cts/glmark2-pictures.txt` (mediump, as its header says).
- terrain and refract draw in a few ms a frame here; the run at e377b254
  (`2026-12-24-t6-glmark2-e377b254`) had 185.825 and 190.449 ms.
- The tally names a "mismatch" with the `mali` column of 038b7d7d for desktop
  shadow in both runs and desktop blur in run A: a probe lies on a moving
  window. The pictures are right.

## Files

- `slice.txt`, `cases.tsv`: the slice format.
- `pictures-A.txt`, `pictures-B.txt`: the runner's picture line of each scene.
