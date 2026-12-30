// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! the enums dEQP-GLES2 negative_api.buffer.* asks for.

use super::*;

/// `framebuffer_texture2d`: `textarget` must name the kind of texture it
/// was given. A cube face of a 2D texture, or GL_TEXTURE_2D of a cube map,
/// is GL_INVALID_OPERATION.
#[test]
fn framebuffer_texture_2d_textarget_must_match_the_texture() {
    let gl = TestGl::new(8, 8);
    let (mut fbo, mut tex2d, mut cube) = (0 as GLuint, 0 as GLuint, 0 as GLuint);
    // SAFETY: room for one name each; plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        texture::glGenTextures(1, &mut tex2d);
        texture::glBindTexture(GL_TEXTURE_2D, tex2d);
        texture::glGenTextures(1, &mut cube);
        texture::glBindTexture(GL_TEXTURE_CUBE_MAP, cube);
        assert_eq!(gl.error(), GL_NO_ERROR);

        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_CUBE_MAP_POSITIVE_X, tex2d, 0);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "a cube face of a 2D texture");
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, cube, 0);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "GL_TEXTURE_2D of a cube map");

        /* each kind with its own target is accepted */
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex2d, 0);
        assert_eq!(gl.error(), GL_NO_ERROR);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_CUBE_MAP_POSITIVE_X, cube, 0);
        assert_eq!(gl.error(), GL_NO_ERROR);
        /* detaching names no texture, so no kind to disagree with */
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, 0, 0);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }
}

/// `renderbuffer_storage`: renderbuffer storage is named by a SIZED
/// format. The unsized base formats belong to textures -- and a texture
/// attachment reports GL_RGBA, so the colour-attachment predicate keeps
/// it and this one does not.
#[cfg(not(feature = "report-es2"))]
#[test]
fn the_sized_bgra_name_is_taken_wherever_the_unsized_one_is() {
    /* GL_EXT_texture_format_BGRA8888 is in GL_EXTENSIONS, and dEQP's FBO
     * completeness requires GL_BGRA and GL_BGRA8_EXT from anyone who
     * advertises it: renderbuffer storage, a texture internal format and
     * a complete framebuffer from either. Only the unsized name was
     * taken, so the sized one answered GL_INVALID_ENUM on a renderbuffer
     * and GL_INVALID_VALUE on a texture -- claiming the extension and
     * then refusing half of it. */
    let gl = TestGl::new(8, 8);
    for f in [GL_BGRA_EXT, GL_BGRA8_EXT] {
        let rb = rb_with_storage(f, 4, 4);
        assert_eq!(unsafe { glGetError() }, GL_NO_ERROR, "renderbuffer 0x{f:x}");
        assert_ne!(gl.ctx().objs().renderbuffers[rb as usize].mem.gpu, 0, "storage for 0x{f:x}");
    }
    /* and as a texture internal format */
    let mut t: GLuint = 0;
    // SAFETY: room for one name; null pixels only allocate.
    unsafe {
        crate::gl::texture::glGenTextures(1, &mut t);
        crate::gl::texture::glBindTexture(GL_TEXTURE_2D, t);
        crate::gl::texture::glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_BGRA8_EXT as GLint,
            4,
            4,
            0,
            GL_BGRA_EXT,
            GL_UNSIGNED_BYTE,
            core::ptr::null(),
        );
    }
    assert_eq!(unsafe { glGetError() }, GL_NO_ERROR, "GL_BGRA8_EXT as an internal format");
}

/// GL_DEPTH_COMPONENT24 as renderbuffer storage follows the extension
/// list (dEQP fbo.completeness.renderable.renderbuffer.depth.
/// depth_component24): an ES 2.0 report without GL_OES_depth24 refuses it
/// with GL_INVALID_ENUM, leaving the storage as it was; one that lists the
/// extension, and ES 3.0, take it, and the depth-only framebuffer built
/// on it has the status of any depth-only one: complete where the back
/// end draws without colour (backend::DEPTH_ONLY_TARGETS), unsupported
/// where it does not (the Mali), never an incomplete attachment. The
/// decision reads the list, not the GPU: every ES 2.0 build lists
/// GL_OES_depth24 (state.rs ALL_EXTENSION_NAMES says why each back end
/// stores 24 bits), so every build takes it.
#[test]
fn depth_component24_renderbuffer_follows_the_extension_list() {
    let gl = TestGl::new(8, 8);
    let listed = crate::gl::state::extension_listed("GL_OES_depth24");
    assert!(!listed || crate::REPORT_ES2, "only the ES 2.0 report lists the ES 2.0 extension");
    let mut rb: GLuint = 0;
    // SAFETY: room for one name; plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH_COMPONENT16, 8, 8);
        assert_eq!(gl.error(), GL_NO_ERROR, "the 16-bit depth is ES 2.0 core");
        glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH_COMPONENT24, 8, 8);
    }
    let accepted = !crate::REPORT_ES2 || listed;
    assert_eq!(gl.error(), if accepted { GL_NO_ERROR } else { GL_INVALID_ENUM });
    let mut f: GLint = 0;
    // SAFETY: one GLint out.
    unsafe { glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_INTERNAL_FORMAT, &mut f) };
    let want = if accepted { GL_DEPTH_COMPONENT24 } else { GL_DEPTH_COMPONENT16 };
    assert_eq!(f as GLenum, want, "a refused call changes nothing");
    if accepted {
        bound_fb();
        // SAFETY: plain GL calls on the bound framebuffer.
        unsafe {
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb);
            let want =
                if crate::backend::DEPTH_ONLY_TARGETS { GL_FRAMEBUFFER_COMPLETE } else { GL_FRAMEBUFFER_UNSUPPORTED };
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), want);
        }
    }
}

