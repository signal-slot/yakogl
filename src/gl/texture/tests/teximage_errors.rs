// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glTexImage2D: argument errors.

use super::*;

#[test]
fn tex_image_bad_target_is_invalid_enum() {
    let gl = TestGl::new(4, 4);
    new_tex();
    // SAFETY: null pixels.
    unsafe {
        glTexImage2D(GL_TEXTURE_CUBE_MAP, 0, GL_RGBA as GLint, 4, 4, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null())
    };
    assert_eq!(gl.error(), GL_INVALID_ENUM);
}

#[test]
fn tex_image_negative_or_too_deep_level_is_invalid_value() {
    let gl = TestGl::new(4, 4);
    new_tex();
    tex_image(-1, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    assert_eq!(gl.error(), GL_INVALID_VALUE);
    tex_image(CAP_MIP_LEVELS as GLint, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    assert_eq!(gl.error(), GL_INVALID_VALUE);
}

#[test]
fn tex_image_negative_size_or_border_is_invalid_value() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, -1, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    assert_eq!(gl.error(), GL_INVALID_VALUE);
    tex_image(0, 4, -1, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    assert_eq!(gl.error(), GL_INVALID_VALUE);
    // SAFETY: null pixels.
    unsafe { glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 4, 4, 1, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null()) };
    assert_eq!(gl.error(), GL_INVALID_VALUE);
    assert!(gl.ctx().objs().textures[name as usize].mem.impl_.is_null(), "nothing was allocated");
}

#[test]
fn tex_image_without_a_binding_defines_the_default_texture_object() {
    /* ES 3.0 3.8: name 0 is not "no texture". Every target has a default
     * texture object, and glTexImage2D addresses it while nothing else
     * is bound; refusing made a conformance run's state reset fail. */
    let gl = TestGl::new(4, 4);
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = &gl.ctx().objs_ref().textures[MAX_TEXTURES];
    assert_eq!((d.used, d.target, d.width, d.height), (true, GL_TEXTURE_2D, 4, 4));
    assert!(!d.mem.impl_.is_null(), "the default object has storage of its own");
    /* the names are untouched: the default is not one of them */
    // SAFETY: plain GL call.
    assert_eq!(unsafe { glIsTexture(0) }, GL_FALSE_B);
}

#[test]
fn tex_image_unknown_format_or_type_is_invalid_enum() {
    /* an enum that is no pixel type at all is GL_INVALID_ENUM; a known
     * one in a combination table 3.2 does not list is
     * GL_INVALID_OPERATION (the same rule as glTexSubImage2D and
     * glReadPixels) */
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 1, 1, GL_RGBA, 0x1234, &[1, 2, 3, 4]);
    assert_eq!(gl.error(), GL_INVALID_ENUM, "no such type");
    tex_image(0, 1, 1, GL_DEPTH_STENCIL, GL_UNSIGNED_BYTE, &[1, 2, 3, 4]);
    assert_eq!(gl.error(), GL_INVALID_OPERATION, "DEPTH_STENCIL takes UNSIGNED_INT_24_8");
    tex_image(0, 1, 1, GL_DEPTH_COMPONENT, GL_UNSIGNED_BYTE, &[1, 2, 3, 4]);
    assert_eq!(gl.error(), GL_INVALID_OPERATION, "DEPTH_COMPONENT takes the integer and float types");
    assert_eq!(gl.ctx().objs().textures[name as usize].width, 0, "nothing was defined");
    /* the depth pairs the spec lists are accepted (the texels are
     * stored as floats: a_depth_upload_is_one_float_per_texel) */
    tex_image(0, 1, 1, GL_DEPTH_COMPONENT, GL_UNSIGNED_SHORT, &[1, 2]);
    assert_eq!(gl.error(), GL_NO_ERROR);
    tex_image(0, 1, 1, GL_DEPTH_STENCIL, GL_UNSIGNED_INT_24_8, &[1, 2, 3, 4]);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

/// A depth upload is stored as one float per texel in [0, 1] (R32F
/// storage): an unsigned integer over its type's maximum, the top 24
/// bits of a UNSIGNED_INT_24_8 texel, a float clamped to [0, 1]
/// (ES 3.0.6 3.8.3). A
/// shadow look-up compares these values; until 2026-09-26 none were
/// stored and every depth texel read 0.
/// Revert check: with the depth arm of src_texel_float removed the
/// middle values read 0 (the colour path's single byte).
#[test]
fn a_depth_upload_is_one_float_per_texel() {
    let gl = TestGl::new(4, 4);
    let f32s = |b: Vec<u8>, n: usize| -> Vec<f32> {
        (0..n).map(|i| f32::from_ne_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]])).collect()
    };
    let u16s = |v: &[u16]| v.iter().flat_map(|x| x.to_ne_bytes()).collect::<Vec<u8>>();
    let u32s = |v: &[u32]| v.iter().flat_map(|x| x.to_ne_bytes()).collect::<Vec<u8>>();
    let fs = |v: &[f32]| v.iter().flat_map(|x| x.to_ne_bytes()).collect::<Vec<u8>>();
    /* (internal format, format, type, two texels, the floats stored) */
    type Case = (GLenum, GLenum, GLenum, Vec<u8>, [f32; 2]);
    let cases: [Case; 5] = [
        (
            GL_DEPTH_COMPONENT16,
            GL_DEPTH_COMPONENT,
            GL_UNSIGNED_SHORT,
            u16s(&[0x4000, 0xffff]),
            [16384.0 / 65535.0, 1.0],
        ),
        (GL_DEPTH_COMPONENT24, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT, u32s(&[0x8000_0000, 0]), [0.5, 0.0]),
        (GL_DEPTH_COMPONENT32F, GL_DEPTH_COMPONENT, GL_FLOAT, fs(&[0.25, 7.0]), [0.25, 1.0]),
        (
            GL_DEPTH24_STENCIL8,
            GL_DEPTH_STENCIL,
            GL_UNSIGNED_INT_24_8,
            u32s(&[(0x40_0000 << 8) | 0x77, 0xffff_ff00]),
            [4194304.0 / 16777215.0, 1.0],
        ),
        (
            GL_DEPTH32F_STENCIL8,
            GL_DEPTH_STENCIL,
            GL_FLOAT_32_UNSIGNED_INT_24_8_REV,
            [fs(&[0.75]), u32s(&[0x55]), fs(&[-1.0]), u32s(&[0x55])].concat(),
            [0.75, 0.0],
        ),
    ];
    for (ifmt, fmt, ty, data, want) in cases {
        if crate::REPORT_ES2
            && (matches!(ifmt, GL_DEPTH_COMPONENT32F | GL_DEPTH32F_STENCIL8)
                || (ifmt == GL_DEPTH_COMPONENT24 && !es2_depth24_texture_listed()))
        {
            continue; /* ES 3.0's names (depth_image_error) */
        }
        let name = new_tex();
        // SAFETY: `data` holds a 2x1 image of (fmt, ty).
        unsafe { glTexImage2D(GL_TEXTURE_2D, 0, ifmt as GLint, 2, 1, 0, fmt, ty, ptr(&data)) };
        assert_eq!(gl.error(), GL_NO_ERROR, "0x{ifmt:x}");
        assert_eq!(gl.ctx().objs().textures[name as usize].texfmt, GLES_TEXFMT_R32F, "0x{ifmt:x}");
        let got = f32s(storage(&gl, name), 2);
        for (g, w) in got.iter().zip(want) {
            assert!((g - w).abs() < 1e-6, "0x{ifmt:x}: {got:?}, want {want:?}");
        }
    }
}

