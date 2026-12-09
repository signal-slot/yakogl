<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): the expected glmark2-es2 refusals, by scene

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `22c527cb0556f3a1ac4445aaa52cc532760928d5`, `22c527cb`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Forecast of the glmark2-es2 run of the `gpu-mali` back end on the
NanoPC-T6 (issues #20, #7, #33), made on the host from the compiler's
verdicts, current at plan #367 lower-train-5 (`b8ce3f0a4`, 2026-12-01) plus
the vertex `pow(x, 2.0)` lowering (`cee6376c9`, 2026-12-02). **27 of 33
scenes compile-clean, 6 are refused.** Nothing here was rendered: a board
run confirms or refutes it. The board's record is `ee126da72:tools/cts/RESULTS.md`
(section "Mali: NanoPC-T6 glmark2-es2"); this note holds the design and the
causes, not the results of a session.

- **Verdicts**: `tests/fixtures/mali_glmark2_verdicts.txt`, pinned by
  `tests/mali_glmark2_corpus.rs` (the first refusal of every shader and
  program; the test fails if one moves back). The fixture last changed in
  the `pow(x, 2.0)` commit `cee6376c9` (before it, in lower-train-5's
  `b8ce3f0a4`).
- **glmark2** `22c527cb0556f3a1ac4445aaa52cc532760928d5` (2023.01), the
  commit `tools/hostharness/glmark2/run.sh` pins. Its shader corpus is
  GPL-3.0 text and is never committed.
- **Feature set** `MALI_CONFIG` of `tools/check.sh`
  (`host-test,gpu-mali,shaderc-online,no-shader-table`), plus `osal-linux`
  and `report-es2` for the harness build
  (`tools/hostharness/glmark2/mali/CMakeLists.txt`).
- **Scene numbers** are the entry order of glmark2's default list, as in the
  fixture and the harness.

## How it was made

1. **The compiler's view**: the fixture. Each scene lists the first refusal
   of each of its shaders (a stage gives its first refusal only: the
   compiler stops at the first gap); every program pair whose two stages
   compile links, so no fixture line is a link failure. A scene is
   compile-clean when every shader it uses compiles and every program it
   links builds; that says nothing about the picture.
2. **The glmark2 view**: the Mali host harness,
   `GM2_WRITE=0 tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" build/glmark2-mali mali`,
   run on all 33 scenes. It runs the GL core, the online
   compiler and the back end's command generation; no stream is executed.
   Its first refusal per scene agrees with the fixture. (The committed
   `tools/hostharness/glmark2/FINDINGS-mali-allscenes.md` still reads 14
   clean scenes; a run without `GM2_WRITE=0` rewrites it.)

## 1. By scene

Re-measured at `cee6376c9` (lower-train-5's `b8ce3f0a4` plus the vertex
`pow(x, 2.0)` lowering, `docs/notes/mali-lower5-pow2.md`; host only, glmark2
`22c527cb`), and re-run on the integration tip of 2026-12-03 with the same
figures. The rows are `tests/fixtures/mali_glmark2_verdicts.txt` as
that commit pinned it; the test (`tests/mali_glmark2_corpus.rs`) prints **69
shaders, 60 compiled; 39 pairs tried, 39 linked; 27 of 33 scenes
compile-clean**. Against `b8ce3f0a4` (26 clean) scene 21 (jellyfish, vs
`08a2`) moved to clean and its pair `08a2+22fc` links; no shader moved back. `clean` = every shader compiles; that
says nothing about the picture. The codes are section 2's. A stage gives its
first refusal only.

| # | scene | verdict | first refusal per shader |
|---|---|---|---|
| 0-6, 9, 10, 12-19, 21, 23, 25-32 | `build`, `texture`, `shading` gouraud / blinn-phong-inf, `bump` high-poly and normals, `effect2d` (3x3, 5x5), `pulsar`, `desktop` (blur, shadow), `buffer`, `jellyfish`, `shadow`, `conditionals`, `function`, `loop` | **clean** | — |
| 7 | `shading:shading=phong` | refused | FS `8a64` `FS_OPERAND` |
| 8 | `shading:shading=cel` | refused | FS `fea0` `FS_OPERAND` |
| 11 | `bump:bump-render=height` | refused | FS `77c5` `TEX_MULTI` |
| 20 | `ideas:speed=duration` | refused | FS `1aca` `FRAGCOLOR_LANE`; FS `c565` `FS_OPERAND` |
| 22 | `terrain` | refused | FS `1637` `ARITH`; FS `c549`, `4d26` `TEX_MULTI` |
| 24 | `refract` | refused | FS `3fae` `TEX_MULTI` |

**Compile-clean (27)**: 0-6, 9, 10, 12-19, 21, 23, 25-32. **Refused (6)**: 7,
8, 11, 20, 22, 24. Earlier measurements: at `b8ce3f0a4` (26 clean) scenes
23 (`cf4b`) and 32 (`3678`) had moved to clean, and phong `8a64` from
`FRAGCOLOR_LANE` to `FS_OPERAND`; at `129b0f57f` (24 clean) scene 10
had moved to clean (`487d`, `docs/notes/mali-tex-swizzle.md`) with
`ARITH_CONST` lowered in `8a64`, `fea0`, `3fae` and `08a2` and terrain's
four tilt-shift shaders (`docs/notes/mali-tilt-shift.md`); at `5a24fedb`
(23 clean), against `b08baac7` (16 clean), scenes 2, 3, 4, 6, 9, 12 and 29
had moved to clean. In the glmark2 run at `5a24fedb` the refused scenes
other than terrain ended with exit status 3 at `Failed to add fragment
shader` (`vertex` for 21), and terrain got past its refusals and died in
glmark2 itself; section 3 tells where that stands now.

## 2. The causes still open

The message is `MaliError::message`'s text
(`src/shaderc/online/mali/mod.rs`).  **Alone**: scenes whose only remaining
family it is (as far as the first refusal shows; a lowering can uncover a
later one).

| code | message (start) | shaders | scenes | alone |
|---|---|---|---|---:|
| `TEX_MULTI` | a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups | FS `77c5` `c549` `4d26` `3fae` | 11, 22, 24 | 2 (11, 24) |
| `FS_OPERAND` | a fragment shader operand of a form or in a place no reference draws | FS `8a64` `fea0` `c565` | 7, 8, 20 | 2 (7, 8; 20 with `1aca`) |
| `FRAGCOLOR_LANE` | a gl_FragColor lane other than the varying's own lane or a constant | FS `1aca` | 20 | 0 |
| `ARITH` | arithmetic other than +, -, * and a dot or matrix product | FS `1637` | 22 | 0 |

Order of scenes unblocked (greedy, arithmetic of the table, not a
measurement): `TEX_MULTI` 11, 24 (29 clean); `FS_OPERAND` 7, 8 (31) and,
with `FRAGCOLOR_LANE`, 20 (32); then 22 (`ARITH` and `TEX_MULTI`) for 33.

**Gone.** Since lower-train-5 the four codes are the corpus's whole
refusal set:
every other family the forecast of `95f20610` named compiles its glmark2
shaders or stops at one of these. `ARITH_CONST` (lower-arith-const
`420ea31e4`), the vertex `ARITH` and `FMA` of conditionals, function and loop
(lower-vs-arith), `CONST_FOLD`, the `-0.0` fold (lower-const-fold), the
fragment `ARITH` of the lit and blur kernels (lower-fs-arith), `TEX_COORD`
and jellyfish `8ee5`'s `FRAGCOLOR_LANE` (lower-texcoord-lane `5244a7f57`),
`TEX_VERTEX` `18bc` (lower-tex-vertex `80403eba6`), `FAU_PAGE`
(lower-fau-page `443c62f5d`), `INT_VALUE` and the counted vertex loops
(lower-int-loops `011bade01`, lower-ideas `17a30a209`, lower-train-2
`a27396fa0`), `FRAGCOORD_FP16` (lower-fragcoord16 `989699406`), and the
look-up, `849c` and `NONFINITE_CONST` refusals (lower-fma `ceebd3aee`,
lower-nonfinite-const `d9b4a26d7` with its train), and `ALGEBRAIC_FORM`,
jellyfish `08a2`'s `pow(x, 2.0)` (lower-train-5,
`docs/notes/mali-lower5-pow2.md`).

