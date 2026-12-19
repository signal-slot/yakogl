// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! delete.

use super::*;

#[test]
fn delete_frees_storage_and_the_name() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    let gpu = gl.ctx().objs().textures[name as usize].mem.gpu;
    gl.mem_events();
    // SAFETY: one valid name.
    unsafe { glDeleteTextures(1, &name) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.mem_events(), [MemEvent::Free { gpu }]);
    assert_eq!(unsafe { glIsTexture(name) }, GL_FALSE_B);
    assert!(!gl.ctx().objs().textures[name as usize].used);
}

#[test]
fn delete_unbinds_from_every_unit() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    // SAFETY: plain GL calls; one valid name.
    unsafe {
        glActiveTexture(GL_TEXTURE0 + 5);
        glBindTexture(GL_TEXTURE_2D, name);
        glActiveTexture(GL_TEXTURE0 + 2);
    }
    let other = new_tex();
    unsafe { glDeleteTextures(1, &name) };
    let c = gl.ctx();
    assert_eq!(c.bound_texture_2d[0], 0);
    assert_eq!(c.bound_texture_2d[5], 0);
    assert_eq!(c.bound_texture_2d[2], other, "another texture's binding is untouched");
}

#[test]
fn delete_ignores_zero_unknown_and_out_of_range_names() {
    let gl = TestGl::new(4, 4);
    let keep = new_tex();
    let names = [0, 200, MAX_TEXTURES as GLuint, u32::MAX];
    // SAFETY: 4 names.
    unsafe { glDeleteTextures(4, names.as_ptr()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(unsafe { glIsTexture(keep) }, GL_TRUE_B);
}

#[test]
fn delete_negative_count_is_invalid_value() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    // SAFETY: n < 0 reads nothing.
    unsafe { glDeleteTextures(-1, &name) };
    assert_eq!(gl.error(), GL_INVALID_VALUE);
    assert_eq!(unsafe { glIsTexture(name) }, GL_TRUE_B);
}

#[test]
fn delete_null_array_is_a_no_op() {
    let gl = TestGl::new(4, 4);
    // SAFETY: a null array is tolerated.
    unsafe { glDeleteTextures(2, core::ptr::null()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn delete_same_name_twice_in_one_call_frees_once() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    gl.mem_events();
    let names = [name, name];
    // SAFETY: 2 names.
    unsafe { glDeleteTextures(2, names.as_ptr()) };
    assert_eq!(gl.mem_events().len(), 1);
}

#[test]
fn deleted_name_is_reused_with_fresh_state() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    // SAFETY: plain GL calls.
    unsafe {
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glDeleteTextures(1, &name);
    }
    let again = new_tex();
    assert_eq!(again, name, "the lowest free name is handed out");
    let t = &gl.ctx().objs_ref().textures[again as usize];
    assert_eq!(t.min_filter, GL_NEAREST_MIPMAP_LINEAR);
    assert_eq!((t.width, t.height), (0, 0));
    assert!(t.mem.impl_.is_null());
}

#[test]
fn delete_detaches_from_the_framebuffer() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    let mut fb = 0u32;
    // SAFETY: plain GL calls; room for one name.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, name, 0);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.ctx().framebuffers[fb as usize].color.name, name);
    unsafe { glDeleteTextures(1, &name) };
    let a = gl.ctx().framebuffers[fb as usize].color;
    assert_eq!((a.type_, a.name), (GL_NONE, 0));
}

#[test]
fn delete_external_texture_does_not_free_the_image() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let mut backing = vec![0u8; 64];
    let mem = external_mem(&mut backing);
    assert_eq!(texture_attach_external(gl.ctx(), &mem, 4, 4, backend::GLES_SURF_RGBA8888), 0);
    gl.mem_events();
    // SAFETY: one valid name.
    unsafe { glDeleteTextures(1, &name) };
    assert_eq!(gl.mem_events(), []);
    assert_eq!(unsafe { glIsTexture(name) }, GL_FALSE_B);
}
