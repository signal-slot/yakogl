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

On main `e72a7515` with the fragment negated-product lowering on top
(docs/notes/mali-fs-neg-products.md: `normalize(-v)` and `refract` of a
negated vector, gm2_cprod_1 and _3 byte-equal), glmark2 at
`22c527cb0556f3a1ac4445aaa52cc532760928d5` (a git checkout, verified by
`run.sh`):

```sh
tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" build/glmark2-mali mali
```

The build: `MALI_CONFIG`'s features of `tools/check.sh` (`gpu-mali`,
`shaderc-online`, `no-shader-table`) with `osal-linux` and `report-es2`
(`mali/CMakeLists.txt`). `shim.c`'s `GM2_MALI` table answers the Mali OSAL
contract (the T6's counts, a tiler heap in linux.c's memory, submits that
complete at once). It also lends the compiler its scratch (4 MiB) and keep
(512 KiB) regions, as the panthor pair the board runs does: a
`no-shader-table` build without `host-test` has no built-in ones, and
without the lend every compile is refused ("no keep region"). The back end
came up in every process (`mali: gpu_id 0xa8670005, ..., 92 user
registers`) and built its clear and preload programs.

The previous record of this file was made at main `7b2246c0` (14 clean
scenes). The lowerings since then made the texture, blinn-phong, bump
high-poly, both effect2d, desktop blur and function-medium scenes clean.
`tests/mali_glmark2_corpus.rs` pins the first refusal of every shader and
program of the corpus (`tests/fixtures/mali_glmark2_verdicts.txt`). Every
scene's row below agrees with it, and `docs/notes/mali-glmark2-forecast.md`
sections 1 and 2 give the per-shader verdicts and the open families.

## Result

**23 of 33 scenes are clean** (status ok, no refused draw, no GL error, no
incomplete texture):

- 0 and 1 (`build`), 2, 3 and 4 (`texture`), 5 and 6 (`shading` gouraud,
  blinn-phong-inf), 9 (`bump` high-poly)
- 12 and 13 (`effect2d`), 14 (`pulsar`), 15 and 16 (`desktop` blur, shadow),
  17, 18 and 19 (`buffer`)
- 25, 26 and 27 (`conditionals`), 28 and 29 (`function`), 30 and 31 (`loop`)

Each ran 3 frames: 15 draws for `pulsar`, 56 for `desktop` blur, 107 for
`desktop` shadow, 3 for the others. Their lines in the table are the back
end's start-up lines and the `glmark2-picture` line every GPU's run logs.
The picture is black because nothing is rendered. Scenes 5, 6 and 9 also
log `yakogl: program <n> has no uniform '..'`: glmark2 looks up a name the
linked program does not have and gets location -1, with no GL error.

9 scenes fail at setup: 7, 8, 10, 11, 20, 21, 23, 24 and 32. glmark2 exits
with status 3 after a shader it needs is refused. terrain (22) crashes in
glmark2 itself. In no scene was a draw refused by the back end, a texture
incomplete at a draw, a framebuffer incomplete, GPU memory exhausted or a
submit refused by the OSAL mock. The depth-only framebuffer of `desktop`
shadow (16, the shadow-map pass) is complete and its 107 draws run.

Every failure has one root cause: **the Mali code generator
(`src/shaderc/online/mali`) refuses a shader**. That refusal work belongs
to plan #367's lowering items. This file only lists which glmark2 scene
each refusal stops. The GL errors and the crash are what glmark2 does next
with a program that did not link.

### Compiler refusals, by cause

The table gives the first refusal glmark2 meets in each failing scene, from
the corpus fixture's first refusal per shader. A vertex shader comes before
its fragment shader, and terrain goes on after a refusal and meets several.
The cause is the text after `Mali(Valhall: ` in the compile log, and the code
is the family of `docs/notes/mali-glmark2-forecast.md` section 2. Scenes
are entry numbers of the table below.