/// glTexSubImage3D takes a depth image into a 2D array (dEQP uploads
/// its 2D array shadow textures so: 144 AM62P texture.shadow cases were
/// GL_INVALID_ENUM) and refuses one into a 3D texture with
/// GL_INVALID_OPERATION, as glTexImage3D does (ES 3.0.6 3.8.3).
#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn a_depth_sub_image_goes_into_a_2d_array_and_not_a_3d_texture() {
    let gl = TestGl::new(4, 4);
    let one = 0x8000u16.to_ne_bytes();
    let arr = bind_new(GL_TEXTURE_2D_ARRAY);
    // SAFETY: plain GL calls; `one` is one USHORT depth texel.
    unsafe {
        glTexStorage3D(GL_TEXTURE_2D_ARRAY, 1, GL_DEPTH_COMPONENT16, 2, 2, 2);
        assert_eq!(gl.error(), GL_NO_ERROR);
        glTexSubImage3D(GL_TEXTURE_2D_ARRAY, 0, 1, 0, 1, 1, 1, 1, GL_DEPTH_COMPONENT, GL_UNSIGNED_SHORT, ptr(&one));
    }
    assert_eq!(gl.error(), GL_NO_ERROR, "a depth image into layer 1 of a 2D array");
    let b = storage(&gl, arr);
    let t = &gl.ctx().objs().textures[arr as usize];
    /* layer 1, texel (1, 0): after layer 0's rows, at the layer's pitch */
    let at = ((t.level_pitch(2) * 2) as usize + 1) * 4;
    let v = f32::from_ne_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
    assert!((v - 32768.0 / 65535.0).abs() < 1e-6, "stored {v}");
    let _vol = bind_new(GL_TEXTURE_3D);
    // SAFETY: plain GL calls.
    unsafe {
        glTexStorage3D(GL_TEXTURE_3D, 1, GL_RGBA8, 2, 2, 2);
        glTexSubImage3D(GL_TEXTURE_3D, 0, 0, 0, 0, 1, 1, 1, GL_DEPTH_COMPONENT, GL_UNSIGNED_SHORT, ptr(&one));
    }
    assert_eq!(gl.error(), GL_INVALID_OPERATION, "no depth image in a 3D texture");
}

