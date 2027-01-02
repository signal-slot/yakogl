// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glRenderbufferStorage.

use super::*;

#[test]
fn colour_storage_is_rgba8888_at_the_even_row_pitch() {
    /* whatever the (smaller) requested format: tex_pitch(w) * h * 4 bytes */
    let gl = TestGl::new(8, 8);
    for (format, w, h, bytes) in [
        (GL_RGBA4, 4, 4, 4 * 4 * 4),
        (GL_RGB565, 5, 3, 6 * 3 * 4),
        (GL_RGB5_A1, 1, 1, 2 * 4),
        (GL_RGBA8, 7, 2, 8 * 2 * 4),
        (GL_R8, 3, 5, 4 * 5 * 4),
    ] {
        gl.mem_events();
        let rb = rb_with_storage(format, w, h);
        assert_eq!(gl.error(), GL_NO_ERROR);
        let (gpu, size) = {
            let r = &gl.ctx().objs_ref().renderbuffers[rb as usize];
            assert_eq!((r.internalformat, r.width, r.height), (format, w as u32, h as u32));
            assert!(!r.external);
            (r.mem.gpu, r.mem.size)
        };
        assert_eq!(size, bytes);
        assert_eq!(gl.mem_events(), [MemEvent::Alloc { heap: HEAP_DATA, size: bytes, gpu }]);
    }
}

#[test]
fn depth_and_stencil_storage_owns_no_memory() {
    let gl = TestGl::new(8, 8);
    for format in [
        GL_DEPTH_COMPONENT16,
        GL_DEPTH_COMPONENT24,
        GL_DEPTH_COMPONENT32F,
        GL_STENCIL_INDEX8,
        GL_DEPTH24_STENCIL8,
        GL_DEPTH32F_STENCIL8,
    ] {
        if !renderbuffer_format_advertised(format) {
            continue; /* refused, see depth_component24_renderbuffer_follows_the_extension_list */
        }
        let rb = rb_with_storage(format, 16, 16);
        assert_eq!(gl.error(), GL_NO_ERROR, "0x{format:x}");
        let r = &gl.ctx().objs_ref().renderbuffers[rb as usize];
        assert_eq!((r.internalformat, r.width, r.height), (format, 16, 16));
        assert!(r.mem.impl_.is_null());
    }
    assert!(gl.mem_events().is_empty());
}

#[test]
fn storage_again_frees_the_old_allocation_first() {
    let gl = TestGl::new(8, 8);
    let rb = rb_with_storage(GL_RGBA4, 4, 4);
    let old = gl.ctx().objs().renderbuffers[rb as usize].mem.gpu;
    gl.mem_events();
    // SAFETY: plain GL call; the renderbuffer is still bound.
    unsafe { glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA4, 8, 2) };
    let new = gl.ctx().objs().renderbuffers[rb as usize].mem.gpu;
    assert_eq!(
        gl.mem_events(),
        [MemEvent::Free { gpu: old }, MemEvent::Alloc { heap: HEAP_DATA, size: 8 * 2 * 4, gpu: new }]
    );
    assert_eq!(gl.live_allocs(), 2);
}

#[test]
fn storage_changing_colour_to_depth_releases_the_colour_memory() {
    let gl = TestGl::new(8, 8);
    let rb = rb_with_storage(GL_RGBA4, 4, 4);
    // SAFETY: plain GL call.
    unsafe { glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH_COMPONENT16, 4, 4) };
    assert_eq!(gl.live_allocs(), 1);
    assert!(gl.ctx().objs().renderbuffers[rb as usize].mem.impl_.is_null());
}

#[test]
fn storage_of_zero_size_is_accepted_and_allocates_nothing() {
    let gl = TestGl::new(8, 8);
    let rb = rb_with_storage(GL_RGBA4, 0, 0);
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(gl.mem_events().is_empty());
    let r = &gl.ctx().objs_ref().renderbuffers[rb as usize];
    assert_eq!((r.internalformat, r.width, r.height), (GL_RGBA4, 0, 0));
}

