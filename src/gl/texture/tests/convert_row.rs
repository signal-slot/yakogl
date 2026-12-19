// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! pure: convert_row.

use super::*;

#[test]
fn convert_rgba_ubyte_is_a_copy() {
    let src = ramp(3);
    assert_eq!(conv(&src, 3, GL_RGBA, GL_UNSIGNED_BYTE), src);
}

#[test]
fn convert_rgba_ubyte_touches_only_w_texels() {
    let mut dst = [0xAAu8; 12];
    convert_row(&mut dst, &ramp(2), 2, GL_RGBA, GL_UNSIGNED_BYTE);
    assert_eq!(dst, [1, 2, 3, 4, 5, 6, 7, 8, 0xAA, 0xAA, 0xAA, 0xAA]);
}

#[test]
fn convert_rgb_ubyte_gets_opaque_alpha() {
    assert_eq!(conv(&[1, 2, 3, 4, 5, 6], 2, GL_RGB, GL_UNSIGNED_BYTE), [1, 2, 3, 255, 4, 5, 6, 255]);
}

#[test]
fn convert_luminance_replicates_to_rgb() {
    assert_eq!(conv(&[7, 200], 2, GL_LUMINANCE, GL_UNSIGNED_BYTE), [7, 7, 7, 255, 200, 200, 200, 255]);
}

#[test]
fn convert_luminance_alpha_ubyte() {
    assert_eq!(conv(&[7, 9, 200, 0], 2, GL_LUMINANCE_ALPHA, GL_UNSIGNED_BYTE), [7, 7, 7, 9, 200, 200, 200, 0]);
}

#[test]
fn convert_alpha_has_black_rgb() {
    assert_eq!(conv(&[7, 255], 2, GL_ALPHA, GL_UNSIGNED_BYTE), [0, 0, 0, 7, 0, 0, 0, 255]);
}

#[test]
fn convert_red_and_rg_fill_missing_channels_with_0_0_1() {
    assert_eq!(conv(&[7, 9], 2, GL_RED, GL_UNSIGNED_BYTE), [7, 0, 0, 255, 9, 0, 0, 255]);
    assert_eq!(conv(&[7, 9, 11, 13], 2, GL_RG, GL_UNSIGNED_BYTE), [7, 9, 0, 255, 11, 13, 0, 255]);
}

#[test]
fn convert_565_replicates_high_bits() {
    /* r=16 -> 10000|100 = 132, g=32 -> 100000|10 = 130, b=16 -> 132 */
    let src = u16_bytes(&[0xFFFF, 0x0000, 0x8410, 0xF800, 0x07E0, 0x001F]);
    assert_eq!(
        conv(&src, 6, GL_RGB, GL_UNSIGNED_SHORT_5_6_5),
        [
            255, 255, 255, 255, /**/ 0, 0, 0, 255, /**/ 132, 130, 132, 255, /**/ 255, 0, 0, 255,
            /**/ 0, 255, 0, 255, /**/ 0, 0, 255, 255
        ]
    );
}

#[test]
fn convert_565_lowest_steps() {
    /* 1/31 -> 8 (00001|000 | 00001>>2), 1/63 -> 4 */
    let src = u16_bytes(&[0x0800, 0x0020, 0x0001]);
    assert_eq!(conv(&src, 3, GL_RGB, GL_UNSIGNED_SHORT_5_6_5), [8, 0, 0, 255, /**/ 0, 4, 0, 255, /**/ 0, 0, 8, 255]);
}

#[test]
fn convert_4444_scales_nibbles_by_17() {
    let src = u16_bytes(&[0x1234, 0xFFFF, 0x0000, 0xF00F]);
    assert_eq!(
        conv(&src, 4, GL_RGBA, GL_UNSIGNED_SHORT_4_4_4_4),
        [17, 34, 51, 68, /**/ 255, 255, 255, 255, /**/ 0, 0, 0, 0, /**/ 255, 0, 0, 255]
    );
}

