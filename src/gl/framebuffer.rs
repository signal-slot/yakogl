// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Framebuffer objects, renderbuffers and glReadPixels (`gl_framebuffer.c`).
//!
//! A framebuffer object is only a set of attachment points; the render target of
//! a draw is resolved from the bound framebuffer at draw time ([`fb_target`],
//! called from `gl::draw`):
//!   - framebuffer 0: the default (window) colour surface owned by the context,
//!   - otherwise: the colour attachment's storage (a texture's linear RGBA8888
//!     texel store, or a colour renderbuffer's).
//!
//! Rendering into a texture needs no copy or layout change on this GPU: the PBE
//! writes linear RGBA8888 and the TPU samples the same bytes at the same VA
//! (docs/gpu-recipes/rtt_fbo_recipe.md). The backend starts a new frame when
//! the target changes, so a draw that samples a texture rendered by an earlier
//! frame is ordered after that frame's fragment phase.
//!
//! Depth and stencil attachments own no memory: the ISP keeps depth/stencil on
//! chip for the duration of a frame (one kick), which is all GLES 2.0 apps that
//! clear them every frame need. They are tracked only for completeness checks
//! and the attachment queries.
//!
//! Row order: a window surface is stored top-down (row 0 = top of the
//! window, the scan-out order), so draws into it flip GL's bottom-up window y
//! (`GlesDraw::flip_y`). A pbuffer is not scanned out and is stored bottom-up,
//! as an FBO is (`GlContext::default_y_up`). A texture is stored bottom-up in GL terms (texel row 0 =
//! t = 0), so draws into a framebuffer texture do NOT flip; glReadPixels flips
//! only for a top-down default surface. This keeps a rendered-to texture sampling the
//! same way as an uploaded one.
#![allow(non_snake_case)]

use core::ffi::c_void;

use super::consts::*;
use super::context::{
    self, gl_trace, tex_pitch, GlAttachment, GlContext, GlFramebuffer, GlRenderbuffer, CAP_COLOR_ATTACHMENTS,
    CAP_MIP_LEVELS, MAX_CONTEXTS, MAX_FRAMEBUFFERS, MAX_RENDERBUFFERS, MAX_SHARE_GROUPS, MAX_TEXTURES, RGBA8_BPP,
};
use super::high_water::{self, Table};
use super::msaa;
use super::names::{self, Kind};
use super::types::*;
use super::{draw, float_pack, texture};
use crate::backend::{
    self, gles_surf_bytes_per_pixel, gles_surf_int_layout, gles_surf_is_integer, gles_texfmt_bytes,
    GLES_SURF_R11F_G11F_B10F, GLES_SURF_R16F, GLES_SURF_R32F, GLES_SURF_RG32F, GLES_SURF_RGB10_A2, GLES_SURF_RGB565,
    GLES_SURF_RGBA16F, GLES_SURF_RGBA32F, GLES_SURF_RGBA8888, GLES_SURF_SRGB8_A8, GLES_SURF_XRGB8888,
    GLES_TEXFMT_R11G11B10F, GLES_TEXFMT_R16F, GLES_TEXFMT_R32F, GLES_TEXFMT_RGB10A2, GLES_TEXFMT_RGBA16F,
    GLES_TEXFMT_RGBA32F, GLES_TEXFMT_RGBA8, GLES_TEXFMT_SRGB8_A8,
};
use crate::osal::{self, OsalGpuMem, OSAL_MEM_DATA};
use crate::util::Global;

/// The "said it once" flags of the two entry points that log (function-local
/// `static bool warned` in C).
struct Warned {
    blit: bool,
    storage_multisample: bool,
}

static WARNED: Global<Warned> = Global::zeroed();

const NO_ATTACHMENT: GlAttachment = GlAttachment { type_: GL_NONE, name: 0, level: 0, layer: 0 };

/// The draw buffers of a framebuffer object glDrawBuffers has not touched.
const FRESH_DRAW_BUF: [i8; CAP_COLOR_ATTACHMENTS] = {
    let mut t = [-1; CAP_COLOR_ATTACHMENTS];
    t[0] = 0;
    t
};

const FRAMEBUFFER_ZERO: GlFramebuffer = GlFramebuffer {
    used: false,
    bound: false,
    color: NO_ATTACHMENT,
    color_n: [NO_ATTACHMENT; CAP_COLOR_ATTACHMENTS - 1],
    depth: NO_ATTACHMENT,
    stencil: NO_ATTACHMENT,
    /* ES 3.0 4.2.1: a new object draws to GL_COLOR_ATTACHMENT0 alone, the
     * draw buffers after it are GL_NONE (a table of one) */
    draw_buf: FRESH_DRAW_BUF,
    num_draw_buf: 1,
    read_none: false,
    read_index: 0,
};

const RENDERBUFFER_ZERO: GlRenderbuffer = GlRenderbuffer {
    used: false,
    bound: false,
    internalformat: 0,
    width: 0,
    height: 0,
    mem: OsalGpuMem::ZERO,
    external: false,
    orphan: false,
    samples: 0,
    external_tiled: false,
    serial: 0,
    storage_gen: 0,
    pitch: 0,
};

/// Per share group and texture name: the kick that last rendered into the
/// texture (stamped when a draw resolves it as its target, and moved to the
/// kick the backend put the draw in once it has recorded it:
/// `draw::restamp_draw`). Texture writes wait for that kick
/// (`texture_target_use`): the GPU may still be writing the texels. A table
/// here rather than a `GlTexture` field keeps the C view of the struct
/// unchanged.
///
/// Keyed by the share group, as the texture is: a context that samples or
/// writes a texture another context of its group rendered into sees that
/// context's kick, so its waits and its copies' keys cover the other
/// context's render too, and eglMakeCurrent need not wait for the GPU when
/// it switches contexts. (Kept per context, the table hid such a kick, and
/// a finish at every switch stood in for it.)
static TARGET_USE: Global<[[u32; MAX_TEXTURES]; MAX_SHARE_GROUPS]> = Global::zeroed();

/// [`TARGET_USE`] for renderbuffers, by share group and renderbuffer slot:
/// the kick that last rendered into the renderbuffer ([`rb_target_use`]).
/// The texel hooks of an owned renderbuffer ([`rb_owned_layout`]) wait for
/// it, as for an owned texture.
static RB_TARGET_USE: Global<[[u32; MAX_RENDERBUFFERS]; MAX_SHARE_GROUPS]> = Global::zeroed();

/// Per share group and texture name (as [`TARGET_USE`]), for a depth texture a draw renders
/// depth into: the level it rendered (the backend keeps one depth plane per
/// object, not per level), and the render kick whose depth the texels
/// already hold (`texture::resolve_depth`; 0: none). The depth a draw
/// writes stays in the backend's depth/stencil buffer until then.
#[derive(Clone, Copy)]
pub struct DepthTarget {
    pub level: u8,
    pub resolved: u32,
}
static DEPTH_TARGET: Global<[[DepthTarget; MAX_TEXTURES]; MAX_SHARE_GROUPS]> = Global::zeroed();

/// Per context slot: `backend::gpu_work_lost()` as this context's last read
/// of the framebuffer (glReadPixels, glCopyTex*) found it. A loss the read
/// did not see itself -- a glFlush or glFinish that submitted the work and
/// dropped the backend's error, as dEQP's random-shader cases do (draw,
/// glFlush, glReadPixels) -- moves the counter, and the next read withholds
/// (`read_pixels_sync`). Kept here rather than in `GlContext` so that the
/// struct's C view does not change.
static LOSS_SEEN: Global<[u32; MAX_CONTEXTS]> = Global::zeroed();

/// A context slot starts: losses from before it existed are not its own.
pub(super) fn reset_loss_seen(index: u8) {
    // SAFETY: single-threaded by contract; no other reference is live.
    unsafe { LOSS_SEEN.get()[index as usize % MAX_CONTEXTS] = backend::gpu_work_lost() };
}

/// A share group slot starts: no texture of it was rendered into. The marks
/// of the group that had the slot before ([`TARGET_USE`], [`DEPTH_TARGET`])
/// name kicks of that group, and its textures went with it without
/// [`clear_target_mark`]. Kept, a texture made in the same slot would look
/// rendered at an old kick, and after the backend's kick count starts again
/// (its shutdown and init) a new render kick of the same number would look
/// resolved already: the draw would sample stale texels without the resolve
/// or the depth view.
pub(super) fn reset_target_marks(group: u8) {
    let g = group as usize % MAX_SHARE_GROUPS;
    // SAFETY: single-threaded by contract; no other reference is live.
    let used = unsafe { TARGET_USE.get() };
    used[g] = [0; MAX_TEXTURES];
    // SAFETY: as above.
    let depth = unsafe { DEPTH_TARGET.get() };
    depth[g] = [DepthTarget { level: 0, resolved: 0 }; MAX_TEXTURES];
    // SAFETY: as above.
    unsafe { RB_TARGET_USE.get()[g] = [0; MAX_RENDERBUFFERS] };
}

/// The row of [`TARGET_USE`] and [`DEPTH_TARGET`] that `c`'s textures use:
/// its share group's.
fn marks_row(c: &GlContext) -> usize {
    c.group as usize % MAX_SHARE_GROUPS
}

/// Per context slot: glDrawBuffers({GL_NONE}) on the default framebuffer.
/// ES 3.0 4.2.1 keeps draw buffer state "for each framebuffer", the default
/// one included, whose draw buffer 0 is GL_BACK or GL_NONE; GL_NONE "will
/// inhibit that fragment color from being written". Kept here rather than in
/// `GlContext` so that the struct's C view does not change (as `LOSS_SEEN`).
static DEFAULT_DRAW_NONE: Global<[bool; MAX_CONTEXTS]> = Global::zeroed();

/// A context slot starts with GL_BACK as the default framebuffer's draw buffer.
pub(super) fn reset_default_draw_buffer(index: u8) {
    // SAFETY: single-threaded by contract; no other reference is live.
    unsafe { DEFAULT_DRAW_NONE.get()[index as usize % MAX_CONTEXTS] = false };
}

/// Per context slot: the default framebuffer's depth and stencil when the
/// back end owns their layout ([`window_depth_layout`]): the storage the EGL
/// surface holds (a copy of its descriptor, as `GlContext::default_surface`
/// is of the colour's), or the context's own (`own`: [`alloc_window_depth`]
/// beside a colour surface of its own, [`own_window_depth`] beside one lent
/// through the C entries), and its row pitch in bytes. `mem.gpu` 0: the back
/// end keeps the window's plane itself. Kept here rather than in `GlContext`
/// so that the struct's C view does not change (as `LOSS_SEEN`).
#[derive(Clone, Copy)]
struct WindowDepth {
    mem: OsalGpuMem,
    pitch: u32,
    /// The context allocated `mem` and frees it ([`free_window_depth`]),
    /// whoever owns the colour (`GlContext::default_surface_owned`).
    own: bool,
}

impl WindowDepth {
    const NONE: WindowDepth = WindowDepth { mem: OsalGpuMem::ZERO, pitch: 0, own: false };
}

static WINDOW_DEPTH: Global<[WindowDepth; MAX_CONTEXTS]> = Global::new([WindowDepth::NONE; MAX_CONTEXTS]);

/// The layout the back end owns for the depth and stencil of a default
/// framebuffer of `w` x `h` pixels: one 2D D24S8 level, the question of a
/// depth renderbuffer ([`rb_owned_layout`]), as Mesa's state tracker gives a
/// window framebuffer a depth/stencil resource of its own beside the window
/// system's colour (st_manager.c:470-503). `None` where the back end keeps
/// the plane itself: every back end but the GC7000's. A multisampled
/// window's (`samples` above 1, the 4x config) holds its samples: the level
/// is [`ms_depth_scale`] times the window's size each way.
pub(super) fn window_depth_layout(w: u32, h: u32, samples: u8) -> Option<super::hooks::OwnedLayout> {
    if w == 0 || h == 0 {
        return None;
    }
    let k = ms_depth_scale(samples);
    let o = super::hooks::owned_layout(backend::GLES_TEXTYPE_2D, backend::GLES_TEXFMT_D24S8, w * k, h * k, 1, 1)?;
    (o.levels == 1 && o.level[0].pitch != 0).then_some(o)
}

/// The factor each side of a depth/stencil image of `samples` samples is
/// stored at when the back end owns its layout: 2 for a multisampled one
/// (the stored counts are 0, 1 and 4), 1 otherwise. Mesa's etnaviv gives a
/// multisampled resource its samples inside its own allocation, the level
/// laid out at `width * xscale` x `height * yscale` texels
/// (etnaviv_resource.c `setup_miptree`, etnaviv_translate.h
/// `translate_samples_to_xyscale`: 4 samples are 2 x 2). A pixel's four
/// samples are the 2 x 2 block of texels at (2x, 2y); the top-left one is
/// its first sample.
pub(super) fn ms_depth_scale(samples: u8) -> u32 {
    if samples > 1 {
        2
    } else {
        1
    }
}

/// `mem`, allocated for [`window_depth_layout`], is the depth and stencil of
/// `c`'s default surface, just bound; storage that does not hold the layout
/// of the surface's size (none was allocated: `OsalGpuMem::ZERO`) is not.
/// `mem` stays the caller's (an EGL surface's) to free; storage the context
/// has of its own goes.
pub(super) fn bind_window_depth(c: &GlContext, mem: &OsalGpuMem) {
    free_window_depth(c);
    set_window_depth(c, mem, false);
}

/// `mem`, from [`new_window_depth`], is the depth and stencil of `c`'s
/// default surface, just bound, in place of what the context had, and the
/// context's to free.
pub(super) fn own_window_depth(c: &GlContext, mem: &OsalGpuMem) {
    free_window_depth(c);
    set_window_depth(c, mem, true);
}

fn set_window_depth(c: &GlContext, mem: &OsalGpuMem, own: bool) {
    let d = (mem.gpu != 0)
        .then(|| window_depth_layout(c.target_w, c.target_h, c.default_samples))
        .flatten()
        .filter(|o| mem.size >= o.bytes as usize)
        .map_or(WindowDepth::NONE, |o| WindowDepth { mem: *mem, pitch: o.level[0].pitch, own });
    // SAFETY: single-threaded by contract; no other reference is live.
    unsafe { WINDOW_DEPTH.get()[c.index as usize % MAX_CONTEXTS] = d };
}

/// Context slot `index` starts, or has given back what it had: no storage is
/// its default surface's depth.
pub(super) fn reset_window_depth(index: u8) {
    // SAFETY: as above.
    unsafe { WINDOW_DEPTH.get()[index as usize % MAX_CONTEXTS] = WindowDepth::NONE };
}

/// Allocate the depth and stencil of the default surface `c` owns
/// (`gl_context_create`) and bind it ([`new_window_depth`]); false when there
/// is no memory. [`free_window_depth`] gives it back.
pub(super) fn alloc_window_depth(c: &GlContext) -> bool {
    let Some(m) = new_window_depth(c.target_w, c.target_h, c.default_samples) else {
        return false;
    };
    own_window_depth(c, &m);
    true
}

/// Storage for the depth and stencil of a default surface of `w` x `h` pixels
/// and `samples` samples that has none of its own, as EGL makes it for its
/// surfaces: zeroed, on the layout's alignment. `Some(ZERO)` where the back
/// end keeps the plane itself, `None` when there is no memory or it cannot
/// be zeroed.
pub(super) fn new_window_depth(w: u32, h: u32, samples: u8) -> Option<OsalGpuMem> {
    let mut m = OsalGpuMem::ZERO;
    let Some(o) = window_depth_layout(w, h, samples) else {
        return Some(m);
    };
    let heap = backend::heap_base(backend::GLES_HEAP_DATA);
    if osal::gpu_alloc_aligned(heap, o.bytes as usize, o.align, OSAL_MEM_DATA, &mut m) != 0 {
        return None;
    }
    if o.align > 1 && m.gpu & u64::from(o.align - 1) != 0 {
        osal::gpu_free(&mut m);
        return None;
    }
    /* pool memory: no earlier user's depth reaches a blit */
    if !super::context::clear_storage(&mut m) {
        osal::gpu_free(&mut m);
        return None;
    }
    Some(m)
}

/// `c`'s default surface has no depth and stencil storage any more: the
/// context's own is freed (the OSAL keeps it until the kicks that may use it
/// are done); an EGL surface's is only let go, EGL frees it.
pub(super) fn free_window_depth(c: &GlContext) {
    if let Some(mut mem) = window_depth_mem(c) {
        osal::gpu_free(&mut mem);
    }
    reset_window_depth(c.index);
}

/// The storage of the depth and stencil of `c`'s default surface, when it is
/// the context's own.
pub(super) fn window_depth_mem(c: &GlContext) -> Option<OsalGpuMem> {
    window_depth(c).filter(|d| d.own).map(|d| d.mem)
}

fn window_depth(c: &GlContext) -> Option<WindowDepth> {
    // SAFETY: single-threaded by contract; a plain read.
    let d = unsafe { WINDOW_DEPTH.get()[c.index as usize % MAX_CONTEXTS] };
    (d.mem.gpu != 0).then_some(d)
}

/// The depth and stencil of the default framebuffer as the surface itself
/// (`GlesDraw::depth_owned_gpu` / `depth_owned_pitch`), as
/// [`depth_owned_place`] of an attachment; `None` where the back end keeps
/// the window's plane.
pub(super) fn window_depth_place(c: &GlContext) -> Option<(u64, u32)> {
    window_depth(c).map(|d| (d.mem.gpu, d.pitch))
}

/// Per context slot: the image of the samples of a multisampled default
/// surface where the back end lays such an image out
/// ([`window_samples_layout`]; issue #24), beside its depth
/// ([`WINDOW_DEPTH`]): the storage the EGL surface holds, or the context's
/// own (`own`: beside a colour surface lent through the C entries), and the
/// samples of one of its rows. Every draw into the default framebuffer goes
/// into this image, and the back end averages it into the surface's rows
/// (`draw.rs` `resolve_target`). The samples belong to the surface, not to
/// one of its colour buffers: a double-buffered window draws every frame
/// into the same image, so a swap marks and reloads nothing. `mem.gpu` 0:
/// the surface has one sample, or the back end keeps the samples itself.
/// Kept here rather than in `GlContext` so that the struct's C view does
/// not change (as `WINDOW_DEPTH`).
#[derive(Clone, Copy)]
struct WindowSamples {
    mem: OsalGpuMem,
    pitch: u32,
    /// The context allocated `mem` and frees it ([`free_window_samples`]).
    own: bool,
}

impl WindowSamples {
    const NONE: WindowSamples = WindowSamples { mem: OsalGpuMem::ZERO, pitch: 0, own: false };
}

static WINDOW_SAMPLES: Global<[WindowSamples; MAX_CONTEXTS]> = Global::new([WindowSamples::NONE; MAX_CONTEXTS]);

/// Where a default surface of `w` x `h` pixels, `format` (`GLES_SURF_*`) and
/// `samples` samples keeps its samples: the layout the back end owns for a
/// multisampled colour image (`GLES_TEXTYPE_2D_MS`, the question of a 4x
/// colour renderbuffer, [`rb_ms_colour_samples`]). `Ok(None)` for a surface
/// of one sample and where the back end keeps a window's planes itself
/// (every back end but the GC7000's, [`window_depth_layout`]); `Err` where
/// it owns them and has no such layout for this surface.
pub(super) fn window_samples_layout(
    w: u32,
    h: u32,
    format: u8,
    samples: u8,
) -> Result<Option<super::hooks::OwnedLayout>, ()> {
    if samples <= 1 || window_depth_layout(w, h, 1).is_none() {
        return Ok(None);
    }
    let texfmt = backend::gles_surf_texfmt(format);
    super::hooks::owned_layout(backend::GLES_TEXTYPE_2D_MS, texfmt, w, h, 1, 1)
        .filter(|o| o.levels == 1 && o.level[0].pitch != 0)
        .map(Some)
        .ok_or(())
}

/// Can the back end average the samples of a `w` x `h` default surface into
/// the rows `rows`? The GC7000's resolve engine writes windows of 16 x 4
/// pixels at an address of 64 bytes (`msaa_hw::gc::rs_resolvable`,
/// `vivante::ms_colour::DEST_ALIGN`); any other rows are written through a
/// temporary the CPU copies, which needs their CPU view (as
/// [`ExternalRender::copies`]).
pub(super) fn window_rows_averaged(w: u32, h: u32, rows: &OsalGpuMem) -> bool {
    /// `vivante::ms_colour::DEST_ALIGN`, which a build without that back
    /// end does not have.
    const ROWS_ALIGN: u64 = 64;
    (yakogl_core::msaa_hw::gc::rs_resolvable(w, h) && rows.gpu.is_multiple_of(ROWS_ALIGN)) || !rows.cpu.is_null()
}

/// Storage for the samples of a default surface of `w` x `h` pixels,
/// `format` and `samples` samples, as [`new_window_depth`] makes its depth:
/// zeroed, on the layout's alignment. `Some(ZERO)` where the surface keeps
/// none ([`window_samples_layout`] `Ok(None)`); `None` when the back end has
/// no layout for it, there is no memory or it cannot be zeroed.
pub(super) fn new_window_samples(w: u32, h: u32, format: u8, samples: u8) -> Option<OsalGpuMem> {
    let mut m = OsalGpuMem::ZERO;
    let Some(o) = window_samples_layout(w, h, format, samples).ok()? else {
        return Some(m);
    };
    let heap = backend::heap_base(backend::GLES_HEAP_DATA);
    if osal::gpu_alloc_aligned(heap, o.bytes as usize, o.align, OSAL_MEM_DATA, &mut m) != 0 {
        return None;
    }
    if o.align > 1 && m.gpu & u64::from(o.align - 1) != 0 {
        osal::gpu_free(&mut m);
        return None;
    }
    /* pool memory: no earlier user's pixels are averaged into the rows */
    if !super::context::clear_storage(&mut m) {
        osal::gpu_free(&mut m);
        return None;
    }
    Some(m)
}

/// `mem`, from [`new_window_samples`] for the surface just bound to `c`,
/// holds its samples; storage that does not hold the layout of the
/// surface's size (none was allocated: `OsalGpuMem::ZERO`) does not. `mem`
/// stays the caller's (an EGL surface's) to free; storage the context has of
/// its own goes.
pub(super) fn bind_window_samples(c: &GlContext, mem: &OsalGpuMem) {
    free_window_samples(c);
    set_window_samples(c, mem, false);
}

/// As [`bind_window_samples`], and `mem` is the context's to free.
pub(super) fn own_window_samples(c: &GlContext, mem: &OsalGpuMem) {
    free_window_samples(c);
    set_window_samples(c, mem, true);
}

fn set_window_samples(c: &GlContext, mem: &OsalGpuMem, own: bool) {
    let s = (mem.gpu != 0)
        .then(|| window_samples_layout(c.target_w, c.target_h, c.default_format, c.default_samples).ok().flatten())
        .flatten()
        .filter(|o| mem.size >= o.bytes as usize)
        .map_or(WindowSamples::NONE, |o| WindowSamples { mem: *mem, pitch: o.level[0].pitch / RGBA8_BPP, own });
    // SAFETY: single-threaded by contract; no other reference is live.
    unsafe { WINDOW_SAMPLES.get()[c.index as usize % MAX_CONTEXTS] = s };
}

/// Context slot `index` starts, or has given back what it had: no storage
/// holds its default surface's samples.
pub(super) fn reset_window_samples(index: u8) {
    // SAFETY: as above.
    unsafe { WINDOW_SAMPLES.get()[index as usize % MAX_CONTEXTS] = WindowSamples::NONE };
}

/// `c`'s default surface has no image of samples any more: the context's own
/// is freed (the OSAL keeps it until the kicks that may use it are done); an
/// EGL surface's is only let go, EGL frees it.
pub(super) fn free_window_samples(c: &GlContext) {
    if let Some(mut mem) = window_samples_mem(c) {
        osal::gpu_free(&mut mem);
    }
    reset_window_samples(c.index);
}

/// The storage of the samples of `c`'s default surface, when it is the
/// context's own.
pub(super) fn window_samples_mem(c: &GlContext) -> Option<OsalGpuMem> {
    window_samples(c).filter(|s| s.own).map(|s| s.mem)
}

fn window_samples(c: &GlContext) -> Option<WindowSamples> {
    // SAFETY: single-threaded by contract; a plain read.
    let s = unsafe { WINDOW_SAMPLES.get()[c.index as usize % MAX_CONTEXTS] };
    (s.mem.gpu != 0).then_some(s)
}

/// The image of the samples of `c`'s default surface and the samples of one
/// of its rows (`GlesDraw::target_gpu` and `target_pitch` of a draw into the
/// default framebuffer); `None` for a surface that keeps none
/// ([`WINDOW_SAMPLES`]).
pub(super) fn window_samples_place(c: &GlContext) -> Option<(u64, u32)> {
    window_samples(c).map(|s| (s.mem.gpu, s.pitch))
}

pub(super) fn default_draw_none(c: &GlContext) -> bool {
    // SAFETY: single-threaded by contract; a plain read.
    unsafe { DEFAULT_DRAW_NONE.get()[c.index as usize % MAX_CONTEXTS] }
}

/// True when the bound draw framebuffer writes no colour at all through its
/// draw buffers: the default framebuffer with draw buffer GL_NONE, or an
/// object whose every draw buffer is GL_NONE or selects an attachment with
/// no image ("then that fragment color is not written", ES 3.0 4.2.1). The
/// draw and the clear then write no colour channel, as with a colour mask of
/// all zeros (depth and stencil are still written), which every backend
/// honours; the draw's slot 0 stays the frame's own target.
pub fn colour_writes_off(c: &GlContext) -> bool {
    if c.bound_framebuffer == 0 {
        return default_draw_none(c);
    }
    let Some(fb) = c.framebuffer_ref(c.bound_framebuffer) else { return false };
    fb.num_draw_buf != 0
        && fb.draw_buf[0] < 0
        && (1..CAP_COLOR_ATTACHMENTS).all(|i| fb.draw_buf[i] < 0 || fb.color_n[i - 1].type_ == GL_NONE)
}

/// Draw buffer 0 of the bound framebuffer object is GL_NONE: its attachment 0
/// is not written, and is the frame's own target only while nothing past
/// buffer 0 is (`frame_attachment`, `draw::resolve_targets`).
pub fn draw_buffer0_none(c: &GlContext) -> bool {
    c.bound_framebuffer != 0
        && c.framebuffer_ref(c.bound_framebuffer).is_some_and(|fb| fb.num_draw_buf != 0 && fb.draw_buf[0] < 0)
}

/// GL_DRAW_BUFFERi of the bound draw framebuffer (ES 3.0 4.2.1), `i` below
/// GL_MAX_DRAW_BUFFERS: what glGetIntegerv answers, and what the draw and the
/// blit write.
///
/// The default framebuffer: GL_BACK or GL_NONE for buffer 0, GL_NONE after.
/// A framebuffer object: what its table holds, which is glDrawBuffers' last
/// list or, on an object glDrawBuffers never touched, the initial state:
/// GL_COLOR_ATTACHMENT0 for buffer 0 and GL_NONE after it (see
/// GL_CORE_NOTES.md, "Draw buffers").
pub fn draw_buffer(c: &GlContext, i: usize) -> GLenum {
    if c.bound_framebuffer == 0 {
        return if i == 0 && !default_draw_none(c) { GL_BACK } else { GL_NONE };
    }
    /* no object behind the name: the initial state */
    let Some(fb) = c.framebuffer_ref(c.bound_framebuffer) else {
        return if i == 0 { GL_COLOR_ATTACHMENT0 } else { GL_NONE };
    };
    match fb.draw_buf.get(i) {
        Some(&b) if b >= 0 && i < fb.num_draw_buf as usize => GL_COLOR_ATTACHMENT0 + b as GLenum,
        _ => GL_NONE,
    }
}

/// A draw is being built that renders into `loc`: a texture is stamped
/// with the kick being recorded, and moved to the kick the backend puts the
/// draw in once it has recorded it (`draw::draw_stamp`). Resolving a target
/// stamps it; a draw that takes the kept targets does it itself
/// (`draw::resolve_draw_target`).
pub(super) fn stamp_target_use(c: &GlContext, loc: MemLoc) {
    if let MemLoc::Renderbuffer(i) = loc {
        let group = marks_row(c);
        let kick = draw::draw_stamp(draw::StampAt::RbTarget { group: group as u8, ri: i as u16 });
        set_rb_target_use(group, i, kick);
    }
    if let MemLoc::Texture(i) = loc {
        let group = marks_row(c);
        /* A render into a texture the parked frame samples: that frame is
         * submitted first, so it reads the texels from before this draw
         * (docs/notes/egl-open-frame-across-make-current.md, rule 2; a
         * render into what the parked frame renders into is the back end's
         * to see, by address). */
        if c.objs_ref().textures.get(i).is_some_and(|t| super::hooks::kick_parked(t.last_use)) {
            super::hooks::submit_parked();
        }
        let kick = draw::draw_stamp(draw::StampAt::Target { group: group as u8, ti: i as u16 });
        set_target_use(group, i, kick);
    }
}

/// Where the storage of colour attachment `n` of the bound framebuffer
/// object is, for [`stamp_target_use`]; `None` for the window and for no
/// attachment.
pub(super) fn target_storage_n(c: &GlContext, n: u8) -> Option<MemLoc> {
    if c.bound_framebuffer == 0 {
        return None;
    }
    let a = c.framebuffer_ref(c.bound_framebuffer).and_then(|fb| color_attachment(fb, n))?;
    attachment_storage(c, a)?.mem
}

/// Texture `ti` of share group `group` was last rendered into by `kick`
/// ([`texture_target_use`]).
pub(crate) fn set_target_use(group: usize, ti: usize, kick: u32) {
    // SAFETY: single-threaded by contract; no other reference is live.
    let t = unsafe { TARGET_USE.get() };
    if let Some(e) = t.get_mut(group % MAX_SHARE_GROUPS).and_then(|row| row.get_mut(ti)) {
        /* the parked frame's number stays: another level of the texture
         * rendered by a later frame does not hide the frame not yet run */
        *e = draw::stamp_over(*e, kick);
    }
}

/// Renderbuffer `ri` of share group `group` was last rendered into by
/// `kick` ([`rb_target_use`]).
pub(crate) fn set_rb_target_use(group: usize, ri: usize, kick: u32) {
    // SAFETY: single-threaded by contract; no other reference is live.
    let t = unsafe { RB_TARGET_USE.get() };
    if let Some(e) = t.get_mut(group % MAX_SHARE_GROUPS).and_then(|row| row.get_mut(ri)) {
        *e = draw::stamp_over(*e, kick);
    }
}

/// The kick that last rendered into renderbuffer `ri` of `c` (0: none).
fn rb_target_use(c: &GlContext, ri: usize) -> u32 {
    // SAFETY: single-threaded by contract; no other reference is live.
    let t = unsafe { RB_TARGET_USE.get() };
    t[marks_row(c)].get(ri).copied().unwrap_or(0)
}

/// Before a draw renders into the bound framebuffer: each colour attachment
/// that is a texture takes the pixel engine's channel order
/// ([`texture::take_pe_order`]), so its texels are all in the order the
/// render writes. Nothing to do for the default surface or a renderbuffer,
/// which only the pixel engine writes.
pub fn take_pe_order_targets(c: &mut GlContext) {
    if c.bound_framebuffer == 0 || !backend::rt_rgba8888_is_bgra() {
        return;
    }
    let mut slots = [usize::MAX; CAP_COLOR_ATTACHMENTS];
    if let Some(fb) = c.framebuffer_ref(c.bound_framebuffer) {
        for (k, a) in core::iter::once(&fb.color).chain(fb.color_n.iter()).enumerate() {
            if a.type_ != GL_TEXTURE || k >= slots.len() {
                continue;
            }
            if let Some(Storage { mem: Some(MemLoc::Texture(i)), internalformat, .. }) = attachment_storage(c, a) {
                if is_color_format(internalformat) {
                    slots[k] = i;
                }
            }
        }
    }
    for i in slots.into_iter().filter(|&i| i != usize::MAX) {
        texture::take_pe_order(c, i);
    }
}

/// A draw is being recorded with `a`, a depth or depth-stencil texture, at
/// its depth attachment: it is stamped as a render target
/// ([`texture_target_use`]) and the level kept ([`DepthTarget`]). An owned
/// depth or stencil renderbuffer, drawn in place, is stamped too
/// ([`rb_target_use`]): a CPU read of its texels waits for the kick.
pub fn stamp_depth_target(c: &GlContext, a: &GlAttachment) {
    if a.type_ == GL_RENDERBUFFER && depth_owned_place(c, a).is_some() {
        stamp_target_use(c, MemLoc::Renderbuffer(a.name as usize));
        return;
    }
    let ti = a.name as usize;
    if a.type_ != GL_TEXTURE || ti >= MAX_TEXTURES {
        return;
    }
    stamp_target_use(c, MemLoc::Texture(ti));
    // SAFETY: single-threaded by contract; no other reference is live.
    let d = unsafe { DEPTH_TARGET.get() };
    d[marks_row(c)][ti].level = a.level.clamp(0, u8::MAX as GLint) as u8;
}

/// Texture `ti`'s [`DepthTarget`] in `c`.
pub fn depth_target(c: &GlContext, ti: usize) -> DepthTarget {
    // SAFETY: single-threaded by contract; no other reference is live.
    let d = unsafe { DEPTH_TARGET.get() };
    d[marks_row(c)].get(ti).copied().unwrap_or(DepthTarget { level: 0, resolved: 0 })
}

/// The texels of texture `ti` hold the depth render kick `kick` left.
pub fn set_depth_resolved(c: &GlContext, ti: usize, kick: u32) {
    // SAFETY: single-threaded by contract; no other reference is live.
    let d = unsafe { DEPTH_TARGET.get() };
    if let Some(e) = d[marks_row(c)].get_mut(ti) {
        e.resolved = kick;
    }
}

/// The kick that last rendered into texture `ti` of `c` (0: none).
pub fn texture_target_use(c: &GlContext, ti: usize) -> u32 {
    // SAFETY: single-threaded by contract; no other reference is live.
    let t = unsafe { TARGET_USE.get() };
    t[marks_row(c)].get(ti).copied().unwrap_or(0)
}

/* --------------------------------------------------------------------------- */
/* CPU reads of an owned texture (docs/notes/gc-tiled-storage.md) */

/// The texels of one row glReadPixels converts from an owned texture at a
/// time: its buffer on the stack holds this many of the widest texel (16
/// bytes), and as many whole rows of narrower spans as fit.
const OWNED_CHUNK: usize = 64;

/// The object behind an [`OwnedImage`]: a texture's slot, a
/// renderbuffer's, or the default framebuffer's depth and stencil
/// ([`window_depth_place`]; stored in the window's row order).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OwnedObj {
    Texture(usize),
    Renderbuffer(usize),
    WindowDepth,
}

/// An image whose storage layout the back end owns: a level and layer (cube
/// face, array layer, 3D slice) of a texture ([`texture::owned_layout_of`]),
/// or a renderbuffer ([`rb_owned_layout`]: level 0, layer 0). Its texels are
/// read and written only through [`owned_read`] and [`owned_write`]; a depth
/// or stencil image's as `TexelRect::aspect` says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct OwnedImage {
    pub(super) obj: OwnedObj,
    pub(super) level: u8,
    pub(super) layer: u32,
}

/// The image of attachment `a` when the back end owns its layout
/// ([`OwnedImage`]), else `None`.
pub(super) fn owned_attachment(c: &GlContext, a: &GlAttachment) -> Option<OwnedImage> {
    if a.type_ == GL_RENDERBUFFER {
        rb_owned_layout(c.renderbuffer_ref(a.name)?)?;
        return Some(OwnedImage { obj: OwnedObj::Renderbuffer(a.name as usize), level: 0, layer: 0 });
    }
    if a.type_ != GL_TEXTURE || a.level < 0 || a.layer < 0 {
        return None;
    }
    let t = c.texture_ref(a.name)?;
    texture::owned_layout_of(t)?;
    Some(OwnedImage {
        obj: OwnedObj::Texture(a.name as usize),
        level: u8::try_from(a.level).ok()?,
        layer: a.layer as u32,
    })
}

/// [`owned_attachment`] of colour attachment 0 of the bound framebuffer,
/// the one glReadPixels reads.
fn owned_target(c: &GlContext) -> Option<OwnedImage> {
    if c.bound_framebuffer == 0 {
        return None;
    }
    let fb = c.framebuffer_ref(c.bound_framebuffer)?;
    owned_attachment(c, color_attachment(fb, 0)?)
}

/// The texel format a colour renderbuffer of `internalformat` is asked
/// about as ([`rb_owned_layout`]): the one its surface is sampled as
/// (`gles_surf_texfmt`), or for an integer surface the integer class of the
/// same layout ([`integer_texture_surface`] read backwards). `None` where
/// that format's texel is not the surface's pixel
/// (`gles_surf_bytes_per_pixel`): such a renderbuffer stays linear.
fn rb_owned_texfmt(internalformat: GLenum, samples: u8) -> Option<u8> {
    use backend::*;
    let surf = renderbuffer_surf_format(internalformat, samples);
    let texfmt = if gles_surf_int_layout(surf).is_some() {
        [
            GLES_TEXFMT_RGBA8I,
            GLES_TEXFMT_RGBA8UI,
            GLES_TEXFMT_RGBA16I,
            GLES_TEXFMT_RGBA16UI,
            GLES_TEXFMT_RGBA32I,
            GLES_TEXFMT_RGBA32UI,
            GLES_TEXFMT_R32I,
            GLES_TEXFMT_R32UI,
            GLES_TEXFMT_RG32I,
            GLES_TEXFMT_RG32UI,
            GLES_TEXFMT_R8I,
            GLES_TEXFMT_R8UI,
            GLES_TEXFMT_RG8I,
            GLES_TEXFMT_RG8UI,
            GLES_TEXFMT_R16I,
            GLES_TEXFMT_R16UI,
            GLES_TEXFMT_RG16I,
            GLES_TEXFMT_RG16UI,
            GLES_TEXFMT_RGB10A2UI,
        ]
        .into_iter()
        .find(|&f| integer_texture_surface(f) == Some(surf))?
    } else {
        gles_surf_texfmt(surf)
    };
    (gles_texfmt_bytes(texfmt) == gles_surf_bytes_per_pixel(surf)).then_some(texfmt)
}

/// The texel format a depth or stencil renderbuffer is asked about as
/// ([`rb_owned_layout`]): `GLES_TEXFMT_D24S8` for all six formats, the
/// question of a depth texture (`texture::owned_layout_of`). Mesa's etnaviv
/// keeps S8 as a D24S8 resource too (etnaviv_state.c:430), and D16 is stored
/// at D24S8's depth here, as this part's depth always was. `None` for a colour format.
fn rb_depth_question(internalformat: GLenum) -> Option<u8> {
    (is_depth_format(internalformat) || is_stencil_format(internalformat)).then_some(backend::GLES_TEXFMT_D24S8)
}

