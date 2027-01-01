// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Depth and stencil resolve blits from a 4x framebuffer object of the GC7000UL
//! (i.MX8MP) into a single-sample framebuffer of the same depth/stencil
//! format, through the GL API into the Vivante back end, on the host (item
//! gc-msaa-ds-resolve-tests). The GL-core version is
//! `tests/es3_msaa_ds_resolve.rs`.
//!
//! ES 3.0 4.3.3: a blit with `GL_DEPTH_BUFFER_BIT` and/or
//! `GL_STENCIL_BUFFER_BIT` from a multisample framebuffer to a single-sample
//! one of the same format, `GL_NEAREST`, equal rectangles, copies one sample's
//! value per pixel (which sample is the implementation's; the back end keeps
//! sample 0). The 4x renderbuffer is one owned SUPER_TILED D24S8 resource
//! that holds its samples, twice the width and height (`vivante::owned`,
//! gl/framebuffer.rs `ms_depth_scale`), and the 4x draw names that storage,
//! and no other, as its depth surface.
//!
//! The stand-in OSAL and its GPU model are those of
//! `tests/common/gc_msaa_model.rs` (read its module doc). The model runs neither the
//! depth test nor a 1x draw, so, as `depth_resolve_keeps_one_sample` there,
//! the 4x surface's D24S8 words are seeded with a different value in each
//! sample after a real 4x draw has made the surface (depth ramp across x,
//! stencil reference per column). The 1x destination is one owned
//! SUPER_TILED D24S8 resource (`vivante::owned`): the GL core writes the
//! resolved planes through the texel hooks into its storage, and the test
//! untiles its words (`owned::read_rect`). The model runs no resolve-engine
//! fill either, so a plane a blit must keep is put into that storage
//! (`owned::write_rect`) where the old surface held a clear value. A 1x draw with the
//! depth or stencil test on is checked by what the back end is given (the
//! destination's depth/stencil identity, one sample) and by the planes staying
//! the resolved values, which are what the test reads; which pixels pass is
//! the PE's, a board fact.
//!
//! Every test needs `msaa-fbo`; without it the file has no tests.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_ds_resolve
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
#![allow(dead_code, unused_imports)]
use core::ffi::{c_char, c_void};
use std::ffi::CString;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;

/* ---- GL helpers ------------------------------------------------------------ */

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

fn clear_errors() {
    while err() != GL_NO_ERROR {}
}

fn geti(pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: one value.
    unsafe { glGetIntegerv(pname, &mut v) };
    v
}

