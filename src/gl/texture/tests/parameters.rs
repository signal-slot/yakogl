// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! parameters.

use super::*;

fn get_param(pname: GLenum) -> GLint {
    let mut v: GLint = -1;
    // SAFETY: room for one value.
    unsafe { glGetTexParameteriv(GL_TEXTURE_2D, pname, &mut v) };
    v
}

#[test]
fn get_tex_parameter_reports_the_defaults() {
    let gl = TestGl::new(4, 4);
    new_tex();
    assert_eq!(get_param(GL_TEXTURE_MIN_FILTER), GL_NEAREST_MIPMAP_LINEAR as GLint);
    assert_eq!(get_param(GL_TEXTURE_MAG_FILTER), GL_LINEAR as GLint);
    assert_eq!(get_param(GL_TEXTURE_WRAP_S), GL_REPEAT as GLint);
    assert_eq!(get_param(GL_TEXTURE_WRAP_T), GL_REPEAT as GLint);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn tex_parameteri_round_trips() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    // SAFETY: plain GL calls.
    unsafe {
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_MIRRORED_REPEAT as GLint);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(get_param(GL_TEXTURE_MIN_FILTER), GL_LINEAR_MIPMAP_NEAREST as GLint);
    assert_eq!(get_param(GL_TEXTURE_MAG_FILTER), GL_NEAREST as GLint);
    assert_eq!(get_param(GL_TEXTURE_WRAP_S), GL_CLAMP_TO_EDGE as GLint);
    assert_eq!(get_param(GL_TEXTURE_WRAP_T), GL_MIRRORED_REPEAT as GLint);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.min_filter, t.mag_filter), (GL_LINEAR_MIPMAP_NEAREST, GL_NEAREST));
}

#[test]
fn tex_parameter_f_iv_fv_variants_set_the_same_state() {
    let gl = TestGl::new(4, 4);
    new_tex();
    // SAFETY: one value behind each pointer.
    unsafe {
        glTexParameterf(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLfloat);
        let wrap = GL_CLAMP_TO_EDGE as GLint;
        glTexParameteriv(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, &wrap);
        let mag = GL_NEAREST as GLfloat;
        glTexParameterfv(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, &mag);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(get_param(GL_TEXTURE_MIN_FILTER), GL_NEAREST as GLint);
    assert_eq!(get_param(GL_TEXTURE_WRAP_S), GL_CLAMP_TO_EDGE as GLint);
    assert_eq!(get_param(GL_TEXTURE_MAG_FILTER), GL_NEAREST as GLint);
    let mut f: GLfloat = -1.0;
    unsafe { glGetTexParameterfv(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, &mut f) };
    assert_eq!(f, GL_CLAMP_TO_EDGE as GLfloat);
}

#[test]
fn tex_parameters_belong_to_the_bound_object() {
    let gl = TestGl::new(4, 4);
    let a = new_tex();
    // SAFETY: plain GL calls.
    unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint) };
    let _b = new_tex();
    assert_eq!(get_param(GL_TEXTURE_MAG_FILTER), GL_LINEAR as GLint);
    unsafe { glBindTexture(GL_TEXTURE_2D, a) };
    assert_eq!(get_param(GL_TEXTURE_MAG_FILTER), GL_NEAREST as GLint);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn tex_parameter_es3_names_are_accepted_and_ignored() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    // SAFETY: plain GL calls.
    unsafe {
        for p in [
            GL_TEXTURE_WRAP_R,
            GL_TEXTURE_MIN_LOD,
            GL_TEXTURE_MAX_LOD,
            GL_TEXTURE_BASE_LEVEL,
            GL_TEXTURE_MAX_LEVEL,
            GL_TEXTURE_COMPARE_MODE,
            GL_TEXTURE_COMPARE_FUNC,
            GL_TEXTURE_SWIZZLE_R,
            GL_TEXTURE_SWIZZLE_G,
            GL_TEXTURE_SWIZZLE_B,
            GL_TEXTURE_SWIZZLE_A,
        ] {
            /* a value the parameter takes: WRAP_R, COMPARE_MODE and
             * COMPARE_FUNC are validated since 2026-09-24 (this set every
             * one to 1 before) */
            let v = match p {
                GL_TEXTURE_WRAP_R => GL_CLAMP_TO_EDGE as GLint,
                GL_TEXTURE_COMPARE_MODE => GL_NONE as GLint,
                GL_TEXTURE_COMPARE_FUNC => GL_LEQUAL as GLint,
                _ => 1,
            };
            glTexParameteri(GL_TEXTURE_2D, p, v);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_R, 1);
        assert_eq!(gl.error(), GL_INVALID_ENUM, "not a wrap mode");
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_COMPARE_FUNC, 1);
        assert_eq!(gl.error(), GL_INVALID_ENUM, "not a compare function");
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!(
        (t.min_filter, t.mag_filter, t.wrap_s, t.wrap_t),
        (GL_NEAREST_MIPMAP_LINEAR, GL_LINEAR, GL_REPEAT, GL_REPEAT)
    );
}

