// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A 4x framebuffer object of the GC7000UL (i.MX8MP) whose colour and depth
//! renderbuffers differ in size, drawn and resolved with `glBlitFramebuffer`
//! into a single-sample FBO, through the GL API into the Vivante back end
//! (item gc-msaa-mixed-size-tests).
//!
//! HOST-ONLY: the real `yakogl_backend_vivante` runs on host memory behind a
//! stand-in OSAL whose GPU model averages the samples of a 4x scratch; no
//! pixel is rendered by hardware, so what is asserted is what the harness can
//! observe: completeness, the sizes the back end was given for the draw
//! (`GlesDraw::target_w/h`, `ds_w/h`, 4 samples), the pixels `glReadPixels`
//! returns, the destination allocation byte by byte, and the RS resolve
//! words. How the hardware picks the samples is a board fact.
//!
//! ES 3.0 4.4.4 has no size rule: the framebuffer is complete, and drawing
//! and resolving are limited to the intersection of the attachments
//! (`framebuffer::fb_extent`, `clip_to_extent`: the smallest width and the
//! smallest height). The single-sample destination is owned tiled storage
//! (`vivante::owned`): one TILED level, read where the draw into it says. Sizes
//! include ones that are not multiples of the RS resolve size (16x4), as
//! dEQP's 119x131 (tests/es3_msaa_gc_pad.rs).
//!
//! The harness is that of `tests/common/gc_msaa_model.rs` (read its module
//! doc). The model's 4x scratch is the colour attachment's size
//! (`Platform::extent`).
//!
//! Every test needs `msaa-fbo`; without it the file has no tests.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_mixed_size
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

/* ---- msaa-fbo: attachments of different sizes ------------------------------------ */

const RED8: [u8; 4] = [255, 0, 0, 255];
const BLACK8: [u8; 4] = [0, 0, 0, 255];
const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
/// What a destination holds before the blit; a byte that is still this
/// afterwards was not written.
const SENTINEL: u8 = 0x5a;

fn near(got: [u8; 4], want: [u8; 4]) -> bool {
    got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 1)
}

/// The colour of pixel (`x`, `y`) of the drawn pattern: distinct per pixel.
fn pat(x: u32, y: u32) -> [u8; 4] {
    [(x * 7 % 251) as u8, (y * 5 % 251) as u8, 100, 255]
}

/// Every sample of pixel (x, y) holds `pat(x, y)`.
fn pattern() -> Layer {
    Layer::Paint(Box::new(|sx, sy| Some(pat(sx / 2, sy / 2))))
}

/// A bound framebuffer with a `cw` x `ch` RGBA8 colour renderbuffer and, when
/// `depth` is a size, a `dw` x `dh` DEPTH_COMPONENT24 renderbuffer, both of
/// `samples`. Complete; the renderbuffers keep their count.
fn sized_fbo(samples: GLsizei, (cw, ch): (u32, u32), depth: Option<(u32, u32)>) -> GLuint {
    let mut fb = 0;
    // SAFETY: plain GL calls on names this test makes.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    let attach = |format: GLenum, point: GLenum, w: u32, h: u32| {
        let mut rb = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, format, w as GLsizei, h as GLsizei);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, point, GL_RENDERBUFFER, rb);
        }
        assert_eq!(err(), GL_NO_ERROR, "{w}x{h} at {samples}");
        assert_eq!(rb_samples(rb), samples, "{w}x{h}: the renderbuffer keeps its real count");
    };
    attach(GL_RGBA8, GL_COLOR_ATTACHMENT0, cw, ch);
    if let Some((dw, dh)) = depth {
        attach(GL_DEPTH_COMPONENT24, GL_DEPTH_ATTACHMENT, dw, dh);
    }
    // SAFETY: a plain GL call.
    let status = unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) };
    assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "colour {cw}x{ch}, depth {depth:?}");
    fb
}

