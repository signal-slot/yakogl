// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): a colour glBlitFramebuffer out of a 4x renderbuffer
//! that the resolve engine can do is written straight into its destination
//! (issue #24; `gl::blit` `resolve_direct`, `gl::hooks::resolve_direct`,
//! `vivante::ms_colour::direct_window`). Every other blit still averages into
//! a temporary that the GL core copies from.
//!
//! The engine writes its whole window: the blit's rectangle with its origin
//! moved back to a multiple of 32 pixels and its far edges moved out to 16 x 4
//! pixels. A blit goes straight only when that window holds no pixel of the
//! destination but the rectangle's: the rectangle starts on 32 on both axes
//! and each far edge is on the engine's step or is the destination level's own
//! edge, where the excess lands in the level's padding. Each case says which
//! window it expects, in numbers worked out here, and checks:
//!
//! * which path ran: the one averaging job's destination is the image's own
//!   storage at the window's first tile, or a temporary that is freed;
//! * the destination's whole allocation, filled with a guard byte first: the
//!   rectangle's pixels, and not a byte else but the padding inside the window
//!   of a blit written straight;
//! * the pixels glReadPixels gives.
//!
//! The stand-in OSAL and the model of the pixel and resolve engines are those
//! of `tests/common/gc_msaa_model.rs`. The model writes garbage into the
//! padding of the samples, which must reach no pixel. Whether the hardware
//! averages into a TILED destination as Mesa's words say, and from an origin
//! that is a multiple of 32 but not of 64, is a board fact no host test shows.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test gc_ms_resolve_direct
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online,msaa-fbo

#![cfg(all(
    feature = "host-test",
    feature = "gpu-vivante",
    feature = "shaderc-online",
    feature = "msaa-fbo",
    not(feature = "report-es2")
))]
#![allow(dead_code)]

use core::ffi::c_void;
use yakogl::backend::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3::{glBeginQuery, glEndQuery, glGenQueries, glGetQueryObjectuiv};
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::vivante::layout::{self, Layout};
use yakogl::vivante::ms_colour;
use yakogl::vivante::owned;
use yakogl::vivante::regs::*;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;
#[path = "common/gc_msaa_gl.rs"]
mod gc_msaa_gl;
use gc_msaa_gl::*;

/* ---- the source -------------------------------------------------------------- */

/// The colour of source pixel (x, y), as GL R,G,B,A: different for any two
/// pixels less than 200 apart on both axes, no channel near [`SENTINEL`]'s
/// neighbours by chance of the pattern alone.
fn colour(x: u32, y: u32) -> [u8; 4] {
    [x % 200, y % 200, (x * 31 + y * 17) % 200, (x * 7 + y * 53) % 200].map(|v| (v + 20) as u8)
}

/// The bytes of a pixel as the pixel engine stores them (B,G,R,A).
fn stored([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    [b, g, r, a]
}

/// Draw the whole-target quad of the bound `w` x `h` framebuffer and finish.
fn draw_whole(w: u32, h: u32) {
    let quad = [-1.0f32, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];
    colour_program(RED);
    // SAFETY: plain GL calls; `quad` outlives the finish.
    unsafe {
        glViewport(0, 0, w as GLsizei, h as GLsizei);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, quad.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
}

/// A 4x framebuffer of `w` x `h` pixels.
struct Src {
    fb: GLuint,
    rb: GLuint,
    w: u32,
    h: u32,
}

/// A 4x `format` renderbuffer of `w` x `h` pixels on a framebuffer, not drawn.
fn source_undrawn(w: u32, h: u32, format: GLenum) -> Src {
    with_platform(|p| {
        p.extent = Some((w, h));
        p.pad_garbage = Some(GARBAGE8);
    });
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: plain GL calls on names this test makes.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, format, w as GLsizei, h as GLsizei);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{w}x{h} {format:#x}");
    }
    assert_eq!(err(), GL_NO_ERROR, "{w}x{h} {format:#x}");
    assert_eq!(rb_samples(rb), 4, "{format:#x} keeps four samples");
    Src { fb, rb, w, h }
}

/// [`source_undrawn`], drawn: every sample of pixel (x, y) is [`colour`], so
/// the average is the colour whatever the rounding.
fn source_of(w: u32, h: u32, format: GLenum) -> Src {
    let s = source_undrawn(w, h, format);
    expect_layers([Layer::Paint(Box::new(|sx, sy| Some(colour(sx / 2, sy / 2))))]);
    draw_whole(w, h);
    with_platform(|p| {
        assert!(p.model_errors.is_empty(), "the GPU model: {:?}", p.model_errors);
        assert!(p.layers.is_empty(), "the 4x draw was not made");
    });
    s
}

fn source(w: u32, h: u32) -> Src {
    source_of(w, h, GL_RGBA8)
}

/* ---- the destinations -------------------------------------------------------- */

/// A single-sampled image on a framebuffer, and where it lies.
#[derive(Clone, Copy, Debug)]
struct Dst {
    fb: GLuint,
    /// The allocation that holds the image's storage.
    base: u64,
    len: usize,
    /// Bytes from the allocation's start to the image's first tile.
    at: usize,
    /// Bytes of one padded row of the image's 4x4 tiles.
    stride: u32,
    /// The level's own size.
    w: u32,
    h: u32,
}

/// The allocation holding `gpu`: its base and length.
fn allocation_of(gpu: u64) -> (u64, usize) {
    with_platform(|p| {
        let (&base, a) = p.allocs.range(..=gpu).next_back().expect("an address in no allocation");
        assert!(gpu < base + (a.len() * 8) as u64, "an address in no allocation");
        (base, a.len() * 8)
    })
}

fn snapshot(d: &Dst) -> Vec<u8> {
    with_platform(|p| bytes(p, d.base, d.len).to_vec())
}

/// Every byte of the destination's allocation is [`SENTINEL`] from here on.
fn fill(d: &Dst) {
    with_platform(|p| bytes(p, d.base, d.len).fill(SENTINEL));
}

fn rb_mem(rb: GLuint) -> yakogl::osal::OsalGpuMem {
    use yakogl::gl::context;
    use yakogl::gl::names::{self, Kind};
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Renderbuffer, rb).expect("a renderbuffer name");
    c.renderbuffer_object(slot).expect("a renderbuffer").mem
}

