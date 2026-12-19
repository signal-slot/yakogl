// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! upstream 7e76640.

use super::*;

#[test]
fn every_es3_sampler_type_and_the_unsigned_types_take_integers() {
    for t in [
        GL_SAMPLER_3D,
        GL_SAMPLER_2D_SHADOW,
        GL_SAMPLER_2D_ARRAY,
        GL_SAMPLER_2D_ARRAY_SHADOW,
        GL_SAMPLER_CUBE_SHADOW,
        /* the integer samplers, set with glUniform1i like the others
         * (ES 3.0 2.11.5) */
        GL_INT_SAMPLER_2D,
        GL_INT_SAMPLER_3D,
        GL_INT_SAMPLER_CUBE,
        GL_INT_SAMPLER_2D_ARRAY,
        GL_UNSIGNED_INT_SAMPLER_2D,
        GL_UNSIGNED_INT_SAMPLER_3D,
        GL_UNSIGNED_INT_SAMPLER_CUBE,
        GL_UNSIGNED_INT_SAMPLER_2D_ARRAY,
        GL_UNSIGNED_INT,
        GL_UNSIGNED_INT_VEC2,
        GL_UNSIGNED_INT_VEC3,
        GL_UNSIGNED_INT_VEC4,
    ] {
        assert!(is_int_type(t as u16), "0x{t:x}");
    }
    assert!(!is_int_type(GL_FLOAT as u16));
}
