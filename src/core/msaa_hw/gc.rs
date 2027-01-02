// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2017 Etnaviv Project
// SPDX-FileCopyrightText: 2012-2026 Wladimir J. van der Laan
// SPDX-FileCopyrightText: 2012-2026 Christian Gmeiner
// SPDX-FileCopyrightText: 2012-2026 Lucas Stach
// SPDX-FileCopyrightText: 2012-2026 Russell King
// The MIT part is transcribed from Mesa 26.2.1: the etnaviv sources in
// src/gallium/drivers/etnaviv/ listed below (Copyright (c) 2012-2017 Etnaviv
// Project) and the values of src/etnaviv/hw/state_3d.xml.h (Copyright (C)
// 2012-2026 by the four authors above). The upstream part stays under its
// licence (LICENSES/MIT.txt); our changes are Apache-2.0.
//! The GC7000UL (i.MX8MP, `src/vivante`) words of a 4x multisample image,
//! as plain integers (docs/notes/es3-msaa-renderbuffers.md (b)2, (c3), (e)4,
//! (f3), (f5)): the size of the storage that holds its samples, the resolve
//! engine (RS) words that average them and the PE and PS words of the
//! measured 4x draw. Every 4x colour image holds its samples in its own
//! storage (src/vivante/ms_colour.rs, which takes the sizes and the RS words
//! from here), as Mesa's etnaviv keeps a multisampled resource.
//!
//! Three sources, each cited at the constant or function it supports:
//!
//! - yakogl's earlier window-only 4x path, and `src/vivante/shader.rs`
//!   `ps_input_count` / `ps_temps`;
//! - the measured arm 19 of docs/notes/gc-msaa-addresses.md ("The board A/B,
//!   run", 2026-10-15/16, `aed962e2`: case 16 passes only with bits 1 and 4
//!   together) and the register table of its section 2, read as
//!   docs/notes/gc-msaa-record.md describes;
//! - Mesa 26.2.1's etnaviv at tag `mesa-26.2.1`: `src/gallium/drivers/etnaviv/`
//!   (`etnaviv_translate.h`, `etnaviv_state.c`, `etnaviv_shader.c`,
//!   `etnaviv_emit.c`, `etnaviv_rs.c`, `etnaviv_resource.c`,
//!   `etnaviv_screen.c`, `etnaviv_internal.h`, `etnaviv_format.h`) and
//!   `src/etnaviv/hw/state_3d.xml.h` (the rnndb header the driver is built
//!   from). etnaviv is not in `third_party/mesa-26.2.1` (its UPSTREAM lists
//!   what was vendored); the copy read is the same tarball in the deps cache
//!   (`mesa-pan/mesa-26.2.1`), as gc-msaa-addresses.md section 2 did. Line
//!   numbers are those files'. MIT; read and transcribed.

use crate::backend::{GLES_SURF_RGB565, GLES_SURF_RGBA8888, GLES_SURF_SRGB8_A8, GLES_SURF_XRGB8888};
use crate::gl_consts::*;
use crate::gl_types::GLenum;

/// Samples of a 4x framebuffer object.
pub const SAMPLES_4X: u32 = 4;

/// The factor a 4x surface is scaled by on each axis: 4 samples are a 2x2
/// grid of pixels to the PE and the RS (`translate_samples_to_xyscale`,
/// etnaviv_translate.h:511-514; `ms_scale`, src/vivante/backend.rs:970-976).
/// 2x is `(2, 1)` in Mesa and does not work on a SMALL_MSAA core
/// (etnaviv_screen.c:463-465), which this is (gc-msaa-addresses.md section 2:
/// `REG_SmallMSAA` 1); the GL core never asks for it ((b)1).
pub const MS_SCALE: u32 = 2;

/// A supertile is 64x64 samples: a SUPER_TILED surface is padded to 64 on
/// both axes (etnaviv_resource.c:389-392).
pub const SUPERTILE: u32 = 64;

const fn align_up(v: u32, a: u32) -> u32 {
    (v + a - 1) & !(a - 1)
}

/// The row pitch in bytes of the 4x scratch of a target `w` pixels wide at
/// `bytes_per_pixel`: `2w` samples padded to a supertile (Mesa pads `width * msaa_xscale` to
/// `paddingX` 64, etnaviv_resource.c:327, :390). Measured: `PE_COLOR_STRIDE`
/// `0x200` for a 64x64 RGBA8 target (gc-msaa-addresses.md section 1).
pub const fn scratch_pitch(w: u32, bytes_per_pixel: u32) -> u32 {
    align_up(w * MS_SCALE, SUPERTILE) * bytes_per_pixel
}

/// The rows of the 4x scratch of a target `h` pixels high: `2h` samples
/// padded to a supertile (Mesa: `height * msaa_yscale` to `paddingY` 64, etnaviv_resource.c:328,
/// :391).
pub const fn scratch_rows(h: u32) -> u32 {
    align_up(h * MS_SCALE, SUPERTILE)
}

/// Bytes of the 4x scratch of a `w` x `h` target at `bytes_per_pixel`:
/// `scratch_pitch * scratch_rows`, the samples with the supertile padding,
/// what the storage of a 4x colour image takes (`ms_colour::layout_of`,
/// src/vivante/ms_colour.rs).
pub const fn scratch_bytes(w: u32, h: u32, bytes_per_pixel: u32) -> u32 {
    scratch_pitch(w, bytes_per_pixel) * scratch_rows(h)
}

/// Can the RS resolve a 4x target of this size? Every RS operation takes a
/// width that is a multiple of 16 (`ETNA_RS_WIDTH_MASK`,
/// etnaviv_internal.h:54-55; etnaviv aborts otherwise, etnaviv_rs.c:91) and a
/// tiled one a height that is a multiple of 4 (`ETNA_RS_HEIGHT_MASK`,
/// :56-57), both in **source samples** (etnaviv_rs.c:807-812): at 2x2 that is
/// a target width in multiples of 16 (the window of `2w` samples is then a
/// multiple of 32) and a target height in multiples of 4 (`2h` a multiple of
/// 8). Note (c3) "Tile and memory".
///
/// A size this refuses is still drawn 4x (item gc-msaa-pad): it is resolved
/// over [`rs_resolve_extent`], the target rounded up to that alignment, into
/// a padded linear temporary of [`resolve_pad_pitch`] x the padded rows, and
/// only the target's own `w` x `h` is then copied into its storage
/// ([`copy_resolved_rect`]). True here means the resolve may go straight into
/// the storage: the window is exactly the target.
pub const fn rs_resolvable(w: u32, h: u32) -> bool {
    w & 15 == 0 && h & 3 == 0
}

