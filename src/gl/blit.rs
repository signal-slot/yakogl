// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glBlitFramebuffer (ES 3.0.6 4.3.3): a copy of a rectangle of the READ
//! framebuffer's read buffer into every draw buffer of the DRAW framebuffer,
//! scaled, flipped and converted on the way.
//!
//! It is a CPU copy in the GL core, shared by every back end, built on
//! what glReadPixels and glCopyTex* already rely on: every colour image is
//! linear memory the CPU can reach (`framebuffer::attachment_storage`), the
//! GPU work is made idle once (`framebuffer::gpu_idle_for_cpu`), the source
//! rows are brought into the CPU's view, and the destination's rows are
//! invalidated before they are written and written back after. A frame that
//! later renders into the destination without clearing it first loads its
//! colour back from memory (every back end does, as for a texture the CPU
//! wrote), so the copy is seen by the draws that follow.
//!
//! One blit is not a CPU copy: out of a multisampled renderbuffer that holds
//! its samples (the GC7000's), into an image of the same bytes in the back
//! end's own layout, where the back end's resolve engine can write the
//! blit's pixels and no other ([`resolve_direct`], `hooks::resolve_direct`).
//! It is recorded after every check below and after the wait, draw buffer by
//! draw buffer; a draw buffer the engine cannot serve takes the copy.
//!
//! The pixels follow dEQP's reference (`sglr::ReferenceContext::
//! blitFramebuffer`), which is the spec's arithmetic: the source rectangle is
//! cut to the read buffer and the destination rectangle to each draw buffer
//! and the scissor box; destination pixel centre (x + 0.5, y + 0.5) maps
//! through the affine transform of the two *uncut* rectangles into the cut
//! source, and a pixel whose sample point falls outside it is left alone.
//! NEAREST takes the texel under the point; LINEAR (fixed and floating point
//! only, and only where the rectangles differ in size) filters the four
//! around it with clamp-to-edge inside the cut source.
//!
//! Conversion goes through a value per channel: a fixed or floating point
//! read buffer decodes to floats (unorm `v / (2^b - 1)`), a draw buffer
//! encodes them with its own rounding (unorm: clamped and rounded to the
//! *format's* bits, then stored at the storage's eight; half floats as the
//! upload path rounds them); an integer read buffer copies values into the
//! same signedness, saturated to the draw buffer's width. A channel the
//! format lacks reads 0 (alpha 1) and is written 0 (alpha 1). The decode and
//! encode are the one place per storage class: an sRGB read buffer's red,
//! green and blue are decoded to linear before any filtering and an sRGB
//! draw buffer's encoded after it (ES 3.0.6 4.3.3: an sRGB buffer is always
//! converted; `gl::srgb`), alpha linear; an sRGB-to-sRGB NEAREST copy
//! keeps the bytes, the codec's encode inverting its decode exactly.
//!
//! Depth and stencil are validated as the spec says. The back ends keep the
//! depth/stencil a draw writes in buffers of their own (`ds_retention`); the
//! GL core reads a buffer's depth (`backend::depth_resolve`) and stencil
//! (`backend::stencil_resolve`) and writes a rectangle of either
//! (`backend::ds_write`), each entry optional. So a depth or stencil plane
//! is copied on the CPU where the destination is a plane the GL core holds
//! itself (the R32F texels of a depth texture's image -- a level of a 2D
//! texture, a cube face or an array layer -- `texture::resolve_depth`) or
//! a renderbuffer of a back end with `ds_write` (and, for stencil, a
//! renderbuffer source of one with `stencil_resolve`; stencil also to and
//! from level 0 of a 2D depth-stencil texture, through the plane the back
//! end keeps for it): read from a depth
//! texture's texels or a renderbuffer's plane, with the colour path's
//! rectangles, flips, cut and scissor, NEAREST only, the value copied as it
//! is (the formats match). Such texels are what a sampler reads, and the
//! next draw with the texture at its depth attachment hands them to the
//! back end, which writes them into its buffer before that draw tests
//! against it (`GlesDraw::depth_texels`), as after a glTexSubImage2D of
//! depth. A depth texture, or a depth or stencil renderbuffer, whose layout
//! the back end owns (the GC7000's SUPER_TILED D24S8, `texture::owned_kind`
//! `GLES_TEXBIND_OWNED_DEPTH`, `framebuffer::rb_owned_layout`), and the
//! window's where the EGL surface holds it (`framebuffer::window_depth_place`),
//! has no such texels and no plane: its depth and its stencil, of any level,
//! face or layer, are read and written through the texel hooks (`read_texels` /
//! `write_texels`, the plane named by `TexelRect::aspect`), the GL core
//! making the same copy on a scratch of the image ([`OwnedDepth`]). Every other
//! copy -- stencil into or out of a cube face, an array layer or another
//! level of a texture, a multisampled window, the window's or a
//! renderbuffer's plane on a back end without the entries, or into a
//! renderbuffer or window the back end still holds no buffer for after the
//! GL core cleared it (`ds_write` of an empty rectangle answers other than 0:
//! no frame has drawn into it yet, and [`clear_undrawn_dst`] first clears
//! such a plane to depth 1.0 and stencil 0 so the back end makes one) -- is
//! refused with GL_INVALID_OPERATION, said once in the log per cause
//! (docs/notes/blit-depth-window.md, docs/notes/blit-depth-layers.md).

use core::ffi::c_void;

use super::consts::*;
use super::context::{
    ds_object_id, ds_window_id, heap_data, GlAttachment, GlContext, CAP_COLOR_ATTACHMENTS, CAP_MIP_LEVELS,
};
use super::draw;
use super::framebuffer::{
    self, attached_samples, attachment_storage, check_status, loc_pitch, mem_at, mem_at_mut, quantise_unorm,
    renderbuffer_bits, renderbuffer_surf_format, texture_bits, AttachmentBits, ColorKind, MemLoc,
};
use super::types::*;
use crate::backend::{
    self, gles_surf_bytes_per_pixel, gles_surf_int_layout, GLES_SURF_R16F, GLES_SURF_R32F, GLES_SURF_RGB10_A2,
    GLES_SURF_RGB565, GLES_SURF_RGBA16F, GLES_SURF_RGBA32F, GLES_SURF_RGBA8888, GLES_SURF_SRGB8_A8, GLES_SURF_XRGB8888,
    GLES_TEXFMT_R16F, GLES_TEXFMT_R32F, GLES_TEXFMT_RGB10A2, GLES_TEXFMT_RGBA16F, GLES_TEXFMT_RGBA32F,
    GLES_TEXFMT_RGBA8, GLES_TEXFMT_SRGB8_A8, GLES_TEXFMT_Z24X8,
};
use crate::osal::{self, OsalGpuMem, OSAL_MEM_DATA};
use crate::util::Global;
use yakogl_core::ds_retention;

const FN: &str = "glBlitFramebuffer";

/// One colour image of a framebuffer as it is stored.
#[derive(Clone, Copy, Debug)]
struct Image {
    loc: MemLoc,
    /// Byte offset of the attached level/face/layer.
    off: usize,
    w: u32,
    h: u32,
    /// Row pitch in pixels.
    pitch: usize,
    /// `GLES_SURF_*` the bytes are laid out in.
    surf: u8,
    bpp: usize,
    /// RGBA8888 bytes stored B,G,R,A (the pixel engine's order on some GPUs,
    /// an XRGB8888 image's always).
    bgra: bool,
    /// The fourth byte is the X of XRGB8888: it reads 1.
    opaque: bool,
    /// Stored top-down (a window surface): GL row y is storage row h-1-y.
    flip: bool,
    kind: ColorKind,
    /// The GL format's bits a channel (R, G, B, A); 0 for a channel it lacks.
    bits: [GLint; 4],
    /// The GL internal format with its encoding (the multisample rule
    /// compares them).
    internalformat: GLenum,
    /// The texture slot and level, for a texture's write bookkeeping.
    tex: Option<(usize, GLint)>,
    /// A level and layer of a texture, or a colour renderbuffer, whose
    /// layout the back end owns (`framebuffer::owned_attachment`). Its
    /// texels are read and written through the texel hooks, on a linear
    /// scratch ([`owned_scratch`]).
    owned: Option<framebuffer::OwnedImage>,
    /// That scratch while the blit runs: `w x h` texels at `pitch` (`w`)
    /// from `off` 0, which [`load`] and [`store`] use instead of the
    /// storage. Null for every other image.
    scratch: *mut u8,
}

/// GL_SAMPLE_BUFFERS of framebuffer `fb` (the default one's: the surface's).
fn fb_samples(c: &GlContext, fb: GLuint) -> u8 {
    if fb == 0 {
        return if c.default_samples > 1 { c.default_samples } else { 0 };
    }
    c.framebuffer_ref(fb)
        .filter(|f| check_status(c, f) == GL_FRAMEBUFFER_COMPLETE)
        .and_then(|f| attached_samples(c, f))
        .unwrap_or(0)
}

/// Is framebuffer `fb` complete (the default one: when it has a surface)?
fn fb_complete(c: &GlContext, fb: GLuint) -> bool {
    if fb == 0 {
        return c.default_surface_valid;
    }
    c.framebuffer_ref(fb).is_some_and(|f| check_status(c, f) == GL_FRAMEBUFFER_COMPLETE)
}

/// The default surface's colour image.
fn default_image(c: &GlContext) -> Option<Image> {
    if !c.default_surface_valid {
        return None;
    }
    let surf = c.default_format;
    let (bits, internalformat) = match surf {
        GLES_SURF_RGB565 => ([5, 6, 5, 0], GL_RGB565),
        GLES_SURF_XRGB8888 => ([8, 8, 8, 0], GL_RGB8),
        _ => ([8, 8, 8, 8], GL_RGBA8),
    };
    Some(Image {
        loc: MemLoc::DefaultSurface,
        off: 0,
        w: c.target_w,
        h: c.target_h,
        pitch: c.default_pitch_px() as usize,
        surf,
        bpp: gles_surf_bytes_per_pixel(surf) as usize,
        bgra: surf == GLES_SURF_XRGB8888 || (surf == GLES_SURF_RGBA8888 && backend::rt_rgba8888_is_bgra()),
        opaque: surf == GLES_SURF_XRGB8888,
        flip: !c.default_y_up,
        kind: ColorKind::Float,
        bits,
        internalformat,
        tex: None,
        owned: None,
        scratch: core::ptr::null_mut(),
    })
}

/// The colour image attached at `a` of a framebuffer object, as stored.
fn attachment_image(c: &GlContext, a: &GlAttachment) -> Option<Image> {
    if a.type_ == GL_NONE {
        return None;
    }
    let s = attachment_storage(c, a)?;
    let loc = s.mem?;
    let (surf, bits, bgra, opaque, tex): (u8, AttachmentBits, bool, bool, _) = match a.type_ {
        GL_TEXTURE => {
            let t = c.texture_ref(a.name)?;
            if matches!(t.format, GL_DEPTH_COMPONENT | GL_DEPTH_STENCIL) {
                return None;
            }
            let surf = match t.texfmt {
                GLES_TEXFMT_RGBA16F => GLES_SURF_RGBA16F,
                GLES_TEXFMT_R16F => GLES_SURF_R16F,
                GLES_TEXFMT_R32F => GLES_SURF_R32F,
                /* four floats a texel, where RGBA32F is its own class
                 * (RG32F is held in it too, its blue and alpha absent) */
                GLES_TEXFMT_RGBA32F => GLES_SURF_RGBA32F,
                GLES_TEXFMT_SRGB8_A8 => GLES_SURF_SRGB8_A8,
                /* the class of the 10/10/10/2 word, where GL_RGB10_A2 is its
                 * own surface (`framebuffer::rgb10a2_texture_surface`); a
                 * back end without it stores the texture as RGBA8
                 * (es3_formats' fallback), handled by the arms below */
                GLES_TEXFMT_RGB10A2 => GLES_SURF_RGB10_A2,
                GLES_TEXFMT_RGBA8 if t.bgra => GLES_SURF_XRGB8888,
                GLES_TEXFMT_RGBA8 => GLES_SURF_RGBA8888,
                /* an integer texture: the surface of the class it is stored
                 * in, as the renderbuffer of the store's layout. An R or RG
                 * format es3_formats widened (R8I in RGBA8I) is copied in the
                 * wide store; the channels the format lacks read and are
                 * written 0, 0, 1 (`texture_bits`, `decode_int`) */
                f => framebuffer::integer_texture_surface(f)?,
            };
            /* a texture the pixel engine rendered into holds B,G,R,A
             * (`pe_order`); one only the CPU wrote, R,G,B,A */
            (surf, texture_bits(t), t.bgra || t.pe_order, t.bgra, Some((a.name as usize, a.level)))
        }
        _ => {
            let surf = renderbuffer_surf_format(s.internalformat, s.samples);
            let bits = renderbuffer_bits(s.internalformat, s.samples);
            if bits.rgba == [0; 4] {
                return None; /* a depth or stencil renderbuffer */
            }
            (
                surf,
                bits,
                (surf == GLES_SURF_RGBA8888 || surf == GLES_SURF_SRGB8_A8) && backend::rt_rgba8888_is_bgra(),
                false,
                None,
            )
        }
    };
    /* the format the application gave a texture, not the one it is stored in
     * (RGB8 and RGBA4 are held as RGBA8): the multisample rule compares the
     * application-level formats (Mesa compatible_resolve_formats, which looks
     * at the renderbuffer's InternalFormat, not its Mesa format) */
    let internalformat = match (a.type_, tex) {
        (GL_TEXTURE, _) => c
            .texture_ref(a.name)
            .filter(|t| t.texfmt == GLES_TEXFMT_RGBA8)
            .and_then(|t| {
                super::es3_formats::by_index(t.es3_fmt).map(|e| e.internalformat).or(match (t.format, t.type_) {
                    /* the packed upload types name the sized format of
                     * the unsized internal formats (ES 3.0 table 3.3) */
                    (GL_RGBA, GL_UNSIGNED_SHORT_4_4_4_4) => Some(GL_RGBA4),
                    (GL_RGBA, GL_UNSIGNED_SHORT_5_5_5_1) => Some(GL_RGB5_A1),
                    (GL_RGB, GL_UNSIGNED_SHORT_5_6_5) => Some(GL_RGB565),
                    (GL_RGB, _) => Some(GL_RGB8),
                    /* R8 and RG8 are held as RGBA8 too */
                    (GL_RED, _) => Some(GL_R8),
                    (GL_RG, _) => Some(GL_RG8),
                    _ => None,
                })
            })
            /* and RG16F as RGBA16F */
            .or_else(|| {
                c.texture_ref(a.name).filter(|t| t.texfmt == GLES_TEXFMT_RGBA16F && t.format == GL_RG).map(|_| GL_RG16F)
            })
            .unwrap_or(s.internalformat),
        _ => s.internalformat,
    };
    let kind = match bits.component_type {
        GL_INT => ColorKind::Int,
        GL_UNSIGNED_INT => ColorKind::Uint,
        _ => ColorKind::Float,
    };
    Some(Image {
        loc,
        off: s.offset as usize,
        w: s.w,
        h: s.h,
        pitch: loc_pitch(c, loc, s.w) as usize,
        surf,
        bpp: gles_surf_bytes_per_pixel(surf) as usize,
        bgra,
        opaque,
        flip: false,
        kind,
        bits: bits.rgba,
        internalformat,
        tex,
        owned: framebuffer::owned_attachment(c, a),
        scratch: core::ptr::null_mut(),
    })
}

/// The data type of the colour image attached at `a`, whether or not the
/// GL core can copy it (`attachment_image` has no RG32F texture, for one):
/// 4.3.3's errors are about the formats, not about the copy.
fn attachment_kind(c: &GlContext, a: &GlAttachment) -> Option<ColorKind> {
    let bits = match a.type_ {
        GL_TEXTURE => {
            let t = c.texture_ref(a.name)?;
            if matches!(t.format, GL_DEPTH_COMPONENT | GL_DEPTH_STENCIL) {
                return None;
            }
            texture_bits(t)
        }
        GL_RENDERBUFFER => {
            let s = attachment_storage(c, a)?;
            renderbuffer_bits(s.internalformat, s.samples)
        }
        _ => return None,
    };
    if bits.rgba == [0; 4] {
        return None; /* a depth or stencil renderbuffer, or no image */
    }
    Some(match bits.component_type {
        GL_INT => ColorKind::Int,
        GL_UNSIGNED_INT => ColorKind::Uint,
        _ => ColorKind::Float,
    })
}

/// The read buffer of framebuffer `fb` (None: GL_NONE, or nothing attached
/// where it points).
fn read_image(c: &GlContext, fb: GLuint) -> Option<Image> {
    read_with(c, fb, default_image, attachment_image)
}

/// The images the bound DRAW framebuffer's draw buffers write (GL_NONE and
/// draw buffers with nothing attached write nothing).
fn draw_images(c: &GlContext) -> ([Option<Image>; CAP_COLOR_ATTACHMENTS], usize) {
    draws_with(c, default_image, attachment_image)
}

/// The read buffer of framebuffer `read` and the images the draw buffers of
/// `draw` (the bound DRAW framebuffer) write, with their count, each cut to
/// its framebuffer's size, the smallest of its attachments
/// (`framebuffer::fb_extent`); the pitch stays the image's.
fn colour_images(
    c: &GlContext,
    read: GLuint,
    draw: GLuint,
) -> (Option<Image>, [Option<Image>; CAP_COLOR_ATTACHMENTS], usize) {
    let src = read_image(c, read).map(|mut s| {
        (s.w, s.h) = framebuffer::clip_to_extent(c, read, s.w, s.h);
        s
    });
    let (mut dsts, ndst) = draw_images(c);
    for d in dsts.iter_mut().flatten() {
        (d.w, d.h) = framebuffer::clip_to_extent(c, draw, d.w, d.h);
    }
    (src, dsts, ndst)
}

/// What the read buffer of framebuffer `fb` holds, through `of` (`window`
/// for the window surface's own; None: GL_NONE, or nothing attached where
/// it points).
fn read_with<T>(
    c: &GlContext,
    fb: GLuint,
    window: fn(&GlContext) -> Option<T>,
    of: fn(&GlContext, &GlAttachment) -> Option<T>,
) -> Option<T> {
    if fb == 0 {
        return if c.default_read_none { None } else { window(c) };
    }
    let f = c.framebuffer_ref(fb)?;
    if f.read_none {
        return None;
    }
    let a = match f.read_index as usize {
        0 => &f.color,
        n if n < CAP_COLOR_ATTACHMENTS => &f.color_n[n - 1],
        _ => return None,
    };
    of(c, a)
}

/// What the bound DRAW framebuffer's draw buffers write, through `of`, in
/// order (`window` for the window surface's own; GL_NONE and draw buffers
/// with nothing attached write nothing).
fn draws_with<T: Copy>(
    c: &GlContext,
    window: fn(&GlContext) -> Option<T>,
    of: fn(&GlContext, &GlAttachment) -> Option<T>,
) -> ([Option<T>; CAP_COLOR_ATTACHMENTS], usize) {
    let mut out = [None; CAP_COLOR_ATTACHMENTS];
    let mut n = 0;
    if c.bound_framebuffer == 0 {
        if !framebuffer::default_draw_none(c) {
            out[0] = window(c);
            n = out[0].is_some() as usize;
        }
        return (out, n);
    }
    let Some(f) = c.framebuffer_ref(c.bound_framebuffer) else { return (out, 0) };
    for i in 0..CAP_COLOR_ATTACHMENTS {
        let b = framebuffer::draw_buffer(c, i);
        if b == GL_NONE {
            continue;
        }
        let a = match (b - GL_COLOR_ATTACHMENT0) as usize {
            0 => &f.color,
            k if k < CAP_COLOR_ATTACHMENTS => &f.color_n[k - 1],
            _ => continue,
        };
        if let Some(v) = of(c, a) {
            out[n] = Some(v);
            n += 1;
        }
    }
    (out, n)
}

