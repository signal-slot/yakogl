// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! external (EGLImage) renderbuffer storage.

use super::*;

fn external_mem(bytes: usize) -> OsalGpuMem {
    let mut mem = OsalGpuMem::ZERO;
    assert_eq!(osal::gpu_alloc(HEAP_DATA, bytes, OSAL_MEM_DATA, &mut mem), 0);
    mem
}

#[test]
fn attach_external_makes_the_bound_renderbuffer_an_rgba_target() {
    let gl = TestGl::new(8, 8);
    let mut ext = external_mem(4 * 2 * 4);
    let rb = gen_rb();
    // SAFETY: plain GL call.
    unsafe { glBindRenderbuffer(GL_RENDERBUFFER, rb) };
    assert_eq!(renderbuffer_attach_external(gl.ctx(), &ext, 4, 2), 0);
    {
        let r = &gl.ctx().objs_ref().renderbuffers[rb as usize];
        assert!(r.external);
        assert_eq!((r.mem.gpu, r.internalformat, r.width, r.height), (ext.gpu, GL_RGBA, 4, 2));
    }
    bound_fb();
    attach_rb(GL_COLOR_ATTACHMENT0, rb);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    let (mem, w, h, _) = fb_target(gl.ctx()).unwrap();
    assert_eq!((mem.gpu, w, h), (ext.gpu, 4, 2));
    // SAFETY: one readable name.
    unsafe { glDeleteRenderbuffers(1, &rb) };
    osal::gpu_free(&mut ext);
}

#[test]
fn attach_external_rejects_empty_sizes_and_no_binding() {
    let gl = TestGl::new(8, 8);
    let mut ext = external_mem(64);
    assert_eq!(renderbuffer_attach_external(gl.ctx(), &ext, 4, 4), -1, "no renderbuffer bound");
    let rb = rb_with_storage(GL_RGBA4, 2, 2);
    let own = gl.ctx().objs().renderbuffers[rb as usize].mem.gpu;
    assert_eq!(renderbuffer_attach_external(gl.ctx(), &ext, 0, 4), -1);
    assert_eq!(renderbuffer_attach_external(gl.ctx(), &ext, 4, 0), -1);
    let r = &gl.ctx().objs_ref().renderbuffers[rb as usize];
    assert_eq!((r.mem.gpu, r.external, r.width), (own, false, 2), "a rejected attach changes nothing");
    osal::gpu_free(&mut ext);
}

#[test]
fn attach_external_releases_owned_storage_but_never_the_external_one() {
    let gl = TestGl::new(8, 8);
    let mut ext = external_mem(4 * 4 * 4);
    let mut ext2 = external_mem(4 * 4 * 4);
    let rb = rb_with_storage(GL_RGBA4, 4, 4);
    let own = gl.ctx().objs().renderbuffers[rb as usize].mem.gpu;
    gl.mem_events();

    assert_eq!(renderbuffer_attach_external(gl.ctx(), &ext, 4, 4), 0);
    assert_eq!(gl.mem_events(), [MemEvent::Free { gpu: own }], "the renderbuffer's own storage goes");

    /* replaced by another external buffer: the first is not freed */
    assert_eq!(renderbuffer_attach_external(gl.ctx(), &ext2, 4, 4), 0);
    assert!(gl.mem_events().is_empty());

    /* glRenderbufferStorage gives it its own storage again, leaving the image's alone */
    // SAFETY: plain GL call.
    unsafe { glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA4, 2, 2) };
    let new = gl.ctx().objs().renderbuffers[rb as usize].mem.gpu;
    assert!(!gl.ctx().objs().renderbuffers[rb as usize].external);
    assert_eq!(gl.mem_events(), [MemEvent::Alloc { heap: HEAP_DATA, size: 2 * 2 * 4, gpu: new }]);

    /* deleting while external frees nothing */
    assert_eq!(renderbuffer_attach_external(gl.ctx(), &ext, 4, 4), 0);
    gl.mem_events();
    // SAFETY: one readable name.
    unsafe { glDeleteRenderbuffers(1, &rb) };
    assert!(gl.mem_events().is_empty());
    assert_eq!(gl.gpu_bytes(ext.gpu, 4).len(), 4, "the external buffer is still allocated");

    osal::gpu_free(&mut ext);
    osal::gpu_free(&mut ext2);
    assert_eq!(gl.live_allocs(), 1);
}

#[test]
fn destroying_the_context_leaves_external_renderbuffer_storage_alone() {
    let gl = TestGl::new(8, 8);
    let mut ext = external_mem(4 * 4 * 4);
    {
        let _s = SurfaceCtx::new(&gl, 2, 2, GLES_SURF_RGBA8888, 2 * 2 * 4);
        let rb = gen_rb();
        // SAFETY: plain GL call; the extra context is current.
        unsafe {
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            assert_eq!(gl_renderbuffer_attach_external(&ext, 4, 4, core::ptr::null_mut()), 0);
        }
        gl.mem_events();
    }
    let freed_ext = gl.take_faults().is_empty() && gl.mem_events().contains(&MemEvent::Free { gpu: ext.gpu });
    osal::gpu_free(&mut ext);
    /* the mock reports the owner's free as a double free here */
    assert_eq!(gl.live_allocs(), 1);
    assert!(!freed_ext, "the context released storage it does not own");
}

#[test]
fn c_abi_attach_external_needs_a_descriptor() {
    let gl = TestGl::new(8, 8);
    rb_with_storage(GL_RGBA4, 2, 2);
    // SAFETY: null is tolerated.
    assert_eq!(unsafe { gl_renderbuffer_attach_external(core::ptr::null(), 4, 4, core::ptr::null_mut()) }, -1);
    assert_eq!(gl.live_allocs(), 2);
}
