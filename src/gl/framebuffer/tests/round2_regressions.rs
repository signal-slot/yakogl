// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! regression tests for the round-2 fixes.

use super::*;

#[test]
fn gen_and_delete_names_through_a_misaligned_array() {
    /* GLuint* from the application carries no alignment guarantee (the
     * aarch64 target is +strict-align, and a typed slice over it is UB) */
    let gl = TestGl::new(8, 8);
    let mut raw = [0u8; 3 * 4 + 1];
    let p = unsafe { raw.as_mut_ptr().add(1) } as *mut GLuint;
    assert_ne!(p as usize % 4, 0, "a deliberately misaligned array");
    // SAFETY: `p` has room for three names, one byte into the buffer.
    unsafe {
        glGenFramebuffers(3, p);
        glGenRenderbuffers(3, p);
    }
    let names: Vec<GLuint> = (0..3)
        // SAFETY: as above.
        .map(|i| unsafe { p.add(i).read_unaligned() })
        .collect();
    assert!(names.iter().all(|&n| n != 0));
    // SAFETY: as above.
    unsafe {
        glDeleteRenderbuffers(3, p);
        glDeleteFramebuffers(3, p);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(gl.ctx().objs().renderbuffers.iter().all(|r| !r.used));
}

#[test]
fn a_compressed_or_rgb565_colour_attachment_is_incomplete() {
    /* the PBE writes linear RGBA8888 (or the float formats): a texture
     * of any other texel format is not a render target, and a draw into
     * it would write its 2-byte or block-compressed store as RGBA8 */
    let gl = TestGl::new(8, 8);
    bound_fb();
    let mut t: GLuint = 0;
    // SAFETY: room for one name; the block data is 2 x 2 blocks of 8 bytes.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        crate::gl::texture::glCompressedTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_COMPRESSED_RGB8_ETC2,
            8,
            8,
            0,
            4 * 8,
            [0u8; 32].as_ptr() as *const c_void,
        );
    }
    attach_tex(GL_COLOR_ATTACHMENT0, t);
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT, "ETC2");
    /* and glReadPixels of it is INVALID_FRAMEBUFFER_OPERATION, not an
     * over-read of the block store */
    let out = read(0, 0, 8, 8);
    assert!(out.iter().all(|&b| b == SENTINEL));
    assert_eq!(gl.error(), GL_INVALID_FRAMEBUFFER_OPERATION);

    let mut backing = std::vec![0u8; 4 * 4 * 2];
    let mem = external_image_mem(&mut backing);
    let e565 = tex_with_storage(1, 1);
    assert_eq!(crate::gl::texture::texture_attach_external(gl.ctx(), &mem, 4, 4, GLES_SURF_RGB565), 0);
    attach_tex(GL_COLOR_ATTACHMENT0, e565);
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT, "an RGB565 image");
    let _ = gl.error();
}

#[test]
fn an_attachment_whose_storage_is_too_small_is_incomplete() {
    /* an image of w x h packed rows does not hold the pair-padded rows
     * the PBE writes: 5 x 4 RGBA8 needs 6 texels a row */
    let gl = TestGl::new(8, 8);
    bound_fb();
    let tex = tex_with_storage(1, 1);
    let mut packed = std::vec![0u8; 5 * 4 * 4];
    let mem = external_image_mem(&mut packed);
    /* the attach itself refuses the buffer */
    assert_eq!(crate::gl::texture::texture_attach_external(gl.ctx(), &mem, 5, 4, GLES_SURF_RGBA8888), -1);
    /* forced in (as a C caller could before the check), it is incomplete */
    {
        let t = &mut gl.ctx().objs().textures[tex as usize];
        t.mem = mem;
        t.external = true;
        t.width = 5;
        t.height = 4;
    }
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT);
    let out = read(0, 0, 5, 4);
    assert!(out.iter().all(|&b| b == SENTINEL), "nothing was read past the buffer");
    assert_eq!(gl.error(), GL_INVALID_FRAMEBUFFER_OPERATION);
    gl.ctx().objs().textures[tex as usize].external = false;
    gl.ctx().objs().textures[tex as usize].mem = OsalGpuMem::ZERO;
}