fn tex_mem(tex: GLuint) -> yakogl::osal::OsalGpuMem {
    use yakogl::gl::context;
    use yakogl::gl::names::{self, Kind};
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Texture, tex).expect("a texture name");
    c.texture_object(slot).expect("a texture").mem
}

/// A single-sampled `format` renderbuffer of `w` x `h` pixels on a new
/// framebuffer, left bound: one owned 4x4 TILED level.
fn rb_dst_of(w: u32, h: u32, format: GLenum) -> (Dst, GLuint) {
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: plain GL calls on names this test makes.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, format, w as GLsizei, h as GLsizei);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{w}x{h} {format:#x}");
    }
    assert_eq!(err(), GL_NO_ERROR, "{w}x{h} {format:#x}");
    let l = owned::layout_of(GLES_TEXTYPE_2D, GLES_TEXFMT_RGBA8, w, h, 1, 1).expect("an owned layout");
    let gpu = rb_mem(rb).gpu;
    let (base, len) = allocation_of(gpu);
    assert!(gpu - base + u64::from(l.bytes) <= len as u64, "{w}x{h} {format:#x}: owned TILED storage");
    (Dst { fb, base, len, at: (gpu - base) as usize, stride: l.level[0].pitch, w, h }, rb)
}

fn rb_dst(w: u32, h: u32) -> Dst {
    rb_dst_of(w, h, GL_RGBA8).0
}

/// Which image of a texture is the destination.
#[derive(Clone, Copy, Debug)]
enum Sub {
    /// Level 1 of a 2D texture twice the size.
    Level1,
    /// Face -Z of a cube map (a square).
    CubeFace,
    /// Layer 2 of a 2D array of 4.
    ArrayLayer,
    /// Slice 1 of a 3D texture 4 deep.
    Slice,
}

/// An RGBA8 texture whose image `sub` is `w` x `h`, that image on a new
/// framebuffer, left bound. `texels` fills the image (as GL R,G,B,A) through
/// glTexSubImage, as an application's upload; `None` leaves the storage as
/// glTexStorage made it.
fn tex_dst(sub: Sub, w: u32, h: u32, texels: Option<&dyn Fn(u32, u32) -> [u8; 4]>) -> (Dst, GLuint) {
    let (mut fb, mut tex) = (0, 0);
    let (gw, gh) = (w as GLsizei, h as GLsizei);
    let (target, type_, level, layer, layers, levels, size) = match sub {
        Sub::Level1 => (GL_TEXTURE_2D, GLES_TEXTYPE_2D, 1u8, 0u32, 1u32, 2u8, (2 * w, 2 * h)),
        Sub::CubeFace => (GL_TEXTURE_CUBE_MAP, GLES_TEXTYPE_CUBE, 0, 5, 6, 1, (w, h)),
        Sub::ArrayLayer => (GL_TEXTURE_2D_ARRAY, GLES_TEXTYPE_2D_ARRAY, 0, 2, 4, 1, (w, h)),
        Sub::Slice => (GL_TEXTURE_3D, GLES_TEXTYPE_3D, 0, 1, 4, 1, (w, h)),
    };
    let data: Option<Vec<u8>> = texels.map(|f| (0..h).flat_map(|y| (0..w).flat_map(move |x| f(x, y))).collect());
    // SAFETY: plain GL calls on names this test makes; `data` holds w x h RGBA8.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(target, tex);
        let (sw, sh) = (size.0 as GLsizei, size.1 as GLsizei);
        match sub {
            Sub::Level1 | Sub::CubeFace => glTexStorage2D(target, GLsizei::from(levels), GL_RGBA8, sw, sh),
            _ => glTexStorage3D(target, 1, GL_RGBA8, sw, sh, layers as GLsizei),
        }
        if let Some(d) = &data {
            let p = d.as_ptr() as *const c_void;
            let (lv, z) = (GLint::from(level), layer as GLint);
            match sub {
                Sub::Level1 => glTexSubImage2D(target, lv, 0, 0, gw, gh, GL_RGBA, GL_UNSIGNED_BYTE, p),
                Sub::CubeFace => {
                    let face = GL_TEXTURE_CUBE_MAP_POSITIVE_X + layer;
                    glTexSubImage2D(face, lv, 0, 0, gw, gh, GL_RGBA, GL_UNSIGNED_BYTE, p)
                }
                _ => glTexSubImage3D(target, lv, 0, 0, z, gw, gh, 1, GL_RGBA, GL_UNSIGNED_BYTE, p),
            }
        }
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        match sub {
            Sub::Level1 => glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, target, tex, 1),
            Sub::CubeFace => glFramebufferTexture2D(
                GL_FRAMEBUFFER,
                GL_COLOR_ATTACHMENT0,
                GL_TEXTURE_CUBE_MAP_POSITIVE_X + layer,
                tex,
                0,
            ),
            _ => glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, tex, 0, layer as GLint),
        }
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{sub:?}");
    }
    assert_eq!(err(), GL_NO_ERROR, "{sub:?}");
    let l = owned::layout_of(type_, GLES_TEXFMT_RGBA8, size.0, size.1, layers, levels).expect("an owned layout");
    let lv = l.level[usize::from(level)];
    assert_eq!((lv.width, lv.height), (w, h), "{sub:?}: the image's size");
    let gpu = tex_mem(tex).gpu;
    let (base, len) = allocation_of(gpu);
    assert!(gpu - base + u64::from(l.bytes) <= len as u64, "{sub:?}: owned TILED storage");
    let at = (gpu - base) as usize + l.layer_offset(level, layer);
    (Dst { fb, base, len, at, stride: lv.pitch, w, h }, tex)
}

/* ---- the blit and what it left ------------------------------------------------ */

/// A rectangle as (x0, y0, x1, y1).
type Corners = (u32, u32, u32, u32);

