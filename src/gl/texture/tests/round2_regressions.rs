// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! regression tests for the round-2 fixes.

use super::*;

#[test]
fn gen_and_delete_textures_through_a_misaligned_array() {
    /* a GLuint* from the application carries no alignment guarantee
     * (aarch64-unknown-none is +strict-align; a typed slice over it is
     * undefined behaviour and aborts a dev build) */
    let gl = TestGl::new(4, 4);
    let mut raw = [0u8; 2 * 4 + 1];
    // SAFETY: one byte into the buffer: room for two unaligned names.
    let p = unsafe { raw.as_mut_ptr().add(1) } as *mut GLuint;
    assert_ne!(p as usize % 4, 0, "a deliberately misaligned array");
    // SAFETY: `p` has room for two names.
    unsafe { glGenTextures(2, p) };
    // SAFETY: as above.
    let names = unsafe { [p.read_unaligned(), p.add(1).read_unaligned()] };
    assert!(names[0] != 0 && names[1] != 0 && names[0] != names[1]);
    // SAFETY: as above.
    unsafe { glDeleteTextures(2, p) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(gl.ctx().objs().textures.iter().all(|t| !t.used));
}

#[test]
fn new_storage_is_cleared_instead_of_showing_the_pools_last_contents() {
    /* the zephyr / bare-metal pools hand out memory as the previous
     * user left it (the mock fills it with FILL); GL leaves new texels
     * undefined, but they must not be another object's */
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    let s = storage(&gl, name);
    assert!(s.iter().all(|&b| b == 0), "no byte of the pool's last user is visible");
    /* a level uploaded afterwards is still the application's */
    tex_image(1, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(4));
    let off = gl.ctx().objs().textures[name as usize].level_off[1] as usize;
    assert_eq!(storage(&gl, name)[off..off + 16], ramp(4)[..]);
}

#[test]
fn copy_tex_image_outside_the_framebuffer_reads_zeros() {
    /* GL leaves pixels outside the read buffer undefined; they must not
     * be the pool's last contents either */
    let gl = TestGl::new(4, 4);
    fill_surface(&gl, 4, 4);
    let name = new_tex();
    copy_tex_image(GL_RGBA, 8, 8, 2, 2);
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(storage(&gl, name)[..16], [0u8; 16], "wholly outside the framebuffer");
}

#[test]
fn an_external_image_must_carry_rows_at_the_pair_pitch() {
    /* every reader and writer of a texture walks tex_pitch(w) texels a
     * row: a 3 x 2 image with packed rows would be written 8 bytes past
     * its end (and sampled skewed) */
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let mut packed = vec![0x11u8; 3 * 2 * 4];
    let mem = external_mem(&mut packed);
    assert_eq!(texture_attach_external(gl.ctx(), &mem, 3, 2, backend::GLES_SURF_RGBA8888), -1);
    assert!(!gl.ctx().objs().textures[name as usize].external, "the texture is untouched");
    tex_sub_image(0, 0, 0, 3, 2, GL_RGBA, &ramp(6));
    assert_eq!(gl.error(), GL_INVALID_OPERATION, "no storage to write");
    assert_eq!(packed, vec![0x11u8; 24], "not one byte of the application's buffer");
    /* the same image with the pad texel is accepted */
    let mut padded = vec![0x11u8; 4 * 2 * 4];
    let mem = external_mem_at(&mut padded, 0x1235_0000);
    assert_eq!(texture_attach_external(gl.ctx(), &mem, 3, 2, backend::GLES_SURF_RGBA8888), 0);
    tex_sub_image(0, 0, 0, 3, 2, GL_RGBA, &ramp(6));
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(padded[..12], ramp(6)[..12]);
    assert_eq!(padded[12..16], [0x11; 4], "the pad texel is not written");
    gl.ctx().objs().textures[name as usize].external = false;
    gl.ctx().objs().textures[name as usize].mem = OsalGpuMem::ZERO;
}

#[test]
fn tex_sub_image_into_an_xrgb8888_image_stores_bgrx() {
    /* the converters produce R,G,B,A; an XRGB8888 buffer (the scan-out
     * order) holds B,G,R,X, and the TPU / PBE read it that way */
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let mut backing = vec![0u8; 2 * 2 * 4];
    let mem = external_mem(&mut backing);
    assert_eq!(texture_attach_external(gl.ctx(), &mem, 2, 2, GLES_SURF_XRGB8888), 0);
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &[1, 2, 3, 4]);
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(backing[..4], [3, 2, 1, 4], "B,G,R,X");
    gl.ctx().objs().textures[name as usize].external = false;
    gl.ctx().objs().textures[name as usize].mem = OsalGpuMem::ZERO;
}

