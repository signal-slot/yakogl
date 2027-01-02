// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The GL helpers the 4x framebuffer tests of the GC7000UL share,
//! tests/es3_msaa_gc*.rs: programs, renderbuffers and framebuffers, draws,
//! resolve blits and what is read back from them. The engine model under them
//! is `gc_msaa_model.rs`.
//!
//! A test file takes it beside the model, with `#[path =
//! "common/gc_msaa_gl.rs"] mod gc_msaa_gl;`. It compiles without `msaa-fbo`
//! too (es3_msaa_gc.rs).

use crate::gc_msaa_model::*;
use core::ffi::{c_char, c_void};
use std::ffi::CString;
use yakogl::backend::*;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::vivante::layout::{self, Layout};
use yakogl::vivante::owned;
use yakogl::vivante::regs::pe_pipe_depth_addr;

pub fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

pub fn clear_errors() {
    while err() != GL_NO_ERROR {}
}

pub fn geti(pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: one value.
    unsafe { glGetIntegerv(pname, &mut v) };
    v
}

pub fn shader(ty: GLenum, text: &str) -> GLuint {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text:?} did not compile");
        s
    }
}

/// Use a program writing the constant `rgba`.
pub fn colour_program(rgba: [f32; 4]) {
    const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = format!(
        "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\nvoid main() {{ o = vec4({:?}, {:?}, {:?}, {:?}); }}\n",
        rgba[0], rgba[1], rgba[2], rgba[3]
    );
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glUseProgram(p);
    }
}

/// The error of `glRenderbufferStorageMultisample(.., samples, format, SIZE, SIZE)`
/// on a fresh renderbuffer, and the renderbuffer.
pub fn storage(samples: GLsizei, format: GLenum) -> (GLenum, GLuint) {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
    }
    clear_errors();
    // SAFETY: a plain GL call.
    unsafe { glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, format, SIZE as GLsizei, SIZE as GLsizei) };
    (err(), rb)
}

pub fn rb_samples(rb: GLuint) -> GLint {
    let mut v = -1;
    // SAFETY: one value; a renderbuffer this test made.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_SAMPLES, &mut v);
    }
    v
}

pub fn internalformat(format: GLenum, pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: room for one value.
    unsafe { glGetInternalformativ(GL_RENDERBUFFER, format, pname, 1, &mut v) };
    assert_eq!(err(), GL_NO_ERROR);
    v
}

pub struct Fbo {
    pub fb: GLuint,
    pub colour: GLuint,
    pub depth: Option<GLuint>,
}

/// A bound `SIZE` x `SIZE` framebuffer with a `colour_format` renderbuffer of
/// `samples` and, when `depth` names a format, a depth renderbuffer of the
/// same count. A storage error comes back as `Err(error)`.
pub fn framebuffer_of(samples: GLsizei, colour_format: GLenum, depth: Option<GLenum>) -> Result<Fbo, GLenum> {
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    let (e, colour) = storage(samples, colour_format);
    if e != GL_NO_ERROR {
        return Err(e);
    }
    // SAFETY: a renderbuffer this test made.
    unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, colour) };
    let depth = match depth {
        Some(f) => {
            let (e, rb) = storage(samples, f);
            if e != GL_NO_ERROR {
                return Err(e);
            }
            let attach = if f == GL_DEPTH24_STENCIL8 { GL_DEPTH_STENCIL_ATTACHMENT } else { GL_DEPTH_ATTACHMENT };
            // SAFETY: a renderbuffer this test made.
            unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, attach, GL_RENDERBUFFER, rb) };
            Some(rb)
        }
        None => None,
    };
    // SAFETY: a plain GL call.
    let status = unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) };
    assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "samples {samples}");
    Ok(Fbo { fb, colour, depth })
}

/// [`framebuffer_of`] with an RGBA8 colour renderbuffer.
pub fn framebuffer(samples: GLsizei, depth: Option<GLenum>) -> Result<Fbo, GLenum> {
    framebuffer_of(samples, GL_RGBA8, depth)
}

