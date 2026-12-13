<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# glmark2-es2 on the Mali back end: refusals, GL errors and incomplete textures, all 33 scenes

The 33 default scenes of glmark2-es2 on the `gpu-mali` build (the back end
the NanoPC-T6's Mali-G610 runs) on the host harness: the GL core, the
in-process compiler (`src/shaderc/online/mali`) and the back end's command
generation (`src/mali`) run; nothing is rendered and no command stream is
executed (`README.md`, GPUs, gpu-mali). What it gives per scene is the
frame-side half of a board forecast: which shader the compiler refuses,
which draw the back end refuses, which GL error the client sees and from
which entry point, which draw samples an incomplete texture.

## Run

On main `544e2727cb` with the change of issue #11424 (a scene whose set-up
logged a failed shader compile or program link fails before its first
frame), glmark2 at `22c527cb0556f3a1ac4445aaa52cc532760928d5` (a git
checkout, verified by `run.sh`):

```sh
tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" build/glmark2-mali mali
```

The build: `MALI_CONFIG`'s features of `tools/check.sh` (`gpu-mali`,
`shaderc-online`, `no-shader-table`) with `osal-linux` and `report-es2`
(`mali/CMakeLists.txt`). `shim.c`'s `GM2_MALI` table answers the Mali OSAL
contract (the T6's counts, a tiler heap in linux.c's memory, submits that
complete at once) and lends the compiler its scratch (4 MiB) and keep
(512 KiB) regions, as the panthor pair the board runs does: a
`no-shader-table` build without `host-test` has no built-in ones, and
without the lend every compile is refused ("no keep region"). The back end
came up in every process (`mali: gpu_id 0xa8670005, ..., 92 user
registers`) and built its clear and preload programs.

`tests/mali_glmark2_corpus.rs` prints the first refusal of every shader and
program of the corpus and lists those that compile
(`tests/fixtures/mali_glmark2_verdicts.txt`), and
`docs/notes/mali-glmark2-forecast.md` gives the per-shader state. The
numbers of this run are in the generated table below; this text says only
what the table cannot.

## Result

27 of the 33 scenes end `ok` and 6 end `failed`. No scene ends without an
end line: no process crashed. No draw was refused by the back end, no draw
sampled an incomplete texture, and no submit was refused by the OSAL mock.

Every failure has one root cause: **the Mali code generator
(`src/shaderc/online/mali`) refuses a fragment shader**. The six scenes and
the shader glmark2 meets first (the text after `Mali(Valhall: ` in the
compile log is in the Findings table):

| scene | entry | refused fragment shader |
|---|---|---|
| 7 | `shading=phong` | `8a64` |
| 8 | `shading=cel` | `fea0` |
| 11 | `bump-render=height` | `77c5` |
| 20 | `ideas` | `c565` |
| 22 | `terrain` | `1637`, `c549`, `4d26` |
| 24 | `refract` | `3fae` |

The `no such uniform` findings (`yakogl: program <n> has no uniform ...`)
are glmark2 look-ups of a name the linked program does not have, answered
with location -1 and no GL error.

### What follows a refusal

* **Set-up failure** (7, 8, 11, 20, 24): glmark2 prints `Error: Failed to
  add fragment shader from file None:` and the log, the scene's set-up
  returns false, and the process exits with status 3 (`run`, `scene`
  findings).
* **terrain (22)**: its set-up goes on after the refusals.
  `Scene::load_shaders_from_strings` fails for the terrain program,
  `TerrainRenderer::init_program` returns at
  `src/scene-terrain/terrain-renderer.cpp:92` before the
  `mesh_.set_attrib_locations` of line 136 runs, and the scene still says
  it runs. Its 28 GL errors are glmark2 asking program 0 for locations
  (`0x501` in `glGetAttribLocation` and `glGetUniformLocation`, as ES 2.0
  asks). Without the rule of #11424 the first frame then reads element 0 of
  the empty `attrib_locations_` in `Mesh::render_vbo` (`src/mesh.cpp:575`):
  signal 11 here, a data abort at address 0 on the boards. With the rule
  (`host_main.cpp`, and `after_scene_setup` in
  `driver/samples/zephyr/glmark2/src/main.cpp`) the scene ends `failed`
  with no frame, like the five above. glmark2's sources are unchanged.