#[test]
fn renderbuffer_storage_takes_sized_formats_only() {
    let gl = TestGl::new(8, 8);
    let mut rb: GLuint = 0;
    // SAFETY: room for one name; plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA, 8, 8);
        assert_eq!(gl.error(), GL_INVALID_ENUM, "GL_RGBA is unsized");
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA4, 8, 8);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }
    assert!(is_color_format(GL_RGBA), "a texture colour attachment still reports GL_RGBA");
}

/// dEQP `es2fFboStateQueryTests.framebuffer_attachment_texture_cube_map_face`:
/// the query reads back the face that was attached, and 0 for a texture
/// that is not a cube map. The face was recorded on the attachment and
/// thrown away on the read.
#[test]
fn the_attachment_query_reports_the_cube_face_it_was_given() {
    let gl = TestGl::new(8, 8);
    let (mut fbo, mut cube, mut tex2d) = (0 as GLuint, 0 as GLuint, 0 as GLuint);
    let px = std::vec![0u8; 4 * 4 * 4];
    // SAFETY: room for one name each; `px` holds each 4x4 face.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        texture::glGenTextures(1, &mut cube);
        texture::glBindTexture(GL_TEXTURE_CUBE_MAP, cube);
        for f in 0..6u32 {
            texture::glTexImage2D(
                GL_TEXTURE_CUBE_MAP_POSITIVE_X + f,
                0,
                GL_RGBA as GLint,
                4,
                4,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                px.as_ptr() as *const c_void,
            );
        }
        texture::glGenTextures(1, &mut tex2d);
        texture::glBindTexture(GL_TEXTURE_2D, tex2d);
        texture::glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            4,
            4,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            px.as_ptr() as *const c_void,
        );
        assert_eq!(gl.error(), GL_NO_ERROR);
    }
    for f in 0..6u32 {
        let face = GL_TEXTURE_CUBE_MAP_POSITIVE_X + f;
        let mut v: GLint = -1;
        // SAFETY: plain GL calls; `v` holds one value.
        unsafe {
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, face, cube, 0);
            glGetFramebufferAttachmentParameteriv(
                GL_FRAMEBUFFER,
                GL_COLOR_ATTACHMENT0,
                GL_FRAMEBUFFER_ATTACHMENT_TEXTURE_CUBE_MAP_FACE,
                &mut v,
            );
        }
        assert_eq!(v as GLenum, face, "face {f}");
        assert_eq!(gl.error(), GL_NO_ERROR);
    }
    /* a 2D texture has no face: 0 */
    let mut v: GLint = -1;
    // SAFETY: plain GL calls; `v` holds one value.
    unsafe {
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex2d, 0);
        glGetFramebufferAttachmentParameteriv(
            GL_FRAMEBUFFER,
            GL_COLOR_ATTACHMENT0,
            GL_FRAMEBUFFER_ATTACHMENT_TEXTURE_CUBE_MAP_FACE,
            &mut v,
        );
    }
    assert_eq!(v, 0, "a 2D texture attachment has no cube face");
    assert_eq!(gl.error(), GL_NO_ERROR);
}

