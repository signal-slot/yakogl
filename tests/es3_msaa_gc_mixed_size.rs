// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A 4x framebuffer object of the GC7000UL (i.MX8MP) whose colour and depth
//! renderbuffers differ in size, drawn and resolved with `glBlitFramebuffer`
//! into a single-sample FBO, through the GL API into the Vivante back end
//! (item gc-msaa-mixed-size-tests).
//!
//! HOST-ONLY: the real `yakogl_backend_vivante` runs on host memory behind a
//! stand-in OSAL whose GPU model averages the samples of a 4x image; no
//! pixel is rendered by hardware, so what is asserted is what the harness can
//! observe: completeness, the sizes the back end was given for the draw
//! (`GlesDraw::target_w/h`, `ds_w/h`, 4 samples), that the colour is drawn in
//! the renderbuffer's own samples, the pixels `glReadPixels` returns, the
//! destination allocation byte by byte, and the RS resolve words of the
//! blit. How the hardware picks the samples is a board fact.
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
//! doc). The model's image of samples is the colour attachment's size
//! (`Platform::extent`): the colour renderbuffer's own storage, which holds
//! its samples and is averaged only by the blit, into a temporary.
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
use core::ffi::c_void;
use yakogl::backend::GLES_SURF_RGBA8888;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::vivante::ms_colour;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;
#[path = "common/gc_msaa_gl.rs"]
mod gc_msaa_gl;
use gc_msaa_gl::*;

/* ---- msaa-fbo: attachments of different sizes ------------------------------------ */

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

/// A 4x FBO of colour `c` and depth `d`, drawn with [`pattern`] and resolved
/// by `glBlitFramebuffer(0, 0, c, 0, 0, c)` into a single-sample FBO of the
/// colour size whose storage holds [`SENTINEL`]. Checked: completeness, the
/// sizes the back end was given, the pixels (the intersection `c` ∩ `d` is
/// the pattern, the rest stays [`SENTINEL`]), the destination's allocation
/// byte by byte, that the blit leaves the colour's samples as they were, and
/// that the one RS resolve, the blit's, reads inside the colour's own storage
/// and writes the destination's image when the intersection is the engine's
/// window (`ms_colour::direct_window`), else a temporary, neither storage.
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
        let l = ms_colour::layout_of(c.0, c.1, GLES_SURF_RGBA8888).expect("a layout of samples");
        assert!(s.tiled, "{what}: the colour renderbuffer's storage holds its samples");
        let drawn = with_platform(|p| p.ms_draws.clone());
        assert_eq!(drawn, [colour_gpu, colour_gpu], "{what}: the clear and the draw, in the storage");
        assert_eq!(yakogl::vivante::msaa_fbo::slots(), 0, "{what}: no scratch");
        assert!(resolve_words(mark).is_empty(), "{what}: nothing is resolved with the draw");

        /* the destination: a draw tells where its storage is; the whole
         * allocation is then filled with the guard byte */
        let dst = sized_fbo(0, c, None);
        let t = draw_whole(c, GREEN);
        assert_eq!(t.samples, 1);
        let (dbase, dlen) = allocation_of(t.targets[0].0);
        fill_allocation(dbase, dlen, SENTINEL);
        let (dlayout, dstride, dbytes) = storage_of(&t, c);
        assert!(t.targets[0].0 - dbase + u64::from(dbytes) <= dlen as u64, "{what}: the destination fits");

        /* the 4x colour's storage: the whole image of samples, in one allocation */
        let (cbase, clen) = allocation_of(colour_gpu);
        assert!(colour_gpu + u64::from(l.bytes) <= cbase + clen as u64, "{what}: the samples fit their allocation");
        let samples_before = snapshot(cbase, clen);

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
        /* written straight into the destination when the intersection is
         * the engine's window; its padding inside the window is then the
         * engine's */
        let direct = direct_window_of(c, c, (0, 0, iw, ih));
        let image = (t.targets[0].0 - dbase) as usize;
        let wrong = wrong_bytes_outside(&all, image, (dlayout, dstride), c, direct, |x, y| {
            let [r, g, b, a] = pat(x, y);
            (x < iw && y < ih).then_some([b, g, r, a])
        });
        assert!(wrong.is_empty(), "{what}: destination (offset, pixel, got, want) {wrong:?}");

        /* the 4x colour's storage: the blit wrote none of it */
        assert!(snapshot(cbase, clen) == samples_before, "{what}: the blit changed the colour's samples");

        /* the RS resolve: the blit's one, source in the samples, destination a temporary, window the colour's */
        let rs = resolve_words(mark);
        assert_eq!(rs.len(), 1, "{what}: one resolve, the blit's: {rs:x?}");
        for (rsrc, rdst, _, rstride, win) in rs {
            let (rw, rh) = (win & 0xffff, win >> 16);
            assert!(
                rw <= 2 * ((w + 15) & !15) && rh <= 2 * ((h + 3) & !3),
                "{what}: window {rw}x{rh} samples past the colour's"
            );
            assert!(
                u64::from(rsrc) >= colour_gpu && u64::from(rsrc) < colour_gpu + u64::from(l.bytes),
                "{what}: source {rsrc:#x} outside the colour's samples"
            );
            let dest = u64::from(rdst);
            if let Some(win) = direct {
                assert_eq!(dest, t.targets[0].0, "{what}: straight into the destination's image");
                assert_eq!(rstride, dstride << 2, "{what}: its TILED rows, times four");
                assert_eq!((rw, rh), (2 * win.w, 2 * win.h), "{what}: the window of the intersection");
                continue;
            }
            let inside = |base: u64, len: usize| (base..base + len as u64).contains(&dest);
            assert!(!inside(cbase, clen) && !inside(dbase, dlen), "{what}: resolve destination {dest:#x} is a storage");
            assert!(!allocation_live(dest), "{what}: the temporary is freed");
            assert_eq!(rstride, rw / 2 * 4, "{what}: the temporary's rows are the window's");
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