| code | cause (the compiler's words) | stage, shaders | scenes | count |
|---|---|---|---|---|
| `FRAGCOLOR_LANE` | a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet | fragment `8a64` (phong), `cf4b` (shadow) | 7, 23 | 2 |
| `FS_OPERAND` | a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a uniform first) is not lowered yet | fragment `fea0` (cel), `c565` (ideas) | 8, 20 | 2 |
| `TEX_LANES` | a texture result's lanes other than its own pairs in order (a swizzle, a lane alone) is not lowered yet | fragment `487d` (bump normals) | 10 | 1 |
| `TEX_MULTI` | a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups, is not lowered yet | fragment `77c5` (bump height), `3fae` (refract); terrain `4d26`, `8c86`, `bbba`, `bdfd`, `c549`, `e043` | 11, 22, 24 | 3 |
| `ARITH_CONST` | a constant product in a shape Mesa's algebraic rules move or fold is not lowered yet | vertex `08a2` (jellyfish) | 21 | 1 |
| `ARITH` | arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lowered yet | terrain `1637` | 22 | 1 |
| `LOOP_FP16` | a loop Mesa keeps (a run-time bound) in a mediump fragment shader is not lowered yet | fragment `3678` | 32 | 1 |

glmark2 does not reach ideas `1aca` yet (`FRAGCOLOR_LANE`, fixture).
The negated-product lowering moved phong `8a64`, cel `fea0` and refract
`3fae` from `ARITH_CONST` to the rows above.

### What follows a refusal

* **Setup failure** (9 scenes: 7, 8, 10, 11, 20, 21, 23, 24, 32): glmark2
  prints `Error: Failed to add vertex|fragment shader from file None:` and
  the log. The scene's setup fails, and the process exits with status 3
  (`run`, `scene` findings). Scene 23 (`shadow`) stops at its fragment
  shader `cf4b` before any depth-only framebuffer is made.
* **terrain (22) crashes** (signal 11, exit 139, no scene-end line). It
  goes on after 7 of its fragment shaders were refused (`1637`, `c549`,
  `4d26`, `e043`, `bdfd`, `bbba`, `8c86`; its vertex shaders compile). It
  raises `GL error 0x501 in glGetAttribLocation` and `glGetUniformLocation`
  and `0x502 in current_drawable_program`, the errors ES 2.0 asks for of a
  program that did not link. The crash is in glmark2's `Mesh::render_vbo`
  called from `TerrainRenderer::render` (the `gm2: mali-crash` frames),
  for the reason the previous record gave:
  * `TerrainRenderer::init_program` returns at
    `src/scene-terrain/terrain-renderer.cpp:92`, after the main program's
    fragment shader is refused.
  * That return comes before `mesh_.set_attrib_locations`, so the mesh's
    `attrib_locations_` stays empty.
  * `src/mesh.cpp:575` then reads element 0 of the empty vector.

  The crash is glmark2's, not YakoGL's. It is SIGABRT (rc 134) on the
  board, through libstdc++'s bounds assertion (`tools/cts/RESULTS.md`).

### New causes not owned by the compiler work

None. The GL errors are the client's consequence of a refused shader and
the errors ES 2.0 specifies, and the crash is glmark2's. No refused draw,
no incomplete texture, no incomplete framebuffer and no OSAL refusal came
out of the back end.

The forecast note also names three setup and draw causes:

- `D-DEPTHONLY` is passed by scene 16.
- `D-NPOTMIP` (`refract`, 24) and `D-DEPTHTEX` (the shadow scene, 23) are
  not reached on the host: both scenes still stop at a fragment shader
  before their render targets are made.

### Limits of this record

* No command stream is executed. What the GPU would do with the streams of
  the 23 clean scenes (fault, hang, wrong picture) is for the board run to
  find. The picture lines are black on every GPU here (nothing is
  rendered).
