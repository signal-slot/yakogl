// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! target.

use super::*;

#[test]
fn default_surface_target() {
    let gl = Gl::new(40, 24);
    basic(&gl);
    let d = draw_tri(&gl).draw;
    assert_eq!(d.target_gpu, gl.ctx().default_surface.gpu);
    assert_eq!((d.target_w, d.target_h), (40, 24));
    assert_eq!(d.target_format, GLES_SURF_RGBA8888);
    assert_eq!(d.samples, 1);
    assert!(d.flip_y, "the window surface is stored top-down");
}

/// glmark2's shadow scene (scene-shadow.cpp:100-118, DepthRenderTarget at
/// twice the canvas) renders into a framebuffer whose only attachment is
/// a GL_DEPTH_COMPONENT / GL_UNSIGNED_INT texture. Where the backend can
/// draw with no colour buffer (`backend::DEPTH_ONLY_TARGETS`, the GC7000,
/// as Mesa's etnaviv does), that framebuffer is complete and a draw
/// reaches the backend with no colour target: `target_gpu` 0, the depth
/// texture's size, no colour clear and no colour writes. Elsewhere it
/// stays GL_FRAMEBUFFER_UNSUPPORTED and the draw is refused. The i.MX8MP
/// glmark2 run of 2026-10-04 11:56 named shadow as its one failed scene
/// (record 594b120e 47d70027 22781093 03200258, why 15: the status line).
#[test]
fn a_depth_texture_alone_is_a_target_where_the_backend_draws_without_colour() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let (w, h) = (1600, 1200);
    let (mut tex, mut fbo): (GLuint, GLuint) = (0, 0);
    /* glmark2's own call is unsized (scene-shadow.cpp:105); ES 3.0 4.4.4.2
     * makes only a sized depth format an attachment, so the ES 3.0
     * report takes the sized one. */
    let depth_format = if crate::REPORT_ES2 { GL_DEPTH_COMPONENT } else { GL_DEPTH_COMPONENT24 };
    // SAFETY: valid out pointers, plain GL calls; null pixels only allocate.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            depth_format as GLint,
            w,
            h,
            0,
            GL_DEPTH_COMPONENT,
            GL_UNSIGNED_INT,
            core::ptr::null(),
        );
        glBindTexture(GL_TEXTURE_2D, 0);
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, tex, 0);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    // SAFETY: plain GL call.
    let status = unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) };
    if !crate::backend::DEPTH_ONLY_TARGETS {
        assert_eq!(status, GL_FRAMEBUFFER_UNSUPPORTED);
        // SAFETY: the arrays the fixtures set up are statics.
        unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) };
        assert_eq!(gl.error(), GL_INVALID_FRAMEBUFFER_OPERATION);
        assert!(gl.draws().is_empty());
        return;
    }
    assert_eq!(status, GL_FRAMEBUFFER_COMPLETE);
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_DEPTH_TEST);
        glClearColor(1.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
    }
    let d = draw_tri(&gl).draw;
    assert_eq!(d.target_gpu, 0, "no colour target");
    assert_eq!((d.target_w, d.target_h), (w as u32, h as u32), "the depth texture's size");
    assert_eq!((d.ds_w, d.ds_h), (w as u32, h as u32));
    assert_ne!(d.depth_id, 0, "the depth texture is the depth buffer");
    assert!(!d.do_clear, "a colour clear with no colour buffer clears nothing");
    assert!(d.do_clear_depth);
    assert_eq!(d.color_mask, 0, "no colour is written");
    assert!(d.num_targets <= 1 && d.targets[0].gpu == 0);
    /* the framebuffer is complete: the draw's target lookup does not
     * call its missing colour buffer a fault (the Pi 4's round-3
     * shadow printed "framebuffer 1 colour attachment has no storage"
     * at every depth-pass draw it logged) */
    let logs = gl.logs();
    assert!(!logs.iter().any(|l| l.contains("has no storage")), "{logs:?}");
    /* a read of a framebuffer with no colour buffer is an error, not pixels */
    let mut px = [0u8; 4];
    // SAFETY: room for one RGBA pixel.
    unsafe { glReadPixels(0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void) };
    assert_ne!(gl.error(), GL_NO_ERROR);
}

#[test]
fn default_surface_depth_stencil_is_named_by_the_surface_page() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let d = draw_tri(&gl).draw;
    assert!(d.ds_persist);
    /* bit 31 | page number of the colour buffer */
    assert_eq!(d.ds_id, 0x8000_0000 | (gl.ctx().default_surface.gpu >> 12) as u32);
    assert_ne!(d.ds_id & 0x8000_0000, 0);
}

#[test]
fn default_surface_format_and_samples_come_from_the_context() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    gl.ctx().default_format = GLES_SURF_RGB565;
    gl.ctx().default_samples = 4;
    let d = draw_tri(&gl).draw;
    assert_eq!(d.target_format, GLES_SURF_RGB565);
    assert_eq!(d.samples, 4);
}