/// glBlitFramebuffer of `rect` (the same on both sides) from `src` into the
/// framebuffer `dst`; the GL error.
fn blit(src: &Src, dst: GLuint, (x0, y0, x1, y1): Corners, mask: GLbitfield) -> GLenum {
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, src.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
    }
    clear_errors();
    let (x0, y0, x1, y1) = (x0 as GLint, y0 as GLint, x1 as GLint, y1 as GLint);
    // SAFETY: a plain GL call.
    unsafe { glBlitFramebuffer(x0, y0, x1, y1, x0, y0, x1, y1, mask, GL_NEAREST) };
    err()
}

/// Which way one averaging job went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Path {
    /// Into the image, at this window (x, y, w, h), in pixels.
    Straight(Corners),
    /// Into a temporary, freed since.
    Temporary,
}

/// The averaging jobs of the streams kicked since `mark` that `dst` accounts
/// for, each with its path: a job whose destination is inside the image's
/// allocation must start at a tile the image's layout has, with the image's
/// stride, and is [`Path::Straight`] with the window its words give; any
/// other job must write a block that is freed.
fn paths(mark: usize, src: &Src, dst: &Dst, what: &str) -> Vec<Path> {
    let l = ms_colour::layout_of(src.w, src.h, GLES_SURF_RGBA8888).expect("a layout of samples");
    let own = rb_mem(src.rb).gpu;
    resolve_words(mark)
        .into_iter()
        .map(|(from, to, sstride, dstride, win)| {
            let (from, to) = (u64::from(from), u64::from(to));
            assert!((own..own + u64::from(l.bytes)).contains(&from), "{what}: the engine reads the samples");
            assert_eq!((sstride & 0x00ff_ffff) >> 2, l.pitch, "{what}: at the samples' stride");
            let (ww, wh) = ((win & 0xffff) / 2, (win >> 16) / 2);
            if !(dst.base..dst.base + dst.len as u64).contains(&to) {
                assert!(!allocation_live(to), "{what}: the temporary is freed");
                assert_eq!(dstride, ww * 4, "{what}: the temporary's rows are the window's");
                return Path::Temporary;
            }
            assert_eq!(dstride, dst.stride << 2, "{what}: the image's TILED rows, times four");
            /* the tile the job starts at: find it among the image's own */
            let off = (to - dst.base) as usize - dst.at;
            let tiles = (0..dst.h.div_ceil(4)).flat_map(|ty| (0..dst.stride / 16).map(move |tx| (tx, ty)));
            let (tx, ty) = tiles
                .into_iter()
                .find(|&(tx, ty)| layout::offset(Layout::Tiled, tx * 4, ty * 4, 4, dst.stride) == off)
                .unwrap_or_else(|| panic!("{what}: the job starts at no tile of the image ({off} bytes in)"));
            /* the samples it reads start at the same pixel's super-tile */
            let corner = layout::offset(Layout::SuperTiled, tx * 8, ty * 8, 4, l.pitch) as u64;
            assert_eq!(from, own + corner, "{what}: source and destination start at the same pixel");
            Path::Straight((tx * 4, ty * 4, ww, wh))
        })
        .collect()
}

/// What `dst` must hold after a blit out of a [`source`]: [`colour`] in the
/// pixels of `written`, [`SENTINEL`] everywhere else (the whole allocation),
/// but for the padding inside `window`, which is the engine's; and the same
/// through glReadPixels.
fn check_image(dst: &Dst, written: Corners, window: Option<Corners>, what: &str) {
    let (x0, y0, x1, y1) = written;
    let inside = |x: u32, y: u32| (x0..x1).contains(&x) && (y0..y1).contains(&y);
    let window = window.map(|(x, y, w, h)| ms_colour::Rect { x, y, w, h });
    let wrong =
        wrong_bytes_outside(&snapshot(dst), dst.at, (Layout::Tiled, dst.stride), (dst.w, dst.h), window, |x, y| {
            inside(x, y).then(|| stored(colour(x, y)))
        });
    assert!(wrong.is_empty(), "{what}: (offset, pixel, got, want) {wrong:?}");
    let px = read_all(dst);
    for y in 0..dst.h {
        for x in 0..dst.w {
            let want = if inside(x, y) { colour(x, y) } else { [SENTINEL; 4] };
            let got = px[(y * dst.w + x) as usize];
            assert_eq!(got, want, "{what}: pixel ({x}, {y})");
        }
    }
}

/// Every pixel of `dst` through glReadPixels, row `y` at `[y * w ..]`.
fn read_all(dst: &Dst) -> Vec<[u8; 4]> {
    let mut v = vec![0xeeu8; (dst.w * dst.h * 4) as usize];
    // SAFETY: room for the whole image.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, dst.fb);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
        glReadPixels(
            0,
            0,
            dst.w as GLsizei,
            dst.h as GLsizei,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            v.as_mut_ptr() as *mut c_void,
        );
    }
    assert_eq!(err(), GL_NO_ERROR);
    v.chunks(4).map(|c| [c[0], c[1], c[2], c[3]]).collect()
}

/// Blit `rect` of `src` into `dst`, whose allocation holds [`SENTINEL`], and
/// check the path (`window`: straight at that window; `None`: the temporary),
/// the allocation and the pixels. `written` is what the blit must write.
fn blit_case(src: &Src, dst: &Dst, rect: Corners, written: Corners, window: Option<Corners>, what: &str) {
    fill(dst);
    let mark = kicked();
    assert_eq!(blit(src, dst.fb, rect, GL_COLOR_BUFFER_BIT), GL_NO_ERROR, "{what}");
    let want = window.map_or(Path::Temporary, Path::Straight);
    assert_eq!(paths(mark, src, dst, what), [want], "{what}: one averaging job, that way");
    check_image(dst, written, window, what);
}

/// A `w` x `h` source blitted whole into a renderbuffer of its size: the
/// engine's window is the image padded to 16 x 4 pixels.
fn whole_image(w: u32, h: u32) {
    on_gc7000(|| {
        let src = source(w, h);
        let dst = rb_dst(w, h);
        let window = (0, 0, w.next_multiple_of(16), h.next_multiple_of(4));
        blit_case(&src, &dst, (0, 0, w, h), (0, 0, w, h), Some(window), &format!("{w}x{h}"));
    });
}

/* ---- whole images ------------------------------------------------------------ */

