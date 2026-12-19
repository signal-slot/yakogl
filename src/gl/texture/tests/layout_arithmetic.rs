// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! pure: layout arithmetic.

use super::*;

#[test]
fn is_pot_cases() {
    assert!(!is_pot(0));
    for v in [1u32, 2, 4, 1024, 4096, 0x8000_0000] {
        assert!(is_pot(v), "{v}");
    }
    for v in [3u32, 5, 6, 1000, 4095, 0xFFFF_FFFF] {
        assert!(!is_pot(v), "{v}");
    }
}

#[test]
fn npot2_rounds_up_to_a_power_of_two() {
    assert_eq!(npot2_u32(0), 1);
    assert_eq!(npot2_u32(1), 1);
    assert_eq!(npot2_u32(2), 2);
    assert_eq!(npot2_u32(3), 4);
    assert_eq!(npot2_u32(5), 8);
    assert_eq!(npot2_u32(1024), 1024);
    assert_eq!(npot2_u32(1025), 2048);
}

#[test]
fn level_size_halves_and_clamps_to_1() {
    // SAFETY: GlTexture is valid all-zero (see zero_texture).
    let mut t: GlTexture = unsafe { core::mem::zeroed() };
    t.width = 8;
    t.height = 2;
    assert_eq!(level_size(&t, 0), (8, 2));
    assert_eq!(level_size(&t, 1), (4, 1));
    assert_eq!(level_size(&t, 2), (2, 1));
    assert_eq!(level_size(&t, 3), (1, 1));
    assert_eq!(level_size(&t, 12), (1, 1));
}

/// A 4x4 R32F texture of `layers` images and two levels, with exactly
/// `size` bytes of storage: level 1 starts after level 0's images.
fn stacked_depth(layers: u16, size: usize) -> GlTexture {
    // SAFETY: GlTexture is valid all-zero (see zero_texture).
    let mut t: GlTexture = unsafe { core::mem::zeroed() };
    (t.width, t.height, t.layers, t.chain_levels) = (4, 4, layers, 2);
    let p0 = t.level_pitch_at(0) as usize;
    t.level_off[1] = (p0 * 4 * 4 * layers.max(1) as usize) as u32;
    t.mem.size = size;
    t
}

#[test]
fn image_off_stacks_the_images_of_a_level() {
    let t = stacked_depth(6, 4096);
    let (p0, p1) = (t.level_pitch_at(0) as usize, t.level_pitch_at(1) as usize);
    assert_eq!(image_off(&t, 0, 0), Some(0));
    assert_eq!(image_off(&t, 0, 5), Some(5 * 4 * p0 * 4), "face 5: five 4-row faces in");
    let l1 = t.level_off[1] as usize;
    assert_eq!(image_off(&t, 1, 0), Some(l1));
    assert_eq!(image_off(&t, 1, 3), Some(l1 + 3 * 2 * p1 * 4), "level 1's faces are 2 rows");
    /* a 2D texture (layers 0) has image 0 alone */
    let t = stacked_depth(0, 4096);
    assert_eq!(image_off(&t, 0, 0), Some(0));
    assert_eq!(image_off(&t, 0, 1), None);
}

#[test]
fn image_off_refuses_what_is_not_the_textures_or_does_not_fit() {
    let t = stacked_depth(3, 4096);
    assert_eq!(image_off(&t, 0, 3), None, "layer past the last");
    assert_eq!(image_off(&t, 2, 0), None, "level past the chain");
    assert_eq!(image_off(&t, CAP_MIP_LEVELS as u32, 0), None, "level past the store's levels");
    /* the last layer of level 0 ends (3 rows of pitch, then 4 texels)
     * after two whole layers: exactly that much storage fits it, one
     * byte less does not */
    let p0 = t.level_pitch_at(0) as usize;
    let end = 2 * 4 * p0 * 4 + 3 * p0 * 4 + 4 * 4;
    assert_eq!(image_off(&stacked_depth(3, end), 0, 2), Some(2 * 4 * p0 * 4));
    assert_eq!(image_off(&stacked_depth(3, end - 1), 0, 2), None);
    assert_eq!(image_off(&stacked_depth(3, end - 1), 0, 1), Some(4 * p0 * 4), "layer 1 still fits");
    assert_eq!(image_off(&stacked_depth(3, 0), 0, 0), None, "no storage");
}

#[test]
fn is_texture_format_accepts_the_unsized_formats_only() {
    for f in [GL_RGBA, GL_RGB, GL_LUMINANCE, GL_ALPHA, GL_LUMINANCE_ALPHA, GL_RED, GL_RG] {
        assert!(is_texture_format(f));
    }
    for f in [0, GL_RGBA8, GL_DEPTH_COMPONENT, GL_COMPRESSED_RGB8_ETC2, GL_UNSIGNED_BYTE] {
        assert!(!is_texture_format(f));
    }
}

