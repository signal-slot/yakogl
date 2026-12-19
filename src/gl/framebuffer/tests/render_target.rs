// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! the render target.

use super::*;

#[test]
fn target_of_the_default_framebuffer_is_the_window_surface_flipped() {
    let gl = TestGl::new(16, 8);
    let c = gl.ctx();
    let (mem, w, h, _) = fb_target(c).expect("the default surface");
    assert_eq!((mem.gpu, w, h), (c.default_surface.gpu, 16, 8));
    assert!(fb_flip_y(c), "the window surface is stored top-down");
}

#[test]
fn target_without_a_default_surface_is_none() {
    let gl = TestGl::new(16, 8);
    let c = gl.ctx();
    c.default_surface_valid = false;
    let none = fb_target(c).is_none();
    c.default_surface_valid = true; /* TestGl::drop frees it */
    assert!(none);
}

#[test]
fn target_of_a_complete_fbo_is_the_colour_texture_unflipped() {
    let gl = TestGl::new(16, 8);
    bound_fb();
    let tex = tex_with_storage(4, 2);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    let c = gl.ctx();
    let (mem, w, h, _) = fb_target(c).expect("a complete framebuffer");
    assert_eq!((mem.gpu, w, h), (c.objs().textures[tex as usize].mem.gpu, 4, 2));
    assert!(!fb_flip_y(c), "a texture is stored bottom-up");
}

#[test]
fn target_of_a_complete_fbo_with_a_colour_renderbuffer() {
    let gl = TestGl::new(16, 8);
    bound_fb();
    let rb = rb_with_storage(GL_RGBA8, 5, 3);
    attach_rb(GL_COLOR_ATTACHMENT0, rb);
    let c = gl.ctx();
    let (mem, w, h, _) = fb_target(c).expect("a complete framebuffer");
    assert_eq!((mem.gpu, w, h), (c.objs().renderbuffers[rb as usize].mem.gpu, 5, 3));
}

#[test]
fn target_of_an_incomplete_fbo_is_none() {
    let gl = TestGl::new(16, 8);
    bound_fb();
    assert!(fb_target(gl.ctx()).is_none());
    let depth = rb_with_storage(GL_DEPTH_COMPONENT16, 4, 4);
    attach_rb(GL_DEPTH_ATTACHMENT, depth);
    assert!(fb_target(gl.ctx()).is_none(), "depth only");
}

#[test]
fn c_abi_target_points_at_the_descriptor_inside_the_context() {
    let gl = TestGl::new(16, 8);
    let (mut w, mut h) = (99u32, 99u32);
    // SAFETY: `w` and `h` are writable.
    let m = unsafe { gl_fb_target(&mut w, &mut h, core::ptr::null_mut()) };
    assert_eq!(m as *const OsalGpuMem, &gl.ctx().default_surface as *const OsalGpuMem);
    assert_eq!((w, h), (16, 8));
    // SAFETY: plain call.
    assert!(unsafe { gl_fb_flip_y() });

    bound_fb();
    // SAFETY: as above.
    let m = unsafe { gl_fb_target(&mut w, &mut h, core::ptr::null_mut()) };
    assert!(m.is_null(), "incomplete");
    assert_eq!((w, h), (0, 0));

    let tex = tex_with_storage(4, 2);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    // SAFETY: as above.
    let m = unsafe { gl_fb_target(&mut w, &mut h, core::ptr::null_mut()) };
    assert_eq!(m as *const OsalGpuMem, &gl.ctx().objs_ref().textures[tex as usize].mem as *const OsalGpuMem);
    assert_eq!((w, h), (4, 2));
    // SAFETY: plain call.
    assert!(!unsafe { gl_fb_flip_y() });
}

#[test]
fn a_clear_into_an_fbo_targets_the_texture_without_flip() {
    let gl = TestGl::new(16, 8);
    bound_fb();
    let tex = tex_with_storage(4, 2);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(0.0, 1.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glFlush();
    }
    let draws = gl.draws();
    assert_eq!(draws.len(), 1);
    let d = &draws[0].draw;
    assert_eq!(d.target_gpu, gl.ctx().objs().textures[tex as usize].mem.gpu);
    assert_eq!((d.target_w, d.target_h), (4, 2));
    assert!(!d.flip_y);
    assert_eq!(d.target_format, GLES_SURF_RGBA8888);

    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glClear(GL_COLOR_BUFFER_BIT);
        glFlush();
    }
    let draws = gl.draws();
    assert_eq!(draws.len(), 1);
    assert_eq!(draws[0].draw.target_gpu, gl.ctx().default_surface.gpu);
    assert!(draws[0].draw.flip_y);
}
