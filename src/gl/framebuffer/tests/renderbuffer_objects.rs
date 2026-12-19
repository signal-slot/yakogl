// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! renderbuffers: gen / bind / delete / is.

use super::*;

#[test]
fn gen_renderbuffers_returns_distinct_nonzero_names() {
    let gl = TestGl::new(8, 8);
    let mut names = [0 as GLuint; 3];
    // SAFETY: room for three names.
    unsafe { glGenRenderbuffers(3, names.as_mut_ptr()) };
    assert!(names.iter().all(|&n| n != 0));
    assert!(names[0] != names[1] && names[1] != names[2] && names[0] != names[2]);
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.live_allocs(), 1, "names own no memory");
}

#[test]
fn gen_renderbuffers_negative_count_is_invalid_value() {
    let gl = TestGl::new(8, 8);
    let mut n: GLuint = 99;
    // SAFETY: a negative count writes nothing; null is tolerated.
    unsafe {
        glGenRenderbuffers(-1, &mut n);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glGenRenderbuffers(1, core::ptr::null_mut());
        assert_eq!(gl.error(), GL_NO_ERROR);
    }
    assert_eq!(n, 99);
}

#[test]
fn gen_renderbuffers_past_the_table_returns_zero_names() {
    let gl = TestGl::new(8, 8);
    let mut names = [77 as GLuint; MAX_RENDERBUFFERS + 2];
    // SAFETY: room for every name asked for.
    unsafe { glGenRenderbuffers(names.len() as GLsizei, names.as_mut_ptr()) };
    assert!(names[..MAX_RENDERBUFFERS - 1].iter().all(|&n| n != 0 && (n as usize) < MAX_RENDERBUFFERS));
    assert!(names[MAX_RENDERBUFFERS - 1..].iter().all(|&n| n == 0));
    /* an exhausted pool says so (upstream 7219228) */
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
}

#[test]
fn is_renderbuffer_false_until_first_bound() {
    let _gl = TestGl::new(8, 8);
    let rb = gen_rb();
    // SAFETY: plain GL calls.
    unsafe {
        assert_eq!(glIsRenderbuffer(rb), GL_FALSE_B);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        assert_eq!(glIsRenderbuffer(rb), GL_TRUE_B);
    }
}

#[test]
fn is_renderbuffer_for_bound_deleted_zero_and_out_of_range_names() {
    let gl = TestGl::new(8, 8);
    let rb = gen_rb();
    // SAFETY: plain GL calls.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        assert_eq!(glIsRenderbuffer(rb), GL_TRUE_B);
        assert_eq!(glIsRenderbuffer(0), GL_FALSE_B);
        assert_eq!(glIsRenderbuffer(rb + 1), GL_FALSE_B);
        assert_eq!(glIsRenderbuffer(MAX_RENDERBUFFERS as GLuint), GL_FALSE_B);
        glDeleteRenderbuffers(1, &rb);
        assert_eq!(glIsRenderbuffer(rb), GL_FALSE_B);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn bind_renderbuffer_records_the_binding_and_creates_unknown_names() {
    let gl = TestGl::new(8, 8);
    let rb = gen_rb();
    // SAFETY: plain GL calls.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        assert_eq!(gl.ctx().bound_renderbuffer, rb);
        glBindRenderbuffer(GL_RENDERBUFFER, 7);
        assert_eq!(gl.ctx().bound_renderbuffer, 7);
        assert_eq!(glIsRenderbuffer(7), GL_TRUE_B);
        glBindRenderbuffer(GL_RENDERBUFFER, 0);
        assert_eq!(gl.ctx().bound_renderbuffer, 0);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn bind_renderbuffer_errors_keep_the_binding() {
    let gl = TestGl::new(8, 8);
    let rb = gen_rb();
    // SAFETY: plain GL calls.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glBindRenderbuffer(GL_FRAMEBUFFER, 0);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        /* past the far-name table: GL_OUT_OF_MEMORY (gl/names.rs) */
        for i in 0..super::names::FAR_NAMES as GLuint {
            glBindRenderbuffer(GL_RENDERBUFFER, 0x1000 + i);
        }
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        assert_eq!(gl.error(), GL_NO_ERROR);
        glBindRenderbuffer(GL_RENDERBUFFER, MAX_RENDERBUFFERS as GLuint);
        assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    }
    assert_eq!(gl.ctx().bound_renderbuffer, rb);
}

#[test]
fn delete_renderbuffer_frees_its_storage_and_unbinds_it() {
    let gl = TestGl::new(8, 8);
    let rb = rb_with_storage(GL_RGBA4, 4, 4);
    let gpu = gl.ctx().objs().renderbuffers[rb as usize].mem.gpu;
    assert_eq!(gl.live_allocs(), 2);
    gl.mem_events();
    // SAFETY: one readable name.
    unsafe { glDeleteRenderbuffers(1, &rb) };
    assert_eq!(gl.mem_events(), [MemEvent::Free { gpu }]);
    assert_eq!(gl.live_allocs(), 1);
    assert_eq!(gl.ctx().bound_renderbuffer, 0);
    assert!(!gl.ctx().objs().renderbuffers[rb as usize].used);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn delete_renderbuffers_errors_and_ignored_names() {
    let gl = TestGl::new(8, 8);
    let rb = rb_with_storage(GL_RGBA4, 4, 4);
    let names = [0 as GLuint, rb + 1, MAX_RENDERBUFFERS as GLuint, GLuint::MAX];
    // SAFETY: a negative count reads nothing; four readable names; null is tolerated.
    unsafe {
        glDeleteRenderbuffers(-1, &rb);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glDeleteRenderbuffers(4, names.as_ptr());
        glDeleteRenderbuffers(1, core::ptr::null());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(gl.ctx().objs().renderbuffers[rb as usize].used);
    assert_eq!(gl.ctx().bound_renderbuffer, rb);
    assert_eq!(gl.live_allocs(), 2);
}
