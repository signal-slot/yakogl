// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): the owned depth writers store D24S8
//! words with aligned writes of whole words, one or the four of a run at
//! once (issue #24). The bytes they
//! leave are checked here: stencil in byte 0 and depth in bytes 1 to 3,
//! the half the aspect does not name kept, and every byte outside the
//! rectangle unchanged, through `owned::write_depth_rect` (SUPER_TILED)
//! and `owned::write_window_depth_rect` (row-linear). The width of a store
//! is a property of the code, not observable here.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_owned_depth_word_writes
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]

use yakogl::backend::TexelAspect;
use yakogl::vivante::owned::{self, Kind, Layout};

/// A 100x70 level: two 64x64 super-tiles wide, two high.
const W: u32 = 100;
const H: u32 = 70;

/// (x, y, w, h): across both super-tile edges, off every 4x4 tile edge.
const RECT: (u32, u32, u32, u32) = (61, 62, 7, 5);

/// The padded row in bytes (`align(100, 64) * 4`).
const PITCH: usize = 128 * 4;

/// The stored word before a write: stencil 0x5a under depth 0x123456.
const OLD: u32 = 0x1234_565a;

/// The byte of texel (`x`, `y`) in the SUPER_TILED level: 64x64 super-tiles
/// left to right, inside one the texel's index has, low to high, the bits
/// x0 x1 y0 y1 x2 y2 x3 y3 x4 y4 x5 y5.
fn super_tiled_byte(x: u32, y: u32) -> usize {
    let (u, v) = (x % 64, y % 64);
    let mut index = (u & 3) | (v & 3) << 2;
    for k in 2..6 {
        index |= ((u >> k) & 1) << (2 * k) | ((v >> k) & 1) << (2 * k + 1);
    }
    (y / 64 * 64) as usize * PITCH + (x / 64 * 64 * 64 * 4 + 4 * index) as usize
}

fn linear_byte(x: u32, y: u32) -> usize {
    y as usize * PITCH + x as usize * 4
}

fn layout() -> Layout {
    owned::depth_layout(Kind::Tex2D, W, H, 1, 1).expect("a depth layout")
}

/// The texel `n` of `aspect` in the GL core's form, and the word it makes
/// of [`OLD`]. The depth differs from texel to texel.
fn texel(aspect: TexelAspect, n: u32) -> (Vec<u8>, u32) {
    let z24 = 0x80_0000 + 0x101 * n;
    let z = ((f64::from(z24) / 16_777_215.0) as f32).to_le_bytes();
    let stencil = 0xc0 + n as u8;
    match aspect {
        TexelAspect::Depth => (z.to_vec(), z24 << 8 | (OLD & 0xff)),
        TexelAspect::Stencil => (vec![stencil], (OLD & !0xff) | u32::from(stencil)),
        TexelAspect::Both => ([z, [stencil, 0, 0, 0]].concat(), z24 << 8 | u32::from(stencil)),
    }
}

/// Write [`RECT`] of each aspect into storage full of [`OLD`] and compare
/// every byte of it: `address` places a texel, `write` is the crate's, on
/// (storage, texels, pitch).
fn check(address: fn(u32, u32) -> usize, write: impl Fn(&mut [u8], TexelAspect, &[u8], usize)) {
    let (x, y, w, h) = RECT;
    let len = layout().bytes as usize;
    for aspect in [TexelAspect::Depth, TexelAspect::Stencil, TexelAspect::Both] {
        /* words, so the bytes start on a 4-byte boundary */
        let mut words = vec![OLD.to_le(); len / 4];
        // SAFETY: the vector holds exactly `len` initialised bytes.
        let storage = unsafe { core::slice::from_raw_parts_mut(words.as_mut_ptr().cast::<u8>(), len) };
        let mut want = storage.to_vec();
        let mut src = Vec::new();
        for j in 0..h {
            for i in 0..w {
                let (t, word) = texel(aspect, j * w + i);
                src.extend_from_slice(&t);
                let at = address(x + i, y + j);
                want[at..at + 4].copy_from_slice(&word.to_le_bytes());
            }
        }
        let pitch = src.len() / h as usize;
        write(storage, aspect, &src, pitch);
        assert!(storage == want.as_slice(), "{aspect:?}");
    }
}

#[test]
fn super_tiled_write_keeps_the_other_half_and_the_neighbours() {
    let lay = layout();
    let (x, y, w, h) = RECT;
    check(super_tiled_byte, |m, aspect, src, pitch| {
        owned::write_depth_rect(&lay, m, 0, 0, x, y, w, h, aspect, src, pitch)
    });
}

#[test]
fn window_write_keeps_the_other_half_and_the_neighbours() {
    let lay = layout();
    let (x, y, w, h) = RECT;
    check(linear_byte, |m, aspect, src, pitch| owned::write_window_depth_rect(&lay, m, x, y, w, h, aspect, src, pitch));
}