#[test]
fn a_whole_64x64_image_goes_straight() {
    whole_image(64, 64);
}

#[test]
fn a_whole_119x131_image_goes_straight_and_its_excess_lands_in_padding() {
    whole_image(119, 131);
}

#[test]
fn a_whole_40x40_image_goes_straight() {
    whole_image(40, 40);
}

#[test]
fn a_whole_17x5_image_goes_straight() {
    whole_image(17, 5);
}

#[test]
fn a_whole_1x1_image_goes_straight() {
    whole_image(1, 1);
}

/* ---- rectangles --------------------------------------------------------------- */

/// The engine overwrites its whole window: the rectangle (37, 41) 20 x 9
/// would write (32, 32) 32 x 20, so it goes through a temporary of that
/// window and only its own pixels change. (32, 32) 32 x 20 is its own window
/// and is written straight.
#[test]
fn a_rectangle_off_the_engines_origin_takes_the_temporary_and_its_window_goes_straight() {
    on_gc7000(|| {
        let src = source(64, 64);
        let dst = rb_dst(64, 64);
        let mark = kicked();
        blit_case(&src, &dst, (37, 41, 57, 50), (37, 41, 57, 50), None, "(37,41) 20x9");
        let rs = resolve_words(mark);
        assert_eq!(rs[0].4, (2 * 20) << 16 | (2 * 32), "the engine's window of (37,41) 20x9: 32x20 pixels, in samples");
        blit_case(&src, &dst, (32, 32, 64, 52), (32, 32, 64, 52), Some((32, 32, 32, 20)), "(32,32) 32x20");
    });
}

/// An origin that is a multiple of 32 on one axis only is no window's.
#[test]
fn an_origin_on_32_on_one_axis_only_takes_the_temporary() {
    on_gc7000(|| {
        let src = source(64, 64);
        let dst = rb_dst(64, 64);
        blit_case(&src, &dst, (32, 16, 64, 64), (32, 16, 64, 64), None, "x on 32, y on 16");
        blit_case(&src, &dst, (16, 32, 64, 64), (16, 32, 64, 64), None, "x on 16, y on 32");
        blit_case(&src, &dst, (0, 32, 64, 64), (0, 32, 64, 64), Some((0, 32, 64, 32)), "both on 32");
    });
}

/// A far edge at the level's own edge may be off the engine's step: the
/// excess lands in the level's padding. Inside the level it must be on the
/// step (16 wide, 4 high), or the excess would be pixels.
#[test]
fn a_far_edge_at_the_levels_edge_or_on_the_step_goes_straight() {
    on_gc7000(|| {
        let src = source(119, 131);
        let dst = rb_dst(119, 131);
        /* at the edge on both axes: 87 x 99 pixels, a window of 96 x 100 */
        blit_case(&src, &dst, (32, 32, 119, 131), (32, 32, 119, 131), Some((32, 32, 96, 100)), "to the far corner");
        /* inside, on the step */
        blit_case(&src, &dst, (32, 32, 112, 128), (32, 32, 112, 128), Some((32, 32, 80, 96)), "on the step");
        /* one edge at the level's, the other on the step */
        blit_case(&src, &dst, (32, 64, 119, 100), (32, 64, 119, 100), Some((32, 64, 96, 36)), "x at the edge");
        /* inside and off the step, on either axis */
        blit_case(&src, &dst, (32, 32, 118, 131), (32, 32, 118, 131), None, "x one short of the edge");
        blit_case(&src, &dst, (32, 32, 119, 130), (32, 32, 119, 130), None, "y one short of the edge");
        blit_case(&src, &dst, (0, 0, 100, 128), (0, 0, 100, 128), None, "x off the step");
    });
}

/// A source smaller than the destination ends the rectangle inside the
/// destination's level: straight only when its edges are on the step.
#[test]
fn a_smaller_source_goes_straight_only_with_its_edges_on_the_step() {
    on_gc7000(|| {
        let src = source(48, 40);
        let dst = rb_dst(64, 64);
        blit_case(&src, &dst, (0, 0, 64, 64), (0, 0, 48, 40), Some((0, 0, 48, 40)), "48x40 into 64x64");
    });
    on_gc7000(|| {
        /* 40 is the source's edge, not the destination's, and off the step */
        let src = source(40, 40);
        let dst = rb_dst(64, 64);
        blit_case(&src, &dst, (0, 0, 64, 64), (0, 0, 40, 40), None, "40x40 into 64x64");
    });
    on_gc7000(|| {
        /* a smaller destination: its own edge ends the rectangle */
        let src = source(64, 64);
        let dst = rb_dst(40, 38);
        blit_case(&src, &dst, (0, 0, 64, 64), (0, 0, 40, 38), Some((0, 0, 48, 40)), "64x64 into 40x38");
    });
}

/// The scissor cuts the rectangle before the window is judged.
#[test]
fn a_scissor_that_leaves_a_window_goes_straight() {
    on_gc7000(|| {
        let src = source(64, 64);
        let dst = rb_dst(64, 64);
        // SAFETY: plain GL calls.
        unsafe {
            glEnable(GL_SCISSOR_TEST);
            glScissor(32, 32, 32, 20);
        }
        blit_case(&src, &dst, (0, 0, 64, 64), (32, 32, 64, 52), Some((32, 32, 32, 20)), "scissor (32,32) 32x20");
        // SAFETY: a plain GL call.
        unsafe { glScissor(5, 5, 20, 20) };
        blit_case(&src, &dst, (0, 0, 64, 64), (5, 5, 25, 25), None, "scissor (5,5) 20x20");
        // SAFETY: a plain GL call.
        unsafe { glDisable(GL_SCISSOR_TEST) };
    });
}

/* ---- texture destinations ------------------------------------------------------ */

