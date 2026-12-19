// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! enum mapping.

use super::*;

#[test]
fn map_prim_covers_the_seven_es_modes() {
    assert_eq!(map_prim(GL_POINTS), Some(GLES_PRIM_POINTS));
    assert_eq!(map_prim(GL_LINES), Some(GLES_PRIM_LINES));
    assert_eq!(map_prim(GL_LINE_LOOP), Some(GLES_PRIM_LINE_LOOP));
    assert_eq!(map_prim(GL_LINE_STRIP), Some(GLES_PRIM_LINE_STRIP));
    assert_eq!(map_prim(GL_TRIANGLES), Some(GLES_PRIM_TRIANGLES));
    assert_eq!(map_prim(GL_TRIANGLE_STRIP), Some(GLES_PRIM_TRI_STRIP));
    assert_eq!(map_prim(GL_TRIANGLE_FAN), Some(GLES_PRIM_TRI_FAN));
}

/// ES 3.0 2.8.1's fixed-index restart, mode by mode: the pieces as the
/// independent list the mode is made of, winding and provoking vertex
/// kept, an incomplete primitive at a restart dropped.
#[test]
fn restart_to_lists_splits_every_mode() {
    const R: u32 = 0xffff;
    let run = |ix: &[u32], mode: GLenum| {
        let mut out = std::vec![0u32; ix.len() * 3];
        let (w, list) = restart_to_lists(ix.len(), |k| ix[k], R, mode, &mut out).expect("a mode");
        out.truncate(w);
        (out, list)
    };
    assert_eq!(run(&[0, 1, R, 2], GL_POINTS), (std::vec![0, 1, 2], GL_POINTS));
    assert_eq!(run(&[0, 1, 2, R, 3, 4], GL_LINES), (std::vec![0, 1, 3, 4], GL_LINES), "2 is a lone vertex");
    assert_eq!(run(&[0, 1, 2, R, 3, 4], GL_LINE_STRIP), (std::vec![0, 1, 1, 2, 3, 4], GL_LINES));
    assert_eq!(run(&[0, 1, 2, R, 3, 4], GL_LINE_LOOP), (std::vec![0, 1, 1, 2, 2, 0, 3, 4, 4, 3], GL_LINES));
    assert_eq!(run(&[0, 1, 2, 3, R, 4, 5, 6], GL_TRIANGLES), (std::vec![0, 1, 2, 4, 5, 6], GL_TRIANGLES));
    assert_eq!(
        run(&[0, 1, 2, 3, R, 4, 5, 6], GL_TRIANGLE_STRIP),
        (std::vec![0, 1, 2, 2, 1, 3, 4, 5, 6], GL_TRIANGLES),
        "the odd triangle is (k+1, k, k+2)"
    );
    assert_eq!(run(&[0, 1, 2, 3, R, 4, 5, 6], GL_TRIANGLE_FAN), (std::vec![0, 1, 2, 0, 2, 3, 4, 5, 6], GL_TRIANGLES));
    assert_eq!(run(&[R, R, 0, R], GL_TRIANGLE_STRIP), (std::vec![], GL_TRIANGLES));
    let mut out = [0u32; 3];
    assert_eq!(restart_to_lists(1, |_| 0, R, GL_FLOAT, &mut out), None);
}

