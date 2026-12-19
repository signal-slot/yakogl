// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! the sync to upstream e6c449c.

use super::*;

#[test]
fn a_draw_into_three_colour_attachments_carries_them_all() {
    /* upstream e471a73: the fragment shader's outputs po0..poN go to the
     * attachments in order. */
    let gl = Gl::new(8, 8);
    let (_, t0) = fbo_8x8();
    let (t1, t2) = (texture_rgba(8, 8), texture_rgba(8, 8));
    // SAFETY: plain GL calls.
    unsafe {
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1, GL_TEXTURE_2D, t1, 0);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT2, GL_TEXTURE_2D, t2, 0);
        /* a new object draws to attachment 0 alone (ES 3.0 4.2.1) */
        let all = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT2];
        glDrawBuffers(3, all.as_ptr());
    }
    basic(&gl);
    let d = draw_tri(&gl).draw;
    assert_eq!(d.num_targets, 3);
    assert_eq!(d.targets[0].gpu, d.target_gpu);
    let gpu = |t: GLuint| gl.ctx().objs().textures[t as usize].mem.gpu;
    assert_eq!((d.targets[0].gpu, d.targets[1].gpu, d.targets[2].gpu), (gpu(t0), gpu(t1), gpu(t2)));
    assert!(d.targets[..3].iter().all(|t| (t.w, t.h, t.format) == (8, 8, GLES_SURF_RGBA8888)));
}

/// A back end that draws four colour targets (the mock set to four, as
/// ES 3.0's minimum asks) is handed all four attachments in one draw;
/// the build's own back end (3 targets) never sees a fourth: the point
/// does not exist there (tests/es3_mrt_gl.rs holds the API half).
#[test]
fn a_four_target_back_end_is_handed_four_colour_attachments() {
    let gl = Gl::new(8, 8);
    gl.backend_draws_targets(4);
    let (_, t0) = fbo_8x8();
    let t = [texture_rgba(8, 8), texture_rgba(8, 8), texture_rgba(8, 8)];
    // SAFETY: plain GL calls.
    unsafe {
        for (i, &ti) in t.iter().enumerate() {
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1 + i as GLenum, GL_TEXTURE_2D, ti, 0);
        }
    }
    assert_eq!(gl.error(), GL_NO_ERROR, "GL_COLOR_ATTACHMENT3 is a point");
    /* a new object draws to attachment 0 alone (ES 3.0 4.2.1) */
    let all = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT2, GL_COLOR_ATTACHMENT3];
    // SAFETY: four readable enums.
    unsafe { glDrawBuffers(4, all.as_ptr()) };
    assert_eq!(gl.error(), GL_NO_ERROR, "four draw buffers");
    basic(&gl);
    let d = draw_tri(&gl).draw;
    let gpu = |t: GLuint| gl.ctx().objs().textures[t as usize].mem.gpu;
    assert_eq!(d.num_targets, 4);
    let got: Vec<u64> = d.targets.iter().map(|t| t.gpu).collect();
    assert_eq!(got, [gpu(t0), gpu(t[0]), gpu(t[1]), gpu(t[2])]);
    assert!(d.targets.iter().all(|t| (t.w, t.h, t.format) == (8, 8, GLES_SURF_RGBA8888)));
}

/// glDrawBuffers(ATT0, NONE, ATT2): slot 2 draws into attachment 2 (ES
/// 3.0 4.2.1), so the draw carries three slots, slot 1 with no target
/// (gpu 0, which a backend skips). Before, the walk stopped at the NONE
/// slot and attachment 2 reached no backend.
#[test]
fn a_none_draw_buffer_keeps_its_slot_and_the_next_one_is_carried() {
    let gl = Gl::new(8, 8);
    let (_, t0) = fbo_8x8();
    let (t1, t2) = (texture_rgba(8, 8), texture_rgba(8, 8));
    let bufs = [GL_COLOR_ATTACHMENT0, GL_NONE, GL_COLOR_ATTACHMENT2];
    // SAFETY: plain GL calls.
    unsafe {
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1, GL_TEXTURE_2D, t1, 0);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT2, GL_TEXTURE_2D, t2, 0);
        glDrawBuffers(3, bufs.as_ptr());
    }
    basic(&gl);
    let d = draw_tri(&gl).draw;
    let gpu = |t: GLuint| gl.ctx().objs().textures[t as usize].mem.gpu;
    assert_eq!(d.num_targets, 3, "the NONE slot is kept and slot 2 carried");
    assert_eq!((d.targets[0].gpu, d.targets[1].gpu, d.targets[2].gpu), (gpu(t0), 0, gpu(t2)));
}

