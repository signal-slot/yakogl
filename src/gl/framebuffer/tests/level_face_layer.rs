// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! level / face / layer targets and float targets (upstream 7e76640).

use super::*;

fn bind_new_texture(target: GLenum) -> GLuint {
    let mut t: GLuint = 0;
    // SAFETY: valid out pointer, plain GL calls.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(target, t);
    }
    t
}

#[test]
fn half_to_float_decodes_every_class() {
    assert_eq!(half_to_float(0x0000), 0.0);
    assert_eq!(half_to_float(0x8000).to_bits(), (-0.0f32).to_bits());
    assert_eq!(half_to_float(0x3C00), 1.0);
    assert_eq!(half_to_float(0xC000), -2.0);
    assert_eq!(half_to_float(0x7BFF), 65504.0);
    assert_eq!(half_to_float(0x7C00), f32::INFINITY);
    assert!(half_to_float(0x7E00).is_nan());
    /* subnormals are normalised, not dropped */
    assert_eq!(half_to_float(0x0001), 2f32.powi(-24));
    assert_eq!(half_to_float(0x0200), 2f32.powi(-15));
}

#[test]
fn cube_face_attachment_targets_its_rows() {
    let gl = TestGl::new(8, 8);
    let cube = bind_new_texture(GL_TEXTURE_CUBE_MAP);
    // SAFETY: plain GL calls.
    unsafe { crate::gl::texture::glTexStorage2D(GL_TEXTURE_CUBE_MAP, 1, GL_RGBA8, 4, 4) };
    bound_fb();
    // SAFETY: plain GL call.
    unsafe { glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_CUBE_MAP_NEGATIVE_Y, cube, 0) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    let c = gl.ctx();
    let (mem, w, h, off) = fb_target(c).unwrap();
    assert_eq!((mem.gpu, w, h), (c.objs().textures[cube as usize].mem.gpu, 4, 4));
    assert_eq!(off, 3 * 4 * 4 * 4, "face 3 of 4x4 RGBA8 faces");
    assert_eq!(fb_target_format(c), GLES_SURF_RGBA8888);
    let mut o = 0u32;
    let (mut tw, mut th) = (0u32, 0u32);
    // SAFETY: all three are writable.
    unsafe { gl_fb_target(&mut tw, &mut th, &mut o) };
    assert_eq!((tw, th, o), (4, 4, 48 * 4));
}

#[test]
fn mip_level_attachment_targets_the_level() {
    let gl = TestGl::new(8, 8);
    let tex = bind_new_texture(GL_TEXTURE_2D);
    // SAFETY: plain GL calls.
    unsafe { crate::gl::texture::glTexStorage2D(GL_TEXTURE_2D, 3, GL_RGBA8, 8, 4) };
    bound_fb();
    // SAFETY: plain GL call.
    unsafe { glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 2) };
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    let (_, w, h, off) = fb_target(gl.ctx()).unwrap();
    assert_eq!((w, h, off), (2, 1, 8 * 4 * 4 + 4 * 2 * 4));
    // SAFETY: plain GL call.
    let mut v: GLint = -1;
    unsafe {
        glGetFramebufferAttachmentParameteriv(
            GL_FRAMEBUFFER,
            GL_COLOR_ATTACHMENT0,
            GL_FRAMEBUFFER_ATTACHMENT_TEXTURE_LEVEL,
            &mut v,
        )
    };
    assert_eq!(v, 2);
    /* a level the storage does not hold is incomplete */
    // SAFETY: plain GL call.
    unsafe { glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 5) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT);
}

#[test]
fn a_one_wide_level_of_more_than_one_row_is_not_a_render_target() {
    /* The TPU reads a 1-wide level of a PowerVR chain one texel a row;
     * the PBE writes a texel pair a row. Level 1 of a 2x4 (1x2) cannot
     * be both, so it is incomplete rather than drawn wrong. The 1x1
     * level is one row and the same either way. */
    let gl = TestGl::new(8, 8);
    let tex = bind_new_texture(GL_TEXTURE_2D);
    // SAFETY: plain GL calls.
    unsafe { crate::gl::texture::glTexStorage2D(GL_TEXTURE_2D, 3, GL_RGBA8, 2, 4) };
    bound_fb();
    // SAFETY: plain GL call.
    unsafe { glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 1) };
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT, "1x2: two one-texel rows");
    // SAFETY: plain GL call.
    unsafe { glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 2) };
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "1x1: one row");
    // SAFETY: plain GL call.
    unsafe { glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0) };
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "the base level is untouched");
    let _ = gl;
}