### New causes not owned by the compiler work

None. The GL errors are the client's consequence of a refused shader and
the errors ES 2.0 specifies. `refract` (24) still stops at a fragment
shader before its render targets are made, so the host run does not reach
its NPOT mipmap path; the board run does.

### Limits of this record

* No command stream is executed: what the GPU would do with the streams of
  the scenes that end `ok` (fault, hang, wrong picture) is the board
  run's to find. The picture lines are black on every GPU here (nothing is
  rendered).
* One process per scene from an empty heap (`README.md`, How it works): a
  scene does not inherit the previous scene's GPU memory, as one board run
  of the list does.
* The OSAL mock models no memory limit and no tiler heap growth; the heap
  is one 2 MiB chunk the back end is told about and nothing ever reads.

The table below is generated by `report.py` from the run's logs; a rerun
of the command above rewrites it.

<!-- generated by tools/hostharness/glmark2/report.py: begin -->
Run: glmark2 `22c527cb0556f3a1ac4445aaa52cc532760928d5`, the default benchmark list (33 entries), `--size 800x600`, 3 frames per entry (`-b :nframes=3`), one process per entry; GPUs: mali.

### EGL config chosen

| GPU | surface | config |
|---|---|---|
| mali | window | `id=0x1 buf=0x20 r=0x8 g=0x8 b=0x8 a=0x8 depth=0x18 stencil=0x8 samples=0x0 surface=0x405 renderable=0x44 visual=0x0` (33 of 33 runs) |

### Scenes

| # | entry | mali: status, frames, draws, refused, GL errors, incomplete-texture draws |
|---|---|---|
| 0 | `build:use-vbo=false` | ok, 3, 3, 0, 0, 0 |
| 1 | `build:use-vbo=true` | ok, 3, 3, 0, 0, 0 |
| 2 | `texture:texture-filter=nearest` | ok, 3, 3, 0, 0, 0 |
| 3 | `texture:texture-filter=linear` | ok, 3, 3, 0, 0, 0 |
| 4 | `texture:texture-filter=mipmap` | ok, 3, 3, 0, 0, 0 |
| 5 | `shading:shading=gouraud` | ok, 3, 3, 0, 0, 0 |
| 6 | `shading:shading=blinn-phong-inf` | ok, 3, 3, 0, 0, 0 |
| 7 | `shading:shading=phong` | failed, 0, 0, 0, 0, 0 |
| 8 | `shading:shading=cel` | failed, 0, 0, 0, 0, 0 |
| 9 | `bump:bump-render=high-poly` | ok, 3, 3, 0, 0, 0 |
| 10 | `bump:bump-render=normals` | ok, 3, 3, 0, 0, 0 |
| 11 | `bump:bump-render=height` | failed, 0, 0, 0, 0, 0 |
| 12 | `effect2d:kernel=0,1,0;1,-4,1;0,1,0;` | ok, 3, 3, 0, 0, 0 |
| 13 | `effect2d:kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;` | ok, 3, 3, 0, 0, 0 |
| 14 | `pulsar:quads=5:texture=false:light=false` | ok, 3, 15, 0, 0, 0 |
| 15 | `desktop:windows=4:effect=blur:blur-radius=5:passes=1:separable=true` | ok, 3, 56, 0, 0, 0 |
| 16 | `desktop:windows=4:effect=shadow` | ok, 3, 107, 0, 0, 0 |
| 17 | `buffer:update-fraction=0.5:update-dispersion=0.9:columns=200:update-method=map:interleave=false` | ok, 3, 3, 0, 0, 0 |
| 18 | `buffer:update-fraction=0.5:update-dispersion=0.9:columns=200:update-method=subdata:interleave=false` | ok, 3, 3, 0, 0, 0 |
| 19 | `buffer:update-fraction=0.5:update-dispersion=0.9:columns=200:update-method=map:interleave=true` | ok, 3, 3, 0, 0, 0 |
| 20 | `ideas:speed=duration` | failed, 0, 0, 0, 0, 0 |
| 21 | `jellyfish` | ok, 3, 6, 0, 0, 0 |
| 22 | `terrain` | failed, 0, 1, 0, 28, 0 |
| 23 | `shadow` | ok, 3, 9, 0, 0, 0 |
| 24 | `refract` | failed, 0, 0, 0, 0, 0 |
| 25 | `conditionals:vertex-steps=0:fragment-steps=0` | ok, 3, 3, 0, 0, 0 |
| 26 | `conditionals:vertex-steps=0:fragment-steps=5` | ok, 3, 3, 0, 0, 0 |
| 27 | `conditionals:vertex-steps=5:fragment-steps=0` | ok, 3, 3, 0, 0, 0 |
| 28 | `function:fragment-steps=5:fragment-complexity=low` | ok, 3, 3, 0, 0, 0 |
| 29 | `function:fragment-steps=5:fragment-complexity=medium` | ok, 3, 3, 0, 0, 0 |
| 30 | `loop:vertex-steps=5:fragment-steps=5:fragment-loop=false` | ok, 3, 3, 0, 0, 0 |
| 31 | `loop:vertex-steps=5:fragment-steps=5:fragment-uniform=false` | ok, 3, 3, 0, 0, 0 |
| 32 | `loop:vertex-steps=5:fragment-steps=5:fragment-uniform=true` | ok, 3, 3, 0, 0, 0 |