/// The RS's alignment of a 4x resolve in target pixels: 16 wide, 4 high
/// ([`rs_resolvable`]).
pub const RS_RESOLVE_ALIGN_W: u32 = 16;
pub const RS_RESOLVE_ALIGN_H: u32 = 4;

/// The rectangle, in target pixels, a 4x resolve of a `w` x `h` target
/// covers: the target rounded up to [`RS_RESOLVE_ALIGN_W`] x
/// [`RS_RESOLVE_ALIGN_H`]. Mesa does the same: when a blit covers the whole
/// level, `etna_try_rs_blit` rounds the window up to the RS alignment in
/// source samples (`align(width, w_align)`, `align(height, h_align)`,
/// etnaviv_rs.c:807-821). It may do that because every etnaviv resource is
/// padded that far (`padded_width`, `padded_height`, the checks at
/// :832-837), and it falls back to a draw otherwise (`goto manual`). Here the
/// 4x scratch is padded further ([`scratch_pitch`], [`scratch_rows`]: a
/// supertile, 32 pixels a side), so the padded window always reads inside it.
/// The GL core's storage is not padded, so for a size [`rs_resolvable`]
/// refuses the window is written into a padded temporary instead.
pub const fn rs_resolve_extent(w: u32, h: u32) -> (u32, u32) {
    (align_up(w, RS_RESOLVE_ALIGN_W), align_up(h, RS_RESOLVE_ALIGN_H))
}

/// The row pitch in bytes of the linear temporary a padded resolve of a
/// target `w` pixels wide writes: the padded width of [`rs_resolve_extent`]
/// at `bytes_per_pixel`. A multiple of 64 bytes at 4 bytes a pixel and of 32
/// at 2.
pub const fn resolve_pad_pitch(w: u32, bytes_per_pixel: u32) -> u32 {
    rs_resolve_extent(w, 1).0 * bytes_per_pixel
}

/// Bytes of the linear temporary of a padded resolve of a `w` x `h` target:
/// [`resolve_pad_pitch`] times the padded rows.
pub const fn resolve_pad_bytes(w: u32, h: u32, bytes_per_pixel: u32) -> u32 {
    resolve_pad_pitch(w, bytes_per_pixel) * rs_resolve_extent(w, h).1
}

/// Copy the `rows` x `row_bytes` rectangle at the start of `src` (rows
/// `src_pitch` apart) to the start of `dst` (rows `dst_stride` apart),
/// touching no other byte of `dst`: the step that moves a padded resolve's
/// target rectangle into the storage. Returns false, copying nothing, when
/// either slice is too short for the rectangle.
pub fn copy_resolved_rect(
    src: &[u8],
    src_pitch: usize,
    dst: &mut [u8],
    dst_stride: usize,
    row_bytes: usize,
    rows: usize,
) -> bool {
    if rows == 0 || row_bytes == 0 {
        return true;
    }
    let need = |pitch: usize| (rows - 1).checked_mul(pitch).and_then(|n| n.checked_add(row_bytes));
    match (need(src_pitch), need(dst_stride)) {
        (Some(s), Some(d)) if s <= src.len() && d <= dst.len() && row_bytes <= src_pitch.min(dst_stride) => {}
        _ => return false,
    }
    for y in 0..rows {
        let (from, to) = (y * src_pitch, y * dst_stride);
        dst[to..to + row_bytes].copy_from_slice(&src[from..from + row_bytes]);
    }
    true
}

/// The depth/stencil surface a 4x draw tests and writes: the target's extent
/// times [`MS_SCALE`] on both axes (`ds_w * ms`, `ds_h * ms`), the size the
/// GL core gives a multisampled depth or stencil image's own storage
/// (gl/framebuffer.rs `ms_depth_scale`, src/vivante/backend.rs
/// `owned_depth`), where `ds_w`/`ds_h` are
/// already the larger of the storage GL gave and the target. Note (c3)
/// "Depth" (`ds_w * 2`); whether the PE lays it out row-linear (measured
/// under SINGLE_BUFFER 1, 2026-09-30) or supertiled as Mesa's (E) is the
/// item's decision, not this function's.
pub const fn depth_extent_4x(ds_w: u32, ds_h: u32) -> (u32, u32) {
    (ds_w * MS_SCALE, ds_h * MS_SCALE)
}

/* ---- RS resolve format ------------------------------------------------- */

/// `RS_FORMAT_*` (state_3d.xml.h:76-87), the format field of `RS_CONFIG` on
/// both sides. The colour values equal `PE_FORMAT_*` (:88-94), which is why
/// `GC_RS_FORMAT_*` and `GC_PE_FORMAT_*` agree in src/vivante/regs.rs
/// (:1142-1145, :586-588).
pub const RS_FORMAT_A4R4G4B4: u32 = 0x01; // state_3d.xml.h:77
pub const RS_FORMAT_A1R5G5B5: u32 = 0x03; // state_3d.xml.h:79
pub const RS_FORMAT_R5G6B5: u32 = 0x04; // state_3d.xml.h:80
pub const RS_FORMAT_X8R8G8B8: u32 = 0x05; // state_3d.xml.h:81
pub const RS_FORMAT_A8R8G8B8: u32 = 0x06; // state_3d.xml.h:82
pub const RS_FORMAT_S8: u32 = 0x10; // state_3d.xml.h:84
pub const RS_FORMAT_D32: u32 = 0x17; // state_3d.xml.h:86
pub const RS_FORMAT_D16: u32 = 0x18; // state_3d.xml.h:87