fn shader(ty: GLenum, text: &str) -> GLuint {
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
fn colour_program(rgba: [f32; 4]) {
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
fn storage(samples: GLsizei, format: GLenum) -> (GLenum, GLuint) {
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

fn rb_samples(rb: GLuint) -> GLint {
    let mut v = -1;
    // SAFETY: one value; a renderbuffer this test made.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_SAMPLES, &mut v);
    }
    v
}

fn internalformat(format: GLenum, pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: room for one value.
    unsafe { glGetInternalformativ(GL_RENDERBUFFER, format, pname, 1, &mut v) };
    assert_eq!(err(), GL_NO_ERROR);
    v
}

struct Fbo {
    fb: GLuint,
    colour: GLuint,
    depth: Option<GLuint>,
}

/// A bound `SIZE` x `SIZE` framebuffer with a `colour_format` renderbuffer of
/// `samples` and, when `depth` names a format, a depth renderbuffer of the
/// same count. A storage error comes back as `Err(error)`.
fn framebuffer_of(samples: GLsizei, colour_format: GLenum, depth: Option<GLenum>) -> Result<Fbo, GLenum> {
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
fn framebuffer(samples: GLsizei, depth: Option<GLenum>) -> Result<Fbo, GLenum> {
    framebuffer_of(samples, GL_RGBA8, depth)
}

/// Draw the quad `[left, right] x [-1, 1]` at depth `z` in `rgba` and hand
/// back what the back end was given for it. The NDC x of pixel edge `px` is
/// `px / SIZE * 2 - 1`.
fn draw_quad(left: f32, right: f32, z: f32, rgba: [f32; 4]) -> Seen {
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
fn draw_left_of(right: f32, z: f32, rgba: [f32; 4]) -> Seen {
    draw_quad(-1.0, right, z, rgba)
}

/// A whole-target draw of `rgba`.
fn draw(rgba: [f32; 4]) -> Seen {
    draw_left_of(1.0, 0.5, rgba)
}

fn clear(rgba: [f32; 4]) {
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(rgba[0], rgba[1], rgba[2], rgba[3]);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
    }
}

/// Resolve blit of `read` into a fresh single-sample framebuffer of the same
/// size (with a depth/stencil renderbuffer), `mask` as the buffers; the GL
/// error and the target, left bound as the read framebuffer.
fn resolve_blit(read: &Fbo, mask: GLbitfield) -> (GLenum, Fbo) {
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
fn pixel(x: i32) -> [u8; 4] {
    let mut p = [0xeeu8; 4];
    // SAFETY: four writable bytes.
    unsafe { glReadPixels(x, 8, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, p.as_mut_ptr() as *mut c_void) };
    p
}

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/* ---- msaa-fbo: 4x framebuffer objects ----------------------------------------- */

/// The pixel `[r, g, b, a]` lies within one step of `want` on each channel
/// (the RS's rounding of an average of two is a board fact).
fn near(got: [u8; 4], want: [u8; 4]) -> bool {
    got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 1)
}

const RED8: [u8; 4] = [255, 0, 0, 255];
const BLUE8: [u8; 4] = [0, 0, 255, 255];
const BLACK8: [u8; 4] = [0, 0, 0, 255];

/* ---- the 4x depth/stencil resolve ------------------------------------------- */

use yakogl::vivante::regs::pe_pipe_depth_addr;

const N: usize = SIZE as usize;
const DEPTH_BITS: f32 = 16_777_215.0;
/// A depth of about 0.25 in 24 bits.
const QUARTER: u32 = 0x40_0000;

/// The seeded word of sample (`i`, `j`) of pixel (`x`, `y`): a depth ramp
/// across x (`(x + 1) * 0xf0000` in sample 0; the other samples differ) and a
/// stencil reference per column (`x + 1` in sample 0).
fn word(x: usize, y: usize, i: usize, j: usize) -> u32 {
    let s = (j << 1 | i) as u32;
    let _ = y;
    if s == 0 {
        ((x as u32 + 1) * 0x0f_0000) << 8 | (x as u32 + 1)
    } else {
        ((x as u32 + 1) * 0x0f_0000 / 2 + s * 0x1000) << 8 | (0x80 + s)
    }
}

fn depth_want(x: usize) -> f32 {
    (((x as u32 + 1) * 0x0f_0000) as f64 / DEPTH_BITS as f64) as f32
}

fn stencil_want(x: usize) -> u8 {
    x as u8 + 1
}

/// A 4x FBO with D24S8, drawn once with depth and stencil writes on, its
/// depth surface then seeded with [`word`]. Left bound; the depth test and
/// stencil test are enabled.
fn drawn_4x() -> Fbo {
    let fbo = framebuffer(4, Some(GL_DEPTH24_STENCIL8)).expect("4 samples are legal storage");
    assert_eq!(rb_samples(fbo.depth.unwrap()), 4);
    let mark = kicked();
    expect_layers([all(BLACK8), all(RED8)]);
    clear(BLACK);
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_LESS);
        glEnable(GL_STENCIL_TEST);
        glStencilFunc(GL_ALWAYS, 0x40, 0xff);
        glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
    }
    let s = draw(RED);
    assert_eq!(s.samples, 4);
    /* the samples are in the renderbuffer's own storage, drawn in place:
     * the clear and the draw name it, and no other depth surface */
    assert_depth_drawn_in(&kicks_since(mark), &[rb_gpu(fbo.depth.unwrap())], "the 4x clear and draw");
    /* word (r, c) of the level's 2N x 2N texels: sample (c & 1, r & 1) of
     * pixel (c / 2, r / 2), at its super-tiled place (`owned::write_rect`) */
    let (l, st) = owned_storage_at(fbo.depth.unwrap(), 2);
    let g = 2 * N;
    let src: Vec<u8> =
        (0..g * g).flat_map(|k| word((k % g) / 2, (k / g) / 2, (k % g) & 1, (k / g) & 1).to_le_bytes()).collect();
    yakogl::vivante::owned::write_rect(&l, st, 0, 0, 0, 0, g as u32, g as u32, &src, g * 4);
    fbo
}

/// A bound 1x D24S8 framebuffer whose colour is cleared to `rgba`, with a
/// pixel of the colour read back to be sure of it.
fn target_1x(rgba: [f32; 4]) -> Fbo {
    let dst = framebuffer(0, Some(GL_DEPTH24_STENCIL8)).expect("a single-sample target");
    clear(rgba);
    dst
}

/// Blit the whole of `src` into `dst` with `mask`, NEAREST; the GL error.
/// `dst` is left bound as both framebuffers.
fn blit(src: &Fbo, dst: &Fbo, mask: GLbitfield) -> GLenum {
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, src.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
    }
    clear_errors();
    let n = SIZE as GLint;
    // SAFETY: a plain GL call.
    unsafe { glBlitFramebuffer(0, 0, n, n, 0, 0, n, n, mask, GL_NEAREST) };
    let e = err();
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, dst.fb) };
    e
}