/// glTexSubImage2D takes a depth image on the ES 3.0 surface (stored
/// as the float it names, like a full upload) and refuses one on the
/// ES 2.0 surface, which claims no GL_OES_depth_texture.
#[test]
fn a_depth_sub_image_2d_is_es3s() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let zero = [0u8; 2 * 2 * 2];
    let one = 0xffffu16.to_ne_bytes();
    // SAFETY: plain GL calls; `zero` is a 2x2 USHORT image, `one` one texel.
    unsafe {
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_DEPTH_COMPONENT16 as GLint,
            2,
            2,
            0,
            GL_DEPTH_COMPONENT,
            GL_UNSIGNED_SHORT,
            ptr(&zero),
        );
        assert_eq!(gl.error(), GL_NO_ERROR);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 1, 0, 1, 1, GL_DEPTH_COMPONENT, GL_UNSIGNED_SHORT, ptr(&one));
    }
    if crate::REPORT_ES2 && !crate::gl::state::DEPTH_TEXTURE_EXTENSIONS {
        assert_eq!(gl.error(), GL_INVALID_ENUM, "no depth sub-image without GL_OES_depth_texture");
        return;
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let b = storage(&gl, name);
    let v = f32::from_ne_bytes([b[4], b[5], b[6], b[7]]);
    assert_eq!(v, 1.0, "texel (1, 0) now holds 1.0");
}

