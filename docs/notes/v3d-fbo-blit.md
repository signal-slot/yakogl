<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Pi 4: the `fbo.blit.*` not-pass rows, their causes, and what a V3D-side blit would fix

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `925dbca9`, `da14d65e`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Research for plan #330, item v3d-fbo-blit-note. Read at main `434d2695`. No
code was changed and nothing ran on a board. The rows, and the causes given
for them, are those of the run named below; where the code has changed since,
the text says so. Later board results are the slices under `tools/cts/log/`.
Every statement marked **[inferred]**
comes from reading the code against the dEQP source, not from a Pi 4 message:
`959e1adf2:docs/es3/pi4-gles3-fails.tsv` keeps a status per row and no message, and
image FB2's console (`build/f-FB2.txt`, the `925dbca9` run) is not in the tree.
The AM62P file `959e1adf2:docs/es3/am62p-gles3-notpass.tsv` keeps messages and has
the same blit group (at an older commit), which is how most causes below are
told apart from the V3D's own.

Not repeated here, linked: sRGB render and sample, `docs/es3/srgb.md`;
4x multisample and its resolve, `docs/notes/v3d-msaa-es3.md`; colour
attachments of different sizes, `docs/notes/v3d-mrt-sizes.md`; what the blit
refuses, `docs/notes/blit-depth-window.md`; cube and array depth,
`docs/notes/blit-depth-layers.md`; the TFU,
`docs/notes/v3d-tfu-order.md`, `docs/notes/v3d-tfu-raster-chain.md`; the lazy
raster store, `docs/notes/v3d-lazy-raster.md`.

## 1. The rows

All 194 `dEQP-GLES3.functional.fbo.blit.*` rows of the tsv come from one image,
FB2 (`925dbca9`). Nothing else under `fbo.blit` is in the file, so every other
`fbo.blit` case (every other group, the
`conversion` pairs without an sRGB, 32F or 11F end, the other
`default_framebuffer` cases) passed on the Pi 4.