/// glSampleCoverage reaches the backend as a sample mask, Mesa's state
/// tracker rule: on a 4x surface, 0.5 is the first two samples, 0.25
/// inverted the last three, 0.0 none; coverage off, or a single-sampled
/// target, every sample. Alpha-to-coverage is carried on a 4x surface
/// only. Before, GlesDraw had no field for either, so no backend saw
/// them (v3d-tex's note, 2026-09-26).
#[test]
fn sample_coverage_reaches_the_draw_as_a_sample_mask() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    gl.ctx().default_samples = 4;
    let mask = |on: bool, value: f32, invert: bool| {
        let c = gl.ctx();
        (c.sample_coverage, c.sample_coverage_value, c.sample_coverage_invert) = (on, value, invert);
        draw_tri(&gl).draw.sample_mask
    };
    assert_eq!(mask(false, 0.5, false), 0xf, "coverage off: every sample");
    assert_eq!(mask(true, 0.5, false), 0b0011);
    assert_eq!(mask(true, 0.25, true), 0b1110);
    assert_eq!(mask(true, 1.0, false), 0xf);
    /* an empty mask changes no sample: nothing reaches the backend */
    for (value, invert) in [(0.0, false), (1.0, true)] {
        let c = gl.ctx();
        (c.sample_coverage, c.sample_coverage_value, c.sample_coverage_invert) = (true, value, invert);
        // SAFETY: the arrays the fixtures set up are statics.
        unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert!(gl.draws().is_empty(), "coverage {value} invert {invert}");
    }
    gl.ctx().sample_coverage = false;
    gl.ctx().sample_alpha_to_coverage = true;
    assert!(draw_tri(&gl).draw.alpha_to_coverage);
    /* a single-sampled target ignores both */
    gl.ctx().default_samples = 1;
    let d = draw_tri(&gl).draw;
    assert_eq!((d.sample_mask, d.alpha_to_coverage), (0xf, false));
}

/// glSampleCoverage's invert inverts the coverage mask and nothing else
/// (ES 2.0.25 4.1.3), at every value dEQP's multisample.constancy_both
/// and constancy_both_inverted give it (row * 16 + col over 255, the
/// inverted case 1 minus that) with alpha to coverage on: the inverted
/// draw's mask is the other draw's complement within the four samples,
/// and the two carry the same alpha-to-coverage flag and fragment shader
/// (an empty mask draws nothing). Those two cases failed together on the
/// AM62P at 32778b57 for another reason (a split 4x frame, gl_test 198):
/// this pins that the inverted arm was not it.
#[test]
fn sample_coverage_invert_is_the_masks_complement_at_deqps_values() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    gl.ctx().default_samples = 4;
    gl.ctx().sample_alpha_to_coverage = true;
    let draw_with = |value: f32, invert: bool| -> Option<(u8, bool, *const ShcShader)> {
        let c = gl.ctx();
        (c.sample_coverage, c.sample_coverage_value, c.sample_coverage_invert) = (true, value, invert);
        // SAFETY: the arrays the fixtures set up are statics.
        unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        gl.draws().pop().map(|r| (r.draw.sample_mask, r.draw.alpha_to_coverage, r.draw.fs))
    };
    for k in 0..256 {
        for value in [k as f32 / 255.0, 1.0 - k as f32 / 255.0] {
            let plain = draw_with(value, false);
            let inverted = draw_with(value, true);
            let mask = |d: Option<(u8, bool, *const ShcShader)>| d.map_or(0, |d| d.0);
            assert_eq!(mask(inverted), !mask(plain) & 0xf, "value {value}");
            if let (Some(a), Some(b)) = (plain, inverted) {
                assert_eq!((a.1, a.2), (b.1, b.2), "value {value}: the same alpha to coverage and shader");
            }
        }
    }
}

#[test]
fn fbo_colour_texture_target() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    gl.ctx().default_format = GLES_SURF_XRGB8888; /* must not leak into the FBO */
    gl.ctx().default_samples = 4;
    let (_fbo, tex) = fbo_8x8();
    let d = draw_tri(&gl).draw;
    assert_eq!(d.target_gpu, gl.ctx().objs().textures[tex as usize].mem.gpu);
    assert_eq!((d.target_w, d.target_h), (8, 8));
    assert_eq!(d.target_format, GLES_SURF_RGBA8888);
    assert_eq!(d.samples, 1);
    assert!(!d.flip_y, "FBO textures are in texel order");
}

/// A back end with `max_samples` 4: a draw into a framebuffer object
/// whose colour renderbuffer stored 4 samples hands the back end
/// `samples` 4, whatever the window has (note (b)4). ES 3.0 only: an
/// ES 2.0 build keeps no GL_RENDERBUFFER_SAMPLES, its FBO draws are 1.
#[cfg(not(feature = "report-es2"))]
#[test]
fn fbo_draw_carries_the_renderbuffer_samples() {
    use crate::gl::framebuffer::{glFramebufferRenderbuffer, glGenRenderbuffers, glRenderbufferStorageMultisample};
    let gl = Gl::new(16, 16);
    gl.backend_keeps_four_samples();
    basic(&gl);
    gl.ctx().default_samples = 1; /* must not leak into the FBO */
    let (mut fbo, mut rb): (GLuint, GLuint) = (0, 0);
    // SAFETY: valid out pointers, plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, GL_RGBA8, 8, 8);
        assert_eq!(glGetError(), GL_NO_ERROR);
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    assert_eq!(draw_tri(&gl).draw.samples, 4);
}