#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn a_3d_grid_slice_is_a_render_target_at_the_grids_pitch() {
    /* a 3D texture's slices are tiled in a grid (2 x 2 for four): a slice
     * is a sub-rectangle of it at the grid's row pitch */
    let gl = TestGl::new(8, 8);
    let mut t: GLuint = 0;
    // SAFETY: room for one name; no pixels are read.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_3D, t);
        crate::gl::texture::glTexStorage3D(GL_TEXTURE_3D, 1, GL_RGBA8, 4, 4, 4);
    }
    assert_eq!(gl.ctx().objs().textures[t as usize].grid_cols, 2, "four slices are tiled 2 x 2");
    bound_fb();
    let attach = |point: GLenum, layer: GLint| {
        // SAFETY: plain GL call.
        unsafe { glFramebufferTextureLayer(GL_FRAMEBUFFER, point, t, 0, layer) };
    };
    attach(GL_COLOR_ATTACHMENT0, 1);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    let gpu = gl.ctx().objs().textures[t as usize].mem.gpu;
    /* slice k: column k % 2, row k / 2 of 4x4 texels, 8 texels a row */
    for (layer, texels) in [(0, 0u64), (1, 4), (2, 4 * 8), (3, 4 * 8 + 4)] {
        attach(GL_COLOR_ATTACHMENT0, layer);
        // SAFETY: plain GL calls.
        unsafe {
            glClear(GL_COLOR_BUFFER_BIT);
            glFlush();
        }
        let draws = gl.draws();
        assert_eq!(draws.len(), 1, "slice {layer}");
        let d = &draws[0].draw;
        assert_eq!(d.target_gpu, gpu + texels * 4, "slice {layer} starts inside the grid");
        assert_eq!((d.target_w, d.target_h, d.target_pitch), (4, 4, 8), "slice {layer} at the grid's pitch");
    }
    attach(GL_COLOR_ATTACHMENT0, 4);
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT, "a slice past the depth");
    let _ = gl.error();
}

#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn a_3d_grid_slice_is_no_target_of_colour_attachment_1() {
    /* the back ends write colour attachments 1.. at tex_pitch(w) (4), not
     * the grid's 8: that would write over the next slice, so the
     * framebuffer is unsupported and the slot is not drawn */
    let gl = TestGl::new(8, 8);
    let mut t: GLuint = 0;
    // SAFETY: room for one name; no pixels are read.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_3D, t);
        crate::gl::texture::glTexStorage3D(GL_TEXTURE_3D, 1, GL_RGBA8, 4, 4, 4);
    }
    bound_fb();
    // SAFETY: plain GL call.
    unsafe { glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1, t, 0, 1) };
    assert_eq!(status(), GL_FRAMEBUFFER_UNSUPPORTED);
    /* a draw buffer, so the slice is what keeps the slot back */
    // SAFETY: two readable enums.
    unsafe { glDrawBuffers(2, [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1].as_ptr()) };
    assert_eq!(draw_buffer(gl.ctx(), 1), GL_COLOR_ATTACHMENT1);
    assert!(fb_target_n(gl.ctx(), 1).is_none(), "the slot is not handed to the back end");
    let _ = gl.error();
}

#[test]
fn renderbuffer_storage_is_padded_and_cleared() {
    /* odd width: the PBE writes rows of whole pixel pairs, and the pool
     * hands out memory as its last user left it */
    let gl = TestGl::new(8, 8);
    let rb = rb_with_storage(GL_RGBA4, 5, 3);
    let mem = gl.ctx().objs().renderbuffers[rb as usize].mem;
    assert_eq!(mem.size, 6 * 3 * 4, "tex_pitch(5) = 6 texels a row");
    assert!(gl.gpu_bytes(mem.gpu, mem.size).iter().all(|&b| b == 0), "cleared");
    bound_fb();
    attach_rb(GL_COLOR_ATTACHMENT0, rb);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    /* the read-back walks the same pitch and stays inside the allocation */
    assert_eq!(read(0, 0, 5, 3), std::vec![0u8; 5 * 3 * 4]);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

/// A descriptor over memory the test owns, mapped for the GPU: an
/// EGLImage's buffer as far as the core is concerned.
fn external_image_mem(backing: &mut Vec<u8>) -> OsalGpuMem {
    let cpu = backing.as_mut_ptr() as *mut c_void;
    crate::testutil::mock_map_phys(0x4321_0000, backing.len(), cpu);
    OsalGpuMem { cpu, gpu: 0x4321_0000, phys: 0x4321_0000, size: backing.len(), impl_: cpu }
}