/// The RS format of a 4x resolve of a renderbuffer of `internalformat`, or
/// `None` where the RS cannot resolve it: Mesa's `translate_rs_format`
/// (etnaviv_translate.h:279-310) for the pipe format a surface of that name
/// is drawn in. A downsampling RS takes only this table: the same-size
/// fallback `etna_compatible_rs_format` is allowed only when not downsampling
/// (etnaviv_rs.c:740-747), the source and destination format must be equal
/// (:728-738), and Mesa offers a format at 4x only when this table has it
/// (`gpu_supports_render_format`, etnaviv_screen.c:471-486).
///
/// - RGBA8, RGB8, R8, RG8: `A8R8G8B8` (the 8-bit group is stored RGBA8888,
///   src/gl/framebuffer.rs:776-789, which the PE writes as `A8R8G8B8` in
///   B,G,R,A order, src/vivante/backend.rs:333-350 — Mesa's `B8G8R8A8_UNORM`,
///   etnaviv_translate.h:306-309). The one 4x case, note (c3) "Formats";
///   measured as `RS_CONFIG` `0x6e6` in arm 19.
/// - SRGB8_ALPHA8: `A8R8G8B8`, Mesa's `B8G8R8A8_SRGB` row
///   (etnaviv_translate.h:307). The RS then averages the **encoded** bytes
///   ((f3): Mesa's shader resolve averages sampled values); whether that is
///   inside dEQP's tolerance is **board only**, and (f5) asks `gc-msaa-fbo`
///   to pin the choice in its host test before handing sRGB to the RS.
/// - RGB10_A2: `None`. No RS row (`R10G10B10A2` is absent from
///   etnaviv_translate.h:279-310); an `A8R8G8B8` RS of the packed word would
///   average its four 8-bit fields, wrong ((f3)). So a 4x RGB10_A2
///   renderbuffer is not that word: it is stored as RGBA8888
///   (`rgb10a2_renderbuffer_surface`, src/gl/framebuffer.rs), drawn with its
///   samples and resolved as that surface
///   ([`rs_resolve_format_of_surface`]), with 8 bits a colour.
/// - RGB565: `R5G6B5` (etnaviv_translate.h:300-301).
/// - RGBA4: `A4R4G4B4` (`B4G4R4A4_UNORM`, etnaviv_translate.h:294-295).
/// - RGB5_A1: `A1R5G5B5` (`B5G5R5A1_UNORM`, etnaviv_translate.h:298-299).
///   An `A4R4G4B4` RS would average four 4-bit fields over a 5/5/5/1 word.
///   The two 16-bit formats are stored RGBA8888 (src/gl/framebuffer.rs), so
///   with that storage the resolve is the surface's
///   ([`rs_resolve_format_of_surface`]); this row is the RS format of a true
///   16-bit RGB5_A1 surface (`PE_FORMAT_A1R5G5B5`, state_3d.xml.h:91).
/// - R16F, RGBA16F (and RG16F, RGB16F, stored RGBA16F): `None`. No RS row
///   has a float format, so Mesa offers none of them at 4x
///   (etnaviv_screen.c:479-486). A half float renderbuffer of 4 samples is
///   stored and drawn single-sampled (`rb_ms_colour_owned`,
///   src/gl/framebuffer.rs).
/// - The 32F formats and R11F_G11F_B10F: `None`, as above and (b)2.
/// - Depth and stencil: `D32`. This part keeps one D24S8 word a pixel for
///   every depth or stencil renderbuffer (src/vivante/owned.rs `depth_layout`), and
///   Mesa resolves `S8_UINT_Z24_UNORM` / `X8Z24_UNORM` as `RS_FORMAT_D32`
///   (etnaviv_translate.h:287-289), depth and stencil together ((f3), (f5));
///   the emulated 32F depth formats are stored D24S8 too
///   (`translate_emulated_format_z32f`, etnaviv_format.h:105-114, applied at
///   etnaviv_translate.h:281). `RS_FORMAT_D16` (Z16, :285-286) and `S8`
///   (:290-291) are not reached: the part has no separate 16-bit depth or
///   stencil plane. Which sample the RS keeps is **board only**.
/// - Integer formats and every other name: `None` ((b)2: ES 3.0 has no
///   multisample integer format).
pub const fn rs_resolve_format(internalformat: GLenum) -> Option<u32> {
    match internalformat {
        GL_RGBA8 | GL_RGB8 | GL_R8 | GL_RG8 => Some(RS_FORMAT_A8R8G8B8),
        GL_SRGB8_ALPHA8 => Some(RS_FORMAT_A8R8G8B8),
        GL_RGB565 => Some(RS_FORMAT_R5G6B5),
        GL_RGBA4 => Some(RS_FORMAT_A4R4G4B4),
        GL_RGB5_A1 => Some(RS_FORMAT_A1R5G5B5),
        GL_DEPTH_COMPONENT16
        | GL_DEPTH_COMPONENT24
        | GL_DEPTH_COMPONENT32F
        | GL_DEPTH24_STENCIL8
        | GL_DEPTH32F_STENCIL8
        | GL_STENCIL_INDEX8 => Some(RS_FORMAT_D32),
        _ => None,
    }
}

/// The RS format of a 4x resolve of a colour surface as the GL core stores it
/// (`GLES_SURF_*`, src/backend.rs:374-450), the surface the PE draws the
/// samples in and the resolve writes: what goes on both sides of `RS_CONFIG`
/// (etnaviv_rs.c:728-738). Keyed by surface alone: RGBA8888 and the sRGB
/// bytes `A8R8G8B8`, XRGB8888 `X8R8G8B8` (etnaviv_translate.h:302-305),
/// RGB565 `R5G6B5`; `None` for the 10/10/10/2 word, every float and integer
/// surface (as [`rs_resolve_format`]). A 2-byte surface is never
/// `A4R4G4B4` by its size alone.
pub const fn rs_resolve_format_of_surface(surf: u8) -> Option<u32> {
    match surf {
        GLES_SURF_RGBA8888 | GLES_SURF_SRGB8_A8 => Some(RS_FORMAT_A8R8G8B8),
        GLES_SURF_XRGB8888 => Some(RS_FORMAT_X8R8G8B8),
        GLES_SURF_RGB565 => Some(RS_FORMAT_R5G6B5),
        _ => None,
    }
}

/* ---- RS resolve words ---------------------------------------------------- */