#[test]
fn fbo_without_depth_or_stencil_keeps_no_ds_buffer() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    fbo_8x8();
    let d = draw_tri(&gl).draw;
    assert!(!d.ds_persist);
    assert_eq!(d.ds_id, 0);
}

#[test]
fn fbo_depth_renderbuffer_names_the_ds_buffer() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    fbo_8x8();
    let rb = renderbuffer_8x8(GL_DEPTH_COMPONENT16);
    // SAFETY: plain GL calls.
    unsafe {
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    let d = draw_tri(&gl).draw;
    assert!(d.ds_persist);
    assert_eq!(d.ds_id, rb << 16);
    assert_eq!(d.ds_id & 0x8000_0000, 0, "never collides with a window surface's id");
}

#[test]
fn fbo_depth_and_stencil_renderbuffers_both_name_the_ds_buffer() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    fbo_8x8();
    let depth = renderbuffer_8x8(GL_DEPTH_COMPONENT16);
    let stencil = renderbuffer_8x8(GL_STENCIL_INDEX8);
    // SAFETY: plain GL calls.
    unsafe {
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, depth);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, stencil);
        /* ES 3.0 4.4.4.2: separate images are unsupported (ES 2.0 allows them
         * where the GPU renders them) */
        let want = if crate::REPORT_ES2 && crate::backend::SEPARATE_DEPTH_STENCIL {
            GL_FRAMEBUFFER_COMPLETE
        } else {
            GL_FRAMEBUFFER_UNSUPPORTED
        };
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), want);
    }
    if !(crate::REPORT_ES2 && crate::backend::SEPARATE_DEPTH_STENCIL) {
        return;
    }
    let d = draw_tri(&gl).draw;
    assert!(d.ds_persist);
    assert_eq!(d.ds_id, (depth << 16) | stencil);
}

#[test]
fn fbos_sharing_a_depth_renderbuffer_share_the_ds_id() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let rb = renderbuffer_8x8(GL_DEPTH_COMPONENT16);
    let mut ids = Vec::new();
    for _ in 0..2 {
        fbo_8x8();
        // SAFETY: plain GL calls.
        unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb) };
        ids.push(draw_tri(&gl).draw.ds_id);
    }
    assert_eq!(ids[0], ids[1]);
}

/// Does the bound framebuffer have targets for a draw, asked of the kept
/// record as a draw asks it but without the draw's own completeness check
/// before it (`framebuffer::fb_target_drawable`)?
fn has_targets(gl: &Gl) -> bool {
    let mut d = GlesDraw::ZERO;
    resolve_draw_target(gl.ctx(), &mut d).is_ok()
}

/// A framebuffer object with a new 8x8 RGB565 renderbuffer, both left bound.
fn renderbuffer_target() {
    let (mut rb, mut fbo): (GLuint, GLuint) = (0, 0);
    // SAFETY: valid out pointers, plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGB565, 8, 8);
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
    }
}

/// Storage let go and not replaced (the platform has no memory for the new
/// one): the kept targets name freed memory and are not used.
#[test]
fn kept_targets_go_with_the_storage() {
    let gl = Gl::new(16, 16);
    renderbuffer_target();
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(has_targets(&gl) && has_targets(&gl));
    /* a pool with no room: one refused gpu_alloc alone is asked again after
     * the wait for held frees (`alloc_image_storage`) and given */
    gl.set_pool_budget(Some(0));
    // SAFETY: plain GL call.
    unsafe { glRenderbufferStorage(GL_RENDERBUFFER, GL_RGB565, 32, 32) };
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    assert!(!has_targets(&gl));
}

/// An image call that keeps the storage and makes the framebuffer
/// incomplete: an unsized depth format is not depth-renderable (ES 3.0
/// 4.4.4.2).
#[cfg(not(feature = "report-es2"))]
#[test]
fn kept_targets_go_with_the_format() {
    let gl = Gl::new(16, 16);
    renderbuffer_target();
    let mut tex: GLuint = 0;
    let image = |internal: GLenum| {
        // SAFETY: plain GL call; null pixels only allocate.
        unsafe {
            glTexImage2D(
                GL_TEXTURE_2D,
                0,
                internal as GLint,
                8,
                8,
                0,
                GL_DEPTH_COMPONENT,
                GL_UNSIGNED_INT,
                core::ptr::null(),
            )
        };
    };
    // SAFETY: valid out pointer, plain GL calls.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        image(GL_DEPTH_COMPONENT24);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, tex, 0);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(has_targets(&gl) && has_targets(&gl));
    let gen = gl.ctx().objs_ref().textures[tex as usize].storage_gen;
    image(GL_DEPTH_COMPONENT);
    assert_eq!(gl.ctx().objs_ref().textures[tex as usize].storage_gen, gen, "the storage is kept");
    assert!(!has_targets(&gl));
}
