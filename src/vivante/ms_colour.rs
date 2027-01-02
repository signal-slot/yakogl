// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! 4x colour held in the image's own storage (issue #24): where its samples
//! lie, and the resolve engine (RS) words that average them. Pure functions.
//! The back end draws one or several such targets in place (`backend.rs`
//! `ms_in_place`), and a 4x surface's samples with the resolve into its rows
//! (`backend.rs` `MsSurface`). The GL core allocates every 4x colour
//! renderbuffer that [`layout_of`] answers for this way (gl/framebuffer.rs
//! `rb_ms_colour_samples`), and the samples of every 4x default surface
//! (gl/framebuffer.rs `WINDOW_SAMPLES`).
//!
//! Mesa's etnaviv keeps a multisampled renderbuffer as one resource that
//! holds every sample, with no second copy. This is that resource for 4
//! samples on the GC7000UL (Mesa 26.2.1, `src/gallium/drivers/etnaviv/`):
//!
//! - 4 samples are 2 x 2 texels a pixel (`translate_samples_to_xyscale`,
//!   etnaviv_translate.h:497-525): pixel (x, y) owns the block at (2x, 2y),
//!   [`sample_origin`];
//! - one SUPER_TILED level of one layer, `align(2w, 64)` x `align(2h, 64)`
//!   texels, the pitch the padded width in bytes (`setup_miptree`,
//!   etnaviv_resource.c:311-346; the padding :389-392). The formulas are
//!   `scratch_pitch`, `scratch_rows` and `scratch_bytes` of
//!   [`crate::msaa_hw::gc`], named for the 4x scratch that is gone; they now
//!   size this storage ([`Layout`]);
//! - the RS averages each 2 x 2 block into one pixel of a linear or a 4x4
//!   TILED destination (`etna_try_rs_blit`, etnaviv_rs.c:659-675, :759-837),
//!   [`window`] and [`resolve_words`]. A blit whose window is its rectangle
//!   is written straight into a TILED destination ([`direct_window`],
//!   `backend.rs` `resolve_direct`); every other blit into a temporary.
//!
//! **The CPU never reads this storage.** The order of the texels inside a
//! colour super-tile is not measured on this part ([`super::layout`]), and
//! the measured depth order says nothing about colour. So there is no texel
//! address here: a resolve starts at the corner of a super-tile, whose
//! address does not depend on that order.

use super::layout::{self, SUPER_TILE};
use super::owned::SUPER_BASE_ALIGN;
use super::regs::GC_RS_DEST_TILED;
use crate::backend::{GLES_SURF_RGBA8888, GLES_SURF_SRGB8_A8, GLES_SURF_XRGB8888};
use crate::msaa_hw::gc as hw;

/// Bytes a sample takes: only 32-bit formats are held here ([`layout_of`]).
pub const BPP: u32 = 4;

/// The alignment of the storage's base: a page, as for every SUPER_TILED
/// surface this back end owns.
pub const BASE_ALIGN: u32 = SUPER_BASE_ALIGN;

/// The pixels of one super-tile on each axis: the step of a resolve
/// window's origin. Mesa refuses a super-tiled source whose corner is not a
/// super-tile's (`etna_get_rs_alignment_mask`, etnaviv_rs.c:659-675).
pub const WINDOW_ORIGIN: u32 = SUPER_TILE / hw::MS_SCALE;

/// The largest value of `RS_SOURCE_STRIDE.STRIDE` and
/// `RS_DEST_STRIDE.STRIDE`, bits 17:0 (state_3d.xml.h:1367, :1380).
pub const RS_STRIDE_MAX: u32 = 0x3_ffff;

/// The largest width and height `RS_WINDOW_SIZE` holds, 16 bits each
/// (state_3d.xml.h:1388-1393).
pub const RS_WINDOW_MAX: u32 = 0xffff;

/// A tiled side's stride is written times four (etnaviv_rs.c:76-78).
const TILED_STRIDE_SHIFT: u32 = 2;

/// The RS destination alignment: `ETNA_PE_ALIGNMENT` (etnaviv_internal.h:59),
/// which every surface and level starts on.
pub const DEST_ALIGN: u32 = 64;

/// The storage of a 4x colour image: one SUPER_TILED level, one layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// The image's size in pixels.
    pub width: u32,
    pub height: u32,
    /// Its `GLES_SURF_*` format.
    pub format: u8,
    /// The level's size in texels (samples): multiples of 64.
    pub padded_width: u32,
    pub padded_height: u32,
    /// Bytes of one padded row of texels: the PE's stride. The RS takes it
    /// times four ([`resolve_words`]).
    pub pitch: u32,
    /// Bytes the storage takes.
    pub bytes: u32,
    /// The alignment of its base, [`BASE_ALIGN`].
    pub align: u32,
}