/// A draw under a shifted target list (a leading draw buffer that writes
/// nothing): recorded where the back end can move the fragment outputs
/// (the GC7000, `vivante::shader`), refused by name where it cannot
/// (`pvr_backend_draw`, `v3d::state`, Mali) -- `submit_draw` reports a
/// refused draw as GL_INVALID_OPERATION with nothing recorded. Returns
/// the recorded draw, or None after checking that refusal. The tests
/// here use programs whose shader variants the table has: a missing
/// variant refuses a draw in a third way, silently ([`refused_tri`]).
fn shifted_tri(gl: &Gl) -> Option<GlesDraw> {
    // SAFETY: the arrays the fixtures set up are statics.
    unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) };
    let mut v = gl.draws();
    match v.len() {
        0 => {
            assert_eq!(gl.error(), GL_INVALID_OPERATION, "a back end without the remap refuses it by name");
            None
        }
        1 => {
            assert_eq!(gl.error(), GL_NO_ERROR);
            Some(v.pop().unwrap().draw)
        }
        n => panic!("exactly one draw expected, got {n}"),
    }
}

/// glDrawBuffers({GL_NONE, GL_COLOR_ATTACHMENT1}) (ES 3.0 4.2.1, review
/// R-09): slot 0 writes nothing and slot 1 writes attachment 1. The list
/// the back end gets is dense: one target, attachment 1, with
/// `out_shift` 1 (it takes fragment output 1), and the frame's own target
/// is that one -- attachment 0 is not written at all. A clear of draw
/// buffer 1 is then the target mask of target 0. All draw buffers
/// GL_NONE is a zero colour mask instead, slot 0 kept. The list is
/// checked where it draws; where the back end has not built the output
/// remap, `shifted_tri` pins the refusal instead.
#[test]
fn a_none_draw_buffer_0_gives_a_dense_list_from_the_first_written_slot() {
    let gl = Gl::new(8, 8);
    let (_, t0) = fbo_8x8();
    let t1 = texture_rgba(8, 8);
    // SAFETY: plain GL calls; two readable enums.
    unsafe {
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1, GL_TEXTURE_2D, t1, 0);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let gpu = |t: GLuint| gl.ctx().objs().textures[t as usize].mem.gpu;

    /* every draw buffer GL_NONE: nothing written, through the mask, and
     * no shift -- drawn everywhere, slot 0 kept */
    // SAFETY: two readable enums.
    unsafe { glDrawBuffers(2, [GL_NONE, GL_NONE].as_ptr()) };
    basic(&gl);
    let d = draw_tri(&gl).draw;
    assert!(!d.color_write && d.color_mask == 0, "no colour written");
    assert_eq!(
        (d.num_targets, d.targets[0].out_shift, d.targets[0].gpu),
        (1, 0, gpu(t0)),
        "slot 0 kept under a zero mask"
    );

    /* {NONE, ATT1}: the list starts at the first slot that writes */
    // SAFETY: two readable enums.
    unsafe { glDrawBuffers(2, [GL_NONE, GL_COLOR_ATTACHMENT1].as_ptr()) };
    let Some(d) = shifted_tri(&gl) else { return };
    assert_eq!((d.num_targets, d.targets[0].out_shift), (1, 1));
    assert_eq!(d.targets[0].gpu, gpu(t1), "only attachment 1 is written");
    assert_eq!(d.target_gpu, gpu(t1), "the frame is attachment 1's");
    assert_ne!(d.target_gpu, gpu(t0));
    assert_eq!((d.target_w, d.target_h, d.target_format), (8, 8, GLES_SURF_RGBA8888));
    assert!(d.color_write && d.color_mask == 0xf);

    /* {NONE, NONE, ATT2}: two draw buffers dropped */
    let t2 = texture_rgba(8, 8);
    // SAFETY: plain GL calls; three readable enums.
    unsafe {
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT2, GL_TEXTURE_2D, t2, 0);
        glDrawBuffers(3, [GL_NONE, GL_NONE, GL_COLOR_ATTACHMENT2].as_ptr());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let Some(d) = shifted_tri(&gl) else { return };
    assert_eq!((d.num_targets, d.targets[0].out_shift, d.targets[0].gpu), (1, 2, gpu(t2)));

    /* glClearBuffer(GL_COLOR, 2) is target 0 of that list */
    let red = [1.0f32, 0.0, 0.0, 1.0];
    // SAFETY: four readable floats.
    unsafe { crate::gl::es3::glClearBufferfv(GL_COLOR, 2, red.as_ptr()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let Some(d) = shifted_tri(&gl) else { return };
    assert!(d.do_clear);
    assert_eq!(d.clear_target_mask, 1, "draw buffer 2 is target 0");
}

/// The same list for the default shape: nothing moves when draw buffer 0
/// writes (the report-es2 answer).
#[test]
fn a_written_draw_buffer_0_leaves_the_list_unshifted() {
    let gl = Gl::new(8, 8);
    let (_, t0) = fbo_8x8();
    let t1 = texture_rgba(8, 8);
    // SAFETY: plain GL calls; two readable enums.
    unsafe {
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1, GL_TEXTURE_2D, t1, 0);
        glDrawBuffers(2, [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1].as_ptr());
    }
    basic(&gl);
    let d = draw_tri(&gl).draw;
    let gpu = |t: GLuint| gl.ctx().objs().textures[t as usize].mem.gpu;
    assert_eq!((d.num_targets, d.targets[0].out_shift), (2, 0));
    assert_eq!((d.targets[0].gpu, d.targets[1].gpu, d.target_gpu), (gpu(t0), gpu(t1), gpu(t0)));
}

/// A shifted frame target is that attachment's own storage, not a
/// placeholder standing in for it: the frame target of
/// glDrawBuffers({GL_NONE, GL_COLOR_ATTACHMENT1}) is the RGBA16F
/// attachment itself, with its CPU view -- the GC7000 tiles a 64-bit
/// target through a shadow that needs one (vivante::wide_target::wanted
/// wants `target_cpu`, and writing such a target linearly puts the
/// pixels in the wrong places, #6) -- and its own format (review).
#[test]
fn a_shifted_64bit_target_carries_the_attachments_own_storage() {
    if crate::REPORT_ES2 {
        return; /* glTexStorage2D and a shifted draw: ES 3.0 */
    }
    let gl = Gl::new(8, 8);
    let _ = fbo_8x8();
    let t1 = bind_new_tex(GL_TEXTURE_2D);
    // SAFETY: plain GL calls; two readable enums.
    unsafe {
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA16F, 8, 8);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1, GL_TEXTURE_2D, t1, 0);
        glDrawBuffers(2, [GL_NONE, GL_COLOR_ATTACHMENT1].as_ptr());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    float_target_pair(&gl);
    let Some(d) = shifted_tri(&gl) else { return };
    let t = &gl.ctx().objs().textures[t1 as usize];
    assert_eq!((d.num_targets, d.targets[0].out_shift), (1, 1));
    assert_eq!((d.target_gpu, d.targets[0].gpu), (t.mem.gpu, t.mem.gpu));
    assert!(!d.target_cpu.is_null(), "the target has a CPU view of its storage");
    assert_eq!(d.target_cpu as *const c_void, t.mem.cpu as *const c_void, "level 0: at its start");
    assert_eq!((d.target_w, d.target_h), (8, 8));
    assert_eq!((d.target_format, d.targets[0].format), (GLES_SURF_RGBA16F, GLES_SURF_RGBA16F));
}