### Findings

Every GL error (the library's own line, with the entry point), compile or link failure, refused draw, incomplete-texture line, error the client read back, glmark2 error line, failed run, and every other line the library logged that is not start-up or exit bookkeeping (kinds `depth resolve`, `no such uniform`, `other`), per entry and GPU. A count is the number of times the line came in the entry's setup and 3 frames, one per GPU in the GPU column's order. Ids are replaced by `<n>`.

| # | entry | GPU | kind | finding | count |
|---|---|---|---|---|---|
| 0 | `build:use-vbo=false` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 0 | `build:use-vbo=false` | mali | other | `mali: depth/stencil buffers: high-water 1 of 32` | 1 |
| 0 | `build:use-vbo=false` | mali | other | `mali arena 'data': a chunk of 262144 bytes for a block of 258192` | 2 |
| 0 | `build:use-vbo=false` | mali | other | `glmark2-picture: [build] use-vbo=false: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 1 | `build:use-vbo=true` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 1 | `build:use-vbo=true` | mali | other | `mali: depth/stencil buffers: high-water 1 of 32` | 1 |
| 1 | `build:use-vbo=true` | mali | other | `glmark2-picture: [build] use-vbo=true: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 2 | `texture:texture-filter=nearest` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 2 | `texture:texture-filter=nearest` | mali | other | `mali: depth/stencil buffers: high-water 1 of 32` | 1 |
| 2 | `texture:texture-filter=nearest` | mali | other | `glmark2-picture: [texture] texture-filter=nearest: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 3 | `texture:texture-filter=linear` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 3 | `texture:texture-filter=linear` | mali | other | `mali: depth/stencil buffers: high-water 1 of 32` | 1 |
| 3 | `texture:texture-filter=linear` | mali | other | `glmark2-picture: [texture] texture-filter=linear: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 4 | `texture:texture-filter=mipmap` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 4 | `texture:texture-filter=mipmap` | mali | other | `mali: depth/stencil buffers: high-water 1 of 32` | 1 |
| 4 | `texture:texture-filter=mipmap` | mali | other | `glmark2-picture: [texture] texture-filter=mipmap: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 5 | `shading:shading=gouraud` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 5 | `shading:shading=gouraud` | mali | no such uniform | `yakogl: program <n> has no uniform 'ModelViewMatrix'` | 1 |
| 5 | `shading:shading=gouraud` | mali | other | `mali: depth/stencil buffers: high-water 1 of 32` | 1 |
| 5 | `shading:shading=gouraud` | mali | other | `glmark2-picture: [shading] shading=gouraud: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 6 | `shading:shading=blinn-phong-inf` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 6 | `shading:shading=blinn-phong-inf` | mali | no such uniform | `yakogl: program <n> has no uniform 'ModelViewMatrix'` | 1 |
| 6 | `shading:shading=blinn-phong-inf` | mali | other | `mali: depth/stencil buffers: high-water 1 of 32` | 1 |
| 6 | `shading:shading=blinn-phong-inf` | mali | other | `glmark2-picture: [shading] shading=blinn-phong-inf: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 7 | `shading:shading=phong` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 7 | `shading:shading=phong` | mali | other | `glCompileShader(5): online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a uniform first) is not lowered yet) [fragment stage, 203` | 1 |
| 7 | `shading:shading=phong` | mali | compile failure | `gm2: compile-failed <id> 8a641531f03295fb: online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a uniform first) is not lowered yet)` | 1 |
| 7 | `shading:shading=phong` | mali | glmark2 error | `Error: Failed to add fragment shader from file None:` | 1 |
| 7 | `shading:shading=phong` | mali | glmark2 error | `Error:   online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a uniform first) is not lowered yet)` | 1 |
| 7 | `shading:shading=phong` | mali | run | `the process ended with exit status 3` | 1 |
| 7 | `shading:shading=phong` | mali | scene | `glmark2: scene failed` | 1 |
| 8 | `shading:shading=cel` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 8 | `shading:shading=cel` | mali | other | `glCompileShader(5): online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a uniform first) is not lowered yet) [fragment stage, 273` | 1 |
| 8 | `shading:shading=cel` | mali | compile failure | `gm2: compile-failed <id> fea0d079a13967da: online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a uniform first) is not lowered yet)` | 1 |
| 8 | `shading:shading=cel` | mali | glmark2 error | `Error: Failed to add fragment shader from file None:` | 1 |
| 8 | `shading:shading=cel` | mali | glmark2 error | `Error:   online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a uniform first) is not lowered yet)` | 1 |
| 8 | `shading:shading=cel` | mali | run | `the process ended with exit status 3` | 1 |
| 8 | `shading:shading=cel` | mali | scene | `glmark2: scene failed` | 1 |
| 9 | `bump:bump-render=high-poly` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 9 | `bump:bump-render=high-poly` | mali | no such uniform | `yakogl: program <n> has no uniform 'NormalMap'` | 1 |
| 9 | `bump:bump-render=high-poly` | mali | no such uniform | `yakogl: program <n> has no uniform 'HeightMap'` | 1 |
| 9 | `bump:bump-render=high-poly` | mali | other | `mali: depth/stencil buffers: high-water 1 of 32` | 1 |
| 9 | `bump:bump-render=high-poly` | mali | other | `glmark2-picture: [bump] bump-render=high-poly: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 10 | `bump:bump-render=normals` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 10 | `bump:bump-render=normals` | mali | no such uniform | `yakogl: program <n> has no uniform 'HeightMap'` | 1 |
| 10 | `bump:bump-render=normals` | mali | other | `mali: depth/stencil buffers: high-water 1 of 32` | 1 |
| 10 | `bump:bump-render=normals` | mali | other | `glmark2-picture: [bump] bump-render=normals: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 11 | `bump:bump-render=height` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 11 | `bump:bump-render=height` | mali | other | `glCompileShader(5): online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups,` | 1 |
| 11 | `bump:bump-render=height` | mali | compile failure | `gm2: compile-failed <id> 77c536a2dad6a903: online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups, is not lowered yet)` | 1 |
| 11 | `bump:bump-render=height` | mali | glmark2 error | `Error: Failed to add fragment shader from file None:` | 1 |
| 11 | `bump:bump-render=height` | mali | glmark2 error | `Error:   online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups, is not lowered yet)` | 1 |
| 11 | `bump:bump-render=height` | mali | run | `the process ended with exit status 3` | 1 |
| 11 | `bump:bump-render=height` | mali | scene | `glmark2: scene failed` | 1 |
| 12 | `effect2d:kernel=0,1,0;1,-4,1;0,1,0;` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 12 | `effect2d:kernel=0,1,0;1,-4,1;0,1,0;` | mali | other | `mali: depth/stencil buffers: high-water 1 of 32` | 1 |
| 12 | `effect2d:kernel=0,1,0;1,-4,1;0,1,0;` | mali | other | `glmark2-picture: [effect2d] kernel=0,1,0;1,-4,1;0,1,0;: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 13 | `effect2d:kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 13 | `effect2d:kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;` | mali | other | `mali: depth/stencil buffers: high-water 1 of 32` | 1 |
| 13 | `effect2d:kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;` | mali | other | `glmark2-picture: [effect2d] kernel=1,1,1,1,1;1,1,1,1,1;1,1,1,1,1;: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 14 | `pulsar:quads=5:texture=false:light=false` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 14 | `pulsar:quads=5:texture=false:light=false` | mali | other | `mali: depth/stencil buffers: high-water 1 of 32` | 1 |
| 14 | `pulsar:quads=5:texture=false:light=false` | mali | other | `glmark2-picture: [pulsar] light=false:quads=5:texture=false: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 15 | `desktop:windows=4:effect=blur:blur-radius=5:passes=1:separable=true` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 15 | `desktop:windows=4:effect=blur:blur-radius=5:passes=1:separable=true` | mali | other | `glmark2-picture: [desktop] blur-radius=5:effect=blur:passes=1:separable=true:windows=4: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 16 | `desktop:windows=4:effect=shadow` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 16 | `desktop:windows=4:effect=shadow` | mali | other | `glmark2-picture: [desktop] effect=shadow:windows=4: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 17 | `buffer:update-fraction=0.5:update-dispersion=0.9:columns=200:update-method=map:interleave=false` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 17 | `buffer:update-fraction=0.5:update-dispersion=0.9:columns=200:update-method=map:interleave=false` | mali | other | `mali: depth/stencil buffers: high-water 1 of 32` | 1 |
| 17 | `buffer:update-fraction=0.5:update-dispersion=0.9:columns=200:update-method=map:interleave=false` | mali | other | `glmark2-picture: [buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 18 | `buffer:update-fraction=0.5:update-dispersion=0.9:columns=200:update-method=subdata:interleave=false` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 18 | `buffer:update-fraction=0.5:update-dispersion=0.9:columns=200:update-method=subdata:interleave=false` | mali | other | `mali: depth/stencil buffers: high-water 1 of 32` | 1 |
| 18 | `buffer:update-fraction=0.5:update-dispersion=0.9:columns=200:update-method=subdata:interleave=false` | mali | other | `glmark2-picture: [buffer] columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=subdata: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 19 | `buffer:update-fraction=0.5:update-dispersion=0.9:columns=200:update-method=map:interleave=true` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 19 | `buffer:update-fraction=0.5:update-dispersion=0.9:columns=200:update-method=map:interleave=true` | mali | other | `mali: depth/stencil buffers: high-water 1 of 32` | 1 |
| 19 | `buffer:update-fraction=0.5:update-dispersion=0.9:columns=200:update-method=map:interleave=true` | mali | other | `glmark2-picture: [buffer] columns=200:interleave=true:update-dispersion=0.9:update-fraction=0.5:update-method=map: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 20 | `ideas:speed=duration` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 20 | `ideas:speed=duration` | mali | other | `glCompileShader(21): online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a uniform first) is not lowered yet) [fragment stage, 15` | 1 |
| 20 | `ideas:speed=duration` | mali | compile failure | `gm2: compile-failed <id> c5652010d501f7e4: online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a uniform first) is not lowered yet)` | 1 |
| 20 | `ideas:speed=duration` | mali | glmark2 error | `Error: Failed to add fragment shader from file None:` | 1 |
| 20 | `ideas:speed=duration` | mali | glmark2 error | `Error:   online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a uniform first) is not lowered yet)` | 1 |
| 20 | `ideas:speed=duration` | mali | glmark2 error | `Error: No valid program for normal logo rendering` | 1 |
| 20 | `ideas:speed=duration` | mali | run | `the process ended with exit status 3` | 1 |
| 20 | `ideas:speed=duration` | mali | scene | `glmark2: scene failed` | 1 |
| 21 | `jellyfish` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 21 | `jellyfish` | mali | other | `glmark2-picture: [jellyfish] <default>: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 22 | `terrain` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 22 | `terrain` | mali | other | `glCompileShader(5): online shaderc: the code generator refused this fragment shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lowered yet) [fragment stage, 3252 bytes]` | 1 |
| 22 | `terrain` | mali | compile failure | `gm2: compile-failed <id> 1637be2eef2e8a5e: online shaderc: the code generator refused this fragment shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lowered yet)` | 1 |
| 22 | `terrain` | mali | glmark2 error | `Error: Failed to add fragment shader from file None:` | 3 |
| 22 | `terrain` | mali | glmark2 error | `Error:   online shaderc: the code generator refused this fragment shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lowered yet)` | 1 |
| 22 | `terrain` | mali | GL error | `GL error 0x501 in glGetAttribLocation` | 14 |
| 22 | `terrain` | mali | GL error | `GL error 0x501 in glGetUniformLocation` | 14 |
| 22 | `terrain` | mali | other | `glCompileShader(7): online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups,` | 1 |
| 22 | `terrain` | mali | compile failure | `gm2: compile-failed <id> c549a79aadfd095b: online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups, is not lowered yet)` | 1 |
| 22 | `terrain` | mali | glmark2 error | `Error:   online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups, is not lowered yet)` | 2 |
| 22 | `terrain` | mali | other | `glCompileShader(13): online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups,` | 1 |
| 22 | `terrain` | mali | compile failure | `gm2: compile-failed <id> 4d266cda76461dc0: online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups, is not lowered yet)` | 1 |
| 22 | `terrain` | mali | run | `the process ended with exit status 3` | 1 |
| 22 | `terrain` | mali | scene | `glmark2: scene failed` | 1 |
| 23 | `shadow` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 23 | `shadow` | mali | other | `mali: depth/stencil buffers: high-water 1 of 32` | 1 |
| 23 | `shadow` | mali | other | `mali: depth/stencil buffers: high-water 2 of 32` | 1 |
| 23 | `shadow` | mali | other | `glmark2-picture: [shadow] <default>: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 24 | `refract` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 24 | `refract` | mali | other | `glCompileShader(5): online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups,` | 1 |
| 24 | `refract` | mali | compile failure | `gm2: compile-failed <id> 3fae89c9ab969ea3: online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups, is not lowered yet)` | 1 |
| 24 | `refract` | mali | glmark2 error | `Error: Failed to add fragment shader from file None:` | 1 |
| 24 | `refract` | mali | glmark2 error | `Error:   online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups, is not lowered yet)` | 1 |
| 24 | `refract` | mali | run | `the process ended with exit status 3` | 1 |
| 24 | `refract` | mali | scene | `glmark2: scene failed` | 1 |
| 25 | `conditionals:vertex-steps=0:fragment-steps=0` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 25 | `conditionals:vertex-steps=0:fragment-steps=0` | mali | other | `mali: depth/stencil buffers: high-water 1 of 32` | 1 |
| 25 | `conditionals:vertex-steps=0:fragment-steps=0` | mali | other | `glmark2-picture: [conditionals] fragment-steps=0:vertex-steps=0: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 26 | `conditionals:vertex-steps=0:fragment-steps=5` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 26 | `conditionals:vertex-steps=0:fragment-steps=5` | mali | other | `mali: depth/stencil buffers: high-water 1 of 32` | 1 |
| 26 | `conditionals:vertex-steps=0:fragment-steps=5` | mali | other | `glmark2-picture: [conditionals] fragment-steps=5:vertex-steps=0: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 27 | `conditionals:vertex-steps=5:fragment-steps=0` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 27 | `conditionals:vertex-steps=5:fragment-steps=0` | mali | other | `mali: depth/stencil buffers: high-water 1 of 32` | 1 |
| 27 | `conditionals:vertex-steps=5:fragment-steps=0` | mali | other | `glmark2-picture: [conditionals] fragment-steps=0:vertex-steps=5: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 28 | `function:fragment-steps=5:fragment-complexity=low` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 28 | `function:fragment-steps=5:fragment-complexity=low` | mali | other | `mali: depth/stencil buffers: high-water 1 of 32` | 1 |
| 28 | `function:fragment-steps=5:fragment-complexity=low` | mali | other | `glmark2-picture: [function] fragment-complexity=low:fragment-steps=5: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 29 | `function:fragment-steps=5:fragment-complexity=medium` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 29 | `function:fragment-steps=5:fragment-complexity=medium` | mali | other | `mali: depth/stencil buffers: high-water 1 of 32` | 1 |
| 29 | `function:fragment-steps=5:fragment-complexity=medium` | mali | other | `glmark2-picture: [function] fragment-complexity=medium:fragment-steps=5: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 30 | `loop:vertex-steps=5:fragment-steps=5:fragment-loop=false` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 30 | `loop:vertex-steps=5:fragment-steps=5:fragment-loop=false` | mali | other | `mali: depth/stencil buffers: high-water 1 of 32` | 1 |
| 30 | `loop:vertex-steps=5:fragment-steps=5:fragment-loop=false` | mali | other | `glmark2-picture: [loop] fragment-loop=false:fragment-steps=5:vertex-steps=5: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 31 | `loop:vertex-steps=5:fragment-steps=5:fragment-uniform=false` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 31 | `loop:vertex-steps=5:fragment-steps=5:fragment-uniform=false` | mali | other | `mali: depth/stencil buffers: high-water 1 of 32` | 1 |
| 31 | `loop:vertex-steps=5:fragment-steps=5:fragment-uniform=false` | mali | other | `glmark2-picture: [loop] fragment-steps=5:fragment-uniform=false:vertex-steps=5: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |
| 32 | `loop:vertex-steps=5:fragment-steps=5:fragment-uniform=true` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 32 | `loop:vertex-steps=5:fragment-steps=5:fragment-uniform=true` | mali | other | `mali: depth/stencil buffers: high-water 1 of 32` | 1 |
| 32 | `loop:vertex-steps=5:fragment-steps=5:fragment-uniform=true` | mali | other | `glmark2-picture: [loop] fragment-steps=5:fragment-uniform=true:vertex-steps=5: 800x600; probes c 000000ff, tl 000000ff, tr 000000ff, bl 000000ff, br 000000ff; crc16 7282, crc16q 7282; mean 0 0 0; black yes` | 1 |

Entries with no finding on any GPU: none.

### Shaders

64 distinct shader texts (27 vertex, 37 fragment) passed to glShaderSource, in `<out>/shaders/` of the run (`index.txt` maps each to its entries; not committed, tools/shaders/glmark2/README.md).
<!-- generated by tools/hostharness/glmark2/report.py: end -->