/// `RS_CONFIG` field positions and bits (state_3d.xml.h:1351-1359, :1354-1356;
/// `rs_source_format`, `rs_dest_format`, `GC_RS_*`, src/vivante/regs.rs:
/// 1073-1085). The source format is bits 4:0 (shift 0, :1352), the
/// destination format bits 12:8.
const RS_CONFIG_DEST_FORMAT_SHIFT: u32 = 8; // state_3d.xml.h:1358
const RS_CONFIG_FORMAT_MASK: u32 = 0x1f; // state_3d.xml.h:1351, :1357
pub const RS_CONFIG_DOWNSAMPLE_X: u32 = 0x0000_0020; // state_3d.xml.h:1354
pub const RS_CONFIG_DOWNSAMPLE_Y: u32 = 0x0000_0040; // state_3d.xml.h:1355
pub const RS_CONFIG_SOURCE_TILED: u32 = 0x0000_0080; // state_3d.xml.h:1356

/// `RS_SOURCE_STRIDE` bits of a supertiled source on this
/// CACHE128B256BPERLINE core, with no tile status (TS mode 0)
/// (etnaviv_rs.c:104-110; state_3d.xml.h:1373, :1375; src/vivante/regs.rs:
/// 1091-1093).
pub const RS_SOURCE_STRIDE_SUPER_TILED_NEW: u32 = 0x0800_0000; // state_3d.xml.h:1373
pub const RS_SOURCE_STRIDE_TILING: u32 = 0x8000_0000; // state_3d.xml.h:1375
/// A tiled source's stride is given times four (`source_stride_shift`,
/// etnaviv_rs.c:104; the record: `stride << 2`, gc-msaa-addresses.md
/// section 2).
const RS_SOURCE_STRIDE_TILED_SHIFT: u32 = 2;

/// The `RS_CONFIG` word of the 2x2 resolve of a supertiled scratch into the
/// linear storage, both sides `fmt`: `SOURCE_FORMAT | DEST_FORMAT |
/// SOURCE_TILED | DOWNSAMPLE_X | DOWNSAMPLE_Y` (etnaviv_rs.c:95-102, the
/// downsample bits set when the source has more samples, :697-707).
/// Measured `0x000006e6` for `A8R8G8B8`
/// (gc-msaa-addresses.md section 2, "same? yes").
pub const fn rs_config_resolve(fmt: u32) -> u32 {
    (fmt & RS_CONFIG_FORMAT_MASK)
        | ((fmt & RS_CONFIG_FORMAT_MASK) << RS_CONFIG_DEST_FORMAT_SHIFT)
        | RS_CONFIG_SOURCE_TILED
        | RS_CONFIG_DOWNSAMPLE_X
        | RS_CONFIG_DOWNSAMPLE_Y
}

/// The `RS_SOURCE_STRIDE` word of the resolve: the scratch's
/// [`scratch_pitch`] times four with `TILING` and `SUPER_TILED_NEW`, TS mode
/// 0 (etnaviv_rs.c:104-110). Measured `0x88000800` for the 512-byte pitch (gc-msaa-addresses.md section 2).
pub const fn rs_source_stride_resolve(scratch_pitch: u32) -> u32 {
    (scratch_pitch << RS_SOURCE_STRIDE_TILED_SHIFT) | RS_SOURCE_STRIDE_TILING | RS_SOURCE_STRIDE_SUPER_TILED_NEW
}

/// The `RS_WINDOW_SIZE` word of the resolve of a `w` x `h` target: the
/// window is in **source samples**, `2w` x `2h` (etnaviv_rs.c:807-810;
/// width bits 15:0, height 31:16, state_3d.xml.h:1388-1393). Measured
/// `0x00800080` for 64x64 (gc-msaa-addresses.md section 2).
pub const fn rs_window_resolve(w: u32, h: u32) -> u32 {
    ((w * MS_SCALE) & 0xffff) | (((h * MS_SCALE) & 0xffff) << 16)
}

/* ---- the arm-19 state ---------------------------------------------------- */

/// A 4x draw gives the fragment stage one more input and one more temporary
/// than the program's: "MSAA adds another input" / "another temp",
/// `PS_INPUT_COUNT_MSAA` and `PS_TEMP_REGISTER_CONTROL_MSAA`
/// (etnaviv_shader.c:233-241), chosen whenever `msaa_mode`
/// (etnaviv_emit.c:466-473). Today's `ms_extra`, src/vivante/shader.rs:
/// 364-367 and :390 (bit 1 of `gc_debug_msaa`); (A) of gc-msaa-addresses.md
/// section 3, in the passing arm 19.
pub const PS_4X_EXTRA_INPUTS: u32 = 1;
pub const PS_4X_EXTRA_TEMPS: u32 = 1;

/// `PS_INPUT_COUNT.COUNT` is bits 4:0 (state_3d.xml.h:635-637;
/// `ps_input_count_count`, src/vivante/regs.rs:357-359).
const PS_INPUT_COUNT_COUNT_MASK: u32 = 0x1f;
/// `PS_TEMP_REGISTER_CONTROL.NUM_TEMPS` is bits 5:0 (state_3d.xml.h:644-646;
/// `temp_register_num`, src/vivante/regs.rs:224-226).
const PS_TEMP_REGISTER_CONTROL_NUM_TEMPS_MASK: u32 = 0x3f;

/// The `COUNT` field of `PS_INPUT_COUNT` for a 4x draw of a program with
/// `varyings` inputs: the varyings, the position and the extra one,
/// `num_varyings + 2` (etnaviv_shader.c:236-238), against `+ 1` single-sampled
/// (:228-230). The caller ORs its `UNK8` field in as today
/// (src/vivante/shader.rs:388-391). Masked as the hardware masks it; the
/// caller's temp-limit check (`check_temp_limits`, src/vivante/shader.rs:368)
/// refuses a count that would wrap.
pub const fn ps_input_count_4x(varyings: u32) -> u32 {
    (varyings + 1 + PS_4X_EXTRA_INPUTS) & PS_INPUT_COUNT_COUNT_MASK
}