**Not first refusals.** `CONTROL_FLOW` and `LOCALS` are gone: no glmark2
shader stops on an `if` or on its locals (`MAX_LOCALS` is 256; the most a
shader uses is 195, terrain fs `1637`). The varying link rules are gone: all
39 pairs whose two stages compile link. The vertex shaders are all clean:
the six refused scenes stop in fragment shaders only.

## 3. What the host harness shows past the compiler

From the all-scenes run of 2026-12-03 on `cee6376c9` (section
"How it was made"):

- **No draw was refused by the back end** in any scene, no draw sampled an
  incomplete texture, no framebuffer was incomplete, no GPU memory ran out
  and no submit was refused by the OSAL mock. The depth-only framebuffer is
  complete twice over: `desktop` shadow (16, 107 draws) and the `shadow`
  scene (23), whose second pass samples the depth texture its depth-only
  pass wrote, both ending with 0 refused draws and 0 incomplete-texture
  draws. `D-DEPTHONLY` (c3) is done on the host
  (`DRAWS_WITHOUT_COLOUR`, `docs/notes/mali-depth-only.md`,
  `tests/mali_depthonly_gl.rs`, `tests/mali_depthtex_gl.rs`).
- **GL errors: none** in the 27 clean scenes. Scene 15 (`desktop` blur) ran
  3 frames and 56 draws with 0 errors now that its blur shaders compile
  (it raised 352 while they were refused). Scenes 5 and 6 print one
  `no uniform 'ModelViewMatrix'` line each and 9 and 10 one `NormalMap` or
  `HeightMap` line: glmark2 look-ups of names the program lacks, answered
  with location -1 and no GL error.
