<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): the expected glmark2-es2 refusals, by scene

Forecast of the glmark2-es2 run of the `gpu-mali` back end on the
NanoPC-T6 (issues #20, #7, #33), made on the host from the compiler's
verdicts, current at main `b08baac7` (2026-11-25). **16 of 33 scenes
compile-clean, 17 are refused.** Nothing here was rendered: a board run
confirms or refutes it. The board's record is `tools/cts/RESULTS.md`
(section "Mali: NanoPC-T6 glmark2-es2"); this note holds the design and the
causes, not the results of a session.

- **Verdicts**: `tests/fixtures/mali_glmark2_verdicts.txt`, pinned by
  `tests/mali_glmark2_corpus.rs` (the first refusal of every shader and
  program; the test fails if one moves back). The fixture last changed in
  `17a30a20`; no commit since touches it, `src/mali/**` or
  `src/shaderc/online/mali/**`.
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
   compiler stops at the first gap) and, for the texture scenes, the failed
   link. A scene is compile-clean when every shader it uses compiles and
   every program it links builds; that says nothing about the picture.
2. **The glmark2 view**: the Mali host harness,
   `GM2_WRITE=0 tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" build/glmark2-mali mali`,
   run on all 33 scenes at `eacc70f5` (an ancestor of `b08baac7` with the
   same fixture and the same `src/mali`). It runs the GL core, the online
   compiler and the back end's command generation; no stream is executed.
   Its first refusal per scene agrees with the fixture. (The committed
   `tools/hostharness/glmark2/FINDINGS-mali-allscenes.md` still reads 14
   clean scenes; a run without `GM2_WRITE=0` rewrites it.)

## 1. By scene

Re-measured at `129b0f57f` (the integration tip: lower-train-3 landed,
2026-11-30; host only, glmark2 `22c527cb`), with
`tests/mali_glmark2_corpus.rs` over a corpus generated at that commit
(`GM2_WRITE=0 tools/hostharness/glmark2/run.sh "$GLMARK2_SRC" <out> powervr`;
the shader texts are GPU-independent and the powervr pass holds every entry —
the Mali harness run was not repeated, as it was not at lower-train-3
itself). The
test prints **69 shaders, 57 compiled; 36 pairs tried, 36 linked; 24 of 33
scenes compile-clean: [0, 1, 2, 3, 4, 5, 6, 9, 10, 12, 13, 14, 15, 16, 17,
18, 19, 25, 26, 27, 28, 29, 30, 31]**, equal to
`tests/fixtures/mali_glmark2_verdicts.txt`. The rows below are that fixture:
lower-train-3's lines (`61b58efbd`, measured at `5b63925e1`), none of which
moved here, none moved back. `clean` = every shader compiles; that says nothing about the
picture. The codes are section 2's. A stage gives its first refusal only.

| # | scene | verdict | first refusal per shader |
|---|---|---|---|
| 0-6, 9, 10, 12-19 | `build`, `texture`, `shading` gouraud / blinn-phong-inf, `bump` high-poly and normals, `effect2d` (3x3, 5x5), `pulsar`, `desktop` (blur, shadow), `buffer` | **clean** | — |
| 7 | `shading:shading=phong` | refused | FS `8a64` `FRAGCOLOR_LANE` |
| 8 | `shading:shading=cel` | refused | FS `fea0` `FS_OPERAND` |
| 11 | `bump:bump-render=height` | refused | FS `77c5` `TEX_MULTI` |
| 20 | `ideas:speed=duration` | refused | FS `1aca` `FRAGCOLOR_LANE`; FS `c565` `FS_OPERAND` |
| 21 | `jellyfish` | refused | VS `08a2` `ALGEBRAIC_FORM` |
| 22 | `terrain` | refused | FS `1637` `ARITH`; FS `c549`, `4d26` `TEX_MULTI` |
| 23 | `shadow` | refused | FS `cf4b` `FRAGCOLOR_LANE` |
| 24 | `refract` | refused | FS `3fae` `TEX_MULTI` |
| 25-31 | `conditionals`, `function`, `loop` (all but 32) | **clean** | — |
| 32 | `loop:…:fragment-uniform=true` | refused | FS `3678` `LOOP_FP16` |