/// The `NUM_TEMPS` field of `PS_TEMP_REGISTER_CONTROL` for a 4x draw of a
/// program with `temps` temporaries and `varyings` inputs:
/// `MAX2(num_temps + 1, num_varyings + 2)` (etnaviv_shader.c:240-241;
/// `fs_temps`, src/vivante/shader.rs:367). Masked as [`ps_input_count_4x`].
pub const fn ps_temps_4x(temps: u32, varyings: u32) -> u32 {
    let a = temps + PS_4X_EXTRA_TEMPS;
    let b = varyings + 1 + PS_4X_EXTRA_INPUTS;
    (if a > b { a } else { b }) & PS_TEMP_REGISTER_CONTROL_NUM_TEMPS_MASK
}

/// `PE_LOGIC_OP.UNK24` is bits 26:24 (state_3d.xml.h:1144-1146; bit 27 is its
/// write mask, :1147, left clear as today: `pe_logic_op_unk24`,
/// src/vivante/regs.rs:553-557).
const PE_LOGIC_OP_UNK24_SHIFT: u32 = 24;
const PE_LOGIC_OP_UNK24_MASK: u32 = 0x0700_0000; // state_3d.xml.h:1144
/// `PE_LOGIC_OP.SINGLE_BUFFER` is bits 9:8 (state_3d.xml.h:1135-1137;
/// `pe_logic_op_single_buffer`, src/vivante/regs.rs:550-552).
const PE_LOGIC_OP_SINGLE_BUFFER_SHIFT: u32 = 8;
const PE_LOGIC_OP_SINGLE_BUFFER_MASK: u32 = 0x0000_0300; // state_3d.xml.h:1135

/// `UNK24 = 5` for a 4x target on a SMALL_MSAA core (etnaviv_state.c:524-525;
/// the feature: gc-msaa-addresses.md section 2, `REG_SmallMSAA` 1). Unnamed
/// by Mesa. Every 4x draw takes it (`msaa_extras`, src/vivante/backend.rs);
/// (C) of gc-msaa-addresses.md, in the passing arm 19.
pub const PE_LOGIC_OP_UNK24_4X: u32 = 5 << PE_LOGIC_OP_UNK24_SHIFT;

/// `SINGLE_BUFFER` of a 4x draw into the supertiled scratch: Mesa's value for
/// a target that is not linear on a SINGLE_BUFFER core, 3 at 16 bits a pixel
/// or less, else 2 (etnaviv_state.c:534-539, `target_16bpp` from the colour
/// block size :266-267 or a 16-bit depth :423-424; the feature:
/// `REG_PEEnhancements3` 1, `etna_hwdb.c:84`; `single_buffer`,
/// src/vivante/backend.rs). **2 is measured** (arm 19,
/// 32-bit target: (B) of gc-msaa-addresses.md); 3 is Mesa's rule for a
/// 16-bit one, not run on a board. The single-sampled value is 1, the linear
/// surface's (:2031-2033), which [`PE_LOGIC_OP_4X_MASK`] clears first.
pub const fn pe_logic_op_single_buffer_4x(bytes_per_pixel: u32) -> u32 {
    (if bytes_per_pixel <= 2 { 3 } else { 2 }) << PE_LOGIC_OP_SINGLE_BUFFER_SHIFT
}

/// The bits a 4x draw ORs into `PE_LOGIC_OP` over `BASE | op | sRGB`
/// (src/vivante/backend.rs:2035-2042): [`PE_LOGIC_OP_UNK24_4X`] and
/// [`pe_logic_op_single_buffer_4x`], after clearing [`PE_LOGIC_OP_4X_MASK`].
/// Arm 19 is bit 1 (UNK24, with the PS extras) and bit 4 (SINGLE_BUFFER 2)
/// together; neither alone writes the whole scratch (gc-msaa-addresses.md
/// "The board A/B, run": arm 3 half the chunks, arm 17 none, arm 19 passes).
pub const fn pe_logic_op_4x(bytes_per_pixel: u32) -> u32 {
    PE_LOGIC_OP_UNK24_4X | pe_logic_op_single_buffer_4x(bytes_per_pixel)
}

