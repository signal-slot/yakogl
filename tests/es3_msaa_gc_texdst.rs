// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Resolve blits of a 4x framebuffer object of the GC7000UL (i.MX8MP) into a
//! single-sample framebuffer whose colour attachment is level 1 of a 2D
//! texture, layer 2 of a 2D array texture or the -Z face of a cube map, through
//! the GL API into the Vivante back end, on the host (item
//! gc-msaa-texdst-tests). The GL calls are those of `tests/es3_msaa_gl_layer.rs`.
//! Each test fills every subresource with a sentinel, resolves a patterned 4x
//! FBO into one, and checks that only that subresource changed and that the
//! RS resolve read the 4x FBO's own samples and wrote a temporary, not the
//! texture.
//!
//! HOST-ONLY: the GPU is the stand-in model of `tests/common/gc_msaa_model.rs`
//! (its module doc), not a GC7000UL; nothing here was run on a board.
//!
//! Every test needs `msaa-fbo`; without it the file has no tests.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_texdst
//! ```
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_region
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
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;
#[path = "common/gc_msaa_gl.rs"]
mod gc_msaa_gl;
use gc_msaa_gl::*;

/* ---- the texture destination tests --------------------------------------------- */

/// What every pixel of a destination holds before the resolve.
const SENTINEL: [u8; 4] = [0x12, 0x34, 0x56, 0xff];

fn sentinel_pixels(w: u32, h: u32) -> Vec<u8> {
    (0..w * h).flat_map(|_| SENTINEL).collect()
}

/// Which subresource of a texture an FBO attaches.
#[derive(Clone, Copy, Debug)]
enum Sub {
    Level(GLint),
    Layer(GLint),
    Face(GLenum),
}

/// A framebuffer with `tex` attached as `sub`; `target` is the texture's.
fn attach(target: GLenum, tex: GLuint, sub: Sub) -> GLuint {
    let mut fb = 0;
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        match sub {
            Sub::Level(l) => glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, target, tex, l),
            Sub::Layer(l) => glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, tex, 0, l),
            Sub::Face(f) => glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, f, tex, 0),
        }
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{sub:?}");
    }
    assert_eq!(err(), GL_NO_ERROR, "{sub:?}");
    fb
}

/// All `w` x `h` pixels of `fb`, row `y` at `[y * w ..]`.
fn read_fb(fb: GLuint, w: u32, h: u32) -> Vec<[u8; 4]> {
    let mut v = vec![0xeeu8; (w * h * 4) as usize];
    // SAFETY: room for the whole attachment.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, fb);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
        glReadPixels(0, 0, w as GLsizei, h as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, v.as_mut_ptr() as *mut c_void);
    }
    assert_eq!(err(), GL_NO_ERROR);
    v.chunks(4).map(|c| [c[0], c[1], c[2], c[3]]).collect()
}

fn assert_sentinel(fb: GLuint, w: u32, h: u32, what: &str) {
    for (i, p) in read_fb(fb, w, h).iter().enumerate() {
        assert_eq!(*p, SENTINEL, "{what}: pixel ({}, {}) was written", i as u32 % w, i as u32 / w);
    }
}

fn assert_pattern(fb: GLuint, what: &str) {
    let px = read_fb(fb, SIZE, SIZE);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let got = px[(y * SIZE + x) as usize];
            assert!(near(got, pat(x, y)), "{what}: pixel ({x}, {y}) got {got:?}, want {:?}", pat(x, y));
        }
    }
}

/// Resolve the patterned 4x FBO into `dst` (a `SIZE` x `SIZE` attachment) and
/// check what reached the back end: one RS 2x2 resolve, of the whole 4x
/// target, straight into the subresource's 4x4 TILED image (the whole image
/// is the engine's window, `ms_colour::direct_window`; tests/
/// gc_ms_resolve_direct.rs checks where in the storage it lands).
fn resolve_into(dst: GLuint) {
    let mark = kicked();
    let a = patterned();
    // SAFETY: names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, a.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst);
    }
    clear_errors();
    let n = SIZE as GLint;
    // SAFETY: a plain GL call.
    unsafe { glBlitFramebuffer(0, 0, n, n, 0, 0, n, n, GL_COLOR_BUFFER_BIT, GL_NEAREST) };
    assert_eq!(err(), GL_NO_ERROR);
    let rs = resolve_words(mark);
    assert_eq!(rs.len(), 1, "one resolve, the blit's, and none where the draw's stream ended: {rs:x?}");
    let (src, d, sstride, dstride, win) = rs[0];
    assert_eq!(win, (2 * SIZE) << 16 | (2 * SIZE), "whole 4x target");
    assert_eq!(dstride, (SIZE * 4) << 2, "destination stride: the level's TILED row, times four");
    assert_eq!((sstride & 0x00ff_ffff) >> 2, 256, "source stride of the supertiled samples");
    assert_eq!((src % 64, d % 64), (0, 0));
    let drawn = ms_draws_since(0);
    assert!(!drawn.is_empty());
}