#[test]
fn tex_parameter_unknown_pname_is_invalid_enum() {
    let gl = TestGl::new(4, 4);
    new_tex();
    // SAFETY: plain GL call.
    unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_2D, 0) };
    assert_eq!(gl.error(), GL_INVALID_ENUM);
}

#[test]
fn tex_parameter_bad_target_is_invalid_enum() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    // SAFETY: plain GL call.
    unsafe { glTexParameteri(BAD_TARGET, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint) };
    assert_eq!(gl.error(), GL_INVALID_ENUM);
    assert_eq!(gl.ctx().objs().textures[name as usize].mag_filter, GL_LINEAR);
}

#[test]
fn tex_parameter_without_a_binding_addresses_the_default_texture_object() {
    /* This is what a conformance run does between test cases to put the
     * state back; every such call used to answer GL_INVALID_OPERATION,
     * so the run ended there (ES 3.0 3.8). */
    let gl = TestGl::new(4, 4);
    // SAFETY: plain GL call.
    unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(get_param(GL_TEXTURE_MAG_FILTER), GL_NEAREST as GLint);
    assert_eq!(gl.error(), GL_NO_ERROR);
    /* GL's initial values are the rest of the default object's state */
    assert_eq!(get_param(GL_TEXTURE_MIN_FILTER), GL_NEAREST_MIPMAP_LINEAR as GLint);
    assert_eq!(get_param(GL_TEXTURE_WRAP_S), GL_REPEAT as GLint);
    /* each target has its own, and a cube one is six faces */
    let (d2d, dcube) = (&gl.ctx().objs_ref().textures[MAX_TEXTURES], &gl.ctx().objs_ref().textures[MAX_TEXTURES + 1]);
    assert_eq!(d2d.mag_filter, GL_NEAREST);
    assert!(!dcube.used, "an untouched target has no object yet");
    // SAFETY: plain GL call.
    unsafe { glTexParameteri(GL_TEXTURE_CUBE_MAP_NEGATIVE_X, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint) };
    let dcube = &gl.ctx().objs_ref().textures[MAX_TEXTURES + 1];
    assert_eq!((dcube.used, dcube.target, dcube.layers), (true, GL_TEXTURE_CUBE_MAP, 6));
    assert_eq!(gl.ctx().objs().textures[MAX_TEXTURES].mag_filter, GL_NEAREST, "the 2D one is untouched");
}

#[test]
fn tex_parameter_null_vectors_are_ignored() {
    let gl = TestGl::new(4, 4);
    new_tex();
    // SAFETY: null pointers are tolerated.
    unsafe {
        glTexParameteriv(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, core::ptr::null());
        glTexParameterfv(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, core::ptr::null());
        glGetTexParameteriv(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, core::ptr::null_mut());
        glGetTexParameterfv(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, core::ptr::null_mut());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn get_tex_parameter_unknown_pname_is_invalid_enum() {
    let gl = TestGl::new(4, 4);
    new_tex();
    assert_eq!(get_param(GL_TEXTURE_2D), -1);
    assert_eq!(gl.error(), GL_INVALID_ENUM);
    // SAFETY: room for one value.
    unsafe {
        let mut v: GLint = -1;
        glGetTexParameteriv(BAD_TARGET, GL_TEXTURE_WRAP_S, &mut v);
        assert_eq!(v, -1);
    }
    assert_eq!(gl.error(), GL_INVALID_ENUM);
}

#[test]
fn get_tex_parameterfv_writes_nothing_on_an_error() {
    /* ES 2.0.25 2.5: "no change is made to these values" (0 was written
     * until issue #128) */
    let gl = TestGl::new(4, 4);
    new_tex();
    let mut f: GLfloat = -1.0;
    // SAFETY: room for one value.
    unsafe { glGetTexParameterfv(GL_TEXTURE_2D, GL_TEXTURE_2D, &mut f) };
    assert_eq!(f, -1.0);
    assert_eq!(gl.error(), GL_INVALID_ENUM);
}

#[test]
fn tex_parameter_invalid_value_is_invalid_enum() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    // SAFETY: plain GL calls.
    unsafe {
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_REPEAT as GLint);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        /* the mipmap filters are minification-only */
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_LINEAR as GLint);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, 0);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
    }
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!(
        (t.min_filter, t.mag_filter, t.wrap_s, t.wrap_t),
        (GL_NEAREST_MIPMAP_LINEAR, GL_LINEAR, GL_REPEAT, GL_REPEAT)
    );
}
