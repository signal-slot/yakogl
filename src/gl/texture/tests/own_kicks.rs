// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! What a CPU write of a texture's texels waits for (`settle_texture`,
//! `take_pe_order`): the pending kicks that use the texture, through the
//! backend's wait for one kick, and not every kick of the process. Issue
//! #32151: on the AM62P a UI window's small glTexSubImage2D waited 16-34 ms
//! for another context's long render, which never touched the texture.
//!
//! The kick model is the mock's (testutil.rs): kicks of every context are
//! one sequence, a submitted kick stays pending until the core waits for it,
//! `finish` completes every submitted kick, and `wait_kick(k)` completes `k`
//! and the kicks before it.

use super::*;
use crate::backend::GLES_SURF_RGBA8888;
use crate::gl::context::{
    gl_context_create_for_surface, gl_context_destroy, gl_context_set_current, GROUP_NONE, MAX_CONTEXTS,
};
use crate::gl::state::{glClear, glClearColor, glFlush};
use crate::osal::{self, OsalGpuMem, OSAL_MEM_DATA};

/// Another GL context, of its own share group, on a 4x4 surface of its own:
/// "context A", whose kicks never touch the `TestGl` context's textures.
/// The `TestGl` context stays current between its calls. Declare it after
/// the `TestGl` guard.
struct OtherContext {
    ctx: *mut GlContext,
    restore: *mut GlContext,
    surface: OsalGpuMem,
}

impl OtherContext {
    /// `None` in a build with one context (`YAKOGL_MAX_CONTEXTS=1`).
    fn new(gl: &TestGl) -> Option<OtherContext> {
        if MAX_CONTEXTS < 2 {
            return None;
        }
        let restore = gl.ctx() as *mut GlContext;
        let mut surface = OsalGpuMem::ZERO;
        assert_eq!(osal::gpu_alloc(heap_data(), 4 * 4 * 4, OSAL_MEM_DATA, &mut surface), 0);
        // SAFETY: a live surface; tests are serialised by the TestGl guard.
        let ctx = unsafe { gl_context_create_for_surface(&mut surface, 4, 4, GLES_SURF_RGBA8888, 0, GROUP_NONE) };
        assert!(!ctx.is_null());
        // SAFETY: the TestGl context outlives this guard.
        unsafe { gl_context_set_current(restore) };
        Some(OtherContext { ctx, restore, surface })
    }

    /// Context A clears its own surface and submits the frame: the kick,
    /// left pending (a long render). The `TestGl` context is current again.
    fn render(&self, gl: &TestGl) -> u32 {
        let before = gl.submitted();
        // SAFETY: both contexts are live; plain GL calls.
        unsafe {
            gl_context_set_current(self.ctx);
            glClearColor(0.0, 0.0, 1.0, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
            glFlush();
            gl_context_set_current(self.restore);
        }
        let k = gl.submitted();
        assert_eq!(k, before + 1, "context A submitted one kick");
        assert!(gl.kick_pending(k));
        k
    }
}

impl Drop for OtherContext {
    fn drop(&mut self) {
        // SAFETY: the context made in `new`; `restore` outlives this guard.
        unsafe {
            gl_context_destroy(self.ctx);
            gl_context_set_current(self.restore);
        }
        osal::gpu_free(&mut self.surface);
    }
}

/// The `TestGl` context ("context B") clears its own surface and submits
/// it, and that kick is noted as one that sampled texture `name` (what a
/// draw sampling it records in `last_use`). The kick, left pending.
fn b_kick_sampling(gl: &TestGl, name: GLuint) -> u32 {
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(1.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glFlush();
    }
    let k = gl.submitted();
    assert!(gl.kick_pending(k));
    gl.ctx().objs().textures[name as usize].last_use = k;
    k
}

/// Texture `name` becomes colour attachment 0 of a new framebuffer, bound,
/// and a glClear of it is issued (not submitted).
fn clear_into(name: GLuint) {
    let mut fb: GLuint = 0;
    // SAFETY: room for one name; plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, name, 0);
        glClearColor(0.0, 1.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
    }
}

/// A 4x4 RGBA8 texture of 7s, bound.
fn texture_t() -> GLuint {
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[7u8; 64]);
    name
}

#[test]
fn a_sub_image_after_its_sampling_kick_completed_waits_for_no_other_contexts_kick() {
    /* (a) B's kick that sampled T has completed; A's kick, which never
     * touches T, is pending: the write waits for nothing and submits
     * nothing */
    let gl = TestGl::new(4, 4);
    gl.backend_waits_for_kicks();
    let Some(a) = OtherContext::new(&gl) else { return };
    let name = texture_t();
    let kb = b_kick_sampling(&gl, name);
    gl.complete_kicks(kb);
    let ka = a.render(&gl);
    gl.clear_recordings();
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &[9, 9, 9, 9]);
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!((gl.flushes(), gl.finishes()), (0, 0), "nothing submitted, nothing finished");
    assert_eq!(gl.waited_kicks(), [], "no kick waited for");
    assert!(gl.kick_pending(ka), "context A's kick keeps running");
    assert_eq!(storage(&gl, name)[..4], [9, 9, 9, 9]);
    gl.complete_kicks(gl.submitted());
}