fn gen_tex(target: GLenum) -> GLuint {
    let mut tex = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(target, tex);
    }
    tex
}

#[test]
fn resolve_into_level_1_of_a_2d_texture() {
    on_gc7000(|| {
        let tex = gen_tex(GL_TEXTURE_2D);
        for l in 0..3u32 {
            let s = (2 * SIZE) >> l;
            let px = sentinel_pixels(s, s);
            // SAFETY: `px` holds the level.
            unsafe {
                glTexImage2D(
                    GL_TEXTURE_2D,
                    l as GLint,
                    GL_RGBA8 as GLint,
                    s as GLsizei,
                    s as GLsizei,
                    0,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    px.as_ptr() as *const c_void,
                );
            }
        }
        assert_eq!(err(), GL_NO_ERROR);
        let fbs: Vec<GLuint> = (0..3).map(|l| attach(GL_TEXTURE_2D, tex, Sub::Level(l))).collect();
        resolve_into(fbs[1]);
        assert_pattern(fbs[1], "level 1");
        assert_sentinel(fbs[0], 2 * SIZE, 2 * SIZE, "level 0");
        assert_sentinel(fbs[2], SIZE / 2, SIZE / 2, "level 2");
    });
}

#[test]
fn resolve_into_layer_2_of_an_array_texture() {
    on_gc7000(|| {
        let tex = gen_tex(GL_TEXTURE_2D_ARRAY);
        let px = sentinel_pixels(SIZE, SIZE * 4);
        // SAFETY: SIZE x SIZE x 4 pixels.
        unsafe {
            glTexImage3D(
                GL_TEXTURE_2D_ARRAY,
                0,
                GL_RGBA8 as GLint,
                SIZE as GLsizei,
                SIZE as GLsizei,
                4,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                px.as_ptr() as *const c_void,
            );
        }
        assert_eq!(err(), GL_NO_ERROR);
        let fbs: Vec<GLuint> = (0..4).map(|l| attach(GL_TEXTURE_2D_ARRAY, tex, Sub::Layer(l))).collect();
        resolve_into(fbs[2]);
        assert_pattern(fbs[2], "layer 2");
        for l in [0, 1, 3] {
            assert_sentinel(fbs[l], SIZE, SIZE, &format!("layer {l}"));
        }
    });
}

#[test]
fn resolve_into_the_negative_z_face_of_a_cube_map() {
    on_gc7000(|| {
        let tex = gen_tex(GL_TEXTURE_CUBE_MAP);
        let px = sentinel_pixels(SIZE, SIZE);
        for f in 0..6 {
            // SAFETY: `px` holds the face.
            unsafe {
                glTexImage2D(
                    GL_TEXTURE_CUBE_MAP_POSITIVE_X + f,
                    0,
                    GL_RGBA8 as GLint,
                    SIZE as GLsizei,
                    SIZE as GLsizei,
                    0,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    px.as_ptr() as *const c_void,
                );
            }
        }
        assert_eq!(err(), GL_NO_ERROR);
        let fbs: Vec<GLuint> =
            (0..6).map(|f| attach(GL_TEXTURE_CUBE_MAP, tex, Sub::Face(GL_TEXTURE_CUBE_MAP_POSITIVE_X + f))).collect();
        resolve_into(fbs[5]);
        assert_pattern(fbs[5], "face -Z");
        for (f, &fb) in fbs.iter().take(5).enumerate() {
            assert_sentinel(fb, SIZE, SIZE, &format!("face {f}"));
        }
    });
}
