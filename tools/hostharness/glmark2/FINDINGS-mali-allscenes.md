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

On main `7183f671` (`tests: PowerVR 4x depth/stencil resolve at dEQP sizes
119x131 and 40x40 (host-only)`) with the change that rewrote this file (the
NEGNEG lowering, `docs/notes/mali-negneg.md`), glmark2 at
`22c527cb0556f3a1ac4445aaa52cc532760928d5` (a git checkout, verified by
`run.sh`):

```sh
tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" build/glmark2-host powervr   # the shader corpus, GM2_WRITE=0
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
registers`, one line per scene in the table below) and built its clear and
preload programs; nothing in it needed a change to run here.

The previous record of this file was made at main `7b2246c0` (14 clean
scenes). The compiler moved since (plans #367, #387 and #402's lowering
items: the non-finite constant folds, `TEX_COORD` `425b`, the effect2d and
blur look-ups, the gl_FragCoord fp16 forms, `INT_VALUE`). Every scene's row
below agrees with `tests/mali_glmark2_corpus.rs`, which pins the first
refusal of every shader and program of the corpus
(`tests/fixtures/mali_glmark2_verdicts.txt`: 69 shaders, 52 compile, 31
programs link, 23 of 33 scenes compile-clean; at `7183f671` without the
change too, the fixture unchanged since `a27396fa`, and the change moves
three fragment shaders to a later refusal, below);
`docs/notes/mali-glmark2-forecast.md` sections 1 and 2 give the per-shader
moves.

## Result

**23 of 33 scenes are clean** (status ok, no refused draw, no GL error, no
incomplete texture): 0 and 1 (`build`), 2, 3 and 4 (`texture`), 5 and 6
(`shading` gouraud, blinn-phong-inf), 9 (`bump` high-poly), 12 and 13
(`effect2d`), 14 (`pulsar`), 15 and 16 (`desktop` blur and shadow), 17, 18
and 19 (`buffer`), 25, 26 and 27 (`conditionals`), 28 and 29 (`function`),
30 and 31 (`loop`). Their lines in the table are the back end's start-up
lines and the `glmark2-picture` line every GPU's run logs, black as nothing
is rendered; each ran 3 frames (3 draws for the one-object scenes, 15 for
`pulsar`, 56 for `desktop` blur, 107 for `desktop` shadow). Scene 15 raises
no GL error any more (352 while its blur shaders were refused). 9 scenes
fail at setup (glmark2 exits with status 3 after a shader it needs is
refused: 7, 8, 10, 11, 20, 21, 23, 24, 32), and terrain (22) crashes in
glmark2 itself. No draw was refused by the back end, no draw sampled an
incomplete texture, no framebuffer was incomplete, no GPU memory ran out,
and no submit was refused by the OSAL mock, in any scene. The depth-only
framebuffer of `desktop` shadow (16, the shadow-map pass) is complete and
its 107 draws run (`D-DEPTHONLY` is closed on the host).

The one deviation from "refusals only" is a uniform look-up of a name the
linked program does not have, answered with location -1 and no GL error:
`no uniform 'ModelViewMatrix'` in scenes 5 and 6, `'NormalMap'` and
`'HeightMap'` in scene 9 (the high-poly program reads neither map); the
scenes are clean.

Every failure has one root cause: **the Mali code generator
(`src/shaderc/online/mali`) refuses a shader**. That refusal work is plan
#367's lowering items (`src/shaderc/online/mali`); this file only lists
which glmark2 scene each refusal stops. The GL errors and the crash are
what glmark2 does next with a program that did not compile.

### Compiler refusals, by cause

The first refusal glmark2 meets in each failing scene (the corpus fixture's
first refusal per shader; terrain goes on after a refusal and meets
several), with the text after `Mali(Valhall: ` in the compile log and the
family of `docs/notes/mali-glmark2-forecast.md` section 2; scenes are entry
numbers of the table below.