| group | rows | status | pattern (under `fbo.blit.`) | cause | layer | V3D-side blit fixes it? |
|---|---|---|---|---|---|---|
| **G1** | 112 | NotSupported | `conversion.*` with an `r32f`, `rg32f`, `rgba32f` or `r11f_g11f_b10f` end (every pair that has one of the four names as source or destination, e.g. `r32f_to_r8`, `rgba8_to_rg32f`, `srgb8_alpha8_to_r32f`) | a default build does not list `GL_EXT_color_buffer_float`, so dEQP's `preCheck` (`checkFormatSupport`) skips the case; there `is_color_format` also refuses R32F, RG32F, RGBA32F and R11F_G11F_B10F (3.1) | GL core (extension, formats, blit codec) + each back end's render | no |
| **G2** | 23 | Fail | `conversion.*_to_srgb8_alpha8` (11: r16f, r8, rg16f, rg8, rgb10_a2, rgb565, rgb5_a1, rgb8, rgba16f, rgba4, rgba8) and `conversion.srgb8_alpha8_to_*` (12: the same eleven and `srgb8_alpha8`) | every such case **draws** a gradient into an sRGB renderbuffer (src or dst, `BlitColorConversionCase::render`: one `GradientShader` draw per renderbuffer) and reads it back; the blit itself is the CPU codec, which passes the same cases on the AM62P. Only the V3D's sRGB render/read differs [inferred] | V3D back end (sRGB render target) | no: the blit is not at fault |
| **G3** | 22 | NotSupported | `default_framebuffer.{r11f_g11f_b10f,r32f,rg32f,rgba32f}` and their `*_{nearest,linear}_{scale,out_of_bounds}_blit_{from,to}_default` (7 + 5 + 5 + 5) | as G1: `checkFormatSupport` of the FBO texture's format | GL core + back ends | no |
| **G4** | 3 | Fail | `default_framebuffer.r8_linear_out_of_bounds_blit_from_default`, `r8_linear_scale_blit_from_default`, `r8_nearest_scale_blit_from_default` | **GL core, not V3D**: the same three rows failed on the AM62P ("Image comparison failed"). Inferred cause in section 3.2 (since fixed): an R8 colour image is stored as RGBA8 bytes and `glReadPixels` returned the stored green left by the clear, where ES wants 0 | GL core | no |
| **G5** | 6 | Fail | `default_framebuffer.srgb8_alpha8_{linear_out_of_bounds,linear_scale,nearest_scale}_blit_{from,to}_default` | the FBO texture is sRGB: cleared to yellow, or the grid drawn into it, then read back. Pass on the AM62P; as G2 [inferred] | V3D back end (sRGB target, texture-backed) | no |
| **G6a** | 8 | Fail | `depth_stencil.depth_component{16,24,32f}_{basic,scale}` (6), `depth_stencil.depth{24_stencil8,32f_stencil8}_depth_only` (2) | the destination is a depth renderbuffer; the V3D table then had no `ds_write` (since added, 3.4), so `blit_framebuffer` set `REFUSED_DEPTH_DST` (`rb_dst` needs `backend::can_ds_write()`) and the call was `GL_INVALID_OPERATION`, logged once (`refuse_ds`). The AM62P rows had the same message before its `ds_write` landed (`GL_INVALID_OPERATION at es3fFboTestCase.cpp:90`) | V3D back end | **yes**: `ds_write` (depth plane) |
| **G6b** | 8 | Fail | `depth_stencil.depth{24_stencil8,32f_stencil8}_{basic,scale,stencil_only}` (6), `depth_stencil.stencil_index8_{basic,scale}` (2) | stencil: a renderbuffer destination needs `ds_write` (stencil plane) and a renderbuffer source needs `stencil_resolve` (`REFUSED_STENCIL`); the V3D then had neither (since added, 3.4) | V3D back end | **yes**: `ds_write` (stencil plane) + `stencil_resolve` |
| **G7** | 12 | NotSupported | `depth_stencil.depth_component{16,24,32f}_stencil_index8_{basic,depth_only,scale,stencil_only}` | "Separate depth and stencil buffers not supported": dEQP wants `GL_EXT_separate_depth_stencil` (ES 3.0 makes a depth and a stencil attachment of different renderbuffers incomplete); the build does not list it. Same on the AM62P | GL core (`check_status`, the extension string) | no |

112 + 23 + 22 + 3 + 6 + 8 + 8 + 12 = 194. The sums per pattern match the tsv:
`conversion` 135 (112 NotSupported, 23 Fail), `default_framebuffer` 31
(22 NotSupported, 9 Fail), `depth_stencil` 28 (12 NotSupported, 16 Fail).

Which rows were **Pi 4 only** (not in the AM62P list): G2 and G5, 29 rows, all
with an sRGB end. G6 was the Pi 4 and the other two back ends then without
`ds_write` (GC7000UL, Mali); G1, G3, G4, G7 were the same on every back end.
What each back end does with depth and stencil today:
`docs/notes/blit-depth-window.md`.

## 2. How `glBlitFramebuffer` runs on the V3D today

`src/gl/blit.rs` is a CPU copy, shared by the back ends. The V3D has no blit
entry: what it gives the copy is `v3d_storage_current` (point 2) and, for depth
and stencil, the entries of point 7. The path, and whether the V3D's images
reach it correctly:

1. **The GPU is idle first.** `gpu_idle_for_cpu` (`src/gl/framebuffer.rs`)
   flushes a pending clear (`draw::flush_pending_clear`), `backend::flush`,
   `backend::finish`, and checks the lost-work counter; lost work leaves the
   destination alone with no error.
