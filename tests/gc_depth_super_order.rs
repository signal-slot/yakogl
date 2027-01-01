// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (i.MX8MP): the CPU paths of owned depth storage (`owned.rs`) read
//! and write a SUPER_TILED depth/stencil image in the order the pixel engine
//! writes it.
//!
//! Under SINGLE_BUFFER(2) with `PE_DEPTH_CONFIG` SUPER_TILED (the pair a
//! draw into a tiled target emits), the PE lays a D24S8 surface out in
//! 4x4 tiles whose super-tile order is `Interleaved`: gl_test case 247 mode 1
//! read `SUPER_INTERLEAVED`, measured on the Armadillo-X2 (item
//! x2-ts-probe-d; docs/notes/gc-ts-probe.md, "Result (item x2-ts-probe-d)";
//! docs/notes/gc-tiled-wire.md, W12 "Gate answer"). The order is written out
//! here bit by bit ([`pe_offset`]), independent of `layout.rs`, so the test
//! fails if `layout::DEPTH_SUPER_ORDER` or the paths that use it move:
//!
//! 1. an image the PE would have written reads (`owned::read_depth_rect`,
//!    the depth, the stencil and both) as every pixel's own depth and
//!    stencil;
//! 2. depth texels written into it (`owned::write_depth_rect`) land at the
//!    PE's places, keep each word's stencil byte, and read back as the
//!    texels bit for bit; stencil bytes written keep each word's depth;
//! 3. the depth read from a super-tiled image and written into a window's
//!    (`owned::write_window_depth_rect`, row-linear) puts each pixel's depth
//!    at its row-linear place.
//!
//! The colour and texture order (`layout::SUPER_ORDER`) is not the subject:
//! the board did not decide it (arm 3 fits both orders).
//!
//! Run: `cargo test --no-default-features --features
//! host-test,gpu-vivante,shaderc-online --test gc_depth_super_order`.
//!
//! gate: test host-test,gpu-vivante,shaderc-online every-declared

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]

use std::collections::BTreeSet;
use yakogl::backend::TexelAspect;
use yakogl::ds_retention;
use yakogl::vivante::owned::{self, Kind, Layout};

/// A 90 x 70 depth image: 128 words a row, 128 rows (64-aligned).
const W: u32 = 90;
const H: u32 = 70;
const STRIDE: u32 = 128 * 4;
const ROWS: u32 = 128;
const BYTES: usize = (STRIDE * ROWS) as usize;

/// The owned layout of the image, checked against the constants the
/// independent order below is written with.
fn layout() -> Layout {
    let l = owned::depth_layout(Kind::Tex2D, W, H, 1, 1).expect("a depth layout");
    assert!(l.is_super_tiled());
    assert_eq!((l.bpp, l.level[0].pitch, l.bytes as usize), (4, STRIDE, BYTES), "the layout of a 90x70 depth image");
    assert_eq!(l.layer_offset(0, 0), 0);
    l
}

/// The layout of an image that is the whole padded surface, 128 x 128: the
/// same storage, with every word of it a texel.
fn whole_layout() -> Layout {
    let l = owned::depth_layout(Kind::Tex2D, STRIDE / 4, ROWS, 1, 1).expect("a depth layout");
    assert_eq!((l.level[0].pitch, l.bytes as usize), (STRIDE, BYTES), "the layout of a 128x128 depth image");
    l
}

/// The image's storage: `BYTES` bytes on a word boundary, as GPU memory is.
struct Storage(Vec<u32>);

impl Storage {
    fn zeroed() -> Storage {
        Storage(vec![0; BYTES / 4])
    }

    /// Every pixel's word ([`word_of`]) at the place the PE writes it.
    fn pe_written() -> Storage {
        let mut s = Storage::zeroed();
        for y in 0..ROWS {
            for x in 0..STRIDE / 4 {
                s.put(pe_offset(x, y), word_of(x, y));
            }
        }
        s
    }