/// The layout the back end owns renderbuffer `rb`'s storage by, or `None`
/// for a colour renderbuffer in the GL core's linear rows and for a depth or
/// stencil one the back end keeps a buffer of its own for: a single-sampled
/// renderbuffer with storage of its own is asked about as one 2D level of
/// its surface's texels ([`rb_owned_texfmt`]; [`rb_depth_question`] for
/// depth and stencil; `hooks::owned_layout`), as Mesa's
/// `etna_renderbuffer_alloc_storage` makes one `etna_resource` of the layout
/// the screen picks. The GC7000's answer is one TILED level, SUPER_TILED
/// D24S8 for depth and stencil (issue #24,
/// docs/notes/gc-tiled-storage.md); every other back end answers `None`. A
/// multisampled depth or stencil renderbuffer (more than one sample stored)
/// is asked about at [`ms_depth_scale`] times its size each way: its samples
/// are in its own storage. A renderbuffer that stores one sample
/// (`GL_RENDERBUFFER_SAMPLES` 1: every multisampled one where the back end
/// keeps no samples) is one pixel a texel, asked about as one with samples 0
/// is. A colour one of more samples is asked about as the image of its
/// samples ([`rb_ms_colour_samples`], `GLES_TEXTYPE_2D_MS`: the GC7000's one
/// SUPER_TILED level of 2 x 2 samples a pixel), or at its own size when its
/// surface the resolve engine cannot average ([`rb_ms_colour_owned`]).
/// Never asked either: an EGLImage's storage in linear rows (`external`
/// without `external_tiled`). An image that shares an owned resource's tiles
/// is asked about as the one RGBA8 level it is.
/// Asked again whenever needed, as for a texture: the answer reads only
/// what the storage fixes.
pub(super) fn rb_owned_layout(rb: &GlRenderbuffer) -> Option<super::hooks::OwnedLayout> {
    rb_owned_layout_of(rb.internalformat, rb.width, rb.height, rb.samples, rb.external && !rb.external_tiled)
}

/// Can the owned tiles of renderbuffer `rb` be an EGLImage's
/// (`egl::image_of_renderbuffer`)? Those of an RGBA8888 surface with at least
/// red, green and blue: the image's siblings are RGBA8 texels. GL_RGBA is the
/// renderbuffer of such an image itself. GL_R8 and GL_RG8 have that surface
/// too, but not the channels a sibling would sample.
pub(super) fn rb_is_image_source(rb: &GlRenderbuffer) -> bool {
    matches!(rb.internalformat, GL_RGBA8 | GL_RGB8 | GL_RGBA4 | GL_RGB5_A1 | GL_RGB565 | GL_RGBA)
        && renderbuffer_surf_format(rb.internalformat, rb.samples) == GLES_SURF_RGBA8888
}

/// Is a colour renderbuffer of format `f` that keeps more than one sample
/// asked about as one sample a pixel ([`rb_owned_layout`])? A half float one
/// (R16F, and the RGBA16F surface of RG16F, RGB16F and RGBA16F) or one of 8
/// bytes a pixel or more: the GC7000's resolve engine has no such format, so
/// it never averages one and draws it single-sampled
/// (`vivante::msaa_fbo::unsupported`), in place in the layout of its own
/// size. Any other is asked about as its samples ([`rb_ms_colour_samples`]).
fn rb_ms_colour_owned(f: GLenum, samples: u8) -> bool {
    let surf = renderbuffer_surf_format(f, samples);
    surf == GLES_SURF_R16F || gles_surf_bytes_per_pixel(surf) >= 8
}

/// Is a colour renderbuffer of format `f` and `samples` samples asked about
/// as the image of its samples ([`rb_owned_layout`], `GLES_TEXTYPE_2D_MS`)?
/// One that keeps more than one sample and that the resolve engine can
/// average ([`rb_ms_colour_owned`] is the other answer). Where
/// the back end answers (the GC7000, for the RGBA8888 and sRGB surfaces) the
/// storage holds every sample and nothing else: no linear rows, no scratch
/// and no second copy, as Mesa's etnaviv keeps a multisampled resource. It
/// is drawn in place, and only a colour glBlitFramebuffer out of it averages
/// the samples ([`owned_read`]); deleting it, invalidating it and changing
/// the framebuffer resolve nothing. Where the back end has no answer the
/// renderbuffer keeps linear rows.
fn rb_ms_colour_samples(f: GLenum, samples: u8) -> bool {
    is_color_format(f) && samples > 1 && !rb_ms_colour_owned(f, samples)
}

/// The factor each side of an owned renderbuffer of format `f` and `samples`
/// samples is stored at, as its binding names its size ([`rb_owned_bind`]):
/// [`ms_depth_scale`] for depth and stencil, whose samples are texels the
/// CPU addresses; 1 for colour. A colour renderbuffer that holds its samples
/// ([`rb_ms_colour_samples`]) is named in pixels too: the back end lays the
/// samples out itself, and the CPU never addresses one.
fn rb_owned_scale(f: GLenum, samples: u8) -> u32 {
    if rb_depth_question(f).is_some() {
        ms_depth_scale(samples)
    } else {
        1
    }
}

fn rb_owned_layout_of(f: GLenum, w: u32, h: u32, samples: u8, external: bool) -> Option<super::hooks::OwnedLayout> {
    let colour = is_color_format(f);
    if external || w == 0 || h == 0 {
        return None;
    }
    let question = if colour { rb_owned_texfmt(f, samples)? } else { rb_depth_question(f)? };
    let type_ = if rb_ms_colour_samples(f, samples) { backend::GLES_TEXTYPE_2D_MS } else { backend::GLES_TEXTYPE_2D };
    let k = rb_owned_scale(f, samples);
    let o = super::hooks::owned_layout(type_, question, w * k, h * k, 1, 1)?;
    (o.levels == 1 && o.level[0].pitch != 0).then_some(o)
}

/// The binding the texel hooks are told owned renderbuffer `ri` by
/// ([`rb_owned_layout`]): one 2D level and layer of its texels, with the
/// kick that last rendered into it ([`rb_target_use`]). A depth or stencil
/// renderbuffer's is `GLES_TEXBIND_OWNED_DEPTH` with `format` the GL core's
/// R32F, as a depth texture's (`texture::owned_bind`). A colour renderbuffer
/// that holds its samples ([`rb_ms_colour_samples`]) is
/// `GLES_TEXBIND_OWNED_MS`, its width and height in pixels.
fn rb_owned_bind(c: &GlContext, ri: usize) -> backend::GlesTextureBind {
    let rb = &c.objs_ref().renderbuffers[ri];
    let (format, owned) = if rb_depth_question(rb.internalformat).is_some() {
        (GLES_TEXFMT_R32F, backend::GLES_TEXBIND_OWNED_DEPTH)
    } else {
        (
            rb_owned_texfmt(rb.internalformat, rb.samples).unwrap_or(backend::GLES_TEXFMT_RGBA8),
            if rb_ms_colour_samples(rb.internalformat, rb.samples) {
                backend::GLES_TEXBIND_OWNED_MS
            } else {
                backend::GLES_TEXBIND_OWNED
            },
        )
    };
    backend::GlesTextureBind {
        format,
        type_: backend::GLES_TEXTYPE_2D,
        layers: 1,
        base_gpu: rb.mem.gpu,
        cpu: rb.mem.cpu as *const c_void,
        /* the level as it is laid out: a multisampled one's samples */
        width: rb.width * rb_owned_scale(rb.internalformat, rb.samples),
        height: rb.height * rb_owned_scale(rb.internalformat, rb.samples),
        bytes: u32::try_from(rb.mem.size).unwrap_or(u32::MAX),
        mip_levels: 1,
        owned,
        target_kick: rb_target_use(c, ri),
        ..backend::GlesTextureBind::ZERO
    }
}

/// The binding the texel hooks are told the default framebuffer's owned
/// depth and stencil by, as a depth renderbuffer's ([`rb_owned_bind`]) but
/// named the window's (`GLES_TEXBIND_OWNED_WINDOW_DEPTH`): the back end
/// draws it beside the window's colour, and says where that puts its words.
/// A multisampled window's is named as a renderbuffer's: its samples are
/// drawn beside the back end's multisampled colour, not the window's pixels.
/// It carries no render stamp: its readers wait for all of the GPU's work
/// ([`gpu_idle_for_cpu`]).
fn window_depth_bind(c: &GlContext) -> backend::GlesTextureBind {
    let mem = window_depth(c).map_or(OsalGpuMem::ZERO, |d| d.mem);
    backend::GlesTextureBind {
        format: GLES_TEXFMT_R32F,
        type_: backend::GLES_TEXTYPE_2D,
        layers: 1,
        base_gpu: mem.gpu,
        cpu: mem.cpu as *const c_void,
        /* as a multisampled renderbuffer's: the level holds the samples */
        width: c.target_w * ms_depth_scale(c.default_samples),
        height: c.target_h * ms_depth_scale(c.default_samples),
        bytes: u32::try_from(mem.size).unwrap_or(u32::MAX),
        mip_levels: 1,
        owned: if c.default_samples > 1 {
            backend::GLES_TEXBIND_OWNED_DEPTH
        } else {
            backend::GLES_TEXBIND_OWNED_WINDOW_DEPTH
        },
        ..backend::GlesTextureBind::ZERO
    }
}

/// The binding of owned image `img` for the texel hooks: a texture's
/// (`texture::owned_bind`), a renderbuffer's ([`rb_owned_bind`]) or the
/// window's depth ([`window_depth_bind`]), with the image's render stamp when `stamped` (a read waits for it; a write
/// comes after the caller's own wait, as a texture's always did).
fn owned_image_bind(c: &GlContext, img: &OwnedImage, stamped: bool) -> backend::GlesTextureBind {
    let mut b = match img.obj {
        OwnedObj::Texture(ti) => {
            let mut b = texture::owned_bind(&c.objs_ref().textures[ti]);
            b.target_kick = texture_target_use(c, ti);
            b
        }
        OwnedObj::Renderbuffer(ri) => rb_owned_bind(c, ri),
        OwnedObj::WindowDepth => window_depth_bind(c),
    };
    if !stamped {
        b.target_kick = 0;
    }
    b
}

/// The bytes of one texel of owned image `img`'s storage.
pub(super) fn owned_texel_bytes(c: &GlContext, img: &OwnedImage) -> u32 {
    gles_texfmt_bytes(owned_image_bind(c, img, false).format)
}

/// Read rectangle `r` (its level and layer `img`'s) of owned image `img`
/// into `dst` (rows `dst_pitch` bytes apart, the storage's texels) through
/// [`crate::gl::hooks::read_texels`]: the binding carries the kick that
/// last rendered the image ([`texture_target_use`], [`rb_target_use`]),
/// which the back end waits for. False when the texels could not be read:
/// what `dst` holds is then not the image's.
///
/// # Safety
/// `dst` holds `r.h` rows of `r.w` texels of the image's format,
/// `dst_pitch` bytes apart; `r` lies inside the level and layer.
///
/// A multisampled depth or stencil image ([`owned_image_scale`] 2) gives
/// each pixel's first sample, the texel at (2x, 2y) of its level: what ES
/// 3.0 4.3.2 lets a depth or stencil resolve take; `r` and `dst` are in
/// pixels.
///
/// A multisampled colour image that holds its samples
/// (`GLES_TEXBIND_OWNED_MS`, [`rb_ms_colour_samples`]) goes straight to the
/// hook, which gives each pixel the average of its samples: a first sample
/// is right for depth and stencil only. This read is the one place such an
/// image is resolved, and a colour glBlitFramebuffer its one GL caller
/// (glReadPixels and glCopyTexImage2D refuse a multisampled read
/// framebuffer). False too when the back end has no memory to average in.
#[must_use]
pub(super) unsafe fn owned_read(
    c: &GlContext,
    img: &OwnedImage,
    r: &backend::TexelRect,
    dst: *mut u8,
    dst_pitch: u32,
) -> bool {
    let b = owned_image_bind(c, img, true);
    let k = owned_image_scale(c, img);
    if k == 1 {
        // SAFETY: the caller's contract is the hook's.
        return unsafe { super::hooks::read_texels(&b, r, dst, dst_pitch) };
    }
    let esz = ms_element_bytes(r.aspect);
    let mut row = [0u8; MS_ROW_PIXELS * 2 * 8];
    for y in 0..r.h {
        let mut x = 0;
        while x < r.w {
            let n = (r.w - x).min(MS_ROW_PIXELS as u32);
            let part = backend::TexelRect { x: (r.x + x) * k, y: (r.y + y) * k, w: n * k, h: 1, ..*r };
            // SAFETY: `row` holds one row of `n * k` texels of the aspect
            // (at most MS_ROW_PIXELS * 2 of 8 bytes); the rectangle lies
            // inside the level, `k` times the caller's each way.
            if !unsafe { super::hooks::read_texels(&b, &part, row.as_mut_ptr(), row.len() as u32) } {
                return false;
            }
            for i in 0..n as usize {
                // SAFETY: the caller's contract: pixel (x + i, y) of `dst`.
                unsafe {
                    let to = dst.add(y as usize * dst_pitch as usize + (x as usize + i) * esz);
                    core::ptr::copy_nonoverlapping(row.as_ptr().add(i * k as usize * esz), to, esz);
                }
            }
            x += n;
        }
    }
    true
}

/// Pixels of a multisampled image [`owned_read`] and [`owned_write`] move
/// at a time, through a buffer on the stack.
const MS_ROW_PIXELS: usize = 64;

/// The factor owned image `img` is stored at ([`rb_owned_scale`]): 2 for a
/// multisampled depth or stencil renderbuffer and for a multisampled
/// window's depth, 1 for every other image.
fn owned_image_scale(c: &GlContext, img: &OwnedImage) -> u32 {
    match img.obj {
        OwnedObj::Texture(_) => 1,
        OwnedObj::Renderbuffer(ri) => {
            let rb = &c.objs_ref().renderbuffers[ri];
            rb_owned_scale(rb.internalformat, rb.samples)
        }
        OwnedObj::WindowDepth => ms_depth_scale(c.default_samples),
    }
}

/// Bytes of one element of an owned depth image's `aspect` on the GL core's
/// side of the texel hooks ([`backend::TexelAspect`]).
fn ms_element_bytes(aspect: backend::TexelAspect) -> usize {
    match aspect {
        backend::TexelAspect::Depth => 4,
        backend::TexelAspect::Stencil => 1,
        backend::TexelAspect::Both => 8,
    }
}

/// Write rectangle `r` of owned image `img` from `src` (rows `src_pitch`
/// bytes apart, the storage's texels) through
/// [`crate::gl::hooks::write_texels`]. The caller has waited for the kicks
/// that render or read the image. False when the texels could not be written.
/// A multisampled colour image that holds its samples is not written
/// (`GLES_TEXBIND_OWNED_MS`): it has no texel the CPU can address.
///
/// # Safety
/// `src` holds `r.h` rows of `r.w` texels of the image's format,
/// `src_pitch` bytes apart; `r` lies inside the level and layer.
#[must_use]
pub(super) unsafe fn owned_write(
    c: &GlContext,
    img: &OwnedImage,
    r: &backend::TexelRect,
    src: *const u8,
    src_pitch: u32,
) -> bool {
    let b = owned_image_bind(c, img, false);
    if b.owned == backend::GLES_TEXBIND_OWNED_MS {
        /* the samples of a multisampled colour image are the GPU's alone:
         * no GL call writes pixels into one (a blit's draw framebuffer has
         * no samples, ES 3.0.6 4.3.3) */
        glog!("owned_write: {:?} holds its samples: not written", img.obj);
        return false;
    }
    let k = owned_image_scale(c, img);
    if k == 1 {
        // SAFETY: the caller's contract is the hook's.
        return unsafe { super::hooks::write_texels(&b, r, src, src_pitch) };
    }
    /* a multisampled image: every sample of a pixel takes its element, the
     * 2 x 2 block of texels at (2x, 2y) */
    let esz = ms_element_bytes(r.aspect);
    let mut row = [0u8; MS_ROW_PIXELS * 2 * 8];
    for y in 0..r.h {
        let mut x = 0;
        while x < r.w {
            let n = (r.w - x).min(MS_ROW_PIXELS as u32);
            for i in 0..n as usize {
                // SAFETY: the caller's contract: pixel (x + i, y) of `src`.
                let from = unsafe { src.add(y as usize * src_pitch as usize + (x as usize + i) * esz) };
                for s in 0..k as usize {
                    // SAFETY: `row` holds `n * k` elements of at most 8 bytes.
                    unsafe {
                        core::ptr::copy_nonoverlapping(from, row.as_mut_ptr().add((i * k as usize + s) * esz), esz)
                    };
                }
            }
            for dy in 0..k {
                let part = backend::TexelRect { x: (r.x + x) * k, y: (r.y + y) * k + dy, w: n * k, h: 1, ..*r };
                // SAFETY: one row of `n * k` texels in `row`; the rectangle
                // lies inside the level, `k` times the caller's each way.
                if !unsafe { super::hooks::write_texels(&b, &part, row.as_ptr(), row.len() as u32) } {
                    return false;
                }
            }
            x += n;
        }
    }
    true
}

/* --------------------------------------------------------------------------- */
/* attachment resolution */

/// GL_COLOR_ATTACHMENTi with i below GL_MAX_COLOR_ATTACHMENTS: a colour
/// point this GL names. The storage has [`CAP_COLOR_ATTACHMENTS`] points;
/// those past what the back end draws ([`context::max_color_attachments`])
/// are refused like any other bad attachment.
fn is_color_point(attachment: GLenum) -> bool {
    (GL_COLOR_ATTACHMENT0..GL_COLOR_ATTACHMENT0 + context::max_color_attachments() as GLenum).contains(&attachment)
}

fn attachment_slot(fb: &mut GlFramebuffer, attachment: GLenum) -> Option<&mut GlAttachment> {
    if attachment > GL_COLOR_ATTACHMENT0 && is_color_point(attachment) {
        return Some(&mut fb.color_n[(attachment - GL_COLOR_ATTACHMENT0) as usize - 1]);
    }
    match attachment {
        GL_COLOR_ATTACHMENT0 => Some(&mut fb.color),
        GL_DEPTH_ATTACHMENT => Some(&mut fb.depth),
        GL_STENCIL_ATTACHMENT => Some(&mut fb.stencil),
        _ => None,
    }
}

/// An attachment point glFramebufferTexture2D / glFramebufferRenderbuffer
/// accept: one with a slot, or the packed depth/stencil point.
fn is_attachment_point(attachment: GLenum) -> bool {
    is_color_point(attachment)
        || matches!(
            attachment,
            GL_COLOR_ATTACHMENT0 | GL_DEPTH_ATTACHMENT | GL_STENCIL_ATTACHMENT | GL_DEPTH_STENCIL_ATTACHMENT
        )
}

fn is_fb_target(target: GLenum) -> bool {
    target == GL_FRAMEBUFFER || target == GL_DRAW_FRAMEBUFFER || target == GL_READ_FRAMEBUFFER
}

/// The framebuffer targets a public entry point takes: only GL_FRAMEBUFFER
/// (ES 2.0 4.4.1) in a `report-es2` build, the ES 3.0 three otherwise. The
/// file's own re-entries pass GL_FRAMEBUFFER, and glInvalidateFramebuffer, an
/// ES 3.0 entry point, keeps `is_fb_target`.
fn is_public_fb_target(target: GLenum) -> bool {
    is_fb_target(target) && (!crate::REPORT_ES2 || target == GL_FRAMEBUFFER)
}

/// `is_attachment_point` for a public entry point: GL_DEPTH_STENCIL_ATTACHMENT
/// is ES 3.0 (OES_packed_depth_stencil attaches the packed renderbuffer to
/// DEPTH and STENCIL separately), so a `report-es2` build refuses it.
fn is_public_attachment_point(attachment: GLenum) -> bool {
    is_attachment_point(attachment) && (!crate::REPORT_ES2 || attachment != GL_DEPTH_STENCIL_ATTACHMENT)
}

/// Set (name != 0) or clear an attachment point; GL_DEPTH_STENCIL_ATTACHMENT
/// (ES 3.0, a packed depth/stencil renderbuffer) is both the depth and the
/// stencil point.
fn set_attachment(fb: &mut GlFramebuffer, attachment: GLenum, type_: GLenum, name: GLuint, level: GLint, layer: GLint) {
    let a = if name == 0 { NO_ATTACHMENT } else { GlAttachment { type_, name, level, layer } };

    if attachment == GL_DEPTH_STENCIL_ATTACHMENT {
        fb.depth = a;
        fb.stencil = a;
    } else if let Some(slot) = attachment_slot(fb, attachment) {
        *slot = a;
    }
}

/// Where a memory descriptor lives inside the context (the C code passes
/// `struct osal_gpu_mem *` around; the table index keeps the borrow checker
/// out of it and still resolves to the real descriptor).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum MemLoc {
    DefaultSurface,
    Texture(usize),
    Renderbuffer(usize),
}

pub(super) fn mem_at(c: &GlContext, loc: MemLoc) -> &OsalGpuMem {
    match loc {
        MemLoc::DefaultSurface => &c.default_surface,
        MemLoc::Texture(i) => &c.objs_ref().textures[i].mem,
        MemLoc::Renderbuffer(i) => &c.objs_ref().renderbuffers[i].mem,
    }
}

pub(super) fn mem_at_mut(c: &mut GlContext, loc: MemLoc) -> &mut OsalGpuMem {
    match loc {
        MemLoc::DefaultSurface => &mut c.default_surface,
        MemLoc::Texture(i) => &mut c.objs().textures[i].mem,
        MemLoc::Renderbuffer(i) => &mut c.objs().renderbuffers[i].mem,
    }
}

pub(super) struct Storage {
    /// None for depth/stencil renderbuffers, which own no memory.
    pub(super) mem: Option<MemLoc>,
    pub(super) w: u32,
    pub(super) h: u32,
    pub(super) internalformat: GLenum,
    /// GL_RENDERBUFFER_SAMPLES of a renderbuffer, 0 of a texture: with
    /// `internalformat`, what names its surface ([`renderbuffer_surf_format`]).
    pub(super) samples: u8,
    /// Byte offset of the attached level/face/layer inside `mem`.
    pub(super) offset: u32,
}

/// Does `mem` hold `w` x `h` pixels of `bpp` bytes from `offset` on, at the
/// PBE's pair-padded row pitch (the last row needs only `w` pixels)?
fn storage_holds(mem: &OsalGpuMem, offset: u32, w: u32, h: u32, bpp: u32) -> bool {
    storage_holds_at(mem, offset, w, h, bpp, tex_pitch(w))
}

/// [`storage_holds`] at a row pitch of `pitch` pixels.
fn storage_holds_at(mem: &OsalGpuMem, offset: u32, w: u32, h: u32, bpp: u32, pitch: u32) -> bool {
    if w == 0 || h == 0 {
        return false;
    }
    let pitch = pitch as u64;
    let need = ((h as u64 - 1) * pitch + w as u64) * bpp as u64 + offset as u64;
    need <= mem.size as u64
}

/// The sized internal format of an ES 3.0 integer texture that is
/// colour-renderable (table 3.13) and whose store the back end can write as
/// a surface ([`backend::rt_format_drawable`]); None for any other texture.
///
/// The four-channel classes (RGBA8I .. RGB10_A2UI) qualify everywhere.
/// `es3_formats` widens an R or RG integer texture to the four-channel store
/// of the same channel type and width (R8I in RGBA8I, RG32UI in RGBA32UI), so
/// the surface of its internal format (`GLES_SURF_R8I` ..) has a different
/// texel size than the store. Where [`WIDE_INT_RT`] says so, such a texture is
/// drawn as the wide surface of its store ([`fb_target_format_n`]) with the
/// channels the format lacks out of the write mask ([`fb_target_channel_mask_n`])
/// and read back as 0, 0, 1 ([`read_pixels`]); elsewhere it stays incomplete.
/// Where the back end stores the R and RG classes packed (the GC7000's
/// narrow classes 30-39 and the 32-bit R/RG ones), the store is the narrow
/// surface itself and the texture is drawn in place
/// (tests/gc_rg_int_attachment.rs). The texture-only RGB integer formats have
/// no surface and stay incomplete too.
fn integer_texture_internalformat(t: &context::GlTexture) -> Option<GLenum> {
    let e = super::es3_formats::by_index(t.es3_fmt)?;
    let surf = integer_texture_surface(t.texfmt)?;
    let own = integer_surf_format(e.internalformat)?;
    (e.is_integer() && (own == surf || (WIDE_INT_RT && widened_into(own, surf))) && backend::rt_format_drawable(surf))
        .then_some(e.internalformat)
}

/// Does this build draw an R or RG integer texture as the four-channel surface
/// of its widened store? The PowerVR does: its PBE writes the wide integer
/// surfaces (`pbe_int_packmode`) and the online compiler packs all four
/// channels of the output for them. The V3D does: `rt_format` has the wide
/// RGBA integer surfaces and their strides, and COLOR_WRITE_MASKS keeps the
/// channels the format lacks out (`GlesDraw::color_mask`), with a mask per
/// render target where another target of the draw needs a different one
/// (draw.rs `per_target_masks`, `GlesDraw::per_target_mask`). Such a draw
/// under glEnable(GL_BLEND) beside a non-integer target is refused by name:
/// the V3D has one blend enable for every target. The GC7000 keeps such a
/// texture incomplete.
const WIDE_INT_RT: bool = cfg!(any(feature = "gpu-powervr", feature = "gpu-v3d"));

/// Is `wide` the four-channel integer surface an R or RG integer surface
/// `narrow` is widened into: the same channel width and signedness?
fn widened_into(narrow: u8, wide: u8) -> bool {
    match (gles_surf_int_layout(narrow), gles_surf_int_layout(wide)) {
        (Some(n), Some(w)) => n.channels < 4 && w.channels == 4 && n.bits == w.bits && n.signed == w.signed,
        _ => false,
    }
}

/// Is GL_RGB10_A2 its own render surface in this build ([`GLES_SURF_RGB10_A2`],
/// the 10/10/10/2 word of the class [`GLES_TEXFMT_RGB10A2`])? That is where
/// the back end samples the class ([`backend::rt_format_drawable`], the one
/// bit); elsewhere a GL_RGB10_A2 renderbuffer is RGBA8888 and a texture of
/// the name is in the RGBA8 class (es3_formats' fallback), as before
/// (docs/notes/v3d-rgb10a2.md (a)).
fn rgb10a2_surface() -> bool {
    !crate::REPORT_ES2 && backend::rt_format_drawable(GLES_SURF_RGB10_A2)
}

/// [`rgb10a2_surface`] of a renderbuffer of `samples` samples: on the
/// GC7000UL one that keeps more than one is RGBA8888. Its resolve engine
/// averages no 10/10/10/2 word (`msaa_hw::gc::rs_resolve_format_of_surface`),
/// so the word could only be drawn single-sampled, and beside a 4x depth
/// image not at all. Mesa's etnaviv does the same: it offers the format at
/// one sample only, and st_format.c's list for GL_RGB10_A2 goes on to an
/// 8-bit one. ES 3.0.6 4.4.2.2 asks for at least the format's 10 bits a
/// colour; this stores 8, and the size queries say so
/// ([`renderbuffer_bits`]).
fn rgb10a2_renderbuffer_surface(samples: u8) -> bool {
    rgb10a2_surface() && !(cfg!(feature = "gpu-vivante") && samples > 1)
}

/// The surface of a texture in the RGB10A2 class, the way
/// [`integer_texture_surface`] maps the integer classes: GL_RGB10_A2 is
/// colour-renderable (ES 3.0 table 3.13), and the class is stored only where
/// the back end renders it ([`rgb10a2_surface`]).
fn rgb10a2_texture_surface(texfmt: u8) -> Option<u8> {
    (texfmt == GLES_TEXFMT_RGB10A2 && rgb10a2_surface()).then_some(GLES_SURF_RGB10_A2)
}

/// The surface that has the memory layout of an integer texel class: the
/// four-channel classes, and the R and RG classes a back end stores an R or
/// RG integer texture in where it samples them (es3_formats' first storage
/// choice). glBlitFramebuffer reads and writes a texture through the same map.
pub(super) fn integer_texture_surface(texfmt: u8) -> Option<u8> {
    use backend::*;
    Some(match texfmt {
        GLES_TEXFMT_RGBA8I => GLES_SURF_RGBA8I,
        GLES_TEXFMT_RGBA8UI => GLES_SURF_RGBA8UI,
        GLES_TEXFMT_RGBA16I => GLES_SURF_RGBA16I,
        GLES_TEXFMT_RGBA16UI => GLES_SURF_RGBA16UI,
        GLES_TEXFMT_RGBA32I => GLES_SURF_RGBA32I,
        GLES_TEXFMT_RGBA32UI => GLES_SURF_RGBA32UI,
        GLES_TEXFMT_R32I => GLES_SURF_R32I,
        GLES_TEXFMT_R32UI => GLES_SURF_R32UI,
        GLES_TEXFMT_RG32I => GLES_SURF_RG32I,
        GLES_TEXFMT_RG32UI => GLES_SURF_RG32UI,
        GLES_TEXFMT_R8I => GLES_SURF_R8I,
        GLES_TEXFMT_R8UI => GLES_SURF_R8UI,
        GLES_TEXFMT_RG8I => GLES_SURF_RG8I,
        GLES_TEXFMT_RG8UI => GLES_SURF_RG8UI,
        GLES_TEXFMT_R16I => GLES_SURF_R16I,
        GLES_TEXFMT_R16UI => GLES_SURF_R16UI,
        GLES_TEXFMT_RG16I => GLES_SURF_RG16I,
        GLES_TEXFMT_RG16UI => GLES_SURF_RG16UI,
        GLES_TEXFMT_RGB10A2UI => GLES_SURF_RGB10_A2UI,
        _ => return None,
    })
}

/// Storage + size behind an attachment (no `mem` for depth/stencil renderbuffers,
/// which own none). None when the attached object no longer exists or has no
/// storage yet, or is a texture the PBE cannot render into (compressed,
/// RGB565 / external formats whose texels are not RGBA8 or float), the
/// attached level/layer is not there (a 3D texture's grid slice is one, at the
/// grid's row pitch, [`loc_pitch`]), or the
/// storage is smaller than the PBE's rows (an external image).
pub(super) fn attachment_storage(c: &GlContext, a: &GlAttachment) -> Option<Storage> {
    if a.type_ == GL_TEXTURE {
        let t = c.texture_ref(a.name)?;

        /* A depth texture attachment: the render writes depth through the
         * backend's own depth/stencil buffer (keyed by this texture; it
         * reaches the texels at texture::resolve_depth), so what the
         * framebuffer needs from it is its size and that it counts as a
         * depth format. Its storage is the same RGBA8-sized memory, which
         * still has to hold the level. One made with an unsized depth
         * format is no attachment in ES 3.0 (4.4.4.2: only a sized depth
         * format is depth-renderable; `GlTexture::unsized_depth`, never set
         * in an ES 2.0 report). */
        if t.unsized_depth {
            return None;
        }
        if matches!(t.format, GL_DEPTH_COMPONENT | GL_DEPTH_STENCIL)
            && t.has_image()
            && t.width != 0
            && t.height != 0
            && a.level >= 0
            && (a.level as u32) < t.chain_levels as u32
            && (a.level as usize) < CAP_MIP_LEVELS
        {
            let lw = (t.width >> a.level).max(1);
            let lh = (t.height >> a.level).max(1);
            let offset = t.level_off[a.level as usize];

            /* a deferred store (`storage_deferred`, texture.rs
             * `ensure_storage`) is laid out for the level and holds it once
             * allocated; nothing reads `mem` of a depth attachment */
            if !t.storage_deferred && !storage_holds(&t.mem, offset, lw, lh, RGBA8_BPP) {
                return None;
            }
            return Some(Storage {
                mem: Some(MemLoc::Texture(a.name as usize)),
                w: lw,
                h: lh,
                internalformat: if t.format == GL_DEPTH_STENCIL { GL_DEPTH24_STENCIL8 } else { GL_DEPTH_COMPONENT24 },
                samples: 0,
                offset,
            });
        }
        let int_format = integer_texture_internalformat(t);
        let rgb10a2 = rgb10a2_texture_surface(t.texfmt).is_some();
        /* GL_RGB16F (es3_formats) is held as four halves, the RGBA16F
         * surface; GL_EXT_color_buffer_half_float makes it colour-renderable
         * (ES 3.0 table 3.13 alone does not). The ES 2.0 report has no
         * such texture. */
        let rgb16f = !crate::REPORT_ES2
            && t.texfmt == GLES_TEXFMT_RGBA16F
            && super::es3_formats::by_index(t.es3_fmt).is_some_and(|e| e.internalformat == GL_RGB16F);
        /* RG32F, RGBA32F, R11F_G11F_B10F under GL_EXT_color_buffer_float,
         * in a class that holds the surface (keyed on the colour format: a
         * depth texture never gets here) */
        let ext_float = ext_float_texture(t);

        if t.mem.impl_.is_null()
            || t.width == 0
            || t.height == 0
            || t.block_bytes != 0
            || t.decoded_from != 0 /* a compressed format: not colour-renderable */
            || !(matches!(
                t.texfmt,
                GLES_TEXFMT_RGBA8 | GLES_TEXFMT_SRGB8_A8 | GLES_TEXFMT_RGBA16F | GLES_TEXFMT_R16F | GLES_TEXFMT_R32F
            ) || int_format.is_some()
                || rgb10a2
                || ext_float.is_some())
            /* SRGB8 is a texture format only (ES 3.0.6 table 3.13: not
             * colour-renderable); SRGB8_ALPHA8 is both */
            || (t.texfmt == GLES_TEXFMT_SRGB8_A8 && t.format == GL_RGB)
            /* an ES 3.0 format of es3_formats is no render target, but
             * RGB10_A2 (ES 3.0 table 3.13): held as RGBA8, or in its own
             * class where the back end renders it */
            || (t.es3_fmt != 0
                && t.texfmt != GLES_TEXFMT_RGBA8
                && int_format.is_none()
                && !rgb10a2
                && !rgb16f
                && ext_float.is_none())
            || a.level < 0
            || a.level as u32 >= t.chain_levels as u32
            || a.level as usize >= CAP_MIP_LEVELS
            /* ES 3.0.6 4.4.4.1: a level past an immutable storage's level
             * count is no attachment, whatever the full chain would hold */
            || (t.immutable && t.immutable_levels > 0 && a.level as u32 >= u32::from(t.immutable_levels))
            || a.layer < 0
            || a.layer as u32 >= t.layers.max(1) as u32
        {
            return None;
        }
        /* An unsized GL_RED or GL_RG texture of type GL_FLOAT (ES 3.0 takes
         * the pair, table 3.2) is held in the RGBA8 store, unsized
         * (`es3_fmt` 0), so nothing above tells it from RED/UNSIGNED_BYTE.
         * Its effective format is R32F / RG32F, which ES 3.0.6 table 3.13
         * makes colour-renderable only with GL_EXT_color_buffer_float
         * ([`unsized_float_rg_unrenderable`]). */
        if unsized_float_rg_unrenderable(t) {
            return None;
        }
        /* GL_RGBA32F held as halves is never drawn as a 16F target: where
         * the extension makes the name colour-renderable it is stored in its
         * own class (`texture.rs` `rgba32f_own_class`), so one held as
         * halves (made before the build followed the extension, a host test
         * only) has no surface */
        if t.rgba32f && t.texfmt == GLES_TEXFMT_RGBA16F && is_color_format(GL_RGBA32F) {
            return None;
        }
        /* the attached level of the attached face/layer: a sub-rectangle
         * of the stacked storage, at the level's pair-padded pitch */
        let lw = (t.width >> a.level).max(1);
        let lh = (t.height >> a.level).max(1);
        let internalformat = match t.texfmt {
            _ if int_format.is_some() => int_format.unwrap_or(GL_RGBA),
            _ if ext_float.is_some() => ext_float.map_or(GL_RGBA, |(f, _)| f),
            /* GL_RGBA32F is stored as halves; the texture remembers the name
             * (`GlTexture::rgba32f`), and ES 3.0 4.4.4.1 judges the
             * attachment by its sized format: GL_RGBA32F is not
             * colour-renderable without GL_EXT_color_buffer_float */
            GLES_TEXFMT_RGBA16F if t.rgba32f => GL_RGBA32F,
            /* the same name where the PowerVR stores it in its own class (the GC keeps its own) */
            backend::GLES_TEXFMT_RGBA32F if cfg!(feature = "gpu-powervr") => GL_RGBA32F,
            GLES_TEXFMT_RGBA16F if rgb16f => GL_RGB16F,
            GLES_TEXFMT_RGBA16F => GL_RGBA16F,
            GLES_TEXFMT_R16F => GL_R16F,
            GLES_TEXFMT_R32F => GL_R32F,
            GLES_TEXFMT_SRGB8_A8 => GL_SRGB8_ALPHA8,
            GLES_TEXFMT_RGB10A2 => GL_RGB10_A2,
            _ => GL_RGBA,
        };
        /* A 1-wide level of a PowerVR chain has one-texel rows where the
         * TPU samples it, and the PBE writes rows a texel pair apart: more
         * than one row of it cannot be a render target without drawing the
         * wrong picture, so it is incomplete instead. One row (a cube face's
         * 1x1 level) is the same either way. A level of a PowerVR NPOT
         * chain (`pot_chain`) is rendered at its power-of-two pitch, wider
         * than the level and a whole number of pixel pairs: the draw states
         * it (`fb_target_pitched`), as it does a window's wider stride. */
        /* a texture whose layout the back end owns (hooks::owned_layout):
         * the attached face, layer or slice of the level where that layout
         * puts it, at the layout's pitch (`loc_pitch`), rendered by the back
         * end in its own layout (`GlesDraw::target_tiled`) */
        if let Some(o) = texture::owned_layout_of(t) {
            return owned_attachment_storage(t, a, &o, internalformat);
        }
        /* a slice of a 3D texture's grid is a sub-rectangle of it, rendered
         * at the grid's row pitch (`loc_pitch`) */
        if t.grid_cols > 1 {
            let (offset, pitch) = texture::grid_slice_target(t, a.level as u32, a.layer as u32)?;
            let bpp = gles_texfmt_bytes(t.texfmt);
            if pitch < lw || !pitch.is_multiple_of(2) || !storage_holds_at(&t.mem, offset, lw, lh, bpp, pitch) {
                return None;
            }
            return Some(Storage {
                mem: Some(MemLoc::Texture(a.name as usize)),
                w: lw,
                h: lh,
                internalformat,
                samples: 0,
                offset,
            });
        }
        let pitch = t.level_pitch_at(a.level as u32);
        /* so is a level laid out at the backend's linear row pitch
         * (`linear_row_align`: the chain's one pitch, level 0's aligned),
         * and a level of a chain held at level 0's pitch
         * (`mip_level_align`, the GC7000UL's `chain_pitch`) that the
         * texture defines: a level past its chain stays incomplete */
        let one_pitch = crate::backend::mip_level_align() != 0
            && t.chain_pitch != 0
            && (u32::from(t.level_defined) >> a.level) & 1 != 0;
        let wider = (t.pot_chain || crate::backend::linear_row_align() != 0 || one_pitch)
            && pitch > tex_pitch(lw)
            && pitch.is_multiple_of(2);
        if lh > 1 && pitch != tex_pitch(lw) && !wider {
            return None;
        }
        /* checked: a layer past what the storage holds is incomplete */
        let offset = (a.layer as u64 * lh as u64 * pitch as u64 * gles_texfmt_bytes(t.texfmt) as u64)
            .checked_add(t.level_off[a.level as usize] as u64)
            .and_then(|o| u32::try_from(o).ok())?;
        let rows = if wider { pitch } else { tex_pitch(lw) };
        if !storage_holds_at(&t.mem, offset, lw, lh, gles_texfmt_bytes(t.texfmt), rows) {
            return None;
        }
        return Some(Storage {
            mem: Some(MemLoc::Texture(a.name as usize)),
            w: lw,
            h: lh,
            internalformat,
            samples: 0,
            offset,
        });
    }
    if a.type_ == GL_RENDERBUFFER {
        let rb = c.renderbuffer_ref(a.name)?;

        if rb.width == 0 || rb.height == 0 {
            return None;
        }
        /* a colour renderbuffer's storage (its own or an image's) must hold
         * the rows the PBE writes, in the surface its format maps to */
        let bpp = if is_color_format(rb.internalformat) {
            gles_surf_bytes_per_pixel(renderbuffer_surf_format(rb.internalformat, rb.samples))
        } else {
            RGBA8_BPP
        };
        if !rb.mem.impl_.is_null() && !storage_holds(&rb.mem, 0, rb.width, rb.height, bpp) {
            return None;
        }
        return Some(Storage {
            mem: (!rb.mem.impl_.is_null()).then_some(MemLoc::Renderbuffer(a.name as usize)),
            w: rb.width,
            h: rb.height,
            internalformat: rb.internalformat,
            samples: rb.samples,
            offset: 0,
        });
    }
    None
}