/// glDrawElements with GL_PRIMITIVE_RESTART_FIXED_INDEX over a client
/// array of three vertices: the restart index ends the strip and is no
/// vertex. Until 2026-09-24 the draw took 0xffff for a vertex and
/// converted 65,536 of them from the three-vertex array (a segfault in
/// dEQP-GLES3 primitive_restart.*.unsigned_short); 0xffffffff was
/// refused with GL_INVALID_OPERATION.
///
/// Revert check: take the restart block out of `draw_elements` and the
/// staged indices and vertex count below are wrong (or the draw reads
/// past TRI).
#[test]
#[cfg(not(feature = "report-es2"))]
fn primitive_restart_ends_the_primitive_and_is_no_vertex() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL call.
    unsafe { crate::gl::state::glEnable(GL_PRIMITIVE_RESTART_FIXED_INDEX) };
    let idx: [u16; 7] = [0, 1, 2, 0xffff, 2, 1, 0];
    // SAFETY: `idx` outlives the call.
    unsafe { glDrawElements(GL_TRIANGLE_STRIP, 7, GL_UNSIGNED_SHORT, idx.as_ptr() as *const c_void) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let d = one(&gl);
    assert_eq!(d.draw.prim, GLES_PRIM_TRIANGLES);
    assert_eq!(u16s(&d.index_data), [0, 1, 2, 2, 1, 0]);
    assert_eq!(f32s(&d.attrib_data[0]), TRI, "three vertices, not 65,536");

    let idx: [u32; 5] = [0, 1, 0xffff_ffff, 1, 2];
    // SAFETY: as above.
    unsafe { glDrawElements(GL_LINE_LOOP, 5, GL_UNSIGNED_INT, idx.as_ptr() as *const c_void) };
    assert_eq!(gl.error(), GL_NO_ERROR, "0xffffffff is the restart, not an index over 16 bits");
    let d = one(&gl);
    assert_eq!(d.draw.prim, GLES_PRIM_LINES);
    assert_eq!(u16s(&d.index_data), [0, 1, 1, 0, 1, 2, 2, 1]);

    /* in a buffer object too, where a u16 list is otherwise used in place */
    let idx: [u8; 5] = [0, 1, 2, 0xff, 0];
    buffer_with(GL_ELEMENT_ARRAY_BUFFER, &idx);
    // SAFETY: an offset into the bound buffer.
    unsafe { glDrawElements(GL_TRIANGLE_FAN, 5, GL_UNSIGNED_BYTE, core::ptr::null()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(u16s(&one(&gl).index_data), [0, 1, 2]);

    /* off: 0xff is an index like any other */
    // SAFETY: plain GL call; `idx` outlives the draw.
    unsafe {
        crate::gl::state::glDisable(GL_PRIMITIVE_RESTART_FIXED_INDEX);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0);
        glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_BYTE, idx.as_ptr() as *const c_void);
    }
    assert_eq!(u16s(&one(&gl).index_data), [0, 1, 2]);
}

#[test]
fn map_prim_rejects_modes_es_does_not_have() {
    assert_eq!(map_prim(0x0007), None); /* GL_QUADS of desktop GL */
    assert_eq!(map_prim(0x0009), None); /* GL_POLYGON */
    assert_eq!(map_prim(GL_FLOAT), None);
    assert_eq!(map_prim(u32::MAX), None);
}

#[test]
fn map_cmp_maps_each_gl_function_by_name() {
    assert_eq!(map_cmp(GL_NEVER), GLES_CMP_NEVER);
    assert_eq!(map_cmp(GL_LESS), GLES_CMP_LESS);
    assert_eq!(map_cmp(GL_EQUAL), GLES_CMP_EQUAL);
    assert_eq!(map_cmp(GL_LEQUAL), GLES_CMP_LEQUAL);
    assert_eq!(map_cmp(GL_GREATER), GLES_CMP_GREATER);
    assert_eq!(map_cmp(GL_NOTEQUAL), GLES_CMP_NOTEQUAL);
    assert_eq!(map_cmp(GL_GEQUAL), GLES_CMP_GEQUAL);
    assert_eq!(map_cmp(GL_ALWAYS), GLES_CMP_ALWAYS);
}

#[test]
fn map_cmp_out_of_range_is_always() {
    assert_eq!(map_cmp(0), GLES_CMP_ALWAYS);
    assert_eq!(map_cmp(0x01ff), GLES_CMP_ALWAYS);
    assert_eq!(map_cmp(0x0208), GLES_CMP_ALWAYS);
    assert_eq!(map_cmp(u32::MAX), GLES_CMP_ALWAYS);
}