/// Level 1 of a 2D texture, a cube face, an array layer and a 3D slice are
/// each written straight, at their own place in the texture's storage, and
/// nothing else of the texture changes (the whole allocation is compared).
#[test]
fn a_level_a_cube_face_an_array_layer_and_a_3d_slice_are_written_straight() {
    for sub in [Sub::Level1, Sub::CubeFace, Sub::ArrayLayer, Sub::Slice] {
        on_gc7000(|| {
            let src = source(40, 40);
            let (dst, _) = tex_dst(sub, 40, 40, None);
            blit_case(&src, &dst, (0, 0, 40, 40), (0, 0, 40, 40), Some((0, 0, 48, 40)), &format!("{sub:?} whole"));
            blit_case(&src, &dst, (32, 0, 40, 36), (32, 0, 40, 36), Some((32, 0, 16, 36)), &format!("{sub:?} part"));
            blit_case(&src, &dst, (3, 0, 40, 40), (3, 0, 40, 40), None, &format!("{sub:?} off the origin"));
        });
    }
}

/// A texture the application uploaded holds R,G,B,A; the engine writes
/// B,G,R,A. The texture takes the pixel engine's order before the blit, so
/// the texels outside the rectangle read back as they were uploaded and lie
/// in the storage in the engine's order, beside the blit's.
#[test]
fn a_texture_written_by_the_cpu_keeps_its_other_texels() {
    let upload = |x: u32, y: u32| [200 - x as u8, 3 * y as u8 + 1, 77, 150 + x as u8];
    on_gc7000(|| {
        let src = source(64, 64);
        let (dst, _) = tex_dst(Sub::Level1, 64, 64, Some(&upload));
        let mark = kicked();
        assert_eq!(blit(&src, dst.fb, (32, 32, 64, 52), GL_COLOR_BUFFER_BIT), GL_NO_ERROR);
        assert_eq!(paths(mark, &src, &dst, "uploaded"), [Path::Straight((32, 32, 32, 20))]);
        let inside = |x: u32, y: u32| (32..64).contains(&x) && (32..52).contains(&y);
        let px = read_all(&dst);
        let all = snapshot(&dst);
        for y in 0..64 {
            for x in 0..64 {
                let want = if inside(x, y) { colour(x, y) } else { upload(x, y) };
                assert_eq!(px[(y * 64 + x) as usize], want, "pixel ({x}, {y})");
                let at = dst.at + layout::offset(Layout::Tiled, x, y, 4, dst.stride);
                assert_eq!(all[at..at + 4], stored(want), "texel ({x}, {y}) lies in the engine's order");
            }
        }
    });
}

/// The job is recorded, not run: the destination carries the kick that holds
/// it, so an upload that follows waits for that kick and lands after it.
/// Without the stamp the CPU would write at once and the job, submitted
/// later, would write over the upload.
#[test]
fn an_upload_after_the_blit_waits_for_the_job() {
    on_gc7000(|| {
        let src = source(64, 64);
        let (dst, tex) = tex_dst(Sub::Level1, 64, 64, None);
        fill(&dst);
        let mark = kicked();
        assert_eq!(blit(&src, dst.fb, (0, 0, 64, 64), GL_COLOR_BUFFER_BIT), GL_NO_ERROR);
        assert_eq!(streams(), mark, "the job is still in the open stream");
        let fresh: Vec<u8> = (0..16 * 8).flat_map(|_| [1u8, 2, 3, 4]).collect();
        // SAFETY: plain GL calls; `fresh` holds 16 x 8 RGBA8 texels.
        unsafe {
            glBindTexture(GL_TEXTURE_2D, tex);
            glTexSubImage2D(GL_TEXTURE_2D, 1, 8, 4, 16, 8, GL_RGBA, GL_UNSIGNED_BYTE, fresh.as_ptr() as *const c_void);
        }
        assert_eq!(err(), GL_NO_ERROR);
        assert!(streams() > mark, "the upload had the job's kick submitted first");
        assert_eq!(paths(mark, &src, &dst, "before an upload"), [Path::Straight((0, 0, 64, 64))]);
        for (i, got) in read_all(&dst).into_iter().enumerate() {
            let (x, y) = (i as u32 % 64, i as u32 / 64);
            let uploaded = (8..24).contains(&x) && (4..12).contains(&y);
            assert_eq!(got, if uploaded { [1, 2, 3, 4] } else { colour(x, y) }, "pixel ({x}, {y})");
        }
    });
}

/* ---- formats -------------------------------------------------------------------- */

/// The channels `format` has, as glReadPixels gives a pixel whose stored
/// colour is `c`: a channel the format lacks reads 0, alpha 1.
fn as_read(format: GLenum, c: [u8; 4]) -> [u8; 4] {
    match format {
        GL_R8 => [c[0], 0, 0, 255],
        GL_RG8 => [c[0], c[1], 0, 255],
        GL_RGB8 => [c[0], c[1], c[2], 255],
        _ => c,
    }
}

/// The formats whose every channel has 8 bits go straight, each to itself:
/// the engine moves the four bytes of a pixel as they lie.
#[test]
fn each_format_of_8_bit_channels_goes_straight_to_itself() {
    for f in [GL_RGBA8, GL_RGB8, GL_RG8, GL_R8, GL_SRGB8_ALPHA8] {
        on_gc7000(|| {
            let src = source_of(64, 64, f);
            let (dst, _) = rb_dst_of(64, 64, f);
            fill(&dst);
            let mark = kicked();
            assert_eq!(blit(&src, dst.fb, (0, 0, 64, 64), GL_COLOR_BUFFER_BIT), GL_NO_ERROR, "{f:#x}");
            assert_eq!(paths(mark, &src, &dst, "format"), [Path::Straight((0, 0, 64, 64))], "{f:#x}");
            /* the bytes as the samples held them, every channel */
            let wrong = wrong_bytes(&snapshot(&dst), dst.at, (Layout::Tiled, dst.stride), (64, 64), |x, y| {
                Some(stored(colour(x, y)))
            });
            assert!(wrong.is_empty(), "{f:#x}: (offset, pixel, got, want) {wrong:?}");
            if f != GL_SRGB8_ALPHA8 {
                for (i, got) in read_all(&dst).into_iter().enumerate() {
                    let (x, y) = (i as u32 % 64, i as u32 / 64);
                    assert_eq!(got, as_read(f, colour(x, y)), "{f:#x}: pixel ({x}, {y})");
                }
            }
        });
    }
}