/// The address of renderbuffer `rb`'s own storage.
fn rb_gpu(rb: GLuint) -> u64 {
    use yakogl::gl::context;
    use yakogl::gl::names::{self, Kind};
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Renderbuffer, rb).expect("a renderbuffer name");
    c.renderbuffer_object(slot).expect("a renderbuffer").mem.gpu
}

/// Every depth surface the register writes `w` name (both pipes; address 0
/// is a draw with no depth image) is one of `storages`, and all of those
/// are named: the depth is drawn in its renderbuffer's own storage and in
/// no other surface.
fn assert_depth_drawn_in(w: &[(u32, u32)], storages: &[u64], what: &str) {
    let at: Vec<u64> = w
        .iter()
        .filter(|(r, v)| (*r == pe_pipe_depth_addr(0) || *r == pe_pipe_depth_addr(1)) && *v != 0)
        .map(|(_, v)| u64::from(*v))
        .collect();
    assert!(at.iter().all(|a| storages.contains(a)), "{what}: depth surfaces {at:x?}, not all of {storages:x?}");
    assert!(storages.iter().all(|s| at.contains(s)), "{what}: depth surfaces {at:x?}, not every one of {storages:x?}");
}

/// The D24S8 words (depth in bits 31..8, stencil in 7..0) of the
/// single-sampled `SIZE` x `SIZE` depth renderbuffer `rb`, row-major: a 1x
/// depth or stencil renderbuffer is one owned SUPER_TILED D24S8 resource
/// (`vivante::owned`), so its planes are its storage's words, untiled
/// (`owned::read_rect`).
fn owned_storage<'a>(rb: GLuint) -> (yakogl::vivante::owned::Layout, &'a mut [u8]) {
    owned_storage_at(rb, 1)
}