/// Draw the whole-viewport quad in the bound framebuffer, the viewport the
/// colour size; what the back end got for it.
fn draw_whole((w, h): (u32, u32), rgba: [f32; 4]) -> Seen {
    let quad = [-1.0f32, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];
    colour_program(rgba);
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL calls; `quad` outlives the finish.
    unsafe {
        glViewport(0, 0, w as GLsizei, h as GLsizei);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, quad.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
    let s = SEEN.lock().unwrap().iter().rev().find(|s| s.draws).cloned();
    s.expect("the draw reached the back end")
}

/// The allocation holding `gpu`: its base and length.
fn allocation_of(gpu: u64) -> (u64, usize) {
    with_platform(|p| {
        let (&base, a) = p.allocs.range(..=gpu).next_back().expect("an address in no allocation");
        (base, a.len() * 8)
    })
}

fn fill_allocation(base: u64, len: usize, v: u8) {
    with_platform(|p| bytes(p, base, len).fill(v));
}

fn snapshot(base: u64, len: usize) -> Vec<u8> {
    with_platform(|p| bytes(p, base, len).to_vec())
}

/// Where a single-sampled `w` x `h` RGBA8 colour renderbuffer's pixels lie in
/// its storage, as the draw `t` into it was told (`GlesDraw::target_tiled`,
/// `target_pitch`): the layout, its row in bytes and the storage's bytes.
/// It is one TILED level of `vivante::owned`; anything else fails.
fn storage_of(t: &Seen, (w, h): (u32, u32)) -> (Layout, u32, u32) {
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
fn wrong_bytes(
    all: &[u8],
    start: usize,
    (layout, stride): (Layout, u32),
    (w, h): (u32, u32),
    want: impl Fn(u32, u32) -> Option<[u8; 4]>,
) -> Vec<(usize, Option<(u32, u32)>, u8, u8)> {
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
    let bytes = all.iter().zip(must).enumerate();
    bytes.filter(|(_, (b, m))| b.abs_diff(m.1) > 1).map(|(i, (b, m))| (i, m.0, *b, m.1)).take(8).collect()
}

/// A 4x FBO of colour `c` and depth `d`, drawn with [`pattern`] and resolved
/// by `glBlitFramebuffer(0, 0, c, 0, 0, c)` into a single-sample FBO of the
/// colour size whose storage holds [`SENTINEL`]. Checked: completeness, the
/// sizes the back end was given, the pixels (the intersection `c` ∩ `d` is
/// the pattern, the rest stays [`SENTINEL`]), the destination's allocation
/// byte by byte, the 4x colour storage's allocation past its last row, and
/// that every RS resolve stays inside the colour scratch and storage.
fn mixed_case(c: (u32, u32), d: (u32, u32)) {
    let (iw, ih) = (c.0.min(d.0), c.1.min(d.1));
    let what = format!("colour {}x{}, depth {}x{}", c.0, c.1, d.0, d.1);
    on_gc7000(|| {
        with_platform(|p| {
            p.extent = Some(c);
            p.pad_garbage = Some([0x11, 0x22, 0x33, 0x44]);
        });
        let mark = kicked();
        let src = sized_fbo(4, c, Some(d));
        // SAFETY: plain GL calls.
        unsafe {
            glClearColor(0.0, 0.0, 0.0, 1.0);
            glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
        }
        expect_layers([all(BLACK8), pattern()]);
        let s = draw_whole(c, RED);
        assert_eq!(s.samples, 4, "{what}: the draw keeps 4 samples");
        assert_eq!(s.size, c, "{what}: the frame attachment's own size");
        assert_eq!(s.ds_size, d, "{what}: the depth plane's own size");
        with_platform(|p| {
            assert!(p.model_errors.is_empty(), "{what}: the GPU model: {:?}", p.model_errors);
            assert!(p.layers.is_empty(), "{what}: {} queued 4x draws were not made", p.layers.len());
        });
        let (colour_gpu, _) = s.targets[0];
        let (scratch,) = {
            let d = with_platform(|p| p.ms_draws.clone());
            (*d.last().expect("a 4x draw"),)
        };

        /* the destination: a draw tells where its storage is; the whole
         * allocation is then filled with the guard byte */
        let dst = sized_fbo(0, c, None);
        let t = draw_whole(c, GREEN);
        assert_eq!(t.samples, 1);
        let (dbase, dlen) = allocation_of(t.targets[0].0);
        fill_allocation(dbase, dlen, SENTINEL);
        let (dlayout, dstride, dbytes) = storage_of(&t, c);
        assert!(t.targets[0].0 - dbase + u64::from(dbytes) <= dlen as u64, "{what}: the destination fits");

        /* the 4x colour's storage (linear rows in both states): guard everything, then the resolve writes it again */
        assert!(!s.tiled, "{what}: a multisampled renderbuffer's storage is not owned");
        let (cbase, clen) = allocation_of(colour_gpu);
        let cstride = u64::from(((c.0 + 1) & !1) * 4);
        let cend = colour_gpu + cstride * u64::from(c.1);
        assert!(cend <= cbase + clen as u64, "{what}: the colour storage fits its allocation");
        let tail = (cend - cbase) as usize;
        fill_allocation(cend, clen - tail, SENTINEL);
        let (sbase, slen) = allocation_of(scratch);

        // SAFETY: plain GL calls on names this test made.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, src);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst);
            glReadBuffer(GL_COLOR_ATTACHMENT0);
            clear_errors();
            glBlitFramebuffer(
                0,
                0,
                c.0 as GLint,
                c.1 as GLint,
                0,
                0,
                c.0 as GLint,
                c.1 as GLint,
                GL_COLOR_BUFFER_BIT,
                GL_NEAREST,
            );
        }
        assert_eq!(err(), GL_NO_ERROR, "{what}: the blit");
        // SAFETY: a plain GL call.
        unsafe { glFinish() };

        /* the pixels */
        let (w, h) = c;
        let mut px = vec![0u8; (w * h * 4) as usize];
        // SAFETY: room for w x h RGBA8 pixels.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, dst);
            glReadPixels(0, 0, w as GLsizei, h as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
        }
        assert_eq!(err(), GL_NO_ERROR);
        let mut bad = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let got: [u8; 4] = px[i..i + 4].try_into().unwrap();
                let want = if x < iw && y < ih { pat(x, y) } else { [SENTINEL; 4] };
                if !near(got, want) && bad.len() < 8 {
                    bad.push((x, y, got, want));
                }
            }
        }
        assert!(bad.is_empty(), "{what}: intersection {iw}x{ih}: (x, y, got, want) {bad:?}");

        /* the destination allocation: the intersection and not a byte else */
        let all = snapshot(dbase, dlen);
        let wrong = wrong_bytes(&all, (t.targets[0].0 - dbase) as usize, (dlayout, dstride), c, |x, y| {
            let [r, g, b, a] = pat(x, y);
            (x < iw && y < ih).then_some([b, g, r, a])
        });
        assert!(wrong.is_empty(), "{what}: destination (offset, pixel, got, want) {wrong:?}");

        /* the 4x colour's storage: nothing past its last row */
        let after = snapshot(cend, clen - tail);
        assert!(after.iter().all(|&b| b == SENTINEL), "{what}: a write past the colour storage's last row");

        /* the RS resolves: source in the scratch, destination in the storage, window the colour's */
        for (rsrc, rdst, _, rstride, win) in resolve_words(mark) {
            let (rw, rh) = (win & 0xffff, win >> 16);
            assert!(
                rw <= 2 * ((w + 15) & !15) && rh <= 2 * ((h + 3) & !3),
                "{what}: window {rw}x{rh} samples past the colour's"
            );
            assert!(
                u64::from(rsrc) >= sbase && u64::from(rsrc) < sbase + slen as u64,
                "{what}: source {rsrc:#x} outside the scratch"
            );
            let dest = u64::from(rdst);
            let (b, l) = allocation_of(dest);
            assert!(
                dest + u64::from(rstride) * u64::from(rh / 2) <= b + l as u64,
                "{what}: resolve destination {dest:#x} runs past its allocation"
            );
        }
    });
}

/// Depth smaller than colour on both axes, neither a multiple of 16x4.
#[test]
fn depth_smaller_on_both_axes() {
    mixed_case((119, 131), (64, 40));
}

/// Colour smaller than depth (dEQP's 40x40 under 119x131).
#[test]
fn colour_smaller_on_both_axes() {
    mixed_case((40, 40), (119, 131));
}

/// Each attachment is smaller on one axis: the intersection is the smaller of each.
#[test]
fn each_attachment_smaller_on_one_axis() {
    mixed_case((119, 40), (40, 131));
    mixed_case((40, 131), (119, 40));
}

/// Aligned colour, an odd-sized depth below it.
#[test]
fn aligned_colour_odd_depth() {
    mixed_case((32, 32), (17, 5));
}

/// Odd colour, an aligned depth above it.
#[test]
fn odd_colour_aligned_depth() {
    mixed_case((17, 5), (32, 32));
}

/// A pixel-wide depth: the intersection is one column.
#[test]
fn one_pixel_wide_intersection() {
    mixed_case((33, 9), (1, 64));
}
