<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# V3D: the Pi 4 `fbo.render.*` and `fbo.color.*` rows, by cause

Research; the one code change since is D4's (section 6). `docs/es3/pi4-gles3-fails.tsv` lists 511 not-pass
rows in `dEQP-GLES3.functional.fbo.render.*` (305) and `fbo.color.*` (206).
This note puts every one of them in exactly one set, says which note or
layer explains the set, and designs the `src/v3d` part of each cause that is
left. Three things in the data limit what can be said, and the sections
below say where each bites:

- **The rows are names and a status, nothing else.** The tsv has no failure
  text, and the consoles of the nine images are not in the tree
  (`tools/cts/log/` holds the FO2-SQ and S01-S32 runs only). Which half of a
  row failed (the framebuffer check, a GL error, the picture) is read here
  from the dEQP source and from a host replay, not from the board.
- **The run is `925dbca9` (2026-10-22), which is not an ancestor of main.**
  Main (`434d2695`) has since gained, among other things, the V3D integer
  clear (`e883be8f`), the sRGB render target, the GL core's integer texture
  attachments and 16 render images. A row can have moved without anyone
  having looked.
- **dEQP is VK-GL-CTS `main` (`c9835145`), shallow-cloned**; the board image
  is built from `93bca01` (`docs/es3/board-recipe-pi4.md`). The case names
  and the two test files read here are the same in both; a later change to a
  test body would not show.

Function names are the address; line numbers are of main at `434d2695` and
drift. Mesa is 26.2.1, `third_party/mesa-26.2.1` (the format table is
vendored; `v3dx_format_table.c:220-345` is read there).

## 1. The accounting

Every row is in one set; the sets are tested in the order A, B, C, E1, E2a,
E2b, E3, E4a, E4b (a row of a set is not counted again below it). D is the
three notes that explain no row of these two groups, with the reason.