/// [`attachment_storage`] of a colour attachment of texture `t`, whose
/// layout the back end owns (`o`): layer `a.layer` of level `a.level` is at
/// that level's offset plus the layer's step, and holds one layer step of
/// the storage. A 3D texture's slice past its level's depth is no
/// attachment (ES 3.0.6 4.4.4.2).
fn owned_attachment_storage(
    t: &super::context::GlTexture,
    a: &GlAttachment,
    o: &super::hooks::OwnedLayout,
    internalformat: GLenum,
) -> Option<Storage> {
    let l = a.level as usize;
    if l >= usize::from(o.levels) {
        return None;
    }
    let lv = o.level[l];
    let layers = owned_level_layers(t, l as u32);
    if lv.pitch == 0 || a.layer as u32 >= layers {
        return None;
    }
    let offset = (a.layer as u64 * lv.layer_stride as u64)
        .checked_add(lv.off as u64)
        .filter(|&o| o + lv.layer_stride as u64 <= t.mem.size as u64)
        .and_then(|o| u32::try_from(o).ok())?;
    let (lw, lh) = ((t.width >> l).max(1), (t.height >> l).max(1));
    Some(Storage { mem: Some(MemLoc::Texture(a.name as usize)), w: lw, h: lh, internalformat, samples: 0, offset })
}

/// The depth attachment `a` (the stencil attachment of a framebuffer with
/// no depth) as the depth/stencil surface itself
/// (`GlesDraw::depth_owned_gpu` / `depth_owned_pitch`): when `a` is an image
/// (level, cube face or array layer) of a depth texture whose layout the back
/// end owns (`texture::owned_kind` 2, `GLES_TEXBIND_OWNED_DEPTH`), or a depth
/// or stencil renderbuffer it owns ([`rb_owned_layout`]), the GPU address of
/// that image in the layout and the level's row pitch in bytes; `None` for
/// every other attachment, and for one the storage does not hold.
pub(super) fn depth_owned_place(c: &GlContext, a: &GlAttachment) -> Option<(u64, u32)> {
    if a.type_ == GL_RENDERBUFFER {
        let rb = c.renderbuffer_ref(a.name)?;
        rb_depth_question(rb.internalformat)?;
        let o = rb_owned_layout(rb)?;
        return (rb.mem.gpu != 0 && rb.mem.size >= o.bytes as usize).then_some((rb.mem.gpu, o.level[0].pitch));
    }
    if a.type_ != GL_TEXTURE || a.level < 0 || a.layer < 0 {
        return None;
    }
    let t = c.texture_ref(a.name)?;
    if texture::owned_kind(t) != backend::GLES_TEXBIND_OWNED_DEPTH || t.mem.gpu == 0 {
        return None;
    }
    let o = texture::owned_layout_of(t)?;
    let s = owned_attachment_storage(t, a, &o, GL_DEPTH_COMPONENT)?;
    Some((t.mem.gpu + u64::from(s.offset), o.level[a.level as usize].pitch))
}

/// The layers of level `level` of owned texture `t`: a 3D level's slices,
/// else the texture's layers (6 for a cube).
fn owned_level_layers(t: &super::context::GlTexture, level: u32) -> u32 {
    if t.target == GL_TEXTURE_3D {
        u32::from(t.layers).checked_shr(level).unwrap_or(0).max(1)
    } else {
        u32::from(t.layers.max(1))
    }
}

/// The row pitch in pixels of the level `tw` wide of texture `t` when the
/// back end owns its layout (`hooks::owned_layout`), else `None`.
fn owned_level_pitch(t: &super::context::GlTexture, tw: u32) -> Option<u32> {
    let o = texture::owned_layout_of(t)?;
    let l = (0..usize::from(o.levels)).find(|&l| (t.width >> l).max(1) == tw)?;
    Some(o.level[l].pitch / gles_texfmt_bytes(t.texfmt).max(1))
}

/// Is colour attachment `n` of the bound framebuffer a texture or a colour
/// renderbuffer whose storage layout the back end owns
/// ([`owned_attachment`])? Its image is rendered in that layout
/// (`GlesDraw::target_tiled`) and has no linear CPU view.
pub(super) fn attachment_owned_n(c: &GlContext, n: u8) -> bool {
    attachment_owned_layers_n(c, n) != 0
}

/// The layers of the attached image of colour attachment `n` of the bound
/// framebuffer when its layout is one the back end owns
/// ([`attachment_owned_n`]; `GlesDraw::target_layers`): a texture level's,
/// 1 for a renderbuffer; else 0.
pub(super) fn attachment_owned_layers_n(c: &GlContext, n: u8) -> u32 {
    if c.bound_framebuffer == 0 {
        return 0;
    }
    let Some(a) = c.framebuffer_ref(c.bound_framebuffer).and_then(|fb| color_attachment(fb, n)) else {
        return 0;
    };
    match a.type_ {
        GL_TEXTURE => c
            .texture_ref(a.name)
            .filter(|t| texture::owned_layout_of(t).is_some())
            .map_or(0, |t| owned_level_layers(t, a.level.max(0) as u32)),
        GL_RENDERBUFFER => u32::from(c.renderbuffer_ref(a.name).and_then(rb_owned_layout).is_some()),
        _ => 0,
    }
}

fn is_color_format(f: GLenum) -> bool {
    /* float targets: RGBA8 storage for now. GL_BGRA_EXT is here because a
     * BGRA texture's store IS RGBA8 -- the swap happens once, on upload -- so
     * the PBE writes it like any other colour texture and it is renderable.
     * It is not in is_renderbuffer_color_format: GL_EXT_texture_format_BGRA8888
     * adds a texture format, not renderbuffer storage, which is named by a
     * sized format. */
    matches!(
        f,
        GL_BGRA_EXT
            | GL_BGRA8_EXT
            | GL_RGBA
            | GL_RGBA4
            | GL_RGB5_A1
            | GL_RGB565
            | GL_RGBA8
            | GL_RGB8
            | GL_SRGB8_ALPHA8
            | GL_R8
            | GL_RG8
            | GL_RGBA16F
            | GL_RGB16F
            | GL_RG16F
            | GL_R16F
    ) || is_integer_color_format(f)
        /* ES 3.0 table 3.13: R32F, like RG32F and RGBA32F, is colour-renderable
         * only with GL_EXT_color_buffer_float, which this build does not list
         * (GL_EXT_color_buffer_half_float names the 16F ones alone;
         * docs/notes/es3-float-targets.md section 5). The ES 2.0 report keeps
         * its answer: it refuses the name before it gets here. */
        || (f == GL_R32F && (crate::REPORT_ES2 || r32f_color_renderable()))
        /* RG32F, RGBA32F and R11F_G11F_B10F: the same extension, and a
         * surface the back end draws and reads back */
        || ext_float_color_renderable(f)
        /* ES 3.0 table 3.13: colour-renderable, so renderbuffer storage. In
         * its own 10/10/10/2 surface where the back end renders the class
         * (`rgb10a2_surface`), else held as RGBA8 (eight bits a channel,
         * which the size queries say), as the texture of the name is
         * (es3_formats' fallback class). ES 2.0 has no such name. */
        || (f == GL_RGB10_A2 && !crate::REPORT_ES2)
}

/// Is GL_R32F colour-renderable in this ES 3.0 build: only where
/// GL_EXT_color_buffer_float is listed (none lists it yet), or where a host
/// test stands in for such a build ([`HOST_R32F_RT`]). The rule of the
/// extension's other formats too ([`ext_float_color_renderable`]).
pub(super) fn r32f_color_renderable() -> bool {
    #[cfg(any(test, feature = "host-test"))]
    if HOST_R32F_RT.load(core::sync::atomic::Ordering::Relaxed) {
        return true;
    }
    crate::gl::state::extension_listed("GL_EXT_color_buffer_float")
}

/// Is `t` an unsized GL_RED or GL_RG texture of type GL_FLOAT in an ES 3.0
/// build that does not follow GL_EXT_color_buffer_float
/// ([`r32f_color_renderable`])? Such a texture is no colour attachment: its
/// effective internal format (ES 3.0.6 table 3.2) is R32F or RG32F, not
/// colour-renderable without the extension (dEQP-GLES3 fbo.completeness.
/// renderable.texture.color0.red_float / rg_float). With the extension it is
/// rendered in the RGBA8 store it is held in, as before. The ES 2.0 report
/// keeps its answer (dEQP-GLES2 fbo.completeness's red_float passes there).
fn unsized_float_rg_unrenderable(t: &context::GlTexture) -> bool {
    !crate::REPORT_ES2
        && t.es3_fmt == 0
        && t.type_ == GL_FLOAT
        && matches!(t.format, GL_RED | GL_RG)
        && !r32f_color_renderable()
}

/// Host tests only: the GL core follows GL_EXT_color_buffer_float's rules as
/// if the extension were listed (the host back ends draw nothing, and the
/// extension string is not changed): R32F is a colour target, and so are
/// RG32F, RGBA32F and R11F_G11F_B10F where their surface is drawable too
/// (`backend::HOST_FLOAT_RT_FORMATS` stands in for that). Off unless a test
/// sets it; `reset_for_tests` turns it off again.
#[cfg(any(test, feature = "host-test"))]
pub static HOST_R32F_RT: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// The surface of a format GL_EXT_color_buffer_float makes colour-renderable
/// beyond R32F and the 16F ones (`GLES_SURF_FLOAT_FIRST ..= _LAST`).
pub(super) fn ext_float_surf_format(f: GLenum) -> Option<u8> {
    match f {
        GL_RG32F => Some(GLES_SURF_RG32F),
        GL_RGBA32F => Some(GLES_SURF_RGBA32F),
        GL_R11F_G11F_B10F => Some(GLES_SURF_R11F_G11F_B10F),
        _ => None,
    }
}

/// Is RG32F, RGBA32F or R11F_G11F_B10F colour-renderable (ES 3.0.6 table 3.13
/// with EXT_color_buffer_float)? Only in an ES 3.0 build that follows the
/// extension ([`r32f_color_renderable`]) on a back end that draws and reads
/// back the format's surface ([`backend::rt_format_drawable`]); the claim
/// itself needs all three (`backend::color_buffer_float_capable`).
pub(super) fn ext_float_color_renderable(f: GLenum) -> bool {
    !crate::REPORT_ES2
        && ext_float_surf_format(f).is_some_and(|s| r32f_color_renderable() && backend::rt_format_drawable(s))
}

/// An RG32F, RGBA32F or R11F_G11F_B10F texture as a colour attachment: its
/// sized format and the surface it is drawn as, where the texel class holds
/// the surface's layout and the format is colour-renderable
/// ([`ext_float_color_renderable`]); None for any other texture (a depth
/// texture, whose class is R32F, never matches). RGBA32F needs its own
/// 16-byte class (`texture.rs` `rgba32f_own_class`), not the halves it is
/// otherwise held as; RG32F is held in that class too (es3_formats `F32_ST`)
/// and is drawn as the RGBA32F surface with its two channels written
/// ([`fb_target_channel_mask_n`]), the store's blue and alpha left at the 0
/// and 1 the upload put there; R11F_G11F_B10F in its packed word.
fn ext_float_texture(t: &context::GlTexture) -> Option<(GLenum, u8)> {
    let f = super::es3_formats::by_index(t.es3_fmt)?.internalformat;
    let surf = match (f, t.texfmt) {
        (GL_RGBA32F | GL_RG32F, GLES_TEXFMT_RGBA32F) => GLES_SURF_RGBA32F,
        (GL_R11F_G11F_B10F, GLES_TEXFMT_R11G11B10F) => GLES_SURF_R11F_G11F_B10F,
        _ => return None,
    };
    (ext_float_color_renderable(f) && backend::rt_format_drawable(surf)).then_some((f, surf))
}

/// The surface (`GLES_SURF_*`) of an ES 3.0 integer colour format, by its GL
/// name, in any build (the ES 2.0 report refuses the formats elsewhere).
fn integer_surf_format(f: GLenum) -> Option<u8> {
    use backend::*;
    Some(match f {
        GL_R8I => GLES_SURF_R8I,
        GL_R8UI => GLES_SURF_R8UI,
        GL_R16I => GLES_SURF_R16I,
        GL_R16UI => GLES_SURF_R16UI,
        GL_R32I => GLES_SURF_R32I,
        GL_R32UI => GLES_SURF_R32UI,
        GL_RG8I => GLES_SURF_RG8I,
        GL_RG8UI => GLES_SURF_RG8UI,
        GL_RG16I => GLES_SURF_RG16I,
        GL_RG16UI => GLES_SURF_RG16UI,
        GL_RG32I => GLES_SURF_RG32I,
        GL_RG32UI => GLES_SURF_RG32UI,
        GL_RGBA8I => GLES_SURF_RGBA8I,
        GL_RGBA8UI => GLES_SURF_RGBA8UI,
        GL_RGBA16I => GLES_SURF_RGBA16I,
        GL_RGBA16UI => GLES_SURF_RGBA16UI,
        GL_RGBA32I => GLES_SURF_RGBA32I,
        GL_RGBA32UI => GLES_SURF_RGBA32UI,
        GL_RGB10_A2UI => GLES_SURF_RGB10_A2UI,
        _ => return None,
    })
}

/// The colour-renderable integer formats of ES 3.0 (table 3.13: R8I .. RGBA32UI
/// and RGB10_A2UI). An ES 2.0-reporting build has none of them.
fn is_integer_color_format(f: GLenum) -> bool {
    !crate::REPORT_ES2 && integer_surf_format(f).is_some()
}

/// What a colour image of this format holds, as glClearBuffer and glReadPixels
/// must tell apart (ES 3.0 4.2.3, 4.3.2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ColorKind {
    /// Fixed point or floating point.
    Float,
    Int,
    Uint,
}

/// The kind of a colour format, from its internal format.
pub fn color_kind(internalformat: GLenum) -> ColorKind {
    match integer_surf_format(internalformat).and_then(gles_surf_int_layout) {
        Some(l) if l.signed => ColorKind::Int,
        Some(_) => ColorKind::Uint,
        None => ColorKind::Float,
    }
}

/// The colour formats renderbuffer storage is named by. GL names renderbuffer
/// storage with a SIZED format; the unsized base formats (GL_RGBA and the
/// rest) belong to textures, and a texture attachment reports one, so
/// [`is_color_format`] above keeps them and this predicate does not. Folding
/// the two together would make every render-to-texture framebuffer
/// incomplete.
fn is_renderbuffer_color_format(f: GLenum) -> bool {
    /* GL_SRGB8_ALPHA8 is renderbuffer storage in ES 3.0 and in ES 2.0 only
     * with GL_EXT_sRGB or GL_EXT_sRGB_write_control. The ES 2.0 surface
     * claims neither (the sRGB surface is ES 3.0's, docs/es3/srgb.md), so
     * there the name is not renderbuffer storage, and a framebuffer built
     * on one is not complete. glTexImage2D refuses the same name for the
     * same reason. */
    if crate::REPORT_ES2 && f == GL_SRGB8_ALPHA8 {
        return false;
    }
    is_color_format(f) && f != GL_RGBA
}

/// The surface (`GLES_SURF_*`) a colour renderbuffer of this format is stored
/// and rendered as.
///
/// The half-float names share one surface: GL_RGB16F and GL_RG16F keep four
/// half-float channels like GL_RGBA16F and the channels the format does not
/// have are ignored, exactly as GL_RGB565 keeps RGBA8. Everything with eight
/// bits or fewer a channel is RGBA8888.
///
/// The renderbuffer used to be RGBA8888 whatever was asked for, float names
/// included, so a GL_RGBA16F renderbuffer was rendered and read back as
/// eight-bit unorm while `GL_RENDERBUFFER_INTERNAL_FORMAT` said otherwise.
///
/// `samples` is its GL_RENDERBUFFER_SAMPLES (0 for a texture's image): it
/// decides GL_RGB10_A2 alone ([`rgb10a2_renderbuffer_surface`]).
pub(super) fn renderbuffer_surf_format(internalformat: GLenum, samples: u8) -> u8 {
    match internalformat {
        GL_RGBA16F | GL_RGB16F | GL_RG16F => GLES_SURF_RGBA16F,
        GL_R16F => GLES_SURF_R16F,
        GL_R32F => GLES_SURF_R32F,
        /* ES 3.0 only: the ES 2.0 report has no such renderbuffer
         * (`is_renderbuffer_color_format`) */
        GL_SRGB8_ALPHA8 if !crate::REPORT_ES2 => GLES_SURF_SRGB8_A8,
        /* the 10/10/10/2 word where the back end renders it, RGBA8888 (two
         * bits of each colour lost, alpha widened) elsewhere */
        GL_RGB10_A2 if rgb10a2_renderbuffer_surface(samples) => GLES_SURF_RGB10_A2,
        f if is_integer_color_format(f) => integer_surf_format(f).unwrap_or(GLES_SURF_RGBA8888),
        /* RG32F, RGBA32F and R11F_G11F_B10F in their own surfaces, only
         * where GL_EXT_color_buffer_float makes them renderbuffer storage */
        f if ext_float_color_renderable(f) => ext_float_surf_format(f).unwrap_or(GLES_SURF_RGBA8888),
        _ => GLES_SURF_RGBA8888,
    }
}

fn is_depth_format(f: GLenum) -> bool {
    matches!(
        f,
        GL_DEPTH_COMPONENT16
            | GL_DEPTH_COMPONENT24
            | GL_DEPTH_COMPONENT32F
            | GL_DEPTH24_STENCIL8
            | GL_DEPTH32F_STENCIL8
    )
}

fn is_stencil_format(f: GLenum) -> bool {
    matches!(f, GL_STENCIL_INDEX8 | GL_DEPTH24_STENCIL8 | GL_DEPTH32F_STENCIL8)
}

/// `a` is a depth or stencil renderbuffer whose storage the back end owns
/// ([`rb_owned_layout`]) and that has none: glRenderbufferStorage was
/// GL_OUT_OF_MEMORY. The attachment is incomplete, as a colour one without
/// storage is. Where the back end keeps the plane itself a renderbuffer
/// never has storage, and is complete without.
fn depth_storage_lost(c: &GlContext, a: &GlAttachment) -> bool {
    a.type_ == GL_RENDERBUFFER
        && c.renderbuffer_ref(a.name).is_some_and(|rb| {
            rb.mem.impl_.is_null() && rb_depth_question(rb.internalformat).is_some() && rb_owned_layout(rb).is_some()
        })
}

pub(super) fn check_status(c: &GlContext, fb: &GlFramebuffer) -> GLenum {
    let (mut cw, mut ch) = (0u32, 0u32);
    let mut any = false;

    if fb.color.type_ != GL_NONE {
        match attachment_storage(c, &fb.color) {
            Some(s) if s.mem.is_some() && is_color_format(s.internalformat) => {
                cw = s.w;
                ch = s.h;
                any = true;
            }
            _ => return GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT,
        }
    }
    /* Colour attachments 1..: each is attachment complete as attachment 0
     * is (ES 2.0.25 4.4.5 with GL_NV_fbo_color_attachments; ES 3.0.6
     * 4.4.4.1: "If attachment is COLOR_ATTACHMENTi, then image must have a
     * color-renderable internal format"). The same-size rule is ES 2.0's
     * ("All attached images have the same width and height.
     * FRAMEBUFFER_INCOMPLETE_DIMENSIONS"); ES 3.0 4.4.4.2 says that token
     * "cannot be generated by an OpenGL ES 3.0 implementation", so the ES
     * 3.0 surface does not apply it here. Before, these attachments were
     * never looked at, and an incomplete, unrenderable or other-sized one
     * gave GL_FRAMEBUFFER_COMPLETE. */
    for a in fb.color_n.iter().filter(|a| a.type_ != GL_NONE) {
        match attachment_storage(c, a) {
            Some(s) if s.mem.is_some() && is_color_format(s.internalformat) => {
                if !slot_pitch_ok(c, &s) {
                    return GL_FRAMEBUFFER_UNSUPPORTED;
                }
                if crate::REPORT_ES2 && any && (s.w != cw || s.h != ch) {
                    return GL_FRAMEBUFFER_INCOMPLETE_DIMENSIONS;
                }
                if !any {
                    (cw, ch) = (s.w, s.h);
                }
                any = true;
            }
            _ => return GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT,
        }
    }
    /* Depth and stencil images need not be the colour's size in ES 3.0
     * (4.4.4.2 has no size rule; the back ends are told the depth size
     * apart, `GlesDraw::ds_w`, and render the intersection): dEQP
     * fbo.completeness.size.distinct. ES 2.0 requires one size. */
    if fb.depth.type_ != GL_NONE {
        match attachment_storage(c, &fb.depth) {
            Some(s) if is_depth_format(s.internalformat) && !depth_storage_lost(c, &fb.depth) => {
                if crate::REPORT_ES2 && any && (s.w != cw || s.h != ch) {
                    return GL_FRAMEBUFFER_INCOMPLETE_DIMENSIONS;
                }
                cw = s.w;
                ch = s.h;
                any = true;
            }
            _ => return GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT,
        }
    }
    if fb.stencil.type_ != GL_NONE {
        match attachment_storage(c, &fb.stencil) {
            Some(s) if is_stencil_format(s.internalformat) && !depth_storage_lost(c, &fb.stencil) => {
                if crate::REPORT_ES2 && any && (s.w != cw || s.h != ch) {
                    return GL_FRAMEBUFFER_INCOMPLETE_DIMENSIONS;
                }
                any = true;
            }
            _ => return GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT,
        }
    }
    if !any {
        return GL_FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT;
    }
    /* ES 3.0 4.4.4.2: every attached renderbuffer has the same
     * GL_RENDERBUFFER_SAMPLES, and that is 0 when a texture is attached too
     * (an ES 2.0 report records no sample count, see `renderbuffer_storage`) */
    if attached_samples(c, fb).is_none() {
        return GL_FRAMEBUFFER_INCOMPLETE_MULTISAMPLE;
    }
    /* ES 3.0 4.4.4.2: "the depth and stencil attachments, if present, are
     * the same image" (GL_EXT_separate_depth_stencil, which would lift it,
     * is not claimed), else GL_FRAMEBUFFER_UNSUPPORTED, whatever colour
     * attachments there are (dEQP attachment_combinations). ES 2.0 allows
     * separate images where the GPU renders them
     * (`backend::SEPARATE_DEPTH_STENCIL`; the GC7000 does not, as Mesa's
     * etnaviv answers it). */
    if (!crate::REPORT_ES2 || !crate::backend::SEPARATE_DEPTH_STENCIL)
        && fb.depth.type_ != GL_NONE
        && fb.stencil.type_ != GL_NONE
        && (fb.depth.type_, fb.depth.name, fb.depth.level, fb.depth.layer)
            != (fb.stencil.type_, fb.stencil.name, fb.stencil.level, fb.stencil.layer)
    {
        return GL_FRAMEBUFFER_UNSUPPORTED;
    }
    /* No colour attachment 0. A framebuffer with no colour attachment at
     * all (glmark2's shadow pass) is the backend's question: complete where
     * it draws without one (backend::DEPTH_ONLY_TARGETS, which each backend
     * declares), GL_FRAMEBUFFER_UNSUPPORTED where it does not (ES 2.0 4.4.5).
     * One with colour only on attachments 1.. stays unsupported in ES 2.0;
     * ES 3.0 asks nothing of attachment 0 (4.4.4.2), so it is complete there:
     * a draw whose draw buffer names one of its attachments 1.. renders into
     * that attachment (`frame_attachment`; glReadPixels reading it is the
     * read-buffer item's). */
    if fb.color.type_ == GL_NONE
        && !(crate::backend::DEPTH_ONLY_TARGETS && is_depth_stencil_only(fb))
        && (crate::REPORT_ES2 || !fb.color_n.iter().any(|a| a.type_ != GL_NONE))
    {
        return GL_FRAMEBUFFER_UNSUPPORTED;
    }
    /* PowerVR: the colour targets a draw writes must fit the pixel's four
     * 32-bit output registers (pvr_output_budget_ok) */
    #[cfg(feature = "gpu-powervr")]
    if !pvr_output_budget_ok(c, fb) {
        return GL_FRAMEBUFFER_UNSUPPORTED;
    }
    /* GC7000UL: every colour target a draw writes has one layout, and a 4x
     * list with a 16F target is one the core draws (gc_colour_list_ok) */
    #[cfg(feature = "gpu-vivante")]
    if !gc_colour_list_ok(c, fb) {
        return GL_FRAMEBUFFER_UNSUPPORTED;
    }
    GL_FRAMEBUFFER_COMPLETE
}

/// Do the colour targets a draw into `fb` writes fit the PowerVR pixel's
/// four 32-bit output registers (docs/notes/mrt4-v3d-pvr.md section 2.3,
/// docs/notes/pvr-mrt4-budget.md)? The walk is the back end's end-of-tile
/// emit loop (`pvr::backend::flush`, `out_reg_walk`): slots in draw-buffer
/// order up to the last one that writes, each written slot taking its
/// format's dwords (`surf_out_dwords` of the attachment's own surface,
/// [`renderbuffer_surf_format`]: RGBA8-class, sRGB (drawn as RGBA8 bytes
/// beside others), R32F/I/UI, RG16I/UI one, RGBA16F/RG16F/RGB16F, RG32*,
/// RGBA16I/UI two, RGBA32* four; a 64-bit one on an even register), a slot
/// that writes nothing (a GL_NONE draw buffer before a written one, leading
/// ones included: `out_shift`) one register.
///
/// Which attachments count: only those the CURRENT draw-buffer list names
/// (`i < num_draw_buf && draw_buf[i] >= 0`), not every attached one. A
/// fresh object's list is COLOR_ATTACHMENT0, NONE, NONE, NONE
/// (`FRAMEBUFFER_ZERO`, `num_draw_buf` 1; fbo-db-default), so four attached
/// attachments are budgeted on attachment 0 alone until `glDrawBuffers`
/// names more: that is the registers a draw really uses, and `num_draw_buf`
/// 0 is no longer a "never called" case that could mean "all". ES 3.0
/// lets an implementation answer UNSUPPORTED for any reason, but the answer
/// then changes with glDrawBuffers; it is evaluated each time
/// glCheckFramebufferStatus runs, and a draw or clear checks completeness
/// when it runs, so the status is re-evaluated at draw time after any
/// glDrawBuffers. Counting all attached ones would instead refuse a
/// framebuffer whose default list draws fine.
///
/// Only a list that reaches the fourth slot (RC14's fourth draw buffer, so
/// only where `backend::draw_targets()` is four) is held to it: a
/// four-target layout `mrt_layout::register_layout` refuses would be drawn
/// short (the back end stops emitting at the first target past register 3),
/// so it is GL_FRAMEBUFFER_UNSUPPORTED and a draw or clear into it is
/// refused as an incomplete framebuffer. A list of up to three keeps the
/// back end's own answers: the last target from a tile buffer (`eot3_tb`,
/// three RGBA16F), an integer target beside others refused by name for a
/// draw while its clears and blits are drawn (tests/es3_pvr_int_mixed_gl.rs,
/// tests/es3_blit_int_tex.rs).
///
/// Not held to it either, a list past the registers that the back end draws
/// with its last targets stored to tile buffers and loaded back by the
/// end-of-tile program (`mrt_layout::layout`'s `eot4_tb`, `eot4_tb2`,
/// `eot4_tb3`, and `eot3_tb`, `eot3_tb12` with a GL_NONE draw buffer among
/// the four). Which lists those are is the back end's answer,
/// `pvr::target_keys::spilled_slots_drawn`, from the rule its draw and the
/// key of the draw's program use (`pvr::target_keys::slot_target_keys`): one
/// integer layout on every slot (dEQP's shader executor; tests/pvr_int_spill.rs),
/// a mix with a mixed key (plan #325 item mrt4-budget-lift;
/// tests/es3_mrt4_spill_pvr.rs), and such a mix around a GL_NONE draw buffer
/// that stays in the registers (tests/pvr_output_budget.rs). ES 3.0.6
/// section 4.4.4 requires every combination of the required colour-renderable
/// formats on up to MAX_COLOR_ATTACHMENTS attachments; what stays
/// GL_FRAMEBUFFER_UNSUPPORTED (section 4.4.4.2) is listed there with the
/// reason.
#[cfg(feature = "gpu-powervr")]
fn pvr_output_budget_ok(c: &GlContext, fb: &GlFramebuffer) -> bool {
    use crate::pvr::mrt_layout;

    let slots = context::max_draw_buffers().min(mrt_layout::MAX_TARGETS);
    if slots < mrt_layout::MAX_TARGETS {
        /* three draw buffers (the default count): no list reaches the fourth */
        return true;
    }
    let mut dwords = [1u8; mrt_layout::MAX_TARGETS];
    let mut surfs = [None; mrt_layout::MAX_TARGETS];
    let mut used = 0usize;
    for (i, d) in dwords.iter_mut().enumerate().take(slots) {
        let writes = i < fb.num_draw_buf as usize && fb.draw_buf[i] >= 0;
        let Some(a) = color_attachment(fb, i as u8).filter(|a| writes && a.type_ != GL_NONE) else { continue };
        let Some(st) = attachment_storage(c, a) else { continue };
        let surf = renderbuffer_surf_format(st.internalformat, st.samples);
        /* an sRGB attachment of several is drawn as RGBA8 bytes the PBE
         * encodes, one register (`srgb_beside_other_as_rgba8`,
         * `srgb_targets_as_rgba8`); alone it fits either way */
        *d = if backend::gles_surf_is_srgb(surf) {
            1
        } else {
            crate::pvr::backend::surf_out_dwords(surf).clamp(1, mrt_layout::OUTPUT_REGS as u32) as u8
        };
        surfs[i] = Some(surf);
        used = i + 1;
    }
    if used < mrt_layout::MAX_TARGETS || mrt_layout::register_layout(&dwords).is_ok() {
        return true;
    }
    /* past the registers: complete where the back end draws the list with
     * its last targets through tile buffers */
    crate::pvr::target_keys::spilled_slots_drawn(&surfs)
}

/// Can the GC7000UL draw the colour targets the CURRENT draw-buffer list of
/// `fb` names (the attachments that count are those of
/// `pvr_output_budget_ok`: the answer changes with glDrawBuffers, and a draw
/// or clear asks again when it runs)? Four kinds of list it cannot
/// (issue #24, docs/notes/gc-tiled-storage.md):
///
/// 1. A linear external image (an EGLImage of an application's or a native
///    buffer, not one that shares an owned texture's tiles) beside a target
///    whose tiled layout the back end owns ([`owned_attachment`]). The pixel
///    engine has one layout switch for every target of a draw (PE_LOGIC_OP
///    SINGLE_BUFFER), and the external image's rows are its owner's: they
///    cannot be made tiles.
/// 2. A multisampled list with a half-float target, unless there is no depth
///    or stencil image and the targets are all of the RGBA16F surface
///    (RGBA16F, RGB16F, RG16F) or all R16F. The resolve engine averages no
///    half-float format, so such a list is drawn single-sampled: a
///    multisampled depth image cannot be beside it, half-float targets are
///    owned tiles of one sample a pixel ([`rb_ms_colour_owned`]), and every
///    other target holds its samples ([`rb_ms_colour_samples`]), which a
///    single-sampled draw must not write one a pixel over.
///
/// 3. A linear external image beside an owned depth or stencil image
///    ([`external_render_image`]) that its render resource cannot serve:
///    more than one colour target in the list (the draw names one resource),
///    or storage that is no EGLImage's, which has nowhere to hold the
///    resource ([`ExternalRender::copies`]).
/// 4. One renderbuffer that holds its samples ([`rb_ms_colour_samples`]) on
///    two of the draw buffers ([`ms_image_twice`]): the back end draws 4x
///    samples through one draw buffer an image. ES 3.0.6 allows the
///    attachment itself (writes of two outputs into one image are undefined,
///    section 4.2.1), so the image on one draw buffer and on a point that is
///    no draw buffer stays complete. One sample a pixel is drawn twice.
///
/// GL_FRAMEBUFFER_UNSUPPORTED is the answer for a combination of images the
/// implementation does not draw (ES 3.0.6 4.4.4.2); the combinations 4.4.4
/// and 4.4.4.3 require are of the required renderable formats, which the
/// half floats are not, in storage GL made itself; one image on two draw
/// buffers is not among them either, as its values are undefined. A
/// multisampled list of distinct images without a half-float target, one
/// with the required RGB10_A2 included, is never refused here. Nor is any
/// for its images' sizes: the back end draws
/// the area they share. With every draw buffer GL_NONE no colour image
/// counts, a half float beside depth included: the back end leaves it out
/// (tests/gc_ms_mixed_targets.rs walks the lists).
#[cfg(feature = "gpu-vivante")]
fn gc_colour_list_ok(c: &GlContext, fb: &GlFramebuffer) -> bool {
    let listed = || {
        (0..CAP_COLOR_ATTACHMENTS.min(fb.num_draw_buf as usize))
            .filter(|&i| fb.draw_buf[i] >= 0)
            .filter_map(|i| color_attachment(fb, i as u8))
            .filter(|a| a.type_ != GL_NONE)
    };
    if listed().any(|a| linear_external(c, a)) && listed().any(|a| owned_attachment(c, a).is_some()) {
        return false;
    }
    /* rule 3: the render resource of a linear external image beside an
     * owned depth or stencil image, and the two copies that serve it */
    let render = |a: &GlAttachment| external_render_image(c, fb, a);
    if listed().count() > 1 && listed().any(|a| render(a).is_some()) {
        return false;
    }
    /* ...whatever the list says of it: a draw with no draw buffer still has
     * it as its frame's target (`frame_attachment`) */
    if (0..CAP_COLOR_ATTACHMENTS)
        .filter_map(|i| color_attachment(fb, i as u8))
        .any(|a| render(a).is_some_and(|i| !i.copies()))
    {
        return false;
    }
    if attached_samples(c, fb).unwrap_or(0) <= 1 {
        return true;
    }
    let surf =
        |a: &GlAttachment| attachment_storage(c, a).map(|s| renderbuffer_surf_format(s.internalformat, s.samples));
    let Some(half) = listed().filter_map(surf).find(|&s| matches!(s, GLES_SURF_RGBA16F | GLES_SURF_R16F)) else {
        return !ms_image_twice(c, listed());
    };
    fb.depth.type_ == GL_NONE && fb.stencil.type_ == GL_NONE && listed().filter_map(surf).all(|s| s == half)
}

/// Is one renderbuffer that holds its samples ([`rb_ms_colour_samples`]) at
/// two of the points `listed`? Only a renderbuffer has samples, and one with
/// them is no EGLImage's sibling, so its name is the image.
#[cfg(feature = "gpu-vivante")]
fn ms_image_twice<'a>(c: &GlContext, listed: impl Iterator<Item = &'a GlAttachment>) -> bool {
    let mut seen = [0; CAP_COLOR_ATTACHMENTS];
    listed
        .filter(|a| a.type_ == GL_RENDERBUFFER)
        .filter(|a| {
            c.renderbuffer_ref(a.name)
                .is_some_and(|rb| rb_ms_colour_samples(rb.internalformat, rb.samples) && rb_owned_layout(rb).is_some())
        })
        .enumerate()
        .any(|(n, a)| {
            let again = seen[..n].contains(&a.name);
            seen[n] = a.name;
            again
        })
}

/// Is attachment `a` an external image (an EGLImage's storage) in linear
/// rows, not one that shares an owned texture's or renderbuffer's tiled
/// resource (`GlTexture::external_tiled`, `GlRenderbuffer::external_tiled`)?
#[cfg(feature = "gpu-vivante")]
fn linear_external(c: &GlContext, a: &GlAttachment) -> bool {
    match a.type_ {
        GL_TEXTURE => c.texture_ref(a.name).is_some_and(|t| t.external && !t.external_tiled),
        GL_RENDERBUFFER => c.renderbuffer_ref(a.name).is_some_and(|rb| rb.external && !rb.external_tiled),
        _ => false,
    }
}

/// A colour image in linear rows that a draw into `fb` renders through a
/// render resource ([`external_render_image`]): the image's memory and
/// size.
#[derive(Clone, Copy)]
pub(super) struct ExternalRender {
    pub(super) mem: OsalGpuMem,
    pub(super) w: u32,
    pub(super) h: u32,
}

impl ExternalRender {
    /// The layout of the render resource: one 2D level of the image's size
    /// in the layout the back end owns for RGBA8 texels (the GC7000's
    /// 4x4-tiled level, 16x4 padded), as a colour renderbuffer's
    /// ([`rb_owned_layout`]).
    pub(super) fn layout(&self) -> Option<super::hooks::OwnedLayout> {
        let o = super::hooks::owned_layout(backend::GLES_TEXTYPE_2D, GLES_TEXFMT_RGBA8, self.w, self.h, 1, 1)?;
        (o.levels == 1 && o.level[0].pitch != 0).then_some(o)
    }