#[test]
fn storage_at_the_maximum_size_is_accepted() {
    let gl = TestGl::new(8, 8);
    rb_with_storage(GL_DEPTH_COMPONENT16, 4096, 4096);
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(rb_param(GL_RENDERBUFFER_WIDTH), 4096);
    assert_eq!(rb_param(GL_RENDERBUFFER_HEIGHT), 4096);
}

#[test]
fn storage_size_errors_are_invalid_value_and_keep_the_old_storage() {
    let gl = TestGl::new(8, 8);
    let rb = rb_with_storage(GL_RGBA4, 4, 4);
    gl.mem_events();
    for (w, h) in [(-1, 4), (4, -1), (4097, 4), (4, 4097)] {
        // SAFETY: plain GL call.
        unsafe { glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA4, w, h) };
        assert_eq!(gl.error(), GL_INVALID_VALUE, "{w}x{h}");
    }
    assert!(gl.mem_events().is_empty());
    let r = &gl.ctx().objs_ref().renderbuffers[rb as usize];
    assert_eq!((r.width, r.height), (4, 4));
    assert!(!r.mem.impl_.is_null());
}

#[test]
fn storage_enum_errors() {
    let gl = TestGl::new(8, 8);
    gen_rb();
    // SAFETY: plain GL calls.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, 1);
        glRenderbufferStorage(GL_FRAMEBUFFER, GL_RGBA4, 4, 4);
        assert_eq!(gl.error(), GL_INVALID_ENUM, "target");
        for format in [GL_DEPTH_COMPONENT, GL_DEPTH_STENCIL, GL_LUMINANCE, 0] {
            glRenderbufferStorage(GL_RENDERBUFFER, format, 4, 4);
            assert_eq!(gl.error(), GL_INVALID_ENUM, "0x{format:x}");
        }
    }
    assert!(gl.mem_events().is_empty());
}

#[test]
fn storage_without_a_bound_renderbuffer_is_invalid_operation() {
    let gl = TestGl::new(8, 8);
    // SAFETY: plain GL call.
    unsafe { glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA4, 4, 4) };
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    assert!(gl.mem_events().is_empty());
}

#[test]
fn storage_allocation_failure_is_out_of_memory() {
    let gl = TestGl::new(8, 8);
    let rb = gen_rb();
    /* a pool with no room: one refused gpu_alloc alone is asked again after
     * the wait for held frees (`alloc_image_storage`) and given */
    gl.set_pool_budget(Some(0));
    // SAFETY: plain GL calls.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA4, 4, 4);
    }
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    assert_eq!(gl.live_allocs(), 1);
    assert!(gl.ctx().objs().renderbuffers[rb as usize].mem.impl_.is_null());
    gl.set_pool_budget(None);
    /* and it does not render */
    bound_fb();
    attach_rb(GL_COLOR_ATTACHMENT0, rb);
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT);
}

#[test]
fn storage_reallocation_failure_leaves_no_storage_and_no_leak() {
    let gl = TestGl::new(8, 8);
    let rb = rb_with_storage(GL_RGBA4, 4, 4);
    /* a pool with no room: one refused gpu_alloc alone is asked again after
     * the wait for held frees (`alloc_image_storage`) and given */
    gl.set_pool_budget(Some(0));
    // SAFETY: plain GL call.
    unsafe { glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA4, 8, 8) };
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    assert_eq!(gl.live_allocs(), 1, "the old storage was released, none took its place");
    assert!(gl.ctx().objs().renderbuffers[rb as usize].mem.impl_.is_null());
    gl.set_pool_budget(None);
    /* the next attempt succeeds */
    // SAFETY: plain GL call.
    unsafe { glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA4, 8, 8) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.live_allocs(), 2);
}
