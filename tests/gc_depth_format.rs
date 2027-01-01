// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `src/vivante/depth_format.rs`: the depth format, sizes and clear words,
//! against Mesa's etnaviv values for terrain's 800x600 depth16 renderbuffer.
#![cfg(feature = "gpu-vivante")]

#[path = "../src/vivante/depth_format.rs"]
mod depth_format;
// only the offset functions are used here
#[allow(dead_code)]
#[path = "../src/vivante/layout.rs"]
mod layout;

use depth_format::*;
use layout::Layout;

#[test]
fn terrain_depth16_stride_is_mesas() {
    let s = depth_surface(GlDepthAttachment::DepthComponent16).unwrap();
    assert_eq!(s.format, PeDepthFormat::D16);
    assert_eq!(s.stride(800, 64), 0x680);
    assert_eq!(s.size(800, 600, 64), 0x680 * 640);
    let old = depth_surface(GlDepthAttachment::Depth24Stencil8).unwrap();
    assert_eq!(old.stride(800, 64), 0xd00);
    assert_eq!(old.size(800, 600, 64), 2 * s.size(800, 600, 64));
}

#[test]
fn formats_and_read_widths() {
    assert!(depth_surface(GlDepthAttachment::None).is_none());
    for (a, f, b) in [
        (GlDepthAttachment::DepthComponent16, PeDepthFormat::D16, 2),
        (GlDepthAttachment::DepthComponent24, PeDepthFormat::D24S8, 4),
        (GlDepthAttachment::Depth24Stencil8, PeDepthFormat::D24S8, 4),
        (GlDepthAttachment::StencilIndex8, PeDepthFormat::D24S8, 4),
    ] {
        let s = depth_surface(a).unwrap();
        assert_eq!((s.format, s.bytes_per_pixel, s.resolve_read_bytes), (f, b, b));
    }
}

#[test]
fn padding_follows_the_layout() {
    let s = depth_surface(GlDepthAttachment::DepthComponent16).unwrap();
    assert_eq!(s.stride(1, 4), 8);
    assert_eq!(s.size(5, 5, 4), 16 * 8);
    assert_eq!(s.stride(64, 64), 128);
}

#[test]
fn clear_words() {
    let d16 = depth_surface(GlDepthAttachment::DepthComponent16).unwrap();
    assert_eq!(d16.clear_value(1.0, 0xff), 0xffff_ffff);
    assert_eq!(d16.clear_value(0.0, 0), 0);
    assert_eq!(d16.clear_value(0.5, 0), 0x8000_8000);
    assert_eq!(d16.clear_value(2.0, 0), 0xffff_ffff);
    let d24 = depth_surface(GlDepthAttachment::Depth24Stencil8).unwrap();
    assert_eq!(d24.clear_value(1.0, 0x5a), 0xffff_ff5a);
    assert_eq!(d24.clear_value(0.0, 0x01), 0x01);
    assert_eq!(d24.clear_value(-1.0, 0), 0);
}

/// The (w, h, pitch) asks of the test below on a 90 x 70 surface (128 words
/// a row, 128 rows; some asks hold more than that).
const CASES: [(u32, u32, u32); 13] = [
    (90, 70, 90),
    (90, 70, 97),
    (128, 128, 129),
    (1, 1, 1),
    (150, 140, 160),
    (3, 5, 64),
    (89, 70, 89),
    (91, 33, 95),
    (7, 3, 9),
    (5, 2, 5),
    (2, 4, 3),
    (127, 70, 127),
    (129, 1, 131),
];

/// xorshift32 of the index: a fixed pattern that touches every bit of a word.
fn pattern(i: usize) -> u32 {
    let mut x = (i as u32).wrapping_mul(0x9e37_79b9) | 1;
    x ^= x << 13;
    x ^= x >> 17;
    x ^ (x << 5)
}

/// The Z16 depth values a case writes: a 16-bit value a texel
/// (`k / 65535`, the values of a `DEPTH_COMPONENT16` attachment), the
/// extremes at the first texels.
fn z16_depths(h: u32, pitch: u32) -> Vec<f32> {
    (0..h * pitch)
        .map(|i| match i {
            0 => 0.0,
            1 => 1.0,
            _ => ((pattern(i as usize) & 0xffff) as f64 / 65535.0) as f32,
        })
        .collect()
}

/// Z16 itself (a `DEPTH_COMPONENT16` surface, which no owned depth image
/// is: depth_format.rs): `read_super_tiled` of halves written through
/// `write_super_tiled` answers, at every case of [`CASES`], the linear rule
/// of the same halves (`half / 65535`), bit for bit, and the values written.
#[test]
fn a_super_tiled_z16_surface_reads_bit_exact_with_the_linear_rule() {
    let stride = layout::stride(Layout::SuperTiled, 90, 2, false);
    let rows = layout::aligned_height(Layout::SuperTiled, 70, false);
    for (w, h, pitch) in CASES {
        let src = z16_depths(h, pitch);
        let mut surface = vec![0u8; (stride * rows) as usize];
        depth_format::write_super_tiled(PeDepthFormat::D16, &mut surface, stride, w, h, &src, pitch);
        let mut dst = vec![7.5f32; (h * pitch) as usize];
        depth_format::read_super_tiled(PeDepthFormat::D16, &surface, stride, w, h, &mut dst, pitch);
        for y in 0..h {
            for x in 0..pitch {
                let i = (y * pitch + x) as usize;
                let inside = x < w && x < stride / 2 && y < rows;
                let want = if inside {
                    let at = layout::depth_offset(Layout::SuperTiled, x, y, 2, stride);
                    let half = u16::from_le_bytes([surface[at], surface[at + 1]]);
                    (half as f64 / 65535.0) as f32
                } else {
                    7.5
                };
                assert_eq!(dst[i].to_bits(), want.to_bits(), "{w}x{h}/{pitch} at ({x}, {y})");
                if inside {
                    assert_eq!(dst[i].to_bits(), src[i].to_bits(), "{w}x{h}/{pitch} at ({x}, {y}): as written");
                }
            }
        }
    }
}