    /// Can the back end copy the image into its render resource and back?
    /// The GC7000's resolve engine copies windows of 16 x 4 pixels
    /// (`msaa_hw::gc::rs_resolvable`), and the image's rows have no padding
    /// to widen one into: an image of another size goes through a temporary
    /// the CPU copies, which needs a CPU view of the rows. The resource is
    /// held by the image's EGLImage record (`egl::image_render_resource`),
    /// so storage without one has none.
    #[cfg(feature = "gpu-vivante")]
    pub(super) fn copies(&self) -> bool {
        (yakogl_core::msaa_hw::gc::rs_resolvable(self.w, self.h) || !self.mem.cpu.is_null())
            && self.layout().is_some()
            && super::egl::image_storage_linear(&self.mem)
    }
}

/// Colour attachment `a` of `fb` as an image a draw renders through a
/// render resource: an external image (an EGLImage's storage) in linear
/// rows, in a framebuffer whose depth or stencil attachment is an image the
/// back end owns ([`depth_owned_place`]). The GC7000's pixel engine has one
/// layout switch for the colour and the depth surface of a draw (PE_LOGIC_OP
/// SINGLE_BUFFER): with the value of linear colour rows it writes depth in
/// rows too, where the owned depth image is read super-tiled by the
/// sampler, a blit and the CPU. So the draw goes into a tiled resource of
/// the image's size, which the back end copies from and to the image's rows
/// (`GlesDraw::target_resolve_gpu`; issue #24,
/// docs/notes/gc-tiled-storage.md; Mesa etnaviv's
/// `etna_resource_get_render_compatible`). `None` for every other
/// attachment, without a depth or stencil image, and on a back end that
/// owns no layout.
pub(super) fn external_render_image(c: &GlContext, fb: &GlFramebuffer, a: &GlAttachment) -> Option<ExternalRender> {
    let image =
        match a.type_ {
            GL_TEXTURE => {
                let t = c.texture_ref(a.name).filter(|t| t.external && !t.external_tiled)?;
                (a.level == 0 && a.layer == 0 && gles_texfmt_bytes(t.texfmt) == RGBA8_BPP)
                    .then_some(ExternalRender { mem: t.mem, w: t.width, h: t.height })?
            }
            GL_RENDERBUFFER => {
                let rb = c.renderbuffer_ref(a.name).filter(|rb| rb.external && !rb.external_tiled)?;
                ExternalRender { mem: rb.mem, w: rb.width, h: rb.height }
            }
            _ => return None,
        };
    [&fb.depth, &fb.stencil]
        .into_iter()
        .any(|ds| ds.type_ != GL_NONE && depth_owned_place(c, ds).is_some())
        .then_some(image)
}

/// The render resource of the frame's own colour target, attachment `n` of
/// the bound framebuffer, when it is drawn through one
/// ([`external_render_image`]): the resource's GPU address and its row
/// pitch in pixels. Allocated by the first draw that asks
/// (`egl::image_render_resource`); `None` for every other target and
/// without memory, which fails the draw.
pub(super) fn external_render_n(c: &GlContext, n: u8) -> Option<Result<(u64, u32), ()>> {
    let fb = c.framebuffer_ref(c.bound_framebuffer).filter(|_| c.bound_framebuffer != 0)?;
    let image = external_render_image(c, fb, color_attachment(fb, n)?)?;
    let resource = image
        .layout()
        .and_then(|o| Some((super::egl::image_render_resource(&image.mem, &o)?, o.level[0].pitch / RGBA8_BPP)));
    Some(resource.ok_or(()))
}

/// The one sample count of `fb`'s attached images (a texture's is 0, a
/// renderbuffer's its GL_RENDERBUFFER_SAMPLES), 0 with nothing attached;
/// None when two differ (GL_FRAMEBUFFER_INCOMPLETE_MULTISAMPLE,
/// [`msaa::attachments_complete`]).
pub(super) fn attached_samples(c: &GlContext, fb: &GlFramebuffer) -> Option<u8> {
    let counts = || {
        attachment_points(fb).filter(|a| a.type_ != GL_NONE).map(|a| {
            if a.type_ == GL_RENDERBUFFER {
                c.renderbuffer_ref(a.name).map_or(0, |rb| u32::from(rb.samples))
            } else {
                0
            }
        })
    };
    if !msaa::attachments_complete(counts()) {
        return None;
    }
    Some(counts().next().unwrap_or(0) as u8)
}

/// GL_SAMPLES of the bound (draw) framebuffer object: the sample count of
/// its images when it is complete, else 0 (GL_SAMPLE_BUFFERS is 1 when this
/// is). Never above 0 in an ES 2.0 report, which records no counts.
pub fn framebuffer_samples(c: &GlContext) -> u8 {
    c.framebuffer_ref(c.bound_framebuffer)
        .filter(|_| c.bound_framebuffer != 0)
        .filter(|fb| check_status(c, fb) == GL_FRAMEBUFFER_COMPLETE)
        .and_then(|fb| attached_samples(c, fb))
        .unwrap_or(0)
}

/// `GlesDraw::samples` of a draw into the bound (draw) framebuffer: the
/// window's `default_samples`, or for a framebuffer object the count its
/// attachments share ([`attached_samples`], the GL_RENDERBUFFER_SAMPLES
/// stored for a renderbuffer, 0 for a texture), at least 1
/// ([`msaa::draw_samples`]). A draw only reaches the back end through a
/// complete framebuffer, so the counts agree; mixed ones draw 1.
pub(super) fn draw_samples(c: &GlContext) -> u8 {
    if c.bound_framebuffer == 0 {
        return c.default_samples;
    }
    let attached = c.framebuffer_ref(c.bound_framebuffer).and_then(|fb| attached_samples(c, fb)).unwrap_or(0);
    msaa::draw_samples(attached)
}

/// No colour attachment at all, and a depth or stencil one.
fn is_depth_stencil_only(fb: &GlFramebuffer) -> bool {
    fb.color.type_ == GL_NONE
        && fb.color_n.iter().all(|a| a.type_ == GL_NONE)
        && (fb.depth.type_ != GL_NONE || fb.stencil.type_ != GL_NONE)
}

/// The bound framebuffer is complete and has no colour attachment
/// ([`is_depth_stencil_only`]): a draw into it goes to the backend with no
/// colour target (backend::DEPTH_ONLY_TARGETS). Its size is the depth (else
/// stencil) attachment's.
pub fn fb_depth_stencil_only_size(c: &GlContext) -> Option<(u32, u32)> {
    if !crate::backend::DEPTH_ONLY_TARGETS || c.bound_framebuffer == 0 {
        return None;
    }
    let fb = c.framebuffer_ref(c.bound_framebuffer)?;
    if !is_depth_stencil_only(fb) || check_status(c, fb) != GL_FRAMEBUFFER_COMPLETE {
        return None;
    }
    let a = if fb.depth.type_ != GL_NONE { &fb.depth } else { &fb.stencil };
    attachment_storage(c, a).map(|s| (s.w, s.h)).filter(|&(w, h)| w != 0 && h != 0)
}

/// The size of framebuffer object `fb` (ES 3.0 4.4.4.2 has no same-size
/// rule; rendering "will be limited to the largest area that can fit in all
/// of the attachments"): the smallest width and the smallest height over
/// its depth and stencil images and the colour attachments its draw buffers
/// write. An attachment no draw buffer names (or one whose draw buffer is
/// GL_NONE) is written by nothing and is no size, as the V3D's frame rule
/// pins it (docs/notes/v3d-mrt-sizes.md, tests/es3_mrt4_sizes_v3d.rs).
/// The colour of a blit is limited to it (`blit::blit_framebuffer`). A
/// draw or a clear hands the back end each image's own size instead
/// (`GlesDraw::target_w/h` is the frame attachment's storage, `targets[k]`
/// and `ds_w/h` the others'): the back ends lay each image out by those
/// sizes and render their intersection themselves. glReadPixels reads the
/// read buffer's own image (past the framebuffer is undefined). None with
/// nothing that counts attached.
pub(super) fn fb_extent(c: &GlContext, fb: &GlFramebuffer) -> Option<(u32, u32)> {
    let written = |n: usize| n < fb.num_draw_buf as usize && fb.draw_buf[n] >= 0;
    let colours = core::iter::once(&fb.color).chain(fb.color_n.iter()).enumerate();
    colours
        .filter(|&(n, _)| written(n))
        .map(|(_, a)| a)
        .chain([&fb.depth, &fb.stencil])
        .filter(|a| a.type_ != GL_NONE)
        .filter_map(|a| attachment_storage(c, a))
        .map(|s| (s.w, s.h))
        .reduce(|(w, h), (sw, sh)| (w.min(sw), h.min(sh)))
}

/// `w` x `h` of an image of framebuffer `name` cut to the framebuffer's
/// size ([`fb_extent`]); the window (0) is one image and keeps its own. The
/// image's row pitch stays its own width's: only the region shrinks.
pub(super) fn clip_to_extent(c: &GlContext, name: GLuint, w: u32, h: u32) -> (u32, u32) {
    if name == 0 {
        return (w, h);
    }
    match c.framebuffer_ref(name).and_then(|fb| fb_extent(c, fb)) {
        Some((ew, eh)) => (w.min(ew), h.min(eh)),
        None => (w, h),
    }
}

/// Colour attachment `n` of a framebuffer object: 0 is the frame's own
/// colour attachment, 1.. is `GL_COLOR_ATTACHMENTn` (`color_n[n-1]`).
fn color_attachment(fb: &GlFramebuffer, n: u8) -> Option<&GlAttachment> {
    if n == 0 {
        Some(&fb.color)
    } else {
        fb.color_n.get(n as usize - 1)
    }
}

/// The surface format (`GLES_SURF_*`) of the bound framebuffer's colour target.
pub fn fb_target_format(c: &GlContext) -> u8 {
    fb_target_format_n(c, 0)
}

/// [`fb_target_format`] for colour attachment `n` ([`color_attachment`]):
/// its own surface, so a draw whose frame target is an attachment past the
/// first (`frame_attachment`) gets the format it renders into.
pub fn fb_target_format_n(c: &GlContext, n: u8) -> u8 {
    if c.bound_framebuffer == 0 {
        return c.default_format;
    }
    if let Some(fb) = c.framebuffer_ref(c.bound_framebuffer) {
        let Some(a) = color_attachment(fb, n) else { return GLES_SURF_RGBA8888 };
        if a.type_ == GL_TEXTURE {
            if let Some(surf) = c.texture_ref(a.name).and_then(|t| {
                integer_texture_internalformat(t)
                    .and_then(|_| integer_texture_surface(t.texfmt))
                    .or_else(|| rgb10a2_texture_surface(t.texfmt))
            }) {
                return surf;
            }
            if let Some((_, surf)) = c.texture_ref(a.name).and_then(ext_float_texture) {
                return surf;
            }
            match c.texture_ref(a.name).map(|t| (t.texfmt, t.bgra)) {
                Some((GLES_TEXFMT_RGBA16F, _)) => return GLES_SURF_RGBA16F,
                Some((GLES_TEXFMT_R16F, _)) => return GLES_SURF_R16F,
                Some((GLES_TEXFMT_R32F, _)) => return GLES_SURF_R32F,
                Some((GLES_TEXFMT_SRGB8_A8, _)) => return GLES_SURF_SRGB8_A8,
                /* an XRGB8888 image's texels are B,G,R,X */
                Some((GLES_TEXFMT_RGBA8, true)) => return GLES_SURF_XRGB8888,
                _ => {}
            }
        }
        if a.type_ == GL_RENDERBUFFER {
            if let Some(rb) = c.renderbuffer_ref(a.name) {
                if is_color_format(rb.internalformat) {
                    return renderbuffer_surf_format(rb.internalformat, rb.samples);
                }
            }
        }
    }
    GLES_SURF_RGBA8888
}

/// Does the back end draw a non-integer texture whose format has no green
/// or no blue (`GL_R8`, `GL_RG8`, `GL_RG16F`) with only the format's
/// channels, where the surface that holds it has all four
/// (`GLES_SURF_RGBA8888`, `GLES_SURF_RGBA16F`)?
///
/// The V3D does. Its TMU reads the store as it is: green and blue of such a
/// texture are 0 only because the uploads wrote 0 there (`texture.rs`,
/// "a RED texture reads (r, 0, 0, 1)"), so a draw or a clear that wrote the
/// channels the format lacks showed them in the next look-up, where ES 3.0
/// 3.8.13 (table 3.11) reads 0. dEQP-GLES3 fbo.render.shared_colorbuffer*.
/// tex2d_{r8,rg8,rg16f} draw and clear such a texture with plain colours and
/// sample it (docs/notes/v3d-fbo-render.md, cause F2). The mask reaches the
/// job as `GlesDraw::color_mask` (COLOR_WRITE_MASKS, `v3d::state::job_state`)
/// and the clear as 0 in `GlesDraw::clear_rgba` (`draw::
/// clear_channel_groups`), the way the R and RG integer textures' do
/// ([`WIDE_INT_RT`]). A renderbuffer of these formats is the same store, but
/// nothing samples it and glReadPixels fills what it lacks (`absent_bits`):
/// it is drawn and cleared as before. A job manager's Mali does
/// as the V3D ([`backend::state_per_target`]). The PowerVR keeps the channels in its
/// PBE (f764ee206) and the other back ends are as they were.
fn narrow_color_rt() -> bool {
    cfg!(feature = "gpu-v3d") || backend::state_per_target()
}

/// The channels of a non-integer texture attachment that has red but lacks
/// green or blue in a four-channel surface ([`narrow_color_rt`]): bit 0 R,
/// bit 1 G and bit 2 B as the format has them, and bit 3 always. Alpha is
/// not narrowed here: a format without alpha is `fb_target_alpha_bits_n`'s
/// 0, which every back end already takes out of the write mask and clears
/// to 1. `None`: every other attachment.
fn narrow_color_channels(c: &GlContext, a: &GlAttachment, surf: u8) -> Option<u8> {
    if !narrow_color_rt() || a.type_ != GL_TEXTURE || !matches!(surf, GLES_SURF_RGBA8888 | GLES_SURF_RGBA16F) {
        return None;
    }
    let [r, g, b, _] = texture_bits(c.texture_ref(a.name)?).rgba.map(|n| n != 0);
    (r && !(g && b)).then_some(0x9 | u8::from(g) << 1 | u8::from(b) << 2)
}

/// The channels (bit 0 R .. bit 3 A) colour attachment `n` of the bound
/// framebuffer has in a surface with more: those of an R or RG integer
/// texture drawn as the four-channel surface of its store
/// ([`integer_texture_internalformat`]), those of an R8, RG8 or RG16F
/// texture held as RGBA8888 or RGBA16F on a back end that narrows them
/// ([`narrow_color_channels`]; alpha stays set), 0xf for every other target.
/// A draw writes only these; the others read 0, 0, 1 (ES 3.0 4.3.2).
pub fn fb_target_channel_mask_n(c: &GlContext, n: u8) -> u8 {
    if c.bound_framebuffer == 0 {
        return 0xf;
    }
    let Some(a) = c.framebuffer_ref(c.bound_framebuffer).and_then(|fb| color_attachment(fb, n)) else { return 0xf };
    if let Some(own) = narrow_color_channels(c, a, fb_target_format_n(c, n)) {
        return own;
    }
    if a.type_ != GL_TEXTURE {
        return 0xf;
    }
    /* an RG32F texture drawn as the RGBA32F surface of its store */
    if c.texture_ref(a.name).and_then(ext_float_texture).is_some_and(|(f, _)| f == GL_RG32F) {
        return 0x3;
    }
    let Some(t) = c.texture_ref(a.name) else { return 0xf };
    integer_texture_internalformat(t)
        .and_then(integer_surf_format)
        /* one stored packed is its own surface, as a renderbuffer of the
         * format: it has no channel to keep out */
        .filter(|&own| integer_texture_surface(t.texfmt) != Some(own))
        .and_then(gles_surf_int_layout)
        .map_or(0xf, |l| (1u8 << l.channels.min(4)) - 1)
}

/// How many alpha bits the bound colour target really has.
///
/// The storage behind every colour attachment is RGBA8 whatever the format
/// asked for (`renderbuffer_storage`, and a GL_RGB texture keeps RGBA8
/// texels), so the alpha channel is there in memory even when the format the
/// application named has no alpha at all. GL says such a buffer reads 1
/// (ES 2.0 4.3.1: "if the framebuffer does not have an alpha channel ... A is
/// 1.0"), and dEQP's reference renderer gives exactly that -- so what is
/// stored has to say 1 as well, or every alpha byte of the image is wrong.
///
/// 0 means "no alpha, it reads 1"; 1, 4 and 8 are the widths ES 2.0's colour
/// formats actually have. The two callers are the clear (which rounds the
/// clear colour's alpha to this width) and the draw (which takes the alpha
/// channel out of the write mask when this is 0).
pub fn fb_target_alpha_bits(c: &GlContext) -> u8 {
    fb_target_alpha_bits_n(c, 0)
}

/// [`fb_target_alpha_bits`] for colour attachment `n` ([`color_attachment`]):
/// the alpha width of the image the draw's frame target really is
/// (`frame_attachment`), not attachment 0's when the target is one past it.
pub fn fb_target_alpha_bits_n(c: &GlContext, n: u8) -> u8 {
    if c.bound_framebuffer == 0 {
        /* the default surface: RGB565 and XRGB8888 carry no alpha */
        return match c.default_format {
            GLES_SURF_RGB565 | GLES_SURF_XRGB8888 => 0,
            _ => 8,
        };
    }
    let Some(fb) = c.framebuffer_ref(c.bound_framebuffer) else { return 8 };
    let Some(a) = color_attachment(fb, n) else { return 8 };
    match a.type_ {
        /* a texture names its format unsized: GL_RGB has no alpha, and
         * GL_LUMINANCE / GL_ALPHA are not renderable, so they cannot get here */
        GL_TEXTURE => match c.texture_ref(a.name).map(|t| t.format) {
            /* GL_LUMINANCE and GL_EXT_texture_rg's two are here for the same
             * reason as GL_RGB: they have no alpha channel, so the buffer
             * reads 1. (Their green and blue read 0, which the PBE's swizzle
             * could do as well and does not yet; nothing in ES 2.0's
             * conformance renders into one -- the extension makes them
             * renderable, it does not require it.) */
            Some(GL_RGB) | Some(GL_RED) | Some(GL_RG) | Some(GL_LUMINANCE) => 0,
            _ => 8,
        },
        GL_RENDERBUFFER => match c.renderbuffer_ref(a.name).map(|rb| rb.internalformat) {
            Some(GL_RGB565)
            | Some(GL_RGB8)
            | Some(GL_RGB16F)
            | Some(GL_RG16F)
            | Some(GL_R16F)
            | Some(GL_R32F)
            | Some(GL_RG32F)
            | Some(GL_R11F_G11F_B10F)
            | Some(GL_R8)
            | Some(GL_RG8) => 0,
            Some(GL_RGB5_A1) => 1,
            Some(GL_RGBA4) => 4,
            /* R and RG integer formats have no alpha (it reads 1) */
            Some(f) if integer_surf_format(f).and_then(gles_surf_int_layout).is_some_and(|l| l.channels < 4) => 0,
            _ => 8,
        },
        _ => 8,
    }
}

/// Is the bound framebuffer's colour attachment 0 an integer image (the
/// target the draw or clear writes, the one glReadPixels reads)?
pub fn fb_target_is_integer(c: &GlContext) -> bool {
    gles_surf_is_integer(fb_target_format(c))
}

/// The channels (bit 0 R .. bit 3 A) that the fixed-point or float colour
/// image at `gpu` lacks, when `gpu` is a colour attachment of the bound
/// framebuffer object (the address a draw is handed for it,
/// `GlesDraw::target_gpu` and `GlesDrawTarget::gpu`): 0xe for GL_R8, 0xc for
/// GL_RG8 and GL_RG16F, 0x8 for GL_RGB8. 0 for an image with all four, an
/// integer image (its channels are a write mask, [`fb_target_channel_mask_n`]),
/// the default framebuffer and an address that is no attachment of the bound
/// framebuffer.
///
/// An R or RG image is kept in a store with more channels (RGBA8888 texels,
/// four halves). ES 3.0 4.3.2 reads the absent ones as 0, 0, 1, and
/// [`read_pixels`] forces them, but a texture is also sampled from its store.
/// A back end whose pixel store can write constants asks this for the lanes
/// to write 0 and 1 into (the PowerVR's PBE swizzle, `pvr::backend`
/// `frame_begin_with`). It is asked by address, not through `GlesDraw`,
/// because the draw carries the surface class of the store only.
pub fn fb_absent_channels_at(c: &GlContext, gpu: u64) -> u8 {
    if gpu == 0 || c.bound_framebuffer == 0 {
        return 0;
    }
    let Some(fb) = c.framebuffer_ref(c.bound_framebuffer) else { return 0 };
    for n in 0..CAP_COLOR_ATTACHMENTS as u8 {
        let Some(a) = color_attachment(fb, n) else { continue };
        let Some(st) = attachment_storage(c, a) else { continue };
        let Some(loc) = st.mem else { continue };
        if mem_at(c, loc).gpu.wrapping_add(st.offset as u64) != gpu {
            continue;
        }
        let bits = match a.type_ {
            GL_RENDERBUFFER => c.renderbuffer_ref(a.name).map(|rb| renderbuffer_bits(rb.internalformat, rb.samples)),
            GL_TEXTURE => c.texture_ref(a.name).map(texture_bits),
            _ => None,
        };
        let Some(bits) = bits else { return 0 };
        if !matches!(bits.component_type, GL_UNSIGNED_NORMALIZED | GL_FLOAT) || bits.rgba == [0; 4] {
            return 0;
        }
        return bits.rgba.iter().enumerate().fold(0, |m, (k, &b)| if b == 0 { m | 1 << k } else { m });
    }
    0
}

/// [`fb_absent_channels_at`] of the current context, for a back end inside a
/// draw (as `gl_fb_target_n`): 0 without a context.
pub fn bound_target_absent_channels(gpu: u64) -> u8 {
    context::current().map_or(0, |c| fb_absent_channels_at(c, gpu))
}

/// The internal format of the image the bound framebuffer's draw buffer `i`
/// writes: `None` for a draw buffer that is GL_NONE or has no image. The
/// default framebuffer's one draw buffer is fixed point (GL_RGBA8).
pub fn draw_buffer_image_format(c: &GlContext, i: usize) -> Option<GLenum> {
    if c.bound_framebuffer == 0 {
        return (i == 0).then_some(GL_RGBA8);
    }
    let fb = c.framebuffer_ref(c.bound_framebuffer)?;
    let att = if i < fb.num_draw_buf as usize { *fb.draw_buf.get(i)? } else { -1 };
    let a = match att {
        0 => &fb.color,
        n if n > 0 && (n as usize) < CAP_COLOR_ATTACHMENTS => &fb.color_n[n as usize - 1],
        _ => return None,
    };
    attachment_storage(c, a).map(|s| s.internalformat)
}

/// Whether the bound target has a depth buffer and whether it has a stencil
/// buffer. A framebuffer object has each only where something is attached;
/// the default surface has both (this implementation always gives a window
/// surface a D24S8, and glGetIntegerv answers 24 and 8 to match).
///
/// It decides more than a query: ES 2.0 4.1.4 and 4.1.6 say that with no
/// stencil buffer the stencil test always passes and nothing is written, and
/// with no depth buffer the depth test always passes. Enabling GL_DEPTH_TEST
/// while rendering into an FBO that has no depth attachment must therefore
/// change nothing -- and it did, because the backend keeps a depth/stencil
/// buffer for the target whether or not GL says one exists. dEQP's
/// fbo.render.stencil is built on exactly this distinction (it expects a
/// stencil of 2, not 1, when the configuration has no depth buffer).
pub fn fb_target_depth_stencil(c: &GlContext) -> (bool, bool) {
    if c.bound_framebuffer == 0 {
        return (true, true);
    }
    match c.framebuffer_ref(c.bound_framebuffer) {
        Some(fb) => (fb.depth.type_ != GL_NONE, fb.stencil.type_ != GL_NONE),
        None => (false, false),
    }
}

/// `v` rounded to what `bits` of a unorm channel can hold. `bits` 0 is "the
/// channel is not there": it reads 1.
pub fn quantise_unorm(v: f32, bits: u8) -> f32 {
    if bits == 0 {
        return 1.0;
    }
    if bits >= 8 {
        return v;
    }
    let steps = ((1u32 << bits) - 1) as f32;
    /* `as u32` and not `f32::floor`: the crate is no_std and has no libm.
     * The value is non-negative here, so the cast truncates towards zero,
     * which is the floor. */
    ((v.clamp(0.0, 1.0) * steps + 0.5) as u32) as f32 / steps
}

/// The render target (`gl_fb_target`): its descriptor (by location), size
/// and the byte offset of the attached level/face/layer. None when there is
/// no default surface or the bound framebuffer is incomplete (said in the
/// log: a client that draws into such a framebuffer only sees
/// INVALID_FRAMEBUFFER_OPERATION).
fn target_loc(c: &GlContext) -> Option<(MemLoc, u32, u32, u32)> {
    attachment_loc(c, 0)
}

/// [`target_loc`] for colour attachment `n` ([`color_attachment`], n >= 1
/// asks an attachment past the first): the same completeness rule answers
/// either way, and the default framebuffer is attachment 0 only. This is
/// where a draw whose frame target is a selected attachment gets its
/// memory, size and level offset (`frame_attachment`, `fb_target_pitched_n`).
fn attachment_loc(c: &GlContext, n: u8) -> Option<(MemLoc, u32, u32, u32)> {
    if c.bound_framebuffer == 0 {
        if n != 0 || !c.default_surface_valid {
            return None;
        }
        return Some((MemLoc::DefaultSurface, c.target_w, c.target_h, 0));
    }

    let fb = c.framebuffer_ref(c.bound_framebuffer);
    let status = fb.map(|fb| check_status(c, fb));

    if status != Some(GL_FRAMEBUFFER_COMPLETE) {
        glog!(
            "gl_fb_target: framebuffer {} {} (status 0x{:x})",
            c.bound_framebuffer,
            if fb.is_some() { "incomplete" } else { "unknown" },
            status.unwrap_or(0)
        );
        return None;
    }
    /* complete with no colour attachment, where the backend draws without
     * one (backend::DEPTH_ONLY_TARGETS): no colour target, and nothing is
     * wrong with it; the draw takes fb_depth_stencil_only_size instead */
    if crate::backend::DEPTH_ONLY_TARGETS && fb.is_some_and(is_depth_stencil_only) {
        return None;
    }
    let s = fb.and_then(|fb| color_attachment(fb, n).and_then(|a| attachment_storage(c, a)));
    let Some(s) = s else {
        glog!("gl_fb_target: framebuffer {} colour attachment {} has no storage", c.bound_framebuffer, n);
        return None;
    };
    /* check_status: a complete framebuffer's colour attachments have memory */
    Some((s.mem?, s.w, s.h, s.offset))
}

/// The colour buffer a draw renders into (a copy of its memory descriptor),
/// its size and the byte offset of the attached level/face/layer: the bound
/// framebuffer's colour attachment, or the default surface when framebuffer 0
/// is bound. None when incomplete.
///
/// A draw resolves its target through this: a texture target is stamped
/// with the kick being recorded (see `TARGET_USE`).
/// The row pitch in pixels of the target at `loc`, `tw` wide: the default
/// surface's own ([`GlContext::default_pitch_px`]: a window may be a view
/// into a wider scan-out buffer), a level of a PowerVR NPOT chain's
/// power-of-two one (`GlTexture::pot_chain`; the level a target `tw` wide
/// can be, `attachment_storage`), a texture level or a renderbuffer laid
/// out at the backend's linear row pitch (`YakoglBackend::linear_row_align`,
/// [`context::linear_pitch`]) or a texture level of a chain held at level
/// 0's pitch (`YakoglBackend::mip_level_align`, `GlTexture::chain_pitch`),
/// else the pair-padded `tex_pitch(tw)` every other GL-core storage uses.
pub(super) fn loc_pitch(c: &GlContext, loc: MemLoc, tw: u32) -> u32 {
    let aligned = crate::backend::linear_row_align() != 0 || crate::backend::mip_level_align() != 0;
    if let MemLoc::Texture(i) = loc {
        if let Some(p) = owned_level_pitch(&c.objs_ref().textures[i], tw) {
            return p;
        }
    }
    match loc {
        MemLoc::DefaultSurface => c.default_pitch_px(),
        MemLoc::Texture(i) if c.objs_ref().textures[i].grid_cols > 1 => {
            texture::grid_level_pitch(&c.objs_ref().textures[i], tw)
        }
        MemLoc::Texture(i) if c.objs_ref().textures[i].pot_chain || aligned => c.objs_ref().textures[i].level_pitch(tw),
        MemLoc::Renderbuffer(i) => renderbuffer_pitch(&c.objs_ref().renderbuffers[i], tw),
        _ => tex_pitch(tw),
    }
}

/// A renderbuffer's row pitch in pixels, `tw` wide: the one its storage
/// was laid out at (`GlRenderbuffer::pitch`: the backend's linear pitch,
/// an image's, or the row of the layout the back end owns it by,
/// [`rb_owned_layout`]: for a multisampled colour one a row of samples, not
/// of pixels), else the pair-padded one.
fn renderbuffer_pitch(rb: &GlRenderbuffer, tw: u32) -> u32 {
    if rb.pitch != 0 {
        rb.pitch
    } else {
        tex_pitch(tw)
    }
}

pub fn fb_target(c: &GlContext) -> Option<(OsalGpuMem, u32, u32, u32)> {
    fb_target_pitched(c).map(|(m, w, h, off, _)| (m, w, h, off))
}

/// [`fb_target`] and the target's row pitch in pixels where a framebuffer's
/// colour buffer is rendered at one wider than `tex_pitch(w)` (a level of a
/// PowerVR NPOT chain, storage at the backend's linear row pitch,
/// [`loc_pitch`]); 0 otherwise, as `GlesDraw::target_pitch` says "the
/// pair-padded width".
pub fn fb_target_pitched(c: &GlContext) -> Option<(OsalGpuMem, u32, u32, u32, u32)> {
    fb_target_pitched_n(c, 0)
}

/// [`fb_target_pitched`] for colour attachment `n` as the frame's own target
/// ([`attachment_loc`], [`frame_attachment`]): the attachment's own memory,
/// size, level offset and row pitch. A draw whose target list starts past
/// attachment 0 lays its frame target out exactly this way, not with
/// placeholder values.
pub fn fb_target_pitched_n(c: &GlContext, n: u8) -> Option<(OsalGpuMem, u32, u32, u32, u32)> {
    attachment_loc(c, n).map(|(loc, w, h, off)| {
        stamp_target_use(c, loc);
        let pitch = match loc {
            MemLoc::Texture(_) | MemLoc::Renderbuffer(_) if loc_pitch(c, loc, w) != tex_pitch(w) => {
                loc_pitch(c, loc, w)
            }
            _ => 0,
        };
        (*mem_at(c, loc), w, h, off, pitch)
    })
}

/// Colour attachment `n` (n >= 1) of the bound framebuffer: its memory,
/// size and `GLES_SURF_*` format, or `None` when there is none. Attachment 0
/// is [`fb_target`].
///
/// Which attachment an output writes is what glDrawBuffers said; an object
/// it never touched writes attachment 0 alone (ES 3.0 4.2.1), so this is
/// `None` for every `n` until glDrawBuffers names attachment `n`.
pub fn fb_target_n(c: &GlContext, n: u8) -> Option<(u64, u32, u32, u8)> {
    #[cfg(test)]
    super::draw::call_count::bump(|k| k.fb_target_n += 1);
    /* a slot past what the back end draws is never handed to it (no point
     * past it can be attached either: `is_color_point`) */
    if n == 0 || n as usize >= context::max_draw_buffers() || c.bound_framebuffer == 0 {
        return None;
    }
    let fb = c.framebuffer_ref(c.bound_framebuffer)?;

    if n >= fb.num_draw_buf || fb.draw_buf[n as usize] < 0 {
        return None;
    }
    let a = &fb.color_n[n as usize - 1];

    if a.type_ == GL_NONE {
        return None;
    }
    let st = attachment_storage(c, a)?;
    /* as attachment 0: only a format the PBE can write, and storage that
     * holds the rows it writes (attachment_storage checked the size) */
    if !is_color_format(st.internalformat) || !slot_pitch_ok(c, &st) {
        return None;
    }
    let loc = st.mem?;
    let mem = mem_at(c, loc);

    if mem.impl_.is_null() {
        return None;
    }
    stamp_target_use(c, loc);
    let format = match st.internalformat {
        /* RGB16F and RG16F keep four halves (`renderbuffer_surf_format`) */
        GL_RGBA16F | GL_RGB16F | GL_RG16F => GLES_SURF_RGBA16F,
        GL_R16F => GLES_SURF_R16F,
        GL_R32F => GLES_SURF_R32F,
        /* a texture's own (RG32F in the RGBA32F surface of its store) */
        f if ext_float_surf_format(f).is_some() => match loc {
            MemLoc::Texture(i) => {
                ext_float_texture(&c.objs_ref().textures[i]).map_or(GLES_SURF_RGBA8888, |(_, surf)| surf)
            }
            _ => renderbuffer_surf_format(f, st.samples),
        },
        /* an integer texture the wide store holds (R8I in RGBA8I, RG32UI in
         * RGBA32UI) is drawn as the store's surface, as attachment 0 is
         * (`fb_target_format_n`); a renderbuffer has its own narrow surface */
        f if is_integer_color_format(f) => match loc {
            MemLoc::Texture(i) => {
                let t = &c.objs_ref().textures[i];
                integer_texture_internalformat(t)
                    .and_then(|_| integer_texture_surface(t.texfmt))
                    .unwrap_or_else(|| renderbuffer_surf_format(f, st.samples))
            }
            _ => renderbuffer_surf_format(f, st.samples),
        },
        f if f == GL_SRGB8_ALPHA8 || f == GL_RGB10_A2 => renderbuffer_surf_format(f, st.samples),
        _ => GLES_SURF_RGBA8888,
    };
    Some((mem.gpu + st.offset as u64, st.w, st.h, format))
}

/// The CPU view of colour attachment `n`'s storage (n >= 1) where
/// [`fb_target_n`] hands its GPU address over: the memory's `cpu` at the
/// attached level, face or layer, as `GlesDraw::target_cpu` is for the
/// frame's own target. Null when the slot has no storage or the storage no
/// CPU view; the caller asks only for a slot [`fb_target_n`] gave.
pub fn fb_target_cpu_n(c: &GlContext, n: u8) -> *mut c_void {
    let cpu = || {
        let fb = c.framebuffer_ref(c.bound_framebuffer)?;
        let st = attachment_storage(c, fb.color_n.get(usize::from(n).checked_sub(1)?)?)?;
        let mem = mem_at(c, st.mem?);
        /* an owned layout's level has no linear rows to view */
        if attachment_owned_n(c, n) {
            return None;
        }
        (!mem.cpu.is_null()).then(|| (mem.cpu as *mut u8).wrapping_add(st.offset as usize) as *mut c_void)
    };
    cpu().unwrap_or(core::ptr::null_mut())
}

/// The row pitch in pixels of colour attachment `n`'s storage (n >= 1)
/// where it is not `tex_pitch` of its width, 0 where it is (the packed
/// pitch), as [`fb_target_pitched_n`] gives it for the frame's own target:
/// `GlesDraw::target_pitches`. The caller asks only for a slot
/// [`fb_target_n`] gave.
pub fn fb_target_pitch_n(c: &GlContext, n: u8) -> u32 {
    let pitch = || {
        let fb = c.framebuffer_ref(c.bound_framebuffer)?;
        let st = attachment_storage(c, fb.color_n.get(usize::from(n).checked_sub(1)?)?)?;
        let p = loc_pitch(c, st.mem?, st.w);
        Some(if p != tex_pitch(st.w) { p } else { 0 })
    };
    pitch().unwrap_or(0)
}

/// The GL object behind colour attachment `n` of the bound (draw)
/// framebuffer, for `GlesDraw::target_id` / `target_gen`: a renderbuffer's
/// `ds_object_id(serial, false)` and its `storage_gen`. (0, 0) for the
/// window, a texture, an EGLImage renderbuffer (its storage is the image's)
/// and no attachment: the back end's own surface rule applies
/// (docs/notes/es3-msaa-renderbuffers.md (b)5).
pub fn fb_target_identity(c: &GlContext, n: u8) -> (u32, u32) {
    if c.bound_framebuffer == 0 {
        return (0, 0);
    }
    let Some(fb) = c.framebuffer_ref(c.bound_framebuffer) else { return (0, 0) };
    let a = match n {
        0 => &fb.color,
        n => match fb.color_n.get(n as usize - 1) {
            Some(a) => a,
            None => return (0, 0),
        },
    };
    if a.type_ != GL_RENDERBUFFER {
        return (0, 0);
    }
    match c.renderbuffer_ref(a.name) {
        Some(rb) if !rb.external => (context::ds_object_id(rb.serial, false), rb.storage_gen),
        _ => (0, 0),
    }
}

/// The colour attachment the frame's own target is, decided once for the
/// whole draw: attachment 0 as ever for the default framebuffer and for any
/// draw that writes draw buffer 0; the first attachment 1.. a draw buffer
/// writes when attachment 0 is absent or its draw buffer is GL_NONE
/// (ES 3.0 4.2.1: a draw buffer that is GL_NONE, or names an attachment
/// with no image, writes nothing). That is the head of the dense target
/// list `draw::resolve_targets` builds, so `GlesDraw::target_*`
/// and `targets[0]` describe the same image with the same out_shift. 0 when
/// no draw buffer writes at all ([`colour_writes_off`: the zero colour mask
/// keeps the frame's own target) and when nothing past buffer 0 can be
/// written, as before.
///
/// The answer is a mapping question, not a completeness one: an incomplete
/// framebuffer keeps failing the draw where it failed it before:
/// [`attachment_loc`] checks completeness whichever attachment it is asked for.
pub fn frame_attachment(c: &GlContext) -> u8 {
    if c.bound_framebuffer == 0 {
        return 0;
    }
    let Some(fb) = c.framebuffer_ref(c.bound_framebuffer) else { return 0 };
    if fb.color.type_ != GL_NONE && !draw_buffer0_none(c) {
        return 0;
    }
    if colour_writes_off(c) {
        return 0;
    }
    for n in 1..crate::backend::GLES_MAX_TARGETS as u8 {
        if fb_target_n(c, n).is_some() {
            return n;
        }
    }
    0
}

/// Can colour attachment 1.. at `st` be drawn? A slice of a 3D texture's
/// grid, whose rows are the grid's ([`loc_pitch`]), is no target there: the
/// PowerVR and V3D back ends write those slots at `tex_pitch(w)`, over the
/// neighbouring slice. The Mali's slices are a stack (`grid_cols` 1), each
/// an image of its own on the level's pitch.
fn slot_pitch_ok(c: &GlContext, st: &Storage) -> bool {
    match st.mem {
        Some(MemLoc::Texture(i)) => c.objs_ref().textures[i].grid_cols <= 1,
        _ => true,
    }
}