**Compile-clean (24)**: 0-6, 9, 10, 12-19, 25-31. **Refused (9)**: 7, 8, 11,
20, 21, 22, 23, 24, 32. Lower-train-3 moved scene 10 to clean (`487d`,
`docs/notes/mali-tex-swizzle.md`), lowered `ARITH_CONST` in all four of its
shaders (`8a64`, `fea0`, `3fae`, `08a2`: each now stops at the next family,
above) and terrain's four tilt-shift shaders (`e043`, `bdfd`, `bbba`,
`8c86`, `docs/notes/mali-tilt-shift.md`); no shader moved back. At `5a24fedb`
(23 clean), against the measurement at `b08baac7` (16 clean), scenes 2, 3,
4, 6, 9, 12 and 29 had moved to clean (`NONFINITE_CONST`, `TEX_COORD`, the
`3c3d` look-up and `FRAGCOORD_FP16` are lowered) and the refusals of 11, 20
and 23 had become `TEX_MULTI`, `FS_OPERAND` and `FRAGCOLOR_LANE`. In the
glmark2 run at `5a24fedb` the nine refused scenes other than terrain (then
7, 8, 10, 11, 20, 21, 23, 24, 32) ended with exit status 3 at `Failed to add
fragment shader` (`vertex` for 21); terrain got past its refusals and ended
with exit status 139 (SIGSEGV in glmark2 itself) with no scene-end line.

## 2. The causes still open

The message is `MaliError::message`'s text
(`src/shaderc/online/mali/mod.rs`).  **Alone**: scenes whose only remaining
family it is (as far as the first refusal shows; a lowering can uncover a
later one).

| code | message (start) | shaders | scenes | alone |
|---|---|---|---|---:|
| `TEX_MULTI` | a fragment shader texture look-up beside another in a form only a lone look-up takes (a mediump computed coordinate, a cube map), or more than 64 look-ups | FS `77c5` `c549` `4d26` `3fae` | 11, 22, 24 | 2 (11, 24) |
| `FRAGCOLOR_LANE` | a gl_FragColor lane other than the varying's own lane or a constant | FS `8a64` `cf4b` `1aca` | 7, 20, 23 | 2 (7, 23) |
| `FS_OPERAND` | a fragment shader operand of a form or in a place no reference draws | FS `fea0` `c565` | 8, 20 | 1 (8; 20 with `1aca`) |
| `ALGEBRAIC_FORM` | a shape Mesa's algebraic rules rewrite without a reference (max(x, 0.0), clamp(x, -1.0, 1.0), a negated float(bool) in a product) | VS `08a2` | 21 | 1 |
| `LOOP_FP16` | a loop Mesa keeps (a run-time bound) in a mediump fragment shader | FS `3678` | 32 | 1 |
| `ARITH` | arithmetic other than +, -, * and a dot or matrix product | FS `1637` | 22 | 0 |

Order of scenes unblocked (greedy, arithmetic of the table, not a
measurement): `TEX_MULTI` 11, 24 (26 clean); `FRAGCOLOR_LANE` 7, 23 (28);
`FS_OPERAND` 8 and, with `FRAGCOLOR_LANE`, 20 (30); `ALGEBRAIC_FORM` 21 (31);
`LOOP_FP16` 32 (32); then 22 (`ARITH` and `TEX_MULTI`) for 33.

**Gone.** At `129b0f57f` the six codes are the corpus's whole refusal set:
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
lower-nonfinite-const `d9b4a26d7` with its train).

**The prototypes at lower-train-2's base `13259474`**, each with its item.
`CONTROL_FLOW` is gone as a refusal: no glmark2 shader stops on an `if`
first, and the corpus's one real branch — a fragment branch on a varying
lane around a texture look-up — is lowered by lower-train-3
(`docs/notes/mali-varying-branch.md`) (proto-control-flow). `LOCALS` is
gone: `MAX_LOCALS` is 256 since lower-locals `74308a712` and the most a
glmark2 shader uses is 195 (terrain fs `1637`, its calls inlined)
(proto-locals). The varying link rules are gone: none of glmark2's 48
`<vs>+<fs>` pairs is refused at link once both stages compile
(proto-link-rules); at this tip the corpus tries the 36 whose two stages
compile and all 36 link. The int loops are not a first refusal either, but
the family is not empty: two defects — a rewritten index ladder losing the
front end's exact widths, and a loop node's `origin` read as the operation
it belongs to — make an unrolled loop compile differently from its
hand-unrolled body, behind `1aca` of 20 and `4d26` of 22; with the fix
(proto-int-loop, a part of lower-train-4) each stops where its body stops
(`1aca` at `FS_OPERAND`), and its two-pass loop forms compile with words
other than Mesa's (a colour's z and w lanes paired where Mesa keeps two
scalar `FMA.v2f16`), a cause no glmark2 shader reaches yet. Vertex shaders:
`08a2` is the only one left refused (proto-vs-left) — a constant product
whose fp32 form lower-train-3 folds (`gm2_cprod_4`) while `08a2` itself
refuses in its 16-bit tree (`medium_build`), the guard plan #387 narrows
(`mali-constprod-lowering.md` section 9.1, `mali-vscprod-lowering.md`).
Behind the `FS_OPERAND`s of `fea0` and `c565` lower-train-3 left
`CMP_PAIR` (reference `gm2_nonfin_5`) with no lowering item of its own.

## 3. What the host harness shows past the compiler

From the all-scenes run at `eacc70f5` (section "How it was made"):

