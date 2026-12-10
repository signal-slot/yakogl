<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# ES 3.0 sized texture formats in the GL core

Built in `888af5d0` and `e5c4a180`. What `glTexImage2D/3D`, `glTexStorage2D/3D`,
`glTexSubImage2D/3D`, `glCopyTexImage2D` and friends take when the library
reports ES 3.0 (`report-es2` off), how the texels are stored, and what a back
end must do to sample them. Under `report-es2` nothing here exists
(`es3_formats::find` is `None`; the new type and format enums stay as unknown
to the upload calls as before).

Code: `src/gl/es3_formats.rs` (tables and conversions, no context),
`src/gl/texture.rs` (the wiring), `src/core/backend.rs` (the storage classes and
the back end's mask). Tests: `tests/es3_sized_formats.rs` (tables, per-GPU
accept/refuse matrix, conversions against hand-computed values,
completeness) and `src/gl/es3_format_tests.rs` (the GL entry points on the
mock back end).

## What is covered

The 35 colour formats of ES 3.0.6 table 3.2 that the original tables did not
hold: `R8/RG8/RGB8/RGBA8_SNORM`, `R11F_G11F_B10F`, `RGB9_E5`, `RGB16F`,
`RG32F`, `RGB32F`, `RGB10_A2`, `RGB10_A2UI`, and the 24 integer formats
`{R,RG,RGB,RGBA}{8,16,32}{I,UI}`. The formats the tables already held
(`R8`, `RG8`, `RGB8`, `RGBA8`, `SRGB8`, `SRGB8_ALPHA8`, `RGB565`, `RGBA4`,
`RGB5_A1`, `R16F`, `RG16F`, `RGBA16F`, `R32F`, `RGBA32F`) behave as before
(the sRGB pair in its own class, `docs/es3/srgb.md`; `RGBA32F` in
`GLES_TEXFMT_RGBA32F` on the GC7000UL, the PowerVR and the V3D, whose masks
hold that class (`texture.rs` `rgba32f_own_class`), under the row `es3_formats::RGBA32F_OWN`
that `find` never returns, so it follows the ES 3.0 rules there: not
filterable, no `glGenerateMipmap`, table 3.2's one pair; as halves on the
Mali, which samples no class of its own yet);
`sized_format()` / `texfmt_of()` consult `es3_formats` only for a name they
do not know.

The pairs: `es3_formats::transfer_pair_valid` is table 3.2's colour rows (the
`*_INTEGER` bases, `BYTE`, `SHORT`, `UNSIGNED_SHORT`, `INT`, `UNSIGNED_INT`,
`UNSIGNED_INT_2_10_10_10_REV`, `UNSIGNED_INT_10F_11F_11F_REV`,
`UNSIGNED_INT_5_9_9_9_REV`, with their bases). An internal format of the new
table takes only its own row's pairs (GL_INVALID_OPERATION otherwise), and a
texture of an older format refuses the pairs only the new formats take.
`GlTexture::es3_fmt` (index + 1 into `FORMATS`, in what was padding) records
which format a texture holds; the texture's `format`/`type_` are still the
upload's.

## Storage and the back end's mask

Each format lists storage classes, best first. `backend::sampled_texfmts()`
is the mask of classes this build's back end samples
(`PVR_SAMPLED_TEXFMTS`, `GC_SAMPLED_TEXFMTS`, `V3D_SAMPLED_TEXFMTS`); the
texture is stored in the first class of its list that is in the mask. The new
classes are `GLES_TEXFMT_R11G11B10F`, `RGB9E5`, `RGB10A2`, `RGB10A2UI`,
`RGBA8_SNORM`, `RGBA8UI/I`, `RGBA16UI/I`, `RGBA32UI/I`, `RGBA32F` (ids 11..22;
every one four components wide, linear rows, 4/8/16 bytes a texel).

| format | classes, best first |
|---|---|
| `R/RG/RGB/RGBA8_SNORM` | `RGBA8_SNORM`, `RGBA16F` |
| `R11F_G11F_B10F`, `RGB9_E5` | its own packed word, `RGBA16F` (exact) |
| `RGB16F` | `RGBA16F` |
| `RG32F`, `RGB32F` | `RGBA32F`, `RGBA16F` (the same loss `RGBA32F` already has) |
| `RGB10_A2` | `RGB10A2`, `RGBA8` (two bits lost; the V3D and the PowerVR sample the class) |
| `RGB10_A2UI`, every integer format | its own class only |