| code | cause (the compiler's words) | stage, shaders | scenes | count |
|---|---|---|---|---|
| `ARITH_CONST` | a constant product in a shape Mesa's algebraic rules move or fold (a constant times a product with a constant, a negation of a negation, a constant in a fused multiply-add) is not lowered yet | vertex `08a2` (jellyfish) | 21 | 1 |
| `TEX_LANES` | a texture result's lanes other than its own pairs in order (a swizzle, a lane alone) is not lowered yet | fragment `487d` | 10 | 1 |
| `TEX_MULTI` | a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups, is not lowered yet | fragment `77c5` (bump height), `3fae` (refract); terrain `4d26`, `8c86`, `bbba`, `bdfd`, `c549`, `e043` | 11, 22, 24 | 3 |
| `ARITH` | arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs) is not lowered yet | terrain fragment `1637` | 22 | 1 |
| `FS_OPERAND` | a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a uniform first) is not lowered yet | fragment `c565` (ideas), `fea0` (cel) | 8, 20 | 2 |
| `FRAGCOLOR_LANE` | a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet | fragment `8a64` (phong), `cf4b` (shadow) | 7, 23 | 2 |
| `LOOP_FP16` | a loop Mesa keeps (a run-time bound) in a mediump fragment shader (its fp16 vectors carried across the back edge) is not lowered yet | fragment `3678` | 32 | 1 |

Behind them, in a shader glmark2 does not reach yet: ideas `1aca`
(`FRAGCOLOR_LANE`). Gone since the previous record: `TEX_COORD`,
`CONST_FOLD` (the non-finite folds of `994f`, `d442`; `fea0` and `487d` now
stop at a later family), the effect2d and blur `TEX_MULTI` shapes (`3c3d`,
`ba8e`, `68af`, `7f17`), `ARITH` `cf4b` (now `FRAGCOLOR_LANE`),
`CONTROL_FLOW` `51b2`, `FS_OPERAND` `8ee5`, `FRAGCOORD_FP16` `849c`, and
`INT_VALUE` and `TEX_COORD` of ideas (`c565` now stops at `FS_OPERAND`,
`df64` compiles). The change of this record moved phong `8a64`, cel `fea0`
and refract `3fae` past `ARITH_CONST` (`dot(-p, -p)` of `normalize(-p)`, a
product of two negations) to the families above. Section 1 of the forecast
note lists every program's both stages.

### What follows a refusal

* **Setup failure** (9 scenes: 7, 8, 10, 11, 20, 21, 23, 24, 32): glmark2
  prints `Error: Failed to add vertex|fragment shader from file None:` and
  the log, the scene's setup fails, and the process exits with status 3
  (`run`, `scene` findings). Scene 21 (`jellyfish`) stops at its vertex
  shader `08a2`; scene 23 (`shadow`) at its fragment shader `cf4b` before
  any depth texture is made.
* **GL errors with entry point** (22 before its crash): `GL error 0x501 in
  glGetAttribLocation` and `glGetUniformLocation` and `0x502 in
  current_drawable_program`, each the error ES 2.0 asks for when a client
  goes on with a program that did not link, not a defect of the GL core.
  No other scene raises one.
* **terrain (22) crashes** (signal 11, exit 139, no scene-end line) after 7
  of its fragment shaders were refused (`1637`, `c549`, `4d26`, `e043`,
  `bdfd`, `bbba`, `8c86`; its vertex shaders compile), as in the previous
  record: the main terrain program's fragment shader is among them, so
  `TerrainRenderer::init_program` returns at
  `src/scene-terrain/terrain-renderer.cpp:92` before
  `mesh_.set_attrib_locations` (terrain-renderer.cpp:136) runs, and
  `Mesh::render_vbo` (glmark2 `22c527cb` `src/mesh.cpp:575`) reads element
  0 of the empty `attrib_locations_`: an out-of-range
  `std::vector::operator[]`. A crash of glmark2, not of YakoGL; the read
  gives signal 11 (rc 139) on the host and SIGABRT (rc 134) on the board,
  through libstdc++'s bounds assertion (`tools/cts/RESULTS.md`). The
  `gm2: mali-crash` frames of this run are not resolved against the
  binary's symbols.

### New causes not owned by the compiler work

None. The GL errors are the client's consequence of a refused shader and
the errors ES 2.0 specifies; the crash is glmark2's. No refused draw, no
incomplete texture, no incomplete framebuffer and no OSAL refusal came out
of the back end. The setup and draw causes the forecast note names
(`D-DEPTHONLY`, `D-NPOTMIP`, `D-DEPTHTEX`): `D-DEPTHONLY` is passed by
scene 16; `refract` (24, `D-NPOTMIP`) and the shadow scene (23,
`D-DEPTHTEX`) still stop at a fragment shader before their render targets
are made, so the host run does not reach them; the board run does.

### Limits of this record

* No command stream is executed: what the GPU would do with the streams of
  the 23 clean scenes (fault, hang, wrong picture) is the board run's to
  find. The picture lines are black on every GPU here (nothing is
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