    fn bytes(&self) -> &[u8] {
        // SAFETY: the words' own bytes, borrowed as the vector is.
        unsafe { core::slice::from_raw_parts(self.0.as_ptr().cast(), BYTES) }
    }

    fn bytes_mut(&mut self) -> &mut [u8] {
        // SAFETY: as above, mutably.
        unsafe { core::slice::from_raw_parts_mut(self.0.as_mut_ptr().cast(), BYTES) }
    }

    /// The word at byte `at`.
    fn word(&self, at: usize) -> u32 {
        assert!(at.is_multiple_of(4) && at + 4 <= BYTES);
        u32::from_le(self.0[at / 4])
    }

    /// Write `v` at byte `at`.
    fn put(&mut self, at: usize, v: u32) {
        assert!(at.is_multiple_of(4) && at + 4 <= BYTES);
        self.0[at / 4] = v.to_le();
    }
}

/// The byte offset of D24S8 pixel `(x, y)` as the PE writes a SUPER_TILED
/// depth surface: 64x64 super-tiles one after the other along a 64-row band
/// (`(y & !63) * stride + 4 * ((x & !63) << 6)`, Mesa's super-tile start),
/// and inside one the pixel index whose bits, low to high, are
/// x0 x1 y0 y1 (the 4x4 tile, row-major), then x2 y2 x3 y3 x4 y4 x5 y5.
fn pe_offset(x: u32, y: u32) -> usize {
    let (lx, ly) = (x & 63, y & 63);
    let mut idx = (lx & 3) | (ly & 3) << 2;
    for b in 2..6 {
        idx |= ((lx >> b) & 1) << (2 * b);
        idx |= ((ly >> b) & 1) << (2 * b + 1);
    }
    let start = (y & !63) as usize * STRIDE as usize + 4 * (((x & !63) as usize) << 6);
    start + 4 * idx as usize
}

/// xorshift32 of the index: a fixed pattern that touches every bit of a word.
fn pattern(i: usize) -> u32 {
    let mut x = (i as u32).wrapping_mul(0x9e37_79b9) | 1;
    x ^= x << 13;
    x ^= x >> 17;
    x ^ (x << 5)
}

/// The D24S8 word of pixel `(x, y)` in the tests below.
fn word_of(x: u32, y: u32) -> u32 {
    pattern((y * 128 + x) as usize)
}

/// The order is not the documented drm one: pixels (4, 0) and (0, 4) of a
/// super-tile sit where `Drm` puts other pixels, so a test that passes here
/// would fail with the paths in `Drm`.
#[test]
fn the_pe_order_differs_from_drm() {
    assert_eq!(pe_offset(4, 0), 4 * 16, "x2 is bit 4 in both orders");
    assert_eq!(pe_offset(0, 4), 4 * 32, "y2 is bit 5 in both orders");
    assert_eq!(pe_offset(8, 0), 4 * 64, "x3 is bit 6 (Drm: bit 7)");
    assert_eq!(pe_offset(0, 8), 4 * 128, "y3 is bit 7 (Drm: bit 6)");
    assert_eq!(pe_offset(65, 66), 64 * STRIDE as usize + 4 * (64 << 6) + 4 * 9, "the second super-tile of band 1");
    let mut seen = BTreeSet::new();
    for y in 0..ROWS {
        for x in 0..STRIDE / 4 {
            assert!(seen.insert(pe_offset(x, y)), "({x}, {y}) has its own place");
        }
    }
    assert_eq!(seen.last().copied(), Some(BYTES - 4));
}