#[test]
fn every_face_of_a_cube_maps_one_by_one_level_is_a_render_target() {
    /* Qt Quick 3D's IBL prefilter renders into every mip level of the
     * light-probe cube, face by face, through an FBO. Its last level has
     * 1x1 faces: one row each, so the multi-row 1-wide refusal must not
     * fire, and face f sits one texel after face f-1 (one-texel rows). */
    let gl = TestGl::new(8, 8);
    let tex = bind_new_texture(GL_TEXTURE_CUBE_MAP);
    // SAFETY: plain GL call.
    unsafe { crate::gl::texture::glTexStorage2D(GL_TEXTURE_CUBE_MAP, 3, GL_RGBA8, 4, 4) };
    bound_fb();
    let base = gl.ctx().objs_ref().textures[tex as usize].level_off[2];
    for f in 0..6u32 {
        // SAFETY: plain GL call.
        unsafe {
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_CUBE_MAP_POSITIVE_X + f, tex, 2)
        };
        assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "face {f}, level 2 (1x1)");
        let (_, w, h, off) = fb_target(gl.ctx()).unwrap();
        assert_eq!((w, h, off), (1, 1, base + f * 4), "face {f}");
    }
}

#[cfg(not(feature = "report-es2"))]
#[test]
fn a_float_renderbuffer_is_stored_in_its_own_surface() {
    /* GL_EXT_color_buffer_half_float names four sized formats; all four
     * have to be accepted and none of them is eight bits a channel. The
     * renderbuffer used to be RGBA8888 whatever was asked for, so a
     * GL_RGBA16F one held half the bytes the PBE writes. */
    let gl = TestGl::new(8, 8);
    bound_fb();
    HOST_R32F_RT.store(true, core::sync::atomic::Ordering::Relaxed); /* R32F as the extension makes it */
    for (format, surf, bpp) in [
        (GL_RGBA16F, GLES_SURF_RGBA16F, 8u32),
        (GL_RGB16F, GLES_SURF_RGBA16F, 8),
        (GL_RG16F, GLES_SURF_RGBA16F, 8),
        (GL_R16F, GLES_SURF_R16F, 2),
        (GL_R32F, GLES_SURF_R32F, 4),
        (GL_RGBA8, GLES_SURF_RGBA8888, 4),
        (GL_RGB565, GLES_SURF_RGBA8888, 4),
    ] {
        let rb = rb_with_storage(format, 4, 4);
        assert_eq!(gl.error(), GL_NO_ERROR, "glRenderbufferStorage(0x{format:x})");
        let mem = gl.ctx().objs().renderbuffers[rb as usize].mem;
        assert_eq!(mem.size, (tex_pitch(4) * 4 * bpp) as usize, "0x{format:x} at {bpp} bytes a pixel");
        attach_rb(GL_COLOR_ATTACHMENT0, rb);
        assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "0x{format:x} is colour-renderable");
        assert_eq!(fb_target_format(gl.ctx()), surf, "0x{format:x} renders as its own surface");
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn alpha_bits_follow_the_attachment_format() {
    /* The storage is RGBA8 for every one of these, so the number cannot
     * come from the storage: it is the GL format the application named. */
    let gl = TestGl::new(8, 8);
    bound_fb();
    assert_eq!(fb_target_alpha_bits(gl.ctx()), 8, "the default surface");

    let rgba = tex_with_storage(4, 4);
    attach_tex(GL_COLOR_ATTACHMENT0, rgba);
    assert_eq!(fb_target_alpha_bits(gl.ctx()), 8, "a GL_RGBA texture");

    let rgb = bind_new_texture(GL_TEXTURE_2D);
    // SAFETY: null pixels only allocate.
    unsafe { glTexImage2D(GL_TEXTURE_2D, 0, GL_RGB as GLint, 4, 4, 0, GL_RGB, GL_UNSIGNED_BYTE, core::ptr::null()) };
    attach_tex(GL_COLOR_ATTACHMENT0, rgb);
    assert_eq!(fb_target_alpha_bits(gl.ctx()), 0, "a GL_RGB texture reads alpha 1");

    for (format, bits) in [(GL_RGBA8, 8), (GL_RGBA4, 4), (GL_RGB5_A1, 1), (GL_RGB565, 0), (GL_RGB8, 0)] {
        let rb = rb_with_storage(format, 4, 4);
        attach_rb(GL_COLOR_ATTACHMENT0, rb);
        assert_eq!(fb_target_alpha_bits(gl.ctx()), bits, "renderbuffer 0x{format:x}");
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn quantise_unorm_rounds_to_what_the_channel_holds() {
    assert_eq!(quantise_unorm(0.0, 0), 1.0, "no channel: it reads 1");
    assert_eq!(quantise_unorm(0.37, 0), 1.0);
    assert_eq!(quantise_unorm(0.37, 1), 0.0, "one bit: below half is 0");
    assert_eq!(quantise_unorm(0.6, 1), 1.0);
    assert_eq!(quantise_unorm(1.0 / 3.0, 4), 5.0 / 15.0, "four bits");
    assert_eq!(quantise_unorm(0.37, 8), 0.37, "eight bits: unchanged");
    assert_eq!(quantise_unorm(-1.0, 4), 0.0, "clamped");
    assert_eq!(quantise_unorm(2.0, 4), 1.0);
}

#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn texture_layer_attachment_of_a_float_array() {
    let gl = TestGl::new(8, 8);
    let arr = bind_new_texture(GL_TEXTURE_2D_ARRAY);
    // SAFETY: plain GL calls.
    unsafe { crate::gl::texture::glTexStorage3D(GL_TEXTURE_2D_ARRAY, 1, GL_RGBA16F, 3, 2, 4) };
    let fb = bound_fb();
    // SAFETY: plain GL calls.
    unsafe {
        glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, arr, 0, 2);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }
    let a = gl.ctx().framebuffers[fb as usize].color;
    assert_eq!((a.type_, a.name, a.level, a.layer), (GL_TEXTURE, arr, 0, 2));
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    let c = gl.ctx();
    let (_, w, h, off) = fb_target(c).unwrap();
    /* layer 2 of 3x2 layers at the pitch of 4, 8-byte texels */
    assert_eq!((w, h, off), (3, 2, 2 * 2 * 4 * 8));
    assert_eq!(fb_target_format(c), GLES_SURF_RGBA16F);
    // SAFETY: plain GL calls.
    unsafe {
        glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, arr, 0, 4);
        assert_eq!(gl.error(), GL_NO_ERROR, "a layer past the array is accepted ...");
    }
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT, "... and incomplete");
    // SAFETY: plain GL calls.
    unsafe {
        glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, arr, 0, 256);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, arr, -1, 0);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, 99, 0, 0);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        let past = GL_COLOR_ATTACHMENT0 + context::max_color_attachments() as GLenum;
        glFramebufferTextureLayer(GL_FRAMEBUFFER, past, arr, 0, 0);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        glFramebufferTextureLayer(GL_RENDERBUFFER, GL_COLOR_ATTACHMENT0, arr, 0, 0);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, arr, 0, 0);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "the default framebuffer");
    }
}