- **The 5 scenes refused at setup** (7, 8, 11, 20, 24) print
  `Error: Failed to add fragment shader from file None:` and the compile
  log, and exit with status 3; ideas (20) stops at `c565` first, with
  `1aca` behind it (section 1). Any GL error such a scene raises is ES 2.0's
  answer to an unlinked program, not a defect of the GL core.
- **terrain (22) aborts in glmark2 itself, and that is no separate cause:**
  the abort goes once its fragment shaders `1637`, `4d26` and `c549`
  compile. With those three refused (section 1),
  `TerrainRenderer::init_program()` (`src/scene-terrain/terrain-renderer.cpp`)
  returns at its `load_shaders_from_strings` test, and
  `TerrainRenderer::render` reaches `Mesh::render_vbo` (`src/mesh.cpp:575`),
  whose `attrib_locations_[0]` read is out of range: glmark2's own
  `std::vector::operator[]`, not YakoGL. On the board (main `da65355e`)
  libstdc++'s bounds assertion turns that into SIGABRT (rc 134); the host
  build carries no assertion, reads out of range and gets SIGSEGV (rc 139,
  no scene-end line, after 14 `0x501 in glGetAttribLocation`, 14
  `0x501 in glGetUniformLocation` and one `0x502 in
  current_drawable_program`). The abort belongs to scene 22's two families
  (`ARITH` in `1637`, `TEX_MULTI` in `c549` and `4d26`), nothing else.
- **Fixed on the host:** `D-NPOTMIP` (refract's 1600x1200 colour target
  kept one mip level; it now holds its 11 levels and the Mali describes
  them in place, docs/notes/mali-npot-mip.md, `tests/mali_npot_mip.rs`). No
  board picture yet: scene 24 does not compile.
- **`D-DEPTHTEX` is reached on the host and passes:** `shadow` (23) now
  compiles and runs both of its passes — the depth-only FBO, then a draw
  sampling that depth texture — with no incomplete-texture draw and no
  refused draw (the depth plane holds what was never written; nothing is
  executed). The values a sampled depth texture gives are pinned through
  `mali_depth_resolve` to R32F by `tests/mali_depth_texture.rs`, the GL
  shape by `tests/mali_depthtex_gl.rs`; the board's gl_test case 169 is the
  board evidence. Shadow's remaining blocker was the compiler, not the draw
  path: `BOOL_AND` and `CONTROL_FLOW` in its fragment shader `cf4b` — the
  `&&` of the two compares on the shadow-map read and the branch around it
  (`docs/notes/mali-bool-and.md`, `docs/notes/mali-control-flow.md`) —
  lowered by lower-train-2 and lower-train-5. No texture-format or blend
  refusal is expected (unsized `GL_RGB`/`GL_RGBA` `GL_UNSIGNED_BYTE`,
  float32 attributes, fixed-function blends in `src/mali/blend.rs`).

## 4. Risks the host cannot see

- No command stream is executed: a GPU fault, hang or wrong picture is the
  board run's to find, and the 27 clean scenes are where it can happen:
  `pulsar` (15 draws), `desktop` blur and shadow (800x600 RGBA8 FBO
  textures sampled and blended with fixed function; 56 and 107 draws),
  `jellyfish` (6 draws, two blended texture units), `shadow` (9 draws over
  its depth-only pass and its sample), the `loop` and `function` scenes.