#[test]
fn map_stencil_op_maps_each_gl_op() {
    assert_eq!(map_stencil_op(GL_KEEP), GLES_SOP_KEEP);
    assert_eq!(map_stencil_op(GL_ZERO), GLES_SOP_ZERO);
    assert_eq!(map_stencil_op(GL_REPLACE), GLES_SOP_REPLACE);
    assert_eq!(map_stencil_op(GL_INCR), GLES_SOP_INCR_SAT, "GL_INCR clamps at the maximum");
    assert_eq!(map_stencil_op(GL_DECR), GLES_SOP_DECR_SAT, "GL_DECR clamps at zero");
    assert_eq!(map_stencil_op(GL_INVERT), GLES_SOP_INVERT);
    assert_eq!(map_stencil_op(GL_INCR_WRAP), GLES_SOP_INCR_WRAP);
    assert_eq!(map_stencil_op(GL_DECR_WRAP), GLES_SOP_DECR_WRAP);
}

#[test]
fn map_stencil_op_unknown_is_keep() {
    assert_eq!(map_stencil_op(GL_ONE), GLES_SOP_KEEP);
    assert_eq!(map_stencil_op(u32::MAX), GLES_SOP_KEEP);
}

#[test]
fn map_blend_factor_maps_each_gl_factor() {
    let table = [
        (GL_ZERO, SHC_BF_ZERO),
        (GL_ONE, SHC_BF_ONE),
        (GL_SRC_COLOR, SHC_BF_SRC_COLOR),
        (GL_ONE_MINUS_SRC_COLOR, SHC_BF_INV_SRC_COLOR),
        (GL_SRC_ALPHA, SHC_BF_SRC_ALPHA),
        (GL_ONE_MINUS_SRC_ALPHA, SHC_BF_INV_SRC_ALPHA),
        (GL_DST_ALPHA, SHC_BF_DST_ALPHA),
        (GL_ONE_MINUS_DST_ALPHA, SHC_BF_INV_DST_ALPHA),
        (GL_DST_COLOR, SHC_BF_DST_COLOR),
        (GL_ONE_MINUS_DST_COLOR, SHC_BF_INV_DST_COLOR),
        (GL_SRC_ALPHA_SATURATE, SHC_BF_SRC_ALPHA_SATURATE),
        (GL_CONSTANT_COLOR, SHC_BF_CONST_COLOR),
        (GL_ONE_MINUS_CONSTANT_COLOR, SHC_BF_INV_CONST_COLOR),
        (GL_CONSTANT_ALPHA, SHC_BF_CONST_ALPHA),
        (GL_ONE_MINUS_CONSTANT_ALPHA, SHC_BF_INV_CONST_ALPHA),
    ];
    for (gl, shc) in table {
        assert_eq!(map_blend_factor(gl), shc, "factor 0x{gl:x}");
    }
}

#[test]
fn map_blend_factor_one_minus_is_the_invert_bit_of_the_plain_factor() {
    for (plain, inv) in [
        (GL_SRC_COLOR, GL_ONE_MINUS_SRC_COLOR),
        (GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA),
        (GL_DST_COLOR, GL_ONE_MINUS_DST_COLOR),
        (GL_DST_ALPHA, GL_ONE_MINUS_DST_ALPHA),
        (GL_CONSTANT_COLOR, GL_ONE_MINUS_CONSTANT_COLOR),
        (GL_CONSTANT_ALPHA, GL_ONE_MINUS_CONSTANT_ALPHA),
        (GL_ONE, GL_ZERO),
    ] {
        assert_eq!(map_blend_factor(inv), map_blend_factor(plain) | SHC_BF_INVERT);
    }
}

#[test]
fn map_blend_factor_unknown_is_one() {
    assert_eq!(map_blend_factor(GL_FLOAT), SHC_BF_ONE);
    assert_eq!(map_blend_factor(u32::MAX), SHC_BF_ONE);
}

#[test]
fn map_blend_eq_maps_the_es2_equations_and_defaults_to_add() {
    assert_eq!(map_blend_eq(GL_FUNC_ADD), SHC_BLEND_ADD);
    assert_eq!(map_blend_eq(GL_FUNC_SUBTRACT), SHC_BLEND_SUBTRACT);
    assert_eq!(map_blend_eq(GL_FUNC_REVERSE_SUBTRACT), SHC_BLEND_REVERSE_SUBTRACT);
    assert_eq!(map_blend_eq(GL_MIN), SHC_BLEND_MIN);
    assert_eq!(map_blend_eq(GL_MAX), SHC_BLEND_MAX);
    assert_eq!(map_blend_eq(0), SHC_BLEND_ADD);
}