/// The layout of a 4x colour image of `width` x `height` pixels whose surface
/// format is `format` (`GLES_SURF_*`). `None` when the samples cannot be kept
/// this way:
///
/// - a format other than RGBA8888, the sRGB bytes and XRGB8888, which is a 4x
///   window's format (its X byte is undefined after a resolve). The RS
///   averages no float format (RGBA16F, R16F); 4x RGB565 and RGB10_A2
///   renderbuffers are stored as RGBA8888 and ask with that. A surface of
///   RGB565 is refused: no EGL config offers it with 4 samples;
/// - an empty image, or one so large that its stride or its whole window
///   does not fit the RS registers.
pub const fn layout_of(width: u32, height: u32, format: u8) -> Option<Layout> {
    if !matches!(format, GLES_SURF_RGBA8888 | GLES_SURF_SRGB8_A8 | GLES_SURF_XRGB8888) || width == 0 || height == 0 {
        return None;
    }
    /* before the products below, which are 32-bit */
    if width > RS_WINDOW_MAX / hw::MS_SCALE || height > RS_WINDOW_MAX / hw::MS_SCALE {
        return None;
    }
    let (pitch, rows) = (hw::scratch_pitch(width, BPP), hw::scratch_rows(height));
    if pitch > RS_STRIDE_MAX >> TILED_STRIDE_SHIFT || rows > RS_WINDOW_MAX || pitch.checked_mul(rows).is_none() {
        return None;
    }
    Some(Layout {
        width,
        height,
        format,
        padded_width: pitch / BPP,
        padded_height: rows,
        pitch,
        bytes: hw::scratch_bytes(width, height, BPP),
        align: BASE_ALIGN,
    })
}

/// The top-left texel of the 2 x 2 block that holds pixel (x, y)'s samples.
pub const fn sample_origin(x: u32, y: u32) -> (u32, u32) {
    (x * hw::MS_SCALE, y * hw::MS_SCALE)
}

/// A rectangle of pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// The pixels one resolve must cover to give all of `rect`: the origin moved
/// back to a super-tile's corner ([`WINDOW_ORIGIN`]), the far edges moved out
/// to the RS's 16 x 4 pixels ([`hw::rs_resolve_extent`]). `None` when `rect`
/// is empty or not inside the image.
///
/// The window ends inside the image padded to 16 x 4 pixels, which is the
/// padding of an owned TILED level and never more than this storage's own.
/// It can be larger than `rect`, and then the resolve also writes the
/// destination's pixels around `rect`: a caller that must leave those alone
/// resolves only when the two are equal, or goes through a temporary.
pub const fn window(l: &Layout, rect: Rect) -> Option<Rect> {
    let Rect { x, y, w, h } = rect;
    /* subtractions, so that no sum can wrap */
    if w == 0 || h == 0 || x >= l.width || y >= l.height || w > l.width - x || h > l.height - y {
        return None;
    }
    let (x0, y0) = (x - x % WINDOW_ORIGIN, y - y % WINDOW_ORIGIN);
    let (x1, y1) = hw::rs_resolve_extent(x + w, y + h);
    Some(Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 })
}

/// The window of a resolve that writes `rect` straight into its destination,
/// a level of `level_w` x `level_h` pixels padded as an owned TILED level is
/// (to 16 x 4 pixels), at the same pixel coordinates as in the 4x image `l`.
/// `None` when the engine would write a pixel of the level that `rect` does
/// not hold, and the resolve must go through a temporary.
///
/// The engine writes its whole window ([`window`]), so the window's pixels
/// in the level must be `rect`'s:
///
/// - `rect` starts on [`WINDOW_ORIGIN`] on both axes, where the window
///   starts;
/// - each far edge of `rect` is on the engine's step (16 wide, 4 high), or
///   is the level's own edge, so that what the window holds past it lands in
///   the level's padding.
///
/// `level_w` and `level_h` are the level's true size, not that of a
/// framebuffer it is attached to: a rectangle that ends where a smaller
/// attachment ends has pixels of the level behind it. The rectangle
/// (37, 41) 20 x 9 has the window (32, 32) 32 x 20 and is refused;
/// (32, 32) 32 x 20 is its own window.
pub const fn direct_window(l: &Layout, rect: Rect, level_w: u32, level_h: u32) -> Option<Rect> {
    let Some(win) = window(l, rect) else { return None };
    /* `window` found `rect` inside the image, so no sum below wraps */
    let (x1, y1) = (rect.x + rect.w, rect.y + rect.h);
    if win.x != rect.x || win.y != rect.y || x1 > level_w || y1 > level_h {
        return None;
    }
    if (!x1.is_multiple_of(hw::RS_RESOLVE_ALIGN_W) && x1 != level_w)
        || (!y1.is_multiple_of(hw::RS_RESOLVE_ALIGN_H) && y1 != level_h)
    {
        return None;
    }
    Some(win)
}

/// The order of a resolve destination's pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DestLayout {
    Linear,
    /// 4x4 TILED, an owned level's.
    Tiled,
}