- `loop:…:fragment-uniform=true` (`3678`) compiles since lower-train-5 and
  ran its 3 frames on the host: its uniform-bounded fragment loop is now
  live for the board run, the hang-risk class of
  `docs/notes/mali-gles2-forecast.md` section 3. `ideas` (540 draws) and
  `terrain` (nine passes into FBOs) are where the frame arenas and
  `SLOT_STILL_IN_FLIGHT` show first, once they compile.
- Behind a first refusal the next may come: every refused shader names only
  its first gap, and section 2's four codes are the whole first-refusal
  set — what stands behind each of them is not known until the one before
  is lowered.

## 5. Where each cause belongs

The compiler causes are #33. The four families of section 2 are the
refusals left (scenes 7, 8, 11, 20, 22, 24). `D-DEPTHONLY` is done on the
host, and `D-NPOTMIP` and `D-DEPTHTEX` pass there (section 3); they are
#32's until a board picture confirms them.

## 6. How to redo it

Run `GM2_WRITE=0 tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" build/glmark2-mali mali`
(without `GM2_WRITE=0` it rewrites `FINDINGS-mali-allscenes.md`). The
per-shader table is
`cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_glmark2_corpus -- --nocapture`.
Recheck when `src/shaderc/online/mali/**`, `src/mali/backend.rs`
(`DRAWS_WITHOUT_COLOUR`, `MIP_LEVEL_ALIGN`) or `src/gl/texture.rs`
(`npot_mip_chains`) move.

## 7. Verdin iMX95 (Mali-G310)

Forecast of glmark2-es2 on the Verdin iMX95 (issue #7, B-items of
`docs/notes/pre-study-imx95.md` section 8), current at main `d6646434`
(2026-11-25). **Method: reading files and arithmetic on the host. Nothing
was built for, run on or measured on the board, and no scene was
rendered.** The compile verdicts of sections 1 and 2 carry over: the
iMX95 runs the same in-process compiler (`src/shaderc/online/mali`) on arch
major 10 as the G610, so the 27 compile-clean and 6 refused scenes are the
same list; only frame times and memory differ.

### 7.1 Two build gaps in the Zephyr sample

`driver/samples/zephyr/glmark2` (the Zephyr image; not
`tools/cts/mali-glmark2-build.sh`, which builds the T6's Linux
`glmark2-es2-mali` over panthor and has no iMX95 arm) is not set up for
`verdin_imx95`. Two things are missing (found by reading the files; no
`west build` was run):

1. **`driver/samples/zephyr/glmark2/CMakeLists.txt`** has the board
   includes for the STM32MP257F-DK (`^stm32mp257f_dk`) and the T6
   (`^nanopc_t6`) but none for the iMX95. The dEQP sample has it
   (`driver/samples/zephyr/deqp/CMakeLists.txt:39`):
   `include("${CMAKE_CURRENT_SOURCE_DIR}/../common/verdin_imx95.cmake")`,
   before `find_package(Zephyr)`. That file puts the board layer's
   `driver/zephyr/lib/board/verdin_imx95/app.conf` and the sample's
   `verdin_imx95.conf` into `EXTRA_CONF_FILE` (in that order) and the
   board's `app.overlay` into `EXTRA_DTC_OVERLAY_FILE`, and stops with
   `FATAL_ERROR` if the sample has no `verdin_imx95.conf`. Without the
   include the image has no Mali board layer and no overlay.
2. **`driver/samples/zephyr/glmark2/verdin_imx95.conf` (not in the tree: removed or never committed)** (new, beside the
   `CMakeLists.txt`, modelled on `driver/samples/zephyr/deqp/verdin_imx95.conf`).
   It is not a `boards/verdin_imx95*.conf`: Zephyr merges that before
   `app.conf`, which would win over it (`common/verdin_imx95.cmake`). It
   needs `CONFIG_YAKOGL_MALI_CARVEOUT_BYTES` for glmark2 (7.2),
   `CONFIG_YAKOGL_VERDIN_IMX95_DISPLAY=n` for a read-back first run (the
   panel is B6), and a lifetime and hold for 33 scenes in one image
   (`boards/nanopc_t6.conf` uses 900 s and 20 s; the dEQP file's 600 s and
   0 are per row), with `ALIVE_S=60` and `HOLD_FAIL_S` as the dEQP file.
   `prj.conf` is shared and already sets the 96 MiB libc heap
   (`CONFIG_COMMON_LIBC_MALLOC_ARENA_SIZE=100663296`).