* Each scene runs in its own process from an empty heap (`README.md`, How
  it works). A scene does not inherit the previous scene's GPU memory, as
  one board run of the list does.
* The OSAL mock models no memory limit and no tiler heap growth. The heap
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
| 10 | `bump:bump-render=normals` | failed, 0, 0, 0, 0, 0 |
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
| 21 | `jellyfish` | failed, 0, 0, 0, 0, 0 |
| 22 | `terrain` | **no end** (rc 139) |
| 23 | `shadow` | failed, 0, 0, 0, 0, 0 |
| 24 | `refract` | failed, 0, 0, 0, 0, 0 |
| 25 | `conditionals:vertex-steps=0:fragment-steps=0` | ok, 3, 3, 0, 0, 0 |
| 26 | `conditionals:vertex-steps=0:fragment-steps=5` | ok, 3, 3, 0, 0, 0 |
| 27 | `conditionals:vertex-steps=5:fragment-steps=0` | ok, 3, 3, 0, 0, 0 |
| 28 | `function:fragment-steps=5:fragment-complexity=low` | ok, 3, 3, 0, 0, 0 |
| 29 | `function:fragment-steps=5:fragment-complexity=medium` | ok, 3, 3, 0, 0, 0 |
| 30 | `loop:vertex-steps=5:fragment-steps=5:fragment-loop=false` | ok, 3, 3, 0, 0, 0 |
| 31 | `loop:vertex-steps=5:fragment-steps=5:fragment-uniform=false` | ok, 3, 3, 0, 0, 0 |
| 32 | `loop:vertex-steps=5:fragment-steps=5:fragment-uniform=true` | failed, 0, 0, 0, 0, 0 |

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
| 7 | `shading:shading=phong` | mali | other | `glCompileShader(5): online shaderc: the code generator refused this fragment shader: Mali(Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet) [fragment stage, 2037 bytes]` | 1 |
| 7 | `shading:shading=phong` | mali | compile failure | `gm2: compile-failed <id> 8a641531f03295fb: online shaderc: the code generator refused this fragment shader: Mali(Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet)` | 1 |
| 7 | `shading:shading=phong` | mali | glmark2 error | `Error: Failed to add fragment shader from file None:` | 1 |
| 7 | `shading:shading=phong` | mali | glmark2 error | `Error:   online shaderc: the code generator refused this fragment shader: Mali(Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet)` | 1 |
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
| 10 | `bump:bump-render=normals` | mali | other | `glCompileShader(5): online shaderc: the code generator refused this fragment shader: Mali(Valhall: a texture result's lanes other than its own pairs in order (a swizzle, a lane alone) is not lowered yet) [fragment stage, 2268 bytes]` | 1 |
| 10 | `bump:bump-render=normals` | mali | compile failure | `gm2: compile-failed <id> 487d34975c3c8a1e: online shaderc: the code generator refused this fragment shader: Mali(Valhall: a texture result's lanes other than its own pairs in order (a swizzle, a lane alone) is not lowered yet)` | 1 |
| 10 | `bump:bump-render=normals` | mali | glmark2 error | `Error: Failed to add fragment shader from file None:` | 1 |
| 10 | `bump:bump-render=normals` | mali | glmark2 error | `Error:   online shaderc: the code generator refused this fragment shader: Mali(Valhall: a texture result's lanes other than its own pairs in order (a swizzle, a lane alone) is not lowered yet)` | 1 |
| 10 | `bump:bump-render=normals` | mali | run | `the process ended with exit status 3` | 1 |
| 10 | `bump:bump-render=normals` | mali | scene | `glmark2: scene failed` | 1 |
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
| 21 | `jellyfish` | mali | other | `glCompileShader(7): online shaderc: the code generator refused this vertex shader: Mali(Valhall: a constant product in a shape Mesa's algebraic rules move or fold (a constant times a product with a constant, a negation of a negation, a constant in a fused` | 1 |
| 21 | `jellyfish` | mali | compile failure | `gm2: compile-failed <id> 08a26355a7bc5cc3: online shaderc: the code generator refused this vertex shader: Mali(Valhall: a constant product in a shape Mesa's algebraic rules move or fold (a constant times a product with a constant, a negation of a negation, a constant in a fused multiply-add) is no` | 1 |
| 21 | `jellyfish` | mali | glmark2 error | `Error: Failed to add vertex shader from file None:` | 1 |
| 21 | `jellyfish` | mali | glmark2 error | `Error:   online shaderc: the code generator refused this vertex shader: Mali(Valhall: a constant product in a shape Mesa's algebraic rules move or fold (a constant times a product with a constant, a negation of a negation, a constant in a fused multiply-add) is no` | 1 |
| 21 | `jellyfish` | mali | run | `the process ended with exit status 3` | 1 |
| 21 | `jellyfish` | mali | scene | `glmark2: scene failed` | 1 |
| 22 | `terrain` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 22 | `terrain` | mali | other | `glCompileShader(5): online shaderc: the code generator refused this fragment shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lowered yet) [fragment stage, 3252 bytes]` | 1 |
| 22 | `terrain` | mali | compile failure | `gm2: compile-failed <id> 1637be2eef2e8a5e: online shaderc: the code generator refused this fragment shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lowered yet)` | 1 |
| 22 | `terrain` | mali | glmark2 error | `Error: Failed to add fragment shader from file None:` | 7 |
| 22 | `terrain` | mali | glmark2 error | `Error:   online shaderc: the code generator refused this fragment shader: Mali(Valhall: arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lowered yet)` | 1 |
| 22 | `terrain` | mali | GL error | `GL error 0x501 in glGetAttribLocation` | 30 |
| 22 | `terrain` | mali | GL error | `GL error 0x501 in glGetUniformLocation` | 30 |
| 22 | `terrain` | mali | other | `glCompileShader(7): online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups,` | 1 |
| 22 | `terrain` | mali | compile failure | `gm2: compile-failed <id> c549a79aadfd095b: online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups, is not lowered yet)` | 1 |
| 22 | `terrain` | mali | glmark2 error | `Error:   online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups, is not lowered yet)` | 6 |
| 22 | `terrain` | mali | other | `glCompileShader(13): online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups,` | 1 |
| 22 | `terrain` | mali | compile failure | `gm2: compile-failed <id> 4d266cda76461dc0: online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups, is not lowered yet)` | 1 |
| 22 | `terrain` | mali | other | `glCompileShader(15): online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups,` | 1 |
| 22 | `terrain` | mali | compile failure | `gm2: compile-failed <id> e043e1e89bacfac4: online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups, is not lowered yet)` | 1 |
| 22 | `terrain` | mali | other | `glCompileShader(17): online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups,` | 1 |
| 22 | `terrain` | mali | compile failure | `gm2: compile-failed <id> bdfd8dd627aa0bf2: online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups, is not lowered yet)` | 1 |
| 22 | `terrain` | mali | other | `glCompileShader(23): online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups,` | 1 |
| 22 | `terrain` | mali | compile failure | `gm2: compile-failed <id> bbba1ac2cdc22b1a: online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups, is not lowered yet)` | 1 |
| 22 | `terrain` | mali | other | `glCompileShader(25): online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups,` | 1 |
| 22 | `terrain` | mali | compile failure | `gm2: compile-failed <id> 8c8662245addb598: online shaderc: the code generator refused this fragment shader: Mali(Valhall: a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups, is not lowered yet)` | 1 |
| 22 | `terrain` | mali | other | `[terrain] <default>:GL error 0x502 in current_drawable_program` | 1 |
| 22 | `terrain` | mali | GL error | `GL error 0x502 in current_drawable_program` | 1 |
| 22 | `terrain` | mali | other | `gm2: mali-crash signal 11: glmark2-host-mali+0x99d71 libc.so.6+0x45cb0 glmark2-host-mali+0xce578 glmark2-host-mali+0x159a88 glmark2-host-mali+0x15857a glmark2-host-mali+0x150b4d glmark2-host-mali+0x95db6 glmark2-host-mali+0xca434 glmark2-host-mali+0x96d0a libc.so.6+0x2a601 libc.so.6+0x2a718 glmark2-host-mali+0x95515` | 1 |
| 22 | `terrain` | mali | run | `the process ended with exit status 139` | 1 |
| 22 | `terrain` | mali | run | `no scene-end line: the scene never finished` | 1 |
| 23 | `shadow` | mali | other | `mali: gpu_id 0xa8670005 (G610, core_features 0x0), tiler_features 0x809, 92 user registers; tiler heap ctx 0x8000000000, first chunk 0x8000001000, chunk 0x200000` | 1 |
| 23 | `shadow` | mali | other | `glCompileShader(13): online shaderc: the code generator refused this fragment shader: Mali(Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet) [fragment stage, 724 bytes]` | 1 |
| 23 | `shadow` | mali | compile failure | `gm2: compile-failed <id> cf4bf899d84af04d: online shaderc: the code generator refused this fragment shader: Mali(Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet)` | 1 |
| 23 | `shadow` | mali | glmark2 error | `Error: Failed to add fragment shader from file None:` | 1 |
| 23 | `shadow` | mali | glmark2 error | `Error:   online shaderc: the code generator refused this fragment shader: Mali(Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet)` | 1 |
| 23 | `shadow` | mali | glmark2 error | `Error: Failed to set up the ground renderer` | 1 |
| 23 | `shadow` | mali | run | `the process ended with exit status 3` | 1 |
| 23 | `shadow` | mali | scene | `glmark2: scene failed` | 1 |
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
| 32 | `loop:vertex-steps=5:fragment-steps=5:fragment-uniform=true` | mali | other | `glCompileShader(5): online shaderc: the code generator refused this fragment shader: Mali(Valhall: a loop Mesa keeps (a run-time bound) in a mediump fragment shader (its fp16 vectors carried across the back edge) is not lowered yet) [fragment stage, 879 b` | 1 |
| 32 | `loop:vertex-steps=5:fragment-steps=5:fragment-uniform=true` | mali | compile failure | `gm2: compile-failed <id> 3678074e44f2c92c: online shaderc: the code generator refused this fragment shader: Mali(Valhall: a loop Mesa keeps (a run-time bound) in a mediump fragment shader (its fp16 vectors carried across the back edge) is not lowered yet)` | 1 |
| 32 | `loop:vertex-steps=5:fragment-steps=5:fragment-uniform=true` | mali | glmark2 error | `Error: Failed to add fragment shader from file None:` | 1 |
| 32 | `loop:vertex-steps=5:fragment-steps=5:fragment-uniform=true` | mali | glmark2 error | `Error:   online shaderc: the code generator refused this fragment shader: Mali(Valhall: a loop Mesa keeps (a run-time bound) in a mediump fragment shader (its fp16 vectors carried across the back edge) is not lowered yet)` | 1 |
| 32 | `loop:vertex-steps=5:fragment-steps=5:fragment-uniform=true` | mali | run | `the process ended with exit status 3` | 1 |
| 32 | `loop:vertex-steps=5:fragment-steps=5:fragment-uniform=true` | mali | scene | `glmark2: scene failed` | 1 |

Entries with no finding on any GPU: none.

### Shaders

63 distinct shader texts (27 vertex, 36 fragment) passed to glShaderSource, in `<out>/shaders/` of the run (`index.txt` maps each to its entries; not committed, tools/shaders/glmark2/README.md).
<!-- generated by tools/hostharness/glmark2/report.py: end -->