/// A single-sampled image of the same format and the same pixel coordinates
/// as the 4x one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dest {
    /// The GPU address of pixel (0, 0).
    pub gpu: u32,
    pub layout: DestLayout,
    /// Bytes of one padded row of pixels, all of which the resolve may write.
    pub pitch: u32,
    /// The padded rows it may write.
    pub rows: u32,
}

/// The RS registers of one resolve, each as it is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolveWords {
    /// `RS_CONFIG`.
    pub config: u32,
    /// `RS_PIPE_SOURCE_ADDR(0)`.
    pub src: u32,
    /// `RS_SOURCE_STRIDE`.
    pub src_stride: u32,
    /// `RS_PIPE_DEST_ADDR(0)`.
    pub dst: u32,
    /// `RS_DEST_STRIDE`.
    pub dst_stride: u32,
    /// `RS_WINDOW_SIZE`, in samples: twice the window's pixels on each axis.
    pub window: u32,
}

/// The words that average the pixels of `win` (from [`window`]) out of the
/// storage at `src_gpu` into the same pixels of `dst`. `None` when the RS
/// cannot do it: `win` is off its alignment or outside either image's
/// padding, `dst`'s stride does not fit its register, or an address is
/// misaligned or past 32 bits.
pub const fn resolve_words(l: &Layout, src_gpu: u32, win: Rect, dst: &Dest) -> Option<ResolveWords> {
    let Some(fmt) = hw::rs_resolve_format_of_surface(l.format) else { return None };
    if !src_gpu.is_multiple_of(l.align) || !dst.gpu.is_multiple_of(DEST_ALIGN) {
        return None;
    }
    if win.w == 0
        || win.h == 0
        || !win.x.is_multiple_of(WINDOW_ORIGIN)
        || !win.y.is_multiple_of(WINDOW_ORIGIN)
        || !hw::rs_resolvable(win.w, win.h)
    {
        return None;
    }
    if !inside(win, l.padded_width / hw::MS_SCALE, l.padded_height / hw::MS_SCALE)
        || !inside(win, dst.pitch / BPP, dst.rows)
    {
        return None;
    }
    let (config, order, shift) = match dst.layout {
        DestLayout::Linear => (hw::rs_config_resolve(fmt), layout::Layout::Linear, 0),
        /* no TILING bit in the stride: that one is the super-tiled form
         * (etna_compile_rs_state, etnaviv_rs.c:125-135) */
        DestLayout::Tiled => (hw::rs_config_resolve(fmt) | GC_RS_DEST_TILED, layout::Layout::Tiled, TILED_STRIDE_SHIFT),
    };
    if dst.pitch > RS_STRIDE_MAX >> shift {
        return None;
    }
    /* Both corners are a tile's first pixel (`etna_compute_tileoffset`,
     * etnaviv_rs.c:626-652); the source's is a super-tile's, where every
     * order of its texels starts. */
    let (sx, sy) = sample_origin(win.x, win.y);
    let src_off = layout::offset(layout::Layout::SuperTiled, sx, sy, BPP, l.pitch);
    let dst_off = layout::offset(order, win.x, win.y, BPP, dst.pitch);
    let (Some(src), Some(to)) = (address(src_gpu, src_off), address(dst.gpu, dst_off)) else { return None };
    Some(ResolveWords {
        config,
        src,
        src_stride: hw::rs_source_stride_resolve(l.pitch),
        dst: to,
        dst_stride: dst.pitch << shift,
        window: hw::rs_window_resolve(win.w, win.h),
    })
}

/// [`resolve_words`] into memory that holds the pixels of `win` and nothing
/// else: linear rows of `win.w` pixels, `win.h` of them, from `dst_gpu` on.
///
/// The window's corner is a super-tile's, so the image from there on is laid
/// out as an image of its own and the window is at that one's origin.
pub const fn window_words(l: &Layout, src_gpu: u32, win: Rect, dst_gpu: u32) -> Option<ResolveWords> {
    if !win.x.is_multiple_of(WINDOW_ORIGIN)
        || !win.y.is_multiple_of(WINDOW_ORIGIN)
        || !inside(win, l.padded_width / hw::MS_SCALE, l.padded_height / hw::MS_SCALE)
    {
        return None;
    }
    let (sx, sy) = sample_origin(win.x, win.y);
    let corner = layout::offset(layout::Layout::SuperTiled, sx, sy, BPP, l.pitch);
    let Some(src) = address(src_gpu, corner) else { return None };
    let dst = Dest { gpu: dst_gpu, layout: DestLayout::Linear, pitch: win.w * BPP, rows: win.h };
    resolve_words(l, src, Rect { x: 0, y: 0, w: win.w, h: win.h }, &dst)
}

/// Is `r` inside an image of `w` x `h` pixels?
const fn inside(r: Rect, w: u32, h: u32) -> bool {
    r.w <= w && r.x <= w - r.w && r.h <= h && r.y <= h - r.h
}

/// `base + offset`, when it is a 32-bit GPU address.
const fn address(base: u32, offset: usize) -> Option<u32> {
    if offset > u32::MAX as usize {
        return None;
    }
    base.checked_add(offset as u32)
}