### 7.2 Memory: the GL carve-out stays at 94 MiB or less

The board's RAM is the 256 MiB window at `0xd0000000` (`zephyr,sram`,
`driver/samples/zephyr/deqp/README.md`, "Memory"). The carve-out is
`.noinit`, so it counts with the image. Two differences from the T6:

- On the iMX95 `CONFIG_YAKOGL_MALI_CARVEOUT_BYTES` **includes** the board
  layer's window memory, `CONFIG_YAKOGL_MALI_WINDOW_BYTES` 9,011,200
  (8800 KiB; `driver/zephyr/lib/board/verdin_imx95/app.conf`: 32 MiB +
  9,011,200 = 42,565,632). The dEQP file adds it by hand
  (`67108864 + 9011200 = 76120064`). The T6's layer has no window, and its
  100,663,296 is all GL memory.
- The T6's glmark2 image is 261,111,808 bytes of 268,435,456
  (`boards/nanopc_t6.conf`). Without its 96 MiB heap and 96 MiB carve-out
  that is 59,785,216 bytes (57 MiB) of code, data, assets and bss. Assuming
  the iMX95 image is no larger (same sources and Mali back end; its board
  layer is the open figure): 59,785,216 + 100,663,296 (heap) + GL +
  9,011,200 <= 268,435,456 gives **GL <= 98,975,744 bytes, 94.4 MiB**.

So the GL part is **94 MiB (98,566,144) at most**, i.e.
`CONFIG_YAKOGL_MALI_CARVEOUT_BYTES` <= 107,577,344 with the heap at 96 MiB,
which leaves 409,600 bytes. **Suggested first value: 92 MiB of GL**
(`96,468,992 + 9,011,200 = 105,480,192`, 2.5 MiB left); a build's AArch64
header `image_size` then decides. The scenes need less: refract peaks at
about 56 MB and terrain needs over 30 MB (`boards/rpi_4b.conf`), build and
shading 18,932 KiB at most (T6 board run, 2026-11-23). The dEQP image's
64 MiB would also hold them by those figures, with less room for refract's
and shadow's 1600x1200 targets. Nobody has measured glmark2's heap use on
the iMX95, so do not lower the heap on this note.

### 7.3 Per-scene frame time against the T6

**The T6 baseline is thin.** Its recorded timings are the Linux pbuffer
run of 2026-11-11 (`90f76f252:tools/cts/RESULTS.md`, "Mali: NanoPC-T6 glmark2-es2"),
where 31 scenes were refused: desktop shadow 0.96 ms (1042 FPS) is the one
scene that compiled and drew; blur (1.15 ms) and `buffer` (0.36-0.71 ms)
ran on after refusals, so their times are not shader costs. The Zephyr T6
record (score 119, two scenes) is flip-bound, not GPU speed. Every figure
below is therefore a scaling rule applied to that one number and the
shader mix, not a prediction from a per-scene T6 measurement.

| | T6 (G610) | Verdin iMX95 (G310) | factor |
|---|---|---|---|
| shader cores | 4 (`shader_present 0x50005`, `mali-g310-vs-g610.md`) | 1 (`SHADER_PRESENT 0x1`) | 4 |
| GPU clock | 850 MHz (devfreq, 2026-11-11; 300 MHz on 2026-10-19; `driver/docs/nanopc-t6-mali.md`) | 500, 800 or 1000 MHz by SCMI performance level; the sequence of `imx95-gpu-power.md` selects index 2 = 800 MHz | 1.06 at 800 |
| per-core rates | G610 row of the model table | G310 row (`mali-g310-vs-g610.md`, table line 54) | not compared here |

- **GPU-bound scenes**: about 4 x 1.06 = **4.2x the T6's time at 800 MHz**
  (3.4x at 1000 MHz, 6.8x at 500 MHz), assuming one core and the same
  per-core pipelines.
- **CPU/driver-bound scenes** (small meshes, many draws: `build`,
  `buffer`, `ideas`, `pulsar`): bound by command generation and submit on
  an A55 under Zephyr against the T6's A76 on Linux. No A55 figure exists
  for this code; expect **1x to 3x**, not 4x.