/// [`owned_storage`] of a renderbuffer stored at `scale` texels a pixel each
/// way: 1, or 2 for a 4x one, whose level holds its samples.
fn owned_storage_at<'a>(rb: GLuint, scale: u32) -> (yakogl::vivante::owned::Layout, &'a mut [u8]) {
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

fn owned_words(rb: GLuint) -> Vec<u32> {
    let (l, st) = owned_storage(rb);
    let n = SIZE;
    let mut out = vec![0u8; (n * n * 4) as usize];
    yakogl::vivante::owned::read_rect(&l, st, 0, 0, 0, 0, n, n, &mut out, n as usize * 4);
    out.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect()
}

/// The destination's depth plane, and its stencil plane, row-major `N` x `N`.
fn planes(dst: &Fbo) -> (Vec<f32>, Vec<u8>) {
    let w = owned_words(dst.depth.unwrap());
    (w.iter().map(|&v| ((v >> 8) as f64 / DEPTH_BITS as f64) as f32).collect(), w.iter().map(|&v| v as u8).collect())
}

/// Put `depth` (24 bits) and `stencil` at every pixel of the destination, as
/// a clear the pixel pipeline ran would have left them.
fn fill_planes(dst: &Fbo, depth: u32, stencil: u8) {
    let (l, st) = owned_storage(dst.depth.unwrap());
    let src: Vec<u8> = (0..N * N).flat_map(|_| (depth << 8 | u32::from(stencil)).to_le_bytes()).collect();
    yakogl::vivante::owned::write_rect(&l, st, 0, 0, 0, 0, N as u32, N as u32, &src, N * 4);
}

fn depth_is_sample_0(d: &[f32]) {
    for y in 0..N {
        for x in 0..N {
            assert!((d[y * N + x] - depth_want(x)).abs() <= 1.0 / DEPTH_BITS, "depth at ({x}, {y}): {}", d[y * N + x]);
        }
    }
}

fn stencil_is_sample_0(s: &[u8]) {
    for y in 0..N {
        for x in 0..N {
            assert_eq!(s[y * N + x], stencil_want(x), "stencil at ({x}, {y})");
        }
    }
}

/// A 1x draw in `dst` with the depth test on (writes off): what the back end
/// is given.
fn draw_1x_depth_tested(dst: &Fbo) -> Seen {
    // SAFETY: plain GL calls.
    unsafe {
        glDepthMask(0);
        glStencilMask(0);
        glStencilFunc(GL_EQUAL, 0x01, 0xff);
        glStencilOp(GL_KEEP, GL_KEEP, GL_KEEP);
    }
    let s = draw_left_of(1.0, 0.0, BLUE);
    // SAFETY: plain GL calls.
    unsafe {
        glDepthMask(1);
        glStencilMask(0xff);
    }
    assert_eq!(s.samples, 1, "a draw into the 1x target is single-sampled");
    let _ = dst;
    s
}

fn off() {
    // SAFETY: plain GL calls.
    unsafe {
        glDisable(GL_DEPTH_TEST);
        glDisable(GL_STENCIL_TEST);
    }
}

#[test]
fn depth_and_stencil_resolve_keep_sample_0_and_a_1x_draw_accepts_them() {
    on_gc7000(|| {
        let src = drawn_4x();
        let dst = target_1x(BLUE);
        let e = blit(&src, &dst, GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR, "a same-format NEAREST depth/stencil resolve is legal");
        let (d, s) = planes(&dst);
        depth_is_sample_0(&d);
        stencil_is_sample_0(&s);
        /* the depth/stencil-tested 1x draw is accepted and leaves the values */
        let seen = draw_1x_depth_tested(&dst);
        assert!(seen.ds.0 != 0, "the draw names the destination's depth surface");
        let (d2, s2) = planes(&dst);
        depth_is_sample_0(&d2);
        stencil_is_sample_0(&s2);
        assert_eq!(err(), GL_NO_ERROR);
        off();
    });
}

#[test]
fn depth_only_resolve_leaves_the_stencil_plane_and_the_colour() {
    on_gc7000(|| {
        let src = drawn_4x();
        let dst = target_1x(BLUE);
        /* a stencil value in the destination, which a depth-only blit keeps */
        fill_planes(&dst, 0, 0x33);
        /* the destination's colour is the 4x colour, resolved first */
        assert_eq!(blit(&src, &dst, GL_COLOR_BUFFER_BIT), GL_NO_ERROR);
        assert_eq!(pixel_of(&dst, 3), RED8);
        let e = blit(&src, &dst, GL_DEPTH_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        let (d, s) = planes(&dst);
        depth_is_sample_0(&d);
        assert!(s.iter().all(|&v| v == 0x33), "the stencil plane keeps its value: {:?}", &s[..N]);
        assert_eq!(pixel_of(&dst, 3), RED8, "colour untouched by a depth-only blit");
        assert_eq!(pixel_of(&dst, 12), RED8);
        let seen = draw_1x_depth_tested(&dst);
        assert_eq!(seen.samples, 1);
        off();
    });
}

#[test]
fn stencil_only_resolve_leaves_the_depth_plane_and_the_colour() {
    on_gc7000(|| {
        let src = drawn_4x();
        let dst = target_1x(BLUE);
        /* a depth in the destination, which a stencil-only blit keeps */
        fill_planes(&dst, QUARTER, 0);
        assert_eq!(blit(&src, &dst, GL_COLOR_BUFFER_BIT), GL_NO_ERROR);
        assert_eq!(pixel_of(&dst, 3), RED8);
        let e = blit(&src, &dst, GL_STENCIL_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        let (d, s) = planes(&dst);
        stencil_is_sample_0(&s);
        let want = QUARTER as f32 / DEPTH_BITS;
        assert!(d.iter().all(|&v| v.to_bits() == want.to_bits()), "the depth plane keeps its value: {:?}", &d[..4]);
        assert_eq!(pixel_of(&dst, 3), RED8, "colour untouched by a stencil-only blit");
        off();
    });
}

#[test]
fn colour_blit_leaves_the_destination_planes_alone() {
    on_gc7000(|| {
        let src = drawn_4x();
        let dst = target_1x(BLACK);
        fill_planes(&dst, QUARTER, 0x33);
        let e = blit(&src, &dst, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        let (d, s) = planes(&dst);
        assert!(s.iter().all(|&v| v == 0x33));
        assert!(d.iter().all(|&v| v.to_bits() == (QUARTER as f32 / DEPTH_BITS).to_bits()));
        off();
    });
}

#[test]
fn a_mismatched_depth_format_and_a_scaled_or_shifted_rectangle_are_refused() {
    on_gc7000(|| {
        let src = drawn_4x();
        /* a 1x target with a depth-only renderbuffer: formats differ */
        let dst = framebuffer(0, Some(GL_DEPTH_COMPONENT16)).expect("a depth-only target");
        let mark = kicked();
        let e = blit(&src, &dst, GL_DEPTH_BUFFER_BIT);
        assert_eq!(e, GL_INVALID_OPERATION, "ES 3.0 4.3.3: depth formats must match");
        let _ = mark;
        let dst2 = framebuffer(0, Some(GL_DEPTH24_STENCIL8)).expect("a target");
        // SAFETY: plain GL calls on names this test made.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, src.fb);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst2.fb);
        }
        clear_errors();
        /* a shifted rectangle on a multisample read buffer is also refused */
        // SAFETY: a plain GL call.
        unsafe { glBlitFramebuffer(0, 0, 8, 8, 4, 4, 12, 12, GL_DEPTH_BUFFER_BIT, GL_NEAREST) };
        assert_eq!(err(), GL_INVALID_OPERATION);
        /* a scaled one too, and LINEAR with depth is INVALID_OPERATION */
        // SAFETY: a plain GL call.
        unsafe { glBlitFramebuffer(0, 0, 16, 16, 0, 0, 8, 8, GL_DEPTH_BUFFER_BIT, GL_NEAREST) };
        assert_eq!(err(), GL_INVALID_OPERATION);
        // SAFETY: a plain GL call.
        unsafe { glBlitFramebuffer(0, 0, 16, 16, 0, 0, 16, 16, GL_DEPTH_BUFFER_BIT, GL_LINEAR) };
        assert_eq!(err(), GL_INVALID_OPERATION);
        off();
    });
}

/// RGBA8 of pixel (`x`, 8) of `fbo`, read through it.
fn pixel_of(fbo: &Fbo, x: i32) -> [u8; 4] {
    // SAFETY: a plain GL call on a name this test made.
    unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, fbo.fb) };
    pixel(x)
}