/// A super-tiled D24S8 image the PE wrote (every pixel's word at its
/// `Interleaved` place) reads, depth and stencil, as each pixel's own word:
/// texel `(x, y)` is the rule `(word >> 8) / (2^24 - 1)` of pixel `(x, y)`'s
/// word, and the stencil texel its low byte, alone and as the second word
/// of a depth-stencil texel. The pitch's padding keeps its sentinel.
#[test]
fn a_super_tiled_d24s8_image_reads_as_the_linear_texels() {
    let (small, full) = (layout(), whole_layout());
    let s = Storage::pe_written();
    for (l, x0, y0, w, h, pitch) in [
        (&small, 0, 0, W, H, W),
        (&small, 0, 0, W, H, 97),
        (&full, 0, 0, 128, 128, 129),
        (&full, 0, 0, 128, 3, 131),
        (&small, 0, 0, 1, 1, 1),
        (&small, 0, 0, 7, 65, 9),
        (&full, 61, 59, 67, 11, 70),
    ] {
        let what = format!("{w}x{h}/{pitch} at ({x0}, {y0})");
        let (p, n) = (pitch as usize, (h * pitch) as usize);
        let mut dst = vec![7.5f32.to_le_bytes(); n].concat();
        owned::read_depth_rect(l, s.bytes(), 0, 0, x0, y0, w, h, TexelAspect::Depth, &mut dst, 4 * p);
        let mut st = vec![0xa5u8; n];
        owned::read_depth_rect(l, s.bytes(), 0, 0, x0, y0, w, h, TexelAspect::Stencil, &mut st, p);
        let mut both = vec![0x5au8; 8 * n];
        owned::read_depth_rect(l, s.bytes(), 0, 0, x0, y0, w, h, TexelAspect::Both, &mut both, 8 * p);
        for y in 0..h {
            for x in 0..pitch {
                let i = (y * pitch + x) as usize;
                let got = f32::from_le_bytes(dst[4 * i..4 * i + 4].try_into().unwrap());
                let pair = &both[8 * i..8 * i + 8];
                if x < w {
                    let v = word_of(x0 + x, y0 + y);
                    let want = ds_retention::unorm24_depth(v >> 8);
                    assert_eq!(got.to_bits(), want.to_bits(), "depth {what} at ({x}, {y})");
                    assert_eq!(st[i], v as u8, "stencil {what} at ({x}, {y})");
                    assert_eq!(pair[..4], want.to_le_bytes(), "the pair's depth {what} at ({x}, {y})");
                    assert_eq!(pair[4..], (v & 0xff).to_le_bytes(), "the pair's stencil {what} at ({x}, {y})");
                } else {
                    assert_eq!(got.to_bits(), 7.5f32.to_bits(), "depth padding {what} at ({x}, {y})");
                    assert_eq!(st[i], 0xa5, "stencil padding {what} at ({x}, {y})");
                    assert_eq!(pair, [0x5a; 8], "the pair's padding {what} at ({x}, {y})");
                }
            }
        }
    }
}