/// Draw the quad `[left, right] x [-1, 1]` at depth `z` in `rgba` and hand
/// back what the back end was given for it. The NDC x of pixel edge `px` is
/// `px / SIZE * 2 - 1`.
pub fn draw_quad(left: f32, right: f32, z: f32, rgba: [f32; 4]) -> Seen {
    let quad = [left, -1.0, z, 1.0, right, -1.0, z, 1.0, left, 1.0, z, 1.0, right, 1.0, z, 1.0];
    colour_program(rgba);
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL calls; `quad` outlives the finish.
    unsafe {
        glViewport(0, 0, SIZE as GLsizei, SIZE as GLsizei);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, quad.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    s.into_iter().rev().find(|s| s.draws).expect("the draw reached the back end")
}

/// Draw the quad `[-1, right] x [-1, 1]` (see [`draw_quad`]).
pub fn draw_left_of(right: f32, z: f32, rgba: [f32; 4]) -> Seen {
    draw_quad(-1.0, right, z, rgba)
}

/// A whole-target draw of `rgba`.
pub fn draw(rgba: [f32; 4]) -> Seen {
    draw_left_of(1.0, 0.5, rgba)
}

pub fn clear(rgba: [f32; 4]) {
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(rgba[0], rgba[1], rgba[2], rgba[3]);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
    }
}

pub fn bind(fb: GLuint) {
    // SAFETY: a framebuffer this test made, or 0 (the window).
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb) };
}

/// Resolve blit of `read` into a fresh single-sample framebuffer of the same
/// size (with a depth/stencil renderbuffer), `mask` as the buffers; the GL
/// error and the target, left bound as the read framebuffer.
pub fn resolve_blit(read: &Fbo, mask: GLbitfield) -> (GLenum, Fbo) {
    let dst = framebuffer(0, Some(GL_DEPTH24_STENCIL8)).expect("a single-sample target");
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
    }
    clear_errors();
    let n = SIZE as GLint;
    // SAFETY: a plain GL call.
    unsafe { glBlitFramebuffer(0, 0, n, n, 0, 0, n, n, mask, GL_NEAREST) };
    let e = err();
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, dst.fb) };
    (e, dst)
}

/// RGBA8 of pixel (`x`, 8) of the bound read framebuffer.
pub fn pixel(x: i32) -> [u8; 4] {
    let mut p = [0xeeu8; 4];
    // SAFETY: four writable bytes.
    unsafe { glReadPixels(x, 8, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, p.as_mut_ptr() as *mut c_void) };
    p
}

pub const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
pub const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
pub const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
pub const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
pub const RED8: [u8; 4] = [255, 0, 0, 255];
pub const BLUE8: [u8; 4] = [0, 0, 255, 255];
pub const BLACK8: [u8; 4] = [0, 0, 0, 255];
pub const GREEN_PX: [u8; 4] = [0, 255, 0, 255];

/// What a destination holds before a blit; a byte that is still this
/// afterwards was not written.
pub const SENTINEL: u8 = 0x5a;

/// The pixel `[r, g, b, a]` lies within one step of `want` on each channel
/// (the RS's rounding of an average of two is a board fact).
pub fn near(got: [u8; 4], want: [u8; 4]) -> bool {
    got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 1)
}

/// The colour of pixel (`x`, `y`) of the source pattern: distinct per pixel.
pub fn pat(x: u32, y: u32) -> [u8; 4] {
    [(x * 16) as u8, (y * 16) as u8, 100, 255]
}

/// A 4x FBO drawn with the pattern (every sample of a pixel alike), left bound.
pub fn patterned() -> Fbo {
    let a = framebuffer(4, None).unwrap();
    expect_layers([all(BLACK8), Layer::Paint(Box::new(|sx, sy| Some(pat(sx / 2, sy / 2))))]);
    clear(BLACK);
    assert_eq!(draw(RED).samples, 4);
    a
}

