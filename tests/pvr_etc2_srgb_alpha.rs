// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The PowerVR texture state of an ETC2 RGBA texture: the sRGB class
//! (COMPRESSED_SRGB8_ALPHA8_ETC2_EAC) sets TEXSTATE_IMAGE_WORD1 `alpha_msb`
//! (bit 59) as Mesa's `vk_format_is_alpha_on_msb` does for ETC2_SRGBA8
//! (pvr_arch_tex_state.c:308-309), in the 2D, cube and 2D-array words; the
//! linear RGBA8_ETC2_EAC and the RGB classes stay clear
//! (docs/notes/pvr-etc2-eac.md 6.1).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_etc2_srgb_alpha
//! ```
#![cfg(feature = "gpu-powervr")]
use yakogl::backend::{
    GlesTextureBind, GLES_TEXFMT_ETC2_RGB, GLES_TEXFMT_ETC2_RGBA, GLES_TEXFMT_ETC2_SRGB_RGB,
    GLES_TEXFMT_ETC2_SRGB_RGBA, GLES_TEXTYPE_2D, GLES_TEXTYPE_2D_ARRAY_TWIDDLED, GLES_TEXTYPE_CUBE_TWIDDLED_PROBE,
};
use yakogl::pvr::backend::texture_descriptor;

const BASE: u64 = 0x80_0010_0000;

fn bind(format: u8, type_: u8, layers: u16) -> GlesTextureBind {
    GlesTextureBind {
        format,
        type_,
        layers,
        base_gpu: BASE,
        width: 8,
        height: 8,
        stride_texels: 8,
        bytes: 4096 * u32::from(layers.max(1)),
        mip_filter: 1,
        mip_levels: 4,
        ..GlesTextureBind::ZERO
    }
}

/// (alpha_msb, gamma) of the descriptor.
fn msb_gamma(t: &GlesTextureBind) -> (u64, u64) {
    let w = texture_descriptor(t);
    let iw0 = u64::from(w[0]) | (u64::from(w[1]) << 32);
    let iw1 = u64::from(w[2]) | (u64::from(w[3]) << 32);
    ((iw1 >> 59) & 1, (iw0 >> 3) & 1)
}

#[test]
fn srgb_etc2_rgba_states_alpha_msb_in_every_word() {
    for (ty, layers) in
        [(GLES_TEXTYPE_2D, 1), (GLES_TEXTYPE_CUBE_TWIDDLED_PROBE, 6), (GLES_TEXTYPE_2D_ARRAY_TWIDDLED, 3)]
    {
        assert_eq!(msb_gamma(&bind(GLES_TEXFMT_ETC2_SRGB_RGBA, ty, layers)), (1, 1), "type {ty}");
    }
}

#[test]
fn linear_and_rgb_etc2_classes_are_unchanged() {
    for (ty, layers) in
        [(GLES_TEXTYPE_2D, 1), (GLES_TEXTYPE_CUBE_TWIDDLED_PROBE, 6), (GLES_TEXTYPE_2D_ARRAY_TWIDDLED, 3)]
    {
        assert_eq!(msb_gamma(&bind(GLES_TEXFMT_ETC2_RGBA, ty, layers)), (0, 0), "RGBA8_ETC2_EAC type {ty}");
        assert_eq!(msb_gamma(&bind(GLES_TEXFMT_ETC2_RGB, ty, layers)), (0, 0), "RGB8_ETC2 type {ty}");
        assert_eq!(msb_gamma(&bind(GLES_TEXFMT_ETC2_SRGB_RGB, ty, layers)), (0, 1), "SRGB8_ETC2 type {ty}");
    }
}