/// A format stored wider than it is goes through the temporary, where the
/// GL core rounds to its bits; so does a blit between an sRGB and a linear
/// buffer, which converts.
#[test]
fn the_other_format_pairs_take_the_temporary() {
    let pairs = [
        (GL_RGB565, GL_RGB565),
        (GL_RGBA4, GL_RGBA4),
        (GL_RGB5_A1, GL_RGB5_A1),
        (GL_RGB10_A2, GL_RGB10_A2),
        (GL_SRGB8_ALPHA8, GL_RGBA8),
        (GL_RGBA8, GL_SRGB8_ALPHA8),
    ];
    for (from, to) in pairs {
        on_gc7000(|| {
            let src = source_of(64, 64, from);
            let (dst, _) = rb_dst_of(64, 64, to);
            let before = resolves();
            assert_eq!(blit(&src, dst.fb, (0, 0, 64, 64), GL_COLOR_BUFFER_BIT), GL_NO_ERROR, "{from:#x} to {to:#x}");
            let made = resolves_since(before);
            assert_eq!(made.len(), 1, "{from:#x} to {to:#x}: one averaging job");
            let inside = (dst.base..dst.base + dst.len as u64).contains(&made[0].1);
            assert!(!inside && !allocation_live(made[0].1), "{from:#x} to {to:#x}: into a temporary, freed");
        });
    }
}

/* ---- pending clears ------------------------------------------------------------- */

/// A glClear of the 4x framebuffer that is still pending goes out before the
/// job: the destination holds the clear's colour.
#[test]
fn a_pending_clear_of_the_source_is_drawn_before_the_job() {
    on_gc7000(|| {
        let src = source(64, 64);
        let dst = rb_dst(64, 64);
        fill(&dst);
        let mark = kicked();
        expect_layers([all([10, 200, 30, 255])]);
        // SAFETY: plain GL calls; the clear stays pending.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, src.fb);
            glClearColor(10.0 / 255.0, 200.0 / 255.0, 30.0 / 255.0, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
        }
        assert_eq!(blit(&src, dst.fb, (0, 0, 64, 64), GL_COLOR_BUFFER_BIT), GL_NO_ERROR);
        assert_eq!(paths(mark, &src, &dst, "cleared source"), [Path::Straight((0, 0, 64, 64))]);
        assert!(read_all(&dst).iter().all(|p| *p == [10, 200, 30, 255]), "the clear's colour, averaged");
    });
}

/// A glClear of the destination that is still pending goes out before the
/// job, in the same order in the streams: the clear's fill of the image,
/// then the resolve into it. (The model runs no fill; the order is what the
/// streams hold.)
#[test]
fn a_pending_clear_of_the_destination_is_drawn_before_the_job() {
    on_gc7000(|| {
        let src = source(64, 64);
        let dst = rb_dst(64, 64);
        let mark = kicked();
        // SAFETY: plain GL calls; the clear stays pending.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, dst.fb);
            glClearColor(0.0, 1.0, 0.0, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
        }
        assert_eq!(blit(&src, dst.fb, (32, 32, 64, 52), GL_COLOR_BUFFER_BIT), GL_NO_ERROR);
        let w = kicks_since(mark);
        let image = (dst.base + dst.at as u64) as u32;
        /* every write of the image's address before the resolve's own:
         * the clear's (a fill by the resolve engine or a quad's target) */
        let resolve = w
            .iter()
            .position(|(r, v)| *r == GC_RS_CONFIG && v & GC_RS_DOWNSAMPLE_X != 0)
            .expect("the blit's averaging job");
        let clear =
            w.iter().position(|(r, v)| (*r == rs_pipe_dest_addr(0) || *r == pe_pipe_color_addr(0)) && *v == image);
        assert!(
            clear.is_some_and(|c| c < resolve),
            "the clear of the image comes before the job: {clear:?}, {resolve}"
        );
        assert_eq!(paths(mark, &src, &dst, "cleared destination"), [Path::Straight((32, 32, 32, 20))]);
    });
}

/* ---- two draw buffers ------------------------------------------------------------ */

/// Two draw buffers of one blit, each judged alone: the image whose edge
/// ends the rectangle is written straight, the larger one, in which the
/// rectangle ends off the step, through the temporary. Both hold the pixels.
#[test]
fn of_two_draw_buffers_one_goes_straight_and_one_through_the_temporary() {
    on_gc7000(|| {
        let src = source(40, 40);
        let (small, small_rb) = rb_dst_of(40, 40, GL_RGBA8);
        let (large, large_rb) = rb_dst_of(64, 64, GL_RGBA8);
        let mut fb = 0;
        let bufs = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1];
        // SAFETY: plain GL calls on names this test made; two enums in.
        unsafe {
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, small_rb);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1, GL_RENDERBUFFER, large_rb);
            glDrawBuffers(2, bufs.as_ptr());
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        }
        assert_eq!(err(), GL_NO_ERROR);
        fill(&small);
        fill(&large);
        let mark = kicked();
        assert_eq!(blit(&src, fb, (0, 0, 40, 40), GL_COLOR_BUFFER_BIT), GL_NO_ERROR);
        let window = (0, 0, 48, 40);
        assert_eq!(paths(mark, &src, &small, "two buffers"), [Path::Straight(window), Path::Temporary]);
        check_image(&small, (0, 0, 40, 40), Some(window), "the image of the source's size");
        check_image(&large, (0, 0, 40, 40), None, "the larger image");
    });
}

/* ---- refused calls ---------------------------------------------------------------- */