#[test]
fn compressed_format_info_block_sizes() {
    assert_eq!(compressed_format_info(GL_ETC1_RGB8_OES), Some((GLES_TEXFMT_ETC2_RGB, 8)));
    assert_eq!(compressed_format_info(GL_COMPRESSED_RGB8_ETC2), Some((GLES_TEXFMT_ETC2_RGB, 8)));
    assert_eq!(compressed_format_info(GL_COMPRESSED_RGBA8_ETC2_EAC), Some((GLES_TEXFMT_ETC2_RGBA, 16)));
    assert_eq!(compressed_format_info(GL_COMPRESSED_SRGB8_ETC2), Some((GLES_TEXFMT_ETC2_SRGB_RGB, 8)));
    assert_eq!(compressed_format_info(GL_COMPRESSED_SRGB8_ALPHA8_ETC2_EAC), Some((GLES_TEXFMT_ETC2_SRGB_RGBA, 16)));
    assert_eq!(compressed_format_info(GL_COMPRESSED_SRGB8_PUNCHTHROUGH_ALPHA1_ETC2), None);
    assert_eq!(compressed_format_info(GL_RGBA), None);
    assert_eq!(compressed_format_info(0), None);
    /* the list of names is the table's, and every block size agrees with
     * the imageSize rule's */
    for f in COMPRESSED_FORMATS {
        let bb = compressed_format_info(f)
            .map(|(_, bb)| bb)
            .or_else(|| decoded_format(f).map(|d| d.block))
            .expect("a listed format has a class");
        assert_eq!(compressed_block_bytes(f), Some(bb), "format {f:#x}");
        /* the two tables hold different formats */
        assert!(compressed_format_info(f).is_none() || decoded_format(f).is_none(), "format {f:#x}");
    }
    /* the six decoded formats land in a class the back ends sample */
    let class = |f| decoded_format(f).map(|d| (d.internal, d.texfmt, d.bpp));
    assert_eq!(class(GL_COMPRESSED_R11_EAC), Some((GL_R16F, GLES_TEXFMT_R16F, 2)));
    assert_eq!(class(GL_COMPRESSED_SIGNED_R11_EAC), Some((GL_R16F, GLES_TEXFMT_R16F, 2)));
    assert_eq!(class(GL_COMPRESSED_RG11_EAC), Some((GL_RGBA16F, GLES_TEXFMT_RGBA16F, 8)));
    assert_eq!(class(GL_COMPRESSED_SIGNED_RG11_EAC), Some((GL_RGBA16F, GLES_TEXFMT_RGBA16F, 8)));
    assert_eq!(class(GL_COMPRESSED_RGB8_PUNCHTHROUGH_ALPHA1_ETC2), Some((GL_RGBA8, GLES_TEXFMT_RGBA8, 4)));
    assert_eq!(class(GL_COMPRESSED_SRGB8_PUNCHTHROUGH_ALPHA1_ETC2), Some((GL_SRGB8_ALPHA8, GLES_TEXFMT_SRGB8_A8, 4)));
    assert_eq!(class(GL_COMPRESSED_RGBA8_ETC2_EAC), None);
}

#[test]
fn twiddle_square_grid_is_morton_with_y_in_the_low_bit() {
    /* 2x2: (0,0) (0,1) (1,0) (1,1) */
    assert_eq!(twiddle_index(0, 0, 2, 2), 0);
    assert_eq!(twiddle_index(0, 1, 2, 2), 1);
    assert_eq!(twiddle_index(1, 0, 2, 2), 2);
    assert_eq!(twiddle_index(1, 1, 2, 2), 3);
    /* 4x4: x = 0b10, y = 0b01 -> bits y0=1, x0=0, y1=0, x1=1 -> 0b1001 */
    assert_eq!(twiddle_index(2, 1, 4, 4), 0b1001);
    assert_eq!(twiddle_index(1, 2, 4, 4), 0b0110);
    assert_eq!(twiddle_index(3, 3, 4, 4), 15);
}

#[test]
fn twiddle_is_a_bijection_onto_the_grid() {
    for (bw, bh) in [(1u32, 1u32), (4, 4), (8, 2), (2, 8), (16, 1), (1, 16)] {
        let mut seen = vec![false; (bw * bh) as usize];
        for by in 0..bh {
            for bx in 0..bw {
                let i = twiddle_index(bx, by, bw, bh) as usize;
                assert!(i < seen.len() && !seen[i], "{bw}x{bh} ({bx},{by}) -> {i}");
                seen[i] = true;
            }
        }
    }
}

#[test]
fn twiddle_wide_grid_puts_spare_x_bits_above_the_interleave() {
    /* 4x2: one interleaved bit pair, then x >> 1 from bit 2 */
    assert_eq!(twiddle_index(1, 1, 4, 2), 3);
    assert_eq!(twiddle_index(2, 0, 4, 2), 4);
    assert_eq!(twiddle_index(3, 1, 4, 2), 7);
    /* 4x1: nothing to interleave: linear in x */
    assert_eq!(twiddle_index(3, 0, 4, 1), 3);
}

#[test]
fn twiddle_tall_grid_puts_spare_y_bits_above_the_interleave() {
    assert_eq!(twiddle_index(1, 0, 2, 4), 2);
    assert_eq!(twiddle_index(0, 2, 2, 4), 4);
    assert_eq!(twiddle_index(1, 3, 2, 4), 7);
    assert_eq!(twiddle_index(0, 3, 1, 4), 3);
}