/// A depth or stencil attachment of a framebuffer, as the blit's rules see
/// it.
struct DsImage {
    /// (depth bits, depth component type, stencil bits), as
    /// glGetFramebufferAttachmentParameteriv answers them.
    fmt: (GLint, GLenum, GLint),
    /// Which image it is: the attached object (type, name, level, layer),
    /// or all GL_NONE / 0 for the window surface's own.
    image: (GLenum, GLuint, GLint, GLint),
    /// The attachment itself (GL_NONE for the window surface's own).
    att: GlAttachment,
    w: u32,
    h: u32,
}

/// The depth (or with `stencil` the stencil) attachment of framebuffer
/// `fb`; None when `fb` has none there.
fn ds_format(c: &GlContext, fb: GLuint, stencil: bool) -> Option<DsImage> {
    if fb == 0 {
        /* the window surface always has a D24S8 (`fb_target_depth_stencil`) */
        return Some(DsImage {
            fmt: (24, GL_UNSIGNED_NORMALIZED, 8),
            image: (GL_NONE, 0, 0, 0),
            att: GlAttachment { type_: GL_NONE, name: 0, level: 0, layer: 0 },
            w: c.target_w,
            h: c.target_h,
        });
    }
    let f = c.framebuffer_ref(fb)?;
    let a = if stencil { &f.stencil } else { &f.depth };
    if a.type_ == GL_NONE {
        return None;
    }
    let s = attachment_storage(c, a)?;
    /* a texture's bits from what it was specified with, as the query says
     * (attachment_storage names every depth texture D24 or D24S8) */
    let b = match a.type_ {
        GL_TEXTURE => texture_bits(c.texture_ref(a.name)?),
        _ => renderbuffer_bits(s.internalformat, s.samples),
    };
    Some(DsImage {
        fmt: (b.depth, b.component_type, b.stencil),
        image: (a.type_, a.name, a.level, a.layer),
        att: *a,
        w: s.w,
        h: s.h,
    })
}

/// The texels, R32F or Z24X8 (`texture::is_depth_store`), of the image
/// (level, and cube face or array layer) of a depth texture attached at
/// `a`: the depth plane the GL core holds itself
/// (`texture::resolve_depth`, which writes the back end's plane into the
/// image that plane holds, docs/notes/blit-depth-layers.md (b)). None for
/// anything else.
#[derive(Clone, Copy, Debug)]
struct DepthTexels {
    ti: usize,
    level: GLint,
    /// Byte offset of the image in the texture's memory
    /// (`texture::image_off`).
    off: usize,
    w: u32,
    h: u32,
    /// Row pitch in texels.
    pitch: usize,
    /// The texels are 24-bit words (`GLES_TEXFMT_Z24X8`), not floats.
    unorm24: bool,
}

fn depth_texels(c: &GlContext, a: &GlAttachment) -> Option<DepthTexels> {
    if a.type_ != GL_TEXTURE {
        return None;
    }
    let t = c.texture_ref(a.name)?;
    let level = usize::try_from(a.level).ok()?;
    /* a 2D texture has image 0 only; a cube face or an array layer is the
     * attachment's layer (image_off checks it against the texture's) */
    let layer = if t.target == GL_TEXTURE_2D { 0 } else { u32::try_from(a.layer).ok()? };
    if !matches!(t.format, GL_DEPTH_COMPONENT | GL_DEPTH_STENCIL)
        || !matches!(t.target, GL_TEXTURE_2D | GL_TEXTURE_CUBE_MAP | GL_TEXTURE_2D_ARRAY)
        || !super::texture::is_depth_store(t.texfmt)
        || t.mem.cpu.is_null()
        || level >= t.chain_levels as usize
        || level >= CAP_MIP_LEVELS
    {
        return None;
    }
    let (w, h) = ((t.width >> level).max(1), (t.height >> level).max(1));
    let pitch = t.level_pitch_at(level as u32) as usize;
    if pitch < w as usize {
        return None;
    }
    let off = super::texture::image_off(t, level as u32, layer)?;
    Some(DepthTexels { ti: a.name as usize, level: a.level, off, w, h, pitch, unorm24: t.texfmt == GLES_TEXFMT_Z24X8 })
}

/// An image (level, and cube face or array layer) of a depth texture whose
/// layout the back end owns (`texture::owned_kind` is
/// `GLES_TEXBIND_OWNED_DEPTH`: the GC7000's SUPER_TILED D24S8), or a depth
/// or stencil renderbuffer it owns (`framebuffer::rb_owned_layout`; level
/// and layer 0), or the window's depth and stencil in the storage its EGL
/// surface holds (`framebuffer::window_depth_place`): it has no linear
/// texels, so its depth and its stencil are read and written through the
/// texel hooks, [`backend::TexelRect::aspect`] naming the plane.
#[derive(Clone, Copy, Debug)]
struct OwnedDepth {
    obj: framebuffer::OwnedObj,
    level: u8,
    layer: u32,
    /// The level's size.
    w: u32,
    h: u32,
    /// Stored top row first (a window that is not `GlContext::default_y_up`).
    flip: bool,
}

impl OwnedDepth {
    /// The texture slot, `None` for a renderbuffer and the window.
    fn texture(&self) -> Option<usize> {
        match self.obj {
            framebuffer::OwnedObj::Texture(ti) => Some(ti),
            framebuffer::OwnedObj::Renderbuffer(_) | framebuffer::OwnedObj::WindowDepth => None,
        }
    }

    fn image(&self) -> framebuffer::OwnedImage {
        framebuffer::OwnedImage { obj: self.obj, level: self.level, layer: self.layer }
    }

    /// Rectangle `cut` of GL's rows as the rows it is stored in.
    fn stored(&self, cut: Rect) -> Rect {
        Rect { y: if self.flip { i64::from(self.h) - cut.y - cut.h } else { cut.y }, ..cut }
    }
}

/// The [`OwnedDepth`] of `a`, an attachment or, with type GL_NONE, the
/// default framebuffer's depth and stencil ([`ds_format`]).
fn owned_depth(c: &GlContext, a: &GlAttachment) -> Option<OwnedDepth> {
    if a.type_ == GL_NONE {
        framebuffer::window_depth_place(c)?;
        let obj = framebuffer::OwnedObj::WindowDepth;
        return Some(OwnedDepth { obj, level: 0, layer: 0, w: c.target_w, h: c.target_h, flip: !c.default_y_up });
    }
    if a.type_ == GL_RENDERBUFFER {
        framebuffer::depth_owned_place(c, a)?;
        let rb = c.renderbuffer_ref(a.name).filter(|rb| !rb.mem.cpu.is_null())?;
        let obj = framebuffer::OwnedObj::Renderbuffer(a.name as usize);
        return Some(OwnedDepth { obj, level: 0, layer: 0, w: rb.width, h: rb.height, flip: false });
    }
    if a.type_ != GL_TEXTURE {
        return None;
    }
    let t = c.texture_ref(a.name)?;
    if !matches!(t.format, GL_DEPTH_COMPONENT | GL_DEPTH_STENCIL)
        || super::texture::owned_kind(t) != backend::GLES_TEXBIND_OWNED_DEPTH
        || t.mem.cpu.is_null()
    {
        return None;
    }
    let level = u8::try_from(a.level).ok().filter(|&l| l < t.chain_levels && (l as usize) < CAP_MIP_LEVELS)?;
    /* a 2D texture has image 0 only; a cube face or an array layer is the
     * attachment's layer, as in `depth_texels` */
    let layer = if t.target == GL_TEXTURE_2D { 0 } else { u32::try_from(a.layer).ok()? };
    if layer >= u32::from(t.layers.max(1)) {
        return None;
    }
    let (w, h) = ((t.width >> level).max(1), (t.height >> level).max(1));
    Some(OwnedDepth { obj: framebuffer::OwnedObj::Texture(a.name as usize), level, layer, w, h, flip: false })
}

/// The texel rectangle `cut` of owned depth image `o` for plane `plane`
/// (`backend::DS_PLANE_*`).
fn owned_depth_rect(o: &OwnedDepth, plane: u32, cut: Rect) -> backend::TexelRect {
    backend::TexelRect {
        level: o.level,
        layer: o.layer,
        x: cut.x as u32,
        y: cut.y as u32,
        w: cut.w as u32,
        h: cut.h as u32,
        aspect: if plane == backend::DS_PLANE_STENCIL {
            backend::TexelAspect::Stencil
        } else {
            backend::TexelAspect::Depth
        },
    }
}

/// Rectangle `cut` (GL's rows) of plane `plane` of owned depth image `o`
/// untiled into `m` (`o.w` x `o.h` elements of `esz` bytes, pitch `o.w`,
/// zeroed) at its own place, in GL's row order. False when it could not be
/// read.
#[must_use]
fn owned_depth_read(c: &GlContext, o: &OwnedDepth, plane: u32, cut: Rect, m: &OsalGpuMem, esz: usize) -> bool {
    let cut = o.stored(cut);
    let r = owned_depth_rect(o, plane, cut);
    // SAFETY: `m` holds `o.h` rows of `o.w` elements (scratch_zeroed's
    // size); `cut` lies inside the level (cut to its size).
    let read = unsafe {
        let at = (m.cpu as *mut u8).add((cut.y as usize * o.w as usize + cut.x as usize) * esz);
        framebuffer::owned_read(c, &o.image(), &r, at, o.w * esz as u32)
    };
    if o.flip {
        mirror_rows(m, o.w, o.h, esz);
    }
    read
}

/// A sized internal format with its sRGB encoding folded away (the
/// multisample rule lets a blit between the two encodings through).
fn linear_format(f: GLenum) -> GLenum {
    match f {
        GL_SRGB8_ALPHA8 => GL_RGBA8,
        GL_RGBA => GL_RGBA8,
        GL_RGB => GL_RGB8,
        f => f,
    }
}

/// A rectangle as x, y, width, height (width/height may be 0).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Rect {
    x: i64,
    y: i64,
    w: i64,
    h: i64,
}

impl Rect {
    /// The rectangle of two corners, either order (p0 inclusive, p1 exclusive).
    fn of(x0: GLint, y0: GLint, x1: GLint, y1: GLint) -> Rect {
        let (x0, y0, x1, y1) = (x0 as i64, y0 as i64, x1 as i64, y1 as i64);
        Rect { x: x0.min(x1), y: y0.min(y1), w: (x1 - x0).abs(), h: (y1 - y0).abs() }
    }

    fn cut(self, o: Rect) -> Rect {
        let x0 = self.x.max(o.x);
        let y0 = self.y.max(o.y);
        let x1 = (self.x + self.w).min(o.x + o.w);
        let y1 = (self.y + self.h).min(o.y + o.h);
        Rect { x: x0, y: y0, w: (x1 - x0).max(0), h: (y1 - y0).max(0) }
    }

    fn empty(self) -> bool {
        self.w <= 0 || self.h <= 0
    }

    fn of_image(i: &Image) -> Rect {
        Rect { x: 0, y: 0, w: i.w as i64, h: i.h as i64 }
    }
}

/// The two corners' rectangles of the call, as given.
#[derive(Clone, Copy, Debug)]
pub(super) struct Corners {
    /// srcX0, srcY0, srcX1, srcY1.
    pub(super) src: [GLint; 4],
    /// dstX0, dstY0, dstX1, dstY1.
    pub(super) dst: [GLint; 4],
}

/// The one-axis map from destination pixel `o` of the cut destination
/// rectangle (starting at `cut_dst0`) to a source coordinate in the cut
/// source rectangle (starting at `cut_src0`): the affine part of dEQP's
/// transform, in its f32 operation order, so NEAREST picks the texels its
/// reference picks at the half-way points.
#[derive(Clone, Copy, Debug)]
struct Axis {
    scale: f32,
    bias: f32,
}

impl Axis {
    fn new(s0: GLint, s1: GLint, d0: GLint, d1: GLint, cut_src0: i64, cut_dst0: i64) -> Axis {
        let scale = (s1 as i64 - s0 as i64) as f32 / (d1 as i64 - d0 as i64) as f32;
        let bias = scale * (cut_dst0 - d0 as i64) as f32 + (s0 as i64 - cut_src0) as f32;
        Axis { scale, bias }
    }

    fn at(self, o: i64) -> f32 {
        self.scale * (o as f32 + 0.5) + self.bias
    }
}

/// Bring `img`'s rows into the CPU's view (after the GPU wrote them).
fn invalidate(c: &GlContext, img: &Image) {
    let m = mem_at(c, img.loc);
    if m.cpu.is_null() {
        return;
    }
    let bytes = ((img.h as usize - 1) * img.pitch + img.w as usize) * img.bpp;
    // SAFETY: attachment_storage / the default surface checked that the
    // mapping holds the image's rows from `off`.
    unsafe { osal::cache_invd((m.cpu as *mut u8).add(img.off) as *mut c_void, bytes) };
}

/// Write `img`'s rows back from the CPU's cache (the GPU reads memory).
fn write_back(c: &GlContext, img: &Image) {
    let m = mem_at(c, img.loc);
    if m.cpu.is_null() {
        return;
    }
    let bytes = ((img.h as usize - 1) * img.pitch + img.w as usize) * img.bpp;
    // SAFETY: as in `invalidate`.
    unsafe { osal::cache_flush((m.cpu as *mut u8).add(img.off) as *mut c_void, bytes) };
}

/// The byte offset of GL pixel (x, y) of `img` in its memory.
fn pixel_off(img: &Image, x: u32, y: u32) -> usize {
    let row = if img.flip { img.h - 1 - y } else { y };
    img.off + (row as usize * img.pitch + x as usize) * img.bpp
}

/// Read the stored bytes of GL pixel (x, y) of `img` into `raw`. False when
/// the platform failed the read (the bytes are then zero).
fn load(c: &GlContext, img: &Image, x: u32, y: u32, raw: &mut [u8; 16]) -> bool {
    let m = mem_at(c, img.loc);
    let off = pixel_off(img, x, y);
    if !img.scratch.is_null() {
        // SAFETY: (x, y) lies inside the image, whose scratch holds w x h texels.
        let s = unsafe { core::slice::from_raw_parts(img.scratch.add(off), img.bpp) };
        raw[..img.bpp].copy_from_slice(s);
        return true;
    }
    if !m.cpu.is_null() {
        // SAFETY: (x, y) lies inside the image, whose rows the mapping holds.
        let s = unsafe { core::slice::from_raw_parts((m.cpu as *const u8).add(off), img.bpp) };
        raw[..img.bpp].copy_from_slice(s);
        return true;
    }
    let mut copy: OsalGpuMem = *m;
    let ok = osal::ops().and_then(|o| o.gpu_read).is_some_and(|gpu_read| {
        // SAFETY: a live descriptor (a copy of it: the OSAL reads its handle)
        // and room for bpp bytes.
        unsafe { gpu_read(&mut copy, off, raw.as_mut_ptr() as *mut c_void, img.bpp) == 0 }
    });
    if !ok {
        raw.fill(0);
    }
    ok
}

/// Store `raw` as GL pixel (x, y) of `img`. False when the platform failed
/// the write.
fn store(c: &mut GlContext, img: &Image, x: u32, y: u32, raw: &[u8; 16]) -> bool {
    let off = pixel_off(img, x, y);
    if !img.scratch.is_null() {
        // SAFETY: (x, y) lies inside the image, whose scratch holds w x h texels.
        unsafe { core::ptr::copy_nonoverlapping(raw.as_ptr(), img.scratch.add(off), img.bpp) };
        return true;
    }
    let m: *mut OsalGpuMem = mem_at_mut(c, img.loc);
    // SAFETY: `m` points at a descriptor inside the current context.
    let cpu = unsafe { (*m).cpu };
    if !cpu.is_null() {
        // SAFETY: (x, y) lies inside the image, whose rows the mapping holds.
        unsafe { core::ptr::copy_nonoverlapping(raw.as_ptr(), (cpu as *mut u8).add(off), img.bpp) };
        return true;
    }
    osal::ops().and_then(|o| o.gpu_write).is_some_and(|gpu_write| {
        // SAFETY: a live descriptor and `bpp` bytes of `raw`.
        unsafe { gpu_write(m, off, raw.as_ptr() as *const c_void, img.bpp) == 0 }
    })
}

/// The channels a fixed or floating point image's stored pixel holds, as
/// floats; the channels its format lacks read 0, 0, 0, 1.
///
/// An sRGB image's red, green and blue are decoded to linear here, before
/// any filtering (`gl::srgb::decode`); its alpha is a linear byte.
fn decode_float(img: &Image, raw: &[u8; 16]) -> [f32; 4] {
    let half = |i: usize| framebuffer::half_to_float(u16::from_le_bytes([raw[i], raw[i + 1]]));
    let mut v = match img.surf {
        GLES_SURF_RGB565 => {
            let p = u16::from_le_bytes([raw[0], raw[1]]) as u32;
            [((p >> 11) & 0x1f) as f32 / 31.0, ((p >> 5) & 0x3f) as f32 / 63.0, (p & 0x1f) as f32 / 31.0, 1.0]
        }
        GLES_SURF_RGBA16F => [half(0), half(2), half(4), half(6)],
        GLES_SURF_R16F => [half(0), 0.0, 0.0, 1.0],
        GLES_SURF_R32F => [f32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]), 0.0, 0.0, 1.0],
        GLES_SURF_RGBA32F => core::array::from_fn(|ch| {
            f32::from_le_bytes([raw[4 * ch], raw[4 * ch + 1], raw[4 * ch + 2], raw[4 * ch + 3]])
        }),
        GLES_SURF_RGB10_A2 => {
            let w = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
            let c = |s: u32, max: f32| ((w >> s) & if max > 3.0 { 0x3ff } else { 3 }) as f32 / max;
            [c(0, 1023.0), c(10, 1023.0), c(20, 1023.0), c(30, 3.0)]
        }
        _ => {
            let (r, b) = if img.bgra { (raw[2], raw[0]) } else { (raw[0], raw[2]) };
            let a = if img.opaque { 255 } else { raw[3] };
            if img.surf == GLES_SURF_SRGB8_A8 {
                use super::srgb::decode;
                [decode(r), decode(raw[1]), decode(b), a as f32 / 255.0]
            } else {
                [r as f32 / 255.0, raw[1] as f32 / 255.0, b as f32 / 255.0, a as f32 / 255.0]
            }
        }
    };
    for (ch, x) in v.iter_mut().enumerate() {
        if img.bits[ch] == 0 {
            *x = if ch == 3 { 1.0 } else { 0.0 };
        }
    }
    v
}