#[test]
fn a_sub_image_under_a_pending_sampling_kick_waits_for_that_kick_alone() {
    /* (b) B's kick that sampled T is pending, and A submitted a kick after
     * it: the write waits for B's kick, and A's keeps running. It used to
     * flush and finish, which waited out A's kick too */
    let gl = TestGl::new(4, 4);
    gl.backend_waits_for_kicks();
    let Some(a) = OtherContext::new(&gl) else { return };
    let name = texture_t();
    let kb = b_kick_sampling(&gl, name);
    let ka = a.render(&gl);
    assert!(ka > kb);
    gl.clear_recordings();
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &[9, 9, 9, 9]);
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.waited_kicks(), [kb], "the kick that sampled T, waited for alone");
    assert_eq!((gl.flushes(), gl.finishes()), (0, 0), "no submit, no finish");
    assert!(!gl.kick_pending(kb));
    assert!(gl.kick_pending(ka), "context A's kick keeps running");
    assert_eq!(storage(&gl, name)[..4], [9, 9, 9, 9]);
    gl.complete_kicks(gl.submitted());
}

#[test]
fn a_sub_image_under_a_pending_kick_rendering_into_it_waits_for_that_kick_alone() {
    /* (b) the same for a kick of B that renders into T
     * (`framebuffer::texture_target_use`) */
    let gl = TestGl::new(4, 4);
    gl.backend_waits_for_kicks();
    let Some(a) = OtherContext::new(&gl) else { return };
    let name = texture_t();
    clear_into(name);
    // SAFETY: plain GL call.
    unsafe { glFlush() };
    let kb = gl.submitted();
    assert!(gl.kick_pending(kb));
    let ka = a.render(&gl);
    gl.clear_recordings();
    // SAFETY: plain GL call.
    unsafe { glBindTexture(GL_TEXTURE_2D, name) };
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &[9, 9, 9, 9]);
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.waited_kicks(), [kb], "the kick rendering into T, waited for alone");
    assert_eq!((gl.flushes(), gl.finishes()), (0, 0), "no submit, no finish");
    assert!(gl.kick_pending(ka), "context A's kick keeps running");
    gl.complete_kicks(gl.submitted());
}

#[test]
fn a_sub_image_under_the_open_frame_rendering_into_it_submits_and_waits_for_that_frame() {
    /* (c) the use is the open frame (a clear into T recorded, nothing
     * submitted): that frame is submitted and waited for, by kick */
    let gl = TestGl::new(4, 4);
    gl.backend_waits_for_kicks();
    let Some(a) = OtherContext::new(&gl) else { return };
    let ka = a.render(&gl);
    let name = texture_t();
    clear_into(name);
    let open = gl.kick_id();
    gl.clear_recordings();
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &[9, 9, 9, 9]);
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.draws().len(), 1, "the clear into T went out first");
    assert_eq!(gl.flushes(), 1, "the open frame was submitted");
    assert_eq!(gl.submitted(), open, "as the kick it was recording");
    assert_eq!(gl.waited_kicks(), [open], "and waited for by its kick");
    assert_eq!(gl.finishes(), 0, "no finish");
    assert!(!gl.kick_pending(open));
    /* A's kick was submitted before it: the GPU ran it first */
    assert!(!gl.kick_pending(ka));
    assert_eq!(storage(&gl, name)[..4], [9, 9, 9, 9]);
}

#[test]
fn a_sub_image_of_an_external_image_still_finishes() {
    /* an EGLImage's storage has users this context does not know: every
     * kick is waited for, A's too */
    let gl = TestGl::new(4, 4);
    gl.backend_waits_for_kicks();
    let Some(a) = OtherContext::new(&gl) else { return };
    let _name = new_tex();
    let mut backing = vec![0u8; 4 * 4 * 4];
    let mem = external_mem(&mut backing);
    assert_eq!(texture_attach_external(gl.ctx(), &mem, 4, 4, GLES_SURF_RGBA8888), 0);
    let ka = a.render(&gl);
    gl.clear_recordings();
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &[9, 9, 9, 9]);
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.finishes(), 1, "finished");
    assert!(!gl.kick_pending(ka));
}

#[test]
fn a_sub_image_on_a_backend_without_the_wait_for_one_kick_finishes() {
    /* no `wait_kick`: flush and finish, as before */
    let gl = TestGl::new(4, 4);
    let Some(a) = OtherContext::new(&gl) else { return };
    let name = texture_t();
    let kb = b_kick_sampling(&gl, name);
    let ka = a.render(&gl);
    gl.clear_recordings();
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &[9, 9, 9, 9]);
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!((gl.flushes(), gl.finishes()), (1, 1));
    assert!(!gl.kick_pending(kb) && !gl.kick_pending(ka));
}

#[test]
fn the_pixel_engine_order_conversion_waits_for_the_sampling_kick_alone() {
    /* take_pe_order (the GC7000's B,G,R,A targets) converts texels the CPU
     * wrote before the first render into the texture: it waits for the
     * pending kick that sampled them, not for context A's */
    let gl = TestGl::new(4, 4);
    gl.backend_like_gc7000_waiting_for_kicks();
    let Some(a) = OtherContext::new(&gl) else { return };
    let name = new_tex();
    tex_image(0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &[1, 2, 3, 4, 1, 2, 3, 4, 1, 2, 3, 4, 1, 2, 3, 4]);
    let kb = b_kick_sampling(&gl, name);
    let ka = a.render(&gl);
    gl.clear_recordings();
    take_pe_order(gl.ctx(), name as usize);
    assert_eq!(gl.waited_kicks(), [kb], "the kick that sampled T, waited for alone");
    assert_eq!((gl.flushes(), gl.finishes()), (0, 0), "no submit, no finish");
    assert!(gl.kick_pending(ka), "context A's kick keeps running");
    assert!(gl.ctx().objs_ref().textures[name as usize].pe_order);
    assert_eq!(storage(&gl, name)[..4], [3, 2, 1, 4], "converted to B,G,R,A");
    gl.complete_kicks(gl.submitted());
}