/// A fresh 1x destination: a texture uploaded all `GREEN` (a clear of a 1x
/// target is not modelled), attached to a framebuffer, left bound as the draw
/// framebuffer with `a` as the read framebuffer.
pub fn green_dst(a: &Fbo) -> Fbo {
    let mut fb = 0;
    let mut tex = 0;
    let green: Vec<u8> = (0..SIZE * SIZE).flat_map(|_| [0u8, 255, 0, 255]).collect();
    // SAFETY: plain GL calls; `green` outlives the upload.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA8 as GLint,
            SIZE as GLsizei,
            SIZE as GLsizei,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            green.as_ptr() as *const c_void,
        );
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glBindFramebuffer(GL_READ_FRAMEBUFFER, a.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, fb);
    }
    assert_eq!(err(), GL_NO_ERROR);
    Fbo { fb, colour: tex, depth: None }
}

/// Blit the rectangle `[x0, x1) x [y0, y1)` of both; the GL error.
pub fn blit_rect(x0: i32, y0: i32, x1: i32, y1: i32) -> GLenum {
    clear_errors();
    // SAFETY: a plain GL call.
    unsafe { glBlitFramebuffer(x0, y0, x1, y1, x0, y0, x1, y1, GL_COLOR_BUFFER_BIT, GL_NEAREST) };
    err()
}

/// Every pixel of the read framebuffer `dst`, row `y` at `[y * SIZE ..]`.
pub fn dump(dst: &Fbo) -> Vec<[u8; 4]> {
    bind(dst.fb);
    let n = SIZE as usize;
    let mut v = vec![0xeeu8; n * n * 4];
    // SAFETY: room for the whole target.
    unsafe { glReadPixels(0, 0, n as GLsizei, n as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, v.as_mut_ptr() as *mut c_void) };
    v.chunks(4).map(|c| [c[0], c[1], c[2], c[3]]).collect()
}

/// The pixels inside `[x0, x1) x [y0, y1)` are the pattern, the others stay green.
pub fn check_region(px: &[[u8; 4]], x0: u32, y0: u32, x1: u32, y1: u32, what: &str) {
    for y in 0..SIZE {
        for x in 0..SIZE {
            let got = px[(y * SIZE + x) as usize];
            let inside = (x0..x1).contains(&x) && (y0..y1).contains(&y);
            let want = if inside { pat(x, y) } else { GREEN_PX };
            assert!(near(got, want), "{what}: pixel ({x}, {y}) got {got:?}, want {want:?}");
        }
    }
}

/// Where a single-sampled `w` x `h` RGBA8 colour renderbuffer's pixels lie in
/// its storage, as the draw `t` into it was told (`GlesDraw::target_tiled`,
/// `target_pitch`): the layout, its row in bytes and the storage's bytes.
/// It is one TILED level of `vivante::owned`; anything else fails.
pub fn storage_of(t: &Seen, (w, h): (u32, u32)) -> (Layout, u32, u32) {
    let packed = (w + 1) & !1;
    let l = owned::layout_of(GLES_TEXTYPE_2D, GLES_TEXFMT_RGBA8, w, h, 1, 1).expect("an owned layout");
    let (layout, stride, bytes) = (Layout::Tiled, l.level[0].pitch, l.bytes);
    let row = if t.pitch == 0 { packed } else { t.pitch };
    assert_eq!((t.tiled, row * 4), (layout == Layout::Tiled, stride), "{w}x{h}: the draw's layout and row");
    (layout, stride, bytes)
}

/// The bytes of an allocation that are not what they must be, as (offset in
/// the allocation, the pixel whose byte it is, got, want), the first 8. The
/// `w` x `h` image starts `start` bytes in, laid out by `layout` at `stride`;
/// `want` gives a pixel's bytes as they lie, `None` for one that must keep
/// [`SENTINEL`], as must every byte that is no pixel's (padding included).
#[allow(clippy::type_complexity)]
pub fn wrong_bytes(
    all: &[u8],
    start: usize,
    (layout, stride): (Layout, u32),
    (w, h): (u32, u32),
    want: impl Fn(u32, u32) -> Option<[u8; 4]>,
) -> Vec<(usize, Option<(u32, u32)>, u8, u8)> {
    wrong_bytes_outside(all, start, (layout, stride), (w, h), None, want)
}