/// glTexImage2D's depth rules (`es3_image_check`, and `depth_image_error` on
/// the ES 2.0 surface). Both surfaces: the
/// internal format's base is the format, either way round. The ES 2.0
/// surface: GL_OES_depth_texture and GL_OES_packed_depth_stencil's
/// types, GL_TEXTURE_2D only, and no ES 3.0 sized depth names.
#[test]
fn a_depth_image_follows_the_depth_texture_rules() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    let img = |target: GLenum, ifmt: GLenum, fmt: GLenum, ty: GLenum| {
        // SAFETY: null pixels only allocate.
        unsafe { glTexImage2D(target, 0, ifmt as GLint, 2, 2, 0, fmt, ty, core::ptr::null()) };
        gl.error()
    };
    let es2 = |e2: GLenum, e3: GLenum| if crate::REPORT_ES2 { e2 } else { e3 };
    /* the pairs every surface takes */
    for (ifmt, fmt, ty) in [
        (GL_DEPTH_COMPONENT, GL_DEPTH_COMPONENT, GL_UNSIGNED_SHORT),
        (GL_DEPTH_COMPONENT, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT),
        (GL_DEPTH_COMPONENT16, GL_DEPTH_COMPONENT, GL_UNSIGNED_SHORT),
        (GL_DEPTH_STENCIL, GL_DEPTH_STENCIL, GL_UNSIGNED_INT_24_8),
        (GL_DEPTH24_STENCIL8, GL_DEPTH_STENCIL, GL_UNSIGNED_INT_24_8),
    ] {
        assert_eq!(img(GL_TEXTURE_2D, ifmt, fmt, ty), GL_NO_ERROR, "0x{ifmt:x} 0x{fmt:x} 0x{ty:x}");
    }
    /* the base and the format disagree */
    for (ifmt, fmt, ty) in [
        (GL_RGBA, GL_DEPTH_COMPONENT, GL_UNSIGNED_SHORT),
        (GL_DEPTH_COMPONENT, GL_RGBA, GL_UNSIGNED_BYTE),
        (GL_DEPTH_STENCIL, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT),
        (GL_DEPTH_COMPONENT, GL_DEPTH_STENCIL, GL_UNSIGNED_INT_24_8),
        (GL_DEPTH24_STENCIL8, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT),
    ] {
        assert_eq!(img(GL_TEXTURE_2D, ifmt, fmt, ty), GL_INVALID_OPERATION, "0x{ifmt:x} 0x{fmt:x} 0x{ty:x}");
    }
    /* a float depth: ES 3.0 has it; the ES 2.0 surface has no GL_FLOAT
     * type at all (`es3_only_pixel_type`), so the type is refused first */
    assert_eq!(img(GL_TEXTURE_2D, GL_DEPTH_COMPONENT, GL_DEPTH_COMPONENT, GL_FLOAT), es2(GL_INVALID_ENUM, GL_NO_ERROR));
    assert_eq!(
        img(GL_TEXTURE_2D, GL_DEPTH_COMPONENT32F, GL_DEPTH_COMPONENT, GL_FLOAT),
        es2(GL_INVALID_ENUM, GL_NO_ERROR)
    );
    /* GL_DEPTH_COMPONENT24: ES 3.0's, and the ES 2.0 surface's while it
     * lists GL_OES_depth24 with the depth-texture and required-format
     * extensions (es2_depth24_texture_listed) */
    let depth24 = if es2_depth24_texture_listed() { GL_NO_ERROR } else { GL_INVALID_VALUE };
    assert_eq!(
        img(GL_TEXTURE_2D, GL_DEPTH_COMPONENT24, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT),
        es2(depth24, GL_NO_ERROR)
    );
    /* a depth cube face: ES 3.0's, not the extension's */
    let cube = bind_new(GL_TEXTURE_CUBE_MAP);
    assert_eq!(
        img(GL_TEXTURE_CUBE_MAP_POSITIVE_X, GL_DEPTH_COMPONENT, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT),
        es2(GL_INVALID_OPERATION, GL_NO_ERROR)
    );
    assert_ne!(cube, name);
    /* a level above 0: the extension does not forbid one */
    // SAFETY: plain GL call.
    unsafe { glBindTexture(GL_TEXTURE_2D, name) };
    tex_image(0, 4, 4, GL_DEPTH_COMPONENT, GL_UNSIGNED_SHORT, &[]);
    tex_image(1, 2, 2, GL_DEPTH_COMPONENT, GL_UNSIGNED_SHORT, &u16_bytes(&[0xffff; 4]));
    assert_eq!(gl.error(), GL_NO_ERROR);
}

/// glTexSubImage2D into a depth texture takes that texture's own depth
/// format, with the extension's types on the ES 2.0 surface, and a colour
/// texture takes no depth image.
#[test]
fn a_depth_sub_image_matches_the_textures_format() {
    let gl = TestGl::new(4, 4);
    let sub = |fmt: GLenum, ty: GLenum, data: &[u8]| {
        // SAFETY: `data` holds a 1x1 image of (fmt, ty).
        unsafe { glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 1, 1, fmt, ty, ptr(data)) };
        gl.error()
    };
    let four = [0u8; 8];
    let ds = new_tex();
    tex_image(0, 2, 2, GL_DEPTH_STENCIL, GL_UNSIGNED_INT_24_8, &[]);
    if crate::REPORT_ES2 && !crate::gl::state::DEPTH_TEXTURE_EXTENSIONS {
        assert_eq!(sub(GL_DEPTH_STENCIL, GL_UNSIGNED_INT_24_8, &four), GL_INVALID_ENUM);
        return;
    }
    assert_eq!(sub(GL_DEPTH_STENCIL, GL_UNSIGNED_INT_24_8, &four), GL_NO_ERROR);
    assert_eq!(sub(GL_DEPTH_COMPONENT, GL_UNSIGNED_INT, &four), GL_INVALID_OPERATION, "another depth format");
    assert_eq!(sub(GL_RGBA, GL_UNSIGNED_BYTE, &four), GL_INVALID_OPERATION, "a colour image");
    let d = new_tex();
    tex_image(0, 2, 2, GL_DEPTH_COMPONENT, GL_UNSIGNED_SHORT, &[]);
    assert_eq!(sub(GL_DEPTH_COMPONENT, GL_UNSIGNED_INT, &four), GL_NO_ERROR, "either integer type");
    /* the ES 2.0 surface has no GL_FLOAT type (`es3_only_pixel_type`) */
    assert_eq!(sub(GL_DEPTH_COMPONENT, GL_FLOAT, &four), if crate::REPORT_ES2 { GL_INVALID_ENUM } else { GL_NO_ERROR });
    let colour = new_tex();
    tex_image(0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    assert_eq!(sub(GL_DEPTH_COMPONENT, GL_UNSIGNED_SHORT, &four), GL_INVALID_OPERATION, "into a colour texture");
    assert!(ds != d && d != colour);
}

