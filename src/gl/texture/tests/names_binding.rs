// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! names, binding.

use super::*;

#[test]
fn gen_textures_returns_distinct_nonzero_names() {
    let gl = TestGl::new(4, 4);
    let mut names = [0u32; 5];
    // SAFETY: room for 5 names.
    unsafe { glGenTextures(5, names.as_mut_ptr()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    for (i, n) in names.iter().enumerate() {
        assert_ne!(*n, 0);
        assert!(!names[..i].contains(n));
    }
}

#[test]
fn gen_textures_negative_count_is_invalid_value() {
    let gl = TestGl::new(4, 4);
    let mut name = 77u32;
    // SAFETY: n < 0 writes nothing.
    unsafe { glGenTextures(-1, &mut name) };
    assert_eq!(gl.error(), GL_INVALID_VALUE);
    assert_eq!(name, 77);
}

#[test]
fn gen_textures_zero_and_null_are_no_ops() {
    let gl = TestGl::new(4, 4);
    let mut name = 77u32;
    // SAFETY: n == 0 writes nothing; a null array is tolerated.
    unsafe {
        glGenTextures(0, &mut name);
        glGenTextures(3, core::ptr::null_mut());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(name, 77);
}

#[test]
fn gen_textures_new_object_has_gl_defaults() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!(t.min_filter, GL_NEAREST_MIPMAP_LINEAR);
    assert_eq!(t.mag_filter, GL_LINEAR);
    assert_eq!((t.wrap_s, t.wrap_t), (GL_REPEAT, GL_REPEAT));
    assert_eq!((t.width, t.height), (0, 0));
    assert!(t.mem.impl_.is_null());
}

#[test]
fn gen_textures_skips_names_created_by_bind() {
    let gl = TestGl::new(4, 4);
    let mut names = [0u32; 3];
    // SAFETY: plain GL calls; room for 3 names.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, 2);
        glGenTextures(3, names.as_mut_ptr());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(!names.contains(&2));
    assert!(names.iter().all(|n| *n != 0));
}

#[test]
fn gen_textures_table_exhaustion_returns_zero_names() {
    let gl = TestGl::new(4, 4);
    let mut names = vec![0xFFFF_FFFFu32; MAX_TEXTURES + 1];
    // SAFETY: room for every name asked for.
    unsafe { glGenTextures(names.len() as GLsizei, names.as_mut_ptr()) };
    /* name 0 is reserved: MAX_TEXTURES - 1 objects exist */
    assert!(names[..MAX_TEXTURES - 1].iter().all(|n| *n != 0));
    assert_eq!(names[MAX_TEXTURES - 1..], [0, 0]);
    /* an exhausted pool says so instead of handing back zeros silently
     * (upstream 7219228) */
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
}

#[test]
fn active_texture_selects_the_unit() {
    let gl = TestGl::new(4, 4);
    // SAFETY: plain GL call.
    unsafe { glActiveTexture(GL_TEXTURE0 + CAP_COMBINED_TEXTURE_UNITS as u32 - 1) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.ctx().active_texture, CAP_COMBINED_TEXTURE_UNITS as u32 - 1);
}

#[test]
fn active_texture_out_of_range_is_invalid_enum() {
    let gl = TestGl::new(4, 4);
    // SAFETY: plain GL calls.
    unsafe { glActiveTexture(GL_TEXTURE0 + 1) };
    unsafe { glActiveTexture(GL_TEXTURE0 + CAP_COMBINED_TEXTURE_UNITS as u32) };
    assert_eq!(gl.error(), GL_INVALID_ENUM);
    unsafe { glActiveTexture(GL_TEXTURE0 - 1) };
    assert_eq!(gl.error(), GL_INVALID_ENUM);
    assert_eq!(gl.ctx().active_texture, 1, "the unit is unchanged");
}

#[test]
fn bind_texture_is_per_unit() {
    let gl = TestGl::new(4, 4);
    let a = new_tex();
    // SAFETY: plain GL calls.
    unsafe { glActiveTexture(GL_TEXTURE0 + 3) };
    let b = new_tex();
    let c = gl.ctx();
    assert_eq!(c.bound_texture_2d[0], a);
    assert_eq!(c.bound_texture_2d[3], b);
    assert_eq!(c.bound_texture_2d[1], 0);
    assert_eq!(c.objs().textures[a as usize].target, GL_TEXTURE_2D);
}

#[test]
fn bind_texture_creates_an_unknown_name() {
    let gl = TestGl::new(4, 4);
    // SAFETY: plain GL calls.
    unsafe { glBindTexture(GL_TEXTURE_2D, 42) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(unsafe { glIsTexture(42) }, GL_TRUE_B);
    assert_eq!(gl.ctx().objs().textures[42].min_filter, GL_NEAREST_MIPMAP_LINEAR);
}

#[test]
fn bind_texture_rebinding_keeps_the_object_state() {
    let gl = TestGl::new(4, 4);
    let a = new_tex();
    tex_image(0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(4));
    // SAFETY: plain GL calls.
    unsafe {
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glBindTexture(GL_TEXTURE_2D, 0);
        glBindTexture(GL_TEXTURE_2D, a);
    }
    let t = &gl.ctx().objs_ref().textures[a as usize];
    assert_eq!(t.wrap_s, GL_CLAMP_TO_EDGE);
    assert_eq!((t.width, t.height), (2, 2));
    assert_eq!(&storage(&gl, a)[..16], &ramp(4)[..]);
}

#[test]
fn bind_texture_bad_target_is_invalid_enum() {
    let gl = TestGl::new(4, 4);
    // SAFETY: plain GL call.
    unsafe { glBindTexture(BAD_TARGET, 1) };
    assert_eq!(gl.error(), GL_INVALID_ENUM);
    assert_eq!(gl.ctx().bound_texture_2d[0], 0);
    assert_eq!(unsafe { glIsTexture(1) }, GL_FALSE_B);
}

#[test]
fn bind_texture_name_beyond_the_table_is_a_far_name() {
    /* ES 2.0 binds names nobody generated (gl/names.rs): the name
     * borrows the top slot, below the default textures */
    let gl = TestGl::new(4, 4);
    // SAFETY: plain GL calls.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, MAX_TEXTURES as GLuint);
        assert_eq!(glIsTexture(MAX_TEXTURES as GLuint), GL_TRUE_B);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.ctx().bound_texture_2d[0], (MAX_TEXTURES - 1) as GLuint);
}

#[test]
fn is_texture_false_for_zero_unknown_and_out_of_range() {
    let _gl = TestGl::new(4, 4);
    // SAFETY: plain GL calls.
    unsafe {
        assert_eq!(glIsTexture(0), GL_FALSE_B);
        assert_eq!(glIsTexture(9), GL_FALSE_B);
        assert_eq!(glIsTexture(MAX_TEXTURES as GLuint), GL_FALSE_B);
        assert_eq!(glIsTexture(u32::MAX), GL_FALSE_B);
    }
}

#[test]
fn is_texture_false_until_first_bind() {
    /* GL ES 2.0 glIsTexture: "A name returned by glGenTextures, but not
     * yet associated with a texture by calling glBindTexture, is not the
     * name of a texture." */
    let _gl = TestGl::new(4, 4);
    let mut name = 0u32;
    // SAFETY: room for one name; plain GL calls.
    unsafe {
        glGenTextures(1, &mut name);
        assert_eq!(glIsTexture(name), GL_FALSE_B);
        glBindTexture(GL_TEXTURE_2D, name);
        assert_eq!(glIsTexture(name), GL_TRUE_B);
    }
}
