// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (i.MX8MP / Armadillo-X2): a cube map filters seamlessly in an ES 3.0
//! build only (fix for b7f131b8 in an ES 2.0 context).
//!
//! b7f131b8 set TEXDESC_CONFIG1's SEAMLESS_CUBE_MAP bit (bit 25) on every cube
//! descriptor. ES 3.0 3.8.11 asks for it; ES 2.0 3.7.5 selects one face and
//! filters within it under the face's wrap modes, and dEQP-GLES2's references
//! do so for a context that is not ES 3.0-capable. With the bit set the
//! GC7000UL failed 17 linear-filtered cube cases of the dEQP-GLES2 tree at
//! b8b50d7f (records/x2/20261128-1311-deqp-gles2-b8b50d7f/, measured on the
//! Armadillo-X2). `texture::SEAMLESS_CUBE_MAP` is now `!REPORT_ES2`.
//!
//! The words are `texture::format_words`'s, which `build_descriptor` copies
//! into the descriptor (tests/gc_npot_repeat.rs checks the same CONFIG1 in the
//! submitted stream, in both builds). Here, for several formats, swizzles and
//! both addressings: a cube's CONFIG1 has bit 25 set in an ES 3.0 build and
//! clear in an ES 2.0 one, and is otherwise a 2D texture's; CONFIG0 differs
//! from the 2D one in the type field alone; and a 2D texture's three words are
//! the same pinned values in both builds.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,report-es2 --test gc_es2ctx_cube_seamless
//! cargo test --no-default-features --features host-test,gpu-vivante --test gc_es2ctx_cube_seamless
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante"))]

use yakogl::backend::{
    GlesTextureBind, GLES_SWIZZLE_ONE, GLES_SWIZZLE_RED, GLES_TEXFMT_L8, GLES_TEXFMT_RGB565, GLES_TEXFMT_RGBA8,
    GLES_TEXTYPE_2D, GLES_TEXTYPE_CUBE,
};
use yakogl::vivante::regs::*;
use yakogl::vivante::texture::{format_words, SEAMLESS_CUBE_MAP};

const CUBE_BIT: u32 = 1 << 25;

fn bind(type_: u8, format: u8, no_alpha: u8, swizzle: [u8; 4]) -> GlesTextureBind {
    GlesTextureBind {
        type_,
        format,
        no_alpha,
        swizzle,
        width: 16,
        height: 16,
        stride_texels: 16,
        mip_levels: 5,
        layers: if type_ == GLES_TEXTYPE_CUBE { 6 } else { 1 },
        min_linear: 1,
        linear_filter: 1,
        mip_filter: 2,
        ..GlesTextureBind::ZERO
    }
}

/// The formats, swizzles and alpha rules dEQP-GLES2's cube cases use (RGBA8,
/// RGB as RGBA8 with no alpha, RGB565, LUMINANCE) plus a swizzled one.
fn cases() -> Vec<(u8, u8, [u8; 4])> {
    vec![
        (GLES_TEXFMT_RGBA8, 0, [0; 4]),
        (GLES_TEXFMT_RGBA8, 1, [0; 4]),
        (GLES_TEXFMT_RGB565, 1, [0; 4]),
        (GLES_TEXFMT_L8, 1, [0; 4]),
        (GLES_TEXFMT_RGBA8, 0, [GLES_SWIZZLE_RED, 0, GLES_SWIZZLE_ONE, 0]),
    ]
}

#[test]
fn the_build_rule_is_es3_only() {
    assert_eq!(SEAMLESS_CUBE_MAP, !yakogl::REPORT_ES2);
    assert_eq!(GC_TEXDESC_SEAMLESS_CUBE_MAP, CUBE_BIT);
}

#[test]
fn a_cube_is_seamless_in_an_es3_build_only() {
    for (format, no_alpha, swizzle) in cases() {
        for tiled in [false, true] {
            let cube = format_words(&bind(GLES_TEXTYPE_CUBE, format, no_alpha, swizzle), tiled);
            let flat = format_words(&bind(GLES_TEXTYPE_2D, format, no_alpha, swizzle), tiled);
            let why = format!("format {format} no_alpha {no_alpha} swizzle {swizzle:?} tiled {tiled}");
            assert_eq!(
                cube[1] & CUBE_BIT != 0,
                !yakogl::REPORT_ES2,
                "{why}: cube CONFIG1 SEAMLESS_CUBE_MAP (report-es2 {})",
                yakogl::REPORT_ES2
            );
            assert_eq!(flat[1] & CUBE_BIT, 0, "{why}: a 2D texture is never seamless");
            assert_eq!(cube[1] & !CUBE_BIT, flat[1], "{why}: CONFIG1 is otherwise the 2D texture's");
            assert_eq!(cube[2], flat[2], "{why}: CONFIG2 is the 2D texture's");
            assert_eq!(
                cube[0] ^ flat[0],
                texdesc_type(GC_TEX_TYPE_CUBE_MAP) ^ texdesc_type(GC_TEX_TYPE_2D),
                "{why}: CONFIG0 differs in the type field alone"
            );
        }
    }
}

#[test]
fn two_d_words_are_the_same_in_both_builds() {
    /* RGBA8, identity swizzle, linear: the CONFIG1 tests/gc_npot_repeat.rs pins
     * for a 2D texture (FORMAT_EXT 0, swizzle R,G,B,A, HALIGN 0), the blob's
     * CONFIG2 constant, and CONFIG0's type and addressing. */
    let [c0, c1, c2] = format_words(&bind(GLES_TEXTYPE_2D, GLES_TEXFMT_RGBA8, 0, [0; 4]), false);
    assert_eq!(c1, (1 << 12) | (2 << 16) | (3 << 20));
    assert_eq!(c2, GC_TEXDESC_CONFIG2_BASE);
    assert_eq!(c0 & texdesc_type(0x7), texdesc_type(GC_TEX_TYPE_2D));
    assert_eq!(c0 & texdesc_addressing_mode(0x3), texdesc_addressing_mode(GC_TEX_ADDRESSING_LINEAR));
}