/// glGenerateMipmap of a depth texture is GL_INVALID_OPERATION
/// (GL_OES_depth_texture; ES 3.0.6 3.8.9), not a silent no-op.
#[test]
fn generate_mipmap_of_a_depth_texture_is_invalid_operation() {
    let gl = TestGl::new(4, 4);
    for (fmt, ty) in [(GL_DEPTH_COMPONENT, GL_UNSIGNED_SHORT), (GL_DEPTH_STENCIL, GL_UNSIGNED_INT_24_8)] {
        new_tex();
        tex_image(0, 4, 4, fmt, ty, &[]);
        assert_eq!(gl.error(), GL_NO_ERROR);
        // SAFETY: plain GL call.
        unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "0x{fmt:x}");
    }
}

#[test]
fn half_float_oes_is_unpacked_like_half_float() {
    /* GL_OES_texture_half_float's type (0x8D61) and ES 3.0's (0x140B) are
     * the same texels under two names. This test used to pin the
     * opposite -- "the converter has no path for it (known quirk, as in
     * C)", so an upload was accepted and read as bytes, and every texel
     * came out opaque black. The extension is advertised; taking the
     * type and then not unpacking it is not a quirk, it is wrong. */
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    /* 1.0, 0.5, 0.0, 1.0 */
    tex_image(0, 1, 1, GL_RGBA, GL_HALF_FLOAT_OES, &u16_bytes(&[0x3C00, 0x3800, 0x0000, 0x3C00]));
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(&storage(&gl, name)[..4], [255, 128, 0, 255]);
    /* the ES 3.0 name is the sized formats' (table 3.2): the unsized ones
     * take the extension's alone, and the texels stay as they were */
    #[cfg(not(feature = "report-es2"))]
    {
        tex_image(0, 1, 1, GL_RGBA, GL_HALF_FLOAT, &u16_bytes(&[0x0000, 0x3C00, 0x3800, 0x3C00]));
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        assert_eq!(&storage(&gl, name)[..4], [255, 128, 0, 255]);
    }
}

#[test]
fn tex_image_format_type_pair_outside_table_3_4_is_invalid_operation() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 2, 1, GL_RGBA, GL_UNSIGNED_INT, &[9; 8]);
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    tex_image(0, 2, 1, GL_RGB, GL_UNSIGNED_SHORT_4_4_4_4, &[9; 8]);
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    tex_image(0, 2, 1, GL_RGBA, GL_UNSIGNED_SHORT_5_6_5, &[9; 8]);
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    tex_image(0, 2, 1, 0x1234, GL_UNSIGNED_BYTE, &[9; 8]);
    assert_eq!(gl.error(), GL_INVALID_ENUM, "unknown format");
    assert!(gl.ctx().objs().textures[name as usize].mem.impl_.is_null(), "nothing defined");
}

#[test]
fn tex_image_out_of_memory() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    /* a pool with no room: one refused gpu_alloc alone is asked again after
     * the wait for held frees (`alloc_image_storage`) and given */
    gl.set_pool_budget(Some(0));
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(16));
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    assert!(gl.ctx().objs().textures[name as usize].mem.impl_.is_null());
    assert_eq!(gl.live_allocs(), 1, "only the default surface");
    gl.set_pool_budget(None);
    /* and it recovers */
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(16));
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(storage(&gl, name)[..64], ramp(16)[..]);
}