/// An unorm channel `v` at `bits` bits, as the eight-bit storage keeps it.
fn unorm8(v: f32, bits: GLint) -> u8 {
    /* (quantise_unorm's 0 bits read 1: the caller has already put the
     * value a missing channel is written as) */
    let q = if bits <= 0 { v } else { quantise_unorm(v, bits.min(8) as u8) };
    /* NaN stays NaN through clamp and the cast gives 0 */
    (q.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// The stored bytes of float channels `v` in a fixed or floating point
/// image: unorm rounded to the format's bits, half floats as uploads round
/// them; the channels the format lacks are written 0, 0, 0, 1.
///
/// An sRGB image's red, green and blue are encoded from linear here
/// (`gl::srgb::encode`: clamped, the nearest byte on the curve); its alpha
/// is a linear byte.
fn encode_float(img: &Image, mut v: [f32; 4], raw: &mut [u8; 16]) {
    for (ch, x) in v.iter_mut().enumerate() {
        if img.bits[ch] == 0 {
            *x = if ch == 3 { 1.0 } else { 0.0 };
        }
    }
    let half = |raw: &mut [u8; 16], i: usize, x: f32| {
        raw[i..i + 2].copy_from_slice(&super::texture::float_to_half(x).to_le_bytes());
    };
    match img.surf {
        GLES_SURF_RGB565 => {
            let q = |x: f32, max: f32| (x.clamp(0.0, 1.0) * max + 0.5) as u16;
            let p = q(v[0], 31.0) << 11 | q(v[1], 63.0) << 5 | q(v[2], 31.0);
            raw[..2].copy_from_slice(&p.to_le_bytes());
        }
        GLES_SURF_RGBA16F => {
            for (ch, &x) in v.iter().enumerate() {
                half(raw, ch * 2, x);
            }
        }
        GLES_SURF_R16F => half(raw, 0, v[0]),
        GLES_SURF_R32F => raw[..4].copy_from_slice(&v[0].to_le_bytes()),
        GLES_SURF_RGBA32F => {
            for (ch, &x) in v.iter().enumerate() {
                raw[4 * ch..4 * ch + 4].copy_from_slice(&x.to_le_bytes());
            }
        }
        GLES_SURF_RGB10_A2 => {
            /* round(clamp(v) * (2^b - 1)); NaN clamps through and casts to 0 */
            let q = |x: f32, max: f32| (x.clamp(0.0, 1.0) * max + 0.5) as u32;
            let w = q(v[0], 1023.0) | q(v[1], 1023.0) << 10 | q(v[2], 1023.0) << 20 | q(v[3], 3.0) << 30;
            raw[..4].copy_from_slice(&w.to_le_bytes());
        }
        _ => {
            let b: [u8; 4] = core::array::from_fn(|ch| {
                if img.surf == GLES_SURF_SRGB8_A8 && ch < 3 {
                    super::srgb::encode(v[ch])
                } else {
                    unorm8(v[ch], img.bits[ch])
                }
            });
            let a = if img.opaque { 0xff } else { b[3] };
            raw[..4].copy_from_slice(&if img.bgra { [b[2], b[1], b[0], a] } else { [b[0], b[1], b[2], a] });
        }
    }
}

/// The values of an integer image's stored pixel (a signed format's sign
/// extended); the channels it lacks read 0, 0, 0, 1.
fn decode_int(img: &Image, raw: &[u8; 16]) -> [u32; 4] {
    let Some(l) = gles_surf_int_layout(img.surf) else { return [0, 0, 0, 1] };
    let mut v = [0u32, 0, 0, 1];
    if l.bits == 10 {
        let w = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
        return [w & 0x3ff, (w >> 10) & 0x3ff, (w >> 20) & 0x3ff, w >> 30];
    }
    let step = l.bits as usize / 8;
    for (ch, out) in v.iter_mut().enumerate().take(l.channels as usize) {
        let b = &raw[ch * step..ch * step + step];
        *out = match (step, l.signed) {
            (1, true) => b[0] as i8 as i32 as u32,
            (1, false) => b[0] as u32,
            (2, true) => i16::from_le_bytes([b[0], b[1]]) as i32 as u32,
            (2, false) => u16::from_le_bytes([b[0], b[1]]) as u32,
            _ => u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        };
    }
    /* a channel the format lacks in a wider store (R8I kept in RGBA8I) */
    for (ch, x) in v.iter_mut().enumerate() {
        if img.bits[ch] == 0 {
            *x = (ch == 3) as u32;
        }
    }
    v
}

/// `v` (signed when `signed`) saturated to `bits` bits of that signedness.
fn saturate(v: u32, bits: u32, signed: bool) -> u32 {
    if signed {
        let (lo, hi) = (-(1i64 << (bits - 1)), (1i64 << (bits - 1)) - 1);
        (v as i32 as i64).clamp(lo, hi) as i32 as u32
    } else {
        let hi = if bits >= 32 { u32::MAX } else { (1u32 << bits) - 1 };
        v.min(hi)
    }
}

/// The stored bytes of integer values `v` in an integer image, each
/// saturated to the channel's width (dEQP's reference saturates too).
///
/// A channel the format lacks in a wider store (R8I kept in RGBA8I) is
/// written 0 (alpha 1), as the upload stores it.
fn encode_int(img: &Image, mut v: [u32; 4], raw: &mut [u8; 16]) {
    let Some(l) = gles_surf_int_layout(img.surf) else { return };
    for (ch, x) in v.iter_mut().enumerate() {
        if img.bits[ch] == 0 {
            *x = (ch == 3) as u32;
        }
    }
    if l.bits == 10 {
        let w = saturate(v[0], 10, false)
            | saturate(v[1], 10, false) << 10
            | saturate(v[2], 10, false) << 20
            | saturate(v[3], 2, false) << 30;
        raw[..4].copy_from_slice(&w.to_le_bytes());
        return;
    }
    let step = l.bits as usize / 8;
    for (ch, &x) in v.iter().enumerate().take(l.channels as usize) {
        let s = saturate(x, l.bits as u32, l.signed).to_le_bytes();
        raw[ch * step..ch * step + step].copy_from_slice(&s[..step]);
    }
}

/// The float value of the source at (sx, sy) of the cut source `cut`,
/// bilinearly filtered with clamp-to-edge inside it (tcu's LINEAR sample of
/// unnormalised coordinates).
fn sample_linear(c: &GlContext, src: &Image, cut: Rect, sx: f32, sy: f32, ok: &mut bool) -> [f32; 4] {
    let u = sx - 0.5;
    let v = sy - 0.5;
    let (fu, fv) = (floor(u), floor(v));
    let (a, b) = (u - fu as f32, v - fv as f32);
    let clamp = |i: i64, n: i64| i.clamp(0, n - 1);
    let (x0, x1) = (clamp(fu, cut.w), clamp(fu + 1, cut.w));
    let (y0, y1) = (clamp(fv, cut.h), clamp(fv + 1, cut.h));
    let mut raw = [0u8; 16];
    let mut px = |x: i64, y: i64| {
        *ok &= load(c, src, (cut.x + x) as u32, (cut.y + y) as u32, &mut raw);
        decode_float(src, &raw)
    };
    let (p00, p10, p01, p11) = (px(x0, y0), px(x1, y0), px(x0, y1), px(x1, y1));
    core::array::from_fn(|ch| {
        p00[ch] * (1.0 - a) * (1.0 - b) + p10[ch] * a * (1.0 - b) + p01[ch] * (1.0 - a) * b + p11[ch] * a * b
    })
}

/// floor() of an f32 (no libm in this no_std crate), as an integer.
fn floor(v: f32) -> i64 {
    let t = v as i64; /* truncates towards zero; saturates out of range */
    if (t as f32) > v {
        t - 1
    } else {
        t
    }
}

/// Copy the colour of `src` (cut to `src_cut`) into `dst` (its cut
/// rectangle `dst_cut`). False when the platform failed a read or a write.
fn copy_colour(
    c: &mut GlContext,
    src: &Image,
    src_cut: Rect,
    dst: &Image,
    dst_cut: Rect,
    k: &Corners,
    linear: bool,
) -> bool {
    let ax = Axis::new(k.src[0], k.src[2], k.dst[0], k.dst[2], src_cut.x, dst_cut.x);
    let ay = Axis::new(k.src[1], k.src[3], k.dst[1], k.dst[3], src_cut.y, dst_cut.y);
    let int = src.kind != ColorKind::Float;
    let mut ok = true;
    let mut raw = [0u8; 16];
    let mut out = [0u8; 16];
    for yo in 0..dst_cut.h {
        let sy = ay.at(yo);
        if sy < 0.0 || sy >= src_cut.h as f32 {
            continue; /* outside the cut source: left as it is */
        }
        for xo in 0..dst_cut.w {
            let sx = ax.at(xo);
            if sx < 0.0 || sx >= src_cut.w as f32 {
                continue;
            }
            if int {
                ok &= load(c, src, (src_cut.x + floor(sx)) as u32, (src_cut.y + floor(sy)) as u32, &mut raw);
                encode_int(dst, decode_int(src, &raw), &mut out);
            } else {
                let v = if linear {
                    sample_linear(c, src, src_cut, sx, sy, &mut ok)
                } else {
                    ok &= load(c, src, (src_cut.x + floor(sx)) as u32, (src_cut.y + floor(sy)) as u32, &mut raw);
                    decode_float(src, &raw)
                };
                encode_float(dst, v, &mut out);
            }
            ok &= store(c, dst, (dst_cut.x + xo) as u32, (dst_cut.y + yo) as u32, &out);
        }
    }
    ok
}

/// Copy the colour of `src` (cut to `src_rect`) into every draw buffer of
/// `dsts` (each cut to `dst_rect` and the scissor). False when the platform
/// failed a read or a write.
#[allow(clippy::too_many_arguments)]
fn blit_colour(
    c: &mut GlContext,
    src: &Image,
    dsts: &[Option<Image>],
    k: &Corners,
    src_rect: Rect,
    dst_rect: Rect,
    scissor: Option<Rect>,
    linear: bool,
) -> bool {
    let src_cut = src_rect.cut(Rect::of_image(src));
    if src_cut.empty() {
        return true;
    }
    /* the source as the CPU reads it, made for the first draw buffer that
     * needs it: a blit the resolve engine does itself reads no pixel here */
    let mut src_read: Option<Option<Image>> = None;
    let mut ok = true;
    for d in dsts.iter().flatten() {
        let mut cut = dst_rect.cut(Rect::of_image(d));
        if let Some(s) = scissor {
            cut = cut.cut(s);
        }
        if cut.empty() {
            continue;
        }
        /* a chain the backend made in its own image comes back into the
         * storage before the CPU writes a texel of it (settle_texture) */
        if let Some((ti, _)) = d.tex {
            super::texture::chain_back(c, ti);
        }
        /* the resolve engine writes the destination itself where it can */
        if resolve_direct(c, src, d, src_cut, cut) {
            continue;
        }
        /* an owned source is untiled into a scratch first (row 12 of
         * docs/notes/gc-tiled-storage.md), the cut source only */
        if src_read.is_none() {
            let Some(made) = owned_scratch(c, src, src_cut) else { return false };
            if made.is_none() {
                invalidate(c, src);
            }
            src_read = Some(made);
        }
        let src = src_read.as_ref().and_then(Option::as_ref).unwrap_or(src);
        /* an owned destination: its cut untiled into a scratch, blitted
         * there and tiled back */
        let Some(d_owned) = owned_scratch(c, d, cut) else {
            ok = false;
            continue;
        };
        match &d_owned {
            Some(dd) => {
                ok &= copy_colour(c, src, src_cut, dd, cut, k, linear);
                if !owned_write_back(c, dd, cut) {
                    /* the image is as it was: nothing to note */
                    ok = false;
                    free_scratch(d_owned);
                    continue;
                }
            }
            None => {
                /* the CPU's lines of the image may be stale: dropped before
                 * the pixels are written, so the write-back carries only
                 * fresh bytes */
                invalidate(c, d);
                ok &= copy_colour(c, src, src_cut, d, cut, k, linear);
                write_back(c, d);
            }
        }
        free_scratch(d_owned);
        if let Some((ti, level)) = d.tex {
            super::texture::note_blit_written(c, ti, level);
        }
    }
    free_scratch(src_read.flatten());
    ok
}

/// Can the resolve engine write the blit of multisampled `src` into `dst`
/// itself ([`resolve_direct`]), as far as the images say? Both are stored by
/// a layout the back end owns, in GL's row order, and hold the same bytes:
/// the same surface format (so the same encoding), the same bits a channel,
/// every one 8 or absent (RGBA8, RGB8, RG8, R8 and SRGB8_ALPHA8, each to
/// itself; a format stored wider than it is, as RGB565, RGBA4, RGB5_A1 and
/// RGB10_A2 are, is rounded to its bits by the CPU copy), and no storage an
/// EGLImage shares, whose other users no stamp reaches. The source is a
/// renderbuffer that holds its samples (`framebuffer::rb_owned_layout`,
/// `GLES_TEXBIND_OWNED_MS`). The channel order is compared once the
/// destination has taken the pixel engine's ([`resolve_direct`]).
fn direct_images(c: &GlContext, src: &Image, dst: &Image) -> Option<(usize, framebuffer::OwnedImage)> {
    let (Some(framebuffer::OwnedImage { obj: framebuffer::OwnedObj::Renderbuffer(ri), .. }), Some(to)) =
        (src.owned, dst.owned)
    else {
        return None;
    };
    let same = src.surf == dst.surf
        && matches!(src.surf, GLES_SURF_RGBA8888 | GLES_SURF_SRGB8_A8)
        && src.bits == dst.bits
        && src.bits.iter().all(|&b| b == 0 || b == 8)
        && src.kind == ColorKind::Float
        && dst.kind == ColorKind::Float
        && !src.flip
        && !dst.flip;
    let samples = c.objs_ref().renderbuffers.get(ri).is_some_and(|rb| rb.samples > 1 && !rb.external);
    let shared = match to.obj {
        framebuffer::OwnedObj::Texture(ti) => c.objs_ref().textures.get(ti).is_none_or(|t| t.external),
        framebuffer::OwnedObj::Renderbuffer(i) => c.objs_ref().renderbuffers.get(i).is_none_or(|rb| rb.external),
        framebuffer::OwnedObj::WindowDepth => true,
    };
    (same && samples && !shared && framebuffer::owned_texel_bytes(c, &to) as usize == dst.bpp).then_some((ri, to))
}

/// The binding of owned colour renderbuffer `ri` for
/// [`super::hooks::resolve_direct`]: one level of its surface's texels, its
/// size in pixels; `owned` says whether the storage holds its samples
/// (`GLES_TEXBIND_OWNED_MS`) or its pixels.
fn direct_rb_bind(c: &GlContext, ri: usize, surf: u8, owned: u8) -> backend::GlesTextureBind {
    let rb = &c.objs_ref().renderbuffers[ri];
    backend::GlesTextureBind {
        format: backend::gles_surf_texfmt(surf),
        type_: backend::GLES_TEXTYPE_2D,
        layers: 1,
        base_gpu: rb.mem.gpu,
        cpu: rb.mem.cpu as *const c_void,
        width: rb.width,
        height: rb.height,
        bytes: u32::try_from(rb.mem.size).unwrap_or(u32::MAX),
        mip_levels: 1,
        owned,
        ..backend::GlesTextureBind::ZERO
    }
}

/// The blit of multisampled `src` into `dst` done by the back end's resolve
/// engine straight into the destination's storage, with no temporary and no
/// CPU copy (`hooks::resolve_direct`): true when it is recorded. False, with
/// nothing recorded or written: the images do not allow it
/// ([`direct_images`]), their bytes are in different channel orders, or the
/// engine would write more of the destination than the blit's pixels (the
/// back end's answer); the caller then copies through the temporary.
///
/// The blit's rectangles are equal (a multisampled read framebuffer allows
/// no other), so destination pixel (x, y) takes source pixel (x, y), and the
/// pixels written are those of both cuts. The destination is stamped as
/// rendered by the kick that holds the job, which the back end names after it
/// has recorded it: a CPU read or write of it waits for that kick.
fn resolve_direct(c: &mut GlContext, src: &Image, dst: &Image, src_cut: Rect, dst_cut: Rect) -> bool {
    let Some((ri, to)) = direct_images(c, src, dst) else { return false };
    if src.bgra != dst.bgra || src.opaque != dst.opaque {
        return false;
    }
    let r = src_cut.cut(dst_cut);
    if r.empty() {
        return true; /* no pixel of the destination has a source */
    }
    let from = direct_rb_bind(c, ri, src.surf, backend::GLES_TEXBIND_OWNED_MS);
    let into = match to.obj {
        framebuffer::OwnedObj::Texture(ti) => super::texture::owned_bind(&c.objs_ref().textures[ti]),
        framebuffer::OwnedObj::Renderbuffer(i) => direct_rb_bind(c, i, dst.surf, backend::GLES_TEXBIND_OWNED),
        framebuffer::OwnedObj::WindowDepth => return false,
    };
    let rect = backend::TexelRect {
        level: to.level,
        layer: to.layer,
        x: r.x as u32,
        y: r.y as u32,
        w: r.w as u32,
        h: r.h as u32,
        ..Default::default()
    };
    let Some(kick) = super::hooks::resolve_direct(&from, &into, &rect) else { return false };
    match to.obj {
        framebuffer::OwnedObj::Texture(ti) => {
            framebuffer::set_target_use(c.group as usize, ti, kick);
            super::texture::note_blit_written(c, ti, GLint::from(to.level));
        }
        framebuffer::OwnedObj::Renderbuffer(i) => framebuffer::set_rb_target_use(c.group as usize, i, kick),
        framebuffer::OwnedObj::WindowDepth => {}
    }
    true
}

/// `img` with a scratch ([`Image::scratch`]) holding rectangle `cut` of
/// its owned level and layer, untiled through `framebuffer::owned_read`,
/// when `img` is owned; `Some(None)` for any other image, which is read
/// and written in place. `None` (said in the log) when no scratch could be
/// had, the texels could not be read or they are not the image's pixel
/// size: the blit cannot reach it.
fn owned_scratch(c: &GlContext, img: &Image, cut: Rect) -> Option<Option<Image>> {
    let Some(o) = img.owned else { return Some(None) };
    let texel = framebuffer::owned_texel_bytes(c, &o) as usize;
    let bytes = img.w as usize * img.h as usize * img.bpp;
    if texel != img.bpp || img.flip || bytes == 0 {
        glog!("{}: owned image {:?} has {}-byte texels, its image {}", FN, o.obj, texel, img.bpp);
        return None;
    }
    // SAFETY: the host heap; freed by `free_scratch`.
    let scratch = unsafe { crate::util::malloc(bytes) } as *mut u8;
    if scratch.is_null() {
        glog!("{}: no room for a {}-byte scratch of owned image {:?}", FN, bytes, o.obj);
        return None;
    }
    let s = Image { off: 0, pitch: img.w as usize, scratch, ..*img };
    let r = owned_rect(&s, cut);
    // SAFETY: `scratch` holds w x h texels of `bpp` bytes; `r` is a cut
    // rectangle of the image (inside its level) placed at its own texels.
    let read = unsafe {
        let at = scratch.add(pixel_off(&s, r.x, r.y));
        framebuffer::owned_read(c, &o, &r, at, (s.pitch * s.bpp) as u32)
    };
    if !read {
        glog!("{}: owned image {:?} could not be read", FN, o.obj);
        free_scratch(Some(s));
        return None;
    }
    Some(Some(s))
}

/// The texel rectangle of an owned image's level and layer that cut
/// rectangle `cut` (inside the image) covers.
fn owned_rect(img: &Image, cut: Rect) -> backend::TexelRect {
    let (level, layer) = img.owned.map_or((0, 0), |o| (o.level, o.layer));
    backend::TexelRect {
        level,
        layer,
        x: cut.x as u32,
        y: cut.y as u32,
        w: cut.w as u32,
        h: cut.h as u32,
        ..Default::default()
    }
}

/// The blitted rectangle `cut` of owned image `img`'s scratch tiled back
/// into the texture through the `write_texels` hook. False when it could not
/// be written.
#[must_use]
fn owned_write_back(c: &GlContext, img: &Image, cut: Rect) -> bool {
    let Some(o) = img.owned else { return true };
    let r = owned_rect(img, cut);
    // SAFETY: the scratch holds the image's w x h texels (`owned_scratch`)
    // and `r` lies inside them and inside the level.
    unsafe {
        let at = img.scratch.add(pixel_off(img, r.x, r.y));
        framebuffer::owned_write(c, &o, &r, at, (img.pitch * img.bpp) as u32)
    }
}

/// Free the scratch [`owned_scratch`] made, if it made one.
fn free_scratch(img: Option<Image>) {
    if let Some(s) = img.filter(|s| !s.scratch.is_null()) {
        // SAFETY: from util::malloc in `owned_scratch`.
        unsafe { crate::util::free(s.scratch as *mut c_void) };
    }
}

/// Where the depth of a depth blit is read from.
#[derive(Clone, Copy, Debug)]
enum DepthSource {
    /// A depth texture's texels, once a rendered level reached them
    /// (`texture::resolve_depth`).
    Texels(DepthTexels),
    /// An owned depth texture's or renderbuffer's depth or stencil, or the
    /// window's in its surface's storage, read through the texel hooks
    /// ([`OwnedDepth`]).
    Owned(OwnedDepth),
    /// A depth renderbuffer: the depth the back end keeps for it
    /// (`backend::depth_resolve`, under its `GlesDraw::depth_id`).
    Renderbuffer { id: u32 },
    /// The window's own depth/stencil, read like a renderbuffer's under the
    /// window's id ([`window_ds_id`]), stored top-down unless
    /// `GlContext::default_y_up` (docs/notes/blit-depth-window.md).
    Window { id: u32 },
    /// The stencil of a 2D depth-stencil texture's level 0: the plane the
    /// back end keeps for it, read like a renderbuffer's under its id
    /// ([`texture_plane_id`]).
    TexturePlane { id: u32 },
}

/// The id the back ends keep the plane of the depth-stencil texture
/// attached at `a` under, for a stencil copy: `ds_object_id(serial, true)`,
/// the owner id every back end looks its plane up by. Only for level 0 of a
/// GL_TEXTURE_2D whose plane holds level 0 (`framebuffer::depth_target`:
/// the back end keeps one plane per texture, not per level). A cube face,
/// an array layer or another level is None: the plane names no face, layer
/// or level (docs/notes/blit-depth-layers.md).
fn texture_plane_id(c: &GlContext, a: &GlAttachment) -> Option<u32> {
    if a.type_ != GL_TEXTURE || a.level != 0 {
        return None;
    }
    let t = c.texture_ref(a.name)?;
    let held = framebuffer::depth_target(c, a.name as usize).level == 0;
    (t.target == GL_TEXTURE_2D && t.format == GL_DEPTH_STENCIL && held).then(|| ds_object_id(t.serial, true))
}

/// The id the back ends keep the window's D24S8 under, where the default
/// surface has no storage for it ([`owned_depth`]: none of an EGL surface's,
/// nor any the context made for its own surface or for one lent through
/// gl_context_bind_surface): [`ds_window_id`] of the target, as
/// `resolve_ds_identity` (gl/draw.rs) names it, one object for both planes.
/// None for a multisampled window: the GL core does not ask for its plane,
/// though `v3d_depth_resolve` (V3D 4.2) and `pvr_backend_depth_resolve` can
/// read a 4x buffer, one sample a pixel.
fn window_ds_id(c: &GlContext) -> Option<u32> {
    (c.default_samples <= 1).then_some(ds_window_id(c.default_surface.gpu))
}

/// Whether the back end has the `depth_resolve` entry: without it the
/// window's depth cannot be read (src/core/backend.rs has no accessor for it).
fn can_depth_resolve() -> bool {
    // SAFETY: g_backend is null or points at a static table.
    unsafe { backend::g_backend.as_ref() }.is_some_and(|t| t.depth_resolve.is_some())
}

/// The source of a depth blit from `r`, when the GL core can read it.
fn depth_source(c: &GlContext, r: &DsImage) -> Option<DepthSource> {
    match r.att.type_ {
        GL_TEXTURE => {
            owned_depth(c, &r.att).map(DepthSource::Owned).or_else(|| depth_texels(c, &r.att).map(DepthSource::Texels))
        }
        GL_RENDERBUFFER => owned_depth(c, &r.att).map(DepthSource::Owned).or_else(|| {
            c.renderbuffer_ref(r.att.name).map(|rb| DepthSource::Renderbuffer { id: ds_object_id(rb.serial, false) })
        }),
        GL_NONE => owned_depth(c, &r.att)
            .map(DepthSource::Owned)
            .or_else(|| window_ds_id(c).filter(|_| can_depth_resolve()).map(|id| DepthSource::Window { id })),
        _ => None,
    }
}

/// The size of the source plane `src` of attachment `r`: an owned image's
/// level, whose scratch [`copy_depth`] makes that size; the attachment's
/// otherwise.
fn source_size(src: &DepthSource, r: &DsImage) -> (u32, u32) {
    match src {
        DepthSource::Owned(o) => (o.w, o.h),
        _ => (r.w, r.h),
    }
}

/// Where the plane of a depth/stencil blit is written.
#[derive(Clone, Copy, Debug)]
enum PlaneDst {
    /// A depth texture's texels (the GL core holds them itself).
    Texels(DepthTexels),
    /// An owned depth texture's, renderbuffer's or window's depth or
    /// stencil, written through the texel hooks ([`OwnedDepth`]; a write of
    /// one plane keeps the other).
    Owned(OwnedDepth),
    /// A renderbuffer's plane, written through `backend::ds_write` (`w` x
    /// `h` pixels).
    Renderbuffer { id: u32, w: u32, h: u32 },
    /// The window's plane (`w` x `h` = the target), written through
    /// `backend::ds_write` at its memory rows (top-down unless
    /// `GlContext::default_y_up`).
    Window { id: u32, w: u32, h: u32 },
    /// The stencil of a 2D depth-stencil texture's level 0, written through
    /// `backend::ds_write` under its id ([`texture_plane_id`]).
    TexturePlane { id: u32, w: u32, h: u32 },
}

/// A depth or stencil plane copy the call makes: from `src` (`w` x `h`)
/// into `dst`. `plane` is `backend::DS_PLANE_DEPTH` (f32) or
/// `backend::DS_PLANE_STENCIL` (u8).
#[derive(Clone, Copy, Debug)]
struct DepthCopy {
    plane: u32,
    src: DepthSource,
    w: u32,
    h: u32,
    dst: PlaneDst,
}

/// The depth/stencil copies that are refused, one bit per cause, each said
/// once in the log.
const REFUSED_STENCIL: u8 = 1 << 0;
const REFUSED_DEPTH_DST: u8 = 1 << 1;
const REFUSED_DEPTH_SRC: u8 = 1 << 2;
const REFUSED_DS_UNHELD: u8 = 1 << 3;
/// An integer colour image the GL core has no copy for: refused rather than
/// the colour bit dropped without an error.
const REFUSED_INT_COLOUR: u8 = 1 << 4;

/// The causes already said in the log.
static WARNED_DS: Global<u8> = Global::new(0);

/// Unit tests: re-arm the log lines.
#[cfg(any(test, feature = "testutil"))]
pub(crate) fn reset_for_tests() {
    // SAFETY: single-threaded by contract.
    unsafe { *WARNED_DS.get() = 0 };
}

/// Refuse a depth, stencil or integer colour copy the GL core cannot make:
/// GL_INVALID_OPERATION, and the cause said once.
fn refuse_ds(c: &mut GlContext, cause: u8) {
    // SAFETY: single-threaded by contract; no other reference is live.
    let warned = unsafe { WARNED_DS.get() };
    if *warned & cause == 0 {
        *warned |= cause;
        let why = match cause {
            REFUSED_STENCIL => {
                "a stencil blit other than between renderbuffers, level 0 of 2D depth-stencil textures and a \
                 single-sampled window of a back end with the ds_write and stencil_resolve entries"
            }
            REFUSED_DEPTH_DST => {
                "a depth blit into the window or into a renderbuffer of a back end without the ds_write entry, \
                 or into a depth texture that is not a 2D, cube map or 2D array texture"
            }
            REFUSED_INT_COLOUR => "a colour blit of an integer image whose stored layout the GL core has no copy for",
            REFUSED_DS_UNHELD => {
                "a depth or stencil blit into a renderbuffer or the window the back end holds no buffer for (no \
                 frame has drawn into it, or its buffer went to another target)"
            }
            _ => {
                "a depth blit from a multisampled window, from the window of a back end without the depth_resolve \
                 entry, or from a depth texture that is not a 2D, cube map or 2D array texture"
            }
        };
        glog!("glBlitFramebuffer: {} is not implemented (GL_INVALID_OPERATION)", why);
    }
    c.set_error(GL_INVALID_OPERATION, FN);
}

/// `bytes` of zeroed scratch memory, or None.
pub(super) fn scratch_zeroed(bytes: usize) -> Option<OsalGpuMem> {
    let mut m = OsalGpuMem::default();
    if osal::gpu_alloc(heap_data(), bytes.max(1), OSAL_MEM_DATA, &mut m) != 0 || m.cpu.is_null() {
        osal::gpu_free(&mut m);
        return None;
    }
    // SAFETY: `m` maps `bytes.max(1)` bytes.
    unsafe { core::ptr::write_bytes(m.cpu as *mut u8, 0, bytes.max(1)) };
    Some(m)
}

/// Read the whole plane the back end keeps for renderbuffer `id` into `m`
/// (`w` x `h` elements, pitch `w`). The back-end return code: 0 read, 1
/// nothing held (`m` as it was), else a failure.
fn read_plane(plane: u32, id: u32, m: &OsalGpuMem, w: u32, h: u32) -> i32 {
    // SAFETY: `m` holds `h` rows of `w` elements of the plane's type; the
    // kicks that rendered the plane completed (gpu_idle_for_cpu).
    unsafe {
        if plane == backend::DS_PLANE_STENCIL {
            backend::stencil_resolve(id, m.cpu as *mut u8, w, h, w)
        } else {
            backend::depth_resolve(id, m.cpu as *mut f32, w, h, w)
        }
    }
}

/// Reverse the `h` rows of `w` elements of `esz` bytes in `m`: the window's
/// memory order (top-down) to GL's and back.
fn mirror_rows(m: &OsalGpuMem, w: u32, h: u32, esz: usize) {
    let row = w as usize * esz;
    // SAFETY: `m` holds `h` rows of `row` bytes (scratch_zeroed's size).
    let all = unsafe { core::slice::from_raw_parts_mut(m.cpu as *mut u8, row * h as usize) };
    let h = h as usize;
    for r in 0..h / 2 {
        let (top, bottom) = all.split_at_mut((h - 1 - r) * row);
        top[r * row..(r + 1) * row].swap_with_slice(&mut bottom[..row]);
    }
}

/// Whether the back end can write the destination plane of `job` now: a
/// texture's texels always; a renderbuffer's or the window's plane when
/// `backend::ds_write` answers 0 to an empty rectangle (it holds a buffer to
/// write into). A write that cannot be made is refused up front, never
/// answered as done.
fn dst_writable(job: &DepthCopy) -> bool {
    match job.dst {
        PlaneDst::Texels(_) | PlaneDst::Owned(_) => true,
        PlaneDst::Renderbuffer { id, .. } | PlaneDst::Window { id, .. } | PlaneDst::TexturePlane { id, .. } => {
            let probe = 0u32;
            // SAFETY: an empty rectangle reads no element of `src`.
            unsafe { backend::ds_write(id, job.plane, &probe as *const u32 as *const c_void, 0, 0, 0, 0, 0) == 0 }
        }
    }
}

/// A destination plane that `dst_writable` refuses because no frame has drawn
/// into it yet (dEQP-GLES3 fbo.msaa's `resolveFbo`: its depth/stencil
/// renderbuffer is new). Its contents are undefined, so the GL core clears it
/// over the whole plane to depth 1.0 and stencil 0 by an ordinary internal
/// clear of the draw framebuffer (msaa-ds-design Option B). The clear goes out
/// as a draw that carries the plane's `depth_id`/`stencil_id`, so the back end
/// records a buffer for it and the probe can then answer 0. The GL core keeps
/// no record of which planes were drawn, so the probe's answer 1 is the sign.
/// No scissor, every depth and stencil bit, no colour; the application's
/// scissor, masks and clear values are put back afterwards, and only the
/// refused planes are cleared. False when the GPU's work was lost.
fn clear_undrawn_dst(c: &mut GlContext, copies: &[Option<DepthCopy>; 2]) -> bool {
    let unheld = |plane: u32| {
        copies.iter().flatten().any(|j| j.plane == plane && !matches!(j.dst, PlaneDst::Texels(_)) && !dst_writable(j))
    };
    let (depth, stencil) = (unheld(backend::DS_PLANE_DEPTH), unheld(backend::DS_PLANE_STENCIL));
    if !depth && !stencil {
        return true;
    }
    let saved = (
        c.scissor_test,
        c.depth_mask,
        c.stencil_writemask,
        c.stencil_back_writemask,
        c.color_writemask,
        c.clear_depth,
        c.clear_stencil,
        c.rasterizer_discard,
    );
    (c.scissor_test, c.depth_mask, c.stencil_writemask, c.stencil_back_writemask) = (false, true, 0xff, 0xff);
    (c.color_writemask, c.clear_depth, c.clear_stencil, c.rasterizer_discard) = ([0.0; 4], 1.0, 0, false);
    /* recorded as glClear(DEPTH | STENCIL) would record it, then carried out
     * by the flush gpu_idle_for_cpu starts with */
    let pc = draw::pending_clear_for(c);
    if depth {
        (pc.depth, pc.depth_value) = (true, c.clear_depth);
    }
    if stencil {
        (pc.stencil, pc.stencil_value) = (true, (c.clear_stencil & 0xff) as u8);
    }
    let idle = framebuffer::gpu_idle_for_cpu(c);
    (
        c.scissor_test,
        c.depth_mask,
        c.stencil_writemask,
        c.stencil_back_writemask,
        c.color_writemask,
        c.clear_depth,
        c.clear_stencil,
        c.rasterizer_discard,
    ) = saved;
    idle
}

/// Copy the plane of `job` from its source (cut to `src_rect`) into its
/// destination (cut to `dst_rect` and the scissor), NEAREST: the colour
/// path's mapping, the value as it is. False when the source could not be
/// read or the destination not be written.
fn copy_depth(
    c: &mut GlContext,
    job: DepthCopy,
    k: &Corners,
    src_rect: Rect,
    dst_rect: Rect,
    scissor: Option<Rect>,
) -> bool {
    let esz: usize = if job.plane == backend::DS_PLANE_STENCIL { 1 } else { 4 };
    let (dw, dh) = match job.dst {
        PlaneDst::Texels(d) => (d.w, d.h),
        PlaneDst::Owned(d) => (d.w, d.h),
        PlaneDst::Renderbuffer { w, h, .. } | PlaneDst::Window { w, h, .. } | PlaneDst::TexturePlane { w, h, .. } => {
            (w, h)
        }
    };
    /* the window's planes are kept top-down: mirrored to GL's row order for
     * the copy (and the destination's back) */
    let flip = !c.default_y_up;
    let src_cut = src_rect.cut(Rect { x: 0, y: 0, w: job.w as i64, h: job.h as i64 });
    let mut dst_cut = dst_rect.cut(Rect { x: 0, y: 0, w: dw as i64, h: dh as i64 });
    if let Some(s) = scissor {
        dst_cut = dst_cut.cut(s);
    }
    if src_cut.empty() || dst_cut.empty() {
        return true;
    }
    /* The destination's texels first take what was rendered into the level
     * (the pixels outside the copy keep it), which also marks them resolved:
     * a later sampling does not resolve over the copy. The resolve writes
     * the image the back end's plane holds (texture::resolve_depth), which
     * may be another face or layer than the one copied: that one's texels
     * then hold its depth already (texture::depth_image_switch resolved it
     * when a draw moved to another image). */
    let dst_texture = match job.dst {
        PlaneDst::Texels(d) => Some(d.ti),
        PlaneDst::Owned(d) => d.texture(),
        _ => None,
    };
    if let Some(ti) = dst_texture {
        super::texture::resolve_depth(c, ti);
    }
    let mut scratch = OsalGpuMem::default();
    let (from, pitch): (*const u8, usize) = match job.src {
        DepthSource::Texels(s) => {
            super::texture::resolve_depth(c, s.ti);
            let t = &c.objs_ref().textures[s.ti];
            ((t.mem.cpu as *const u8).wrapping_add(s.off), s.pitch)
        }
        DepthSource::Owned(s) => {
            /* waits for the kick that rendered a texture in place; a
             * renderbuffer's binding carries its kick (`owned_read`) */
            if let Some(ti) = s.texture() {
                super::texture::resolve_depth(c, ti);
            }
            let Some(m) = scratch_zeroed(s.w as usize * s.h as usize * esz) else { return false };
            scratch = m;
            if !owned_depth_read(c, &s, job.plane, src_cut, &scratch, esz) {
                osal::gpu_free(&mut scratch);
                return false;
            }
            (scratch.cpu as *const u8, s.w as usize)
        }
        DepthSource::Renderbuffer { id } | DepthSource::Window { id } | DepthSource::TexturePlane { id } => {
            let Some(m) = scratch_zeroed(job.w as usize * job.h as usize * esz) else { return false };
            scratch = m;
            let rc = read_plane(job.plane, id, &scratch, job.w, job.h);
            if rc != 0 {
                osal::gpu_free(&mut scratch);
                /* 1: the back end holds nothing for it, so the source is
                 * undefined and the destination may stay as it is */
                return rc == 1;
            }
            if flip && matches!(job.src, DepthSource::Window { .. }) {
                mirror_rows(&scratch, job.w, job.h, esz);
            }
            (scratch.cpu as *const u8, job.w as usize)
        }
    };
    /* the destination plane: the texels in place, or a copy of the plane the
     * back end keeps (what it holds now, so the pixels outside the copy
     * stay), of which the cut rectangle is written back */
    let mut dst_mem = OsalGpuMem::default();
    let (to, to_pitch): (*mut u8, usize) = match job.dst {
        PlaneDst::Texels(d) => ((c.objs_ref().textures[d.ti].mem.cpu as *mut u8).wrapping_add(d.off), d.pitch),
        PlaneDst::Owned(d) => {
            /* the cut's texels as they are: the pixels of it the copy
             * skips are written back unchanged */
            let Some(m) = scratch_zeroed(d.w as usize * d.h as usize * esz) else {
                osal::gpu_free(&mut scratch);
                return false;
            };
            dst_mem = m;
            if !owned_depth_read(c, &d, job.plane, dst_cut, &dst_mem, esz) {
                osal::gpu_free(&mut scratch);
                osal::gpu_free(&mut dst_mem);
                return false;
            }
            (dst_mem.cpu as *mut u8, d.w as usize)
        }
        PlaneDst::Renderbuffer { id, w, h } | PlaneDst::Window { id, w, h } | PlaneDst::TexturePlane { id, w, h } => {
            let Some(m) = scratch_zeroed(w as usize * h as usize * esz) else {
                osal::gpu_free(&mut scratch);
                return false;
            };
            dst_mem = m;
            let rc = read_plane(job.plane, id, &dst_mem, w, h);
            if rc < 0 {
                osal::gpu_free(&mut scratch);
                osal::gpu_free(&mut dst_mem);
                return false;
            }
            if flip && matches!(job.dst, PlaneDst::Window { .. }) {
                mirror_rows(&dst_mem, w, h, esz);
            }
            (dst_mem.cpu as *mut u8, w as usize)
        }
    };
    /* a depth plane is floats, but for a fixed-point depth texture's words
     * (`GLES_TEXFMT_Z24X8`): between the two each value is converted,
     * exactly either way (`ds_retention::unorm24_depth`) */
    let words = (
        matches!(job.src, DepthSource::Texels(DepthTexels { unorm24: true, .. })),
        matches!(job.dst, PlaneDst::Texels(DepthTexels { unorm24: true, .. })),
    );
    let ax = Axis::new(k.src[0], k.src[2], k.dst[0], k.dst[2], src_cut.x, dst_cut.x);
    let ay = Axis::new(k.src[1], k.src[3], k.dst[1], k.dst[3], src_cut.y, dst_cut.y);
    for yo in 0..dst_cut.h {
        let sy = ay.at(yo);
        if sy < 0.0 || sy >= src_cut.h as f32 {
            continue; /* outside the cut source: left as it is */
        }
        let (row_in, row_out) = ((src_cut.y + floor(sy)) as usize, (dst_cut.y + yo) as usize);
        for xo in 0..dst_cut.w {
            let sx = ax.at(xo);
            if sx < 0.0 || sx >= src_cut.w as f32 {
                continue;
            }
            let (col_in, col_out) = ((src_cut.x + floor(sx)) as usize, (dst_cut.x + xo) as usize);
            // SAFETY: both pixels lie inside their cut images, whose rows
            // the two mappings hold (`depth_texels`, the scratches' sizes);
            // a source and destination in one texture are different images
            // (level, face or layer): disjoint row ranges.
            unsafe {
                let (s, d) = (from.add((row_in * pitch + col_in) * esz), to.add((row_out * to_pitch + col_out) * esz));
                match words {
                    (true, false) => {
                        (d as *mut f32).write(ds_retention::unorm24_depth((s as *const u32).read()));
                    }
                    (false, true) => {
                        (d as *mut u32).write(ds_retention::depth_unorm24((s as *const f32).read()));
                    }
                    _ => core::ptr::copy_nonoverlapping(s, d, esz),
                }
            };
        }
    }
    let mut ok = true;
    match job.dst {
        PlaneDst::Texels(d) => {
            let bytes = ((d.h as usize - 1) * d.pitch + d.w as usize) * 4;
            // SAFETY: the level's rows just written, inside the texture's mapping.
            unsafe { osal::cache_flush(to as *mut c_void, bytes) };
            super::texture::note_blit_written(c, d.ti, d.level);
        }
        PlaneDst::Owned(d) => {
            let cut = d.stored(dst_cut);
            if d.flip {
                mirror_rows(&dst_mem, d.w, d.h, esz);
            }
            let r = owned_depth_rect(&d, job.plane, cut);
            // SAFETY: the plane copy holds the level's rows, `to_pitch`
            // elements each; `r` lies inside it and inside the level; the
            // GPU is idle (gpu_idle_for_cpu).
            ok = unsafe {
                let at = to.add((cut.y as usize * to_pitch + cut.x as usize) * esz);
                framebuffer::owned_write(c, &d.image(), &r, at, (to_pitch * esz) as u32)
            };
            if let Some(ti) = d.texture().filter(|_| ok) {
                super::texture::note_blit_written(c, ti, GLint::from(d.level));
            }
        }
        PlaneDst::Renderbuffer { id, h, .. }
        | PlaneDst::Window { id, h, .. }
        | PlaneDst::TexturePlane { id, h, .. } => {
            /* the cut rectangle's first memory row: GL rows y .. y + h of a
             * top-down window are its memory rows h - (y + h) .. h - y */
            let mut y = dst_cut.y as u32;
            if flip && matches!(job.dst, PlaneDst::Window { .. }) {
                mirror_rows(&dst_mem, dw, h, esz);
                y = h - (y + dst_cut.h as u32);
            }
            let off = (y as usize * to_pitch + dst_cut.x as usize) * esz;
            // SAFETY: the rectangle lies inside the plane copy, whose rows
            // are `to_pitch` elements.
            let rc = unsafe {
                backend::ds_write(
                    id,
                    job.plane,
                    to.add(off) as *const c_void,
                    dst_cut.x as u32,
                    y,
                    dst_cut.w as u32,
                    dst_cut.h as u32,
                    to_pitch as u32,
                )
            };
            /* `dst_writable` found the buffer; a write that still fails is lost */
            ok = rc == 0;
        }
    }
    osal::gpu_free(&mut scratch);
    osal::gpu_free(&mut dst_mem);
    ok
}

/// glBlitFramebuffer on the current context, the READ framebuffer `read`
/// and the bound DRAW framebuffer.
#[allow(clippy::too_many_arguments)]
pub(super) fn blit_framebuffer(c: &mut GlContext, k: Corners, mut mask: GLbitfield, filter: GLenum) {
    let read = framebuffer::read_framebuffer(c);
    let draw = c.bound_framebuffer;

    /* The errors in Mesa's order (main/blit.c), which is the order of ES
     * 3.0.6 4.3.3's list: completeness first, then the arguments, then the
     * buffers. */
    if !fb_complete(c, read) || !fb_complete(c, draw) {
        c.set_error(GL_INVALID_FRAMEBUFFER_OPERATION, FN);
        return;
    }
    if filter != GL_NEAREST && filter != GL_LINEAR {
        c.set_error(GL_INVALID_ENUM, FN);
        return;
    }
    if mask & !(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT) != 0 {
        c.set_error(GL_INVALID_VALUE, FN);
        return;
    }
    if mask & (GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT) != 0 && filter != GL_NEAREST {
        c.set_error(GL_INVALID_OPERATION, FN);
        return;
    }
    /* "If SAMPLE_BUFFERS for the draw framebuffer is greater than zero, an
     * INVALID_OPERATION error is generated"; a multisample read framebuffer
     * is resolved only between identical rectangles of identical formats */
    let read_ms = fb_samples(c, read) > 0;
    if fb_samples(c, draw) > 0 || (read_ms && k.src != k.dst) {
        c.set_error(GL_INVALID_OPERATION, FN);
        return;
    }
    /* "If a buffer is specified in mask and does not exist in both the read
     * and draw framebuffers, the corresponding bit is silently ignored." */
    /* "if mask includes COLOR_BUFFER_BIT and the read buffer contains
     * integer data and any draw buffer does not (or the reverse), signed
     * and unsigned integers are mixed, or filter is LINEAR and the read
     * buffer contains integer data": taken from the formats of what is
     * attached, before the images are looked at for the copy below */
    /* the draw buffers an integer read buffer is copied into */
    let mut int_draws = 0;
    if mask & GL_COLOR_BUFFER_BIT != 0 {
        let window = |_: &GlContext| Some(ColorKind::Float);
        if let Some(s) = read_with(c, read, window, attachment_kind) {
            let (kinds, n) = draws_with(c, window, attachment_kind);
            if kinds.iter().flatten().any(|&d| d != s) || (filter == GL_LINEAR && s != ColorKind::Float) {
                c.set_error(GL_INVALID_OPERATION, FN);
                return;
            }
            if s != ColorKind::Float {
                int_draws = n;
            }
        }
    }
    let (src, dsts, ndst) = colour_images(c, read, draw);
    /* what the GL core cannot copy, refused after every check below */
    let mut refused = 0u8;
    /* an integer image the GL core has no copy for is refused by name, never
     * dropped without an error (the bit is ignored only where a buffer does
     * not exist in both framebuffers) */
    if int_draws > 0 && (src.is_none() || ndst != int_draws) {
        refused |= REFUSED_INT_COLOUR;
    }
    if mask & GL_COLOR_BUFFER_BIT != 0 {
        match src {
            Some(s) if ndst > 0 => {
                for d in dsts.iter().flatten() {
                    /* the same image (not another level, layer or face) */
                    let same = d.loc == s.loc && d.off == s.off;
                    let ms_mismatch = read_ms && linear_format(d.internalformat) != linear_format(s.internalformat);
                    if same || d.kind != s.kind || ms_mismatch {
                        c.set_error(GL_INVALID_OPERATION, FN);
                        return;
                    }
                }
                if filter == GL_LINEAR && s.kind != ColorKind::Float {
                    c.set_error(GL_INVALID_OPERATION, FN);
                    return;
                }
            }
            _ => mask &= !GL_COLOR_BUFFER_BIT,
        }
    }
    let mut copies: [Option<DepthCopy>; 2] = [None, None];
    for (bit, stencil) in [(GL_STENCIL_BUFFER_BIT, true), (GL_DEPTH_BUFFER_BIT, false)] {
        if mask & bit == 0 {
            continue;
        }
        let (Some(r), Some(d)) = (ds_format(c, read, stencil), ds_format(c, draw, stencil)) else {
            mask &= !bit;
            continue;
        };
        /* the plane blitted must match, and the other one where both have it */
        let depth_match = r.fmt.0 == d.fmt.0 && r.fmt.1 == d.fmt.1;
        let stencil_match = r.fmt.2 == d.fmt.2;
        let ok = if stencil {
            stencil_match && (r.fmt.0 == 0 || d.fmt.0 == 0 || depth_match)
        } else {
            depth_match && (r.fmt.2 == 0 || d.fmt.2 == 0 || stencil_match)
        };
        /* the same image read and written ("identical buffers") */
        if r.image == d.image || !ok {
            c.set_error(GL_INVALID_OPERATION, FN);
            return;
        }
        /* a renderbuffer's or the window's plane is read and written through
         * the back end */
        let rb_src = |c: &GlContext| match r.att.type_ {
            GL_RENDERBUFFER => c
                .renderbuffer_ref(r.att.name)
                .map(|rb| DepthSource::Renderbuffer { id: ds_object_id(rb.serial, false) }),
            GL_NONE => window_ds_id(c).map(|id| DepthSource::Window { id }),
            _ => None,
        };
        let rb_dst = |c: &GlContext| match d.att.type_ {
            _ if !backend::can_ds_write() => None,
            GL_RENDERBUFFER => c.renderbuffer_ref(d.att.name).map(|rb| PlaneDst::Renderbuffer {
                id: ds_object_id(rb.serial, false),
                w: d.w,
                h: d.h,
            }),
            GL_NONE => window_ds_id(c).map(|id| PlaneDst::Window { id, w: d.w, h: d.h }),
            _ => None,
        };
        /* the texels of either side are read or written below: a deferred
         * store is allocated first (texture::ensure_storage); for stencil
         * only an owned texture's, the other stencil being the plane the
         * back end keeps */
        for a in [&r.att, &d.att] {
            let owned = || c.texture_ref(a.name).is_some_and(|t| super::texture::owned_layout_of(t).is_some());
            if a.type_ == GL_TEXTURE && (!stencil || owned()) && !super::texture::ensure_storage_at(c, a.name as usize)
            {
                c.set_error(GL_OUT_OF_MEMORY, FN);
                return;
            }
        }
        if stencil {
            /* an owned image's stencil (a depth-stencil texture's, a
             * renderbuffer's) through the texel hooks: the back end keeps no
             * plane of it; and a 2D depth-stencil texture's level 0 through
             * the plane the back end keeps for it, as a renderbuffer's */
            let src = owned_depth(c, &r.att)
                .map(DepthSource::Owned)
                .or_else(|| rb_src(c))
                .or_else(|| texture_plane_id(c, &r.att).map(|id| DepthSource::TexturePlane { id }));
            let dst = owned_depth(c, &d.att).map(PlaneDst::Owned).or_else(|| rb_dst(c)).or_else(|| {
                texture_plane_id(c, &d.att).filter(|_| backend::can_ds_write()).map(|id| PlaneDst::TexturePlane {
                    id,
                    w: d.w,
                    h: d.h,
                })
            });
            /* a back end's plane is read through stencil_resolve (the
             * destination's too, so the pixels outside the copy stay) */
            let hooks_only = matches!((src, dst), (Some(DepthSource::Owned(_)), Some(PlaneDst::Owned(_))));
            match (src, dst) {
                (Some(src), Some(dst)) if hooks_only || backend::can_stencil_resolve() => {
                    let (w, h) = source_size(&src, &r);
                    copies[1] = Some(DepthCopy { plane: backend::DS_PLANE_STENCIL, src, w, h, dst });
                }
                _ => refused |= REFUSED_STENCIL,
            }
            continue;
        }
        let dst = match owned_depth(c, &d.att).map(PlaneDst::Owned) {
            Some(o) => Some(o),
            None => depth_texels(c, &d.att).map(PlaneDst::Texels).or_else(|| rb_dst(c)),
        };
        match (depth_source(c, &r), dst) {
            (_, None) => refused |= REFUSED_DEPTH_DST,
            (None, _) => refused |= REFUSED_DEPTH_SRC,
            (Some(src), Some(dst)) => {
                let (w, h) = source_size(&src, &r);
                copies[0] = Some(DepthCopy { plane: backend::DS_PLANE_DEPTH, src, w, h, dst })
            }
        }
    }
    if refused != 0 {
        /* nothing is copied, the colour neither: the call fails whole */
        for cause in [REFUSED_INT_COLOUR, REFUSED_STENCIL, REFUSED_DEPTH_DST, REFUSED_DEPTH_SRC, REFUSED_DS_UNHELD] {
            if refused & cause != 0 {
                refuse_ds(c, cause);
            }
        }
        return;
    }
    let src = src.filter(|_| mask & GL_COLOR_BUFFER_BIT != 0);
    let src_rect = Rect::of(k.src[0], k.src[1], k.src[2], k.src[3]);
    let dst_rect = Rect::of(k.dst[0], k.dst[1], k.dst[2], k.dst[3]);
    if (src.is_none() && copies.iter().all(Option::is_none)) || src_rect.empty() || dst_rect.empty() {
        return;
    }
    let scaled = src_rect.w != dst_rect.w || src_rect.h != dst_rect.h;
    let scissor = c.scissor_test.then(|| {
        let [x, y, w, h] = c.scissor;
        Rect { x: x as i64, y: y as i64, w: w.max(0) as i64, h: h.max(0) as i64 }
    });
    /* The GPU's work reaches memory, once for the read and every write. Lost
     * work leaves the draw buffers as they were, with no GL error (as
     * glReadPixels and glCopyTex*: none fits). */
    if !framebuffer::gpu_idle_for_cpu(c) {
        return;
    }
    /* That flush sent out the clears still pending, and a clear of a texture
     * takes it into the pixel engine's order on the way (`resolve_target`,
     * `texture::take_pe_order`): the bytes a resolve-engine fill wrote are
     * B,G,R,A from then on. The colour images are taken again, so their
     * `bgra` says so; taken before the flush, a texture cleared and then
     * blitted was read R,G,B,A and an R8 or RG8 one lost its red to the
     * blue byte `narrow_rt` keeps at 0 (dEQP-GLES3 fbo.color.repeated_clear.
     * blit.tex2d.{r8,rg8} on the GC7000, tests/gc_narrow_blit.rs). */
    /* A texture the resolve engine may write itself ([`resolve_direct`])
     * takes that order first, as before a draw into it: the engine writes
     * the blit's pixels B,G,R,A and leaves the others. */
    if let Some(s) = src.filter(|_| read_ms) {
        for d in dsts.iter().flatten() {
            if let (Some(_), Some((ti, _))) = (direct_images(c, &s, d), d.tex) {
                super::texture::take_pe_order(c, ti);
            }
        }
    }
    let (src, dsts) = if src.is_some() {
        let (s, d, _) = colour_images(c, read, draw);
        (s, d)
    } else {
        (None, dsts)
    };
    /* a destination plane no frame has drawn into is cleared first; one the
     * back end still cannot write is refused before anything (the colour
     * too) is copied */
    if !clear_undrawn_dst(c, &copies) {
        return;
    }
    if !copies.iter().flatten().all(dst_writable) {
        refuse_ds(c, REFUSED_DS_UNHELD);
        return;
    }
    let mut ok = true;
    if let Some(src) = src {
        ok &= blit_colour(c, &src, &dsts, &k, src_rect, dst_rect, scissor, filter == GL_LINEAR && scaled);
    }
    for job in copies.into_iter().flatten() {
        ok &= copy_depth(c, job, &k, src_rect, dst_rect, scissor);
    }
    if !ok {
        /* no GL error fits a failed copy exactly; OUT_OF_MEMORY is the "could
         * not be carried out" one, as for glReadPixels */
        c.set_error(GL_OUT_OF_MEMORY, FN);
    }
}

/* ES 3.0 only: under `report-es2` the command is GL_INVALID_OPERATION
 * (`framebuffer::tests::blit_framebuffer_is_es3_only`). */
#[cfg(all(test, not(feature = "report-es2")))]
mod tests {
    //! Each failure class of dEQP-GLES3 fbo.blit against a software model of
    //! ES 3.0.6 4.3.3 written apart from the code above: the conversions are
    //! the spec's formulas in f64 (unorm `round(clamp(f) * (2^b - 1))`, the
    //! eight-bit storage keeping `round(q * 255)` of the b-bit value), the
    //! sample points chosen where f32 and f64 agree exactly.
    use super::*;
    use crate::gl::context::tex_pitch;
    use crate::gl::framebuffer::{
        glBindFramebuffer, glBindRenderbuffer, glBlitFramebuffer, glDrawBuffers, glFramebufferRenderbuffer,
        glFramebufferTexture2D, glGenFramebuffers, glGenRenderbuffers, glReadBuffer, glReadPixels,
        glRenderbufferStorage, glRenderbufferStorageMultisample,
    };
    use crate::gl::state::{glClear, glClearColor, glEnable, glScissor};
    use crate::gl::texture::{glBindTexture, glGenTextures, glTexImage2D};
    use crate::testutil::TestGl;

    /// A framebuffer with a `format` renderbuffer of `w` x `h` at colour
    /// attachment 0, bound to GL_FRAMEBUFFER: (framebuffer, renderbuffer).
    fn rbo_fbo(format: GLenum, w: i32, h: i32) -> (GLuint, GLuint) {
        let (mut fb, mut rb) = (0, 0);
        // SAFETY: plain GL calls with room for one name each.
        unsafe {
            glGenFramebuffers(1, &mut fb);
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, format, w, h);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        }
        (fb, rb)
    }

    fn rb_gpu(gl: &TestGl, rb: GLuint) -> u64 {
        gl.ctx().objs_ref().renderbuffers[rb as usize].mem.gpu
    }

    /// The GPU renders a `w` x `h` image of `bpp`-byte pixels into `gpu`
    /// (rows at the pair-padded pitch, bottom-up as an FBO's), pixel (x, y)
    /// being `f(x, y)`.
    fn render(gl: &TestGl, gpu: u64, w: u32, h: u32, bpp: usize, f: impl Fn(u32, u32) -> Vec<u8>) {
        let pitch = tex_pitch(w) as usize;
        let mut bytes = vec![0u8; ((h as usize - 1) * pitch + w as usize) * bpp];
        for y in 0..h {
            for x in 0..w {
                let p = f(x, y);
                assert_eq!(p.len(), bpp);
                bytes[(y as usize * pitch + x as usize) * bpp..][..bpp].copy_from_slice(&p);
            }
        }
        gl.gpu_render(gpu, &bytes);
    }

    /// Pixel (x, y) of a `w`-wide image of `bpp`-byte pixels at `gpu`, as
    /// the GPU sees memory (what a CPU write left unflushed is not there).
    fn stored(gl: &TestGl, gpu: u64, w: u32, bpp: usize, x: u32, y: u32) -> Vec<u8> {
        let off = (y as usize * tex_pitch(w) as usize + x as usize) * bpp;
        gl.gpu_bytes(gpu + off as u64, bpp)
    }

    fn blit(s: [i32; 4], d: [i32; 4], mask: GLbitfield, filter: GLenum) {
        // SAFETY: plain GL call.
        unsafe { glBlitFramebuffer(s[0], s[1], s[2], s[3], d[0], d[1], d[2], d[3], mask, filter) };
    }

    fn bind(read: GLuint, draw: GLuint) {
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, read);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, draw);
        }
    }

    /// The spec's unorm encode of `f` at `bits` bits, as eight-bit storage
    /// holds it.
    fn unorm_ref(f: f64, bits: u32) -> u8 {
        let max = ((1u32 << bits) - 1) as f64;
        let q = (f.clamp(0.0, 1.0) * max + 0.5).floor() / max;
        (q * 255.0 + 0.5).floor() as u8
    }

    fn rgba8(x: u32, y: u32) -> Vec<u8> {
        vec![(x * 30 + 7) as u8, (y * 40 + 3) as u8, (x * y * 9) as u8, (200 - x - y) as u8]
    }

    /* ---- coherence and the plain copy ---------------------------------- */

    /// A same-format copy is exact; the source is read after the GPU wrote
    /// it (the mock's CPU view is stale until invalidated), and the
    /// destination reaches memory (the GPU's view), with nothing left
    /// unflushed.
    #[test]
    fn a_copy_reads_what_the_gpu_rendered_and_writes_memory_back() {
        let gl = TestGl::new(8, 8);
        let (src_fb, src_rb) = rbo_fbo(GL_RGBA8, 8, 8);
        let (dst_fb, dst_rb) = rbo_fbo(GL_RGBA8, 8, 8);
        render(&gl, rb_gpu(&gl, src_rb), 8, 8, 4, rgba8);
        bind(src_fb, dst_fb);
        blit([0, 0, 8, 8], [0, 0, 8, 8], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR);
        let g = rb_gpu(&gl, dst_rb);
        for y in 0..8 {
            for x in 0..8 {
                assert_eq!(stored(&gl, g, 8, 4, x, y), rgba8(x, y), "({x},{y})");
            }
        }
        assert_eq!(gl.unflushed(g, (7 * 8 + 8) * 4), None);
        /* and glReadPixels of the draw framebuffer agrees */
        bind(dst_fb, dst_fb);
        let mut px = [0u8; 4];
        // SAFETY: room for one RGBA pixel.
        unsafe { glReadPixels(3, 5, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void) };
        assert_eq!(px.to_vec(), rgba8(3, 5));
        assert!(gl.flushes() > 0 && gl.finishes() > 0, "the GPU work was waited for");
    }

    /// A clear still pending for the draw framebuffer goes out before the
    /// copy (it comes first in GL's order and would otherwise wipe it).
    #[test]
    fn a_pending_clear_goes_out_before_the_copy() {
        let gl = TestGl::new(8, 8);
        let (src_fb, _) = rbo_fbo(GL_RGBA8, 4, 4);
        let (dst_fb, _) = rbo_fbo(GL_RGBA8, 4, 4);
        // SAFETY: plain GL calls.
        unsafe {
            glClearColor(1.0, 0.0, 0.0, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
        }
        let p = crate::gl::draw::pending_clear();
        assert!(p.color, "glClear is held for the next draw");
        bind(src_fb, dst_fb);
        gl.clear_recordings();
        blit([0, 0, 4, 4], [0, 0, 4, 4], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert!(!crate::gl::draw::pending_clear().color, "the clear went out");
        assert!(!gl.draws().is_empty(), "as a draw of its own, before the copy");
    }

    /// Lost GPU work leaves the draw buffer as it was and raises nothing
    /// (as glReadPixels).
    #[test]
    fn lost_gpu_work_leaves_the_destination_alone() {
        let gl = TestGl::new(8, 8);
        let (src_fb, src_rb) = rbo_fbo(GL_RGBA8, 2, 2);
        let (dst_fb, dst_rb) = rbo_fbo(GL_RGBA8, 2, 2);
        render(&gl, rb_gpu(&gl, src_rb), 2, 2, 4, |_, _| vec![9; 4]);
        render(&gl, rb_gpu(&gl, dst_rb), 2, 2, 4, |_, _| vec![1; 4]);
        bind(src_fb, dst_fb);
        gl.set_finish_result(-crate::util::EIO);
        blit([0, 0, 2, 2], [0, 0, 2, 2], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        gl.set_finish_result(0);
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(stored(&gl, rb_gpu(&gl, dst_rb), 2, 4, 1, 1), vec![1; 4]);
    }

    /* ---- conversion ------------------------------------------------------ */

    /// RGBA8 into RGB565: each channel rounded to the format's 5/6/5 bits
    /// (stored at eight), alpha 1 (the format has none).
    #[test]
    fn rgba8_into_rgb565_rounds_to_its_bits() {
        let gl = TestGl::new(8, 8);
        let (src_fb, src_rb) = rbo_fbo(GL_RGBA8, 4, 1);
        let (dst_fb, dst_rb) = rbo_fbo(GL_RGB565, 4, 1);
        let vals: [[u8; 4]; 4] = [[0, 0, 0, 0], [255, 255, 255, 7], [100, 101, 102, 50], [4, 2, 250, 128]];
        render(&gl, rb_gpu(&gl, src_rb), 4, 1, 4, |x, _| vals[x as usize].to_vec());
        bind(src_fb, dst_fb);
        blit([0, 0, 4, 1], [0, 0, 4, 1], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR);
        for (x, v) in vals.iter().enumerate() {
            let f = |c: u8| c as f64 / 255.0;
            let want = vec![unorm_ref(f(v[0]), 5), unorm_ref(f(v[1]), 6), unorm_ref(f(v[2]), 5), 255];
            assert_eq!(stored(&gl, rb_gpu(&gl, dst_rb), 4, 4, x as u32, 0), want, "pixel {x}");
        }
        /* RGBA4 and RGB5_A1 the same way, alpha included */
        let (dst4, rb4) = rbo_fbo(GL_RGBA4, 4, 1);
        let (dst51, rb51) = rbo_fbo(GL_RGB5_A1, 4, 1);
        for (fb, rb, bits) in [(dst4, rb4, [4, 4, 4, 4]), (dst51, rb51, [5, 5, 5, 1])] {
            bind(src_fb, fb);
            blit([0, 0, 4, 1], [0, 0, 4, 1], GL_COLOR_BUFFER_BIT, GL_NEAREST);
            for (x, v) in vals.iter().enumerate() {
                let want: Vec<u8> = (0..4).map(|ch| unorm_ref(v[ch] as f64 / 255.0, bits[ch])).collect();
                assert_eq!(stored(&gl, rb_gpu(&gl, rb), 4, 4, x as u32, 0), want, "pixel {x} at {bits:?}");
            }
        }
    }

    fn half(f: f32) -> [u8; 2] {
        crate::gl::texture::float_to_half(f).to_le_bytes()
    }

    /// A half-float source into RGBA8 clamps to [0, 1] and rounds; RGBA8
    /// into RGBA16F widens (v / 255, as a half).
    #[test]
    fn float_and_unorm_convert_both_ways() {
        let gl = TestGl::new(8, 8);
        let (f_fb, f_rb) = rbo_fbo(GL_RGBA16F, 2, 1);
        let (u_fb, u_rb) = rbo_fbo(GL_RGBA8, 2, 1);
        let src = [[2.0f32, -1.0, 0.5, 0.25], [0.0, 1.0, 0.75, 0.1]];
        render(&gl, rb_gpu(&gl, f_rb), 2, 1, 8, |x, _| src[x as usize].iter().flat_map(|&v| half(v)).collect());
        bind(f_fb, u_fb);
        blit([0, 0, 2, 1], [0, 0, 2, 1], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR);
        for (x, v) in src.iter().enumerate() {
            let h = |f: f32| framebuffer::half_to_float(u16::from_le_bytes(half(f))) as f64;
            let want: Vec<u8> = v.iter().map(|&f| unorm_ref(h(f), 8)).collect();
            assert_eq!(stored(&gl, rb_gpu(&gl, u_rb), 2, 4, x as u32, 0), want, "pixel {x}");
        }
        assert_eq!(stored(&gl, rb_gpu(&gl, u_rb), 2, 4, 0, 0), vec![255, 0, 128, 64]);
        /* and back: 255 is 1.0, 0 is 0.0, 128 is 128/255 as a half */
        render(&gl, rb_gpu(&gl, u_rb), 2, 1, 4, |_, _| vec![255, 0, 128, 64]);
        bind(u_fb, f_fb);
        blit([0, 0, 2, 1], [0, 0, 2, 1], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        let want: Vec<u8> = [1.0f32, 0.0, 128.0 / 255.0, 64.0 / 255.0].iter().flat_map(|&v| half(v)).collect();
        assert_eq!(stored(&gl, rb_gpu(&gl, f_rb), 2, 8, 1, 0), want);
    }

    /// The little-endian bytes of a 10/10/10/2 word.
    fn a2(r: u32, g: u32, b: u32, a: u32) -> Vec<u8> {
        (r | g << 10 | b << 20 | a << 30).to_le_bytes().to_vec()
    }

    /// Is GL_RGB10_A2 its own renderbuffer class in this build (the 10/10/10/2
    /// word)? Elsewhere it is RGBA8888 and these cases do not apply.
    fn rgb10a2_class() -> bool {
        renderbuffer_surf_format(GL_RGB10_A2, 0) == GLES_SURF_RGB10_A2
    }

    /// A blit out of and into an RGB10_A2 renderbuffer converts through the
    /// 10/10/10/2 word, not RGBA8 bytes: out is `w / 1023` (alpha `a / 3`)
    /// rounded to the byte, in is `round(v * 1023)` (alpha `round(v * 3)`),
    /// and RGB10_A2 to RGB10_A2 is exact.
    #[test]
    fn rgb10a2_renderbuffer_converts_as_ten_ten_ten_two() {
        let gl = TestGl::new(8, 8);
        if !rgb10a2_class() {
            return;
        }
        let (s_fb, s_rb) = rbo_fbo(GL_RGB10_A2, 2, 1);
        let (u_fb, u_rb) = rbo_fbo(GL_RGBA8, 2, 1);
        let (d_fb, d_rb) = rbo_fbo(GL_RGB10_A2, 2, 1);
        let px = [(1023, 512, 0, 3), (341, 1, 1022, 1)];
        render(&gl, rb_gpu(&gl, s_rb), 2, 1, 4, |x, _| {
            let (r, g, b, a) = px[x as usize];
            a2(r, g, b, a)
        });
        /* out: RGBA8 holds round(v * 255) of the 10-bit (2-bit) fraction */
        bind(s_fb, u_fb);
        blit([0, 0, 2, 1], [0, 0, 2, 1], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR);
        for (x, &(r, g, b, a)) in px.iter().enumerate() {
            let want: Vec<u8> = [r as f64 / 1023.0, g as f64 / 1023.0, b as f64 / 1023.0, a as f64 / 3.0]
                .iter()
                .map(|&f| unorm_ref(f, 8))
                .collect();
            assert_eq!(stored(&gl, rb_gpu(&gl, u_rb), 2, 4, x as u32, 0), want, "to RGBA8, pixel {x}");
        }
        assert_eq!(stored(&gl, rb_gpu(&gl, u_rb), 2, 4, 0, 0), vec![255, 128, 0, 255]);
        /* in: byte v is v / 255 of full scale, kept to 10 (2) bits */
        render(
            &gl,
            rb_gpu(&gl, u_rb),
            2,
            1,
            4,
            |x, _| if x == 0 { vec![255, 128, 0, 255] } else { vec![85, 1, 254, 85] },
        );
        bind(u_fb, d_fb);
        blit([0, 0, 2, 1], [0, 0, 2, 1], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR);
        let q = |v: u32, max: f64| (v as f64 / 255.0 * max + 0.5).floor() as u32;
        let want = |p: [u32; 4]| a2(q(p[0], 1023.0), q(p[1], 1023.0), q(p[2], 1023.0), q(p[3], 3.0));
        assert_eq!(stored(&gl, rb_gpu(&gl, d_rb), 2, 4, 0, 0), want([255, 128, 0, 255]));
        assert_eq!(stored(&gl, rb_gpu(&gl, d_rb), 2, 4, 1, 0), want([85, 1, 254, 85]));
        assert_eq!(stored(&gl, rb_gpu(&gl, d_rb), 2, 4, 0, 0), a2(1023, 514, 0, 3));
        /* RGB10_A2 to RGB10_A2: every word survives */
        let (e_fb, e_rb) = rbo_fbo(GL_RGB10_A2, 2, 1);
        bind(s_fb, e_fb);
        blit([0, 0, 2, 1], [0, 0, 2, 1], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR);
        for (x, &(r, g, b, a)) in px.iter().enumerate() {
            assert_eq!(stored(&gl, rb_gpu(&gl, e_rb), 2, 4, x as u32, 0), a2(r, g, b, a), "round trip, pixel {x}");
        }
    }

    /// LINEAR out of an RGB10_A2 renderbuffer filters the decoded floats:
    /// a 0 / 1023 pair is 0.5 (RGBA8 128), alpha 0 / 3 likewise.
    #[test]
    fn rgb10a2_renderbuffer_filters_linear_after_decode() {
        let gl = TestGl::new(8, 8);
        if !rgb10a2_class() {
            return;
        }
        let (s_fb, s_rb) = rbo_fbo(GL_RGB10_A2, 2, 1);
        let (o_fb, o_rb) = rbo_fbo(GL_RGBA8, 1, 1);
        render(&gl, rb_gpu(&gl, s_rb), 2, 1, 4, |x, _| if x == 0 { a2(0, 0, 1023, 0) } else { a2(1023, 0, 1023, 3) });
        bind(s_fb, o_fb);
        blit([0, 0, 2, 1], [0, 0, 1, 1], GL_COLOR_BUFFER_BIT, GL_LINEAR);
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(stored(&gl, rb_gpu(&gl, o_rb), 1, 4, 0, 0), vec![128, 0, 255, 128]);
    }

    /// An RGB10_A2 texture of `w` x `h` (the class where it exists) at
    /// colour attachment 0 of a fresh framebuffer: (framebuffer, texture).
    fn tex10_fbo(w: i32, h: i32) -> (GLuint, GLuint) {
        let (mut fb, mut tex) = (0, 0);
        // SAFETY: plain GL calls with room for one name each; null pixels
        // only allocate.
        unsafe {
            glGenTextures(1, &mut tex);
            glBindTexture(GL_TEXTURE_2D, tex);
            glTexImage2D(
                GL_TEXTURE_2D,
                0,
                GL_RGB10_A2 as GLint,
                w,
                h,
                0,
                GL_RGBA,
                GL_UNSIGNED_INT_2_10_10_10_REV,
                core::ptr::null(),
            );
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        }
        (fb, tex)
    }

    fn tex_gpu(gl: &TestGl, tex: GLuint) -> u64 {
        gl.ctx().objs_ref().textures[tex as usize].mem.gpu
    }

    /// The class as a texture attachment, both directions: a texture
    /// source decodes through the 10/10/10/2 word as the renderbuffer does,
    /// a texture destination encodes into it, and class to class every word
    /// survives. Before, `attachment_image` had no arm for it: the colour
    /// bit was silently dropped -- no error, nothing copied.
    #[test]
    fn rgb10a2_textures_copy_as_ten_ten_ten_two() {
        let gl = TestGl::new(8, 8);
        if !rgb10a2_class() {
            return;
        }
        let (s_fb, s_tex) = tex10_fbo(2, 1);
        let (d_fb, d_tex) = tex10_fbo(2, 1);
        let (u_fb, u_rb) = rbo_fbo(GL_RGBA8, 2, 1);
        let px = [(1023, 512, 0, 3), (341, 1, 1022, 1)];
        render(&gl, tex_gpu(&gl, s_tex), 2, 1, 4, |x, _| {
            let (r, g, b, a) = px[x as usize];
            a2(r, g, b, a)
        });
        /* out: the texture source decodes as the renderbuffer does */
        bind(s_fb, u_fb);
        blit([0, 0, 2, 1], [0, 0, 2, 1], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR, "a texture source of the class is copied");
        for (x, &(r, g, b, a)) in px.iter().enumerate() {
            let want: Vec<u8> = [r as f64 / 1023.0, g as f64 / 1023.0, b as f64 / 1023.0, a as f64 / 3.0]
                .iter()
                .map(|&f| unorm_ref(f, 8))
                .collect();
            assert_eq!(stored(&gl, rb_gpu(&gl, u_rb), 2, 4, x as u32, 0), want, "texture source, pixel {x}");
        }
        /* in: byte v is v / 255 of full scale, kept to 10 (2) bits */
        render(
            &gl,
            rb_gpu(&gl, u_rb),
            2,
            1,
            4,
            |x, _| if x == 0 { vec![255, 128, 0, 255] } else { vec![85, 1, 254, 85] },
        );
        bind(u_fb, d_fb);
        blit([0, 0, 2, 1], [0, 0, 2, 1], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR, "a texture destination of the class is copied");
        let q = |v: u32, max: f64| (v as f64 / 255.0 * max + 0.5).floor() as u32;
        let want = |p: [u32; 4]| a2(q(p[0], 1023.0), q(p[1], 1023.0), q(p[2], 1023.0), q(p[3], 3.0));
        assert_eq!(stored(&gl, tex_gpu(&gl, d_tex), 2, 4, 0, 0), want([255, 128, 0, 255]));
        assert_eq!(stored(&gl, tex_gpu(&gl, d_tex), 2, 4, 1, 0), want([85, 1, 254, 85]));
        /* class to class: every word survives */
        bind(s_fb, d_fb);
        blit([0, 0, 2, 1], [0, 0, 2, 1], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR);
        for (x, &(r, g, b, a)) in px.iter().enumerate() {
            assert_eq!(stored(&gl, tex_gpu(&gl, d_tex), 2, 4, x as u32, 0), a2(r, g, b, a), "round trip, pixel {x}");
        }
    }

    /// LINEAR with an RGB10_A2 texture source into RGBA8, and from it into
    /// an RGB10_A2 texture destination: the filter runs on the decoded
    /// floats (a 0 / 1023 pair is 0.5, alpha 0 / 3 likewise), then the
    /// destination encodes: 0.5 is word 512 (alpha 2), RGBA8 128.
    #[test]
    fn rgb10a2_texture_filters_linear_after_decode() {
        let gl = TestGl::new(8, 8);
        if !rgb10a2_class() {
            return;
        }
        let (s_fb, s_tex) = tex10_fbo(2, 1);
        let (o_fb, o_rb) = rbo_fbo(GL_RGBA8, 1, 1);
        let (d_fb, d_tex) = tex10_fbo(1, 1);
        render(&gl, tex_gpu(&gl, s_tex), 2, 1, 4, |x, _| if x == 0 { a2(0, 0, 1023, 0) } else { a2(1023, 0, 1023, 3) });
        bind(s_fb, o_fb);
        blit([0, 0, 2, 1], [0, 0, 1, 1], GL_COLOR_BUFFER_BIT, GL_LINEAR);
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(stored(&gl, rb_gpu(&gl, o_rb), 1, 4, 0, 0), vec![128, 0, 255, 128], "texture source");
        bind(s_fb, d_fb);
        blit([0, 0, 2, 1], [0, 0, 1, 1], GL_COLOR_BUFFER_BIT, GL_LINEAR);
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(stored(&gl, tex_gpu(&gl, d_tex), 1, 4, 0, 0), a2(512, 0, 1023, 2), "texture destination");
    }

    /// Where GL_RGB10_A2 has no class of its own (PowerVR, Vivante, the
    /// report-es2 V3D build) a texture of it is RGBA8 storage and a blit
    /// copies its bytes as RGBA8, as before: to an RGBA8 renderbuffer, and
    /// texture to texture, NEAREST and LINEAR.
    #[test]
    #[cfg_attr(
        feature = "gpu-mali",
        ignore = "Mali: mali::backend::SAMPLED_TEXFMTS lists only RGBA32I and RGBA32UI (not RGBA8, RGBA16F or RGB10A2), so this format is GL_INVALID_OPERATION"
    )]
    fn rgb10a2_texture_without_a_class_blits_as_rgba8() {
        let gl = TestGl::new(8, 8);
        if rgb10a2_class() {
            return;
        }
        let (s_fb, s_tex) = tex10_fbo(2, 1);
        let (u_fb, u_rb) = rbo_fbo(GL_RGBA8, 2, 1);
        let (d_fb, d_tex) = tex10_fbo(2, 1);
        let px: [[u8; 4]; 2] = [[255, 128, 0, 255], [85, 1, 254, 85]];
        render(&gl, tex_gpu(&gl, s_tex), 2, 1, 4, |x, _| px[x as usize].to_vec());
        bind(s_fb, u_fb);
        blit([0, 0, 2, 1], [0, 0, 2, 1], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR);
        for (x, v) in px.iter().enumerate() {
            assert_eq!(stored(&gl, rb_gpu(&gl, u_rb), 2, 4, x as u32, 0), v.to_vec(), "to RGBA8, pixel {x}");
        }
        bind(u_fb, d_fb);
        blit([0, 0, 2, 1], [0, 0, 2, 1], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR);
        for (x, v) in px.iter().enumerate() {
            assert_eq!(stored(&gl, tex_gpu(&gl, d_tex), 2, 4, x as u32, 0), v.to_vec(), "from RGBA8, pixel {x}");
        }
        /* LINEAR averages the bytes: (255 + 85) / 2 = 170 */
        let (o_fb, o_rb) = rbo_fbo(GL_RGBA8, 1, 1);
        bind(s_fb, o_fb);
        blit([0, 0, 2, 1], [0, 0, 1, 1], GL_COLOR_BUFFER_BIT, GL_LINEAR);
        assert_eq!(gl.error(), GL_NO_ERROR);
        let got = stored(&gl, rb_gpu(&gl, o_rb), 1, 4, 0, 0);
        assert_eq!(got[0], 170, "{got:?}");
        assert_eq!(got[2], 127, "{got:?}");
    }

    /// The 10/10/10/2 word never takes the pixel engine's B,G,R,A order:
    /// `texture::take_pe_order` (what a draw does before it renders into
    /// a texture, on a back end whose RGBA8888 target is B,G,R,A) converts
    /// RGBA8 texels and flags them, and leaves the class as it is -- its
    /// texels keep decoding and encoding as the word in R,G,B,A. An RGBA8
    /// texture that took the order is read swapped on the very same blit.
    #[test]
    fn an_rgb10a2_texture_never_takes_the_pixel_engine_order() {
        let gl = TestGl::new(8, 8);
        gl.backend_like_gc7000();
        if !rgb10a2_class() {
            return;
        }
        let (s_fb, s_tex) = tex10_fbo(1, 1);
        render(&gl, tex_gpu(&gl, s_tex), 1, 1, 4, |_, _| a2(1023, 0, 0, 3));
        let (d_fb, d_tex) = tex10_fbo(1, 1);
        /* a draw is about to render into each of the two */
        crate::gl::texture::take_pe_order(gl.ctx(), s_tex as usize);
        crate::gl::texture::take_pe_order(gl.ctx(), d_tex as usize);
        let (s, d) = (
            gl.ctx().objs_ref().textures[s_tex as usize].pe_order,
            gl.ctx().objs_ref().textures[d_tex as usize].pe_order,
        );
        assert!(!s && !d, "the class keeps its word order");
        /* an RGBA8 texture that CPU-wrote its texels does take it: its
         * bytes are B,G,R,A once a draw renders into it */
        let (mut a_tex, mut a_fb) = (0, 0);
        let apx = [10u8, 20, 30, 40];
        // SAFETY: plain GL calls; `apx` holds one RGBA texel.
        unsafe {
            glGenTextures(1, &mut a_tex);
            glBindTexture(GL_TEXTURE_2D, a_tex);
            glTexImage2D(
                GL_TEXTURE_2D,
                0,
                GL_RGBA8 as GLint,
                1,
                1,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                apx.as_ptr() as *const c_void,
            );
            glGenFramebuffers(1, &mut a_fb);
            glBindFramebuffer(GL_FRAMEBUFFER, a_fb);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, a_tex, 0);
        }
        crate::gl::texture::take_pe_order(gl.ctx(), a_tex as usize);
        assert!(gl.ctx().objs_ref().textures[a_tex as usize].pe_order, "RGBA8 takes it");
        /* RGBA8 (taken, B,G,R,A) into the class: decoded in the pixel
         * engine's order, encoded to the word */
        bind(a_fb, d_fb);
        blit([0, 0, 1, 1], [0, 0, 1, 1], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR);
        let q = |v: u32, max: f64| (v as f64 / 255.0 * max + 0.5).floor() as u32;
        assert_eq!(
            stored(&gl, tex_gpu(&gl, d_tex), 1, 4, 0, 0),
            a2(q(10, 1023.0), q(20, 1023.0), q(30, 1023.0), q(40, 3.0)),
            "the taken RGBA8 source decodes swapped, the class encodes in order"
        );
        /* the class out: still the word, still R,G,B,A, into an RGBA8
         * destination the pixel engine writes as B,G,R,A */
        let (o_fb, o_rb) = rbo_fbo(GL_RGBA8, 1, 1);
        bind(s_fb, o_fb);
        blit([0, 0, 1, 1], [0, 0, 1, 1], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(stored(&gl, rb_gpu(&gl, o_rb), 1, 4, 0, 0), vec![0, 0, 255, 255], "B,G,R,A storage");
    }

    /// sRGB on either side of a blit (ES 3.0.6 4.3.3; dEQP's
    /// fbo.blit.conversion.*srgb8_alpha8* and repeated_clear.blit srgb):
    /// an sRGB source decodes to linear (byte 188 is 0.5029, written to RGBA8
    /// as 128), an sRGB destination encodes (RGBA8's 128 is 0.502 linear,
    /// stored as 188), alpha a linear byte both ways; sRGB to sRGB keeps
    /// every byte; and a LINEAR 2:1 reduction filters after the decode -- a
    /// black/white pair is 0.5 linear (RGBA8 128), not the 55 of filtering
    /// the encoded bytes first. Every expected byte is the f64 formula's.
    #[test]
    #[cfg(not(feature = "report-es2"))]
    fn srgb_buffers_decode_as_the_source_and_encode_as_the_destination() {
        let gl = TestGl::new(8, 8);
        let dec = |i: u8| -> f64 {
            let c = i as f64 / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let enc = |l: f64| -> u8 {
            let l = l.clamp(0.0, 1.0);
            let s = if l < 0.0031308 { 12.92 * l } else { 1.055 * l.powf(0.41666) - 0.055 };
            (s * 255.0 + 0.5).floor() as u8
        };
        let vals: [[u8; 4]; 4] = [[0, 10, 11, 0], [188, 124, 255, 128], [1, 50, 200, 255], [255, 254, 128, 7]];
        let (s_fb, s_rb) = rbo_fbo(GL_SRGB8_ALPHA8, 4, 1);
        let (u_fb, u_rb) = rbo_fbo(GL_RGBA8, 4, 1);
        let (t_fb, t_rb) = rbo_fbo(GL_SRGB8_ALPHA8, 4, 1);
        render(&gl, rb_gpu(&gl, s_rb), 4, 1, 4, |x, _| vals[x as usize].to_vec());
        /* sRGB into RGBA8: decoded */
        bind(s_fb, u_fb);
        blit([0, 0, 4, 1], [0, 0, 4, 1], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR);
        for (x, v) in vals.iter().enumerate() {
            let want = vec![unorm_ref(dec(v[0]), 8), unorm_ref(dec(v[1]), 8), unorm_ref(dec(v[2]), 8), v[3]];
            assert_eq!(stored(&gl, rb_gpu(&gl, u_rb), 4, 4, x as u32, 0), want, "decoded pixel {x}");
        }
        assert_eq!(stored(&gl, rb_gpu(&gl, u_rb), 4, 4, 1, 0), vec![128, 51, 255, 128], "worked");
        /* sRGB into sRGB: the bytes */
        bind(s_fb, t_fb);
        blit([0, 0, 4, 1], [0, 0, 4, 1], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        for (x, v) in vals.iter().enumerate() {
            assert_eq!(stored(&gl, rb_gpu(&gl, t_rb), 4, 4, x as u32, 0), v.to_vec(), "kept pixel {x}");
        }
        /* RGBA8 into sRGB: encoded */
        render(&gl, rb_gpu(&gl, u_rb), 4, 1, 4, |x, _| vals[x as usize].to_vec());
        bind(u_fb, t_fb);
        blit([0, 0, 4, 1], [0, 0, 4, 1], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        for (x, v) in vals.iter().enumerate() {
            let f = |c: u8| c as f64 / 255.0;
            let want = vec![enc(f(v[0])), enc(f(v[1])), enc(f(v[2])), v[3]];
            assert_eq!(stored(&gl, rb_gpu(&gl, t_rb), 4, 4, x as u32, 0), want, "encoded pixel {x}");
        }
        assert_eq!(stored(&gl, rb_gpu(&gl, t_rb), 4, 4, 3, 0)[2], 188, "worked: RGBA8's 128 is stored as 188");
        /* LINEAR 2:1 from an sRGB black/white pair: decode, then filter */
        let (p_fb, p_rb) = rbo_fbo(GL_SRGB8_ALPHA8, 2, 1);
        let (o_fb, o_rb) = rbo_fbo(GL_RGBA8, 1, 1);
        render(&gl, rb_gpu(&gl, p_rb), 2, 1, 4, |x, _| if x == 0 { vec![0, 0, 0, 255] } else { vec![255; 4] });
        bind(p_fb, o_fb);
        blit([0, 0, 2, 1], [0, 0, 1, 1], GL_COLOR_BUFFER_BIT, GL_LINEAR);
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(stored(&gl, rb_gpu(&gl, o_rb), 1, 4, 0, 0), vec![128, 128, 128, 255]);
        /* an sRGB texture level as the source too */
        let mut tex = 0;
        let (mut tfb, texels) = (0, [188u8, 124, 0, 128]);
        // SAFETY: plain GL calls; `texels` holds one RGBA texel.
        unsafe {
            glGenTextures(1, &mut tex);
            glBindTexture(GL_TEXTURE_2D, tex);
            glTexImage2D(
                GL_TEXTURE_2D,
                0,
                GL_SRGB8_ALPHA8 as GLint,
                1,
                1,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                texels.as_ptr() as *const c_void,
            );
            glGenFramebuffers(1, &mut tfb);
            glBindFramebuffer(GL_FRAMEBUFFER, tfb);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        }
        bind(tfb, o_fb);
        blit([0, 0, 1, 1], [0, 0, 1, 1], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(stored(&gl, rb_gpu(&gl, o_rb), 1, 4, 0, 0), vec![128, 51, 0, 128], "a texture source decodes");
    }

    /// A channel the format lacks reads 0 (alpha 1) on the source whatever
    /// its storage holds there, and is written 0 (alpha 1) on the
    /// destination.
    #[test]
    fn channels_a_format_lacks_read_and_write_zero_and_alpha_one() {
        let gl = TestGl::new(8, 8);
        let (r16_fb, r16_rb) = rbo_fbo(GL_R16F, 1, 1);
        let (rg8_fb, rg8_rb) = rbo_fbo(GL_RG8, 1, 1);
        let (out_fb, out_rb) = rbo_fbo(GL_RGBA8, 1, 1);
        let (r8_fb, r8_rb) = rbo_fbo(GL_R8, 1, 1);
        render(&gl, rb_gpu(&gl, r16_rb), 1, 1, 2, |_, _| half(0.5).to_vec());
        /* the shader wrote B and A too; RG8 has neither */
        render(&gl, rb_gpu(&gl, rg8_rb), 1, 1, 4, |_, _| vec![10, 20, 30, 40]);
        render(&gl, rb_gpu(&gl, out_rb), 1, 1, 4, |_, _| vec![77; 4]);
        bind(r16_fb, out_fb);
        blit([0, 0, 1, 1], [0, 0, 1, 1], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(stored(&gl, rb_gpu(&gl, out_rb), 1, 4, 0, 0), vec![128, 0, 0, 255]);
        bind(rg8_fb, out_fb);
        blit([0, 0, 1, 1], [0, 0, 1, 1], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(stored(&gl, rb_gpu(&gl, out_rb), 1, 4, 0, 0), vec![10, 20, 0, 255]);
        render(&gl, rb_gpu(&gl, out_rb), 1, 1, 4, |_, _| vec![50, 60, 70, 80]);
        bind(out_fb, r8_fb);
        blit([0, 0, 1, 1], [0, 0, 1, 1], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(stored(&gl, rb_gpu(&gl, r8_rb), 1, 4, 0, 0), vec![50, 0, 0, 255]);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /// Integer to integer copies values, saturated to the destination's
    /// width and signedness; the channels the destination lacks are not
    /// stored.
    #[test]
    fn integer_copies_saturate_to_the_destination() {
        let gl = TestGl::new(8, 8);
        let (i32_fb, i32_rb) = rbo_fbo(GL_RGBA32I, 1, 1);
        let (i8_fb, i8_rb) = rbo_fbo(GL_R8I, 1, 1);
        let (i16_fb, i16_rb) = rbo_fbo(GL_RG16I, 1, 1);
        let words: [i32; 4] = [-200, 40000, 5, -1];
        render(&gl, rb_gpu(&gl, i32_rb), 1, 1, 16, |_, _| words.iter().flat_map(|w| w.to_le_bytes()).collect());
        bind(i32_fb, i8_fb);
        blit([0, 0, 1, 1], [0, 0, 1, 1], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(stored(&gl, rb_gpu(&gl, i8_rb), 1, 1, 0, 0), vec![(-128i8) as u8]);
        bind(i32_fb, i16_fb);
        blit([0, 0, 1, 1], [0, 0, 1, 1], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        let want: Vec<u8> = [-200i16, 32767].iter().flat_map(|v| v.to_le_bytes()).collect();
        assert_eq!(stored(&gl, rb_gpu(&gl, i16_rb), 1, 4, 0, 0), want);
        /* unsigned: RGBA16UI into RGBA8UI and RGB10_A2UI */
        let (u16_fb, u16_rb) = rbo_fbo(GL_RGBA16UI, 1, 1);
        let (u8_fb, u8_rb) = rbo_fbo(GL_RGBA8UI, 1, 1);
        let (a2_fb, a2_rb) = rbo_fbo(GL_RGB10_A2UI, 1, 1);
        let v: [u16; 4] = [1028, 7, 255, 9];
        render(&gl, rb_gpu(&gl, u16_rb), 1, 1, 8, |_, _| v.iter().flat_map(|w| w.to_le_bytes()).collect());
        bind(u16_fb, u8_fb);
        blit([0, 0, 1, 1], [0, 0, 1, 1], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(stored(&gl, rb_gpu(&gl, u8_rb), 1, 4, 0, 0), vec![255, 7, 255, 9]);
        bind(u16_fb, a2_fb);
        blit([0, 0, 1, 1], [0, 0, 1, 1], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        let w = 1023 | 7 << 10 | 255 << 20 | 3u32 << 30;
        assert_eq!(stored(&gl, rb_gpu(&gl, a2_rb), 1, 4, 0, 0), w.to_le_bytes().to_vec());
        assert_eq!(gl.error(), GL_NO_ERROR);
    }

    /* ---- validation ---------------------------------------------------- */

    /// ES 3.0.6 4.3.3's errors, in Mesa's order; none of them writes.
    #[test]
    fn the_errors_of_4_3_3() {
        let gl = TestGl::new(8, 8);
        let (f_fb, _) = rbo_fbo(GL_RGBA8, 4, 4);
        let (f2_fb, f2_rb) = rbo_fbo(GL_RGBA8, 4, 4);
        let (u_fb, _) = rbo_fbo(GL_RGBA8UI, 4, 4);
        let (u2_fb, _) = rbo_fbo(GL_RGBA16UI, 4, 4);
        let (i_fb, _) = rbo_fbo(GL_RGBA8I, 4, 4);
        render(&gl, rb_gpu(&gl, f2_rb), 4, 4, 4, |_, _| vec![3; 4]);
        let all = [0, 0, 4, 4];
        let cases: &[(GLuint, GLuint, GLbitfield, GLenum, GLenum, &str)] = &[
            (f_fb, f2_fb, GL_COLOR_BUFFER_BIT, GL_LINEAR_MIPMAP_NEAREST, GL_INVALID_ENUM, "filter"),
            (f_fb, f2_fb, GL_COLOR_BUFFER_BIT | 0x8, GL_NEAREST, GL_INVALID_VALUE, "mask"),
            (f_fb, f2_fb, GL_DEPTH_BUFFER_BIT, GL_LINEAR, GL_INVALID_OPERATION, "LINEAR depth"),
            (f_fb, f2_fb, GL_STENCIL_BUFFER_BIT, GL_LINEAR, GL_INVALID_OPERATION, "LINEAR stencil"),
            (u_fb, f2_fb, GL_COLOR_BUFFER_BIT, GL_NEAREST, GL_INVALID_OPERATION, "uint into fixed"),
            (f_fb, u_fb, GL_COLOR_BUFFER_BIT, GL_NEAREST, GL_INVALID_OPERATION, "fixed into uint"),
            (i_fb, u_fb, GL_COLOR_BUFFER_BIT, GL_NEAREST, GL_INVALID_OPERATION, "int into uint"),
            (u_fb, i_fb, GL_COLOR_BUFFER_BIT, GL_NEAREST, GL_INVALID_OPERATION, "uint into int"),
            (u_fb, u2_fb, GL_COLOR_BUFFER_BIT, GL_LINEAR, GL_INVALID_OPERATION, "LINEAR integer"),
            (f2_fb, f2_fb, GL_COLOR_BUFFER_BIT, GL_NEAREST, GL_INVALID_OPERATION, "identical buffers"),
        ];
        for &(r, d, mask, filter, err, what) in cases {
            bind(r, d);
            blit(all, all, mask, filter);
            assert_eq!(gl.error(), err, "{what}");
        }
        assert_eq!(stored(&gl, rb_gpu(&gl, f2_rb), 4, 4, 0, 0), vec![3; 4], "no error wrote");
        /* what is allowed: uint into a wider uint, LINEAR between fixed formats */
        bind(u_fb, u2_fb);
        blit(all, all, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR);
        bind(f_fb, f2_fb);
        blit(all, [0, 0, 2, 2], GL_COLOR_BUFFER_BIT, GL_LINEAR);
        assert_eq!(gl.error(), GL_NO_ERROR);
        /* an incomplete framebuffer, read or draw, outranks the rest */
        let mut empty = 0;
        // SAFETY: room for one name.
        unsafe { glGenFramebuffers(1, &mut empty) };
        bind(empty, f2_fb);
        blit(all, all, GL_COLOR_BUFFER_BIT, 0);
        assert_eq!(gl.error(), GL_INVALID_FRAMEBUFFER_OPERATION);
        bind(f_fb, empty);
        blit(all, all, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_INVALID_FRAMEBUFFER_OPERATION);
    }

    /// A draw framebuffer with sample buffers is refused; a read one only
    /// resolves between identical rectangles of one format.
    #[test]
    fn sample_buffers_restrict_the_blit() {
        let gl = TestGl::new(8, 8);
        let (ms_fb, ms_rb) = rbo_fbo(GL_RGBA8, 4, 4);
        // SAFETY: plain GL calls; the renderbuffer is bound.
        unsafe {
            glBindRenderbuffer(GL_RENDERBUFFER, ms_rb);
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, 1, GL_RGBA8, 4, 4);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        let (f_fb, _) = rbo_fbo(GL_RGBA8, 4, 4);
        let (f4_fb, _) = rbo_fbo(GL_RGBA4, 4, 4);
        let all = [0, 0, 4, 4];
        bind(f_fb, ms_fb);
        blit(all, all, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "draw framebuffer with sample buffers");
        bind(ms_fb, f_fb);
        blit(all, [1, 0, 5, 4], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "a resolve between other rectangles");
        bind(ms_fb, f4_fb);
        blit(all, all, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "a resolve into another format");
        bind(ms_fb, f_fb);
        blit(all, [4, 0, 0, 4], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "a flipped resolve");
        blit(all, [0, 0, 2, 2], GL_COLOR_BUFFER_BIT, GL_LINEAR);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "a scaled resolve");
        bind(ms_fb, ms_fb);
        blit(all, all, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "multisample into multisample");
        /* the argument errors outrank the multisample ones */
        bind(f_fb, ms_fb);
        blit(all, all, GL_COLOR_BUFFER_BIT, 0);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        blit(all, all, GL_COLOR_BUFFER_BIT | 0x8, GL_NEAREST);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        bind(ms_fb, f_fb);
        blit(all, all, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR, "a resolve");
        /* a mask without the colour bit has no format to mismatch */
        bind(ms_fb, f4_fb);
        blit(all, all, GL_DEPTH_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR, "no depth on either side");
    }

    /// A buffer named in the mask that one side lacks is ignored: colour
    /// with the read buffer GL_NONE, depth with no depth attachment.
    /// Depth/stencil blits between matching buffers are refused until the
    /// back ends can write their depth/stencil (said once); mismatching
    /// formats are the spec's GL_INVALID_OPERATION.
    #[test]
    fn missing_buffers_are_ignored_and_depth_stencil_is_refused() {
        let gl = TestGl::new(8, 8);
        let (src_fb, src_rb) = rbo_fbo(GL_RGBA8, 2, 2);
        let (dst_fb, dst_rb) = rbo_fbo(GL_RGBA8, 2, 2);
        render(&gl, rb_gpu(&gl, src_rb), 2, 2, 4, |_, _| vec![9; 4]);
        render(&gl, rb_gpu(&gl, dst_rb), 2, 2, 4, |_, _| vec![1; 4]);
        // SAFETY: plain GL call on the bound (destination) framebuffer, then the source's.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, src_fb);
            glReadBuffer(GL_NONE);
        }
        bind(src_fb, dst_fb);
        blit([0, 0, 2, 2], [0, 0, 2, 2], GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(stored(&gl, rb_gpu(&gl, dst_rb), 2, 4, 0, 0), vec![1; 4]);
        // SAFETY: as above.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, src_fb);
            glReadBuffer(GL_COLOR_ATTACHMENT0);
        }
        /* matching D24S8 on both sides */
        let ds = |fb: GLuint, format: GLenum| {
            let mut rb = 0;
            // SAFETY: plain GL calls with room for one name.
            unsafe {
                glGenRenderbuffers(1, &mut rb);
                glBindRenderbuffer(GL_RENDERBUFFER, rb);
                glRenderbufferStorage(GL_RENDERBUFFER, format, 2, 2);
                glBindFramebuffer(GL_FRAMEBUFFER, fb);
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rb);
            }
        };
        ds(src_fb, GL_DEPTH24_STENCIL8);
        ds(dst_fb, GL_DEPTH24_STENCIL8);
        gl.logs();
        bind(src_fb, dst_fb);
        for _ in 0..2 {
            blit([0, 0, 2, 2], [0, 0, 2, 2], GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT, GL_NEAREST);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
        }
        for _ in 0..2 {
            blit([0, 0, 2, 2], [0, 0, 2, 2], GL_STENCIL_BUFFER_BIT, GL_NEAREST);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
        }
        let logs = gl.logs();
        assert_eq!(
            logs.iter().filter(|l| l.contains("a depth blit into the window or into a renderbuffer")).count(),
            1
        );
        assert_eq!(logs.iter().filter(|l| l.contains("a stencil blit")).count(), 1, "each cause once");
        assert_eq!(stored(&gl, rb_gpu(&gl, dst_rb), 2, 4, 0, 0), vec![1; 4], "the refused call wrote nothing");
        ds(dst_fb, GL_DEPTH32F_STENCIL8);
        bind(src_fb, dst_fb);
        blit([0, 0, 2, 2], [0, 0, 2, 2], GL_STENCIL_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "stencil with mismatching depth formats");
    }

    /* ---- rectangles ---------------------------------------------------- */

    /// The software model: dst(x, y) = src(floor(map(x + 0.5)), ...) for the
    /// destination pixels of the cut rectangle whose sample point lies in the
    /// cut source, every other pixel `keep`.
    #[allow(clippy::too_many_arguments)]
    fn nearest_model(
        src: &dyn Fn(u32, u32) -> Vec<u8>,
        sw: u32,
        sh: u32,
        s: [i32; 4],
        dw: u32,
        dh: u32,
        d: [i32; 4],
        keep: &[u8],
    ) -> Vec<Vec<u8>> {
        let mut out = vec![keep.to_vec(); (dw * dh) as usize];
        for y in 0..dh as i32 {
            for x in 0..dw as i32 {
                let inside = |v: i32, a: i32, b: i32| v >= a.min(b) && v < a.max(b);
                if !inside(x, d[0], d[2]) || !inside(y, d[1], d[3]) {
                    continue;
                }
                let map = |v: i32, d0: i32, d1: i32, s0: i32, s1: i32| {
                    s0 as f64 + (v as f64 + 0.5 - d0 as f64) * (s1 - s0) as f64 / (d1 - d0) as f64
                };
                let (sx, sy) = (map(x, d[0], d[2], s[0], s[2]), map(y, d[1], d[3], s[1], s[3]));
                let inside_src =
                    |v: f64, a: i32, b: i32, n: u32| v >= a.min(b).max(0) as f64 && v < a.max(b).min(n as i32) as f64;
                if !inside_src(sx, s[0], s[2], sw) || !inside_src(sy, s[1], s[3], sh) {
                    continue;
                }
                out[(y as u32 * dw + x as u32) as usize] = src(sx.floor() as u32, sy.floor() as u32);
            }
        }
        out
    }

    fn check_rect(s: [i32; 4], d: [i32; 4], (sw, sh): (u32, u32), (dw, dh): (u32, u32)) {
        let gl = TestGl::new(8, 8);
        let (src_fb, src_rb) = rbo_fbo(GL_RGBA8, sw as i32, sh as i32);
        let (dst_fb, dst_rb) = rbo_fbo(GL_RGBA8, dw as i32, dh as i32);
        render(&gl, rb_gpu(&gl, src_rb), sw, sh, 4, rgba8);
        let keep = vec![0xEE; 4];
        render(&gl, rb_gpu(&gl, dst_rb), dw, dh, 4, |_, _| keep.clone());
        bind(src_fb, dst_fb);
        blit(s, d, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR);
        let want = nearest_model(&rgba8, sw, sh, s, dw, dh, d, &keep);
        for y in 0..dh {
            for x in 0..dw {
                let got = stored(&gl, rb_gpu(&gl, dst_rb), dw, 4, x, y);
                assert_eq!(got, want[(y * dw + x) as usize], "{s:?} -> {d:?} at ({x},{y})");
            }
        }
    }

    /// Reversed rectangles flip; x and y independently, on either side.
    #[test]
    fn reversed_rectangles_flip() {
        check_rect([4, 0, 0, 4], [0, 0, 4, 4], (4, 4), (4, 4));
        check_rect([0, 4, 4, 0], [0, 0, 4, 4], (4, 4), (4, 4));
        check_rect([0, 0, 4, 4], [4, 4, 0, 0], (4, 4), (4, 4));
        check_rect([4, 4, 0, 0], [4, 4, 0, 0], (4, 4), (4, 4));
    }

    /// NEAREST scaling up (each texel covers 2x2) and down (the texel under
    /// the centre).
    #[test]
    fn nearest_scales_up_and_down() {
        check_rect([0, 0, 2, 2], [0, 0, 4, 4], (2, 2), (4, 4));
        check_rect([0, 0, 4, 4], [1, 1, 3, 3], (4, 4), (4, 4));
        check_rect([1, 0, 3, 4], [0, 0, 8, 2], (4, 4), (8, 2));
    }

    /// Rectangles partly outside: the source is cut to the read buffer and
    /// the destination pixels that map outside it keep their colour; the
    /// destination is cut to the draw buffer; the mapping is that of the
    /// uncut rectangles (proportional), not of the cut ones.
    #[test]
    fn out_of_bounds_rectangles_cut_and_keep_the_scale() {
        check_rect([-2, -2, 6, 6], [0, 0, 8, 8], (4, 4), (8, 8));
        check_rect([-2, -2, 6, 6], [0, 0, 4, 4], (4, 4), (4, 4));
        check_rect([0, 0, 4, 4], [-4, 2, 4, 10], (4, 4), (8, 8));
        check_rect([6, -1, -2, 3], [8, 0, 0, 8], (4, 4), (8, 8));
    }

    /// The scissor box cuts the destination; the colour mask does not apply
    /// (a blit passes only the pixel ownership and scissor tests).
    #[test]
    fn the_scissor_cuts_the_destination() {
        let gl = TestGl::new(8, 8);
        let (src_fb, src_rb) = rbo_fbo(GL_RGBA8, 4, 4);
        let (dst_fb, dst_rb) = rbo_fbo(GL_RGBA8, 4, 4);
        render(&gl, rb_gpu(&gl, src_rb), 4, 4, 4, rgba8);
        render(&gl, rb_gpu(&gl, dst_rb), 4, 4, 4, |_, _| vec![0xEE; 4]);
        bind(src_fb, dst_fb);
        // SAFETY: plain GL calls.
        unsafe {
            glEnable(GL_SCISSOR_TEST);
            glScissor(1, 2, 2, 5);
            crate::gl::state::glColorMask(0, 0, 0, 0);
        }
        blit([0, 0, 4, 4], [0, 0, 4, 4], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR);
        for y in 0..4 {
            for x in 0..4 {
                let inside = (1..3).contains(&x) && (2..4).contains(&y);
                let want = if inside { rgba8(x, y) } else { vec![0xEE; 4] };
                assert_eq!(stored(&gl, rb_gpu(&gl, dst_rb), 4, 4, x, y), want, "({x},{y})");
            }
        }
    }

    /// LINEAR filters with texel centres at i + 0.5 and clamp-to-edge inside
    /// the cut source, only where the sizes differ: a 2-texel ramp doubled
    /// reads 0, 1/4, 3/4, 1 of the way; a same-size flip stays NEAREST.
    #[test]
    fn linear_filters_where_the_sizes_differ() {
        let gl = TestGl::new(8, 8);
        let (src_fb, src_rb) = rbo_fbo(GL_RGBA8, 2, 1);
        let (dst_fb, dst_rb) = rbo_fbo(GL_RGBA8, 4, 1);
        render(&gl, rb_gpu(&gl, src_rb), 2, 1, 4, |x, _| vec![if x == 0 { 0 } else { 200 }, 0, 0, 255]);
        bind(src_fb, dst_fb);
        blit([0, 0, 2, 1], [0, 0, 4, 1], GL_COLOR_BUFFER_BIT, GL_LINEAR);
        assert_eq!(gl.error(), GL_NO_ERROR);
        let want = [0.0, 0.25, 0.75, 1.0].map(|t: f64| unorm_ref(t * 200.0 / 255.0, 8));
        for (x, w) in want.iter().enumerate() {
            assert_eq!(stored(&gl, rb_gpu(&gl, dst_rb), 4, 4, x as u32, 0)[0], *w, "pixel {x}");
        }
        blit([2, 0, 0, 1], [0, 0, 2, 1], GL_COLOR_BUFFER_BIT, GL_LINEAR);
        assert_eq!(stored(&gl, rb_gpu(&gl, dst_rb), 4, 4, 0, 0)[0], 200);
        assert_eq!(stored(&gl, rb_gpu(&gl, dst_rb), 4, 4, 1, 0)[0], 0);
    }

    /* ---- the default framebuffer, draw buffers, textures ---------------- */

    /// The window surface is stored top-down: GL row y is its row h-1-y, as
    /// source and as destination.
    #[test]
    fn the_default_framebuffer_is_flipped_in_memory() {
        let gl = TestGl::new(4, 4);
        let (fb, rb) = rbo_fbo(GL_RGBA8, 4, 4);
        render(&gl, rb_gpu(&gl, rb), 4, 4, 4, rgba8);
        bind(fb, 0);
        blit([0, 0, 4, 4], [0, 0, 4, 4], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR);
        let surf = gl.ctx().default_surface.gpu;
        for y in 0..4 {
            assert_eq!(stored(&gl, surf, 4, 4, 1, 3 - y), rgba8(1, y), "GL row {y}");
        }
        /* and back into a cleared FBO */
        render(&gl, rb_gpu(&gl, rb), 4, 4, 4, |_, _| vec![0; 4]);
        bind(0, fb);
        blit([0, 0, 4, 4], [0, 0, 4, 4], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(stored(&gl, rb_gpu(&gl, rb), 4, 4, 2, 1), rgba8(2, 1));
    }

    /// Every draw buffer is written; one that is GL_NONE is not.
    #[test]
    fn every_draw_buffer_is_written() {
        let gl = TestGl::new(8, 8);
        let (src_fb, src_rb) = rbo_fbo(GL_RGBA8, 2, 2);
        render(&gl, rb_gpu(&gl, src_rb), 2, 2, 4, rgba8);
        let (dst_fb, rb0) = rbo_fbo(GL_RGBA8, 2, 2);
        let mut rbs = [0; 2];
        // SAFETY: plain GL calls with room for the names.
        unsafe {
            glGenRenderbuffers(2, rbs.as_mut_ptr());
            for (i, &rb) in rbs.iter().enumerate() {
                glBindRenderbuffer(GL_RENDERBUFFER, rb);
                glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA16F, 2, 2);
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1 + i as GLenum, GL_RENDERBUFFER, rb);
            }
            let bufs = [GL_COLOR_ATTACHMENT0, GL_NONE, GL_COLOR_ATTACHMENT2];
            glDrawBuffers(3, bufs.as_ptr());
        }
        for &rb in &rbs {
            render(&gl, rb_gpu(&gl, rb), 2, 2, 8, |_, _| vec![0x11; 8]);
        }
        bind(src_fb, dst_fb);
        blit([0, 0, 2, 2], [0, 0, 2, 2], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(stored(&gl, rb_gpu(&gl, rb0), 2, 4, 1, 1), rgba8(1, 1));
        assert_eq!(stored(&gl, rb_gpu(&gl, rbs[0]), 2, 8, 1, 1), vec![0x11; 8], "GL_NONE");
        let want: Vec<u8> = rgba8(1, 1).iter().flat_map(|&c| half(c as f32 / 255.0)).collect();
        assert_eq!(stored(&gl, rb_gpu(&gl, rbs[1]), 2, 8, 1, 1), want);
    }

    /// A texture destination takes a new texel stamp (a backend copy of it
    /// is made again) and counts its level as written.
    #[test]
    fn a_texture_destination_is_restamped() {
        let gl = TestGl::new(8, 8);
        let (src_fb, src_rb) = rbo_fbo(GL_RGBA8, 4, 4);
        render(&gl, rb_gpu(&gl, src_rb), 4, 4, 4, rgba8);
        let (mut tex, mut fb) = (0, 0);
        // SAFETY: plain GL calls; null pixels only allocate.
        unsafe {
            glGenTextures(1, &mut tex);
            glBindTexture(GL_TEXTURE_2D, tex);
            glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8 as GLint, 4, 4, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        }
        let before = gl.ctx().objs_ref().textures[tex as usize].content_gen;
        bind(src_fb, fb);
        blit([0, 0, 4, 4], [0, 0, 4, 4], GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_NO_ERROR);
        let t = &gl.ctx().objs_ref().textures[tex as usize];
        assert_ne!(t.content_gen, before);
        assert!(t.levels_written >= 1);
        assert_eq!(stored(&gl, t.mem.gpu, 4, 4, 3, 2), rgba8(3, 2));
        /* the RGB10_A2 class likewise: its destination takes a new stamp,
         * counts the level as written, and holds the encoded word */
        if rgb10a2_class() {
            let (d_fb, d_tex) = tex10_fbo(4, 4);
            let before = gl.ctx().objs_ref().textures[d_tex as usize].content_gen;
            bind(src_fb, d_fb);
            blit([0, 0, 4, 4], [0, 0, 4, 4], GL_COLOR_BUFFER_BIT, GL_NEAREST);
            assert_eq!(gl.error(), GL_NO_ERROR);
            let d = &gl.ctx().objs_ref().textures[d_tex as usize];
            assert_ne!(d.content_gen, before, "the class restamps too");
            assert!(d.levels_written >= 1);
            let p = rgba8(3, 2);
            let q = |v: u32, max: f64| (v as f64 / 255.0 * max + 0.5).floor() as u32;
            let gpu = d.mem.gpu;
            assert_eq!(
                stored(&gl, gpu, 4, 4, 3, 2),
                a2(q(p[0] as u32, 1023.0), q(p[1] as u32, 1023.0), q(p[2] as u32, 1023.0), q(p[3] as u32, 3.0))
            );
        }
    }
}

/* The ES 2.0 report beside the module above, whose `rgb10a2` tests compile
 * only for the ES 3.0 build: a GL_RGB10_A2 renderbuffer storage is refused,
 * the 10/10/10/2 word type is not a type this surface takes, and
 * glBlitFramebuffer is GL_INVALID_OPERATION whatever the attachments are
 * (`framebuffer::tests::blit_framebuffer_is_es3_only`). These refusals are
 * the shared GL core's, so every back end's report-es2 build answers them
 * the same way. */
#[cfg(all(test, feature = "report-es2"))]
mod es2_tests {
    //! The rgb10a2 names as the ES 2.0 build answers them: storage and
    //! upload-type refusals on the way in, and the blit refused between
    //! attachments this build does have. The name itself is refused here
    //! whichever pair it arrives with — renderbuffer storage GL_INVALID_ENUM
    //! (the first test below), the texture GL_INVALID_VALUE with ES 2.0's own
    //! pair and GL_INVALID_ENUM with the word type — and the texture half is
    //! pinned by `tests/es3_rgb10a2_fallback.rs::rgb10a2_fallback_es2_*`
    //! (a31226e8). The RGBA8 fallback belongs to the ES 3.0 builds without
    //! the class (PowerVR, GC7000), pinned by that file's other arm; under
    //! the ES 2.0 report there is no fallback to pin.
    use super::*;
    use crate::gl::framebuffer::{
        glBindFramebuffer, glBindRenderbuffer, glBlitFramebuffer, glFramebufferRenderbuffer, glGenFramebuffers,
        glGenRenderbuffers, glRenderbufferStorage,
    };
    use crate::gl::texture::{glBindTexture, glGenTextures, glTexImage2D};
    use crate::testutil::TestGl;

    /// A framebuffer with a `format` renderbuffer of `w` x `h` at colour
    /// attachment 0, bound to GL_FRAMEBUFFER: (framebuffer, renderbuffer).
    fn rbo_fbo(format: GLenum, w: i32, h: i32) -> (GLuint, GLuint) {
        let (mut fb, mut rb) = (0, 0);
        // SAFETY: plain GL calls with room for one name each.
        unsafe {
            glGenFramebuffers(1, &mut fb);
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, format, w, h);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        }
        (fb, rb)
    }

    fn rb_gpu(gl: &TestGl, rb: GLuint) -> u64 {
        gl.ctx().objs_ref().renderbuffers[rb as usize].mem.gpu
    }

    /// No renderbuffer storage of GL_RGB10_A2: this build's advertised
    /// renderbuffer formats are ES 2.0's and the OES/EXT names
    /// (`renderbuffer_format_advertised`), and the name is neither.
    #[test]
    fn rgb10a2_renderbuffer_storage_is_refused() {
        let gl = TestGl::new(8, 8);
        let mut rb = 0;
        // SAFETY: plain GL calls with room for one name.
        unsafe {
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_RGB10_A2, 4, 4);
        }
        assert_eq!(gl.error(), GL_INVALID_ENUM);
    }

    /// A texture of the name uploaded with the word type is refused on the
    /// type: GL_UNSIGNED_INT_2_10_10_10_REV is not a type this surface takes
    /// (`es3_only_pixel_type`), GL_INVALID_ENUM in every unpacking call.
    #[test]
    fn rgb10a2_texture_is_refused() {
        let gl = TestGl::new(8, 8);
        let mut tex = 0;
        // SAFETY: plain GL calls; null pixels only allocate.
        unsafe {
            glGenTextures(1, &mut tex);
            glBindTexture(GL_TEXTURE_2D, tex);
            glTexImage2D(
                GL_TEXTURE_2D,
                0,
                GL_RGB10_A2 as GLint,
                2,
                1,
                0,
                GL_RGBA,
                GL_UNSIGNED_INT_2_10_10_10_REV,
                core::ptr::null(),
            );
        }
        assert_eq!(gl.error(), GL_INVALID_ENUM);
    }

    /// glBlitFramebuffer is refused with the attachments this build does
    /// have — an RGBA8 renderbuffer pair (GL_OES_rgb8_rgba8 is advertised,
    /// the storage above answers GL_NO_ERROR) — before either attachment is
    /// read, and the destination keeps the bytes it was given.
    #[test]
    fn rgb10a2_blit_between_rgba8_attachments_is_refused_untouched() {
        let gl = TestGl::new(8, 8);
        let (_, s_rb) = rbo_fbo(GL_RGBA8, 2, 1);
        let (_, d_rb) = rbo_fbo(GL_RGBA8, 2, 1);
        assert_eq!(gl.error(), GL_NO_ERROR);
        let pattern = [1u8, 2, 3, 4, 5, 6, 7, 8];
        gl.gpu_render(rb_gpu(&gl, s_rb), &[9u8; 8]);
        gl.gpu_render(rb_gpu(&gl, d_rb), &pattern);
        // SAFETY: plain GL calls.
        unsafe {
            glBlitFramebuffer(0, 0, 2, 1, 0, 0, 2, 1, GL_COLOR_BUFFER_BIT, GL_NEAREST);
            assert_eq!(gl.error(), GL_INVALID_OPERATION);
        }
        assert_eq!(gl.gpu_bytes(rb_gpu(&gl, d_rb), 8), pattern.to_vec());
        assert!(gl.draws().is_empty());
    }
}