/// `write_depth_rect` then `read_depth_rect` round-trips: depth texels go
/// into a super-tiled image at the PE's places (bits 31..8 the texel's
/// 24-bit depth, the stencil byte kept, pixels past the texels untouched),
/// and the read answers the texels bit for bit. Stencil bytes written after
/// them keep each word's depth.
#[test]
fn written_depth_lands_in_the_pe_order_and_round_trips() {
    let l = layout();
    let mut s = Storage::pe_written();

    let pitch = 97u32;
    let texels: Vec<f32> = (0..H * pitch)
        .map(|i| match i {
            0 => 0.0,
            1 => 1.0,
            _ => ds_retention::unorm24_depth(pattern(i as usize ^ 0x55) >> 8),
        })
        .collect();
    let src: Vec<u8> = texels.iter().flat_map(|t| t.to_le_bytes()).collect();
    owned::write_depth_rect(&l, s.bytes_mut(), 0, 0, 0, 0, W, H, TexelAspect::Depth, &src, 4 * pitch as usize);
    let depth_of = |x: u32, y: u32| ds_retention::depth_unorm24(texels[(y * pitch + x) as usize]);
    for y in 0..ROWS {
        for x in 0..STRIDE / 4 {
            let old = word_of(x, y);
            let want = if x < W && y < H { depth_of(x, y) << 8 | (old & 0xff) } else { old };
            assert_eq!(s.word(pe_offset(x, y)), want, "the word of pixel ({x}, {y})");
        }
    }
    let mut dst = vec![7.5f32.to_le_bytes(); (H * pitch) as usize].concat();
    owned::read_depth_rect(&l, s.bytes(), 0, 0, 0, 0, W, H, TexelAspect::Depth, &mut dst, 4 * pitch as usize);
    for y in 0..H {
        for x in 0..pitch {
            let i = (y * pitch + x) as usize;
            let want = if x < W { texels[i] } else { 7.5 };
            let got = f32::from_le_bytes(dst[4 * i..4 * i + 4].try_into().unwrap());
            assert_eq!(got.to_bits(), want.to_bits(), "read ({x}, {y})");
        }
    }

    /* the stencil plane of a rectangle off the tile grid: each word's low
     * byte, and nothing of its depth or of a pixel outside */
    let (rx, ry, rw, rh) = (3u32, 5u32, 70u32, 61u32);
    let stencil: Vec<u8> = (0..rw * rh).map(|i| pattern(i as usize ^ 0xaa) as u8).collect();
    owned::write_depth_rect(&l, s.bytes_mut(), 0, 0, rx, ry, rw, rh, TexelAspect::Stencil, &stencil, rw as usize);
    for y in 0..ROWS {
        for x in 0..STRIDE / 4 {
            let old = word_of(x, y);
            let depth = if x < W && y < H { depth_of(x, y) } else { old >> 8 };
            let inside = (rx..rx + rw).contains(&x) && (ry..ry + rh).contains(&y);
            let st = if inside { u32::from(stencil[((y - ry) * rw + (x - rx)) as usize]) } else { old & 0xff };
            assert_eq!(s.word(pe_offset(x, y)), depth << 8 | st, "the word of pixel ({x}, {y}) after the stencil");
        }
    }
}

/// The depth plane of a super-tiled image the PE wrote, read and written
/// into a window's storage of the same pitch (`write_window_depth_rect`,
/// row-linear), reaches each pixel's row-linear word (`y * stride + 4x`);
/// the window's stencil bits stay (zeroed memory).
#[test]
fn a_copied_plane_takes_each_pixel_from_its_pe_place() {
    let l = layout();
    let s = Storage::pe_written();
    let (w, h) = (STRIDE / 4, ROWS);
    let full = whole_layout();
    let mut plane = vec![0u8; (4 * w * h) as usize];
    owned::read_depth_rect(&full, s.bytes(), 0, 0, 0, 0, w, h, TexelAspect::Depth, &mut plane, 4 * w as usize);
    let mut lin = Storage::zeroed();
    owned::write_window_depth_rect(&full, lin.bytes_mut(), 0, 0, w, h, TexelAspect::Depth, &plane, 4 * w as usize);
    for y in 0..ROWS {
        for x in 0..STRIDE / 4 {
            let at = (y * STRIDE + 4 * x) as usize;
            assert_eq!(lin.word(at), word_of(x, y) & 0xffff_ff00, "pixel ({x}, {y})");
        }
    }
    /* and the 90 x 70 image's own texels alone leave the rest untouched */
    let mut lin = Storage::zeroed();
    owned::write_window_depth_rect(&l, lin.bytes_mut(), 0, 0, W, H, TexelAspect::Depth, &plane, 4 * w as usize);
    for y in 0..ROWS {
        for x in 0..STRIDE / 4 {
            let want = if x < W && y < H { word_of(x, y) & 0xffff_ff00 } else { 0 };
            assert_eq!(lin.word((y * STRIDE + 4 * x) as usize), want, "pixel ({x}, {y}) of the 90x70 window");
        }
    }
}