/// The window of the resolve engine when the blit of `[x0, x1) x [y0, y1)`
/// out of a `src` 4x image into a level of `level` pixels is written straight
/// into that level (`vivante::ms_colour::direct_window`), `None` when it goes
/// through a temporary. The engine writes the whole window: the pixels of the
/// rectangle, and past a far edge that is the level's own edge its padding.
pub fn direct_window_of(
    src: (u32, u32),
    level: (u32, u32),
    (x0, y0, x1, y1): (u32, u32, u32, u32),
) -> Option<yakogl::vivante::ms_colour::Rect> {
    use yakogl::vivante::ms_colour;
    let l = ms_colour::layout_of(src.0, src.1, GLES_SURF_RGBA8888).expect("a layout of samples");
    ms_colour::direct_window(&l, ms_colour::Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }, level.0, level.1)
}

/// [`wrong_bytes`] where the padding inside `window` may hold anything: the
/// bytes of the positions (x, y) of `window` that are no pixel of the `w` x
/// `h` image, which a resolve written straight into the image fills with
/// what lies past the source's edge.
#[allow(clippy::type_complexity)]
pub fn wrong_bytes_outside(
    all: &[u8],
    start: usize,
    (layout, stride): (Layout, u32),
    (w, h): (u32, u32),
    window: Option<yakogl::vivante::ms_colour::Rect>,
    want: impl Fn(u32, u32) -> Option<[u8; 4]>,
) -> Vec<(usize, Option<(u32, u32)>, u8, u8)> {
    let mut free = vec![false; all.len()];
    if let Some(win) = window {
        for y in win.y..win.y + win.h {
            for x in (win.x..win.x + win.w).filter(|&x| x >= w || y >= h) {
                let at = start + layout::offset(layout, x, y, 4, stride);
                free[at..at + 4].fill(true);
            }
        }
    }
    let mut must = vec![(None, SENTINEL); all.len()];
    for y in 0..h {
        for x in 0..w {
            let at = start + layout::offset(layout, x, y, 4, stride);
            for (m, v) in must[at..at + 4].iter_mut().zip(want(x, y).unwrap_or([SENTINEL; 4])) {
                assert!(m.0.is_none(), "two pixels share a byte");
                *m = (Some((x, y)), v);
            }
        }
    }
    let bytes = all.iter().zip(must).enumerate().filter(|(i, _)| !free[*i]);
    bytes.filter(|(_, (b, m))| b.abs_diff(m.1) > 1).map(|(i, (b, m))| (i, m.0, *b, m.1)).take(8).collect()
}

/// What the model writes into the padding of a 4x scratch
/// (`Platform::pad_garbage`): no resolve may carry it into a target.
pub const GARBAGE8: [u8; 4] = [0x11, 0x22, 0x33, 0x44];

/// A bound `w` x `h` framebuffer with a 4x RGBA8 colour renderbuffer, or a
/// 1x one at `samples` 0.
pub fn framebuffer_sized(samples: GLsizei, w: u32, h: u32) -> Fbo {
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: plain GL calls on names this test makes.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, GL_RGBA8, w as GLsizei, h as GLsizei);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
    }
    assert_eq!(err(), GL_NO_ERROR, "{w}x{h} at {samples}");
    // SAFETY: a plain GL call.
    assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE);
    assert_eq!(rb_samples(rb), samples);
    Fbo { fb, colour: rb, depth: None }
}

pub fn bytes8(c: [f32; 4]) -> [u8; 4] {
    c.map(|v| (v * 255.0 + 0.5) as u8)
}

/// The D24S8 words (depth in bits 31..8, stencil in 7..0) of the
/// single-sampled `SIZE` x `SIZE` depth renderbuffer `rb`, row-major: a 1x
/// depth or stencil renderbuffer is one owned SUPER_TILED D24S8 resource
/// (`vivante::owned`), so its planes are its storage's words, untiled
/// (`owned::read_rect`).
pub fn owned_storage<'a>(rb: GLuint) -> (yakogl::vivante::owned::Layout, &'a mut [u8]) {
    owned_storage_at(rb, 1)
}