#[test]
fn generate_mipmap_waits_for_the_kick_that_samples_the_texture() {
    /* the box filter rewrites the chain in place: a kick that samples
     * the texture must have run, or it sees half-filtered texels (and
     * the invalidate would discard what the GPU is writing) */
    let gl = TestGl::new(16, 16);
    let prog = gl.program("uv.vert", "texture.frag");
    let tri: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0];
    new_tex();
    tex_image(0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &[1u8; 16]);
    // SAFETY: plain GL calls; `tri` outlives the draw.
    unsafe {
        use crate::gl::{draw::*, program::*, vertex::*};
        glUseProgram(prog);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, ptr(&tri));
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert!(gl.kick_pending(1), "the draw's kick is open");
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert!(!gl.kick_pending(1), "glGenerateMipmap let it run first");
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn a_texture_whose_chain_does_not_fit_the_offsets_is_out_of_memory() {
    /* checked arithmetic: the level offsets are u32, and the shipped
     * profile has no overflow checks */
    let gl = TestGl::new(4, 4);
    bind_new(GL_TEXTURE_2D_ARRAY);
    // SAFETY: plain GL call; no pixels are read.
    unsafe { glTexStorage3D(GL_TEXTURE_2D_ARRAY, 1, GL_RGBA16F, 4096, 4096, 1024) };
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    assert_eq!(gl.live_allocs(), 1, "nothing was allocated");
    // SAFETY: plain GL call.
    unsafe {
        /* 256 layers: GL_MAX_ARRAY_TEXTURE_LAYERS, past which the call
         * is GL_INVALID_VALUE before any allocation (ES 3.0 3.8.3; this
         * asked for 1024 until 2026-09-24). 16 GiB still does not fit. */
        glTexImage3D(
            GL_TEXTURE_2D_ARRAY,
            0,
            GL_RGBA8 as GLint,
            4096,
            4096,
            256,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            core::ptr::null(),
        )
    };
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    assert_eq!(gl.live_allocs(), 1);
}

#[test]
fn a_texture_write_under_a_kick_that_renders_into_it_waits_too() {
    /* the texture is the colour attachment of an open frame: the CPU
     * write must not race the PBE */
    let gl = TestGl::new(16, 16);
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[7u8; 64]);
    let mut fb: GLuint = 0;
    // SAFETY: room for one name; plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, name, 0);
        crate::gl::state::glClearColor(0.0, 0.0, 0.0, 1.0);
        crate::gl::state::glClear(GL_COLOR_BUFFER_BIT);
        crate::gl::state::glFlush();
    }
    assert_eq!(gl.draws().len(), 1, "the clear kick renders into the texture");
    gl.set_kick_pending(1, true);
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &[9, 9, 9, 9]);
    assert!(gl.finishes() > 0, "the update waited for the kick");
    assert_eq!(gl.error(), GL_NO_ERROR);
    gl.set_kick_pending(1, false);
}

/// A texture whose storage kick 7, still pending, sampled; the finishes
/// counted so far.
fn sampled_by_a_pending_kick(gl: &TestGl) -> (GLuint, u32) {
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[7u8; 64]);
    gl.ctx().objs().textures[name as usize].last_use = 7;
    gl.set_kick_pending(7, true);
    (name, gl.finishes())
}

#[test]
fn a_sub_image_under_a_kick_that_sampled_it_waits_when_the_draws_read_the_storage() {
    /* the PowerVR and the GC7000 sample the GL core's storage itself */
    let gl = TestGl::new(16, 16);
    let (name, finishes) = sampled_by_a_pending_kick(&gl);
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &[9, 9, 9, 9]);
    assert!(gl.finishes() > finishes, "the write waited for the kick sampling the storage");
    assert_eq!(storage(&gl, name)[..4], [9, 9, 9, 9]);
    assert_eq!(gl.error(), GL_NO_ERROR);
    gl.set_kick_pending(7, false);
}