| set | rows | what | explained by | owning layer |
|---|---|---|---|---|
| A | 63 | `NotSupported`: `r32f`, `rg32f`, `rgba32f`, `r11f_g11f_b10f` in every group (dEQP's `checkFormatSupport` wants `GL_EXT_color_buffer_float` for them, `es3fFboTestCase.cpp:268`, `es3fFboRenderTest.cpp:178`) | the GL core does not list the extension (`src/gl/state.rs:111` lists half-float only); `docs/es3-cts-failures.md` RC1 "Float targets" | `src/gl`, a decision; a `NotSupported` is not a `Fail` |
| B | 21 | `srgb8_alpha8` in every group | `docs/es3/srgb.md`; the V3D refused the sRGB draw at `925dbca9` (`state.rs` "an sRGB colour target is not written yet", `SRGB_RT` was PowerVR-only); main draws it and `gl_test` 204 passes on the Pi 4 at `67b27e26` (`tools/cts/log/2026-11-pi4-gltest/README.md`) | `src/v3d` (done on the host, #1234 / #1235) |
| C | 14 | `rgb10_a2` (not `rgb10_a2ui`): `shared_colorbuffer` 6, `shared_colorbuffer_clear` 2, `resize` 2, `recreate_color` 2, `tex2darray` 1, `tex3d` 1 | `docs/notes/v3d-rgb10a2.md` (held as RGBA8 today, the class is behind the gate) | `src/v3d` + `src/gl` |
| D | 0 | the 4x multisampling note, the different-size note, the several-attachment clear | neither source file calls `glDrawBuffers`, `glRenderbufferStorageMultisample` or attaches past `COLOR_ATTACHMENT0`; each case renders one single-sampled attachment of one size (a case's two framebuffers differ in size but are never bound together). `glBlitFramebuffer` (two `repeated_clear.blit` cases) runs on the CPU (`src/gl/blit.rs`) | `v3d-msaa-es3.md`, `v3d-mrt-sizes.md` and `v3d-mrt-clear` move 0 rows here |
| E1 | 61 | moved since the run: 19 integer `color.clear` (the scissored integer clear, refused at `925dbca9` as "a scissored or masked colour clear of an integer colour target", `CLEAR_FS_INT` now) and the 7 four-channel integer formats (`rgba8i`, `rgba8ui`, `rgba16i`, `rgba16ui`, `rgba32i`, `rgba32ui`, `rgb10_a2ui`) as texture attachments in six groups (42; the GL core had no integer texture attachments then, `framebuffer.rs` `integer_texture_internalformat`) | a Pi 4 rerun | none: rerun only |
| E2a | 96 | `r8i r8ui r16i r16ui r32i r32ui rg8i rg8ui rg16i rg16ui rg32i rg32ui` as **texture** attachments, 8 groups of 12 | section 3 (D1) | `src/gl` classes, then `src/v3d` mask bits, TMU rows and narrow surface |
| E2b | 12 | `rgb16f` as a texture attachment (`tex2d`, `texcube`, `blit.tex2d`, `sample`, `tex2darray`, `tex3d`, `resize`, `recreate_color`: 8; `shared_colorbuffer` 3; `shared_colorbuffer_clear` 1) | section 5 (D5) | `src/gl` |
| E3 | 34 | `tex2darray` 17 and `tex3d` 17 of the formats whose layered framebuffer is complete | section 4 (D2): the sampling of a 2D-array or 3D texture is refused twice | `src/shaderc` + `src/v3d` |
| E4a | 3 | `color.blend` `r8`, `rg8`, `rg16f` | section 6 (D4): the channels the format lacks are written | `src/gl` + `src/v3d` |
| E4b | 207 | every other `fbo.render.*` row: `recreate_color` 37, `resize` 62, `shared_colorbuffer` 63, `shared_colorbuffer_clear` 21, `recreate_depth_stencil` 11, `shared_depth_stencil` 10, `stencil_clear` 3 | section 7: **no cause found**; nothing the host sees refuses them | open |
| | **511** | = 206 `fbo.color` + 305 `fbo.render` | | |

The same by group (A B C E1 E2a E2b E3 E4a E4b, columns of the table above):

| group | rows | A | B | C | E1 | E2a | E2b | E3 | E4a | E4b |
|---|---|---|---|---|---|---|---|---|---|---|
| `color.blend` | 5 | 1 | 1 | | | | | | 3 | |
| `color.clear` | 24 | 4 | 1 | | 19 | | | | | |
| `color.repeated_clear.blit.rbo` | 5 | 4 | 1 | | | | | | | |
| `color.repeated_clear.blit.tex2d` | 25 | 4 | 1 | | 7 | 12 | 1 | | | |
| `color.repeated_clear.sample.tex2d` | 25 | 4 | 1 | | 7 | 12 | 1 | | | |
| `color.tex2d` | 25 | 4 | 1 | | 7 | 12 | 1 | | | |
| `color.texcube` | 25 | 4 | 1 | | 7 | 12 | 1 | | | |
| `color.tex2darray` | 36 | 4 | 1 | 1 | | 12 | 1 | 17 | | |
| `color.tex3d` | 36 | 4 | 1 | 1 | | 12 | 1 | 17 | | |
| **`fbo.color`** | **206** | 33 | 9 | 2 | 47 | 72 | 6 | 34 | 3 | |
| `render.recreate_color` | 69 | 8 | 2 | 2 | 7 | 12 | 1 | | | 37 |
| `render.recreate_depth_stencil` | 11 | | | | | | | | | 11 |
| `render.resize` | 94 | 8 | 2 | 2 | 7 | 12 | 1 | | | 62 |
| `render.shared_colorbuffer` | 84 | 6 | 6 | 6 | | | 3 | | | 63 |
| `render.shared_colorbuffer_clear` | 34 | 8 | 2 | 2 | | | 1 | | | 21 |
| `render.shared_depth_stencil` | 10 | | | | | | | | | 10 |
| `render.stencil_clear` | 3 | | | | | | | | | 3 |
| **`fbo.render`** | **305** | 30 | 12 | 12 | 14 | 24 | 6 | | | 207 |
| **both** | **511** | 63 | 21 | 14 | 61 | 96 | 12 | 34 | 3 | 207 |

(Check: 206 + 305 = 511; 63 + 21 + 14 + 61 + 96 + 12 + 34 + 3 + 207 = 511.)
Of the 448 `Fail` rows (511 less A) only B and C (35) are another note's;
the rest are E1 (61, expected to move on their own), the causes of D1, D2,
D4 and D5 (145 rows) and one unexplained set of 207.

**Since this accounting** (a status line, the table above is as written for
`925dbca9`): E2a is fixed on the host by the wide store (section 3, commits
`379438ee`, `ab0222cf`, `48f6017c`; no board run of those commits yet), and
the Pi 4 board run of `fad0558a` (`tools/cts/log/2026-11-pi4-gles3-fad0558a-rerun/FB4.*`,
image FB4: `fbo.invalidate`, `fbo.msaa`, `fbo.render`) has put numbers on E4b
(section 7): 275 `fbo.render` Fails, of which 251 are `Image comparison
failed` and 24 are the incomplete attachment of the E2a texture formats.

What the groups are, from the sources (`es3fFboColorbufferTests.cpp`,
`es3fFboRenderTest.cpp`; both compare with `tcu::bilinearCompare`, threshold
at least 12 of 255 a channel, which fails on one wrong pixel; the ES 2.0
twin of `FboRenderCase` compares with `fuzzyCompare(0.05)`):

- `color.clear`: a renderbuffer 129x117 of the format, a full clear, 16
  scissored clears, `glReadPixels`. `color.tex2d`: two textures of 129x117
  and 99x128, a quad rendered into each from an RGBA8 texture, then both
  sampled on the window. `color.texcube`, `tex2darray`, `tex3d`: one
  framebuffer per face / layer / slice (`glFramebufferTexture2D` /
  `glFramebufferTextureLayer`), a render into 4 (cube) or all 5 of them, each
  face / layer sampled on the window with a `samplerCube`, `sampler2DArray`
  or `sampler3D` (`isampler*` / `usampler*` for the integer formats).
  `color.blend`: a grid drawn without, a gradient with `SRC_ALPHA,
  ONE_MINUS_SRC_ALPHA` (alpha `ZERO, ONE`) into a renderbuffer. `repeated_clear`:
  a 16x16 and a 64x64 `glTexStorage2D` texture (or renderbuffer), 16 clears of
  the small one, each copied into a cell of the large one by `glBlitFramebuffer`
  (CPU) or by a draw that samples it.
- `render.*` (308 cases in `FboRenderTestGroup::init`; `texsubimage` is
  `#if 0` in the ES 3.0 file and is not a case): a clear of the whole
  window, then 128x128 of work in one or two framebuffers that share a colour
  buffer, a depth/stencil buffer, are resized (128x128 to 64x32) or have a
  buffer deleted and made again under its name, then either `glReadPixels` of
  the renderbuffer or a draw of the texture on the window. The flat, texture
  and gradient shaders write `ivec4` / `uvec4` / `vec4` by format and scale
  and bias the colour into the format's range (so a narrow integer or fixed
  format is written in the channels it has, except in `shared_colorbuffer`,
  `shared_colorbuffer_clear` and `color.blend`, which write plain colours).
- No case attaches a mip level other than 0, and none of the 511 uses a
  second attachment (D above).

## 2. How the sets were found: a host replay, and its limit

The cases were replayed on the host through the real GL core and the real
V3D back end (`tests/v3d_lazy_raster_readers.rs`'s rig: the stand-in GPU, the
real `v3d_tex.c`, the online compiler) in a scratch test that is **not**
committed (a new test file needs a `tools/check.sh` row, which is #316's):
the rig's first 887 lines, a 128x128 canvas, and 14 case bodies (`color.clear`,
`tex2d`, `texcube`, `tex2darray`, `tex3d`, `blend`, `repeated_clear` x3,
`resize`, `recreate_color`, `recreate_depth_stencil`, `shared_colorbuffer`,
`shared_colorbuffer_clear`, `shared_depth_stencil`, `stencil_clear`) written
from the dEQP calls with ES 3.00 shaders of the right output and sampler
type per format, 36 formats, 547 cases. Per case it records the GL errors,
the framebuffer status of every framebuffer, the V3D's refusals by name and
the jobs the builder saw.

Two replays were run, of main and of `925dbca9` (the same test on the
`git archive` of that commit), and compared with the tsv:

| | tsv `Fail` rows (448) | tsv pass rows replayed (99) |
|---|---|---|
| `925dbca9`: ok | 222 | 99 |
| `925dbca9`: framebuffer incomplete (`0x8cd6`) | 164 | 0 |
| `925dbca9`: a GL error from a refused clear (`GL_OUT_OF_MEMORY`) | 35 | 0 |
| `925dbca9`: the sampling program refused (array / 3D) | 27 | 0 |
| main: ok / incomplete / program refused | 302 / 82 / 64 | 99 ok |

So the replay never flags a row that passed on the board (0 of 99), and at
the run's commit it flags 226 of the 448 failures with the refusals the code
had then (the integer clear's `GL_OUT_OF_MEMORY`, the integer textures'
incomplete attachment, the sRGB refusal). It is a model of the GL core and
the back end's *accept / refuse* decisions, not of pictures: the stand-in
GPU paints nothing a comparison could use, so a row it calls ok is a row
whose failure is a wrong picture, a GL error the replay did not issue, or an
order of CPU and GPU work the synchronous rig does not have.

## 3. D1. Narrow integer textures as render targets (E2a, 96 rows)

**What failed.** A texture of `GL_R8I .. GL_RG32UI` was an incomplete
attachment (`GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT`; the replay says so for all
12 formats in all 8 groups, and `fbo.completeness` was unaffected). The gate
was the GL core's `integer_texture_internalformat`
(`src/gl/framebuffer.rs`): it took only the four-channel classes, because
`es3_formats` holds an R or RG integer texture in the four-channel store of
its channel type and width (R8I in RGBA8I, RG32UI in RGBA32UI), so the
surface of the internal format (`GLES_SURF_R8I` ..) has a different texel size
than the store. The renderbuffer of the same formats is a complete
`GLES_SURF_R8I` etc. (`renderbuffer_surf_format`), which is why
`repeated_clear.blit.rbo`, `shared_*` and the rbo halves of `resize` and
`recreate_color` are not in this set. The Pi 4 board run of `fad0558a` shows
the same 24 `fbo.render` cases (Framebuffer is not complete:
`GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT`, `es3fFboRenderTest.cpp:358`), section 7.

**How it was fixed: the wide store, not the narrow classes.** This section
once planned the fix as `gl-texture-classes-es3.md`'s narrow classes 30-39
plus V3D TMU rows, mask bits and a narrow surface. Main did not do that. It
draws the texture as the surface of its four-channel store, which the V3D's
`rt_format` already has, and narrows what the application sees in the GL
core (the design of 48ed224f, the PowerVR's `WIDE_INT_RT`). Three commits
(read them with `git show`), all after `fad0558a` (none is an ancestor
of it) and none run on a board yet:

1. `379438ee` "r and rg integer textures are complete colour attachments
   drawn as their wide store": `WIDE_INT_RT` now holds for `gpu-v3d`, so
   `integer_texture_internalformat` takes the twelve formats.
   `fb_target_format_n` names the wide surface; `fb_target_channel_mask_n`
   limits `GlesDraw::color_mask` to the format's channels, which the job
   builder writes into `COLOR_WRITE_MASKS`; `glReadPixels` fills 0, 0, 1 for
   the channels the format lacks. As committed, `build_common`
   refused by name (`refuse_uneven_target_masks`, `GL_INVALID_OPERATION`) any
   draw whose targets' masks differ, where `ONE_COLOR_MASK` (`gpu-v3d`) said
   the back end had one mask, and the commit had no V3D code changes. That
   was history from `48f6017c` (item 3): neither name exists at the tip, see
   below. Tests `tests/es3_v3d_fbo_int_rg.rs`,
   `es3_narrow_int_rt_v3d.rs`, `es3_readback_v3d.rs`, `es3_int_rt.rs`.
2. `ab0222cf` "clears of r and rg integer textures keep the wide store's
   absent channels at 0, 0, 1": the GL core gives the channels a colour
   clear keeps; `apply_clear_plan` (`src/gl/draw.rs`) takes them as its
   `channels` argument and writes 0 (G, B) and 1 (A) as raw integer bits
   where the mask leaves a channel out. `emit_pending_clear` (clear-only
   kick, TLB or quad) and the clear fused into a draw in `build_common` both
   call it. `NARROW_INT_CLEAR` (`gpu-v3d`) gates it. `ab0222cf` named that
   answer `int_clear_channels` and refused by name (`GL_INVALID_OPERATION`)
   a `glClear` whose targets disagree on the channels; neither holds at the
   tip. `57bf5a2a` "a multi-target glClear with a wide R/RG integer target
   on the V3D is split per channel group" replaced it with
   `clear_channel_groups`: the cleared targets are grouped by the channels
   that keep the application's values, and a clear of several groups goes
   out as one pass per group (an R8I texture beside an RGBA8 renderbuffer
   is two passes, depth and stencil with the first, the clear of a pass
   the TLB's or the quad's as `plan_clear` asks), no error.
   `settle_split_clear` splits a clear that would fuse into a draw before
   it, and only a clear that reaches `build_common` unsplit is still
   refused by name (`REFUSED_UNEVEN_CLEAR`). Tests
   `tests/es3_v3d_int_rg_clear.rs`
   (`r_or_rg_texture_layer_or_level_beside_a_float_target_under_glclear_is_split_per_channel_group`,
   `r8i_texture_beside_an_rgba8i_texture_with_depth_is_split_and_clears_depth_once`,
   `a_split_glclear_before_a_draw_goes_out_before_it_and_the_draw_fuses_none`)
   and `tests/es3_v3d_int_rg_clear_layers.rs` (cube faces, 3D slices).
3. `48f6017c` "a colour write mask per render target": `GlesDraw` gets
   `per_target_mask` and `target_color_mask[4]` (in `num_targets`' padding,
   `abi_layout` regenerated); `per_target_masks` (`draw.rs`, `gpu-v3d` only)
   sets them where the targets' masks differ; `state.rs` `job_state` puts
   them in `V3dJobState::rt_colormask_own` / `rt_colormask` (RT 1..3). Pinned by
   `tests/es3_v3d_int_rg_mrt_mask.rs`. The colour write mask is per RT now
   (`PER_TARGET_MASK`, `src/gl/draw.rs:2723`; `rt_colormask_own` /
   `rt_colormask`, `src/v3d/ffi.rs:391-394`, `driver/src/v3d/v3d_job.c:787-792`),
   so an R8I texture beside an RGBA8 renderbuffer draws. What stays one for
   all RTs is one `BLEND_CFG`. `9cccb4ae` made `BLEND_ENABLES` per RT in
   the job builder (integer targets left out), and plan #383 item
   `v3d-per-rt-blend-enable` lifted the GL core's refusal of uneven masks
   under `glEnable(GL_BLEND)` with both integer and non-integer targets
   (`PER_TARGET_BLEND_ENABLE`, `src/gl/draw.rs`; the V3D 7.1 build keeps
   it; the G3 entry of [v3d-format-matrix.md](v3d-format-matrix.md)).

The steps this section once listed (`V3D_SAMPLED_TEXFMTS` bits 26-39,
`tmu_format` rows, `gles_texfmt_return_32`, a narrow `copy_image_for`) are
not needed for the framebuffer: nothing of the narrow classes was added, and
`src/backend.rs` and `src/v3d/texture.rs` are not in the three commits. They
remain the way to a narrow store, if one is ever wanted. A clear of the wide
store only reads right through the 0, 0, 1 fill; a hidden channel of the
store is not compared by any test.

**What is checked.** Host only: the tests named above (complete as a 2D
texture, as a layer and as level 1; the job's mask; the TLB clear words;
read-back 0, 0, 1). The Pi 4 has not run these commits: the E2a rows, and the
24 `fbo.render` and 12 `fbo.invalidate.format` Fails of FB4 that belong to
them, are expected to pass on the next FB4 run.

After D1 these rows meet the next sets: the 24 `tex2darray` / `tex3d` rows
fall into E3 (D2) and the 14 `resize` / `recreate_color` rows into E4b.

## 4. D2. Sampling a 2D-array or 3D texture (E3, 34 rows now; 24 more behind D1)

**What fails.** The framebuffer of a layer or a slice is complete and the
render into it is accepted (the replay: complete, no refusal, all 36
formats); the draw that samples the whole texture on the window never gets
that far, because the program does not compile and the texture is refused
at bind:

- `src/shaderc/online/v3d/prepare.rs:1335`: `Op::Tex` takes `TexDim::D2` and
  `Cube` only ("a texture look-up other than 2D or cube"); the array index
  (`TMUI`, `select.rs` constant, modelled in `sim.rs`) and the 3D
  coordinate (`TMUR`) are not written, and `Op::TexSize` of a 3D or array
  sampler is refused at `prepare.rs:1494`. This is **`src/shaderc`**,
  plan #192's.
- `src/v3d/texture.rs:126-136`: `refusal_for` answers "a 2D array or 3D texture
  is not sampled yet" for the two types. The note states what exists: the
  layout, the image and the record of both are in place (`layout`,
  `image_offset`, `state`, `tile`; `docs/notes/v3d-tex-layout-es3.md`), the
  look-ups are not.

**Design, the `src/v3d` half.** After the compiler writes `TMUI` / `TMUR`:
(1) the two arms of `refusal_for` return `None` for `GLES_TEXTYPE_2D_ARRAY`
(layers = the layer count) and `GLES_TEXTYPE_3D` (layers = level 0 depth),
with the existing size checks; the cube arm's square check does not apply;
(2) the texture state already carries `image_depth` and the array stride
(`v3d_tex.c` `array_stride_64`, `texture::state`), so the record needs no
new field; (3) a render into a layer is a plain raster target at the layer's
offset (`gl_level_layered`; `rt_texture` requires `layers == 1`, so no render
image), and the next sample re-tiles the whole texture (`copy_image_for`,
cost: one tiling per layer rendered, 5 for these cases); (4) `textureSize` is
the compiler's (`prepare.rs:1494`). **Tests:** a `gl_rig` replay of
`color.tex2darray.rgba8` / `tex3d.rgba8` with the refusal lifted:
`rig.jobs()` shows 5 render jobs with `address` = base + `layer * stride`,
then a window job whose TMU record has `image_depth` 5 and the layered
array stride; the sampling program compiles.

## 5. D5. `GL_RGB16F` as a texture attachment (E2b, 12 rows)

A `GL_RGB16F` texture is stored in the `RGBA16F` class and its `es3_fmt` is
the RGB16F entry, so `attachment_storage` refuses it
(`framebuffer.rs:508-512`: "an ES 3.0 format of es3_formats is no render
target ... `t.es3_fmt != 0 && t.texfmt != RGBA8`"), although the GL core
lists `GL_EXT_color_buffer_half_float` (`state.rs:111`, and
`dEQP`'s `getEnablingExtensions` takes it as sufficient for `GL_RGB16F`) and
the renderbuffer of the same format is complete. The replay: the 6 texture
groups, `shared_colorbuffer` x3 and `shared_colorbuffer_clear` x1 are
incomplete for `rgb16f` and nothing else of the 16F family (`rg16f`, `r16f`,
`rgba16f` textures are complete).

Owner: **`src/gl`**, one condition in `attachment_storage`: let a `RGBA16F`
texture whose format is `GL_RGB16F` through, with alpha bits 0
(`fb_target_alpha_bits_n` already answers 0 for the renderbuffer,
`framebuffer.rs:1006`). The `src/v3d` half is already there for the
renderbuffer: the draw is the `RGBA16F` surface with
`target_alpha_bits == 0`, so `Target.no_alpha` masks alpha out of the write
mask (`state.rs:670`), takes the destination alpha as 1 for the blend factors
(`state.rs:647`) and forces alpha 1 at the job's load
(`backend.rs:2683`, `V3dJobClear::force_alpha_1`). Whether `force_alpha_1`
is valid on a 64-bpp 16F render target (it is exercised only for the RGBA8
untyped path by the host tests) is one line to check in Mesa's
`v3dx_rcl.c` load configuration before the texture case is trusted; the
renderbuffer rows of `rgb16f` (`color.blend.rgb16f_src_over` passes today)
are the control.

## 6. D4. A format with channels the draw still writes (E4a, 3 rows; fixed on the host)

**Fixed on the host** (item `fix-fbo-render` of plan #428, HOST-ONLY, not
run on a board): the GL core now tells the V3D which colour channels an R or
RG image held in a four-channel store has
(`framebuffer::fb_target_color_channel_mask_n`, `NARROW_COLOR_RT`, `gpu-v3d`
only: `GL_R8` 0x9, `GL_RG8` and `GL_RG16F` 0xb, as a texture or a
renderbuffer, alpha left to `target_alpha_bits`). A draw's
`GlesDraw::color_mask` and the per-target masks (`draw.rs`
`target_own_channels`, `per_target_masks`) are cut to it, which
`v3d::state::job_state` writes into COLOR_WRITE_MASKS (R for R8, RG for RG8 and
RG16F, where it was `0b0111`), and a colour clear's value has 0 in green and
blue where the format lacks them (`clear_channel_groups` groups such a target
apart from a four-channel one, `apply_clear_plan` writes the 0). The design
below was followed, with the field replaced by the existing per-target mask
path: the V3D needed no new `GlesDraw` field, because COLOR_WRITE_MASKS
already takes the GL core's mask. Pinned by `tests/es3_fbo_render_pi4_v3d.rs`
(fails before, passes after); the clear words this moves are updated in
`tests/es3_clearbuffer_formats_v3d.rs`, `es3_color_buffer_float_v3d.rs`,
`es3_half_float_rt_v3d.rs` and `es3_half_float_clearbuffer.rs`. The
texture unit still samples the store as it is (`v3d/texture.rs`
`tmu_format`, XYZW): the store is now right, so the sample is.

What follows is the analysis as written before the fix.

`color.blend` fails for `r8`, `rg8` and `rg16f` and passes for `rgb8`,
`rgb565`, `rgba4`, `rgb5_a1`, `rgba8`, `rgba16f`, `r16f`, `rgb16f`. That
split is the formats **held in a wider store whose missing channels are not
alpha**. The GL core holds `GL_R8` and `GL_RG8` in RGBA8 and `GL_RG16F` in
RGBA16F; for them it passes `target_alpha_bits == 0`
(`framebuffer.rs:1006-1007`) and nothing else, and the V3D takes only alpha out
of the write mask (`state.rs:670`: `st.colormask &= 0x7`). The blend case's
first draw writes a grid and the second a gradient with every channel, so the
stored G (and B) of an `R8` buffer are not 0 and `glReadPixels` returns them
where ES 3.0 4.3.2 gives 0, 0, 1. `r16f` passes because it is its own surface
(`GLES_SURF_R16F`, only R is stored); `rgb8` because its missing channel is
alpha. The comment at `framebuffer.rs:998-1001` records the gap ("Their
green and blue read 0, which the PBE's swizzle could do as well and does not
yet"). The other 21 `r8` / `rg8` / `rg16f` rows of `shared_colorbuffer` and
`shared_colorbuffer_clear`, which write plain colours too, are exposed to the
same thing and are counted in E4b only because they would fail anyway.

**Design.** The V3D cannot tell `R8` from `RGB8` from what it gets (both
arrive as `GLES_SURF_RGBA8888` with alpha bits 0), so the information has to
come from the GL core: a field in `GlesDraw` for the channels the target has
(`target_channels`, 4 bits, set where `set_target_format` sets the alpha bits,
`src/gl/draw.rs:2093`), and in the V3D `st.colormask &= channels` next to the
alpha line (`state.rs:670`), the same mask for the clear quad
(`clear_quad_draw` copies the target's format and alpha bits, `state.rs:164`,
and would copy this) and the clear colour's missing channels set to 0 (and
alpha 1) in `clear_words`. A masked clear is a quad (`colour_needs_quad`), so
a plain `glClear` of an `R8` buffer would become a quad; the cheaper
alternative is zeroing the missing channels of the TLB clear colour and
keeping the whole-tile clear, which is right while nothing masks. GL-core
change first, V3D second.

## 7. E4b. The `fbo.render` rows nothing explains (207 at `925dbca9`, 251 at `fad0558a`)

**The board run of `fad0558a`** (FB4, `tools/cts/log/2026-11-pi4-gles3-fad0558a-rerun/FB4.console.txt`
and `FB4.tally.txt`; the image runs `fbo.invalidate.*`, `fbo.msaa.*`,
`fbo.render.*` in that order, 509 cases, 114 pass, 329 fail, 66 not supported,
0 without a result):

- `fbo.render` has 275 Fails: `recreate_color` 61, `resize` 86,
  `shared_colorbuffer` 78, `shared_colorbuffer_clear` 26,
  `recreate_depth_stencil` 11, `shared_depth_stencil` 10, `stencil_clear` 3.
- 251 of the 275 say `Fail (Image comparison failed)`; the other 24 say
  `Framebuffer is not complete: 'GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT'`
  (`es3fFboRenderTest.cpp:358`), the E2a texture formats of section 3, which
  main has fixed since. **The 251 are the unexplained set** (207 when counted
  from the tsv at `925dbca9`; the two counts are of different runs and rows
  and were not reconciled row by row). They include `rgba8`:
  `shared_colorbuffer_clear.rbo_rgba8`, the smallest case, fails.
- No case of the 251 has a message other than the image comparison, so a GL
  error the replay does not issue is ruled out as the common cause.


**The facts.**

- Every format of the group fails, `rgba8` included, and the failures are in
  all seven sub-groups. Of the 308 cases of the ES 3.0 group, three pass:
  `recreate_color.rbo_r16i`, `rbo_r16ui` and `rbo_r16f` (the tsv lacks them).
- The PowerVR on the AM62P passes the `rgba8` cases of the same group
  (`docs/es3/am62p-gles3-notpass.tsv` has none of them), so the test and the
  GL core are not what is wrong everywhere.
- The Pi 4 passes the ES 2.0 `fbo.render` of the same harness (17,126 cases,
  0 fail, `46f93767`, `tools/cts/RESULTS.md`), which compares with
  `fuzzyCompare(0.05)`. The ES 3.0 harness compares each pixel
  (`bilinearCompare`, at least 12 of 255), so a picture with one wrong row or
  column that ES 2.0 forgave fails here. `fbo.color` uses the same compare and
  passes for `rgba8`, so the compare alone is not the cause.
- The replay finds nothing: no refusal, no incomplete framebuffer, no GL error
  for these rows, at main or at `925dbca9`, and the jobs are the ones the
  code means (`shared_colorbuffer_clear.rbo_rgba8`: the window's clear job,
  then one 128x128 job on the renderbuffer with the TLB clear to blue and four
  clear-quad draws; the `tex2d` form adds the window job that samples).
- The `fbo.color` rows of the same formats pass (`clear`, `tex2d`, `texcube`,
  `repeated_clear` for `rgba8`, `rgba16f`, `r8`, `rg8`, `rgb565` ...), so
  the V3D draws, clears, samples and reads those formats right in
  isolation.

**What the rows have that `fbo.color` has not**, ranked by how much of the
207 each would explain and how cheap it is to rule out (none is measured):

1. **The window clear that opens every case** (`FboRenderCase::iterate`: a
   full clear of colour, depth and stencil of the default framebuffer, then
   the case). It is a job with a depth/stencil buffer and no draw, ended by
   the first draw into a framebuffer. The replay's jobs for it are plausible
   (a 128x128 job with a Z/S address and `zs_load` false), but the rig
   completes every job inside its submit; the board runs `flush_job` with at
   most two jobs outstanding (`queued` / `in_flight`) and the stamp aliasing
   of `open_alias`, which the earlier Pi 4 `fbo.render` failures were about
   (`backend_tests.rs`, "FBOR5", "S8FBOC"). Rule out first by running one case
   with the window clear removed (one board run).
2. **A shared or recreated attachment between framebuffers**
   (`shared_colorbuffer*`, `shared_depth_stencil`, `recreate_*`): 3 framebuffer
   objects on one colour image, a depth/stencil image owned by two, a name
   deleted and bound again. In the V3D these meet `Target` identity
   (`draw_call`, `g.j.target != target`), the per-`ds_id` `ZsBuf` table
   (`target_zs_bufs`, `backend.rs:2711`; a framebuffer past the 33 slots is
   refused with `GL_OUT_OF_MEMORY`; `DS_SLOTS` is 32), `rt_for_render` (`backend.rs:1966`) and
   `texture_released`. But `resize` (no sharing) and `stencil_clear` (one
   framebuffer) fail too, so this is at most part of it.
3. **The depth/stencil half**, for the 24 cases that attach a depth or
   stencil texture or a `STENCIL_INDEX8` / `DEPTH32F_STENCIL8` buffer
   (`recreate_depth_stencil` 11, `shared_depth_stencil` 10, `stencil_clear` 3, and
   the 22 depth variants of `resize`): the scissored stencil clear is a quad
   (`quad_stencil`, `backend.rs:6145-6150`, GFXH-1461 in `v3dx_draw.c`), a
   depth texture is read back through `seed_depth` / the depth resolve, and
   `seed_depth` refuses a stencil-only buffer with `-ENOTSUP`
   (`backend.rs:2752`, "a 4x or S8 buffer"). The replay says these draws are
   accepted; it cannot say the stencil result is right. `fbo.depth` and
   `fbo.stencil` (FboTestCase, flat shaders, no texture) pass on the Pi 4, so
   a defect would be in what `fbo.render` adds: sampling the depth texture,
   and the quad clear with scissor.
4. **State held by the V3D back end between cases**, which the order in the
   FB4 image makes visible: the image runs `fbo.invalidate` (38 not pass,
   `fad0558a`) and `fbo.msaa` (66 not supported, many Fail) first. dEQP resets
   GL state between cases (the GL core's own state), so what survives is not
   GL state but what the back end keeps: a refused 4x draw, a
   `GL_OUT_OF_MEMORY`, a job left open, the queued / in-flight jobs and the
   stamp aliasing of `open_alias`, a `Target` or `ZsBuf` entry that outlives
   its framebuffer. Such a leak would break the rest of the image and none
   of the other images. Against it: some `render` cases pass in the middle of
   the group (the `recreate_color.rbo_r16f` ones), and a refused draw in
   `fbo.color.clear` (image FB3) did not break its neighbours. Rule out by
   running `fbo.render.*` as an image of its own (item `fbo-g3`; not done
   here).

**What settles it, and who has it.** The rows are one question to the
board, not to the code: the console record of an image holds each failing
case's message ("Image comparison failed", "Got unexpected error", a
framebuffer status) and, with `--deqp-log-images`, the two pictures. Plan
#320's rerun of FB4 should (a) keep the first message of each not-pass case in
the tsv (the am62p file has the column, the Pi 4 file does not), (b) run
`fbo.render.*` alone, and (c) keep the QPA images of five cases:
`shared_colorbuffer_clear.rbo_rgba8` (clears only, no draw, no texture, no
depth: the smallest), `resize.rbo_rgba8`, `recreate_color.tex2d_rgba8_depth_stencil_rbo_depth24_stencil8`,
`stencil_clear.tex2d_rgba8_stencil_rbo_stencil_index8` and
`shared_depth_stencil.tex2d_rgba8_depth_tex2d_depth_component24`. A wrong
picture says which of 1-3 it is within minutes; "Got unexpected error" says
a GL error the replay does not issue.

### 7.1 The FB4 run of `87881c78`, by subgroup and cause

`tools/cts/log/2026-11-pi4-gles3-87881c78-fbo/FB4.console.txt`: 275
`fbo.render` Fails, every one `Fail (Image comparison failed)` (the 24
incomplete E2a attachments of `fad0558a` are gone: D1 is in this run). By
subgroup and set:

| subgroup | rows | D4 `tex2d` | D4 `rbo` | integer | `srgb8_alpha8` (B) | `rgb10_a2` (C) | the rest (U) |
|---|---|---|---|---|---|---|---|
| `recreate_color` | 61 | | | 36 | 2 | 2 | 21 |
| `recreate_depth_stencil` | 11 | | | | | | 11 |
| `resize` | 86 | | | 38 | 2 | 2 | 44 |
| `shared_colorbuffer` | 78 | 9 | 9 | | 6 | 6 | 48 |
| `shared_colorbuffer_clear` | 26 | 3 | 3 | | 2 | 2 | 16 |
| `shared_depth_stencil` | 10 | | | | | | 10 |
| `stencil_clear` | 3 | | | | | | 3 |
| **all** | **275** | 12 | 12 | 74 | 12 | 12 | 153 |

- **D4 `tex2d`, 12 rows, fixed here** (section 6):
  `shared_colorbuffer{,_clear}.tex2d_{r8,rg8,rg16f}*`. These cases draw and
  clear plain colours into the R / RG texture, then draw the texture on the
  window. The draw wrote green and blue (mask `0b0111`) and the clear stored
  the clear colour's, and the texture unit samples the store as it is, so the
  window showed them where ES 3.0 reads 0. Now the store keeps 0 there.
- **D4 `rbo`, 12 rows**: the same subgroups' `rbo_{r8,rg8,rg16f}*`, read by
  `glReadPixels`. `r8` / `rg8` (8 rows) read the stored green and blue raw,
  which `e52410070` (after this run: it forced the absent channels at the read)
  fixed. The store fix here makes them right a second time. The 4 `rg16f`
  rows were read through the float path, which already forced blue to 0, so
  they fail for something else too, probably the cause of U's 16F rows.
- **Integer, 74 rows** (the `*i` and `*ui` formats of `recreate_color`, 36,
  and `resize`, 38): no host cause. The replay accepts
  them (section 2), and `fbo.color` passes the same formats.
- **B and C, 24 rows**: `docs/es3/srgb.md`, `docs/notes/v3d-rgb10a2.md`.
- **U, 153 rows**: every other format (`rgba8` 47, `rgba16f` 23, `r16f` 11,
  `rgb8`, `rgb565`, `rgba4`, `rgb5_a1`, `rgb16f` 12 each, and the
  `recreate_color` / `resize` rows of `r8`, `rg8`, `rg16f`, 4 each, which
  write the format's channels only, so D4 does not explain them), and every
  depth/stencil subgroup. **Not reproducible on the host**: the host
  replay accepts them, and the host LINUX OSAL reads black, so no picture is
  a verdict there. Section 7's hypotheses (the window clear, shared or
  recreated attachments, the depth/stencil half, back-end state between
  cases) stand. A cause needs the board's pictures (`--deqp-log-images` of the
  five cases named above).
- **Plan #368 (MRT / four draw targets) and plan #339 (multisample): no row.**
  `fbo.render` attaches one single-sampled colour image (section 1, D).

FB4 is the image to rerun on the reTerminal for this fix. It is expected
to move the 12 D4 `tex2d` rows, and the 8 `r8` / `rg8` `rbo` rows (with
`e52410070`).

## 8. What each fix moves

| fix | rows | needs |
|---|---|---|
| a rerun on main (E1) | 61 expected to pass or join E4b (14 of them, the `render` ones, probably join it) | board |
| D1 wide store (`379438ee`, `ab0222cf`, `48f6017c`, landed on the host, not on a board) | up to 96 (then 24 meet D2 and 14 meet E4b); at `fad0558a` 24 `fbo.render` and 12 `fbo.invalidate.format` Fails of FB4 | a Pi 4 rerun of FB4 |
| D2 array / 3D sampling | 34 now, 58 with D1 | `src/shaderc` look-ups, then `src/v3d` refusal |
| D5 `rgb16f` texture | 12 | `src/gl`, one condition |
| D4 missing channels (fixed on the host, `fix-fbo-render`) | 3 `color.blend` certain; at `87881c78` 12 `fbo.render` `tex2d` + 8 `rbo` of FB4 | a rerun of FB4 / FB3 |
| B, C | 35 | `srgb.md`, `v3d-rgb10a2.md` |
| E4b | 207 at `925dbca9`; 251 `fbo.render` Image comparison Fails at `fad0558a` | a cause (section 7: back-end state between cases first) |
| A | 63 `NotSupported` | a decision on `GL_EXT_color_buffer_float`; the V3D has rows for `R32F` only (`state.rs:471`): `RG32F` (32F, 64 bpp), `RGBA32F` (32F, 128 bpp) and `R11F_G11F_B10F` (16F, 64 bpp) are Mesa's (`v3dx_format_table.c:310-330`, `:250-262`) and would be three `rt_format` arms and three `GLES_SURF_*` values; the GL core stores `GL_RGBA32F` as halves (`sized_format`), so claiming the extension needs a real 32-bit store first |

Of the 511 rows the cause is known for 304 (A, B, C, E1, E2a, E2b, E3, E4a),
and of those 61 need no change. (Counts as of `925dbca9`; the `fad0558a`
figures are in sections 1 and 7.)