/// Is there a render target (the check glCopyTex*Image2D makes; nothing is
/// stamped)?
pub fn fb_target_ok(c: &GlContext) -> bool {
    target_loc(c).is_some()
}

/// True when the bound draw target has storage to render into. A draw into
/// one that has not is GL_INVALID_FRAMEBUFFER_OPERATION (ES 2.0 4.4.5), and
/// that outranks every other error a draw can raise -- including the missing
/// program. It is the same question [`crate::gl::draw`]'s resolve_target
/// asks, so the two cannot disagree: it is asked of the frame's own target
/// ([`frame_attachment`]), which for ES 3.0 is not always attachment 0.
pub fn fb_target_drawable(c: &GlContext) -> bool {
    let target = fb_target_pitched_n(c, frame_attachment(c));
    matches!(target, Some((_, w, h, _, _)) if w != 0 && h != 0) || fb_depth_stencil_only_size(c).is_some()
}

/// true when the bound target is stored top-down: the default surface,
/// unless it is a pbuffer ([`GlContext::default_y_up`]), which is drawn y-up
/// like an FBO so gl_FragCoord, dFdy and point sprites need no mirroring.
pub fn fb_flip_y(c: &GlContext) -> bool {
    c.bound_framebuffer == 0 && !c.default_y_up
}

/* Deleting an attached object breaks the attachment in the framebuffers that
 * are bound and in no other (ES 3.0 4.4.2: GL_DRAW_FRAMEBUFFER's and
 * GL_READ_FRAMEBUFFER's, which are one in ES 2.0; ES 2.0 4.4.3 for a renderbuffer, 3.7.13 for a
 * texture: "as if FramebufferRenderbuffer had been called ... for each
 * attachment point to which this image was attached in the currently bound
 * framebuffer"). A framebuffer that is not bound keeps the attachment, name
 * and all, which is what dEQP's fbo.api.delete_*_attached_to_not_bound_fbo
 * reads back and what fbo.render.recreate_*.no_rebind_* then renders into
 * after re-creating an object under the same name. Detaching everywhere is
 * how this read until 2026-09-22 and it cost both. */
fn detach_from_bound(c: &mut GlContext, type_: GLenum, name: GLuint) {
    let (draw, read) = (c.bound_framebuffer, read_framebuffer(c));
    /* one framebuffer bound to both targets is visited once */
    for bound in [Some(draw), (read != draw).then_some(read)].into_iter().flatten() {
        let Some(fb) = c.framebuffer(bound) else { continue };
        for slot in [&mut fb.color, &mut fb.depth, &mut fb.stencil].into_iter().chain(fb.color_n.iter_mut()) {
            if slot.type_ == type_ && slot.name == name {
                *slot = NO_ATTACHMENT;
            }
        }
    }
}

/// The image `name` of `type_` is about to be deleted and so detached from
/// the bound framebuffers ([`detach_from_bound`]). A glClear still pending on
/// one of them loses that image's part, which nothing can read any more, and
/// keeps the rest: left whole, it landed on the image attached there next, or
/// raised GL_INVALID_FRAMEBUFFER_OPERATION at a glFinish with nothing
/// attached. It goes out first, whole, when the image lives on (another
/// framebuffer, unit or context holds it, or an EGLImage's storage), and what
/// is left of it goes out first when it would not be the same clear without
/// the image ([`clears_alike`]).
fn settle_clear_of_deleted(c: &mut GlContext, type_: GLenum, name: GLuint) {
    let pc = super::draw::pending_clear_of(c);
    let (h, read) = (pc.fb, read_framebuffer(c));
    if !(pc.color || pc.depth || pc.stencil) || h == 0 || (h != c.bound_framebuffer && h != read) {
        return;
    }
    let Some(fb) = c.framebuffer_ref(h) else { return };
    let deleted = |a: &GlAttachment| a.type_ == type_ && a.name == name;
    if !attachment_points(fb).any(deleted) {
        return;
    }
    if outlives_delete(c, type_, name) {
        super::draw::flush_deleted_clear(c, h);
        return;
    }
    let mut after = GlFramebuffer { ..*fb };
    let (mut gone, mut left) = (0u8, 0u8);
    for (i, a) in core::iter::once(&mut after.color).chain(after.color_n.iter_mut()).enumerate() {
        if deleted(a) {
            *a = NO_ATTACHMENT;
            gone |= 1 << i;
        } else if a.type_ != GL_NONE && i < fb.num_draw_buf as usize && fb.draw_buf[i] >= 0 {
            left |= 1 << i;
        }
    }
    for a in [&mut after.depth, &mut after.stencil] {
        if deleted(a) {
            *a = NO_ATTACHMENT;
        }
    }
    let same = clears_alike(c, fb, &after);
    let (depth, stencil) = (after.depth.type_ != GL_NONE, after.stencil.type_ != GL_NONE);
    if super::draw::drop_clear_of(c, gone, left, depth, stencil, same) && !same {
        super::draw::flush_deleted_clear(c, h);
    }
}

/// Does the image `name` of `type_` stay once it is deleted and detached from
/// the bound framebuffers: held by another framebuffer or by a unit or a
/// binding of `c`, held by another context of the group, or storage an
/// EGLImage shares?
fn outlives_delete(c: &GlContext, type_: GLenum, name: GLuint) -> bool {
    let (draw, read) = (c.bound_framebuffer, read_framebuffer(c));
    let elsewhere = c.framebuffers.iter().enumerate().any(|(i, fb)| {
        fb.used
            && i != draw as usize
            && i != read as usize
            && attachment_points(fb).any(|a| a.type_ == type_ && a.name == name)
    });
    let mut others = context::contexts_of(c.group, Some(c.index));
    elsewhere
        || if type_ == GL_TEXTURE {
            c.texture_ref(name).is_some_and(|t| t.external)
                || texture::units_hold(c, name)
                || others.any(|o| holds_texture(o, name))
        } else {
            c.renderbuffer_ref(name).is_some_and(|rb| rb.external)
                || c.bound_renderbuffer == name
                || others.any(|o| holds_renderbuffer(o, name))
        }
}

/// Does a clear of framebuffer `before` cover the same pixels of the images it
/// keeps once its attachments are those of `after`: the same size, and still
/// complete?
fn clears_alike(c: &GlContext, before: &GlFramebuffer, after: &GlFramebuffer) -> bool {
    fb_extent(c, before) == fb_extent(c, after) && check_status(c, after) == GL_FRAMEBUFFER_COMPLETE
}

/// Every attachment point of a framebuffer.
fn attachment_points(fb: &GlFramebuffer) -> impl Iterator<Item = &GlAttachment> {
    [&fb.color, &fb.depth, &fb.stencil].into_iter().chain(fb.color_n.iter())
}

/// How many attachment points, over every framebuffer object of the
/// context, hold `name` of `type_`.
fn attachment_refs(c: &GlContext, type_: GLenum, name: GLuint) -> usize {
    c.framebuffers
        .iter()
        .filter(|fb| fb.used)
        .map(|fb| attachment_points(fb).filter(|a| a.type_ == type_ && a.name == name).count())
        .sum()
}

/// Framebuffer object `h` holds renderbuffers alone, each of this library's
/// own storage (not an EGLImage's): nothing samples its pixels while another
/// framebuffer is bound (`draw::parkable`). It must be complete too: one
/// emptied while its clear pended (dEQP-GLES3 `lifetime.attach.deleted_name.*`)
/// has nothing to take the clear, which would go out at a bind or a delete
/// as GL_INVALID_FRAMEBUFFER_OPERATION.
pub(super) fn attachments_private_renderbuffers(c: &GlContext, h: GLuint) -> bool {
    c.framebuffer_ref(h).is_some_and(|fb| {
        attachment_points(fb).all(|a| match a.type_ {
            GL_NONE => true,
            GL_RENDERBUFFER => c.renderbuffer_ref(a.name).is_some_and(|rb| !rb.external),
            _ => false,
        }) && check_status(c, fb) == GL_FRAMEBUFFER_COMPLETE
    })
}

/// Framebuffer objects `a` and `b` are two and hold an image in common (the
/// window shares none).
pub(super) fn share_attachment(c: &GlContext, a: GLuint, b: GLuint) -> bool {
    if a == 0 || b == 0 || a == b {
        return false;
    }
    let (Some(fa), Some(fb)) = (c.framebuffer_ref(a), c.framebuffer_ref(b)) else { return false };
    attachment_points(fa)
        .filter(|x| x.type_ != GL_NONE)
        .any(|x| attachment_points(fb).any(|y| y.type_ == x.type_ && y.name == x.name))
}

/* The orphan rule. Deleting an object detaches it from the framebuffers that
 * are bound and from no other (ES 2.0 3.7.13 / 4.4.3; `detach_from_bound`),
 * so a framebuffer that is not bound keeps reading the deleted object's
 * IMAGE. Objects live in fixed pools indexed by name, and until 2026-09-24
 * the delete freed the slot at once: the next glGen* handed the same name
 * out, the new object's storage landed in that slot, and the framebuffer
 * read the new object instead (dEQP-GLES2 lifetime.attach.deleted_input /
 * deleted_output.{renderbuffer,texture}_framebuffer, all four, on the
 * i.MX8MP). So an object deleted while another framebuffer still holds it
 * becomes an orphan: `used` stays (the name is not re-handed), `orphan`
 * says the name is gone (glIs* false, attaching it refused), and the slot
 * is freed once the last attachment point lets go -- an attachment
 * replaced, or its framebuffer deleted (`attachment_released`). Binding an
 * orphan's name again is the ES 2.0 "a bind creates the object" case: a
 * fresh object under the name, while the framebuffers that held the
 * orphan keep ITS image. The pool has one slot per name, so the orphan
 * moves to a free slot first (`orphan_moved`) and their attachments follow
 * it there. That is the shape dEQP drives most: ES 2.0 needs no glGen*, so
 * lifetime.attach.deleted_{input,output}.* reuse the deleted name for the
 * new object (glsLifetimeTests.cpp replaceName) and require the
 * framebuffer to keep showing, and writing, the deleted image; and
 * fbo.render.recreate_*.no_rebind_* delete, bind the same name, respecify,
 * and bind the framebuffer without attaching again, which renders into the
 * kept image and reads the same picture as dEQP's reference (it clears the
 * recreated buffer first). Detaching the name there (62fc61fa, until
 * 2026-09-24) left the no_rebind framebuffers incomplete. With no free
 * slot, the name's slot is freed and the framebuffers hold the new object
 * by name, as dEQP's reference context does (it looks an attachment up by
 * name at each use).
 *
 * A texture has holders in the whole share group (ES 3.0 D.1.2, D.1.3): the
 * framebuffers of every context, and the texture units of every context but
 * the one that deletes it, whose units the delete clears. They keep it, follow
 * it to another slot and let go of it alike ([`texture_held`]). With no free
 * slot for it the units hold nothing (glBindTexture).
 *
 * A renderbuffer's holders are the framebuffers and the binding of every
 * context of the group, by the same rule ([`renderbuffer_held`]). */

/// Point every attachment of `c`'s framebuffers that holds `from` of `type_`
/// at `to`: the orphan's record moved there (the orphan rule above).
fn attachments_follow(c: &mut GlContext, type_: GLenum, from: GLuint, to: GLuint) {
    for fb in c.framebuffers_mut().iter_mut().filter(|fb| fb.used) {
        for slot in [&mut fb.color, &mut fb.depth, &mut fb.stencil].into_iter().chain(fb.color_n.iter_mut()) {
            if slot.type_ == type_ && slot.name == from {
                slot.name = to;
            }
        }
    }
}

/// The orphan `from` of `type_` moved to slot `to`: the framebuffers of `c`
/// that hold it follow, and what is recorded of its slot.
fn orphan_moved(c: &mut GlContext, type_: GLenum, from: GLuint, to: GLuint) {
    attachments_follow(c, type_, from, to);
    if type_ == GL_TEXTURE {
        // SAFETY: single-threaded by contract; no other reference is live.
        let t = unsafe { TARGET_USE.get() };
        let row = &mut t[marks_row(c)];
        if (from as usize) < MAX_TEXTURES && (to as usize) < MAX_TEXTURES {
            row[to as usize] = row[from as usize];
            row[from as usize] = 0;
            // SAFETY: as above.
            let d = unsafe { DEPTH_TARGET.get() };
            let row = &mut d[marks_row(c)];
            row[to as usize] = row[from as usize];
            row[from as usize] = DepthTarget { level: 0, resolved: 0 };
        }
    }
    if type_ == GL_RENDERBUFFER {
        // SAFETY: single-threaded by contract; no other reference is live.
        let row = &mut unsafe { RB_TARGET_USE.get() }[marks_row(c)];
        if (from as usize) < MAX_RENDERBUFFERS && (to as usize) < MAX_RENDERBUFFERS {
            row[to as usize] = row[from as usize];
            row[from as usize] = 0;
        }
    }
}

/// The texture orphan `from` moved to the free slot `to` (glBindTexture of
/// its name): the framebuffers and the units that held it follow it, in every
/// context of the share group.
pub fn texture_orphan_moved(c: &mut GlContext, from: GLuint, to: GLuint) {
    orphan_moved(c, GL_TEXTURE, from, to);
    texture::units_follow(c, from, to);
    for other in context::contexts_of(c.group, Some(c.index)) {
        attachments_follow(other, GL_TEXTURE, from, to);
        texture::units_follow(other, from, to);
    }
}

/// Context `c` holds texture slot `ti`: a framebuffer or a unit of it does.
pub(super) fn holds_texture(c: &GlContext, ti: GLuint) -> bool {
    texture::units_hold(c, ti) || attachment_refs(c, GL_TEXTURE, ti) != 0
}

/// A context of `c`'s share group, `c` or another, holds texture slot `ti`.
fn texture_held(c: &GlContext, ti: GLuint) -> bool {
    holds_texture(c, ti) || context::contexts_of(c.group, Some(c.index)).any(|other| holds_texture(other, ti))
}

/// The deleted texture `texture` (glDeleteTextures): detached from the bound
/// framebuffers; true when it is still held elsewhere, by another context too,
/// and must stay an orphan rather than be freed (ES 2.0 3.7.13; the orphan
/// rule above).
pub fn texture_deleted(c: &mut GlContext, texture: GLuint) -> bool {
    settle_clear_of_deleted(c, GL_TEXTURE, texture);
    detach_from_bound(c, GL_TEXTURE, texture);
    let held = texture_held(c, texture);
    if !held {
        /* the slot is freed by the caller: no kick renders into what is made there next */
        clear_target_mark(c, texture as usize);
    }
    held
}

/// Forget the render-into marks of texture slot `ti` of `c`'s share group ([`TARGET_USE`],
/// [`DEPTH_TARGET`]): its texture is freed, and the next one handed the slot
/// (glGenTextures takes the lowest free) must not look like a render target;
/// or its storage was replaced, and no kick renders into the new one.
pub(super) fn clear_target_mark(c: &GlContext, ti: usize) {
    clear_target_mark_in(c.group, ti);
}

/// [`clear_target_mark`] of share group `group`, for a caller with no context.
pub(super) fn clear_target_mark_in(group: u8, ti: usize) {
    let g = group as usize % MAX_SHARE_GROUPS;
    // SAFETY: single-threaded by contract; no other reference is live.
    if let Some(e) = unsafe { TARGET_USE.get() }[g].get_mut(ti) {
        *e = 0;
    }
    // SAFETY: as above.
    if let Some(e) = unsafe { DEPTH_TARGET.get() }[g].get_mut(ti) {
        *e = DepthTarget { level: 0, resolved: 0 };
    }
}

/// Context `c` holds renderbuffer slot `ri`: a framebuffer or the binding of
/// it does.
fn holds_renderbuffer(c: &GlContext, ri: GLuint) -> bool {
    c.bound_renderbuffer == ri || attachment_refs(c, GL_RENDERBUFFER, ri) != 0
}

/// A context of `c`'s share group, `c` or another, holds renderbuffer slot
/// `ri`.
fn renderbuffer_held(c: &GlContext, ri: GLuint) -> bool {
    holds_renderbuffer(c, ri) || context::contexts_of(c.group, Some(c.index)).any(|other| holds_renderbuffer(other, ri))
}

/// Detach a deleted renderbuffer from the bound framebuffers (ES 3.0 4.4.2);
/// true when it is still held elsewhere, by another context too (the orphan
/// rule above).
fn renderbuffer_deleted(c: &mut GlContext, renderbuffer: GLuint) -> bool {
    super::draw::flush_parked_clear(c); /* it may be one of its images */
    settle_clear_of_deleted(c, GL_RENDERBUFFER, renderbuffer);
    detach_from_bound(c, GL_RENDERBUFFER, renderbuffer);
    renderbuffer_held(c, renderbuffer)
}

/// The binding of `c` that has renderbuffer slot `from` has `to` instead.
fn binding_follows(c: &mut GlContext, from: GLuint, to: GLuint) {
    if c.bound_renderbuffer == from {
        c.bound_renderbuffer = to;
    }
}

/// The renderbuffer orphan `from` moved to the free slot `to`
/// (glBindRenderbuffer of its name): the framebuffers and the bindings that
/// held it follow it, in every context of the share group.
fn renderbuffer_orphan_moved(c: &mut GlContext, from: GLuint, to: GLuint) {
    orphan_moved(c, GL_RENDERBUFFER, from, to);
    binding_follows(c, from, to);
    for other in context::contexts_of(c.group, Some(c.index)) {
        attachments_follow(other, GL_RENDERBUFFER, from, to);
        binding_follows(other, from, to);
    }
}

/// Free a renderbuffer's slot: its storage and its name (the bindings were
/// cleared by the delete).
fn free_renderbuffer(c: &mut GlContext, h: GLuint) {
    free_renderbuffer_in(c.group, h, &mut |m| super::egl::image_storage_release(m));
}

/// [`free_renderbuffer`] of share group `group`, with the caller's own release
/// of EGLImage storage.
fn free_renderbuffer_in(group: u8, h: GLuint, release_external: &mut dyn FnMut(&OsalGpuMem)) {
    let Some(rb) = context::objects(group).renderbuffer(h) else { return };
    crate::backend::attachment_gone(context::ds_object_id(rb.serial, false));
    context::release_storage_with(&mut rb.mem, &mut rb.external, release_external);
    *rb = RENDERBUFFER_ZERO;
    /* the next renderbuffer of the slot was rendered by no kick */
    // SAFETY: single-threaded by contract; no other reference is live.
    if let Some(e) = unsafe { RB_TARGET_USE.get() }[group as usize % MAX_SHARE_GROUPS].get_mut(h as usize) {
        *e = 0;
    }
    high_water::gave(Table::Renderbuffers, group);
}

/// The deleted renderbuffers of share group `group` that no live context holds
/// any more are freed: a context of the group went, with its binding and its
/// framebuffers. `release_external` as for `context::destroy_with`.
pub(super) fn free_unheld_renderbuffers(group: u8, release_external: &mut dyn FnMut(&OsalGpuMem)) {
    for h in 1..MAX_RENDERBUFFERS {
        let rb = &context::objects(group).renderbuffers[h];
        if rb.used && rb.orphan && !context::contexts_of(group, None).any(|c| holds_renderbuffer(c, h as GLuint)) {
            free_renderbuffer_in(group, h as GLuint, release_external);
        }
    }
}

/// An attachment point let go of `name` of `type_` (replaced, or its
/// framebuffer deleted): an orphan nothing holds any more is freed.
fn attachment_released(c: &mut GlContext, type_: GLenum, name: GLuint) {
    match type_ {
        GL_TEXTURE => texture_let_go(c, name),
        GL_RENDERBUFFER => renderbuffer_let_go(c, name),
        _ => {}
    }
}

/// An attachment point or the binding of `c` let go of renderbuffer slot `ri`
/// (0: it held none): an orphan no context of the group holds any more is
/// freed.
fn renderbuffer_let_go(c: &mut GlContext, ri: GLuint) {
    if c.renderbuffer_ref(ri).is_some_and(|rb| rb.orphan) && !renderbuffer_held(c, ri) {
        free_renderbuffer(c, ri);
    }
}

/// An attachment point or a unit of `c` let go of texture slot `ti` (0: it
/// held none): an orphan no context of the group holds any more is freed.
pub(super) fn texture_let_go(c: &mut GlContext, ti: GLuint) {
    if c.texture_ref(ti).is_some_and(|t| t.orphan) && !texture_held(c, ti) {
        clear_target_mark(c, ti as usize);
        texture::free_texture(c, ti);
    }
}

/// What an attachment point holds, as `attachment_released` wants it; the
/// packed depth/stencil point is two.
fn held_by(fb: &mut GlFramebuffer, attachment: GLenum) -> [(GLenum, GLuint); 2] {
    if attachment == GL_DEPTH_STENCIL_ATTACHMENT {
        [(fb.depth.type_, fb.depth.name), (fb.stencil.type_, fb.stencil.name)]
    } else {
        match attachment_slot(fb, attachment) {
            Some(a) => [(a.type_, a.name), (GL_NONE, 0)],
            None => [(GL_NONE, 0), (GL_NONE, 0)],
        }
    }
}

/// Whether a clear is pending on the bound framebuffer object that would not
/// be the same clear with `new` (name 0: nothing) at `attachment`. Any colour
/// clear counts when the point changes: glClear's names every draw buffer,
/// the one attached now too.
fn bound_clear_changes(c: &GlContext, attachment: GLenum, new: GlAttachment) -> bool {
    let pc = super::draw::pending_clear_of(c);
    let bound = c.bound_framebuffer;
    if bound == 0 || pc.fb != bound || !(pc.color || pc.depth || pc.stencil) {
        return false;
    }
    let Some(fb) = c.framebuffer_ref(bound) else { return false };
    let mut after = GlFramebuffer { ..*fb };
    let empty = held_by(&mut after, attachment).iter().all(|&(_, n)| n == 0);
    if empty && new.name == 0 {
        return false; /* nothing there, and nothing comes */
    }
    set_attachment(&mut after, attachment, new.type_, new.name, new.level, new.layer);
    let writes = match attachment {
        GL_DEPTH_ATTACHMENT => pc.depth,
        GL_STENCIL_ATTACHMENT => pc.stencil,
        GL_DEPTH_STENCIL_ATTACHMENT => pc.depth || pc.stencil,
        _ => false,
    };
    pc.color || (writes && !(empty && undefined_since_delete(c, &new))) || !clears_alike(c, fb, &after)
}

/// Is `a` a renderbuffer whose storage was made after the pending clear's
/// depth or stencil image was deleted, and that nothing has written? Its
/// contents are undefined (ES 3.0 4.4.2.1), so the clear may stay pending and
/// land there. Another context of the group could have drawn into it.
fn undefined_since_delete(c: &GlContext, a: &GlAttachment) -> bool {
    a.type_ == GL_RENDERBUFFER
        && context::contexts_of(c.group, Some(c.index)).next().is_none()
        && c.renderbuffer_ref(a.name)
            .is_some_and(|rb| !rb.external && super::draw::clear_precedes_storage(c, rb.storage_gen))
}

/// Whether a colour clear is pending on the bound framebuffer (the window
/// included), the clear a draw-buffer change would redirect.
fn bound_colour_clear_pending(c: &GlContext) -> bool {
    let pc = super::draw::pending_clear_of(c);
    pc.color && pc.fb == c.bound_framebuffer
}