2. **Render images are linear when the CPU sees them.** A V3D colour image is
   never read tiled by the blit. A renderbuffer or the window is raster memory
   the job stores into (TLB `STORE_TILE_BUFFER_GENERAL`, RGBA8 as R,G,B,A,
   `rt_rgba8888_is_bgra: false`). A texture rendered into has two copies: the
   GL core's raster storage and, for a sampled 2D RGBA8 texture, a UIF render
   image (`RtImage`, `rt_texture`, `src/v3d/backend.rs`). With the lazy
   raster store (`docs/notes/v3d-lazy-raster.md`) the raster storage can be
   stale; `gpu_idle_for_cpu` therefore calls `texture::storage_back` for every
   colour texture attached to the read and the draw framebuffer, which reaches
   `v3d_storage_current` -> `rt_level0_back` (waits for the job, untiles level
   0 with `v3d_tex_load_box` into the raster rows). Both the
   source and the destination are covered, so a blit reads and writes current
   bytes. The window is raster and stored top-down (`Image::flip`,
   `default_y_up`).
3. **Cache coherence.** `invalidate` before the source is read and before a
   destination row is written, `write_back` (`osal::cache_flush`) after
   (`blit_colour`, `src/gl/blit.rs`). Same discipline as
   `glReadPixels` and `rt_level0_back`.
4. **A destination texture is restamped.** `note_blit_written` takes a new
   `content_gen`, so `rt_sample` sees "a stamp the image was not stored under"
   (`CpuWrite`), takes the tiled-copy path and waits for the next
   render to store the image again. The blit's write is therefore seen by the
   next sample and by the next job that loads the target from its raster
   storage.
5. **Conversions.** One decode and one encode per storage class
   (`decode_float`/`encode_float`/`decode_int`/`encode_int`): unorm per the
   *format's* bits, RGB565 and RGB10_A2 packed, the 16F and 32F classes, the integer classes
   saturated, sRGB through `gl::srgb`, channels the format lacks read 0
   (alpha 1) and are written 0 (alpha 1). Host test:
   `gl::blit::tests::*` (`float_and_unorm_convert_both_ways`,
   `srgb_buffers_decode_as_the_source_and_encode_as_the_destination`,
   `channels_a_format_lacks_read_and_write_zero_and_alpha_one`,
   `integer_copies_saturate_to_the_destination`). No Pi 4 row fails on the
   arithmetic of a pair it can store.
6. **Filters, flips, out-of-bounds.** `Axis`/`Rect` do the spec's affine map
   of the uncut rectangles, cut to the read buffer, the draw buffer and the
   scissor, NEAREST or four-tap LINEAR with clamp-to-edge in the cut source;
   reversed rectangles flip; a destination pixel whose sample point is
   outside the cut source is left alone. Host tests `reversed_rectangles_flip`,
   `nearest_scales_up_and_down`, `out_of_bounds_rectangles_cut_and_keep_the_scale`,
   `linear_filters_where_the_sizes_differ`, `the_scissor_cuts_the_destination`.
   No row of the 194 is about geometry: the scale and out-of-bounds default
   framebuffer cases that failed did so for a format reason (G4, G5, G3).
7. **Depth and stencil** (`copy_depth`): a renderbuffer's or the window's
   plane is read with `backend::depth_resolve` and `stencil_resolve` and
   written with `backend::ds_write`; the V3D 4.2 has `v3d_depth_resolve`,
   `v3d_stencil_resolve` and `v3d_ds_write` (3.4). What is still refused, the
   V3D 7.1 included, is listed in `docs/notes/blit-depth-window.md`.
8. **Multisample.** A 4x read buffer is resolved only between identical
   rectangles of identical formats, the draw side must be single-sample; the
   V3D leaves the resolved image in the renderbuffer's memory
   (`docs/notes/v3d-msaa-es3.md`, "3.2"). No `fbo.blit` case is multisampled
   (those are `fbo.msaa.*`), so nothing in this note depends on it.