The PowerVR samples every new class (`PVR_SAMPLED_TEXFMTS`; the
TPU formats are Mesa's, `docs/es3/pvr-formats.md` section 2, and the integer
classes are read by `isampler2D`/`usampler2D`), so there each format is
stored in its own class, `RGB10_A2` too: the class's bit makes the
10/10/10/2 surface a render target, and its glGenerateMipmap is the
field-wise CPU chain (`docs/es3/pvr-formats.md` 10.1,
`tests/pvr_rgb10a2_rb.rs`). The GC7000 and the V3D masks list only the classes
their samplers already read (the GC7000UL's also lists the 8/16-bit, the R32/RG32 and the narrow R8/RG8/R16/RG16
and snorm classes and `RGB10_A2UI`, its descriptor decodes them, so it refuses
no format of ES 3.0): on the V3D and the PowerVR the other integer
formats are **refused by name** (a log line `glTexImage2D: GL_RGBA16UI is not supported:
this back end samples none of its storage classes` and GL_INVALID_OPERATION,
in glTexImage2D/3D, glTexStorage2D/3D and glCopyTexImage2D); the float,
packed-float and snorm formats land in `RGBA16F` on the GC7000 and are
refused on the V3D (whose TMU binding reads no half float yet); `RGB10_A2`
lands in `RGBA8` except on the V3D and the PowerVR, which sample and render
the `RGB10A2` class (10/10/10/2 surface, field-wise CPU `glGenerateMipmap`;
`docs/notes/v3d-rgb10a2.md`, `docs/es3/pvr-formats.md` 10.1).

**To make a back end sample a class**: make its texture state decode the class
(`GlesTextureBind::format` carries the `GLES_TEXFMT_*`), then add the class to
its mask in `src/core/backend.rs`. The GL core then stores natively, with no other
change; the tests state the expectation per mask.

## Rules implemented

* Upload conversion on the CPU (`es3_formats::convert_row`): the source texel
  of any table 3.2 pair is decoded to four components (floats, or raw
  integers sign-extended) and encoded into the class; components the format
  does not have read as (0, 0, 0, 1). Packed floats clamp negatives to 0 and
  large values to the largest finite one; `RGB9_E5` follows
  EXT_texture_shared_exponent; halves round to nearest even.
* ES 3.0 3.8.13: an integer texture, and one of 32-bit float texels
  (`RG32F`, `RGB32F`), is complete only with NEAREST magnification and
  NEAREST or NEAREST_MIPMAP_NEAREST minification (`incomplete_reason`,
  `draw.rs`). A sampler object's filters count.
* `glGenerateMipmap` is GL_INVALID_OPERATION for these formats except
  `RGB10_A2` (3.8.14: renderable and filterable only; in its class on the
  V3D, held as `RGBA8` elsewhere).
* `glCopyTexImage2D`/`glCopyTexSubImage2D/3D` into an integer texture is
  GL_INVALID_OPERATION (no integer colour buffer to copy from, ES 3.0 table
  3.16); into the others it converts from the framebuffer's RGBA8.
* A texture of these formats is no render target except `RGB10_A2` (its own
  surface on the V3D, `RGBA8` elsewhere) (`framebuffer.rs` attachment guard).
* `glBlitFramebuffer` from and into an `RGB10_A2` renderbuffer or texture
  attachment copies 10/10/10/2 words on the host (`src/gl/blit.rs`): to and
  from `RGBA8`, an exact class-to-class copy, NEAREST and LINEAR. Renderbuffer
  `18d83492`; texture attachment `4082f91a`; texture LINEAR and the fallback
  pin `019aa841`; tests `gl::blit::tests::rgb10a2_*`. Builds that hold the
  format as `RGBA8` (PowerVR, GC7000UL, report-es2) are unchanged. The Pi 4
  dEQP run is pending.
* `glReadPixels` of an `RGB10_A2` renderbuffer or texture attachment on the
  V3D takes `RGBA`/`UNSIGNED_INT_2_10_10_10_REV` (the little-endian word,
  unchanged) and decodes the word for `RGBA`/`UNSIGNED_BYTE`: each field is
  `(v*255 + max/2)/max`, `max` 1023 for R/G/B and 3 for A (`read_pixels`,
  `framebuffer.rs`; `8428875e`). `GL_IMPLEMENTATION_COLOR_READ_FORMAT`/`_TYPE`
  answer `RGBA`/`UNSIGNED_INT_2_10_10_10_REV` for such a read buffer, as Mesa
  does (`implementation_color_read`; `654b0620`). `glCopyTexImage2D`/
  `glCopyTexSubImage2D` from such a surface into an `RGB10_A2` texture copy
  the word unchanged, and into an `RGBA8` texture store the decoded bytes
  (`texture_copy_from_fb`, `texture.rs`). Builds that hold the format as
  `RGBA8` are unchanged. The Pi 4 dEQP run is pending.

## Float colour targets

`R16F`, `RG16F`, `RGBA16F`, `R32F`, `RG32F`, `RGBA32F` and `R11F_G11F_B10F`.
Plan #360's decision and evidence: `docs/notes/es3-float-targets.md`.