/// A shifted target's alpha width is the attachment's own too: a GL_RGB
/// attachment 1 has no alpha (GL says it reads 1), and a clear naming
/// draw buffer 1 -- which the dense list moved to target 0, the frame
/// target -- rounds its alpha to what that target can hold: to 1, not to
/// the 8 bits an attachment 0 would have.
#[test]
fn a_shifted_target_without_alpha_clears_alpha_as_1() {
    if crate::REPORT_ES2 {
        return; /* a shifted draw and glClearBufferfv: ES 3.0 */
    }
    let gl = Gl::new(8, 8);
    let _ = fbo_8x8();
    let t1 = bind_new_tex(GL_TEXTURE_2D);
    // SAFETY: plain GL calls; null pixels only allocate; two readable enums.
    unsafe {
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGB as GLint, 8, 8, 0, GL_RGB, GL_UNSIGNED_BYTE, core::ptr::null());
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1, GL_TEXTURE_2D, t1, 0);
        glDrawBuffers(2, [GL_NONE, GL_COLOR_ATTACHMENT1].as_ptr());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    basic(&gl);
    let Some(d) = shifted_tri(&gl) else { return };
    let gpu = |t: GLuint| gl.ctx().objs().textures[t as usize].mem.gpu;
    assert_eq!(
        (d.target_gpu, d.target_format, d.target_alpha_bits),
        (gpu(t1), GLES_SURF_RGBA8888, 0),
        "a GL_RGB attachment has no alpha, whatever attachment 0 is"
    );

    /* glClearBuffer(GL_COLOR, 1): the clear names the frame target now
     * (dense mask 1), and its alpha reaches a target that cannot hold
     * it -- GL says such a buffer reads 1, so the clear writes 1. */
    let v = [0.2f32, 0.0, 0.0, 0.4];
    // SAFETY: four readable floats.
    unsafe { crate::gl::es3::glClearBufferfv(GL_COLOR, 1, v.as_ptr()) };
    let Some(d) = shifted_tri(&gl) else { return };
    assert!(d.do_clear);
    assert_eq!(d.clear_target_mask, 1, "draw buffer 1 is target 0");
    assert_eq!(d.clear_rgba, [0.2, 0.0, 0.0, 1.0], "alpha the target does not have reads 1");

    /* a clear of draw buffer 0, dropped from the list: the draw buffer
     * is GL_NONE, so ES 3.0 4.2.3 makes it no error and no effect, and
     * the back end sees no clear at all (the next draw arrives without
     * one; it used to arrive merged with mask bit 7) */
    // SAFETY: four readable floats.
    unsafe { crate::gl::es3::glClearBufferfv(GL_COLOR, 0, v.as_ptr()) };
    assert_eq!(gl.error(), GL_NO_ERROR, "a GL_NONE draw buffer is no error");
    let Some(d) = shifted_tri(&gl) else { return };
    assert!(!d.do_clear, "a clear of a GL_NONE draw buffer records no clear");
}