/// A call that is refused writes nothing and records no job, whatever the
/// colour part alone could have done: rectangles that differ, a draw buffer
/// of another format, and a depth part whose formats do not match.
#[test]
fn a_refused_call_writes_nothing() {
    on_gc7000(|| {
        let src = source(64, 64);
        let dst = rb_dst(64, 64);
        fill(&dst);
        let before = resolves();
        /* the rectangles differ */
        // SAFETY: plain GL calls on names this test made.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, src.fb);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
            glReadBuffer(GL_COLOR_ATTACHMENT0);
        }
        clear_errors();
        // SAFETY: a plain GL call.
        unsafe { glBlitFramebuffer(0, 0, 64, 64, 0, 0, 32, 32, GL_COLOR_BUFFER_BIT, GL_NEAREST) };
        assert_eq!(err(), GL_INVALID_OPERATION, "a 4x source scaled");
        /* another format */
        let (other, _) = rb_dst_of(64, 64, GL_RGB8);
        fill(&other);
        assert_eq!(blit(&src, other.fb, (0, 0, 64, 64), GL_COLOR_BUFFER_BIT), GL_INVALID_OPERATION, "RGBA8 into RGB8");
        /* colour that could go straight, beside depth that is refused: the
         * source has D24S8, the destination D16 */
        let (mut sd, mut dd) = (0, 0);
        // SAFETY: plain GL calls on names this test makes.
        unsafe {
            glGenRenderbuffers(1, &mut sd);
            glBindRenderbuffer(GL_RENDERBUFFER, sd);
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, GL_DEPTH24_STENCIL8, 64, 64);
            glBindFramebuffer(GL_FRAMEBUFFER, src.fb);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, sd);
            glGenRenderbuffers(1, &mut dd);
            glBindRenderbuffer(GL_RENDERBUFFER, dd);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH_COMPONENT16, 64, 64);
            glBindFramebuffer(GL_FRAMEBUFFER, dst.fb);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, dd);
        }
        assert_eq!(err(), GL_NO_ERROR);
        let both = GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT;
        assert_eq!(blit(&src, dst.fb, (0, 0, 64, 64), both), GL_INVALID_OPERATION, "depth formats differ");

        assert_eq!(resolves_since(before), [], "no job was recorded");
        assert!(snapshot(&dst).iter().all(|b| *b == SENTINEL), "the destination keeps every byte");
        assert!(snapshot(&other).iter().all(|b| *b == SENTINEL), "the other destination keeps every byte");
    });
}

/* ---- the back end's entry, with a stream open -------------------------------------- */

/// The binding of colour renderbuffer `rb` as the GL core names it to the
/// hook: its samples (`GLES_TEXBIND_OWNED_MS`) or its TILED pixels.
fn bind_of(rb: GLuint, w: u32, h: u32, owned: u8) -> GlesTextureBind {
    let m = rb_mem(rb);
    GlesTextureBind {
        format: GLES_TEXFMT_RGBA8,
        type_: GLES_TEXTYPE_2D,
        layers: 1,
        base_gpu: m.gpu,
        cpu: m.cpu as *const c_void,
        width: w,
        height: h,
        bytes: m.size as u32,
        mip_levels: 1,
        owned,
        ..GlesTextureBind::ZERO
    }
}

fn rect_of((x0, y0, x1, y1): Corners) -> TexelRect {
    TexelRect { x: x0, y: y0, w: x1 - x0, h: y1 - y0, ..Default::default() }
}

fn streams() -> usize {
    with_platform(|p| p.kicks.len())
}

/// The hook answers only for what the engine can do, and records nothing
/// when it answers `None`.
#[test]
fn the_hook_refuses_what_the_engine_cannot_do_and_records_nothing() {
    on_gc7000(|| {
        let src = source(64, 64);
        let (dst, dst_rb) = rb_dst_of(64, 64, GL_RGBA8);
        fill(&dst);
        let from = bind_of(src.rb, 64, 64, GLES_TEXBIND_OWNED_MS);
        let into = bind_of(dst_rb, 64, 64, GLES_TEXBIND_OWNED);
        let mark = kicked();
        let ask = yakogl::gl::hooks::resolve_direct;
        assert_eq!(ask(&from, &into, &rect_of((37, 41, 57, 50))), None, "off the origin");
        assert_eq!(ask(&from, &into, &rect_of((0, 0, 40, 40))), None, "a far edge off the step");
        assert_eq!(ask(&from, &into, &rect_of((0, 0, 80, 64))), None, "outside both images");
        assert_eq!(ask(&from, &into, &rect_of((0, 0, 0, 64))), None, "empty");
        assert_eq!(ask(&into, &into, &rect_of((0, 0, 64, 64))), None, "a source without samples");
        assert_eq!(ask(&from, &from, &rect_of((0, 0, 64, 64))), None, "a destination of samples");
        let srgb = GlesTextureBind { format: GLES_TEXFMT_SRGB8_A8, ..into };
        assert_eq!(ask(&from, &srgb, &rect_of((0, 0, 64, 64))), None, "another encoding");
        let short = GlesTextureBind { bytes: into.bytes / 2, ..into };
        assert_eq!(ask(&from, &short, &rect_of((0, 0, 64, 64))), None, "storage shorter than its layout");
        assert_eq!(ask(&from, &into, &TexelRect { level: 1, ..rect_of((0, 0, 64, 64)) }), None, "no such level");
        assert_eq!(ask(&from, &into, &TexelRect { layer: 1, ..rect_of((0, 0, 64, 64)) }), None, "no such layer");
        assert_eq!(streams(), mark, "nothing was submitted");
        assert!(resolve_words(mark).is_empty(), "no job was recorded");
        assert!(snapshot(&dst).iter().all(|b| *b == SENTINEL), "the destination keeps every byte");
    });
}