- **No draw was refused by the back end** in any scene, no draw sampled an
  incomplete texture, no framebuffer was incomplete, no GPU memory ran out
  and no submit was refused by the OSAL mock. The depth-only framebuffer of
  `desktop` shadow (16, 107 draws) is complete: `D-DEPTHONLY` is closed on
  the host (`DRAWS_WITHOUT_COLOUR`, `docs/notes/mali-depth-only.md`).
- **GL errors: none** in the 16 clean scenes. Scene 15 (`desktop` blur) ran
  3 frames and 56 draws with 0 errors now that its blur shaders compile
  (it raised 352 while they were refused). Scene 5 prints one
  `no uniform 'ModelViewMatrix'` line: a glmark2 look-up of a name the
  program lacks, answered with location -1 and no GL error.
- **The 17 refused scenes** fail at setup: glmark2 prints
  `Error: Failed to add vertex|fragment shader from file None:` and the
  compile log, and exits with status 3 (2-4 report the failed link of
  `ace2+425b`). Any GL error such a scene would raise is ES 2.0's answer to
  an unlinked program, not a defect of the GL core.
- **terrain (22) crashes in glmark2 itself** (SIGSEGV, rc 139, no scene-end
  line) after seven fragment shaders are refused (`1637`, `c549`, `4d26`
  `ARITH`; `e043`, `bdfd`, `bbba`, `8c86` `TEX_MULTI`; since lower-train-3
  only `1637`, `c549` and `4d26` are, section 1). In
  `TerrainRenderer::init_program()` (`src/scene-terrain/terrain-renderer.cpp`)
  `if (!Scene::load_shaders_from_strings(...)) return;` goes on with the
  unlinked program, and `TerrainRenderer::render` reaches
  `Mesh::render_vbo` with -1 attribute locations as an index. On the board
  (main `da65355e`) libstdc++'s `std::vector::operator[]` assertion made it
  SIGABRT (rc 134); the host reads out of range and gets signal 11. The
  refused program is the cause; the crash goes with scene 22's two families
  (step 9).
- **Fixed on the host:** `D-NPOTMIP` (refract's 1600x1200 colour target
  kept one mip level; it now holds its 11 levels and the Mali describes
  them in place, docs/notes/mali-npot-mip.md, `tests/mali_npot_mip.rs`). No
  board picture yet: scene 23 does not compile.
- **Not reached on the host** because no scene gets there: `D-DEPTHTEX`
  (the depth texture `refract` and `shadow` sample goes through
  `mali_depth_resolve` to R32F; gl_test case 169 is the only board
  evidence). It stays a forecast until scenes 23 and 24 compile. No
  texture-format or blend refusal is expected (unsized `GL_RGB`/`GL_RGBA`
  `GL_UNSIGNED_BYTE`, float32 attributes, fixed-function blends in
  `src/mali/blend.rs`).

## 4. Risks the host cannot see

- No command stream is executed: a GPU fault, hang or wrong picture is the
  board run's to find, and the 16 clean scenes are where it can happen:
  `pulsar` (15 draws), `desktop` blur and shadow (800x600 RGBA8 FBO
  textures sampled and blended with fixed function; 56 and 107 draws), the
  `loop` and `function` scenes.
- Once the loop families are lowered, `loop:…:fragment-uniform=true`
  (`3678`) runs a uniform-bounded fragment loop, the hang-risk class of
  `docs/notes/mali-gles2-forecast.md` section 3. `ideas` (540 draws) and
  `terrain` (nine passes into FBOs) are where the frame arenas and
  `SLOT_STILL_IN_FLIGHT` show first.
- Behind a first refusal the next may come: the lit shaders that call
  `reflect` or `mix` may meet `ARITH` again, and `if` steps the
  control-flow family (`docs/notes/mali-control-flow.md`).

## 5. Where each cause belongs

The compiler causes are #33 (`TEX_COORD` also #32). Three first refusals have
no lowering item of their own: `NONFINITE_CONST` (scenes 6, 8-11),
`FS_OPERAND` `8ee5` (21) and `ARITH` `cf4b` (23). `D-NPOTMIP` and
`D-DEPTHTEX` are #32 if a board picture shows them.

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
major 10 as the G610, so the 16 clean and 17 refused scenes are the same
list; only frame times and memory differ.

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
2. **`driver/samples/zephyr/glmark2/verdin_imx95.conf`** (new, beside the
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
run of 2026-11-11 (`tools/cts/RESULTS.md`, "Mali: NanoPC-T6 glmark2-es2"),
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
| the 17 refused scenes | stop in setup, as on the T6 | no frame time |

Once the compiler lowering (section 2) lets them compile, `terrain`,
`refract`, `shadow` and `jellyfish` would be the slowest: about 4.2x plus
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
and the G310's variant is unread. The T6 has no frame times for the 16
clean scenes yet, so the multipliers have only desktop shadow to act on.
Redo this section from a build's `image_size` and one `-b` run per class
once B6 and the T6's lowering allow it.