#[test]
fn a_sub_image_under_a_kick_that_sampled_it_does_not_wait_when_the_draws_read_copies() {
    /* the V3D samples a tiled copy made when the draw was recorded: the
     * write cannot change what the pending kick reads, and waiting for
     * it under the async swap submitted the frame being drawn and
     * waited out the previous one at every refill (DEMO14) */
    let gl = TestGl::new(16, 16);
    gl.backend_samples_texel_copies();
    let (name, finishes) = sampled_by_a_pending_kick(&gl);
    let gen = gl.ctx().objs_ref().textures[name as usize].content_gen;
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &[9, 9, 9, 9]);
    assert_eq!(gl.finishes(), finishes, "no finish for a kick that sampled a copy");
    assert_eq!(storage(&gl, name)[..4], [9, 9, 9, 9]);
    assert_ne!(
        gl.ctx().objs_ref().textures[name as usize].content_gen,
        gen,
        "the stamp moved, so the next draw makes a new copy"
    );
    assert_eq!(gl.error(), GL_NO_ERROR);
    gl.set_kick_pending(7, false);
}

#[test]
fn a_texture_write_under_a_kick_that_renders_into_it_waits_when_the_draws_read_copies() {
    /* the copies are of what a draw samples; a kick that renders into
     * the texture writes the storage itself, and the CPU write must not
     * race it on any backend */
    let gl = TestGl::new(16, 16);
    gl.backend_samples_texel_copies();
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[7u8; 64]);
    let mut fb: GLuint = 0;
    // SAFETY: room for one name; plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, name, 0);
        crate::gl::state::glClearColor(0.0, 0.0, 0.0, 1.0);
        crate::gl::state::glClear(GL_COLOR_BUFFER_BIT);
        crate::gl::state::glFlush();
    }
    assert_eq!(gl.draws().len(), 1, "the clear kick renders into the texture");
    gl.set_kick_pending(1, true);
    let finishes = gl.finishes();
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &[9, 9, 9, 9]);
    assert!(gl.finishes() > finishes, "the update waited for the kick rendering into it");
    assert_eq!(gl.error(), GL_NO_ERROR);
    gl.set_kick_pending(1, false);
}

#[test]
fn generate_mipmap_waits_for_the_kicks_that_render_into_the_texture() {
    /* upstream 6ced57d: Qt builds a light probe by drawing a cube's six
     * faces into a texture and then asking for its chain. The levels are
     * filtered here, on the CPU, from level 0's texels, and those kicks
     * were still in flight: the last face's whole chain was built from
     * zeros and never corrected, because the wrong values had already
     * been written. Upstream drains unconditionally; this port drains
     * exactly when a kick may still be writing the texture, which
     * `settle_texture` knows from the render-target use below. */
    let gl = TestGl::new(16, 16);
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[7u8; 64]);
    let mut fb: GLuint = 0;
    // SAFETY: room for one name; plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, name, 0);
        crate::gl::state::glClearColor(0.0, 0.0, 0.0, 1.0);
        crate::gl::state::glClear(GL_COLOR_BUFFER_BIT);
        crate::gl::state::glFlush();
    }
    assert_eq!(gl.draws().len(), 1, "the clear kick renders into the texture");
    gl.set_kick_pending(1, true);
    let finishes = gl.finishes();
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert!(gl.finishes() > finishes, "the chain was built after the GPU, not before it");
    assert_eq!(gl.error(), GL_NO_ERROR);
    gl.set_kick_pending(1, false);
}

#[test]
fn a_pending_clear_of_the_texture_goes_out_before_an_upload_into_it() {
    /* glClear is merged into the next draw's kick; a glTexSubImage2D
     * into the cleared texture must not end up under it */
    let gl = TestGl::new(8, 8);
    let name = new_tex();
    tex_image(0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &[1u8; 16]);
    let mut fb: GLuint = 0;
    // SAFETY: room for one name; plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, name, 0);
        crate::gl::state::glClearColor(1.0, 1.0, 1.0, 1.0);
        crate::gl::state::glClear(GL_COLOR_BUFFER_BIT);
    }
    assert_eq!(gl.draws().len(), 0, "the clear waits for a draw to join");
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &[9, 9, 9, 9]);
    assert_eq!(gl.draws().len(), 1, "it was emitted before the upload");
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(gl.take_faults().is_empty());
}
