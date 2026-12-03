// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! PowerVR (AM62P): the twiddled IMAGE_WORD1 of SRGB8_ALPHA8_ETC2_EAC sets
//! `alpha_msb` (bit 59, descriptor dword 3 bit 27) as Mesa does
//! (`pvr_arch_tex_state.c:308`, `vk_format_is_alpha_on_msb`: the format has
//! alpha in channel 3), in every shape the class is sampled in: a 2D
//! texture, the native cube and the native 2D array. The other four ETC2
//! classes keep it clear, and the sRGB RGBA descriptor differs from the
//! linear RGBA one by word 0 bit 3 (the TPU gamma) and that bit alone
//! (dEQP-GLES3 `texture.wrap.etc2_eac_srgb8_alpha8` and
//! `texture.format.compressed`, 40 cases, AM62P tree rows 39 and 44;
//! docs/notes/pvr-etc2-eac.md section 6). The words are read, not drawn: no
//! TPU runs on the host.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_etc2_alpha_msb
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use yakogl::backend::*;
use yakogl::pvr::backend::texture_descriptor;

const ALPHA_MSB_DW3: u32 = 1 << 27;
const GAMMA_DW0: u32 = 1 << 3;

fn bind(format: u8, type_: GlesTexType, mip_levels: u8) -> GlesTextureBind {
    GlesTextureBind {
        format,
        type_,
        base_gpu: 0x80_0000_1000,
        width: 16,
        height: 16,
        stride_texels: 16,
        layers: if type_ == GLES_TEXTYPE_2D_ARRAY_TWIDDLED { 3 } else { 0 },
        bytes: 6 * 4096,
        mip_levels,
        mip_filter: u8::from(mip_levels > 1),
        linear_filter: 1,
        min_linear: 1,
        ..GlesTextureBind::ZERO
    }
}

#[test]
fn only_the_srgb_rgba_class_sets_alpha_msb() {
    let shapes = [GLES_TEXTYPE_2D, GLES_TEXTYPE_CUBE_TWIDDLED_PROBE, GLES_TEXTYPE_2D_ARRAY_TWIDDLED];
    for type_ in shapes {
        for levels in [1, 4] {
            for (format, msb) in [
                (GLES_TEXFMT_ETC2_RGB, false),
                (GLES_TEXFMT_ETC2_RGBA, false),
                (GLES_TEXFMT_ETC2_RGB_PT, false),
                (GLES_TEXFMT_ETC2_SRGB_RGB, false),
                (GLES_TEXFMT_ETC2_SRGB_RGBA, true),
            ] {
                let d = texture_descriptor(&bind(format, type_, levels));
                assert_eq!(
                    d[3] & ALPHA_MSB_DW3 != 0,
                    msb,
                    "format {format}, type {type_}, {levels} level(s): alpha_msb"
                );
            }
        }
    }
}

#[test]
fn the_srgb_rgba_descriptor_differs_from_the_linear_one_by_gamma_and_alpha_msb() {
    for type_ in [GLES_TEXTYPE_2D, GLES_TEXTYPE_CUBE_TWIDDLED_PROBE, GLES_TEXTYPE_2D_ARRAY_TWIDDLED] {
        for levels in [1, 4] {
            let s = texture_descriptor(&bind(GLES_TEXFMT_ETC2_SRGB_RGBA, type_, levels));
            let l = texture_descriptor(&bind(GLES_TEXFMT_ETC2_RGBA, type_, levels));
            assert_eq!(s[0], l[0] | GAMMA_DW0, "type {type_}, {levels} level(s): gamma");
            assert_eq!(s[1..3], l[1..3]);
            assert_eq!(s[3], l[3] | ALPHA_MSB_DW3, "type {type_}, {levels} level(s): alpha_msb");
            assert_eq!(s[4..], l[4..]);
        }
    }
}

#[test]
fn the_srgb_rgb_descriptor_differs_from_the_linear_one_by_gamma_alone() {
    for type_ in [GLES_TEXTYPE_2D, GLES_TEXTYPE_CUBE_TWIDDLED_PROBE, GLES_TEXTYPE_2D_ARRAY_TWIDDLED] {
        let s = texture_descriptor(&bind(GLES_TEXFMT_ETC2_SRGB_RGB, type_, 4));
        let l = texture_descriptor(&bind(GLES_TEXFMT_ETC2_RGB, type_, 4));
        assert_eq!(s[0], l[0] | GAMMA_DW0);
        assert_eq!(s[1..], l[1..]);
    }
}