Conclusion: the V3D's raster/tiled storage reaches the CPU blit correctly (the
mechanisms of 2-4 are the ones `glReadPixels` uses; the blit is not a separate
reader; `tests/v3d_lazy_raster_readers.rs`). The 194 rows were not failures of
that path. What stood between the Pi 4 and these rows was a missing extension
(G1, G3, G7), the GL core's treatment of narrow formats (G4), the V3D's sRGB
target (G2, G5) and two missing back-end entries (G6).

## 3. Per group

### 3.1 G1, G3: `GL_EXT_color_buffer_float` (134 rows)

dEQP lists the case only when `checkFormatSupport` passes, and for the 32-bit
float and the 11/11/10 formats it asks for the extension. The 16-bit pairs run
(`GL_EXT_color_buffer_half_float` is listed, `src/core/gl_extensions.rs`),
which is why only pairs with one of the four names are missing.

Exposing the extension is an all-or-nothing claim: it makes R32F, RG32F,
RGBA32F and R11F_G11F_B10F (beside the 16F names) colour-renderable, for
textures and renderbuffers, and dEQP then runs every pair and
`fbo.render.*`/`fragment_out.*` cases of those names. A V3D build with the
`color-buffer-float` cargo feature claims it
(`backend::color_buffer_float_capable`; `state::rt_format` has the rows,
`f32_rt_program` in `src/v3d/backend.rs` writes the 32F targets); a default
build does not. The design: `docs/notes/es3-float-targets.md`. A V3D-side blit
changes nothing here.

### 3.2 G4: R8 from the default framebuffer (3 rows) [inferred]

`BlitDefaultFramebufferCase` (`es3fFramebufferBlitTests.cpp`) clears the FBO
texture to yellow (`glClearBufferfv`, 1,1,0,1), blits the window into it, and
reads the FBO texture back with `glReadPixels`. The scaled and out-of-bounds
variants leave part of the destination as the clear left it; the full-size
`r8` case (every pixel blitted) passes, `r8_*_to_default` pass (destination is
the window), and `rg8`, whose stale channels are blue and alpha, written 0
and 1 by the clear, pass. The failing three are exactly the generated
`blit_from_default` variants of the one format whose clear writes a channel
the format lacks (green = 1).

The GL core stores R8 as RGBA8 bytes and the clear writes all four, and
`read_pixels` then returned the stored bytes: only the blit codec masked by
the format's bits (`decode_float`). ES wants (r, 0, 0, 1) from an R8 image.
The same fault showed in other narrow-format reads after a clear; it was not
V3D-specific (the AM62P had the same three rows).