The rule:

* ES 3.0.6 table 3.13 marks none of them colour-renderable (`RGB16F` is a
  texture-only format there as well).
* `GL_EXT_color_buffer_half_float` adds the 16F ones.
* `GL_EXT_color_buffer_float` adds all seven.
* Without the extension a renderbuffer or texture of such a format is
  framebuffer-incomplete (ES 3.0.6 4.4.4, `FRAMEBUFFER_INCOMPLETE_ATTACHMENT`),
  so `R32F` in particular must be incomplete when `GL_EXT_color_buffer_float`
  is not claimed. The extension texts are cited by name only here.

What yakogl does today (the extension string and the checks are the GL
core's, the same for all three GPUs):

* `GL_EXT_color_buffer_half_float` is listed in the ES 3.0 build
  (`src/gl/state.rs:112`); `GL_EXT_color_buffer_float` is listed nowhere.
* `is_color_format` accepts `R16F`, `RG16F`, `RGB16F`, `RGBA16F` and `R32F`
  (`src/gl/framebuffer.rs:646-650`), so `R32F` is complete today without the
  extension: this is the gap to the rule. `RG32F`, `RGBA32F` and
  `R11F_G11F_B10F` are not in it and are incomplete (correct without the
  extension; with it they would need a surface class first).
* The renderbuffer arm maps `RGBA16F`, `RGB16F` and `RG16F` to the
  `GLES_SURF_RGBA16F` class, `R16F` to `GLES_SURF_R16F` and `R32F` to
  `GLES_SURF_R32F` (`src/gl/framebuffer.rs:743-747`); the texture arm does the
  same by texture format (`src/gl/framebuffer.rs:965-967`), and the
  attachment lookup by internal format (`src/gl/framebuffer.rs:1279-1281`).
  Only these three float classes exist (`src/core/backend.rs:364-366`).
* `rt_format_drawable` is true for every class that is not sRGB, `RGB10_A2`
  or integer (`src/core/backend.rs:569-590`), so the three float classes pass it on
  every GPU.

The set each back end draws today, from its class mapping:

| GPU | Drawn float classes | Read from |
| --- | --- | --- |
| V3D 4.2 | `RGBA16F` (16F, 64 bpp), `R16F` (16F, also 64 bpp), `R32F` (32F, 32 bpp) | `src/v3d/state.rs:468-470` |
| PowerVR BXS-4-64 | `RGBA16F` (PBE `F16F16F16F16`), `R16F` (`F16`), `R32F` (`F32`) | `src/pvr/backend.rs:1024-1026` |
| GC7000UL | `RGBA16F` (`A16B16G16R16F`), `R16F`, `R32F` (PE formats) | `src/vivante/backend.rs:337-339` |

`RG16F` and `RGB16F` use the `RGBA16F` class everywhere. None of the three
draws `RG32F`, `RGBA32F` or `R11F_G11F_B10F`.

The plan #360 decision:

* V3D: claims `GL_EXT_color_buffer_float` only under the **planned** Cargo
  feature `color-buffer-float`, off by default; not landed yet.
* PowerVR BXS-4-64: does not claim it.
* GC7000UL: does not claim it.
* report-es2 builds claim neither extension (`tests/es2_report_guard.rs`).

## Compressed formats that land in these classes

Six of ES 3.0's ten ETC2/EAC formats have no block class of their own; the GL
core decodes them on the CPU at glCompressedTexImage2D/3D (design and
dEQP's thresholds: `docs/notes/etc2-eac.md`; decoder: `src/gl/etc2.rs`) into
an ordinary texture of a class in the table above:

| format | stored as | texel |
|---|---|---|
| `R11_EAC`, `SIGNED_R11_EAC` | `R16F` | (r, 0, 0, 1) |
| `RG11_EAC`, `SIGNED_RG11_EAC` | `RGBA16F` | (r, g, 0, 1) |
| `RGB8_PUNCHTHROUGH_ALPHA1_ETC2` | `RGBA8` | alpha 0 or 255, rgb 0 where it is 0 |
| `SRGB8_PUNCHTHROUGH_ALPHA1_ETC2` | `SRGB8_A8` | as above, the bytes sRGB-decoded when sampled |

A format is stored only where the back end's mask holds its class (all of
the PowerVR, GC7000UL and V3D masks do; the Mali's is empty, so it is refused
there) and not under `report-es2`. `GlTexture::decoded_from` records the name:
glCompressedTexSubImage* of the same name decodes into the texels (another
name, or a texture that is not one of these, is GL_INVALID_OPERATION), and
glTexSubImage*, glCopyTexSubImage*, glGenerateMipmap, a framebuffer
attachment and an EGLImage refuse the texture; a new level 0 clears the
record. The four block formats (`RGB8_ETC2`, `SRGB8_ETC2`, `RGBA8_ETC2_EAC`,
`SRGB8_ALPHA8_ETC2_EAC`) stay native blocks; the V3D mask holds their four
classes since this change (`tests/es3_etc2_v3d.rs`). Pinned by
`tests/es3_etc2_eac.rs`. Memory cost against the compressed size: 4x for
R11, 8x for the others.

## Not done (left to other items)

* Native (block) sampling of the six decoded ETC2/EAC formats, which would
  give back the 4x/8x memory (`docs/notes/etc2-eac.md` section 6).
* Sampling the new classes and isampler/usampler on the V3D (#1232, #1233).
  The GC7000UL (`src/vivante/**`) takes the 8/16-bit, the R32/RG32 and the narrow
  R8/RG8/R16/RG16 integer classes, the R8/RG8 snorm ones and `RGB10_A2UI` (`GC_SAMPLED_TEXFMTS`); its texture descriptor composes the
  format swizzle with `GlesTextureBind::swizzle` and SAMP_CTRL0's W wrap comes
  from `wrap_r` (`840ea7ec`, `tests/es3_tex_swizzle_gc.rs`,
  `docs/notes/gc-texture-swizzle-wrap.md`). `RGBA32F/UI/I` are in the mask
  since `8f019dae`, sampled as two G32R32 planes (a second sampler slot,
  a per-draw shader key and the compiler's join;
  `docs/notes/gc-128bit-texture-sampling.md`, `gc-128bit-swizzle.md`,
  `tests/es3_wide128_gc.rs`), so RGB32UI/I and RGBA32UI/I are no longer
  refused and RG32F/RGB32F/RGBA32F are stored there (GL_RGBA32F through
  `sized_format`'s `rgba32f_own_class`, `681b728b`); RGB32F/I/UI store alpha 1
  there (`tests/es3_rgb32_alpha.rs`), and a texture swizzle the planes cannot
  express is refused by name at the draw. Host only: the board has not sampled
  them (the i.MX8MP run is pending).
  `R32I/UI` and `RG32I/UI` are in the mask (descriptor rows `e40e9418`, flip
  `b5e04b14`): sampled natively, `EXT_R32I` / `EXT_G32R32I`, so the GL core
  stores them natively and no longer refuses them on this back end. The PowerVR's integer cube, 3D and 2D-array samplers
  select since the stacked arms take the sampler's return type
  (`docs/es3/pvr-formats.md` section 10.1); their AM62P dEQP-GLES3
  `texture.format` run is still to do.
* Integer render targets on the V3D, and `RGB10_A2` as its own render target
  on the PowerVR and the GC7000 (the V3D has it; the PowerVR writes the nineteen integer formats since
  `fc658e64`, merged in `a27d69c0`; `docs/es3/pvr-formats.md` section 10).
  On the GC7000UL the 8/16-bit integer targets work (`tests/es3_int_rt_gc.rs`)
  and `R32I/UI`, `RG32I/UI` draw as colour targets on the host back end, as
  renderbuffers and, since `6c5b004f` (`integer_texture_surface` rows), as
  texture attachments (`tests/es3_int32_rt_gc.rs`, `dafc866c`); `RGBA32I/UI` stays refused by
  name: the tiled shadow's 16-byte plane split and join, the plane masks and
  clear words are inert, tested functions (`src/vivante/wide_target.rs`,
  `docs/notes/gc-128bit-render-targets.md`, `gc-128bit-rt-shader.md`; a
  64-bit target beside another: `gc-int64-mixed-targets.md`). The fourth
  render target is host-tested (`tests/es3_mrt4_gc.rs`, `53e6189c`), but
  `DRAW_TARGETS` stays 3 for `gpu-vivante` until a board draws four
  (`docs/notes/gc-mrt4-board-check.md`).
  `glGetInternalformativ`'s texture answers (ES 3.0 knows renderbuffers only;
  the query stays as `b9b2ac00` leaves it):
  `es3_formats::Es3Format::storage_here()` is the question a caller asks.
* sRGB is no longer stored as plain `RGBA8`: `SRGB8`/`SRGB8_ALPHA8` are their
  own class (`GLES_TEXFMT_SRGB8_A8`, `src/core/backend.rs`) since `3c433ed2` (merged
  in `c4dce9125`), decoded by every sampler (`docs/es3/srgb.md`). The 32-bit-float filterability of `R32F`/`RGBA32F` is not
  modelled (it predates the table and is not identifiable from the storage
  class). `RGB5_A1` from `UNSIGNED_INT_2_10_10_10_REV` takes the 10-bit word
  since `e5c4a180`, and every level of a NPOT 3D/2D-array texture is valid
  since `c40414b9`.