#[test]
fn float_target_formats_follow_the_colour_texture() {
    let gl = TestGl::new(8, 8);
    HOST_R32F_RT.store(true, core::sync::atomic::Ordering::Relaxed); /* R32F as the extension makes it */
    for (internal, surf) in [(GL_R16F, GLES_SURF_R16F), (GL_R32F, GLES_SURF_R32F), (GL_RGBA8, GLES_SURF_RGBA8888)] {
        let tex = bind_new_texture(GL_TEXTURE_2D);
        // SAFETY: plain GL calls.
        unsafe { crate::gl::texture::glTexStorage2D(GL_TEXTURE_2D, 1, internal, 2, 2) };
        bound_fb();
        attach_tex(GL_COLOR_ATTACHMENT0, tex);
        assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
        assert_eq!(fb_target_format(gl.ctx()), surf, "0x{internal:x}");
    }
    // SAFETY: plain GL call.
    assert_eq!(unsafe { gl_fb_target_format() }, GLES_SURF_RGBA8888);
}

#[test]
fn compressed_and_external_rgb565_textures_are_not_render_targets() {
    let gl = TestGl::new(8, 8);
    let tex = bind_new_texture(GL_TEXTURE_2D);
    let blocks = [0u8; 8];
    // SAFETY: one 4x4 ETC2 block.
    unsafe {
        crate::gl::texture::glCompressedTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_COMPRESSED_RGB8_ETC2,
            4,
            4,
            0,
            8,
            blocks.as_ptr() as *const c_void,
        )
    };
    assert_eq!(gl.error(), GL_NO_ERROR);
    bound_fb();
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT);

    let ext_tex = bind_new_texture(GL_TEXTURE_2D);
    let mut ext = OsalGpuMem::ZERO;
    assert_eq!(osal::gpu_alloc(context::heap_data(), 8, OSAL_MEM_DATA, &mut ext), 0);
    assert_eq!(crate::gl::texture::texture_attach_external(gl.ctx(), &ext, 2, 2, GLES_SURF_RGB565), 0);
    attach_tex(GL_COLOR_ATTACHMENT0, ext_tex);
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT);
    // SAFETY: plain GL call.
    unsafe { glDeleteTextures(1, &ext_tex) };
    osal::gpu_free(&mut ext);
}