Status: `read_pixels` now reads every channel the colour attachment's
format lacks (R8, RG8, RGB8, RGB565: `renderbuffer_bits` / `texture_bits`)
as 0, alpha 1, on its unsigned-byte path as the float path already did.
Host tests: `tests/es3_r8_readback.rs` (the clear and blit reads above, no
longer `#[ignore]`d) and `tests/es3_narrow_fb_gc.rs` (GC7000UL). The three
rows are in later reTerminal slices (a CM4 with the Pi 4's V3D, not a Pi 4).

### 3.3 G2, G5: sRGB (29 rows)

The conversion cases and the six `default_framebuffer.srgb8_alpha8_*` rows were
the Pi 4's only blit rows the AM62P passed. The blit codec is shared and passed
there, so the V3D's sRGB target differed [inferred]: a draw or a clear of a
`GLES_SURF_SRGB8_A8` target, the read-back of it, or the sampling of an sRGB
texture.

Today `state::rt_format` has the sRGB row, `state::clear_words` packs its
clear, and `tests/es3_srgb.rs` and `tests/es3_srgb_blit_v3d.rs` cover it on the
host (`docs/es3/srgb.md`). These rows have been run on the Pi 4 again since
(the `fbo.blit` records under `tools/cts/log/`). A comment in `extra_targets`
(`src/v3d/backend.rs`) still says the sRGB surface has no row; it has one, so
that function does not refuse an sRGB attachment past the first.

### 3.4 G6: depth and stencil between renderbuffers (16 rows)

The V3D back end has the two entries this group lacked; the GL core did not
change for them. They are CPU entries like the PowerVR's
(`pvr_backend_ds_write`, `pvr_backend_stencil_resolve`), not a GPU blit.

`YakoglBackend::ds_write` (`src/core/backend.rs`, where the contract is) writes
a rectangle of the depth or the stencil plane the back end keeps for a GL
object, rows top-down in the layout `depth_resolve`/`stencil_resolve` read.
`stencil_resolve` is `depth_resolve`'s twin for stencil bytes.

On the V3D 4.2 (`src/v3d/backend.rs`, the plane helpers in
`src/v3d/ds_plane.rs`):

- The data: `ZsBuf`, whose `owners` are the depth id and the stencil id, with a
  `ZsKnown` history per half. Two layouts: D24S8 and the separate S8 buffer
  the split mode keeps (`zs_keys`, `target_zs_bufs`).
- Read (`v3d_stencil_resolve`): the buffer whose stencil half the id owns
  (`zs_plane_buf`). A cleared half gives its value, a stored one is read back
  (`v3d_tex_load_box`; sample 0 of a 4x D24S8 buffer, `zs_msaa_sample0`),
  anything else answers "nothing held".
- Write (`v3d_ds_write`): the level is loaded into a scratch, the plane's field
  replaced, the level stored back (`v3d_tex_store_box`) and the written half
  marked stored, so that the next job loads it. A cleared half takes its value
  first, so that a partial write does not lose the rest of the clear. With no
  buffer for the id it answers "nothing held"; a 4x buffer and one the open
  job uses are errors.
- Precision: the buffer is 24-bit, so a D32F or D32F_S8 blit is a 24-bit round
  trip. dEQP's comparison has a tolerance.

Tests: `tests/es3_blit_ds_v3d.rs` and `tests/es3_blit_ds_v3d_host.rs` (the
settings of `src/osal/linux.c`) cover the 16 shapes through the GL API,
`tests/v3d_ds_plane.rs` the plane helpers, and `src/v3d/backend_tests.rs` the
entries and the S8 layout.

What the blit still refuses: `docs/notes/blit-depth-window.md`.

Status: done. Both entries landed in `582b201c`. The `fbo.blit.depth_stencil`
rows have been run on the Pi 4 since (records under `tools/cts/log/`).

### 3.5 G7: separate depth and stencil renderbuffers (12 rows)

Allowed by the spec as NotSupported. Making them run means exposing
`GL_EXT_separate_depth_stencil` (a depth renderbuffer and a stencil
renderbuffer completing together), which `check_status` refuses today, and
every back end then holds depth and stencil under two ids (the V3D already
can: `owners: [u32; 2]`, `ZsBuf::s8`). Lowest value of the groups; do it
with, not before, G6.

## 4. Mesa's v3d blit paths against these rows

`v3d_blit.c` is not in `third_party/` (only the format tables are). It was
read from a sparse partial clone of the tag `mesa-26.2.1` (commit `da14d65e`)
in `$CONNECTED_DEPS_DIR`; the line numbers below are that file's.

`v3d_blit()` (`:1221-1252`) tries, in this order: the SAND blits (NV12, not
relevant), `v3d_tlb_blit_fast` (`:395`), `v3d_tfu_blit` (`:279`),
`v3d_tlb_blit` (`:511`), `v3d_stencil_blit` (`:168`) and `v3d_render_blit`
(`:87`, `util_blitter`). Each clears the bits of `info->mask` it handled.

- **TFU** (`:279-325`): colour only, and only a whole-level copy: no scissor,
  both boxes at (0, 0), source and destination boxes the size of the
  destination level, no scaling, identical formats (`:287-302`). No flip, no
  sub-rectangle, no format change, no depth/stencil. Its destination cannot
  be raster on V3D 4.2 (`v3dx_tfu.c:58-62`, see `v3d-tfu-raster-chain.md`).
  Only a `glBlitFramebuffer` with equal full-size rectangles between
  textures could use it; none of the dEQP rows is that (all but `basic`
  scale, offset or convert), and yakogl's colour images are raster.
- **TLB blit** (`check_tlb_blit_ok`, `:334-389`; `v3d_tlb_blit`): no scissor,
  no swizzle, same RT format on both sides, no emulated formats, colour to
  colour or depth/stencil to depth/stencil (never mixed), a multisample
  resolve only for formats with `v3d_format_supports_tlb_resolve_and_blend`
  (`:382-387`). `v3d_tlb_blit` is a job that loads the source and stores the
  destination, so a depth/stencil blit is possible there (`:534-616`,
  `is_depth_blit`/`is_stencil_blit`), but with the TLB's limits (no scaling,
  which the `scale` cases need). `v3d_tlb_blit_fast` is colour-only ("FIXME:
  support depth/stencil", `:405`) and needs the job that rendered the source
  still open (`write_jobs`), the full resource and a stored colour buffer.
- **Stencil** (`v3d_stencil_blit`, `:168-232`): a draw through
  `util_blitter_blit_generic` that reads the stencil as `RGBA8888_UINT` (or
  `R8_UINT` from the separate stencil buffer) and writes it as colour: a
  render blit with NEAREST, scissor allowed.
- **Render blit** (`v3d_render_blit`): everything else, through
  `util_blitter`: a draw of a quad sampling the source, so conversions, sRGB
  decode (sampling) and encode (TLB store), scaling, flips and filters are
  the sampler's and the shader's. This is the path dEQP's `scale`,
  `out_of_bounds` and unlike-format cases take on a Mesa V3D.

Against yakogl: the Mesa paths are GPU draws and jobs on resources whose
storage is UIF; yakogl's colour images are raster and its depth/stencil is a
back-end buffer the GL core reaches only through `depth_resolve`,
`stencil_resolve` and `ds_write`. A V3D-side blit would therefore
be a render blit (a sampler, a blit program per format class in the online
compiler, the source as a texture) plus, for depth, a fragment depth export
and, for stencil, Mesa's reinterpretation as colour.

Which groups a V3D-side blit would fix: **none of G1-G5 or G7**. Their cause
is not that the copy is made on the CPU. G2 and G5 need the sRGB render
target to work whichever side copies (a render blit would draw into it too).
G6 was fixed by the CPU entries of 3.4 (`ds_write`, `stencil_resolve`), the
route the PowerVR already took; a GPU depth/stencil blit (Mesa's TLB blit
cannot scale; the stencil trick needs a render blit) is far more work for
the same 16 rows. The reason to build a GPU blit later is speed, and nothing
in this tsv: a 1920x1080 CPU copy per frame (the per-pixel `load`/`store` of
`copy_colour`) is slow, where a TFU whole-level copy into a sampled texture,
or a render blit, would not be.

## 5. Ranked issue drafts

Drafted for the planner, in the order the rows pay. Where they stand in the
code:

1. V3D `ds_write` and `stencil_resolve`: done (3.4).
2. The 29 Pi 4-only sRGB rows: run on the Pi 4 again since (3.3).
3. `GL_EXT_color_buffer_float`: claimed by a V3D build with the
   `color-buffer-float` feature only (3.1).
4. `glReadPixels` of an R8 colour image returning the clear's green: fixed
   (3.2).
5. `GL_EXT_separate_depth_stencil`: not claimed (3.5). Optional, since
   NotSupported is a valid answer.
6. The blit statements of `docs/es3-cts-failures.md` RC8 are AM62P ones: they
   say nothing about the Pi 4.

Advances: #1261 (Pi 4 GLES3): rows of G1-G7 above, with the finding that
none of the 194 was a fault of the CPU blit's arithmetic, flips, filters or of
the raster/tiled hand-over, and that 16 needed two V3D table entries.