/// The job is recorded in the stream being recorded and the answer is that
/// stream's kick, which is still pending. A stream without room for the job
/// is submitted and the job opens the next: the answer is then the next
/// kick, never the one that was full. No job is cut short.
#[test]
fn a_nearly_full_stream_is_submitted_and_the_job_opens_the_next() {
    on_gc7000(|| {
        let src = source(64, 64);
        let (dst, dst_rb) = rb_dst_of(64, 64, GL_RGBA8);
        fill(&dst);
        let from = bind_of(src.rb, 64, 64, GLES_TEXBIND_OWNED_MS);
        let into = bind_of(dst_rb, 64, 64, GLES_TEXBIND_OWNED);
        let rect = rect_of((32, 32, 64, 52));
        let (mark, before) = (kicked(), resolves());
        let mut calls = 0usize;
        let mut full = 0;
        /* until two streams have filled up */
        while full < 2 {
            let submitted = streams();
            let kick = yakogl::gl::hooks::resolve_direct(&from, &into, &rect).expect("the engine's own window");
            calls += 1;
            assert_eq!(kick, yakogl::backend::kick_id(), "call {calls}: the kick being recorded holds the job");
            assert!(yakogl::backend::kick_pending(kick), "call {calls}: which has not completed");
            match streams() - submitted {
                0 => {}
                1 => full += 1,
                n => panic!("call {calls}: {n} streams submitted for one job"),
            }
            assert!(calls < 1_000_000, "the stream never fills");
        }
        assert!(calls > 2, "a stream holds more than one job");
        /* every job whole, in the streams so far and in the open one */
        let w = kicks_since(mark);
        let count = |reg: u32| w.iter().filter(|(r, _)| *r == reg).count();
        assert_eq!(count(GC_RS_KICKER), calls, "every job was kicked");
        assert_eq!(count(GC_RS_CONFIG), calls);
        assert_eq!(count(GC_RS_WINDOW_SIZE), calls);
        assert_eq!(count(rs_pipe_dest_addr(0)), calls);
        assert_eq!(resolves_since(before).len(), calls, "and ran");
        with_platform(|p| assert!(p.model_errors.is_empty(), "the GPU model: {:?}", p.model_errors));
        check_image(&dst, (32, 32, 64, 52), Some((32, 32, 32, 20)), "after the last job");
    });
}

/// An occlusion query armed in the open stream stores its count before the
/// job, which is no draw of the query's, and the job stays in that stream.
#[test]
fn an_open_query_is_suspended_before_the_job() {
    on_gc7000(|| {
        let src = source(64, 64);
        let (dst, dst_rb) = rb_dst_of(64, 64, GL_RGBA8);
        fill(&dst);
        let from = bind_of(src.rb, 64, 64, GLES_TEXBIND_OWNED_MS);
        let into = bind_of(dst_rb, 64, 64, GLES_TEXBIND_OWNED);
        /* a draw under a query into another image, left in the open stream */
        let (_other, _) = rb_dst_of(16, 16, GL_RGBA8);
        let mut q = 0;
        let quad = [-1.0f32, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];
        colour_program(RED);
        let mark = kicked();
        // SAFETY: plain GL calls; `quad` outlives the finish below.
        unsafe {
            glGenQueries(1, &mut q);
            glBeginQuery(GL_ANY_SAMPLES_PASSED, q);
            glViewport(0, 0, 16, 16);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, quad.as_ptr() as *const c_void);
            glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        }
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(streams(), mark, "the draw's stream is open");
        let open = yakogl::backend::kick_id();
        let kick = yakogl::gl::hooks::resolve_direct(&from, &into, &rect_of((0, 0, 64, 64)));
        assert_eq!(kick, Some(open), "the job joins the open stream");
        assert_eq!(streams(), mark, "which is not submitted for it");
        let mut passed = 0;
        // SAFETY: plain GL calls; one value out.
        unsafe {
            glEndQuery(GL_ANY_SAMPLES_PASSED);
            glGetQueryObjectuiv(q, GL_QUERY_RESULT, &mut passed);
        }
        assert_eq!(err(), GL_NO_ERROR);
        let stream = with_platform(|p| writes(&p.kicks[mark]));
        let at = |reg: u32| stream.iter().position(|(r, _)| *r == reg);
        let stored = stream.iter().filter(|(r, _)| *r == GC_GL_OCCLUSION_QUERY_CONTROL).count();
        assert_eq!(stored, 1, "the count is stored once");
        assert!(at(GC_GL_OCCLUSION_QUERY_ADDR).is_some(), "the query was armed for the draw");
        assert!(
            at(GC_GL_OCCLUSION_QUERY_CONTROL) < at(GC_RS_KICKER) && at(GC_RS_KICKER).is_some(),
            "the count is stored before the job"
        );
        check_image(&dst, (0, 0, 64, 64), Some((0, 0, 64, 64)), "under a query");
    });
}

/* ---- the decision ------------------------------------------------------------------ */

/// `ms_colour::direct_window`, in numbers: the rule of the module doc.
#[test]
fn the_window_decision() {
    let l = |w, h| ms_colour::layout_of(w, h, GLES_SURF_RGBA8888).expect("a layout of samples");
    let ask = |src: (u32, u32), level: (u32, u32), (x, y, w, h): Corners| {
        ms_colour::direct_window(&l(src.0, src.1), ms_colour::Rect { x, y, w, h }, level.0, level.1)
            .map(|r| (r.x, r.y, r.w, r.h))
    };
    let s = (119, 131);
    assert_eq!(ask((64, 64), (64, 64), (37, 41, 20, 9)), None);
    assert_eq!(ask((64, 64), (64, 64), (32, 32, 32, 20)), Some((32, 32, 32, 20)));
    assert_eq!(ask(s, s, (0, 0, 119, 131)), Some((0, 0, 128, 132)));
    assert_eq!(ask(s, s, (32, 96, 87, 35)), Some((32, 96, 96, 36)));
    assert_eq!(ask(s, s, (0, 0, 118, 131)), None, "one short of the level's edge");
    assert_eq!(ask(s, s, (0, 0, 119, 130)), None);
    assert_eq!(ask(s, s, (0, 0, 112, 128)), Some((0, 0, 112, 128)), "on the step");
    assert_eq!(ask(s, s, (16, 0, 16, 4)), None, "an origin on 16");
    assert_eq!(ask(s, s, (0, 16, 16, 4)), None);
    /* the level's true size decides, not the source's */
    assert_eq!(ask((40, 40), (64, 64), (0, 0, 40, 40)), None, "the source's edge inside the level");
    assert_eq!(ask((40, 40), (40, 40), (0, 0, 40, 40)), Some((0, 0, 48, 40)));
    assert_eq!(ask((64, 64), (40, 38), (0, 0, 40, 38)), Some((0, 0, 48, 40)));
    assert_eq!(ask((64, 64), (40, 38), (0, 0, 41, 38)), None, "past the level");
    assert_eq!(ask((40, 40), (64, 64), (0, 0, 41, 40)), None, "past the source");
    assert_eq!(ask((1, 1), (1, 1), (0, 0, 1, 1)), Some((0, 0, 16, 4)));
    assert_eq!(ask((64, 64), (64, 64), (0, 0, 0, 4)), None, "empty");
}