/// The other form of the case: attachment 0 absent. ES 2.0 has no colour
/// attachments past 0 -- the framebuffer stays GL_FRAMEBUFFER_UNSUPPORTED
/// and a draw into it GL_INVALID_FRAMEBUFFER_OPERATION, as before; ES 3.0
/// asks nothing of attachment 0 (4.4.4.2), a draw buffer naming an
/// attachment with no image writes nothing (4.2.1), and the draw goes to
/// attachment 1, list shifted by one, in that attachment's own storage.
#[test]
fn a_framebuffer_without_attachment_0_draws_by_version() {
    let gl = Gl::new(8, 8);
    let t1 = texture_rgba(8, 8);
    let mut fbo: GLuint = 0;
    // SAFETY: valid out pointer, plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1, GL_TEXTURE_2D, t1, 0);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    // SAFETY: a plain GL call.
    let status = unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) };
    basic(&gl);
    if crate::REPORT_ES2 {
        assert_eq!(status, GL_FRAMEBUFFER_UNSUPPORTED, "ES 2.0: colour on 1.. alone is not a framebuffer");
        // SAFETY: the arrays the fixtures set up are statics.
        unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) };
        assert_eq!(gl.error(), GL_INVALID_FRAMEBUFFER_OPERATION);
        assert!(gl.draws().is_empty(), "and nothing reaches the back end");
        return;
    }
    assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "ES 3.0 asks nothing of attachment 0");
    // SAFETY: two readable enums.
    unsafe { glDrawBuffers(2, [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1].as_ptr()) };
    let Some(d) = shifted_tri(&gl) else { return };
    let gpu = |t: GLuint| gl.ctx().objs().textures[t as usize].mem.gpu;
    assert_eq!(
        (d.num_targets, d.targets[0].out_shift),
        (1, 1),
        "draw buffer 0 names an attachment with no image: it writes nothing"
    );
    assert_eq!((d.target_gpu, d.targets[0].gpu), (gpu(t1), gpu(t1)));
    let cpu = gl.ctx().objs().textures[t1 as usize].mem.cpu;
    assert_eq!(d.target_cpu as *const c_void, cpu as *const c_void, "attachment 1's own storage");
}