/// [`owned_storage`] of a renderbuffer stored at `scale` texels a pixel each
/// way: 1, or 2 for a 4x one, whose level holds its samples.
pub fn owned_storage_at<'a>(rb: GLuint, scale: u32) -> (yakogl::vivante::owned::Layout, &'a mut [u8]) {
    use yakogl::gl::context;
    use yakogl::gl::names::{self, Kind};
    use yakogl::vivante::owned;
    let n = SIZE * scale;
    let l = owned::depth_layout(owned::Kind::Tex2D, n, n, 1, 1).expect("an owned depth layout");
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Renderbuffer, rb).expect("a renderbuffer name");
    let m = c.renderbuffer_object(slot).expect("a renderbuffer").mem;
    assert!(!m.cpu.is_null() && m.size >= l.bytes as usize, "the renderbuffer has owned storage at scale {scale}");
    // SAFETY: the stand-in's allocation of `size` bytes, live for the case.
    (l, unsafe { core::slice::from_raw_parts_mut(m.cpu as *mut u8, m.size) })
}

pub fn owned_words(rb: GLuint) -> Vec<u32> {
    let (l, st) = owned_storage(rb);
    let n = SIZE;
    let mut out = vec![0u8; (n * n * 4) as usize];
    yakogl::vivante::owned::read_rect(&l, st, 0, 0, 0, 0, n, n, &mut out, n as usize * 4);
    out.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect()
}

/// The address of renderbuffer `rb`'s own storage.
pub fn rb_gpu(rb: GLuint) -> u64 {
    use yakogl::gl::context;
    use yakogl::gl::names::{self, Kind};
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Renderbuffer, rb).expect("a renderbuffer name");
    c.renderbuffer_object(slot).expect("a renderbuffer").mem.gpu
}

/// The image of samples of the `w` x `h` 4x colour renderbuffer `rb`: its
/// own storage (`vivante::ms_colour`, one SUPER_TILED level of 2 x 2 samples
/// a pixel) and that level's layout. Fails when the storage is shorter, as
/// linear rows of the pixels would be.
pub fn samples_of_sized(rb: GLuint, (w, h): (u32, u32)) -> (u64, yakogl::vivante::ms_colour::Layout) {
    use yakogl::gl::context;
    use yakogl::gl::names::{self, Kind};
    let l = yakogl::vivante::ms_colour::layout_of(w, h, GLES_SURF_RGBA8888).expect("a layout of samples");
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Renderbuffer, rb).expect("a renderbuffer name");
    let m = c.renderbuffer_object(slot).expect("a renderbuffer").mem;
    assert!(m.gpu != 0 && m.size >= l.bytes as usize, "{w}x{h}: the renderbuffer's storage holds its samples");
    assert_eq!(m.gpu % u64::from(l.align), 0, "{w}x{h}: on the layout's alignment");
    (m.gpu, l)
}

/// [`samples_of_sized`] of a `SIZE` x `SIZE` renderbuffer: the address.
pub fn samples_of(rb: GLuint) -> u64 {
    samples_of_sized(rb, (SIZE, SIZE)).0
}

/// The draw `s` was handed over as a 4x draw into the renderbuffer's own
/// samples at `own`: four samples, the back end's layout, that address.
pub fn assert_in_place(s: &Seen, own: u64, what: &str) {
    assert_eq!((s.samples, s.tiled, s.targets[0].0), (4, true, own), "{what}: drawn in the renderbuffer's own samples");
}

/// Every depth surface the register writes `w` name (both pipes; address 0
/// is a draw with no depth image) is one of `storages`, and all of those
/// are named: the depth is drawn in its renderbuffer's own storage and in
/// no other surface.
pub fn assert_depth_drawn_in(w: &[(u32, u32)], storages: &[u64], what: &str) {
    let at: Vec<u64> = w
        .iter()
        .filter(|(r, v)| (*r == pe_pipe_depth_addr(0) || *r == pe_pipe_depth_addr(1)) && *v != 0)
        .map(|(_, v)| u64::from(*v))
        .collect();
    assert!(at.iter().all(|a| storages.contains(a)), "{what}: depth surfaces {at:x?}, not all of {storages:x?}");
    assert!(storages.iter().all(|s| at.contains(s)), "{what}: depth surfaces {at:x?}, not every one of {storages:x?}");
}
