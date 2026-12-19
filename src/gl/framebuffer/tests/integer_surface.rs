// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! integer_texture_surface.

use super::*;

#[test]
fn integer_texture_surface_has_the_32bit_r_and_rg_rows() {
    use backend::*;
    for (t, f) in [
        (GLES_TEXFMT_R32I, GLES_SURF_R32I),
        (GLES_TEXFMT_R32UI, GLES_SURF_R32UI),
        (GLES_TEXFMT_RG32I, GLES_SURF_RG32I),
        (GLES_TEXFMT_RG32UI, GLES_SURF_RG32UI),
    ] {
        assert_eq!(integer_texture_surface(t), Some(f));
    }
}