/// Colour attachments of different sizes (review R-02). ES 2.0.25 4.4.5:
/// "All attached images have the same width and height" or the
/// framebuffer is GL_FRAMEBUFFER_INCOMPLETE_DIMENSIONS, so a report-es2
/// draw is GL_INVALID_FRAMEBUFFER_OPERATION. ES 3.0 4.4.4.2 allows them
/// and renders their intersection: the draw carries each target's own
/// size, and each backend clips to it (PowerVR) or refuses by name (V3D,
/// the GC7000 for a later target smaller than the first).
#[test]
fn colour_attachments_of_different_sizes_by_version() {
    let gl = Gl::new(8, 8);
    let (_, t0) = fbo_8x8();
    let t1 = texture_rgba(4, 4);
    // SAFETY: plain GL calls.
    unsafe { glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT1, GL_TEXTURE_2D, t1, 0) };
    basic(&gl);
    if crate::REPORT_ES2 {
        // SAFETY: the arrays the fixtures set up are statics.
        unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) };
        assert_eq!(gl.error(), GL_INVALID_FRAMEBUFFER_OPERATION);
        assert!(gl.draws().is_empty());
        return;
    }
    /* a new object draws to attachment 0 alone (ES 3.0 4.2.1) */
    let both = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1];
    // SAFETY: two readable enums.
    unsafe { glDrawBuffers(2, both.as_ptr()) };
    let d = draw_tri(&gl).draw;
    let gpu = |t: GLuint| gl.ctx().objs().textures[t as usize].mem.gpu;
    assert_eq!((d.target_gpu, d.target_w, d.target_h), (gpu(t0), 8, 8));
    assert_eq!(d.num_targets, 2);
    assert_eq!((d.targets[1].gpu, d.targets[1].w, d.targets[1].h), (gpu(t1), 4, 4), "its own size");
}

#[test]
fn a_draw_into_the_window_has_one_target() {
    let gl = Gl::new(8, 8);
    basic(&gl);
    let d = draw_tri(&gl).draw;
    assert_eq!(d.num_targets, 1);
    assert_eq!((d.targets[0].gpu, d.targets[0].w, d.targets[0].h), (d.target_gpu, 8, 8));
}