#[test]
fn convert_5551_one_bit_alpha() {
    /* 0x8420|1: r=16,g=16,b=16,a=1 */
    let src = u16_bytes(&[0xFFFE, 0x0001, 0x8421, 0xF801, 0x07C0, 0x003E]);
    assert_eq!(
        conv(&src, 6, GL_RGBA, GL_UNSIGNED_SHORT_5_5_5_1),
        [
            255, 255, 255, 0, /**/ 0, 0, 0, 255, /**/ 132, 132, 132, 255, /**/ 255, 0, 0, 255,
            /**/ 0, 255, 0, 0, /**/ 0, 0, 255, 0
        ]
    );
}

#[test]
fn convert_float_rgba_clamps_and_rounds() {
    let src = f32_bytes(&[0.0, 0.5, 1.0, 2.0, -1.0, f32::NAN, 0.25, 1.0]);
    /* 0.25 * 255 = 63.75 -> 64 */
    assert_eq!(conv(&src, 2, GL_RGBA, GL_FLOAT), [0, 128, 255, 255, 0, 0, 64, 255]);
}

#[test]
fn convert_float_rgb_gets_opaque_alpha() {
    let src = f32_bytes(&[1.0, 0.0, 0.5]);
    assert_eq!(conv(&src, 1, GL_RGB, GL_FLOAT), [255, 0, 128, 255]);
}

#[test]
fn convert_float_red_and_rg() {
    assert_eq!(conv(&f32_bytes(&[0.5, 1.0]), 2, GL_RED, GL_FLOAT), [128, 0, 0, 255, 255, 0, 0, 255]);
    assert_eq!(conv(&f32_bytes(&[0.5, 1.0]), 1, GL_RG, GL_FLOAT), [128, 255, 0, 255]);
}

#[test]
fn convert_float_luminance_alpha_and_alpha() {
    assert_eq!(conv(&f32_bytes(&[0.5]), 1, GL_LUMINANCE, GL_FLOAT), [128, 128, 128, 255]);
    assert_eq!(conv(&f32_bytes(&[1.0, 0.5]), 1, GL_LUMINANCE_ALPHA, GL_FLOAT), [255, 255, 255, 128]);
    assert_eq!(conv(&f32_bytes(&[0.5]), 1, GL_ALPHA, GL_FLOAT), [0, 0, 0, 128]);
}

#[test]
fn convert_half_float_rgba() {
    /* 1.0, 0.5, 0.0, 65504 (clamped) ; -2.0, +inf, NaN, 1.0 */
    let src = u16_bytes(&[0x3C00, 0x3800, 0x0000, 0x7BFF, 0xC000, 0x7C00, 0x7E00, 0x3C00]);
    assert_eq!(conv(&src, 2, GL_RGBA, GL_HALF_FLOAT), [255, 128, 0, 255, 0, 255, 0, 255]);
}

#[test]
fn convert_half_float_single_channel_formats() {
    assert_eq!(conv(&u16_bytes(&[0x3800]), 1, GL_RED, GL_HALF_FLOAT), [128, 0, 0, 255]);
    assert_eq!(conv(&u16_bytes(&[0x3800]), 1, GL_LUMINANCE, GL_HALF_FLOAT), [128, 128, 128, 255]);
    assert_eq!(conv(&u16_bytes(&[0x3800]), 1, GL_ALPHA, GL_HALF_FLOAT), [0, 0, 0, 128]);
    assert_eq!(conv(&u16_bytes(&[0x3C00, 0x3800]), 1, GL_LUMINANCE_ALPHA, GL_HALF_FLOAT), [255, 255, 255, 128]);
}

#[test]
fn convert_unhandled_pair_is_opaque_black() {
    assert_eq!(conv(&[], 2, GL_DEPTH_COMPONENT, GL_UNSIGNED_BYTE), [0, 0, 0, 255, 0, 0, 0, 255]);
    assert_eq!(conv(&[], 1, GL_RGBA, GL_UNSIGNED_INT), [0, 0, 0, 255]);
}

#[test]
fn convert_zero_width_writes_nothing() {
    let mut dst = [0xAAu8; 4];
    convert_row(&mut dst, &[], 0, GL_RGB, GL_UNSIGNED_BYTE);
    convert_row(&mut dst, &[], 0, GL_RGBA, GL_FLOAT);
    convert_row(&mut dst, &[], 0, GL_RGB, GL_UNSIGNED_SHORT_5_6_5);
    assert_eq!(dst, [0xAA; 4]);
}