/// ES 3.0's sRGB colour buffers (docs/es3/srgb.md): an `SRGB8_ALPHA8`
/// renderbuffer and texture level are complete, report the encoding
/// GL_SRGB and eight bits a channel, and are the sRGB surface of a draw;
/// `SRGB8` is a texture format only (table 3.13), so its level is an
/// incomplete attachment; the default framebuffer is linear; and
/// glReadPixels hands back the stored (encoded) bytes unconverted.
#[test]
fn srgb_colour_buffers_are_the_srgb_surface_and_read_back_their_bytes() {
    if crate::REPORT_ES2 {
        return;
    }
    let gl = TestGl::new(8, 8);
    assert_eq!(fb_param(GL_BACK, GL_FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING), GL_LINEAR as GLint);
    bound_fb();
    let rb = rb_with_storage(GL_SRGB8_ALPHA8, 4, 2);
    attach_rb(GL_COLOR_ATTACHMENT0, rb);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    assert_eq!(fb_target_format(gl.ctx()), GLES_SURF_SRGB8_A8);
    /* the stored bytes come back as they are: no decode on the way out */
    let mem = gl.ctx().objs().renderbuffers[rb as usize].mem;
    fill_rgba(&mem, 4, 4, 2);
    let got = read(0, 0, 4, 2);
    let want: Vec<u8> = (0..2).flat_map(|row| (0..4).flat_map(move |x| px(x, row))).collect();
    assert_eq!(got, want, "the stored texels, unconverted");

    let tex = gen_tex();
    // SAFETY: plain GL calls; null pixels only allocate.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_SRGB8_ALPHA8 as GLint, 4, 4, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
    }
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    assert_eq!(fb_param(GL_COLOR_ATTACHMENT0, GL_FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING), GL_SRGB as GLint);
    let sizes: [GLint; 4] = [
        GL_FRAMEBUFFER_ATTACHMENT_RED_SIZE,
        GL_FRAMEBUFFER_ATTACHMENT_GREEN_SIZE,
        GL_FRAMEBUFFER_ATTACHMENT_BLUE_SIZE,
        GL_FRAMEBUFFER_ATTACHMENT_ALPHA_SIZE,
    ]
    .map(|p| fb_param(GL_COLOR_ATTACHMENT0, p));
    assert_eq!(sizes, [8, 8, 8, 8]);
    assert_eq!(
        fb_param(GL_COLOR_ATTACHMENT0, GL_FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE),
        GL_UNSIGNED_NORMALIZED as GLint
    );
    assert_eq!(fb_target_format(gl.ctx()), GLES_SURF_SRGB8_A8);
    /* as a second attachment too, once it is a draw buffer */
    // SAFETY: plain GL calls; two readable enums.
    unsafe {
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1, GL_TEXTURE_2D, tex, 0);
        glDrawBuffers(2, [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1].as_ptr());
    }
    assert_eq!(fb_target_n(gl.ctx(), 1).map(|t| t.3), Some(GLES_SURF_SRGB8_A8));
    // SAFETY: plain GL call.
    unsafe { glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1, GL_TEXTURE_2D, 0, 0) };

    let rgb = gen_tex();
    // SAFETY: as above.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, rgb);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_SRGB8 as GLint, 4, 4, 0, GL_RGB, GL_UNSIGNED_BYTE, core::ptr::null());
    }
    attach_tex(GL_COLOR_ATTACHMENT0, rgb);
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT, "SRGB8 is not colour-renderable");
    assert_eq!(gl.error(), GL_NO_ERROR);
}

/// An attached integer texture answers its channel widths and INT /
/// UNSIGNED_INT (ES 3.0 6.1.13), not 0 bits and GL_NONE. The back ends
/// do not sample integer texels yet (formats-* items), so the storage is
/// only made with the test's extra sampled formats.
#[test]
#[cfg(not(feature = "report-es2"))]
fn attached_integer_texture_reports_its_image() {
    use crate::backend::{
        gles_texfmt_bit, GLES_TEXFMT_RGB10A2UI, GLES_TEXFMT_RGBA32I, GLES_TEXFMT_RGBA8_SNORM, TEST_EXTRA_SAMPLED,
    };
    use crate::gl::texture::glTexStorage2D;
    let gl = TestGl::new(8, 8);
    let all_int = (GLES_TEXFMT_RGB10A2UI..=GLES_TEXFMT_RGBA32I)
        .filter(|&f| f != GLES_TEXFMT_RGBA8_SNORM)
        .fold(0, |m, f| m | gles_texfmt_bit(f));
    TEST_EXTRA_SAMPLED.store(all_int, core::sync::atomic::Ordering::Relaxed);
    let fb = gen_fb();
    // SAFETY: plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb) };
    for (f, want, ct) in [
        (GL_RGBA8I, [8; 4], GL_INT),
        (GL_R8UI, [8, 0, 0, 0], GL_UNSIGNED_INT),
        (GL_RG16I, [16, 16, 0, 0], GL_INT),
        (GL_RGBA16UI, [16; 4], GL_UNSIGNED_INT),
        (GL_RG32UI, [32, 32, 0, 0], GL_UNSIGNED_INT),
        (GL_R32I, [32, 0, 0, 0], GL_INT),
        (GL_RGB10_A2UI, [10, 10, 10, 2], GL_UNSIGNED_INT),
    ] {
        let mut tex = 0;
        // SAFETY: room for one name; storage without texels.
        unsafe {
            glGenTextures(1, &mut tex);
            glBindTexture(GL_TEXTURE_2D, tex);
            glTexStorage2D(GL_TEXTURE_2D, 1, f, 4, 4);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        }
        assert_eq!(gl.error(), GL_NO_ERROR, "{f:#x}");
        let q = |p: GLenum| {
            let mut v = -1;
            // SAFETY: room for one value.
            unsafe { glGetFramebufferAttachmentParameteriv(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, p, &mut v) };
            v
        };
        let sizes = [
            GL_FRAMEBUFFER_ATTACHMENT_RED_SIZE,
            GL_FRAMEBUFFER_ATTACHMENT_GREEN_SIZE,
            GL_FRAMEBUFFER_ATTACHMENT_BLUE_SIZE,
            GL_FRAMEBUFFER_ATTACHMENT_ALPHA_SIZE,
        ]
        .map(q);
        assert_eq!(sizes, want, "{f:#x}");
        assert_eq!(q(GL_FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE) as GLenum, ct, "{f:#x}");
        // SAFETY: a name this test made.
        unsafe { glDeleteTextures(1, &tex) };
    }
    TEST_EXTRA_SAMPLED.store(0, core::sync::atomic::Ordering::Relaxed);
}

