// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! cube maps, 2D arrays and float texels (upstream 7e76640).

use super::*;

#[test]
fn face_helpers_name_the_six_cube_faces() {
    assert!(is_face_target(GL_TEXTURE_CUBE_MAP_POSITIVE_X) && is_face_target(GL_TEXTURE_CUBE_MAP_NEGATIVE_Z));
    assert!(!is_face_target(GL_TEXTURE_CUBE_MAP) && !is_face_target(GL_TEXTURE_2D));
    assert_eq!(face_of(GL_TEXTURE_CUBE_MAP_POSITIVE_X), 0);
    assert_eq!(face_of(GL_TEXTURE_CUBE_MAP_NEGATIVE_Z), 5);
    assert_eq!(face_of(GL_TEXTURE_2D_ARRAY), 0);
}

#[test]
fn float_to_half_encodes_ieee_halves() {
    assert_eq!(float_to_half(0.0), 0x0000);
    assert_eq!(float_to_half(-0.0), 0x8000);
    assert_eq!(float_to_half(1.0), 0x3C00);
    assert_eq!(float_to_half(-2.0), 0xC000);
    assert_eq!(float_to_half(0.5), 0x3800);
    assert_eq!(float_to_half(65504.0), 0x7BFF, "the largest half");
    assert_eq!(float_to_half(65520.0), 0x7BFF, "rounds toward zero (no round-to-nearest)");
    assert_eq!(float_to_half(65536.0), 0x7C00, "overflow is infinity");
    assert_eq!(float_to_half(f32::INFINITY), 0x7C00);
    assert_eq!(float_to_half(f32::NEG_INFINITY), 0xFC00);
    assert_eq!(float_to_half(f32::NAN) & 0x7E00, 0x7E00, "a quiet NaN stays a NaN");
    assert_eq!(float_to_half(1e-9), 0, "underflow is zero");
    /* the smallest normal half is 2^-14; below it come subnormals */
    assert_eq!(float_to_half(2f32.powi(-14)), 0x0400);
    assert_eq!(float_to_half(2f32.powi(-15)), 0x0200);
    assert_eq!(float_to_half(2f32.powi(-23)), 0x0002);
    assert_eq!(float_to_half(2f32.powi(-24)), 0x0001, "the smallest subnormal half");
}

#[test]
fn half_float_decode_round_trips_normal_values() {
    for v in [0.0f32, 1.0, -1.0, 0.25, 1024.0, 65504.0] {
        assert_eq!(half_to_float(float_to_half(v)), v);
    }
}

#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn bind_sets_the_target_and_layer_count_once() {
    let gl = TestGl::new(4, 4);
    let cube = bind_new(GL_TEXTURE_CUBE_MAP);
    let arr = bind_new(GL_TEXTURE_2D_ARRAY);
    {
        let c = gl.ctx();
        assert_eq!(
            (c.objs().textures[cube as usize].target, c.objs().textures[cube as usize].layers),
            (GL_TEXTURE_CUBE_MAP, 6)
        );
        assert_eq!(
            (c.objs().textures[arr as usize].target, c.objs().textures[arr as usize].layers),
            (GL_TEXTURE_2D_ARRAY, 1)
        );
        assert_eq!((c.bound_texture_cube[0], c.bound_texture_2d_array[0], c.bound_texture_2d[0]), (cube, arr, 0));
    }
    // SAFETY: plain GL calls.
    unsafe { glBindTexture(GL_TEXTURE_2D, cube) };
    assert_eq!(gl.error(), GL_INVALID_OPERATION, "a cube map cannot become a 2D texture");
    assert_eq!(gl.ctx().bound_texture_2d[0], 0);
    /* the bindings are per unit */
    // SAFETY: plain GL calls.
    unsafe {
        glActiveTexture(GL_TEXTURE3);
        glBindTexture(GL_TEXTURE_CUBE_MAP, cube);
        glDeleteTextures(1, &cube);
    }
    let c = gl.ctx();
    assert_eq!((c.bound_texture_cube[0], c.bound_texture_cube[3]), (0, 0), "deleting unbinds every unit");
    assert_eq!(c.bound_texture_2d_array[0], arr);
}

#[test]
fn cube_faces_are_stacked_rows_of_one_storage() {
    let gl = TestGl::new(4, 4);
    let cube = bind_new(GL_TEXTURE_CUBE_MAP);
    gl.mem_events();
    for f in 0..6u32 {
        let px = solid(4, 0x10 + f as u8);
        // SAFETY: `px` holds the 2x2 RGBA image.
        unsafe {
            glTexImage2D(
                GL_TEXTURE_CUBE_MAP_POSITIVE_X + f,
                0,
                GL_RGBA as GLint,
                2,
                2,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                ptr(&px),
            );
        }
        assert_eq!(gl.error(), GL_NO_ERROR);
    }
    let allocs = gl.mem_events().iter().filter(|e| matches!(e, crate::testutil::MemEvent::Alloc { .. })).count();
    assert_eq!(allocs, 1, "the first face lays out the stack, the others find it");
    let t = &gl.ctx().objs_ref().textures[cube as usize];
    assert_eq!((t.width, t.height, t.layers, t.texfmt), (2, 2, 6, GLES_TEXFMT_RGBA8));
    /* the chain is one face's: 2x2 then 1x1, six faces at each level */
    assert_eq!(t.chain_levels, 2);
    let s = storage(&gl, cube);
    for f in 0..6usize {
        assert_eq!(s[f * 2 * 2 * 4..(f + 1) * 2 * 2 * 4], solid(4, 0x10 + f as u8)[..], "face {f}");
    }
    /* a face upload of another size lays the stack out again */
    let px = solid(16, 1);
    // SAFETY: `px` holds the 4x4 image.
    unsafe {
        glTexImage2D(GL_TEXTURE_CUBE_MAP_NEGATIVE_Y, 0, GL_RGBA as GLint, 4, 4, 0, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&px))
    };
    let t = &gl.ctx().objs_ref().textures[cube as usize];
    assert_eq!((t.width, t.height), (4, 4));
    assert_eq!(storage(&gl, cube)[3 * 16 * 4..4 * 16 * 4], px[..], "face 3 at rows 12..16");
}

#[test]
fn cube_face_sub_image_lands_in_its_face() {
    let gl = TestGl::new(4, 4);
    let cube = bind_new(GL_TEXTURE_CUBE_MAP);
    // SAFETY: plain GL calls; null pixels allocate only.
    unsafe {
        glTexStorage2D(GL_TEXTURE_CUBE_MAP, 1, GL_RGBA8, 2, 2);
        assert_eq!(gl.error(), GL_NO_ERROR);
        let px = [9u8, 8, 7, 6];
        glTexSubImage2D(GL_TEXTURE_CUBE_MAP_POSITIVE_Z, 0, 1, 1, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&px));
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    /* face 4, row 1, column 1: stacked row 4 * 2 + 1 */
    assert_eq!(storage(&gl, cube)[(9 * 2 + 1) * 4..(9 * 2 + 2) * 4], [9, 8, 7, 6]);
    assert_eq!(gl.ctx().objs().textures[cube as usize].layers, 6);
}