#[test]
fn an_incomplete_target_is_logged() {
    let gl = TestGl::new(8, 8);
    let fb = bound_fb();
    gl.logs();
    assert!(fb_target(gl.ctx()).is_none());
    assert_eq!(gl.logs(), [format!("gl_fb_target: framebuffer {fb} incomplete (status 0x8cd7)")]);
    /* a name that was never created is bound without an object: unknown */
    gl.ctx().bound_framebuffer = 31;
    gl.ctx().framebuffers[31].used = false;
    assert!(fb_target(gl.ctx()).is_none());
    assert_eq!(gl.logs(), ["gl_fb_target: framebuffer 31 unknown (status 0x0)"]);
    gl.ctx().bound_framebuffer = 0;
}

#[test]
/* The sized float internal formats are ES 3.0's; the report-es2
 * surface refuses them at glTexImage2D, so this asks about a
 * capability that build does not offer. */
#[cfg(not(feature = "report-es2"))]
fn read_pixels_of_a_float_target_as_float_and_clamped_bytes() {
    let gl = TestGl::new(8, 8);
    let tex = bind_new_texture(GL_TEXTURE_2D);
    let texels = [0.5f32, 2.0, -1.0, 1.0, 0.25, 0.0, 1.0, 0.5];
    // SAFETY: two RGBA float texels.
    unsafe {
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA16F as GLint,
            2,
            1,
            0,
            GL_RGBA,
            GL_FLOAT,
            texels.as_ptr() as *const c_void,
        )
    };
    bound_fb();
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    let mut f = [0f32; 8];
    // SAFETY: room for two RGBA float pixels.
    unsafe { glReadPixels(0, 0, 2, 1, GL_RGBA, GL_FLOAT, f.as_mut_ptr() as *mut c_void) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(f, texels);
    let mut b = [0u8; 8];
    // SAFETY: room for two RGBA pixels.
    unsafe { glReadPixels(0, 0, 2, 1, GL_RGBA, GL_UNSIGNED_BYTE, b.as_mut_ptr() as *mut c_void) };
    assert_eq!(b, [128, 255, 0, 255, 64, 0, 255, 128]);

    /* a float read of an RGBA8 target is not an allowed pair */
    // SAFETY: plain GL call; nothing is written on the error.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glReadPixels(0, 0, 1, 1, GL_RGBA, GL_FLOAT, f.as_mut_ptr() as *mut c_void);
    }
    /* known enums in a combination this target does not take */
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
}

#[test]
/* The sized float internal formats are ES 3.0's; the report-es2
 * surface refuses them at glTexImage2D, so this asks about a
 * capability that build does not offer. */
#[cfg(not(feature = "report-es2"))]
fn read_pixels_of_r16f_and_r32f_targets_fill_rgba() {
    let _gl = TestGl::new(8, 8);
    HOST_R32F_RT.store(true, core::sync::atomic::Ordering::Relaxed); /* R32F as the extension makes it */
    for internal in [GL_R16F, GL_R32F] {
        let tex = bind_new_texture(GL_TEXTURE_2D);
        let v = [0.75f32];
        // SAFETY: one RED float texel.
        unsafe {
            glTexImage2D(GL_TEXTURE_2D, 0, internal as GLint, 1, 1, 0, GL_RED, GL_FLOAT, v.as_ptr() as *const c_void)
        };
        bound_fb();
        attach_tex(GL_COLOR_ATTACHMENT0, tex);
        let mut f = [9f32; 4];
        // SAFETY: room for one RGBA float pixel.
        unsafe { glReadPixels(0, 0, 1, 1, GL_RGBA, GL_FLOAT, f.as_mut_ptr() as *mut c_void) };
        assert_eq!(f, [0.75, 0.0, 0.0, 1.0], "0x{internal:x}");
    }
}

#[test]
fn read_pixels_of_a_cube_face_reads_that_face() {
    let gl = TestGl::new(8, 8);
    let cube = bind_new_texture(GL_TEXTURE_CUBE_MAP);
    for f in 0..6u32 {
        let px = [f as u8 * 10; 4];
        // SAFETY: one RGBA texel.
        unsafe {
            glTexImage2D(
                GL_TEXTURE_CUBE_MAP_POSITIVE_X + f,
                0,
                GL_RGBA as GLint,
                1,
                1,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                px.as_ptr() as *const c_void,
            )
        };
    }
    bound_fb();
    // SAFETY: plain GL calls; room for one pixel.
    let mut out = [0u8; 4];
    unsafe {
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_CUBE_MAP_POSITIVE_Z, cube, 0);
        glReadPixels(0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr() as *mut c_void);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(out, [40; 4]);
}