/// The kick that rendered into a texture is no mark on the texture the
/// next glGenTextures puts in the freed slot (docs/notes/v3d-terrain-copies.md).
#[test]
fn a_freed_texture_slot_gives_the_next_texture_no_render_into_mark() {
    let gl = TestGl::new(4, 4);
    let a = tex_with_storage(4, 4);
    set_target_use(gl.ctx().group as usize, a as usize, 7);
    set_depth_resolved(gl.ctx(), a as usize, 7);
    assert_eq!(texture_target_use(gl.ctx(), a as usize), 7);
    // SAFETY: plain GL calls.
    unsafe { glDeleteTextures(1, &a) };
    let b = tex_with_storage(4, 4);
    assert_eq!(b, a, "the lowest free slot is handed out again");
    assert_eq!(texture_target_use(gl.ctx(), b as usize), 0);
    assert_eq!(depth_target(gl.ctx(), b as usize).resolved, 0);
}

/// A share group made in the slot of a released one finds none of its
/// render-into marks: the textures that had them went with the old
/// group, and a kept `resolved` would match a new kick of the same
/// number once the backend counts its kicks from 1 again, so a draw
/// would sample stale texels (tests/gc_tiled_storage_depth_sample.rs).
#[test]
fn a_share_group_slot_starts_with_no_render_into_marks() {
    let gl = TestGl::new(4, 4);
    // SAFETY: tests are serialised; contexts of the pool, made current again after.
    unsafe {
        let old = crate::gl::context::gl_context_create(4, 4);
        assert!(!old.is_null());
        let slot = (*old).group;
        set_target_use(slot as usize, 1, 5);
        set_depth_resolved(&*old, 1, 5);
        crate::gl::context::gl_context_destroy(old);
        let new = crate::gl::context::gl_context_create(4, 4);
        assert!(!new.is_null());
        assert_eq!((*new).group, slot, "the freed group slot is handed out again");
        assert_eq!(texture_target_use(&*new, 1), 0);
        assert_eq!(depth_target(&*new, 1).resolved, 0);
        crate::gl::context::gl_context_destroy(new);
        crate::gl::context::gl_context_set_current(gl.ctx());
    }
}

/// An orphan (deleted while another framebuffer holds it) keeps its mark
/// until it is freed, and the free clears it.
#[test]
fn an_orphan_keeps_its_mark_until_freed() {
    let gl = TestGl::new(4, 4);
    let fb1 = bound_fb();
    let a = tex_with_storage(4, 4);
    // SAFETY: plain GL calls.
    unsafe { glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, a, 0) };
    let fb2 = bound_fb();
    set_target_use(gl.ctx().group as usize, a as usize, 9);
    // SAFETY: plain GL calls.
    unsafe { glDeleteTextures(1, &a) };
    assert_eq!(texture_target_use(gl.ctx(), a as usize), 9, "still in fb1");
    // SAFETY: plain GL calls.
    unsafe {
        glDeleteFramebuffers(1, &fb1);
        glDeleteFramebuffers(1, &fb2);
    }
    assert_eq!(texture_target_use(gl.ctx(), a as usize), 0, "freed with its last framebuffer");
}