#[test]
fn the_uniform_snapshot_is_the_programs_own_array() {
    /* upstream 98f7331: the GPU buffer's contents between the copy and
     * the backend's read are the program's business. */
    let gl = Gl::new(8, 8);
    let prog = basic(&gl);
    // SAFETY: plain GL calls.
    unsafe { glUniform4f(glGetUniformLocation(prog, c"u_color".as_ptr()), 0.5, 0.25, 1.0, 1.0) };
    let d = draw_tri(&gl).draw;
    let fs_uniforms = gl.ctx().objs().programs[obj_index(prog)].fs_uniforms;
    assert_eq!(d.fs_uniform_cpu, fs_uniforms as *const c_void);
    assert!(d.fs_uniform_dwords as usize <= gl.ctx().objs().programs[obj_index(prog)].fs_uniform_cap as usize + 4);
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn a_blend_variants_constants_reach_the_snapshot_inside_the_array() {
    /* upstream 98f7331 puts glBlendColor in the host-side array; the C
     * array is fs_uniform_cap dwords long and the DMA reads four more,
     * so the port keeps room for them (see GlProgram). */
    let gl = Gl::new(16, 16);
    let prog = basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_BLEND);
        glBlendFunc(GL_CONSTANT_COLOR, GL_ONE_MINUS_CONSTANT_COLOR);
        glBlendColor(0.1, 0.2, 0.3, 0.4);
    }
    let d = draw_tri(&gl).draw;
    // SAFETY: the linked program's shader descriptor outlives the draw.
    let off = unsafe { (*d.fs).blend_consts_off };
    assert_ne!(off, SHC_NO_BLEND_CONSTS, "the variant reads the blend colour");
    let p = &gl.ctx().objs_ref().programs[obj_index(prog)];
    assert!(
        (off as usize) + 4 <= p.fs_uniform_cap as usize + context::BLEND_CONSTS_DWORDS,
        "the constants are inside the array the backend snapshots"
    );
    // SAFETY: the array holds fs_uniform_cap + BLEND_CONSTS_DWORDS dwords.
    let got = unsafe { core::slice::from_raw_parts(p.fs_uniforms.add(off as usize), 4) };
    assert_eq!(got, [0.1, 0.2, 0.3, 0.4]);
    assert_eq!(d.fs_uniform_cpu, p.fs_uniforms as *const c_void);
}

/// `vertex_array.draw_arrays_invalid_program` / `draw_elements_*`: a draw
/// into an incomplete framebuffer is GL_INVALID_FRAMEBUFFER_OPERATION even
/// with no program bound -- 4.4.5 outranks the missing program. The
/// argument errors still come first.
#[test]
fn a_draw_into_an_incomplete_framebuffer_outranks_the_missing_program() {
    let gl = Gl::new(16, 16);
    let mut fbo: GLuint = 0;
    // SAFETY: room for one name; an FBO with no attachment is incomplete.
    unsafe {
        framebuffer::glGenFramebuffers(1, &mut fbo);
        framebuffer::glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        crate::gl::program::glUseProgram(0);
        assert_eq!(gl.error(), GL_NO_ERROR);

        /* the argument errors come before the framebuffer */
        glDrawArrays(0xDEAD, 0, 1);
        assert_eq!(gl.error(), GL_INVALID_ENUM, "an unknown mode");
        glDrawArrays(GL_POINTS, 0, -1);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "a negative count");
        glDrawElements(GL_POINTS, 1, GL_FLOAT, core::ptr::null());
        assert_eq!(gl.error(), GL_INVALID_ENUM, "an index type ES has not");

        /* then the framebuffer, ahead of "no current program" */
        glDrawArrays(GL_POINTS, 0, 1);
        assert_eq!(gl.error(), GL_INVALID_FRAMEBUFFER_OPERATION);
        glDrawElements(GL_POINTS, 1, GL_UNSIGNED_SHORT, core::ptr::null());
        assert_eq!(gl.error(), GL_INVALID_FRAMEBUFFER_OPERATION);

        /* complete again: the missing program is what is left */
        framebuffer::glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDrawArrays(GL_POINTS, 0, 1);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }
}