/// The `PE_LOGIC_OP` fields [`pe_logic_op_4x`] sets: clear them from the
/// single-sampled word before ORing (the single-sampled word has
/// `SINGLE_BUFFER` 1 and `UNK24` 0).
pub const PE_LOGIC_OP_4X_MASK: u32 = PE_LOGIC_OP_UNK24_MASK | PE_LOGIC_OP_SINGLE_BUFFER_MASK;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::*;

    /// The scratch geometry computed by hand: `align_up(w * 2, 64) * bpp`
    /// by `align_up(h * 2, 64)`.
    #[test]
    fn scratch_geometry_by_hand() {
        // 64x64 RGBA8 (case 16): 128 samples a row, 512-byte rows, 128 rows,
        // 64 KiB: the record's PE_COLOR_STRIDE 0x200 and 65536-byte probe
        // (gc-msaa-addresses.md section 1).
        assert_eq!(scratch_pitch(64, 4), 0x200);
        assert_eq!(scratch_rows(64), 128);
        assert_eq!(scratch_bytes(64, 64, 4), 65536);
        // 100x50 RGB565: 200 samples padded to 256, times 2 bytes; 100 rows
        // padded to 128.
        assert_eq!(scratch_pitch(100, 2), 256 * 2);
        assert_eq!(scratch_rows(50), 128);
        assert_eq!(scratch_bytes(100, 50, 2), 512 * 128);
        // 128x128 RGBA8, dEQP's fbo.msaa size: 256 x 256 samples.
        assert_eq!(scratch_bytes(128, 128, 4), 256 * 4 * 256);
        // 1x1 RGBA8: one supertile.
        assert_eq!(scratch_bytes(1, 1, 4), 64 * 4 * 64);
        // 33x65 RGBA16F: 66 samples padded to 128, 130 rows padded to 192.
        assert_eq!(scratch_pitch(33, 8), 128 * 8);
        assert_eq!(scratch_rows(65), 192);
        assert_eq!(scratch_bytes(33, 65, 8), 1024 * 192);
    }

    /// Mesa's masks in
    /// source samples (etnaviv_internal.h:55, :57; etnaviv_rs.c:807-812).
    #[test]
    fn resolvable_sizes() {
        for (w, h) in [(16, 4), (64, 64), (128, 128), (256, 256), (2048, 2048), (112, 36)] {
            assert!(rs_resolvable(w, h), "{w}x{h}");
            assert_eq!((w * MS_SCALE) % 16, 0);
            assert_eq!((h * MS_SCALE) % 4, 0);
        }
        for (w, h) in [(8, 4), (17, 4), (16, 2), (16, 3), (127, 127), (100, 50), (0, 0)] {
            assert_eq!(rs_resolvable(w, h), w & 15 == 0 && h & 3 == 0, "{w}x{h}");
        }
        assert!(!rs_resolvable(100, 50) && !rs_resolvable(127, 4) && !rs_resolvable(16, 6));
        assert!(rs_resolvable(0, 0), "an empty target is the caller's refusal, not the RS's");
    }

    /// The padded resolve of any size (gc-msaa-pad): the window is aligned
    /// for the RS, covers the target, and reads inside the 4x scratch.
    #[test]
    fn padded_resolve_extent_fits_the_scratch() {
        assert_eq!(rs_resolve_extent(119, 131), (128, 132));
        assert_eq!(rs_resolve_extent(40, 40), (48, 40));
        assert_eq!(rs_resolve_extent(1, 1), (16, 4));
        assert_eq!(rs_resolve_extent(64, 64), (64, 64));
        assert_eq!(resolve_pad_pitch(119, 4), 512);
        assert_eq!(resolve_pad_bytes(119, 131, 4), 512 * 132);
        assert_eq!(resolve_pad_bytes(40, 40, 2), 96 * 40);
        for w in 1..=300 {
            for h in [1, 2, 3, 4, 5, 39, 40, 131, 257] {
                let (ew, eh) = rs_resolve_extent(w, h);
                assert!(ew >= w && eh >= h, "{w}x{h}");
                assert_eq!(((ew * MS_SCALE) % 32, (eh * MS_SCALE) % 8), (0, 0), "{w}x{h}");
                assert!(rs_resolvable(ew, eh), "{w}x{h}");
                assert_eq!(rs_resolvable(w, h), (ew, eh) == (w, h), "{w}x{h}");
                for bpp in [2, 4] {
                    assert!(ew * MS_SCALE * bpp <= scratch_pitch(w, bpp), "{w}x{h}x{bpp}");
                    assert!(eh * MS_SCALE <= scratch_rows(h), "{w}x{h}");
                }
            }
        }
        assert_eq!(rs_window_resolve(128, 132), 0x0108_0100, "119x131: 256 x 264 samples");
    }

    /// The rectangle copy writes exactly `rows` x `row_bytes` and refuses
    /// slices too short for it.
    #[test]
    fn copy_resolved_rect_touches_only_the_rectangle() {
        let src: Vec<u8> = (0..16 * 4).map(|i| i as u8).collect();
        let mut dst = vec![0xa5u8; 6 * 3 + 2];
        assert!(copy_resolved_rect(&src, 16, &mut dst, 6, 5, 3));
        for y in 0..3 {
            assert_eq!(&dst[y * 6..y * 6 + 5], &src[y * 16..y * 16 + 5]);
            assert_eq!(dst[y * 6 + 5], 0xa5, "row {y}'s pitch padding");
        }
        assert_eq!(&dst[18..], [0xa5, 0xa5], "past the last row");
        let mut short = vec![0u8; 6 * 2 + 4];
        assert!(!copy_resolved_rect(&src, 16, &mut short, 6, 5, 3));
        assert!(short.iter().all(|&b| b == 0));
        assert!(!copy_resolved_rect(&src, 4, &mut dst, 6, 5, 2), "a row wider than its pitch");
        assert!(copy_resolved_rect(&src, 16, &mut dst, 6, 0, 3));
    }

    /// The depth surface of a 4x draw is twice the target on both axes
    /// (src/vivante/backend.rs:3387-3388).
    #[test]
    fn depth_extent_doubles() {
        assert_eq!(depth_extent_4x(64, 64), (128, 128));
        assert_eq!(depth_extent_4x(100, 50), (200, 100));
        assert_eq!(depth_extent_4x(1, 1), (2, 2));
    }

    /// `RS_FORMAT_*` pin state_3d.xml.h:76-87, and equal the PE's colour
    /// values (state_3d.xml.h:88-94; src/vivante/regs.rs:586-588,
    /// :1142-1145).
    #[test]
    fn rs_format_values_pin_the_rnndb_header() {
        assert_eq!(RS_FORMAT_A4R4G4B4, 1);
        assert_eq!(RS_FORMAT_A1R5G5B5, 3);
        assert_eq!(RS_FORMAT_R5G6B5, 4);
        assert_eq!(RS_FORMAT_X8R8G8B8, 5);
        assert_eq!(RS_FORMAT_A8R8G8B8, 6);
        assert_eq!(RS_FORMAT_S8, 0x10);
        assert_eq!(RS_FORMAT_D32, 0x17);
        assert_eq!(RS_FORMAT_D16, 0x18);
    }

    /// Mesa's `translate_rs_format` rows (etnaviv_translate.h:279-310) per
    /// renderbuffer internalformat of note (b)2.
    #[test]
    fn resolve_format_per_internalformat() {
        for f in [GL_RGBA8, GL_RGB8, GL_R8, GL_RG8] {
            assert_eq!(rs_resolve_format(f), Some(RS_FORMAT_A8R8G8B8), "0x{f:x}: the RGBA8 group");
        }
        // B8G8R8A8_SRGB is in the table (:307); the averaging space is board only.
        assert_eq!(rs_resolve_format(GL_SRGB8_ALPHA8), Some(RS_FORMAT_A8R8G8B8));
        assert_eq!(rs_resolve_format(GL_RGB10_A2), None, "no R10G10B10A2 row; A8R8G8B8 would average the fields");
        assert_eq!(rs_resolve_format(GL_RGB565), Some(RS_FORMAT_R5G6B5), ":300-301");
        assert_eq!(rs_resolve_format(GL_RGBA4), Some(RS_FORMAT_A4R4G4B4), ":294-295");
        assert_eq!(rs_resolve_format(GL_RGB5_A1), Some(RS_FORMAT_A1R5G5B5), ":298-299");
        for f in [GL_R16F, GL_RG16F, GL_RGB16F, GL_RGBA16F, GL_R32F, GL_RG32F, GL_RGBA32F, GL_R11F_G11F_B10F] {
            assert_eq!(rs_resolve_format(f), None, "0x{f:x}: no float row; a single-sample float row");
        }
        for f in [
            GL_DEPTH_COMPONENT16,
            GL_DEPTH_COMPONENT24,
            GL_DEPTH_COMPONENT32F,
            GL_DEPTH24_STENCIL8,
            GL_DEPTH32F_STENCIL8,
            GL_STENCIL_INDEX8,
        ] {
            assert_eq!(rs_resolve_format(f), Some(RS_FORMAT_D32), "0x{f:x}: one D24S8 word, RS D32 (:287-289)");
        }
        for f in [GL_RGBA8I, GL_RGBA8UI, GL_R32UI, GL_RGB10_A2UI, GL_RGBA, GL_RGB, GL_RGBA16I] {
            assert_eq!(rs_resolve_format(f), None, "0x{f:x}: integer or unsized");
        }
    }

    /// Why RGB5_A1 is `A1R5G5B5` and not the `A4R4G4B4` that the earlier
    /// window path gave every 2-byte surface but RGB565: the RS reads and writes the one format on
    /// both sides (etnaviv_rs.c:728-738) and averages its fields, so a
    /// 5/5/5/1 word read as 4/4/4/4 averages bits of one channel into another
    /// (and the alpha bit into blue); Mesa names the 5551 row `A1R5G5B5`
    /// (etnaviv_translate.h:298-299) and the 4444 row `A4R4G4B4`
    /// (:294-295), two values (3 and 1, state_3d.xml.h:79, :77). RGB565 keeps
    /// its `R5G6B5`. That path's choice is reproduced here so the difference
    /// is pinned.
    #[test]
    fn rgb5_a1_is_not_todays_a4r4g4b4() {
        // The earlier window path's choice.
        fn todays_ms_rs_format(surf_format: u8, bpp: u32) -> u32 {
            match (surf_format, bpp) {
                (GLES_SURF_RGB565, _) => RS_FORMAT_R5G6B5,
                (_, 2) => RS_FORMAT_A4R4G4B4,
                _ => RS_FORMAT_A8R8G8B8,
            }
        }
        // A 16-bit surface that is not RGB565 is A4R4G4B4 today, whatever it
        // holds: for a 5/5/5/1 word that is the wrong field layout.
        let todays_16bit = todays_ms_rs_format(GLES_SURF_RGBA8888 + 100, 2);
        assert_eq!(todays_16bit, RS_FORMAT_A4R4G4B4);
        assert_ne!(rs_resolve_format(GL_RGB5_A1), Some(todays_16bit), "RGB5_A1 is A1R5G5B5, not A4R4G4B4");
        assert_eq!(rs_resolve_format(GL_RGB5_A1), Some(RS_FORMAT_A1R5G5B5));
        assert_eq!(rs_resolve_format(GL_RGBA4), Some(todays_16bit), "RGBA4 is the one 4/4/4/4 format");
        // The 5551 and 4444 layouts share no field boundary but the top: an
        // A4R4G4B4 average of two A1R5G5B5 words mixes red's low bit into
        // green's field and the alpha bit into blue's.
        let fields_5551 = [(15, 1), (10, 5), (5, 5), (0, 5)];
        let fields_4444 = [(12, 4), (8, 4), (4, 4), (0, 4)];
        let starts = |f: [(u32, u32); 4]| f.iter().map(|(s, _)| *s).collect::<Vec<_>>();
        assert_ne!(starts(fields_5551), starts(fields_4444));
        assert_eq!(fields_5551.iter().map(|(_, n)| n).sum::<u32>(), 16);
        assert_eq!(fields_4444.iter().map(|(_, n)| n).sum::<u32>(), 16);
        // RGB565 agrees with today.
        assert_eq!(rs_resolve_format(GL_RGB565), Some(todays_ms_rs_format(GLES_SURF_RGB565, 2)));
        // The RGBA8 group agrees with today's 4-byte row.
        assert_eq!(rs_resolve_format(GL_RGBA8), Some(todays_ms_rs_format(GLES_SURF_RGBA8888, 4)));
    }

    /// The surface-keyed table: what `rb.mem` holds today for each name
    /// (src/gl/framebuffer.rs:776-789), and where it differs from the
    /// internalformat table (RGBA4 and RGB5_A1 stored RGBA8888).
    #[test]
    fn resolve_format_per_stored_surface() {
        assert_eq!(rs_resolve_format_of_surface(GLES_SURF_RGBA8888), Some(RS_FORMAT_A8R8G8B8));
        assert_eq!(rs_resolve_format_of_surface(GLES_SURF_SRGB8_A8), Some(RS_FORMAT_A8R8G8B8));
        assert_eq!(rs_resolve_format_of_surface(GLES_SURF_XRGB8888), Some(RS_FORMAT_X8R8G8B8));
        assert_eq!(rs_resolve_format_of_surface(GLES_SURF_RGB565), Some(RS_FORMAT_R5G6B5));
        for s in [GLES_SURF_RGB10_A2, GLES_SURF_R16F, GLES_SURF_RGBA16F, GLES_SURF_R32F, GLES_SURF_RG32F] {
            assert_eq!(rs_resolve_format_of_surface(s), None, "surface {s}");
        }
        for s in GLES_SURF_INT_FIRST..=GLES_SURF_INT_LAST {
            assert_eq!(rs_resolve_format_of_surface(s), None, "integer surface {s}");
        }
        // The two tables agree where the stored surface is the format's own.
        assert_eq!(rs_resolve_format(GL_RGBA8), rs_resolve_format_of_surface(GLES_SURF_RGBA8888));
        assert_eq!(rs_resolve_format(GL_RGB565), rs_resolve_format_of_surface(GLES_SURF_RGB565));
        // Stored RGBA8888, RGBA4 and RGB5_A1 resolve as the surface, not as
        // their 16-bit rows: the item uses the surface table for RS_CONFIG.
        assert_ne!(rs_resolve_format(GL_RGBA4), rs_resolve_format_of_surface(GLES_SURF_RGBA8888));
        assert_ne!(rs_resolve_format(GL_RGB5_A1), rs_resolve_format_of_surface(GLES_SURF_RGBA8888));
        // A 16-bit float surface is never A4R4G4B4 by its size (today's row).
        assert_eq!(gles_surf_bytes_per_pixel(GLES_SURF_R16F), 2);
        assert_ne!(rs_resolve_format_of_surface(GLES_SURF_R16F), Some(RS_FORMAT_A4R4G4B4));
    }

    /// The resolve words equal the arm-19 record's (gc-msaa-addresses.md
    /// section 2: RS_CONFIG 0x6e6, RS_SOURCE_STRIDE 0x88000800, RS_WINDOW_SIZE
    /// 0x00800080 for the 64x64 RGBA8 target).
    #[test]
    fn resolve_words_pin_the_record() {
        assert_eq!(rs_config_resolve(RS_FORMAT_A8R8G8B8), 0x0000_06e6);
        assert_eq!(rs_source_stride_resolve(scratch_pitch(64, 4)), 0x8800_0800);
        assert_eq!(rs_window_resolve(64, 64), 0x0080_0080);
        // The fields: format on both sides, tiled source, both downsample bits.
        let c = rs_config_resolve(RS_FORMAT_R5G6B5);
        assert_eq!(c & 0x1f, RS_FORMAT_R5G6B5);
        assert_eq!((c >> 8) & 0x1f, RS_FORMAT_R5G6B5);
        assert_eq!(c & (RS_CONFIG_SOURCE_TILED | RS_CONFIG_DOWNSAMPLE_X | RS_CONFIG_DOWNSAMPLE_Y), 0xe0);
        assert_eq!(c, 0x0000_04e4);
        // 128x128: 256-sample window, 1024-byte pitch.
        assert_eq!(rs_window_resolve(128, 128), 0x0100_0100);
        assert_eq!(rs_source_stride_resolve(scratch_pitch(128, 4)), (1024 << 2) | 0x8800_0000);
    }

    /// The PS counts: `num_varyings + 2` and `MAX2(num_temps + 1,
    /// num_varyings + 2)` (etnaviv_shader.c:236-241), one more than the
    /// single-sampled `+ 1` / `MAX2(num_temps, num_varyings + 1)`
    /// (:228-231), as the host test of bit 1 pins ("one more fragment
    /// input", src/vivante/backend_tests.rs:4641).
    #[test]
    fn ps_counts_add_one() {
        assert_eq!(PS_4X_EXTRA_INPUTS, 1);
        assert_eq!(PS_4X_EXTRA_TEMPS, 1);
        for varyings in 0..8 {
            let single = varyings + 1;
            assert_eq!(ps_input_count_4x(varyings), single + 1);
            for temps in 0..12 {
                let single_temps = temps.max(varyings + 1);
                assert_eq!(ps_temps_4x(temps, varyings), (temps + 1).max(varyings + 2));
                assert!(ps_temps_4x(temps, varyings) > single_temps);
            }
        }
        // src/vivante/shader.rs:367 with ms_extra 1: a program of 3 temps and
        // 1 varying wants max(4, 3) = 4 temporaries; of 1 temp and 1 varying,
        // max(2, 3) = 3.
        assert_eq!(ps_temps_4x(3, 1), 4);
        assert_eq!(ps_temps_4x(1, 1), 3);
        // Field widths (state_3d.xml.h:635, :644).
        assert_eq!(ps_input_count_4x(0x1f), 1);
        assert_eq!(ps_temps_4x(0x3f, 0), 0);
    }

    /// `PE_LOGIC_OP`: UNK24 5 in bits 26:24 and SINGLE_BUFFER 2 in bits 9:8
    /// for a 32-bit target, the measured arm 19 (gc-msaa-addresses.md); 3
    /// for a 16-bit one is Mesa's (etnaviv_state.c:539), unmeasured. The bit
    /// positions are `pe_logic_op_unk24` / `pe_logic_op_single_buffer`
    /// (src/vivante/regs.rs:550-557), read back as the host tests do
    /// (`>> 24 & 7`, `>> 8 & 3`: src/vivante/backend_tests.rs:4627, :1431).
    #[test]
    fn pe_logic_op_words_pin_arm_19() {
        assert_eq!(PE_LOGIC_OP_UNK24_4X, 0x0500_0000);
        assert_eq!((PE_LOGIC_OP_UNK24_4X >> 24) & 0x7, 5);
        for bpp in [4, 8] {
            let w = pe_logic_op_4x(bpp);
            assert_eq!((w >> 8) & 0x3, 2, "{bpp} bytes: SINGLE_BUFFER 2, measured");
            assert_eq!((w >> 24) & 0x7, 5);
            assert_eq!(w, 0x0500_0200);
        }
        for bpp in [1, 2] {
            let w = pe_logic_op_4x(bpp);
            assert_eq!((w >> 8) & 0x3, 3, "{bpp} bytes: SINGLE_BUFFER 3, Mesa's, not run");
            assert_eq!(w, 0x0500_0300);
        }
        // Only the two fields are touched: the mask covers them and nothing
        // else, and the write-mask bit 27 stays clear.
        assert_eq!(PE_LOGIC_OP_4X_MASK, 0x0700_0300);
        for bpp in [1, 2, 4, 8] {
            assert_eq!(pe_logic_op_4x(bpp) & !PE_LOGIC_OP_4X_MASK, 0);
            assert_eq!(pe_logic_op_4x(bpp) & 0x0800_0000, 0);
        }
        // Over today's single-sampled word (BASE | COPY | SINGLE_BUFFER 1,
        // src/vivante/backend.rs:2035-2039): clear the mask, OR the bits.
        let base = 0x000e_4000 | 0xc;
        let single = base | (1 << 8);
        let four = (single & !PE_LOGIC_OP_4X_MASK) | pe_logic_op_4x(4);
        assert_eq!(four, base | 0x0500_0200);
        assert_eq!((four >> 8) & 3, 2);
    }
}