- **Desktop shadow** (0.96 ms): about 4 ms (250 FPS) if GPU-bound, 1 to 3
  ms if CPU-bound. Either is below 16.7 ms, so with the panel (B6) the
  score is the display's flip rule, as on the T6.

| scenes | class | iMX95 vs T6 |
|---|---|---|
| 0, 1 `build`; 5 `shading=gouraud` | CPU/driver, low pixel cost | 1-3x |
| 13 `effect2d` 5x5, 14 `pulsar`, 17-19 `buffer` | CPU / upload bound | 1-3x |
| 15 blur, 16 shadow | fill and FBO (800x600), 56 and 107 draws | 3-4x |
| 25-27 `conditionals`, 28 `function` low, 30, 31 `loop` | full-screen fragment ALU | about 4.2x |
| the 6 refused scenes | stop in setup, as on the T6 | no frame time |

Once the compiler lowering (section 2) lets them compile, `terrain` and
`refract` would be the slowest: about 4.2x plus
whatever the CPU resolve of the 1600x1200 depth costs (`D-NPOTMIP`,
`D-DEPTHTEX`, section 3), possibly hundreds of ms a frame on an A55.

### 7.4 Scenes most at risk

- **Memory** (7.2): `refract` (1600x1200 colour target plus depth texture,
  about 56 MB), `terrain` (nine FBO passes, over 30 MB) and `shadow`
  (1600x1200 depth). They fit 92-94 MiB by those figures; `refract`'s
  out-of-memory refusal on the Pi 4 at 48 MiB (`boards/rpi_4b.conf`) is the
  precedent for a carve-out set too low. Watch `terrain` and `refract`.
- **Tile buffer budget**: `mali-g310-vs-g610.md` section 5 says `TIB_BUDGET`
  and `MEASURED_TILER_LEVELS` are gone (the budget comes from the GPU's
  `CORE_FEATURES` and `TILER_FEATURES`); the plan text that still names them
  as G610 constants is out of date against that note. On a G310v1-v3 the
  halved tile buffer matters only for 12 bytes a pixel or more (3-4 targets
  or 4x multisampling); at one sample the Z bound is 1024 pixels against
  2048 on the G610, never below the 1024 clamp. glmark2 draws one RGBA8
  target plus depth at 1x, so **no scene is expected to reach it**. The
  board's G310 variant is unread, so this stays a forecast until B2's
  `CORE_FEATURES` is known.
- **FBO and depth scenes** (`desktop` blur and shadow, `shadow`, `refract`,
  `terrain`) put second render passes and tile-size choices on the G310:
  where a G310-only difference would show first.
- **`GL_RENDERER`** reads `Arm Mali-G310vN (YakoGL)`; a record names it.
- **Time**: one core makes long scenes about four times longer; 900 s must
  cover 33 scenes at glmark2's default 10 s each plus setup.

### 7.5 What it does not say

No image was built, no memory figure measured on the iMX95, no scene ran,
and the G310's variant is unread. The T6 has no frame times for the 27
clean scenes yet, so the multipliers have only desktop shadow to act on.
Redo this section from a build's `image_size` and one `-b` run per class
once B6 and the T6's lowering allow it.

## 8. G2 (deferring the depth texture's R32F store) is not a src/mali change

Tried and dropped (the first pull request of plan #316's D-DEPTHTEX item).
Letting `backend::defers_depth_storage()` answer yes on the Mali while it
samples in place (`DEPTH_IN_PLACE`) saves the 7.68 MB R32F store of glmark2's
1600x1200 shadow map, and the sampling draws never read it. But the GL core
does not call `gl::texture::ensure_storage` on every path that reads the
texels through the backend. With the change these host tests fail on the
Mali: `es3_blit_ds_layers_mali` (stencil through a texture and back),
`es3_blit_ds_window_mali` (depth and stencil blits between the window and a
texture) and `mali_depthtex_gl` (`sampled_depth_texels_are_resolved`): the
blit and the resolve read texels that were never allocated.

The cause is in `src/gl/{texture,framebuffer}.rs` (blit and resolve must
allocate first), not in `src/mali/**`. Do it as one small item rebased after
plan #360, which owns those files: add the `ensure_storage` calls on the
blit and resolve paths, then switch the Mali on in `src/backend.rs` and
`mali_defers_depth_storage` (`g.up && DEPTH_IN_PLACE`), with the three tests
above as the acceptance set. Until then the Mali allocates the store.