/// The switch of [`gl_set_reattach_same_keeps`]: off by default, and off
/// is the path every build took before it.
static REATTACH_SAME_KEEPS: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Option, off by default (plan #518, issue #1006): with `on` non-zero,
/// attaching to the bound framebuffer the image an attachment point already
/// holds (the same type, name, level and layer; at the packed depth/stencil
/// point, both points) changes nothing: no parked or pending clear goes out
/// and the point is not rewritten. glmark2 shadow re-attaches its depth
/// texture every frame (`scene-shadow.cpp`, `DepthRenderTarget::enable`),
/// and each re-attach emitted the window's parked clear as a clear-only kick
/// (docs/notes/am62p-shadow-refract.md, "Kick 1 is dead"). Leaving it is
/// sound: the images the parked clear and the pending clear were recorded
/// for are the ones the point holds after the call. 0 turns it off again.
#[no_mangle]
pub extern "C" fn gl_set_reattach_same_keeps(on: i32) {
    REATTACH_SAME_KEEPS.store(on != 0, core::sync::atomic::Ordering::Relaxed);
}

/// The bound framebuffer's `attachment` point holds this image already
/// (the packed depth/stencil point: both of its points do).
fn holds_same(c: &GlContext, attachment: GLenum, type_: GLenum, name: GLuint, level: GLint, layer: GLint) -> bool {
    let Some(fb) = c.framebuffer_ref(c.bound_framebuffer) else { return false };
    let same = |a: &GlAttachment| a.type_ == type_ && a.name == name && a.level == level && a.layer == layer;
    match attachment {
        GL_DEPTH_STENCIL_ATTACHMENT => same(&fb.depth) && same(&fb.stencil),
        GL_COLOR_ATTACHMENT0 => same(&fb.color),
        GL_DEPTH_ATTACHMENT => same(&fb.depth),
        GL_STENCIL_ATTACHMENT => same(&fb.stencil),
        a if a > GL_COLOR_ATTACHMENT0 && is_color_point(a) => {
            fb.color_n.get((a - GL_COLOR_ATTACHMENT0) as usize - 1).is_some_and(same)
        }
        _ => false,
    }
}

/// `set_attachment` on the bound framebuffer, releasing what the point held.
fn replace_attachment(c: &mut GlContext, attachment: GLenum, type_: GLenum, name: GLuint, level: GLint, layer: GLint) {
    if name != 0
        && REATTACH_SAME_KEEPS.load(core::sync::atomic::Ordering::Relaxed)
        && holds_same(c, attachment, type_, name, level, layer)
    {
        return; /* gl_set_reattach_same_keeps: nothing changes */
    }
    super::draw::flush_parked_clear(c); /* to the images it was recorded for */
    /* A clear still pending on the bound framebuffer (glClear is lazy) goes
     * out first, to the images it was recorded for: left pending, it landed
     * on the image attached now (an empty point included), was cut to that
     * image's size, or was lost with an incomplete framebuffer. Deleting an
     * image has dropped its part already ([`settle_clear_of_deleted`]).
     *
     * A depth or stencil clear alone stays pending where that changes no
     * defined pixel, because sending it out made a frame of its own: when
     * another point changes and the framebuffer's size does not, or when its
     * own image was deleted and made anew (dEQP-GLES2
     * fbo.render.recreate_*.rebind_*; tests/mali_rebind_stencil_gl.rs and
     * mali_zs_words.rs). */
    let bound = c.bound_framebuffer;
    if bound_clear_changes(c, attachment, GlAttachment { type_, name, level, layer }) {
        super::draw::flush_bound_clear(c);
    }
    let Some(fb) = c.framebuffer(bound) else { return };
    let old = held_by(fb, attachment);
    set_attachment(fb, attachment, type_, name, level, layer);
    for (t, n) in old {
        attachment_released(c, t, n);
    }
}

/* ---- the C names of the above (gl_internal.h): the on-silicon test suite and
 * the samples' glue call them. */

/// The render target of the current context: a pointer to the real descriptor
/// inside the context, null (and `*w` = `*h` = 0) when there is none;
/// `offset` (may be null) receives the byte offset of the attached
/// level/face/layer inside that storage.
#[no_mangle]
pub unsafe extern "C" fn gl_fb_target(w: *mut u32, h: *mut u32, offset: *mut u32) -> *mut OsalGpuMem {
    // SAFETY: the C contract: `w` and `h` point at writable uint32_t, `offset`
    // is null or does.
    unsafe {
        w.write_unaligned(0);
        h.write_unaligned(0);
        if !offset.is_null() {
            offset.write_unaligned(0);
        }
    }
    let Some(c) = context::current() else {
        return core::ptr::null_mut();
    };
    let Some((loc, tw, th, toff)) = target_loc(c) else {
        return core::ptr::null_mut();
    };
    stamp_target_use(c, loc); /* the caller renders into it */
    // SAFETY: as above.
    unsafe {
        w.write_unaligned(tw);
        h.write_unaligned(th);
        if !offset.is_null() {
            offset.write_unaligned(toff);
        }
    }
    mem_at_mut(c, loc)
}

/// Colour attachment `n` (n >= 1) of the bound framebuffer: false when there
/// is none. Attachment 0 is [`gl_fb_target`].
///
/// # Safety
/// `gpu`, `w`, `h` and `format` must each point at a writable value of their
/// type (the C contract).
#[no_mangle]
pub unsafe extern "C" fn gl_fb_target_n(n: u8, gpu: *mut u64, w: *mut u32, h: *mut u32, format: *mut u8) -> bool {
    let Some(c) = context::current() else {
        return false;
    };
    let Some((g, tw, th, f)) = fb_target_n(c, n) else {
        return false;
    };
    // SAFETY: the C contract above.
    unsafe {
        gpu.write_unaligned(g);
        w.write_unaligned(tw);
        h.write_unaligned(th);
        format.write_unaligned(f);
    }
    true
}

/// `enum gles_surf_format` of the bound target (RGBA8888 without a context).
#[no_mangle]
pub unsafe extern "C" fn gl_fb_target_format() -> u8 {
    context::current().map_or(GLES_SURF_RGBA8888, |c| fb_target_format(c))
}

#[no_mangle]
pub unsafe extern "C" fn gl_fb_flip_y() -> bool {
    context::current().is_none_or(|c| fb_flip_y(c))
}

#[no_mangle]
pub unsafe extern "C" fn gl_fb_texture_deleted(texture: GLuint) {
    if let Some(c) = context::current() {
        texture_deleted(c, texture);
    }
}

#[no_mangle]
pub unsafe extern "C" fn gl_fb_renderbuffer_deleted(renderbuffer: GLuint) {
    if let Some(c) = context::current() {
        renderbuffer_deleted(c, renderbuffer);
    }
}

/* --------------------------------------------------------------------------- */
/* framebuffer objects */

#[no_mangle]
pub unsafe extern "C" fn glGenFramebuffers(n: GLsizei, framebuffers: *mut GLuint) {
    gl_trace!(glGenFramebuffers);
    if n < 0 {
        context::set_error_no_ctx(GL_INVALID_VALUE, "glGenFramebuffers");
        return;
    }
    let Some(c) = context::current() else { return };
    if framebuffers.is_null() {
        return;
    }
    let n = n as usize;
    let mut made = 0;

    for (h, fb) in c.framebuffers.iter_mut().enumerate().take(MAX_FRAMEBUFFERS).skip(1) {
        if made >= n {
            break;
        }
        if !fb.used {
            *fb = FRAMEBUFFER_ZERO;
            fb.used = true;
            high_water::took(Table::Framebuffers, c.index);
            // SAFETY: the application passes room for `n` names; GLuint
            // arrays are not assumed aligned.
            unsafe { framebuffers.add(made).write_unaligned(h as GLuint) };
            made += 1;
        }
    }
    if made < n {
        /* the fixed pool is full: the rest are 0, and a client that binds
         * name 0 hits the default framebuffer instead (upstream 7219228) */
        c.set_error(GL_OUT_OF_MEMORY, "glGenFramebuffers");
    }
    for i in made..n {
        // SAFETY: as above.
        unsafe { framebuffers.add(i).write_unaligned(0) };
    }
}

#[no_mangle]
pub unsafe extern "C" fn glDeleteFramebuffers(n: GLsizei, framebuffers: *const GLuint) {
    gl_trace!(glDeleteFramebuffers);
    if n < 0 {
        context::set_error_no_ctx(GL_INVALID_VALUE, "glDeleteFramebuffers");
        return;
    }
    let Some(c) = context::current() else { return };
    if framebuffers.is_null() {
        return;
    }
    /* a parked clear reaches its renderbuffers, which outlive the object */
    super::draw::flush_parked_clear(c);
    for i in 0..n as usize {
        // SAFETY: the application passes `n` names (n >= 0 checked above),
        // not necessarily aligned.
        let Some(h) = names::slot_of(c, Kind::Framebuffer, unsafe { framebuffers.add(i).read_unaligned() }) else {
            continue;
        };
        if c.framebuffer_ref(h).is_none() {
            continue;
        }
        super::draw::flush_deleted_clear(c, h); /* its images may live on */
        names::forget(c, Kind::Framebuffer, h);
        if c.bound_framebuffer == h {
            c.bound_framebuffer = 0; /* GL: rebinds the default */
        }
        if c.read_fb_split && c.bound_read_framebuffer == h {
            c.bound_read_framebuffer = 0;
        }
        let held: [(GLenum, GLuint); CAP_COLOR_ATTACHMENTS + 2] = {
            let fb = &c.framebuffers[h as usize];
            let mut held = [(GL_NONE, 0); CAP_COLOR_ATTACHMENTS + 2];
            for (dst, a) in held.iter_mut().zip(attachment_points(fb)) {
                *dst = (a.type_, a.name);
            }
            held
        };
        c.framebuffers_mut()[h as usize] = FRAMEBUFFER_ZERO;
        high_water::gave(Table::Framebuffers, c.index);
        for (t, n) in held {
            attachment_released(c, t, n); /* an orphan it alone still held */
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn glIsFramebuffer(framebuffer: GLuint) -> GLboolean {
    gl_trace!(glIsFramebuffer);
    /* a generated name is a framebuffer object only once bound (ES 2.0 4.4.1) */
    match context::current()
        .and_then(|c| names::slot_of(c, Kind::Framebuffer, framebuffer).and_then(|s| c.framebuffer_ref(s)))
    {
        Some(fb) if fb.bound => GL_TRUE_B,
        _ => GL_FALSE_B,
    }
}

#[no_mangle]
pub unsafe extern "C" fn glBindFramebuffer(target: GLenum, framebuffer: GLuint) {
    gl_trace!(glBindFramebuffer);
    let Some(c) = context::current() else { return };
    if !is_public_fb_target(target) {
        c.set_error(GL_INVALID_ENUM, "glBindFramebuffer");
        return;
    }
    /* the slot the name lives in; a name past the pool borrows one */
    let Some(framebuffer) = names::bind_slot(c, Kind::Framebuffer, framebuffer, |s| !c.framebuffers[s].used) else {
        c.set_error(GL_OUT_OF_MEMORY, "glBindFramebuffer");
        return;
    };
    if framebuffer != 0 {
        let fb = &mut c.framebuffers[framebuffer as usize];
        if !fb.used {
            /* a name not from glGenFramebuffers: created on first bind */
            *fb = FRAMEBUFFER_ZERO;
            fb.used = true;
            high_water::took(Table::Framebuffers, c.index);
        }
        fb.bound = true;
    }
    /* ES 3.0 4.4.1: GL_FRAMEBUFFER binds both, the other two one each */
    match target {
        GL_READ_FRAMEBUFFER => {
            if !c.read_fb_split {
                c.read_fb_split = true;
            }
            c.bound_read_framebuffer = framebuffer;
        }
        GL_DRAW_FRAMEBUFFER => {
            if !c.read_fb_split {
                c.read_fb_split = true;
                c.bound_read_framebuffer = c.bound_framebuffer;
            }
            c.bound_framebuffer = framebuffer;
        }
        _ => {
            c.read_fb_split = false;
            c.bound_read_framebuffer = framebuffer;
            c.bound_framebuffer = framebuffer;
        }
    }
    /* a full clear of the framebuffer left waits on it (docs/notes/pvr-extra-kick.md) */
    super::draw::framebuffer_rebound(c);
}

/// The READ framebuffer (ES 3.0 4.4.1): what glReadPixels and glCopyTex*
/// read, and what a GL_READ_FRAMEBUFFER target names.
pub fn read_framebuffer(c: &GlContext) -> GLuint {
    if c.read_fb_split {
        c.bound_read_framebuffer
    } else {
        c.bound_framebuffer
    }
}

/// GL_IMPLEMENTATION_COLOR_READ_FORMAT and _TYPE of the READ framebuffer's
/// read buffer (ES 3.0 6.1.7): the pair glReadPixels takes for it besides
/// RGBA/UNSIGNED_BYTE -- an integer buffer's only one, RGBA_INTEGER with INT
/// (signed) or UNSIGNED_INT (unsigned), a 10/10/10/2 buffer's RGBA with
/// UNSIGNED_INT_2_10_10_10_REV (as Mesa's `_mesa_get_color_read_type`, only
/// where [`rgb10a2_surface`] stores the class) -- and RGBA/UNSIGNED_BYTE for
/// every other.
///
/// A float buffer (the 16F ones under GL_EXT_color_buffer_half_float, R32F,
/// RG32F, RGBA32F and R11F_G11F_B10F under GL_EXT_color_buffer_float) takes
/// RGBA/FLOAT (EXT_color_buffer_float's addition to ES 3.0 4.3.2) and this
/// pair, RGBA/UNSIGNED_BYTE (clamped to [0, 1]): one answer for every float
/// buffer, the one the 16F buffers have always given
/// (tests/es3_readpixels_half_float.rs), and a pair of table 3.2 that any
/// colour buffer's bytes convert to.
pub fn implementation_color_read(c: &GlContext) -> (GLenum, GLenum) {
    let read = read_framebuffer(c);
    let (kind, packed) = c
        .framebuffer_ref(read)
        .filter(|_| read != 0)
        .and_then(|fb| match fb.read_index as usize {
            0 => Some(&fb.color),
            n if n < CAP_COLOR_ATTACHMENTS => Some(&fb.color_n[n - 1]),
            _ => None,
        })
        .and_then(|a| attachment_storage(c, a))
        .map_or((ColorKind::Float, false), |s| {
            (color_kind(s.internalformat), s.internalformat == GL_RGB10_A2 && rgb10a2_renderbuffer_surface(s.samples))
        });
    if packed {
        return (GL_RGBA, GL_UNSIGNED_INT_2_10_10_10_REV);
    }
    match kind {
        ColorKind::Int => (GL_RGBA_INTEGER, GL_INT),
        ColorKind::Uint => (GL_RGBA_INTEGER, GL_UNSIGNED_INT),
        ColorKind::Float => (GL_RGBA, GL_UNSIGNED_BYTE),
    }
}

/// Run `f` with the READ framebuffer where the rest of the core looks for
/// "the" framebuffer (`bound_framebuffer`), when it is another one than the
/// draw framebuffer: `f` is the entry point itself, called again, and finds
/// the two equal. A clear still pending for the draw framebuffer goes out
/// first. Returns None when the bindings are one (the caller goes on).
pub fn as_read<R>(c: &mut GlContext, f: impl FnOnce() -> R) -> Option<R> {
    let read = read_framebuffer(c);
    if read == c.bound_framebuffer {
        return None;
    }
    super::draw::flush_pending_clear(c);
    let (draw, split) = (c.bound_framebuffer, c.read_fb_split);
    c.bound_framebuffer = read;
    c.read_fb_split = false;
    let r = f();
    if let Some(c) = context::current() {
        c.bound_framebuffer = draw;
        c.bound_read_framebuffer = read;
        c.read_fb_split = split;
    }
    Some(r)
}

#[no_mangle]
pub unsafe extern "C" fn glFramebufferTexture2D(
    target: GLenum,
    attachment: GLenum,
    textarget: GLenum,
    texture: GLuint,
    level: GLint,
) {
    if target == GL_READ_FRAMEBUFFER {
        if let Some(c) = context::current() {
            if as_read(c, || unsafe { glFramebufferTexture2D(GL_FRAMEBUFFER, attachment, textarget, texture, level) })
                .is_some()
            {
                return;
            }
        }
    }
    gl_trace!(glFramebufferTexture2D);
    const FN: &str = "glFramebufferTexture2D";
    let Some(c) = context::current() else { return };
    let face = (GL_TEXTURE_CUBE_MAP_POSITIVE_X..=GL_TEXTURE_CUBE_MAP_NEGATIVE_Z).contains(&textarget);

    if !is_public_fb_target(target) || (textarget != GL_TEXTURE_2D && !face) {
        c.set_error(GL_INVALID_ENUM, FN);
        return;
    }
    if c.bound_framebuffer == 0 {
        c.set_error(GL_INVALID_OPERATION, FN);
        return;
    }

    let bound = c.bound_framebuffer;

    if c.framebuffer_ref(bound).is_none() || !is_public_attachment_point(attachment) {
        c.set_error(GL_INVALID_ENUM, FN);
        return;
    }
    /* A name glGenTextures handed out is not a texture until it has been
     * bound, and attaching one that is not is GL_INVALID_OPERATION
     * (ES 2.0 4.4.3): `texture_object`, not `texture_ref`. */
    let texture = match (texture, names::slot_of(c, Kind::Texture, texture)) {
        (0, _) => 0,
        (_, Some(s)) if c.texture_object(s).is_some() => s,
        _ => {
            c.set_error(GL_INVALID_OPERATION, FN);
            return;
        }
    };
    if level < 0 || level >= CAP_MIP_LEVELS as GLint {
        c.set_error(GL_INVALID_VALUE, FN);
        return;
    }
    /* `textarget` must name the kind of texture it was given: a cube map face
     * of a 2D texture, or GL_TEXTURE_2D of a cube map, is
     * GL_INVALID_OPERATION (ES 2.0 4.4.3). */
    if let Some(t) = c.texture_object(texture) {
        let is_cube = t.target == GL_TEXTURE_CUBE_MAP;
        if is_cube != face {
            c.set_error(GL_INVALID_OPERATION, FN);
            return;
        }
    }
    let layer = if face { textarget.wrapping_sub(GL_TEXTURE_CUBE_MAP_POSITIVE_X) as GLint } else { 0 };
    debug_assert_eq!(bound, c.bound_framebuffer);
    /* a level above 0 is rendered into and read through the storage: a
     * chain the backend made in its own image comes back first */
    if level > 0 {
        super::texture::chain_back(c, texture as usize);
    }
    widen_colour_texture(c, attachment, texture, FN);
    replace_attachment(c, attachment, GL_TEXTURE, texture, level, layer);
    note_level_attached(c, texture, level);
}

/// A texture attached at a colour attachment point is rendered into: a
/// GL_R8 / GL_RG8 one held narrow moves to the RGBA8 store first
/// (`texture::widen_for_render`), the one every colour path works on. When
/// that storage cannot be had the texture stays narrow, which no attachment
/// takes (`attachment_storage`), and the call raises GL_OUT_OF_MEMORY; the
/// attachment is still recorded, as GL's state requires.
fn widen_colour_texture(c: &mut GlContext, attachment: GLenum, texture: GLuint, func: &str) {
    let colour = !matches!(attachment, GL_DEPTH_ATTACHMENT | GL_STENCIL_ATTACHMENT | GL_DEPTH_STENCIL_ATTACHMENT);
    if texture != 0 && colour && !super::texture::widen_for_render(c, texture as usize) {
        c.set_error(GL_OUT_OF_MEMORY, func);
    }
}

/// Is a level above 0 of texture `ti` attached to a framebuffer of `c` or of
/// another context of its share group? Such a level is rendered into and read
/// through the storage, so glGenerateMipmap keeps the chain there (texture.rs)
/// rather than in a backend's image. Another context's framebuffer counts
/// because its next read or draw only binds it, which asks no chain back
/// (ES 3.0.6 D.3.3 rule 2: it sees the new levels once the call completed).
pub(super) fn level_above_zero_attached(c: &GlContext, ti: usize) -> bool {
    let attached = |c: &GlContext| {
        c.framebuffers.iter().filter(|fb| fb.used).any(|fb| {
            [&fb.color, &fb.depth, &fb.stencil]
                .into_iter()
                .chain(fb.color_n.iter())
                .any(|a| a.type_ == GL_TEXTURE && a.name as usize == ti && a.level > 0)
        })
    };
    attached(c) || context::contexts_of(c.group, Some(c.index)).any(|other| attached(other))
}

/// Rendering into a level fills it: the sampler may then walk down to it
/// (Qt prefilters a light probe level by level). Detaching (`texture` 0)
/// fills nothing.
fn note_level_attached(c: &mut GlContext, texture: GLuint, level: GLint) {
    if let Some(t) = c.texture(texture) {
        if level >= 0 && (t.levels_written as GLint) < level + 1 {
            t.levels_written = (level + 1) as u8;
        }
    }
}

/// OpenGL ES 3.0: one layer of a 2D texture array (or face of a cube map) as
/// the attachment.
#[no_mangle]
pub unsafe extern "C" fn glFramebufferTextureLayer(
    target: GLenum,
    attachment: GLenum,
    texture: GLuint,
    level: GLint,
    layer: GLint,
) {
    const FN: &str = "glFramebufferTextureLayer";
    /* the READ framebuffer when it is not the draw one (ES 3.0 4.4.1) */
    if target == GL_READ_FRAMEBUFFER {
        if let Some(c) = context::current() {
            if as_read(c, || unsafe { glFramebufferTextureLayer(GL_FRAMEBUFFER, attachment, texture, level, layer) })
                .is_some()
            {
                return;
            }
        }
    }
    gl_trace!(glFramebufferTextureLayer);
    let Some(c) = context::current() else { return };
    if !is_public_fb_target(target) {
        c.set_error(GL_INVALID_ENUM, FN);
        return;
    }
    if c.bound_framebuffer == 0 {
        c.set_error(GL_INVALID_OPERATION, FN);
        return;
    }

    let bound = c.bound_framebuffer;

    if c.framebuffer_ref(bound).is_none() || !is_public_attachment_point(attachment) {
        c.set_error(GL_INVALID_ENUM, FN);
        return;
    }
    // As glFramebufferTexture2D: a name with no object behind it.
    let texture = match (texture, names::slot_of(c, Kind::Texture, texture)) {
        (0, _) => 0,
        (_, Some(s)) if c.texture_object(s).is_some() => s,
        _ => {
            c.set_error(GL_INVALID_OPERATION, FN);
            return;
        }
    };
    /* ES 3.0 4.4.2: a 3D or a 2D array texture, nothing else (dEQP
     * negative_api.buffer.framebuffer_texture_layer hands a 2D one) */
    if texture != 0 && !c.texture_ref(texture).is_some_and(|t| matches!(t.target, GL_TEXTURE_3D | GL_TEXTURE_2D_ARRAY))
    {
        c.set_error(GL_INVALID_OPERATION, FN);
        return;
    }
    if level < 0 || level >= CAP_MIP_LEVELS as GLint || !(0..=255).contains(&layer) {
        c.set_error(GL_INVALID_VALUE, FN);
        return;
    }
    /* as glFramebufferTexture2D: a level above 0 is rendered into and read
     * through the storage, so a chain the backend made in its own image
     * comes back first */
    if level > 0 {
        super::texture::chain_back(c, texture as usize);
    }
    widen_colour_texture(c, attachment, texture, FN);
    replace_attachment(c, attachment, GL_TEXTURE, texture, level, layer);
    note_level_attached(c, texture, level);
}

#[no_mangle]
pub unsafe extern "C" fn glFramebufferRenderbuffer(
    target: GLenum,
    attachment: GLenum,
    renderbuffertarget: GLenum,
    renderbuffer: GLuint,
) {
    if target == GL_READ_FRAMEBUFFER {
        if let Some(c) = context::current() {
            if as_read(c, || unsafe {
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, attachment, renderbuffertarget, renderbuffer)
            })
            .is_some()
            {
                return;
            }
        }
    }
    gl_trace!(glFramebufferRenderbuffer);
    const FN: &str = "glFramebufferRenderbuffer";
    let Some(c) = context::current() else { return };
    if !is_public_fb_target(target) || renderbuffertarget != GL_RENDERBUFFER {
        c.set_error(GL_INVALID_ENUM, FN);
        return;
    }
    if c.bound_framebuffer == 0 {
        c.set_error(GL_INVALID_OPERATION, FN);
        return;
    }

    let bound = c.bound_framebuffer;

    if c.framebuffer_ref(bound).is_none() || !is_public_attachment_point(attachment) {
        c.set_error(GL_INVALID_ENUM, FN);
        return;
    }
    /* As glFramebufferTexture2D: a generated but never bound name is no
     * renderbuffer object yet, and attaching it is GL_INVALID_OPERATION. */
    let renderbuffer = match (renderbuffer, names::slot_of(c, Kind::Renderbuffer, renderbuffer)) {
        (0, _) => 0,
        (_, Some(s)) if c.renderbuffer_object(s).is_some() => s,
        _ => {
            c.set_error(GL_INVALID_OPERATION, FN);
            return;
        }
    };
    debug_assert_eq!(bound, c.bound_framebuffer);
    replace_attachment(c, attachment, GL_RENDERBUFFER, renderbuffer, 0, 0);
}

#[no_mangle]
pub unsafe extern "C" fn glCheckFramebufferStatus(target: GLenum) -> GLenum {
    /* the READ framebuffer when it is not the draw one (ES 3.0 4.4.1) */
    if target == GL_READ_FRAMEBUFFER {
        if let Some(c) = context::current() {
            if let Some(r) = as_read(c, || unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }) {
                return r;
            }
        }
    }
    gl_trace!(glCheckFramebufferStatus);
    let Some(c) = context::current() else { return 0 };
    /* ES 3.0: the draw and read targets name the one binding (see glBindFramebuffer) */
    if !is_public_fb_target(target) {
        c.set_error(GL_INVALID_ENUM, "glCheckFramebufferStatus");
        return 0;
    }
    if c.bound_framebuffer == 0 {
        return GL_FRAMEBUFFER_COMPLETE;
    }

    match c.framebuffer_ref(c.bound_framebuffer) {
        Some(fb) => check_status(c, fb),
        None => GL_FRAMEBUFFER_UNSUPPORTED,
    }
}

/// Every `pname` `glGetFramebufferAttachmentParameteriv` accepts in ES 3.0,
/// whether or not this library can answer it for an attached object. It says
/// "this enum is a framebuffer attachment query", which is what separates
/// INVALID_OPERATION (a good enum the state cannot answer) from INVALID_ENUM
/// (not one of these at all).
fn is_attachment_pname(pname: GLenum) -> bool {
    matches!(
        pname,
        GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE
            | GL_FRAMEBUFFER_ATTACHMENT_OBJECT_NAME
            | GL_FRAMEBUFFER_ATTACHMENT_TEXTURE_LEVEL
            | GL_FRAMEBUFFER_ATTACHMENT_TEXTURE_CUBE_MAP_FACE
            | GL_FRAMEBUFFER_ATTACHMENT_TEXTURE_LAYER
            | GL_FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING
            | GL_FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE
            | GL_FRAMEBUFFER_ATTACHMENT_RED_SIZE
            | GL_FRAMEBUFFER_ATTACHMENT_GREEN_SIZE
            | GL_FRAMEBUFFER_ATTACHMENT_BLUE_SIZE
            | GL_FRAMEBUFFER_ATTACHMENT_ALPHA_SIZE
            | GL_FRAMEBUFFER_ATTACHMENT_DEPTH_SIZE
            | GL_FRAMEBUFFER_ATTACHMENT_STENCIL_SIZE
    )
}

/// What an attachment's image is, for the ES 3.0 size/type/encoding queries:
/// (red, green, blue, alpha, depth, stencil bits, component type, encoding).
pub(super) struct AttachmentBits {
    pub(super) rgba: [GLint; 4],
    pub(super) depth: GLint,
    pub(super) stencil: GLint,
    pub(super) component_type: GLenum,
    pub(super) encoding: GLenum,
}

impl AttachmentBits {
    const NONE: AttachmentBits =
        AttachmentBits { rgba: [0; 4], depth: 0, stencil: 0, component_type: GL_NONE, encoding: GL_LINEAR };

    fn color(rgba: [GLint; 4], component_type: GLenum) -> AttachmentBits {
        AttachmentBits { rgba, component_type, ..AttachmentBits::NONE }
    }
}

/// The bits of a renderbuffer of `internalformat` (0: no storage yet, every
/// size 0 -- ES 3.0 6.1.13 for an unspecified image) and `samples` samples.
pub(super) fn renderbuffer_bits(internalformat: GLenum, samples: u8) -> AttachmentBits {
    let un = GL_UNSIGNED_NORMALIZED;
    match internalformat {
        GL_RGBA4 => AttachmentBits::color([4, 4, 4, 4], un),
        GL_RGB5_A1 => AttachmentBits::color([5, 5, 5, 1], un),
        GL_RGB565 => AttachmentBits::color([5, 6, 5, 0], un),
        GL_RGB8 | GL_RGB => AttachmentBits::color([8, 8, 8, 0], un),
        GL_RGBA8 | GL_RGBA | GL_BGRA_EXT | GL_BGRA8_EXT => AttachmentBits::color([8, 8, 8, 8], un),
        /* the 10/10/10/2 the name asks for where its surface is stored
         * (`renderbuffer_surf_format`); held as RGBA8 elsewhere
         * (`is_color_format`): eight bits a channel, the same as
         * glGetRenderbufferParameteriv says */
        GL_RGB10_A2 if rgb10a2_renderbuffer_surface(samples) => AttachmentBits::color([10, 10, 10, 2], un),
        GL_RGB10_A2 if !crate::REPORT_ES2 => AttachmentBits::color([8, 8, 8, 8], un),
        GL_SRGB8_ALPHA8 => AttachmentBits { encoding: GL_SRGB, ..AttachmentBits::color([8, 8, 8, 8], un) },
        GL_R8 => AttachmentBits::color([8, 0, 0, 0], un),
        GL_RG8 => AttachmentBits::color([8, 8, 0, 0], un),
        GL_RGBA16F => AttachmentBits::color([16, 16, 16, 16], GL_FLOAT),
        /* RGB16F keeps four half-float channels, three of them the format's */
        GL_RGB16F => AttachmentBits::color([16, 16, 16, 0], GL_FLOAT),
        GL_R16F => AttachmentBits::color([16, 0, 0, 0], GL_FLOAT),
        GL_RG16F => AttachmentBits::color([16, 16, 0, 0], GL_FLOAT),
        GL_R32F => AttachmentBits::color([32, 0, 0, 0], GL_FLOAT),
        /* GL_EXT_color_buffer_float's, in their own surfaces (no
         * renderbuffer has them unless the extension's rule holds) */
        GL_RG32F if !crate::REPORT_ES2 => AttachmentBits::color([32, 32, 0, 0], GL_FLOAT),
        GL_RGBA32F if !crate::REPORT_ES2 => AttachmentBits::color([32, 32, 32, 32], GL_FLOAT),
        GL_R11F_G11F_B10F if !crate::REPORT_ES2 => AttachmentBits::color([11, 11, 10, 0], GL_FLOAT),
        GL_DEPTH_COMPONENT16 => AttachmentBits { depth: 16, component_type: un, ..AttachmentBits::NONE },
        GL_DEPTH_COMPONENT24 => AttachmentBits { depth: 24, component_type: un, ..AttachmentBits::NONE },
        GL_DEPTH_COMPONENT32F => AttachmentBits { depth: 32, component_type: GL_FLOAT, ..AttachmentBits::NONE },
        GL_DEPTH24_STENCIL8 | GL_DEPTH_STENCIL => {
            AttachmentBits { depth: 24, stencil: 8, component_type: un, ..AttachmentBits::NONE }
        }
        GL_DEPTH32F_STENCIL8 => {
            AttachmentBits { depth: 32, stencil: 8, component_type: GL_FLOAT, ..AttachmentBits::NONE }
        }
        GL_STENCIL_INDEX8 => AttachmentBits { stencil: 8, component_type: GL_UNSIGNED_INT, ..AttachmentBits::NONE },
        f if is_integer_color_format(f) => {
            let l = integer_surf_format(f).and_then(gles_surf_int_layout);
            let Some(l) = l else { return AttachmentBits::NONE };
            let b = l.bits as GLint;
            let rgba = match l.channels {
                1 => [b, 0, 0, 0],
                2 => [b, b, 0, 0],
                _ if l.bits == 10 => [10, 10, 10, 2],
                _ => [b; 4],
            };
            AttachmentBits::color(rgba, if l.signed { GL_INT } else { GL_UNSIGNED_INT })
        }
        _ => AttachmentBits::NONE,
    }
}

/// The bits of a texture level's image: a sized depth format's from the
/// name it was specified with (`GlTexture::depth_bits`), whatever the back
/// end stores it as; every other from the format and type (the store does
/// not keep a colour's sized name; an RGB565 or RGBA4 texture reads as 8 bits
/// a channel, which is what it is stored at).
pub(super) fn texture_bits(t: &context::GlTexture) -> AttachmentBits {
    if t.mem.impl_.is_null() && t.width == 0 {
        return AttachmentBits::NONE;
    }
    /* an ES 3.0 sized format of es3_formats: its base format and type say
     * GL_RGBA_INTEGER and such, which the table below does not know */
    if let Some(e) = super::es3_formats::by_index(t.es3_fmt) {
        return es3_texture_bits(e, t.texfmt);
    }
    if t.depth_bits != 0 {
        let component_type = if t.depth_bits == 32 { GL_FLOAT } else { GL_UNSIGNED_NORMALIZED };
        let stencil = if t.format == GL_DEPTH_STENCIL { 8 } else { 0 };
        return AttachmentBits { depth: t.depth_bits.into(), stencil, component_type, ..AttachmentBits::NONE };
    }
    /* sRGB texels (SRGB8_ALPHA8, or SRGB8 with its alpha byte 255) */
    if t.texfmt == backend::GLES_TEXFMT_SRGB8_A8 {
        let a = if t.format == GL_RGB { 0 } else { 8 };
        return AttachmentBits { encoding: GL_SRGB, ..AttachmentBits::color([8, 8, 8, a], GL_UNSIGNED_NORMALIZED) };
    }
    let float = matches!(t.type_, GL_HALF_FLOAT | GL_HALF_FLOAT_OES | GL_FLOAT);
    let (bits, ct) = if float {
        (if t.type_ == GL_FLOAT && t.texfmt != GLES_TEXFMT_RGBA16F { 32 } else { 16 }, GL_FLOAT)
    } else {
        (8, GL_UNSIGNED_NORMALIZED)
    };
    match t.format {
        GL_RGBA | GL_BGRA_EXT => AttachmentBits::color([bits; 4], ct),
        GL_RGB => AttachmentBits::color([bits, bits, bits, 0], ct),
        GL_RG => AttachmentBits::color([bits, bits, 0, 0], ct),
        GL_RED | GL_LUMINANCE => AttachmentBits::color([bits, 0, 0, 0], ct),
        GL_ALPHA => AttachmentBits::color([0, 0, 0, bits], ct),
        GL_LUMINANCE_ALPHA => AttachmentBits::color([bits, 0, 0, bits], ct),
        /* an unsized depth: one float a texel (R32F storage, texture.rs
         * `sized_format`), filled from the transfer type; a float depth keeps all 32 bits
         * (dEQP state_query.fbo.framebuffer_attachment_x_size_texture
         * wants DEPTH_COMPONENT32F at least 32) */
        GL_DEPTH_COMPONENT if !crate::REPORT_ES2 && t.type_ == GL_FLOAT => {
            AttachmentBits { depth: 32, component_type: GL_FLOAT, ..AttachmentBits::NONE }
        }
        GL_DEPTH_COMPONENT => {
            AttachmentBits { depth: 24, component_type: GL_UNSIGNED_NORMALIZED, ..AttachmentBits::NONE }
        }
        GL_DEPTH_STENCIL if !crate::REPORT_ES2 && t.type_ == GL_FLOAT_32_UNSIGNED_INT_24_8_REV => {
            AttachmentBits { depth: 32, stencil: 8, component_type: GL_FLOAT, ..AttachmentBits::NONE }
        }
        GL_DEPTH_STENCIL => {
            AttachmentBits { depth: 24, stencil: 8, component_type: GL_UNSIGNED_NORMALIZED, ..AttachmentBits::NONE }
        }
        _ => AttachmentBits::NONE,
    }
}

/// The bits of a texture of an es3_formats format, kept in storage class
/// `texfmt`: the format's own channels and component type (dEQP-GLES3
/// state_query.fbo.framebuffer_attachment_component_type asks for every
/// colour-renderable one), at the precision the class holds. An integer
/// class is the four-channel twin of the name's own width; the 10-bit
/// formats read 10/10/10/2 where the class is 10-bit, and RGB10_A2 held as
/// RGBA8 reads eight.
fn es3_texture_bits(e: &super::es3_formats::Es3Format, texfmt: u8) -> AttachmentBits {
    use super::es3_formats::Class;
    let comps = e.comps as usize;
    let first = |bits: GLint| -> [GLint; 4] { core::array::from_fn(|i| if i < comps { bits } else { 0 }) };
    match e.class {
        Class::Int | Class::Uint => {
            let ct = if e.class == Class::Int { GL_INT } else { GL_UNSIGNED_INT };
            let rgba = match texfmt {
                backend::GLES_TEXFMT_RGB10A2UI => [10, 10, 10, 2],
                backend::GLES_TEXFMT_RGBA8UI
                | backend::GLES_TEXFMT_RGBA8I
                | backend::GLES_TEXFMT_R8UI
                | backend::GLES_TEXFMT_R8I
                | backend::GLES_TEXFMT_RG8UI
                | backend::GLES_TEXFMT_RG8I => first(8),
                backend::GLES_TEXFMT_RGBA16UI
                | backend::GLES_TEXFMT_RGBA16I
                | backend::GLES_TEXFMT_R16UI
                | backend::GLES_TEXFMT_R16I
                | backend::GLES_TEXFMT_RG16UI
                | backend::GLES_TEXFMT_RG16I => first(16),
                _ => first(32),
            };
            AttachmentBits::color(rgba, ct)
        }
        Class::Unorm => {
            let rgba = if texfmt == backend::GLES_TEXFMT_RGB10A2 { [10, 10, 10, 2] } else { [8; 4] };
            AttachmentBits::color(rgba, GL_UNSIGNED_NORMALIZED)
        }
        /* eight bits whether the class is RGBA8_SNORM, R8_SNORM, RG8_SNORM
         * or the half-float fallback, which holds at least that */
        Class::Snorm => AttachmentBits::color(first(8), GL_SIGNED_NORMALIZED),
        Class::Float => {
            let rgba = match texfmt {
                backend::GLES_TEXFMT_R11G11B10F => [11, 11, 10, 0],
                backend::GLES_TEXFMT_RGB9E5 => [9, 9, 9, 0],
                backend::GLES_TEXFMT_RGBA32F => first(32),
                _ => first(16),
            };
            AttachmentBits::color(rgba, GL_FLOAT)
        }
    }
}

/// The answer to one of the ES 3.0 image pnames for `b`, None for another pname.
fn bits_pname(b: &AttachmentBits, pname: GLenum) -> Option<GLint> {
    Some(match pname {
        GL_FRAMEBUFFER_ATTACHMENT_RED_SIZE => b.rgba[0],
        GL_FRAMEBUFFER_ATTACHMENT_GREEN_SIZE => b.rgba[1],
        GL_FRAMEBUFFER_ATTACHMENT_BLUE_SIZE => b.rgba[2],
        GL_FRAMEBUFFER_ATTACHMENT_ALPHA_SIZE => b.rgba[3],
        GL_FRAMEBUFFER_ATTACHMENT_DEPTH_SIZE => b.depth,
        GL_FRAMEBUFFER_ATTACHMENT_STENCIL_SIZE => b.stencil,
        GL_FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE => b.component_type as GLint,
        GL_FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING => b.encoding as GLint,
        _ => return None,
    })
}

#[no_mangle]
pub unsafe extern "C" fn glGetFramebufferAttachmentParameteriv(
    target: GLenum,
    attachment: GLenum,
    pname: GLenum,
    params: *mut GLint,
) {
    gl_trace!(glGetFramebufferAttachmentParameteriv);
    /* the READ framebuffer when it is not the draw one (ES 3.0 4.4.1) */
    if target == GL_READ_FRAMEBUFFER {
        if let Some(c) = context::current() {
            if as_read(c, || unsafe {
                glGetFramebufferAttachmentParameteriv(GL_FRAMEBUFFER, attachment, pname, params)
            })
            .is_some()
            {
                return;
            }
        }
    }
    const FN: &str = "glGetFramebufferAttachmentParameteriv";
    let Some(c) = context::current() else { return };
    if params.is_null() {
        return;
    }
    if !is_public_fb_target(target) {
        c.set_error(GL_INVALID_ENUM, FN);
        return;
    }
    let es3 = !crate::REPORT_ES2;
    let put = |v: GLint| {
        // SAFETY: a non-null `params` points at a writable GLint (the GL
        // contract), not necessarily aligned.
        unsafe { params.write_unaligned(v) }
    };
    if c.bound_framebuffer == 0 {
        /* ES 3.0 6.1.13: the default framebuffer's images are named
         * GL_BACK, GL_DEPTH and GL_STENCIL, their type is
         * GL_FRAMEBUFFER_DEFAULT, and their sizes are the surface's (the
         * *_BITS queries). An attachment point name is GL_INVALID_OPERATION.
         * ES 2.0 has none of it: every query here is GL_INVALID_OPERATION. */
        if !es3 || !matches!(attachment, GL_BACK | GL_DEPTH | GL_STENCIL) {
            c.set_error(GL_INVALID_OPERATION, FN);
            return;
        }
        let b = match attachment {
            GL_BACK => AttachmentBits::color([8, 8, 8, 8], GL_UNSIGNED_NORMALIZED),
            GL_DEPTH => AttachmentBits { depth: 24, component_type: GL_UNSIGNED_NORMALIZED, ..AttachmentBits::NONE },
            _ => AttachmentBits { stencil: 8, component_type: GL_UNSIGNED_INT, ..AttachmentBits::NONE },
        };
        match pname {
            GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE => put(GL_FRAMEBUFFER_DEFAULT as GLint),
            _ => match bits_pname(&b, pname) {
                Some(v) => put(v),
                None => c.set_error(GL_INVALID_ENUM, FN),
            },
        }
        return;
    }

    let bound = c.bound_framebuffer;
    let Some(fb) = c.framebuffer_ref(bound) else {
        c.set_error(GL_INVALID_ENUM, FN);
        return;
    };
    let a = match attachment {
        GL_COLOR_ATTACHMENT0 => fb.color,
        GL_DEPTH_ATTACHMENT => fb.depth,
        GL_STENCIL_ATTACHMENT => fb.stencil,
        /* ES 3.0 6.1.13: the packed point is queryable when depth and
         * stencil name the same object */
        GL_DEPTH_STENCIL_ATTACHMENT if es3 => {
            let (d, s) = (fb.depth, fb.stencil);
            if (d.type_, d.name, d.level, d.layer) != (s.type_, s.name, s.level, s.layer) {
                c.set_error(GL_INVALID_OPERATION, FN);
                return;
            }
            d
        }
        /* a colour attachment past 0 that exists as a point: ES 3.0, and
         * ES 2.0 with GL_NV_fbo_color_attachments ("Accepted by the
         * <attachment> parameter of ... GetFramebufferAttachmentParameteriv:
         * COLOR_ATTACHMENTi_NV"), which this GL claims on both surfaces */
        n if n > GL_COLOR_ATTACHMENT0 && is_color_point(n) => fb.color_n[(n - GL_COLOR_ATTACHMENT0) as usize - 1],
        /* GL_BACK and friends name the default framebuffer's images */
        GL_BACK | GL_DEPTH | GL_STENCIL if es3 => {
            c.set_error(GL_INVALID_OPERATION, FN);
            return;
        }
        _ => {
            c.set_error(GL_INVALID_ENUM, FN);
            return;
        }
    };

    /* GL_FRAMEBUFFER_ATTACHMENT_TEXTURE_CUBE_MAP_FACE is the face the
     * attachment names, or 0 when the texture is not a cube map. The face is
     * kept in `a.layer`, which an array texture uses for its layer instead
     * (glFramebufferTextureLayer), so it is only a face when the texture
     * really is a cube map. */
    /* (`a.name` is a RENDERBUFFER name for a renderbuffer attachment, and the
     * two name spaces are separate, so the kind is checked first) */
    let tex_target = if a.type_ == GL_TEXTURE { c.texture_ref(a.name).map_or(0, |t| t.target) } else { 0 };
    let cube_face = tex_target == GL_TEXTURE_CUBE_MAP;

    /* An attachment point with nothing attached. The two versions answer
     * differently, and the difference is not cosmetic:
     *
     *   ES 2.0 (4.4.5): only OBJECT_TYPE may be asked. Anything else,
     *   OBJECT_NAME included, is INVALID_ENUM.
     *
     *   ES 3.0 (6.1.13): OBJECT_NAME is legal and answers 0, and any OTHER
     *   attachment pname is INVALID_OPERATION -- not INVALID_ENUM, because
     *   the enum is perfectly valid; it is the state that makes it
     *   unanswerable. A pname that is not an attachment query at all stays
     *   INVALID_ENUM in both.
     */
    if a.type_ == GL_NONE && es3 && pname != GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE {
        if !is_attachment_pname(pname) {
            c.set_error(GL_INVALID_ENUM, FN);
        } else if pname == GL_FRAMEBUFFER_ATTACHMENT_OBJECT_NAME {
            put(0);
        } else {
            c.set_error(GL_INVALID_OPERATION, FN);
        }
        return;
    }

    let v = match pname {
        GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE => a.type_ as GLint,
        GL_FRAMEBUFFER_ATTACHMENT_OBJECT_NAME => {
            if a.type_ == GL_NONE {
                c.set_error(GL_INVALID_ENUM, FN);
                return;
            }
            /* the attachment keeps the slot; the application knows it by its name */
            let kind = if a.type_ == GL_TEXTURE { Kind::Texture } else { Kind::Renderbuffer };
            names::name_of(c, kind, a.name) as GLint
        }
        GL_FRAMEBUFFER_ATTACHMENT_TEXTURE_LEVEL | GL_FRAMEBUFFER_ATTACHMENT_TEXTURE_CUBE_MAP_FACE => {
            if a.type_ != GL_TEXTURE {
                c.set_error(GL_INVALID_ENUM, FN);
                return;
            }
            if pname == GL_FRAMEBUFFER_ATTACHMENT_TEXTURE_LEVEL {
                a.level
            } else if cube_face {
                GL_TEXTURE_CUBE_MAP_POSITIVE_X as GLint + a.layer
            } else {
                0
            }
        }
        /* ES 3.0: the layer of an array or 3D texture attachment, 0 otherwise */
        GL_FRAMEBUFFER_ATTACHMENT_TEXTURE_LAYER if es3 => {
            if a.type_ != GL_TEXTURE {
                c.set_error(GL_INVALID_ENUM, FN);
                return;
            }
            if matches!(tex_target, GL_TEXTURE_2D_ARRAY | GL_TEXTURE_3D) {
                a.layer
            } else {
                0
            }
        }
        /* ES 3.0: the attached image's sizes, component type and encoding.
         * GL_DEPTH_STENCIL_ATTACHMENT has no one component type (6.1.13). */
        p if es3 && bits_pname(&AttachmentBits::NONE, p).is_some() => {
            if p == GL_FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE && attachment == GL_DEPTH_STENCIL_ATTACHMENT {
                c.set_error(GL_INVALID_OPERATION, FN);
                return;
            }
            let b = match a.type_ {
                GL_TEXTURE => c.texture_ref(a.name).map_or(AttachmentBits::NONE, texture_bits),
                _ => c
                    .renderbuffer_ref(a.name)
                    .map_or(AttachmentBits::NONE, |rb| renderbuffer_bits(rb.internalformat, rb.samples)),
            };
            /* a depth or stencil point reads only its own component */
            let b = match attachment {
                GL_DEPTH_ATTACHMENT => AttachmentBits { rgba: [0; 4], stencil: 0, ..b },
                GL_STENCIL_ATTACHMENT => AttachmentBits { rgba: [0; 4], depth: 0, ..b },
                _ => b,
            };
            bits_pname(&b, p).unwrap_or(0)
        }
        _ => {
            c.set_error(GL_INVALID_ENUM, FN);
            return;
        }
    };
    put(v);
}

/* --------------------------------------------------------------------------- */
/* renderbuffers */

#[no_mangle]
pub unsafe extern "C" fn glGenRenderbuffers(n: GLsizei, renderbuffers: *mut GLuint) {
    gl_trace!(glGenRenderbuffers);
    if n < 0 {
        context::set_error_no_ctx(GL_INVALID_VALUE, "glGenRenderbuffers");
        return;
    }
    let Some(c) = context::current() else { return };
    if renderbuffers.is_null() {
        return;
    }
    let n = n as usize;
    let mut made = 0;

    for h in 1..MAX_RENDERBUFFERS {
        if made >= n {
            break;
        }
        if !c.objs().renderbuffers[h].used {
            c.objs().renderbuffers[h] = RENDERBUFFER_ZERO;
            c.objs().renderbuffers[h].used = true;
            high_water::took(Table::Renderbuffers, c.group);
            c.objs().renderbuffers[h].serial = context::next_object_stamp();
            // SAFETY: the application passes room for `n` names; GLuint
            // arrays are not assumed aligned.
            unsafe { renderbuffers.add(made).write_unaligned(h as GLuint) };
            made += 1;
        }
    }
    if made < n {
        /* the fixed pool is full (upstream 7219228) */
        c.set_error(GL_OUT_OF_MEMORY, "glGenRenderbuffers");
    }
    for i in made..n {
        // SAFETY: as above.
        unsafe { renderbuffers.add(i).write_unaligned(0) };
    }
}

#[no_mangle]
pub unsafe extern "C" fn glDeleteRenderbuffers(n: GLsizei, renderbuffers: *const GLuint) {
    gl_trace!(glDeleteRenderbuffers);
    if n < 0 {
        context::set_error_no_ctx(GL_INVALID_VALUE, "glDeleteRenderbuffers");
        return;
    }
    let Some(c) = context::current() else { return };
    if renderbuffers.is_null() {
        return;
    }
    for i in 0..n as usize {
        // SAFETY: the application passes `n` names (n >= 0 checked above),
        // not necessarily aligned.
        let Some(h) = names::slot_of(c, Kind::Renderbuffer, unsafe { renderbuffers.add(i).read_unaligned() }) else {
            continue;
        };
        if c.renderbuffer(h).is_none() {
            continue;
        }
        names::forget(c, Kind::Renderbuffer, h);
        /* an orphan has no name to unbind it by: this context's binding
         * keeps the one it holds */
        if c.renderbuffer_object(h).is_some() {
            binding_follows(c, h, 0);
        }
        if renderbuffer_deleted(c, h) {
            /* still held by a framebuffer that is not bound or by another
             * context: the object stays, the name goes (the orphan rule
             * above) */
            if let Some(rb) = c.renderbuffer(h) {
                rb.orphan = true;
            }
        } else {
            free_renderbuffer(c, h);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn glIsRenderbuffer(renderbuffer: GLuint) -> GLboolean {
    gl_trace!(glIsRenderbuffer);
    /* a generated name is a renderbuffer object only once bound */
    match context::current()
        .and_then(|c| names::slot_of(c, Kind::Renderbuffer, renderbuffer).and_then(|s| c.renderbuffer_object(s)))
    {
        Some(_) => GL_TRUE_B,
        None => GL_FALSE_B,
    }
}

#[no_mangle]
pub unsafe extern "C" fn glBindRenderbuffer(target: GLenum, renderbuffer: GLuint) {
    gl_trace!(glBindRenderbuffer);
    let Some(c) = context::current() else { return };
    if target != GL_RENDERBUFFER {
        c.set_error(GL_INVALID_ENUM, "glBindRenderbuffer");
        return;
    }
    /* the slot the name lives in; a name past the pool borrows one */
    let Some(renderbuffer) =
        names::bind_slot(c, Kind::Renderbuffer, renderbuffer, |s| !c.objs_ref().renderbuffers[s].used)
    else {
        c.set_error(GL_OUT_OF_MEMORY, "glBindRenderbuffer");
        return;
    };
    if renderbuffer != 0 {
        if c.objs().renderbuffers[renderbuffer as usize].orphan {
            /* the deleted name bound again: a new object under the name;
             * the orphan moves to a free slot and the framebuffers and
             * bindings that hold it follow (the orphan rule) */
            let free = (1..MAX_RENDERBUFFERS).find(|&i| !c.objs().renderbuffers[i].used);
            if let Some(to) = free {
                let objs = c.objs();
                objs.renderbuffers[to] =
                    core::mem::replace(&mut objs.renderbuffers[renderbuffer as usize], RENDERBUFFER_ZERO);
                renderbuffer_orphan_moved(c, renderbuffer, to as GLuint);
            } else {
                glog!("renderbuffer {}: no free slot for its orphan; the framebuffers follow the name", renderbuffer);
                free_renderbuffer(c, renderbuffer);
                /* the bindings that held it hold nothing */
                binding_follows(c, renderbuffer, 0);
                for other in context::contexts_of(c.group, Some(c.index)) {
                    binding_follows(other, renderbuffer, 0);
                }
            }
        }
        let group = c.group;
        let rb = &mut c.objs().renderbuffers[renderbuffer as usize];
        if !rb.used {
            *rb = RENDERBUFFER_ZERO;
            rb.used = true;
            rb.serial = context::next_object_stamp();
            high_water::took(Table::Renderbuffers, group);
        }
        rb.bound = true;
    }
    let old = core::mem::replace(&mut c.bound_renderbuffer, renderbuffer);
    if old != renderbuffer {
        renderbuffer_let_go(c, old); /* an orphan this binding alone still held */
    }
}

/// glRenderbufferStorage on the current context (glRenderbufferStorageMultisample
/// lands here too, so errors name glRenderbufferStorage as they do in C).
/// A format glRenderbufferStorage takes: colour-, depth- or stencil-renderable.
fn is_renderable_format(f: GLenum) -> bool {
    is_renderbuffer_color_format(f) || is_depth_format(f) || is_stencil_format(f)
}

/// Does this build's API surface name the format? ES 2.0 core has no 24-bit
/// depth renderbuffer: GL_DEPTH_COMPONENT24 there is GL_DEPTH_COMPONENT24_OES
/// of GL_OES_depth24, so an ES 2.0-reporting build takes it only when
/// GL_EXTENSIONS lists that (decided from the list, not per GPU). dEQP
/// `fbo.completeness.renderable.renderbuffer.depth.depth_component24` expects
/// the refusal exactly then. ES 3.0 has the format in core.
fn renderbuffer_format_advertised(f: GLenum) -> bool {
    if !crate::REPORT_ES2 {
        return true;
    }
    let listed = crate::gl::state::extension_listed;
    match f {
        GL_DEPTH_COMPONENT24 => listed("GL_OES_depth24"),
        /* ES 2.0 4.4.2 and the advertised OES/EXT renderbuffer formats */
        GL_RGBA4 | GL_RGB5_A1 | GL_RGB565 | GL_DEPTH_COMPONENT16 | GL_STENCIL_INDEX8 => true,
        GL_RGB8 | GL_RGBA8 => listed("GL_OES_rgb8_rgba8"),
        GL_DEPTH24_STENCIL8 => listed("GL_OES_packed_depth_stencil"),
        /* GL_EXT_texture_rg, GL_EXT_color_buffer_half_float (RG16F and R16F
         * need both) and both BGRA names of GL_EXT_texture_format_BGRA8888 */
        GL_R8 | GL_RG8 => listed("GL_EXT_texture_rg"),
        GL_RGBA16F | GL_RGB16F => listed("GL_EXT_color_buffer_half_float"),
        GL_RG16F | GL_R16F => listed("GL_EXT_color_buffer_half_float") && listed("GL_EXT_texture_rg"),
        /* dEQP-GLES2 asks both names of GL_EXT_texture_format_BGRA8888 as
         * renderbuffer storage from anyone who claims it (fbo.completeness
         * .renderable.renderbuffer.*.bgra and render.*.rbo_bgra*); refusing
         * the unsized GL_BGRA_EXT failed 46 cases on the i.MX8MP and the
         * Pi 4 from 8bbf9ba2 on. */
        GL_BGRA8_EXT | GL_BGRA_EXT => listed("GL_EXT_texture_format_BGRA8888"),
        /* anything else ES 3.0 names (R32F, DEPTH_COMPONENT32F, DEPTH32F_STENCIL8, the integer formats, ...) */
        _ => false,
    }
}

/// glRenderbufferStorage's argument rules (ES 3.0 4.4.2), shared with the
/// multisample form: the target, then the format, then the size.
fn renderbuffer_storage_args_ok(
    c: &mut GlContext,
    target: GLenum,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
    fn_name: &str,
) -> bool {
    if target != GL_RENDERBUFFER {
        c.set_error(GL_INVALID_ENUM, fn_name);
        return false;
    }
    if !is_renderable_format(internalformat) || !renderbuffer_format_advertised(internalformat) {
        c.set_error(GL_INVALID_ENUM, fn_name);
        return false;
    }
    if width < 0 || height < 0 || width > 4096 || height > 4096 {
        c.set_error(GL_INVALID_VALUE, fn_name);
        return false;
    }
    true
}

/// The storage of renderbuffer slot `ri` is about to be replaced: a glClear
/// still pending on a framebuffer that holds it, bound or not, goes out first,
/// into the old storage and at the sizes it was recorded for. Left pending, it
/// was cut to the new size, or lost with a framebuffer the new format made
/// incomplete. Nothing goes out when the cleared framebuffer does not hold it.
///
/// Call it before [`draw::flush_parked_clear`](super::draw::flush_parked_clear):
/// a full clear of a framebuffer that is not bound may get parked here instead
/// of emitted, when no other one is parked.
/// (Within `c`, as `texture::flush_clear_into`.)
fn flush_clear_of_renderbuffer(c: &mut GlContext, ri: GLuint) {
    let pc = super::draw::pending_clear_of(c);
    if !(pc.color || pc.depth || pc.stencil) {
        return;
    }
    let holds = c
        .framebuffer_ref(pc.fb)
        .is_some_and(|fb| attachment_points(fb).any(|a| a.type_ == GL_RENDERBUFFER && a.name == ri));
    if holds {
        super::draw::flush_bound_clear(c);
    }
}

/// `samples` is the count glRenderbufferStorageMultisample stores
/// ([`msaa::stored_samples`]: 0, 1, or 4 and up on a back end that keeps samples;
/// 0 from glRenderbufferStorage), kept as
/// GL_RENDERBUFFER_SAMPLES by an ES 3.0 build only: ES 2.0 has neither the
/// query nor the multisample completeness rule.
fn renderbuffer_storage(
    c: &mut GlContext,
    target: GLenum,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
    samples: u8,
) {
    const FN: &str = "glRenderbufferStorage";
    if !renderbuffer_storage_args_ok(c, target, internalformat, width, height, FN) {
        return;
    }
    let samples = if crate::REPORT_ES2 { 0 } else { samples };
    flush_clear_of_renderbuffer(c, c.bound_renderbuffer);
    super::draw::flush_parked_clear(c); /* into the storage it replaces */

    let bound = c.bound_renderbuffer;
    let Some(rb) = c.renderbuffer(bound) else {
        c.set_error(GL_INVALID_OPERATION, FN);
        return;
    };

    context::release_storage(&mut rb.mem, &mut rb.external);
    /* A renderbuffer whose layout the back end owns (the GC7000's one TILED
     * level, SUPER_TILED D24S8 for depth and stencil, a multisampled one's
     * holding its samples, colour too, issue #24): the layout's bytes on its
     * alignment and its row pitch, as Mesa's renderbuffer_alloc_storage ->
     * etna_resource_create, and no linear rows. Its texels move only
     * through the texel hooks (`owned_read`, `owned_write`). The pitch of a
     * multisampled colour one is a row of its samples, which only the back
     * end lays out (`rb_ms_colour_samples`): no CPU path reads rows of it. */
    if let Some(o) = rb_owned_layout_of(internalformat, width as u32, height as u32, samples, false) {
        let bpp = match rb_depth_question(internalformat) {
            Some(d24s8) => gles_texfmt_bytes(d24s8),
            None => gles_surf_bytes_per_pixel(renderbuffer_surf_format(internalformat, samples)),
        };
        if texture::alloc_image_storage(context::heap_data(), o.bytes as usize, o.align, &mut rb.mem) != 0 {
            c.set_error(GL_OUT_OF_MEMORY, FN);
            return;
        }
        if o.align > 1 && rb.mem.gpu & u64::from(o.align - 1) != 0 {
            glog!("renderbuffer {}x{}: storage off the owned layout's alignment", width, height);
            context::release_storage(&mut rb.mem, &mut rb.external);
            c.set_error(GL_OUT_OF_MEMORY, FN);
            return;
        }
        /* zero texels are zero in any layout: as the linear storage below */
        let cleared = context::clear_storage(&mut rb.mem);
        rb.internalformat = internalformat;
        rb.width = width as u32;
        rb.height = height as u32;
        rb.pitch = o.level[0].pitch / bpp.max(1);
        rb.samples = samples;
        rb.storage_gen = context::respecified(rb.serial, false);
        if !cleared {
            /* old pool bytes are not handed out: no storage, as a refused
             * allocation leaves */
            context::release_storage(&mut rb.mem, &mut rb.external);
            c.set_error(GL_OUT_OF_MEMORY, FN);
        }
        return;
    }
    if is_color_format(internalformat) && width > 0 && height > 0 {
        /* Linear, in the surface the format maps to: RGBA8888 for everything
         * with eight bits or fewer a channel (the PBE writes that layout
         * whatever the narrower format asked for), the float surfaces for the
         * half- and single-float names, which are wider than RGBA8 and were
         * under-allocated while every renderbuffer was RGBA8. */
        let bpp = gles_surf_bytes_per_pixel(renderbuffer_surf_format(internalformat, samples));
        let bytes = context::linear_surface_bytes(width as u32, height as u32, bpp);
        let pitch = context::linear_pitch(width as u32, bpp);

        if texture::alloc_image_storage(context::heap_data(), bytes, 0, &mut rb.mem) != 0 {
            c.set_error(GL_OUT_OF_MEMORY, FN);
            return;
        }
        /* pool memory: a read-back before the first draw shows no earlier
         * user's pixels (one pass over the new storage) */
        let cleared = context::clear_storage(&mut rb.mem);
        rb.internalformat = internalformat;
        rb.width = width as u32;
        rb.height = height as u32;
        rb.pitch = if pitch == tex_pitch(width as u32) { 0 } else { pitch };
        rb.samples = samples;
        rb.storage_gen = context::respecified(rb.serial, false);
        if !cleared {
            /* old pool bytes are not handed out: no storage, as a refused
             * allocation leaves */
            context::release_storage(&mut rb.mem, &mut rb.external);
            c.set_error(GL_OUT_OF_MEMORY, FN);
        }
        return;
    }
    rb.internalformat = internalformat;
    rb.width = width as u32;
    rb.height = height as u32;
    rb.pitch = 0;
    rb.samples = samples;
    rb.storage_gen = context::respecified(rb.serial, false);
}

#[no_mangle]
pub unsafe extern "C" fn glRenderbufferStorage(
    target: GLenum,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
) {
    gl_trace!(glRenderbufferStorage);
    let Some(c) = context::current() else { return };
    renderbuffer_storage(c, target, internalformat, width, height, 0);
}

#[no_mangle]
pub unsafe extern "C" fn glGetRenderbufferParameteriv(target: GLenum, pname: GLenum, params: *mut GLint) {
    gl_trace!(glGetRenderbufferParameteriv);
    const FN: &str = "glGetRenderbufferParameteriv";
    let Some(c) = context::current() else { return };
    if params.is_null() {
        return;
    }
    if target != GL_RENDERBUFFER {
        c.set_error(GL_INVALID_ENUM, FN);
        return;
    }

    let Some(rb) = c.renderbuffer_ref(c.bound_renderbuffer) else {
        c.set_error(GL_INVALID_OPERATION, FN);
        return;
    };
    let f = rb.internalformat;

    let v = match pname {
        GL_RENDERBUFFER_WIDTH => rb.width as GLint,
        GL_RENDERBUFFER_HEIGHT => rb.height as GLint,
        GL_RENDERBUFFER_INTERNAL_FORMAT => (if f != 0 { f } else { GL_RGBA4 }) as GLint,
        GL_RENDERBUFFER_RED_SIZE
        | GL_RENDERBUFFER_GREEN_SIZE
        | GL_RENDERBUFFER_BLUE_SIZE
        | GL_RENDERBUFFER_ALPHA_SIZE => {
            let bits = renderbuffer_bits(f, rb.samples);
            /* an integer renderbuffer's own widths, and RGB10_A2's where
             * its surface is stored (10/10/10/2; 8 held as RGBA8) */
            if is_integer_color_format(f) || (f == GL_RGB10_A2 && !crate::REPORT_ES2) {
                bits.rgba[(pname - GL_RENDERBUFFER_RED_SIZE) as usize]
            } else if !crate::REPORT_ES2 && bits.component_type == GL_FLOAT {
                /* ES 3.0 6.1.15: the stored resolution. A half- or
                 * single-float renderbuffer is stored as such
                 * (renderbuffer_surf_format) and read 8; dEQP
                 * state_query.rbo/fbo want at least 16 (the ES 2.0 report
                 * keeps its answer) */
                bits.rgba[(pname - GL_RENDERBUFFER_RED_SIZE) as usize]
            } else if is_color_format(f) {
                8
            } else {
                0
            }
        }
        /* ES 3.0: 0, or 1 for one-sample storage (GL_MAX_SAMPLES is 1, and
         * 4.4.2.1 says the count is at least the one asked for) */
        GL_RENDERBUFFER_SAMPLES if !crate::REPORT_ES2 => rb.samples as GLint,
        GL_RENDERBUFFER_DEPTH_SIZE => match f {
            GL_DEPTH_COMPONENT16 => 16,
            GL_DEPTH_COMPONENT24 | GL_DEPTH24_STENCIL8 => 24,
            GL_DEPTH_COMPONENT32F | GL_DEPTH32F_STENCIL8 => 32,
            _ => 0,
        },
        GL_RENDERBUFFER_STENCIL_SIZE => {
            if is_stencil_format(f) {
                8
            } else {
                0
            }
        }
        _ => {
            c.set_error(GL_INVALID_ENUM, FN);
            return;
        }
    };
    // SAFETY: a non-null `params` points at a writable GLint (the GL
    // contract), not necessarily aligned.
    unsafe { params.write_unaligned(v) };
}

/* --------------------------------------------------------------------------- */
/* glReadPixels */

#[no_mangle]
pub unsafe extern "C" fn glReadPixels(
    x: GLint,
    y: GLint,
    width: GLsizei,
    height: GLsizei,
    format: GLenum,
    type_: GLenum,
    pixels: *mut c_void,
) {
    gl_trace!(glReadPixels);
    /* the READ framebuffer when it is not the draw one (ES 3.0 4.4.1) */
    if let Some(c) = context::current() {
        if as_read(c, || unsafe { glReadPixels(x, y, width, height, format, type_, pixels) }).is_some() {
            return;
        }
        /* and its glReadBuffer attachment */
        if as_read_attachment(c, || unsafe { glReadPixels(x, y, width, height, format, type_, pixels) }).is_some() {
            return;
        }
    }
    let Some(c) = context::current() else { return };
    /* With PIXEL_PACK_BUFFER bound, `pixels` is an offset into that buffer
     * rather than a client address (ES 3.0 4.3.1). */
    /* ES 3.0 4.3.2: nothing to read with the read buffer GL_NONE */
    let none = if c.bound_framebuffer == 0 {
        c.default_read_none
    } else {
        c.framebuffer_ref(c.bound_framebuffer).is_some_and(|fb| fb.read_none)
    };
    if none {
        c.set_error(GL_INVALID_OPERATION, "glReadPixels");
        return;
    }
    /* ES 3.0 4.3.2: a framebuffer object with sample buffers (one-sample
     * renderbuffers, the only kind there is) is not read from */
    if framebuffer_samples(c) > 0 {
        c.set_error(GL_INVALID_OPERATION, "glReadPixels");
        return;
    }
    /* ES 3.0 4.3.2's pack state: rows GL_PACK_ROW_LENGTH pixels apart
     * when it is set, and the first pixel written after the skipped rows
     * and pixels (both honoured since 2026-09-24) */
    let pack_align = c.pack_alignment as usize;
    let row_len = c.pack_row_length.max(0) as usize;
    let wide = matches!(type_, GL_FLOAT | GL_INT | GL_UNSIGNED_INT);
    let out_bpp = if wide { 16 } else { 4 };
    let a = pack_align.max(1);
    /* The bytes the read writes, from `pixels` on: the skipped rows and
     * pixels, every row but the last at the stride, and the last one's
     * pixels. Checked: the pack state's ints can lay out more than an
     * address space, which must not wrap round into a size that fits. */
    let need = if width > 0 && height > 0 {
        (|| {
            let row = if row_len > 0 { row_len } else { width as usize }.checked_mul(out_bpp)?;
            let stride = row.checked_next_multiple_of(a)?;
            let skip = stride
                .checked_mul(c.pack_skip_rows.max(0) as usize)?
                .checked_add(out_bpp.checked_mul(c.pack_skip_pixels.max(0) as usize)?)?;
            let rows = (height as usize - 1).checked_mul(stride)?;
            skip.checked_add(rows)?.checked_add((width as usize).checked_mul(out_bpp)?)
        })()
    } else {
        Some(0)
    };
    /* Into a pixel pack buffer, `pixels` is an offset: ES 3.0 4.3.2 makes
     * it GL_INVALID_OPERATION when the offset is not a multiple of the
     * type's size, or when the `need` bytes from it would pass the end of
     * the buffer (pixel_buffer_resolve) -- it was checked as an empty
     * transfer until 2026-10-10, and a read larger than the buffer wrote
     * past its store. Client memory is the caller's contract: `need` only
     * bounds a buffer. */
    let pack_buffer = c.bound_pixel_pack_buffer != 0;
    let unit = if wide { 4 } else { 1 };
    let need = match need {
        Some(0) => 0,
        Some(n) if !pack_buffer || (pixels as usize).is_multiple_of(unit) => n,
        None if !pack_buffer => 0,
        _ => {
            c.set_error(GL_INVALID_OPERATION, "glReadPixels");
            return;
        }
    };
    let Some(pixels) = super::buffer::pixel_buffer_resolve(c, true, pixels, need, "glReadPixels") else {
        return;
    };
    let stride = (if row_len > 0 { row_len } else { width.max(0) as usize } * out_bpp).div_ceil(a) * a;
    let skip = stride * c.pack_skip_rows.max(0) as usize + out_bpp * c.pack_skip_pixels.max(0) as usize;
    let base = pixels as *mut c_void;
    let pixels =
        if pixels.is_null() { pixels as *mut c_void } else { (pixels as *mut u8).wrapping_add(skip) as *mut c_void };
    // SAFETY: the caller's contract, forwarded (see `read_pixels`); a pack
    // buffer holds the `need` bytes from `base` (checked just above).
    // (a failed read has raised its error)
    unsafe { read_pixels(c, x, y, width, height, format, type_, pixels, true, pack_align, row_len) };
    if pack_buffer && need > 0 {
        /* The rows went into the buffer through the CPU's cache. Write them
         * back, as glBufferSubData does: a later glMapBufferRange with
         * GL_MAP_READ_BIT invalidates the range, which may drop lines that
         * are still dirty, and a draw sourcing the buffer reads memory. */
        // SAFETY: `base` .. `base + need` lies inside the buffer's CPU
        // mapping (pixel_buffer_resolve checked it).
        unsafe { osal::cache_flush(base, need) };
    }
}

/// Everything recorded so far reaches memory, and the target comes back into
/// the CPU's view. Both cost real time -- the invalidate walks the whole
/// surface -- so a caller reading one frame many times over (a
/// framebuffer-to-texture copy is hundreds of rows) does this once and then
/// calls [`read_pixels`] with `sync` false per chunk. Through glReadPixels
/// each of those rows would submit the frame, wait for the GPU and
/// invalidate the surface again.
///
/// False when the GPU work did not complete (a submit that failed, a wait
/// that timed out or found its kick thrown away by a reset): the target then
/// holds a picture that was never drawn, and the caller must not hand it
/// out. The backend has counted it (`backend::gpu_work_lost`). That covers a
/// loss this read's own flush and finish met, and a loss since this
/// context's previous read that an earlier call submitted and dropped
/// (glFlush and glFinish return nothing): see `LOSS_SEEN`. Only the first
/// read after a loss withholds; the counter is not tied to a target.
#[must_use]
pub fn read_pixels_sync(c: &mut GlContext) -> bool {
    let Some(ops) = osal::ops() else { return true };

    if !gpu_idle_for_cpu(c) {
        return false;
    }
    let Some((loc, tw, th, toff)) = target_loc(c) else {
        return true;
    };
    let bpp = gles_surf_bytes_per_pixel(fb_target_format(c)) as usize;
    let m: *mut OsalGpuMem = mem_at_mut(c, loc);
    // SAFETY: `m` points at a descriptor inside the current context.
    let cpu = unsafe { (*m).cpu } as *const u8;

    /* an owned texture's level is not linear at `toff`: the read hook
     * invalidates the tiles it untiles (`owned_read`) */
    if !cpu.is_null() && owned_target(c).is_none() {
        if let Some(invd) = ops.cache_invd {
            // SAFETY: the target's CPU mapping covers the attached level's
            // pitch x height pixels from `toff` on.
            unsafe { invd(cpu.add(toff as usize) as *mut c_void, loc_pitch(c, loc, tw) as usize * th as usize * bpp) };
        }
    }
    true
}

/// The current render target as glReadPixels reads it on the CPU, for the
/// GC7000's KICK_DIFF instrument (src/vivante/kick.rs `diff`,
/// docs/notes/gc-kick-diff.md), which watches its 32-bit words: the CPU
/// view at the attached level's offset, the row pitch in pixels and the
/// rows -- the same descriptor, offset and pitch `read_pixels_sync` reads,
/// so the harness does not need to know where the library keeps its
/// surfaces. The bound framebuffer at the call is the one described.
///
/// Or why there is none, one value per cause: -1 no current context, -2 no
/// colour target (no surface, an incomplete or depth-only framebuffer), -3
/// not 4 bytes per pixel, -4 the target has no CPU view.
#[cfg(all(feature = "test-knobs", feature = "gpu-vivante"))]
#[doc(hidden)]
pub fn read_target_words() -> Result<(*const u32, u32, u32), i32> {
    let Some(c) = super::context::current() else { return Err(-1) };
    let Some((loc, tw, th, toff)) = target_loc(c) else { return Err(-2) };
    if gles_surf_bytes_per_pixel(fb_target_format(c)) != 4 {
        return Err(-3);
    }
    let cpu = mem_at(c, loc).cpu as *const u8;
    if cpu.is_null() {
        return Err(-4);
    }
    // SAFETY: the target's CPU mapping covers `pitch` x `th` pixels of 4
    // bytes from `toff` on (read_pixels_sync invalidates the same range).
    Ok((unsafe { cpu.add(toff as usize) } as *const u32, loc_pitch(c, loc, tw), th))
}

/// The first half of [`read_pixels_sync`], for every target at once: the
/// pending clear goes out, everything recorded is submitted and waited for.
/// False when that GPU work did not complete, or work since this context's
/// previous read was lost (`LOSS_SEEN`): what memory holds was never drawn.
/// The caller then brings the storage it reads into the CPU's view itself
/// (glBlitFramebuffer reads one image and writes others).
#[must_use]
pub(super) fn gpu_idle_for_cpu(c: &mut GlContext) -> bool {
    draw::flush_pending_clear(c);
    /* both, whatever the first says: the wait still retires what did run */
    let submitted = backend::flush() == 0;
    let finished = backend::finish() == 0;
    let lost = backend::gpu_work_lost();
    /* the textures the CPU reads (the read framebuffer's, glReadPixels,
     * glCopyTex*, a blit's source) and writes (a blit's destination): level
     * 0 a backend's jobs stored in its image alone goes into the storage
     * first (texture::storage_back) */
    for fbo in [read_framebuffer(c), c.bound_framebuffer] {
        let Some(fb) = c.framebuffer_ref(fbo).filter(|_| fbo != 0) else { continue };
        let mut colour = [0 as GLuint; CAP_COLOR_ATTACHMENTS];
        for (ti, a) in colour.iter_mut().zip(core::iter::once(&fb.color).chain(fb.color_n.iter())) {
            if a.type_ == GL_TEXTURE {
                *ti = a.name;
            }
        }
        for ti in colour.into_iter().filter(|&ti| ti != 0) {
            super::texture::storage_back(c, ti as usize);
        }
    }
    // SAFETY: single-threaded by contract; no other reference is live.
    let seen = core::mem::replace(unsafe { &mut LOSS_SEEN.get()[c.index as usize % MAX_CONTEXTS] }, lost);
    submitted && finished && lost == seen
}

/// The rows of glReadPixels, without the flush, finish and invalidate
/// [`read_pixels_sync`] does (glCopyTexSubImage2D reads the framebuffer
/// through it too, once per chunk, having synced once). `pixels` is trusted
/// as glReadPixels trusts it: null, or room for `height` rows of `width` RGBA
/// pixels (16-byte float pixels for RGBA/FLOAT), each row starting at a
/// multiple of `pack_align`. Errors are raised as glReadPixels.
///
/// `pack_align` is GL_PACK_ALIGNMENT (1, 2, 4 or 8) for glReadPixels, and 1
/// for glCopyTexSubImage2D: the pack state describes transfers into the
/// *application's* memory, and a copy between two GL objects never touches it
/// (ES 2.0 4.3.1). Rows are padded, never their contents: the bytes between
/// `width * bpp` and the next multiple of the alignment belong to the caller
/// and are not written.
///
/// False when the platform or the back end failed a read of the target
/// (GL_OUT_OF_MEMORY is raised): `pixels` does not hold the block, and
/// glCopyTex* must not store it. True otherwise, a refused argument, which has
/// its own error, included.
///
/// # Safety
/// `pixels` must be null or valid for `height` rows of `width * 4` (FLOAT:
/// 16) bytes at the `pack_align` stride.
pub unsafe fn read_pixels(
    c: &mut GlContext,
    x: GLint,
    y: GLint,
    width: GLsizei,
    height: GLsizei,
    format: GLenum,
    type_: GLenum,
    pixels: *mut c_void,
    sync: bool,
    pack_align: usize,
    pack_row_len: usize,
) -> bool {
    const FN: &str = "glReadPixels";
    let Some(ops) = osal::ops() else { return true };
    if width < 0 || height < 0 {
        c.set_error(GL_INVALID_VALUE, FN);
        return true;
    }
    /* ES 3.0 4.3.1: an incomplete read framebuffer is
     * GL_INVALID_FRAMEBUFFER_OPERATION before the pair is looked at */
    if target_loc(c).is_none() {
        c.set_error(GL_INVALID_FRAMEBUFFER_OPERATION, FN);
        return true;
    }
    /* the target's real format: a float FBO attachment is read back either as
     * RGBA/UNSIGNED_BYTE (clamped) or as RGBA/FLOAT (ES 3.0's read type for
     * float colour buffers) */
    let fmt = fb_target_format(c);
    /* ...the extension surfaces (RG32F, RGBA32F, R11F_G11F_B10F) too, which a
     * framebuffer has only where GL_EXT_color_buffer_float's rule holds */
    let float_target = backend::gles_surf_is_float(fmt) || backend::gles_surf_is_ext_float(fmt);
    /* ES 3.0 4.3.2: an integer read buffer is read as GL_RGBA_INTEGER with
     * GL_INT (signed) or GL_UNSIGNED_INT (unsigned), and only so; every other
     * read buffer refuses GL_RGBA_INTEGER */
    let int_layout = gles_surf_int_layout(fmt);
    let own = fb_target_channel_mask_n(c, 0);
    /* the attachment's channel widths where its format lacks some of the
     * four a float or RGBA8 surface holds (R8, RG8, RGB8 and RGB565 are
     * kept as RGBA8888 texels, `renderbuffer_surf_format`); all four 0 is
     * an image whose bits are not known, read as stored */
    let absent_bits = if int_layout.is_none() && c.bound_framebuffer != 0 {
        c.framebuffer_ref(c.bound_framebuffer).map(|fb| &fb.color).and_then(|a| match a.type_ {
            GL_RENDERBUFFER => {
                c.renderbuffer_ref(a.name).map(|rb| renderbuffer_bits(rb.internalformat, rb.samples).rgba)
            }
            GL_TEXTURE => c.texture_ref(a.name).map(|t| texture_bits(t).rgba),
            _ => None,
        })
    } else {
        None
    }
    .filter(|b| b.contains(&0) && b.iter().any(|&n| n != 0));
    let accepted = match int_layout {
        Some(l) => format == GL_RGBA_INTEGER && type_ == if l.signed { GL_INT } else { GL_UNSIGNED_INT },
        None => {
            format == GL_RGBA
                && (type_ == GL_UNSIGNED_BYTE
                    || (float_target && type_ == GL_FLOAT)
                    /* ES 3.0 table 3.2: the packed word of an RGB10_A2 buffer */
                    || (fmt == GLES_SURF_RGB10_A2 && type_ == GL_UNSIGNED_INT_2_10_10_10_REV))
        }
    };

    if !accepted {
        /* GL_IMPLEMENTATION_COLOR_READ_FORMAT/TYPE is RGBA/UNSIGNED_BYTE: the
         * only pair every GLES2 implementation must accept, and the layout
         * the colour buffers are stored in. Known enums in another
         * combination are GL_INVALID_OPERATION (ES 2.0 4.3.1, ES 3.0 4.3.2),
         * unknown ones GL_INVALID_ENUM. */
        let known = texture::is_pixel_format_enum(format) && texture::is_pixel_type_enum(type_);
        c.set_error(if known { GL_INVALID_OPERATION } else { GL_INVALID_ENUM }, FN);
        return true;
    }
    if pixels.is_null() || width == 0 || height == 0 {
        return true;
    }

    let Some((loc, tw, th, toff)) = target_loc(c) else {
        c.set_error(GL_INVALID_FRAMEBUFFER_OPERATION, FN);
        return true;
    };
    let mut io_failed = false;

    /* Unlike the C, the sync comes after the argument checks and the empty
     * cases: a glReadPixels the spec has nothing to read for does not stall
     * the GPU (the C flushes and finishes first, whatever the arguments). */
    /* Lost GPU work leaves the rows unwritten: ES 2.0/3.0 have no error for
     * it, and a picture that was never drawn is worse than none (the backend
     * counted it and logged the first). */
    if sync && !read_pixels_sync(c) {
        return true;
    }
    let flip = fb_flip_y(c);
    /* The scan-out surface is B,G,R,X; on a GPU whose pixel engine has no
     * RGBA8888 render format, an RGBA8888 target is B,G,R,A as well. Both are
     * handed back to the application as R,G,B,A below. */
    /* ...and a texture target is B,G,R,A only once a draw has rendered into
     * it (`pe_order`: its texels were converted then); one the CPU alone
     * wrote is still R,G,B,A */
    let texture_cpu_order =
        matches!(target_loc(c), Some((MemLoc::Texture(i), ..)) if !c.objs_ref().textures[i].pe_order);
    let bgra = fmt == GLES_SURF_XRGB8888
        || ((fmt == GLES_SURF_RGBA8888 || fmt == GLES_SURF_SRGB8_A8)
            && backend::rt_rgba8888_is_bgra()
            && !texture_cpu_order);
    /* The scan-out surface's fourth byte is the X of XRGB8888 and means
     * nothing; an RGBA8888 target stored B,G,R,A carries the alpha the pixel
     * engine blended and wrote, and keeps it. This was a divergence when the
     * port made it; upstream took it at 9e33d7b. */
    let opaque = fmt == GLES_SURF_XRGB8888;
    let bpp = gles_surf_bytes_per_pixel(fmt) as usize;
    let out_bpp = if matches!(type_, GL_FLOAT | GL_INT | GL_UNSIGNED_INT) { 16 } else { 4 };
    let dst = pixels as *mut u8;
    /* the pixels of one row, or GL_PACK_ROW_LENGTH of them when it is set */
    let row_bytes = if pack_row_len > 0 { pack_row_len } else { width as usize } * out_bpp;
    /* ...and where the next row starts: GL_PACK_ALIGNMENT rounds the stride
     * up (ES 2.0 4.3.1). With RGBA/UNSIGNED_BYTE a row is already a multiple
     * of 4, so only alignment 8 with an odd width ever pads -- which is
     * exactly the pair dEQP fails on (`read_pixels.*_align_8`). */
    let a = pack_align.max(1);
    let row_stride = row_bytes.div_ceil(a) * a;
    let pitch = loc_pitch(c, loc, tw) as usize;
    let m: *mut OsalGpuMem = mem_at_mut(c, loc);
    // SAFETY: `m` points at a descriptor inside the current context.
    let storage_cpu = unsafe { (*m).cpu } as *const u8;
    /* An owned texture (docs/notes/gc-tiled-storage.md section 2, row 11)
     * is read through the back end */
    let owned = owned_target(c);
    if let Some(img) = owned {
        let texel = owned_texel_bytes(c, &img) as usize;
        if texel != bpp || bpp > 16 {
            glog!("glReadPixels: owned image {:?} has {}-byte texels, its surface {}", img.obj, texel, bpp);
            return true;
        }
    }
    /* the part of the rectangle inside the target (pixels outside it are left
     * as they are): columns x0 .. x1, and rows j0 .. j1 of the application's */
    let x0 = x.max(0);
    let x1 = x.wrapping_add(width).min(tw as GLint);
    let j0 = (-i64::from(y)).clamp(0, i64::from(height)) as GLint;
    let j1 = (i64::from(th) - i64::from(y)).clamp(0, i64::from(height)) as GLint;
    if x1 <= x0 || j1 <= j0 {
        return true;
    }
    let span = (x1 - x0) as usize;
    /* rows GL_PACK_ROW_LENGTH makes overlap are written one after another */
    let overlap = row_stride < span * out_bpp;
    /* are the storage's texels the application's pixels, byte for byte: no
     * format conversion, no red/blue swap and no channel filled in? */
    let as_stored = absent_bits.is_none()
        && match int_layout {
            Some(l) => l.bits == 32 && l.channels == 4 && own == 0xf,
            /* (no float target has both the storage texels and the pixels
             * of one form: RGBA32F is not colour-renderable) */
            None => {
                !float_target && bpp == out_bpp && !bgra && !(fmt == GLES_SURF_RGB10_A2 && type_ == GL_UNSIGNED_BYTE)
            }
        };
    /* ...then an owned texture is untiled straight into the application's
     * rows, all of them at once */
    let direct = owned.filter(|_| as_stored && !flip && !overlap).zip(u32::try_from(row_stride).ok());
    if let Some((img, pitch)) = direct {
        let r = backend::TexelRect {
            level: img.level,
            layer: img.layer,
            x: x0 as u32,
            y: y.wrapping_add(j0) as u32,
            w: span as u32,
            h: (j1 - j0) as u32,
            ..Default::default()
        };
        // SAFETY: the application's buffer holds `height` rows of `width`
        // pixels of `bpp` (= out_bpp) bytes `row_stride` apart, and `r`'s rows
        // and columns are among them; `r` lies inside the attached level
        // (`x1 <= tw`, `y + j1 <= th`) and layer.
        io_failed = !unsafe {
            let to = dst.add(j0 as usize * row_stride + x0.wrapping_sub(x) as usize * out_bpp);
            owned_read(c, &img, &r, to, pitch)
        };
    } else {
        /* Otherwise an owned texture is untiled into `stage` a block at a
         * time, which the row code below reads instead of the storage: up to
         * OWNED_CHUNK columns, and as many rows of them as `stage` holds.
         * Linear storage is read a whole row of the span at a time. */
        let mut stage = [0u8; OWNED_CHUNK * 16];
        let chunk = if owned.is_some() { span.min(OWNED_CHUNK) } else { span };
        let band = if owned.is_some() && !flip && !overlap { (stage.len() / (chunk * bpp)) as GLint } else { 1 };
        /* the blocks left to right, then up, and the rows of each block */
        let blocks = (j0..j1).step_by(band as usize).flat_map(|j| (x0..x1).step_by(chunk).map(move |left| (j, left)));
        let block_rows = blocks.flat_map(|(j, left)| (0..band.min(j1 - j)).map(move |k| (j, left, k)));

        'rows: for (j, x0, k) in block_rows {
            let count = ((x1 - x0) as usize).min(chunk);
            let gy = y.wrapping_add(j + k); /* GL window row (bottom-up) */
            let row = if flip { th - 1 - gy as u32 } else { gy as u32 };
            /* the block is read before its first row */
            if let (Some(img), 0) = (owned, k) {
                let rows = band.min(j1 - j);
                let r = backend::TexelRect {
                    level: img.level,
                    layer: img.layer,
                    x: x0 as u32,
                    y: row,
                    w: count as u32,
                    h: rows as u32,
                    ..Default::default()
                };
                // SAFETY: `stage` holds `rows` rows of `count` texels (band
                // is what fits for `chunk` >= `count` columns); the block
                // lies inside the attached level (y + j1 <= th, x0 + count
                // <= tw: the level's size, `attachment_storage`) and layer.
                if !unsafe { owned_read(c, &img, &r, stage.as_mut_ptr(), (count * bpp) as u32) } {
                    /* nothing more of it can be read either: the rest of
                     * the application's buffer stays as it is */
                    io_failed = true;
                    break 'rows;
                }
            }
            /* the block's row in `stage`, or in linear storage the target's
             * pair-padded pitch, inside the attached level/layer */
            let (cpu, src_off) = match owned {
                Some(_) => (stage.as_ptr(), k as usize * count * bpp),
                None => (storage_cpu, toff as usize + (row as usize * pitch + x0 as usize) * bpp),
            };
            let j = j + k;
            let n = count * bpp;
            // SAFETY: the application's buffer holds `height` rows of `width`
            // pixels of out_bpp bytes; this is the part of row j covering columns
            // x0 .. x0 + count (u8: no alignment requirement).
            let o = unsafe {
                core::slice::from_raw_parts_mut(
                    dst.add(j as usize * row_stride + x0.wrapping_sub(x) as usize * out_bpp),
                    count * out_bpp,
                )
            };

            if let Some(l) = int_layout {
                io_failed |= !read_int_row(ops, m, cpu, src_off, l, count, o);
                /* an R or RG texture held in a four-channel surface: the channels
                 * its format lacks read 0, 0, 1 whatever the store holds */
                if own != 0xf {
                    for px in o.as_chunks_mut::<16>().0 {
                        for ch in (0..4).filter(|ch| own & (1 << ch) == 0) {
                            px[ch * 4..ch * 4 + 4].copy_from_slice(&u32::from(ch == 3).to_ne_bytes());
                        }
                    }
                }
                continue;
            }
            if float_target {
                io_failed |= !read_float_row(ops, m, cpu, src_off, fmt, count, o, type_);
                /* a format without a channel reads 0 there (alpha: 1), whatever the
                 * RGBA16F storage holds */
                if let Some(bits) = absent_bits {
                    for px in o.chunks_exact_mut(out_bpp) {
                        for ch in (0..4).filter(|&ch| bits[ch] == 0) {
                            if type_ == GL_FLOAT {
                                px[ch * 4..ch * 4 + 4].copy_from_slice(&f32::from(ch == 3).to_ne_bytes());
                            } else {
                                px[ch] = if ch == 3 { 255 } else { 0 };
                            }
                        }
                    }
                }
                continue;
            }

            if !cpu.is_null() {
                // SAFETY: row < th and x0 + count <= tw, so the span lies inside the
                // target's CPU mapping (pitch x th pixels of bpp bytes).
                o[..n].copy_from_slice(unsafe { core::slice::from_raw_parts(cpu.add(src_off), n) });
            } else if let Some(gpu_read) = ops.gpu_read {
                // SAFETY: `m` is a live descriptor and `o` has room for n bytes.
                if unsafe { gpu_read(m, src_off, o.as_mut_ptr() as *mut c_void, n) } != 0 {
                    /* the platform could not read the pixels: hand back zeros
                     * rather than whatever the buffer held, and say so */
                    o.fill(0);
                    io_failed = true;
                    continue;
                }
            } else {
                o.fill(0);
                io_failed = true;
                continue;
            }
            if fmt == GLES_SURF_RGB565 {
                /* expand the 16-bit pixels in place, last pixel first: the
                 * 4-byte destination of pixel i starts at or after its source */
                for i in (0..n / 2).rev() {
                    let v = o[i * 2] as u32 | (o[i * 2 + 1] as u32) << 8;
                    let (r5, g6, b5) = ((v >> 11) & 0x1f, (v >> 5) & 0x3f, v & 0x1f);

                    o[i * 4] = ((r5 << 3) | (r5 >> 2)) as u8;
                    o[i * 4 + 1] = ((g6 << 2) | (g6 >> 4)) as u8;
                    o[i * 4 + 2] = ((b5 << 3) | (b5 >> 2)) as u8;
                    o[i * 4 + 3] = 0xff;
                }
            }
            if fmt == GLES_SURF_RGB10_A2 && type_ == GL_UNSIGNED_BYTE {
                /* each 10-bit field (2-bit alpha) scaled to a byte */
                for px in o[..n].as_chunks_mut::<4>().0 {
                    let w = u32::from_le_bytes(*px);
                    let f = |v: u32, max: u32| ((v * 255 + max / 2) / max) as u8;
                    *px = [f(w & 0x3ff, 1023), f((w >> 10) & 0x3ff, 1023), f((w >> 20) & 0x3ff, 1023), f(w >> 30, 3)];
                }
            }
            if bgra {
                /* the surface stores B,G,R,X or B,G,R,A; hand back R,G,B,A */
                for px in o[..n].as_chunks_mut::<4>().0 {
                    px.swap(0, 2);
                    if opaque {
                        px[3] = 0xff;
                    }
                }
            }
            /* ES 3.0 4.3.2: a channel the attachment's format lacks reads 0 (alpha:
             * 1), whatever the RGBA8 store's byte there holds -- the G and B a
             * plain-colour draw or clear left in an R8 / RG8 buffer, the alpha byte
             * of a zero-filled RGB8 / RGB565 renderbuffer no draw writes */
            if let Some(bits) = absent_bits {
                for px in o[..count * 4].as_chunks_mut::<4>().0 {
                    for ch in (0..4).filter(|&ch| bits[ch] == 0) {
                        px[ch] = if ch == 3 { 255 } else { 0 };
                    }
                }
            }
        }
    }
    if io_failed {
        /* no GL error fits a failed read-back exactly; OUT_OF_MEMORY is the
         * "the command could not be carried out" one (state unchanged) */
        c.set_error(GL_OUT_OF_MEMORY, FN);
    }
    !io_failed
}

/// IEEE half -> float.
pub(crate) fn half_to_float(h: u16) -> f32 {
    let sign = ((h & 0x8000) as u32) << 16;
    let mut exp = ((h >> 10) & 0x1f) as u32;
    let mut mant = (h & 0x3ff) as u32;
    let bits = if exp == 0 {
        if mant == 0 {
            sign
        } else {
            /* subnormal: normalise */
            exp = 113;
            while mant & 0x400 == 0 {
                mant <<= 1;
                exp -= 1;
            }
            mant &= 0x3ff;
            sign | (exp << 23) | (mant << 13)
        }
    } else if exp == 31 {
        sign | 0x7f80_0000 | (mant << 13)
    } else {
        sign | ((exp + 112) << 23) | (mant << 13)
    };
    f32::from_bits(bits)
}

/// One row of a float colour target (RGBA16F / R16F / R32F texels, and the
/// RG32F / RGBA32F floats and R11F_G11F_B10F words of
/// GL_EXT_color_buffer_float) as RGBA floats or clamped RGBA8, 32 pixels at a
/// time from GPU memory, decoded by `float_pack`. `o` has room for `npix`
/// output pixels (16 bytes for FLOAT, else 4). False when the platform failed
/// a read (those pixels come back as zero texels).
#[allow(clippy::too_many_arguments)]
fn read_float_row(
    ops: &osal::OsalOps,
    m: *mut OsalGpuMem,
    cpu: *const u8,
    mut src_off: usize,
    fmt: u8,
    mut npix: usize,
    o: &mut [u8],
    type_: GLenum,
) -> bool {
    let bpp = gles_surf_bytes_per_pixel(fmt) as usize;
    /* room for 32 pixels of the widest float surface (RGBA32F, 16 bytes) */
    let mut stage = [0u8; 32 * 16];
    let mut rgba = [0.0f32; 32 * 4];
    let mut oi = 0;
    let mut ok = true;

    while npix > 0 {
        let k = npix.min(32);
        let n = k * bpp;

        if !cpu.is_null() {
            // SAFETY: the caller's span lies inside the target's CPU mapping.
            stage[..n].copy_from_slice(unsafe { core::slice::from_raw_parts(cpu.add(src_off), n) });
        } else if let Some(gpu_read) = ops.gpu_read {
            // SAFETY: `m` is a live descriptor and `stage` has room for n bytes.
            if unsafe { gpu_read(m, src_off, stage.as_mut_ptr() as *mut c_void, n) } != 0 {
                stage[..n].fill(0);
                ok = false;
            }
        } else {
            stage[..n].fill(0);
            ok = false;
        }
        let px_rgba = &mut rgba[..k * 4];
        match fmt {
            GLES_SURF_RGBA16F => {
                float_pack::half_row_to_rgba_f32(&stage[..n], 4, px_rgba);
            }
            GLES_SURF_R16F => {
                float_pack::half_row_to_rgba_f32(&stage[..n], 1, px_rgba);
            }
            GLES_SURF_R11F_G11F_B10F => {
                float_pack::r11g11b10f_row_to_rgba_f32(&stage[..n], px_rgba);
            }
            _ => {
                /* R32F, RG32F, RGBA32F: the floats as stored, the channels
                 * the surface lacks 0, 0, 1 */
                let chans = bpp / 4;
                for (src, dst) in stage[..n].chunks_exact(bpp).zip(px_rgba.as_chunks_mut::<4>().0) {
                    let mut c = [0.0f32, 0.0, 0.0, 1.0];
                    for (ch, v) in c.iter_mut().enumerate().take(chans) {
                        *v = f32::from_le_bytes([src[ch * 4], src[ch * 4 + 1], src[ch * 4 + 2], src[ch * 4 + 3]]);
                    }
                    *dst = c;
                }
            }
        }
        for c in px_rgba.as_chunks::<4>().0 {
            if type_ == GL_FLOAT {
                for (ch, v) in c.iter().enumerate() {
                    o[oi + ch * 4..oi + ch * 4 + 4].copy_from_slice(&v.to_ne_bytes());
                }
                oi += 16;
            } else {
                for (ch, v) in c.iter().enumerate() {
                    /* NaN stays NaN (as through the C comparisons) and the
                     * cast below gives 0 (C: undefined, 0 on the targets) */
                    o[oi + ch] = (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                }
                oi += 4;
            }
        }
        src_off += n;
        npix -= k;
    }
    ok
}

/// The pixels of one row of an integer target as glReadPixels hands them out:
/// four 32-bit values a pixel (GL_RGBA_INTEGER), the channels the format lacks
/// as 0,0,0,1 (ES 3.0 4.3.2), a signed format sign-extended. Stored channels
/// are little endian, packed in R,G,B,A order; RGB10_A2UI is one word with R
/// in the low bits. False when the platform failed a read (those pixels come
/// back as zeros).
fn read_int_row(
    ops: &osal::OsalOps,
    m: *mut OsalGpuMem,
    cpu: *const u8,
    mut src_off: usize,
    l: backend::GlesIntLayout,
    mut npix: usize,
    o: &mut [u8],
) -> bool {
    let bpp = if l.bits == 10 { 4 } else { l.channels as usize * (l.bits as usize / 8) };
    let mut stage = [0u8; 16 * 16];
    let mut oi = 0;
    let mut ok = true;

    while npix > 0 {
        let k = npix.min(16);
        let n = k * bpp;

        if !cpu.is_null() {
            // SAFETY: the caller's span lies inside the target's CPU mapping.
            stage[..n].copy_from_slice(unsafe { core::slice::from_raw_parts(cpu.add(src_off), n) });
        } else if let Some(gpu_read) = ops.gpu_read {
            // SAFETY: `m` is a live descriptor and `stage` has room for n bytes.
            if unsafe { gpu_read(m, src_off, stage.as_mut_ptr() as *mut c_void, n) } != 0 {
                stage[..n].fill(0);
                ok = false;
            }
        } else {
            stage[..n].fill(0);
            ok = false;
        }
        for px in stage[..n].chunks_exact(bpp) {
            let mut v = [0u32, 0, 0, 1];
            if l.bits == 10 {
                let w = u32::from_le_bytes([px[0], px[1], px[2], px[3]]);
                v = [w & 0x3ff, (w >> 10) & 0x3ff, (w >> 20) & 0x3ff, w >> 30];
            } else {
                let step = l.bits as usize / 8;
                for (ch, out) in v.iter_mut().enumerate().take(l.channels as usize) {
                    let b = &px[ch * step..ch * step + step];
                    *out = match (step, l.signed) {
                        (1, true) => b[0] as i8 as i32 as u32,
                        (1, false) => b[0] as u32,
                        (2, true) => i16::from_le_bytes([b[0], b[1]]) as i32 as u32,
                        (2, false) => u16::from_le_bytes([b[0], b[1]]) as u32,
                        _ => u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                    };
                }
            }
            for (ch, w) in v.iter().enumerate() {
                o[oi + ch * 4..oi + ch * 4 + 4].copy_from_slice(&w.to_ne_bytes());
            }
            oi += 16;
        }
        src_off += n;
        npix -= k;
    }
    ok
}

/// EGLImage target: the bound renderbuffer takes `mem` as storage without
/// owning it. `mem` must hold `w` x `h` RGBA8888 pixels at the pair-padded
/// row pitch (the PBE's rows); -1 otherwise, the renderbuffer unchanged.
pub fn renderbuffer_attach_external(c: &mut GlContext, mem: &OsalGpuMem, w: u32, h: u32) -> i32 {
    renderbuffer_attach_external_pitched(c, mem, w, h, 0)
}

/// [`renderbuffer_attach_external`] of storage laid out `pitch` pixels a
/// row (0: the pair-padded pitch), as an EGLImage's source left it.
pub fn renderbuffer_attach_external_pitched(c: &mut GlContext, mem: &OsalGpuMem, w: u32, h: u32, pitch: u32) -> i32 {
    renderbuffer_attach_external_laid_out(c, mem, w, h, pitch, false)
}

/// Does `mem` hold one RGBA8 level of `w` x `h` in the layout the back end
/// owns for a renderbuffer ([`rb_owned_layout`]), from its start and with
/// rows of `pitch` pixels (the image's record of them)?
fn owned_image_fits(mem: &OsalGpuMem, w: u32, h: u32, pitch: u32) -> bool {
    rb_owned_layout_of(GL_RGBA, w, h, 0, false).is_some_and(|o| {
        let l0 = o.level[0];
        l0.off == 0 && u64::from(l0.pitch) == u64::from(pitch) * u64::from(RGBA8_BPP) && mem.size >= o.bytes as usize
    })
}

/// [`renderbuffer_attach_external_pitched`], or with `tiled` the storage of
/// an EGLImage that shares an owned texture's or renderbuffer's tiles
/// (`EglImage::tiled`): the renderbuffer takes the same owned layout
/// (`GlRenderbuffer::external_tiled`) and renders the one TILED resource in
/// place. -1 (renderbuffer unchanged) when the back end's layout for that
/// size is not the image's ([`owned_image_fits`]).
pub(crate) fn renderbuffer_attach_external_laid_out(
    c: &mut GlContext,
    mem: &OsalGpuMem,
    w: u32,
    h: u32,
    pitch: u32,
    tiled: bool,
) -> i32 {
    let rows = if pitch == 0 { tex_pitch(w) } else { pitch };
    if w == 0
        || h == 0
        || w > 4096
        || h > 4096
        || mem.impl_.is_null()
        || (!tiled && (rows < tex_pitch(w) || !storage_holds_at(mem, 0, w, h, RGBA8_BPP, rows)))
        || (tiled && !owned_image_fits(mem, w, h, pitch))
    {
        return -1;
    }
    /* a pending clear is of the storage the renderbuffer leaves, not the
     * image's (the same storage again: it stays pending) */
    if c.renderbuffer_ref(c.bound_renderbuffer).is_some_and(|rb| rb.mem.gpu != mem.gpu) {
        flush_clear_of_renderbuffer(c, c.bound_renderbuffer);
    }
    super::draw::flush_parked_clear(c); /* into the storage it replaces */
    let bound = c.bound_renderbuffer;
    let Some(rb) = c.renderbuffer(bound) else {
        return -1;
    };
    context::release_storage(&mut rb.mem, &mut rb.external);
    rb.mem = *mem;
    rb.external = true;
    rb.external_tiled = tiled;
    rb.internalformat = GL_RGBA;
    rb.width = w;
    rb.height = h;
    /* an owned layout's row is kept as it is, as renderbuffer_storage does */
    rb.pitch = if !tiled && rows == tex_pitch(w) { 0 } else { rows };
    rb.samples = 0;
    rb.storage_gen = context::respecified(rb.serial, false);
    0
}

/// The C name of [`renderbuffer_attach_external`], on the current context.
///
/// `_owner` is the EGLImage, for source compatibility with the C library's
/// signature; this port finds the storage record from `mem` (see
/// `gl_internal.h`), so the argument is not used.
///
/// # Safety
/// `mem` is null or a valid descriptor; `_owner` is not dereferenced.
#[no_mangle]
pub unsafe extern "C" fn gl_renderbuffer_attach_external(
    mem: *const OsalGpuMem,
    w: u32,
    h: u32,
    _owner: *mut c_void,
) -> i32 {
    // SAFETY: a non-null `mem` points at a valid descriptor (the C contract).
    match (context::current(), unsafe { mem.as_ref() }) {
        (Some(c), Some(mem)) => renderbuffer_attach_external(c, mem, w, h),
        _ => -1,
    }
}

/* --------------------------------------------------------------------------- */
/* OpenGL ES 3.0 framebuffer entry points. */

fn log_available() -> bool {
    osal::ops().is_some_and(|o| o.log.is_some())
}

/// The stored count is [`msaa::stored_samples`] of the back end's maximum
/// ([`msaa::backend_max_samples`], the back end table's `max_samples`; 0 on
/// every real back end today, 4 in the host tests' stand-in): with 4, a
/// request of 1..=4 stores 4 and a framebuffer of it draws 4 samples
/// ([`draw_samples`]); with 8, a request of 5..=8 stores 8. With 0,
/// multisampled renderbuffers are single-sampled, GL_MAX_SAMPLES is 1, so a
/// conformant caller never asks for more (one that does gets
/// GL_INVALID_OPERATION). One sample is kept as GL_RENDERBUFFER_SAMPLES 1
/// in an ES 3.0 build: one sample a pixel, as plain storage, but a
/// framebuffer of it has sample buffers.
#[no_mangle]
pub unsafe extern "C" fn glRenderbufferStorageMultisample(
    target: GLenum,
    samples: GLsizei,
    internalformat: GLenum,
    width: GLsizei,
    height: GLsizei,
) {
    gl_trace!(glRenderbufferStorageMultisample);
    const FN: &str = "glRenderbufferStorageMultisample";
    /* ES 2.0 has no such command: refused as glBlitFramebuffer is, before
     * any argument is looked at, so an ES 2.0 context never hands out
     * multisampled storage (the ES 2.0 report keeps no GL_RENDERBUFFER_SAMPLES
     * to show it either) */
    if crate::REPORT_ES2 {
        // SAFETY: single-threaded by contract; no other reference is live.
        let warned = unsafe { WARNED.get() };
        if !warned.storage_multisample && log_available() {
            warned.storage_multisample = true;
            glog!("glRenderbufferStorageMultisample: not an ES 2.0 command (GL_INVALID_OPERATION)");
        }
        context::set_error_no_ctx(GL_INVALID_OPERATION, FN);
        return;
    }
    let Some(c) = context::current() else { return };
    /* ES 3.0 4.4.2, in dEQP's order (negative_api.buffer.
     * renderbuffer_storage_multisample): the target and the format are
     * GL_INVALID_ENUM, a negative sample count or a size past the limit
     * GL_INVALID_VALUE, and a count past GL_MAX_SAMPLES (1 while the back
     * end keeps no samples), or any count above 0 for an integer format
     * (ES 3.0 4.4.2: no multisampled integer storage), GL_INVALID_OPERATION.
     * Until 2026-09-24 the count was logged and single-sampled storage handed
     * out, so an application that asked for 4 samples was told it had them. */
    if !renderbuffer_storage_args_ok(c, target, internalformat, width, height, FN) {
        return;
    }
    let integer = is_integer_color_format(internalformat);
    let stored = match msaa::stored_samples(samples, msaa::backend_max_samples(), integer) {
        Ok(s) => s,
        Err(e) => {
            c.set_error(e, FN);
            return;
        }
    };
    /* the samples are four times the surface: past note (b)3's cap a
     * multisampled renderbuffer is GL_OUT_OF_MEMORY (never with 1 sample) */
    if msaa::oom(stored, width as u32, height as u32) {
        c.set_error(GL_OUT_OF_MEMORY, FN);
        return;
    }
    renderbuffer_storage(c, target, internalformat, width, height, stored as u8);
}

/// glInvalidateFramebuffer on the current context (glInvalidateSubFramebuffer
/// lands here too, with `whole` false).
fn invalidate_framebuffer(
    c: &mut GlContext,
    target: GLenum,
    num_attachments: GLsizei,
    attachments: *const GLenum,
    whole: bool,
) {
    const FUNC: &str = "glInvalidateFramebuffer";
    if !is_fb_target(target) {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    if num_attachments < 0 {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    if attachments.is_null() {
        return;
    }
    /* ES 3.0 4.5.1: the default framebuffer takes GL_COLOR, GL_DEPTH and
     * GL_STENCIL (anything else GL_INVALID_ENUM); a framebuffer object
     * takes the attachment points, and GL_COLOR_ATTACHMENTm with m at or
     * past GL_MAX_COLOR_ATTACHMENTS is GL_INVALID_OPERATION (dEQP
     * negative_api.buffer.invalidate_framebuffer). Nothing was checked
     * until 2026-09-24. */
    for i in 0..num_attachments as usize {
        // SAFETY: the application passes `num_attachments` enums, any alignment.
        let a = unsafe { attachments.add(i).read_unaligned() };
        let err = if c.bound_framebuffer == 0 {
            (!matches!(a, GL_COLOR | GL_DEPTH | GL_STENCIL)).then_some(GL_INVALID_ENUM)
        } else if (GL_COLOR_ATTACHMENT0..GL_COLOR_ATTACHMENT0 + 32).contains(&a) {
            (!is_color_point(a)).then_some(GL_INVALID_OPERATION)
        } else {
            (!matches!(a, GL_DEPTH_ATTACHMENT | GL_STENCIL_ATTACHMENT | GL_DEPTH_STENCIL_ATTACHMENT))
                .then_some(GL_INVALID_ENUM)
        };
        if let Some(e) = err {
            c.set_error(e, FUNC);
            return;
        }
    }
    if whole {
        // SAFETY: as above; every enum was read and checked by the loop.
        let named = (0..num_attachments as usize).map(|i| unsafe { attachments.add(i).read_unaligned() });
        multisample_contents_gone(c, named);
    }
}

/// A whole-attachment invalidate of a framebuffer object
/// (glInvalidateFramebuffer, not the Sub form, which may keep everything):
/// each named multisample renderbuffer's contents are undefined, so the back
/// end is told they are gone ([`crate::backend::attachment_gone`]) and drops
/// the samples it keeps for it (docs/notes/es3-msaa-renderbuffers.md (b)6).
/// Single-sample attachments keep their contents as before (an invalidate is
/// allowed to keep them, tests/es3_fbo_invalidate.rs). The default
/// framebuffer's samples follow the back end's surface rule.
fn multisample_contents_gone(c: &mut GlContext, named: impl Iterator<Item = GLenum>) {
    if c.bound_framebuffer == 0 {
        return;
    }
    let Some(fb) = c.framebuffer_ref(c.bound_framebuffer) else { return };
    /* The back end's entry carries no plane: an object is named to it only
     * when every point it is attached at was invalidated (one plane of a
     * combined depth/stencil renderbuffer keeps the other). */
    let mut gone = [0u32; CAP_COLOR_ATTACHMENTS + 2];
    let mut n = 0;
    let mut hit = [false; CAP_COLOR_ATTACHMENTS + 2];
    let points_of = |i: usize| -> Option<&GlAttachment> {
        match i {
            0 => Some(&fb.color),
            i if i < CAP_COLOR_ATTACHMENTS => fb.color_n.get(i - 1),
            i if i == CAP_COLOR_ATTACHMENTS => Some(&fb.depth),
            _ => Some(&fb.stencil),
        }
    };
    for a in named {
        match a {
            a if (GL_COLOR_ATTACHMENT0..GL_COLOR_ATTACHMENT0 + CAP_COLOR_ATTACHMENTS as GLenum).contains(&a) => {
                hit[(a - GL_COLOR_ATTACHMENT0) as usize] = true
            }
            GL_DEPTH_ATTACHMENT => hit[CAP_COLOR_ATTACHMENTS] = true,
            GL_STENCIL_ATTACHMENT => hit[CAP_COLOR_ATTACHMENTS + 1] = true,
            GL_DEPTH_STENCIL_ATTACHMENT => {
                hit[CAP_COLOR_ATTACHMENTS] = true;
                hit[CAP_COLOR_ATTACHMENTS + 1] = true;
            }
            _ => {}
        }
    }
    for i in 0..hit.len() {
        let Some(p) = points_of(i).filter(|p| hit[i] && p.type_ == GL_RENDERBUFFER) else { continue };
        let all = (0..hit.len()).all(|j| match points_of(j) {
            Some(q) if q.type_ == GL_RENDERBUFFER && q.name == p.name => hit[j],
            _ => true,
        });
        if !all {
            continue;
        }
        let Some(rb) = c.renderbuffer_ref(p.name).filter(|rb| rb.samples > 1) else { continue };
        let id = context::ds_object_id(rb.serial, false);
        if n < gone.len() && !gone[..n].contains(&id) {
            gone[n] = id;
            n += 1;
        }
    }
    for &id in &gone[..n] {
        crate::backend::attachment_gone(id);
    }
}

/// Nothing to discard: depth/stencil live on chip per kick and colour is
/// always kept, so an invalidate is a no-op beyond validation. ES 3.0 4.5.1
/// makes the named contents undefined, not cleared, so keeping them is
/// conformant; the bindings, the attachments and the completeness are not
/// touched (tests/es3_fbo_invalidate.rs pins both).
#[no_mangle]
pub unsafe extern "C" fn glInvalidateFramebuffer(target: GLenum, numAttachments: GLsizei, attachments: *const GLenum) {
    /* the READ framebuffer when it is not the draw one (ES 3.0 4.4.1) */
    if target == GL_READ_FRAMEBUFFER {
        if let Some(c) = context::current() {
            if as_read(c, || unsafe { glInvalidateFramebuffer(GL_FRAMEBUFFER, numAttachments, attachments) }).is_some()
            {
                return;
            }
        }
    }
    gl_trace!(glInvalidateFramebuffer);
    let Some(c) = context::current() else { return };
    // SAFETY: single-threaded by contract; no other reference is live.
    let whole = !unsafe { *INVALIDATE_SUB.get() };
    invalidate_framebuffer(c, target, numAttachments, attachments, whole);
}

#[no_mangle]
pub unsafe extern "C" fn glInvalidateSubFramebuffer(
    target: GLenum,
    numAttachments: GLsizei,
    _attachments: *const GLenum,
    _x: GLint,
    _y: GLint,
    width: GLsizei,
    height: GLsizei,
) {
    gl_trace!(glInvalidateSubFramebuffer);
    const FUNC: &str = "glInvalidateSubFramebuffer";
    let Some(c) = context::current() else { return };
    /* The errors in Mesa's order (main/fbobject.c
     * `_mesa_InvalidateSubFramebuffer`, `invalidate_framebuffer_storage`):
     * the target (GL_INVALID_ENUM), a negative count, then a negative width
     * or height (GL_INVALID_VALUE), then the attachments
     * (invalidate_framebuffer). The size was checked first until 2026-11-26,
     * which answered GL_INVALID_VALUE to a bad target with a negative width. */
    if !is_fb_target(target) {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    if numAttachments < 0 || width < 0 || height < 0 {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    /* The rectangle changes nothing beyond that: the invalidation is kept as
     * a no-op (glInvalidateFramebuffer's checks, without its whole-attachment
     * `attachment_gone`: a sub-rectangle may keep everything,
     * [`INVALIDATE_SUB`]), and a rectangle partly or wholly outside the
     * framebuffer is legal (ES 3.0 4.5.1). */
    // SAFETY: single-threaded by contract; no other reference is live.
    unsafe { *INVALIDATE_SUB.get() = true };
    glInvalidateFramebuffer(target, numAttachments, _attachments);
    // SAFETY: as above.
    unsafe { *INVALIDATE_SUB.get() = false };
}

/// glInvalidateSubFramebuffer is running: the glInvalidateFramebuffer it
/// re-enters checks the same, but is no whole-attachment invalidate.
static INVALIDATE_SUB: Global<bool> = Global::zeroed();

/// One colour attachment: the only draw buffer is it (or none).
#[no_mangle]
pub unsafe extern "C" fn glDrawBuffers(n: GLsizei, bufs: *const GLenum) {
    gl_trace!(glDrawBuffers);
    const FUNC: &str = "glDrawBuffers";
    let Some(c) = context::current() else { return };
    /* The errors in the order dEQP-GLES3 negative_api.buffer.draw_buffers
     * checks them (ES 3.0 4.2.1): a negative n; on a framebuffer object, n
     * past GL_MAX_DRAW_BUFFERS (its last call is GL_MAX_DRAW_BUFFERS + 1
     * buffers, one of them GL_DEPTH_ATTACHMENT, and wants GL_INVALID_VALUE);
     * a value that is no draw buffer at all (GL_INVALID_ENUM); the window
     * given other than one buffer; then the per-buffer rules. n past the
     * limit was checked first everywhere until 2026-09-24, which answered
     * GL_INVALID_VALUE to the window's n = 2 and to {COLOR_ATTACHMENT0,
     * DEPTH_ATTACHMENT} while the limit was 1; then after the enums until
     * 2026-10-10, which answered GL_INVALID_ENUM to that last call. */
    if n < 0 {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    /* n draw buffers and no array to read them from: ES 3.0 4.2.1 names no
     * error for it, and there is nothing to carry out, so it is refused as a
     * bad value and changes nothing (review R-22). Accepting it turned a
     * caller's bug into "every output GL_NONE" with no error. */
    if n > 0 && bufs.is_null() {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    /* the application's array, read one enum at a time (it need not be
     * aligned for a GLenum) */
    let buf = |i: GLsizei| -> GLenum {
        // SAFETY: the application passes `n` enums; i < n.
        unsafe { bufs.add(i as usize).read_unaligned() }
    };
    /* ES 3.0 4.2.1 names GL_COLOR_ATTACHMENT0..31 among the values (an
     * attachment at or past GL_MAX_COLOR_ATTACHMENTS is then
     * GL_INVALID_OPERATION, below: it is not COLOR_ATTACHMENTi for an i
     * under n <= GL_MAX_DRAW_BUFFERS); anything else is GL_INVALID_ENUM.
     * Only the points this GL has were accepted until 2026-10-14, which
     * answered GL_INVALID_ENUM to GL_COLOR_ATTACHMENT3 where 3 points exist. */
    let accepted =
        |b: GLenum| b == GL_NONE || b == GL_BACK || (GL_COLOR_ATTACHMENT0..GL_COLOR_ATTACHMENT0 + 32).contains(&b);
    if c.bound_framebuffer != 0 && n > context::max_draw_buffers() as GLsizei {
        c.set_error(GL_INVALID_VALUE, FUNC);
        return;
    }
    /* the enum scan reads at most a sane count: the window given more is
     * GL_INVALID_OPERATION below whatever the array holds */
    if n <= 32 && (0..n).any(|i| !accepted(buf(i))) {
        c.set_error(GL_INVALID_ENUM, FUNC);
        return;
    }
    if c.bound_framebuffer == 0 {
        /* ES 3.0 4.2.1: "If the GL is bound to the default framebuffer, then
         * n must be 1 and the constant must be BACK or NONE." The choice is
         * state: GL_NONE writes no colour (it was accepted and ignored). */
        if n != 1 || (buf(0) != GL_NONE && buf(0) != GL_BACK) {
            c.set_error(GL_INVALID_OPERATION, FUNC);
            return;
        }
        // SAFETY: single-threaded by contract; no other reference is live.
        let none = unsafe { DEFAULT_DRAW_NONE.get()[c.index as usize % MAX_CONTEXTS] };
        if none != (buf(0) == GL_NONE) && bound_colour_clear_pending(c) {
            /* a clear made under the old choice is carried out under it */
            super::draw::flush_bound_clear(c);
        }
        // SAFETY: as above.
        unsafe { DEFAULT_DRAW_NONE.get()[c.index as usize % MAX_CONTEXTS] = buf(0) == GL_NONE };
        if none != (buf(0) == GL_NONE) {
            /* kept outside `GlContext`: the stamp says the draw's target
             * changed, as a framebuffer object's list does */
            context::targets_changed();
        }
        return;
    }
    if c.framebuffer_ref(c.bound_framebuffer).is_none() {
        c.set_error(GL_INVALID_OPERATION, FUNC);
        return;
    }
    for i in 0..n {
        /* ES 3.0: buffer i names GL_COLOR_ATTACHMENTi or GL_NONE */
        if buf(i) != GL_NONE && buf(i) != GL_COLOR_ATTACHMENT0 + i as GLenum {
            c.set_error(GL_INVALID_OPERATION, FUNC);
            return;
        }
    }
    /* "The draw buffer for fragment colors beyond n is set to NONE", and
     * n == 0 "is equivalent to setting all the draw buffers to NONE" (ES 3.0
     * 4.2.1). The count kept is the whole table (a new object's is 1,
     * GL_COLOR_ATTACHMENT0 alone: `FRAMEBUFFER_ZERO`): n was kept until
     * 2026-09-29, when `num_draw_buf` 0 meant "glDrawBuffers was never
     * called" and wrote output i to attachment i, so glDrawBuffers(0, ...)
     * wrote every attachment. */
    let mut draw_buf = [-1; CAP_COLOR_ATTACHMENTS];
    for i in 0..n {
        draw_buf[i as usize] = if buf(i) == GL_NONE { -1 } else { i as i8 };
    }
    let bound = c.bound_framebuffer;
    /* the list in force: the first num_draw_buf entries, GL_NONE past them */
    let changed = c.framebuffer_ref(bound).is_some_and(|fb| {
        let mut old = [-1; CAP_COLOR_ATTACHMENTS];
        let k = (fb.num_draw_buf as usize).min(CAP_COLOR_ATTACHMENTS);
        old[..k].copy_from_slice(&fb.draw_buf[..k]);
        old != draw_buf
    });
    if changed && bound_colour_clear_pending(c) {
        /* A colour clear still pending on this framebuffer was made under
         * the old list and goes out under it. Until 2026-12-09 it was carried
         * out under the new one, so glDrawBuffers moving attachment 3 to
         * GL_NONE (and back) after a glClear lost (or misplaced) that clear.
         * A parked clear belongs to another framebuffer and stays parked; a
         * depth or stencil clear does not depend on the list and stays
         * pending, to join the next draw. */
        super::draw::flush_bound_clear(c);
    }
    let Some(fb) = c.framebuffer(bound) else { return };
    fb.draw_buf = draw_buf;
    fb.num_draw_buf = CAP_COLOR_ATTACHMENTS as u8;
}

#[no_mangle]
pub unsafe extern "C" fn glReadBuffer(src: GLenum) {
    /* the READ framebuffer when it is not the draw one (ES 3.0 4.4.1) */
    if let Some(c) = context::current() {
        if as_read(c, || unsafe { glReadBuffer(src) }).is_some() {
            return;
        }
    }
    gl_trace!(glReadBuffer);
    const FN: &str = "glReadBuffer";
    let Some(c) = context::current() else { return };
    /* ES 3.0 4.3.1: GL_BACK, GL_NONE and GL_COLOR_ATTACHMENT0..31 are the
     * names (anything else GL_INVALID_ENUM); the window takes GL_BACK, a
     * framebuffer object an attachment below GL_MAX_COLOR_ATTACHMENTS
     * (anything else GL_INVALID_OPERATION). An attachment past 0 was refused
     * until 2026-09-25, so an MRT read-back always read attachment 0 (gl_test
     * 106 mrt3 on the AM62P). */
    let attachment = (GL_COLOR_ATTACHMENT0..GL_COLOR_ATTACHMENT0 + 32).contains(&src);
    if src != GL_NONE && src != GL_BACK && !attachment {
        c.set_error(GL_INVALID_ENUM, FN);
        return;
    }
    let bound = c.bound_framebuffer;
    let ok = if bound == 0 {
        src == GL_BACK || src == GL_NONE
    } else {
        src == GL_NONE || (attachment && is_color_point(src))
    };
    if !ok {
        c.set_error(GL_INVALID_OPERATION, FN);
        return;
    }
    /* recorded per framebuffer, read back by GL_READ_BUFFER */
    let none = src == GL_NONE;
    match c.framebuffer(bound) {
        Some(fb) => {
            fb.read_none = none;
            fb.read_index = if attachment { (src - GL_COLOR_ATTACHMENT0) as u8 } else { 0 };
        }
        None => c.default_read_none = none,
    }
}

/// Run `f` (an entry point that reads the framebuffer, called again) with the
/// read framebuffer's glReadBuffer attachment in the place of attachment 0,
/// where the read path looks; None when that is attachment 0 already.
pub fn as_read_attachment<R>(c: &mut GlContext, f: impl FnOnce() -> R) -> Option<R> {
    let bound = c.bound_framebuffer;
    let n = c.framebuffer_ref(bound).map_or(0, |fb| fb.read_index as usize);
    if n == 0 || n >= CAP_COLOR_ATTACHMENTS {
        return None;
    }
    super::draw::flush_pending_clear(c);
    let swap = |c: &mut GlContext| {
        if let Some(fb) = c.framebuffer(bound) {
            core::mem::swap(&mut fb.color, &mut fb.color_n[n - 1]);
            fb.read_index = if fb.read_index == 0 { n as u8 } else { 0 };
        }
    };
    swap(c);
    let r = f();
    if let Some(c) = context::current() {
        swap(c);
    }
    Some(r)
}

/// ES 3.0.6 4.3.3, carried out by `gl::blit`. An ES 2.0-reporting build has
/// no such command (ES 2.0 has none and no blit extension is claimed): it
/// stays GL_INVALID_OPERATION there and says so once.
#[no_mangle]
pub unsafe extern "C" fn glBlitFramebuffer(
    srcX0: GLint,
    srcY0: GLint,
    srcX1: GLint,
    srcY1: GLint,
    dstX0: GLint,
    dstY0: GLint,
    dstX1: GLint,
    dstY1: GLint,
    mask: GLbitfield,
    filter: GLenum,
) {
    gl_trace!(glBlitFramebuffer);
    if crate::REPORT_ES2 {
        // SAFETY: single-threaded by contract; no other reference is live.
        let warned = unsafe { WARNED.get() };
        if !warned.blit && log_available() {
            warned.blit = true;
            glog!("glBlitFramebuffer: not an ES 2.0 command (GL_INVALID_OPERATION)");
        }
        context::set_error_no_ctx(GL_INVALID_OPERATION, "glBlitFramebuffer");
        return;
    }
    let Some(c) = context::current() else { return };
    let k = super::blit::Corners { src: [srcX0, srcY0, srcX1, srcY1], dst: [dstX0, dstY0, dstX1, dstY1] };
    super::draw::flush_parked_clear(c); /* the source may be its framebuffer */
    super::blit::blit_framebuffer(c, k, mask, filter);
}

#[no_mangle]
pub unsafe extern "C" fn glGetInternalformativ(
    target: GLenum,
    internalformat: GLenum,
    pname: GLenum,
    bufSize: GLsizei,
    params: *mut GLint,
) {
    gl_trace!(glGetInternalformativ);
    const FN: &str = "glGetInternalformativ";
    /* ES 3.0 6.1.15: the target is GL_RENDERBUFFER, the format renderable,
     * the pname one of the two, and bufSize not negative (dEQP
     * negative_api.state.get_internalformativ). The counts are
     * msaa::internalformat_sample_counts: one, 1, while the back end keeps
     * no samples, else its max_samples first, then the powers of two from 4
     * below it. */
    /* ES 3.0 table 3.13's integer colour formats and RGB10_A2 are
     * renderable formats the query must know (dEQP-GLES3 state_query.
     * internal_format.*_samples, 20 cases); an ES 3.0 build makes
     * renderbuffers of the integer ones (the ES 2.0 report refuses them in
     * glRenderbufferStorage). An integer format has no multisample counts
     * (6.1.15: NUM_SAMPLE_COUNTS may be 0 for one). */
    let integer = matches!(
        internalformat,
        GL_R8I
            | GL_R8UI
            | GL_R16I
            | GL_R16UI
            | GL_R32I
            | GL_R32UI
            | GL_RG8I
            | GL_RG8UI
            | GL_RG16I
            | GL_RG16UI
            | GL_RG32I
            | GL_RG32UI
            | GL_RGBA8I
            | GL_RGBA8UI
            | GL_RGBA16I
            | GL_RGBA16UI
            | GL_RGBA32I
            | GL_RGBA32UI
            | GL_RGB10_A2UI
    );
    if target != GL_RENDERBUFFER || !(is_renderable_format(internalformat) || integer || internalformat == GL_RGB10_A2)
    {
        context::set_error_no_ctx(GL_INVALID_ENUM, FN);
        return;
    }
    if pname != GL_NUM_SAMPLE_COUNTS && pname != GL_SAMPLES {
        context::set_error_no_ctx(GL_INVALID_ENUM, FN);
        return;
    }
    if bufSize < 0 {
        context::set_error_no_ctx(GL_INVALID_VALUE, FN);
        return;
    }
    if bufSize < 1 || params.is_null() {
        return;
    }
    let counts = msaa::internalformat_sample_counts(internalformat, msaa::backend_max_samples(), integer);
    let counts = counts.as_slice();
    if pname == GL_NUM_SAMPLE_COUNTS {
        // SAFETY: `params` is non-null with room for bufSize >= 1 values (not
        // necessarily aligned).
        unsafe { params.write_unaligned(counts.len() as GLint) };
        return;
    }
    /* GL_SAMPLES: as many counts as bufSize holds, none when there are none */
    for (i, &n) in counts.iter().take(bufSize as usize).enumerate() {
        // SAFETY: i < bufSize, the room `params` has (not necessarily aligned).
        unsafe { params.add(i).write_unaligned(n) };
    }
}

/// Unit tests: re-arm the multisample / blit warnings (process-global;
/// testutil::TestGl calls this when it is created and dropped).
#[cfg(any(test, feature = "testutil"))]
pub(crate) fn reset_for_tests() {
    // SAFETY: tests holding a TestGl are serialised.
    unsafe {
        *WARNED.get() = Warned { blit: false, storage_multisample: false };
        *TARGET_USE.get() = [[0; MAX_TEXTURES]; MAX_SHARE_GROUPS];
        *RB_TARGET_USE.get() = [[0; MAX_RENDERBUFFERS]; MAX_SHARE_GROUPS];
        *DEPTH_TARGET.get() = [[DepthTarget { level: 0, resolved: 0 }; MAX_TEXTURES]; MAX_SHARE_GROUPS];
    };
    HOST_R32F_RT.store(false, core::sync::atomic::Ordering::Relaxed);
    super::blit::reset_for_tests();
}

#[cfg(test)]
mod tests;
