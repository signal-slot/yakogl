// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): the owned depth and stencil readers
//! and writers load D24S8 words with aligned reads of whole words, one or
//! the four of a run at once (issue #24). Here random rectangles go through `owned::read_depth_rect`,
//! `write_depth_rect` (SUPER_TILED) and `read_window_depth_rect`,
//! `write_window_depth_rect` (row-linear), and each result, every byte of
//! it, is what a plain model that moves single bytes gives. The model's
//! texel addresses and Z24 conversion are written here, not taken from the
//! crate. Storage off a 4-byte boundary is refused by name.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_owned_depth_word_reads
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]

use yakogl::backend::TexelAspect;
use yakogl::vivante::owned::{self, Kind, Layout};

const ASPECTS: [TexelAspect; 3] = [TexelAspect::Depth, TexelAspect::Stencil, TexelAspect::Both];

/// (kind, width, height, layers, levels)
const CHAINS: [(Kind, u32, u32, u32, u8); 4] = [
    (Kind::Tex2D, 150, 70, 1, 4),
    (Kind::Cube, 33, 33, 6, 6),
    (Kind::Array2D, 70, 129, 3, 3),
    (Kind::Tex2D, 1, 1, 1, 1),
];

const WINDOWS: [(u32, u32); 4] = [(150, 70), (65, 3), (7, 131), (1, 1)];

/// Rectangles per level and aspect.
const ROUNDS: u32 = 60;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u32) -> u32 {
        (self.next() % u64::from(n)) as u32
    }

    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| (self.next() >> 24) as u8).collect()
    }

    /// (x, y, w, h) inside a `width` x `height` level: by `round` the whole
    /// level, one texel, one texel in the far corner, or anything.
    fn rect(&mut self, round: u32, width: u32, height: u32) -> (u32, u32, u32, u32) {
        match round {
            0 => (0, 0, width, height),
            1 => (width - 1, height - 1, 1, 1),
            _ => {
                let (x, y) = (self.below(width), self.below(height));
                if round % 4 == 2 {
                    (x, y, 1, 1)
                } else {
                    (x, y, 1 + self.below(width - x), 1 + self.below(height - y))
                }
            }
        }
    }
}

/// `len` bytes of random storage on a 4-byte boundary.
struct Storage {
    words: Vec<u32>,
    len: usize,
}

impl Storage {
    fn random(rng: &mut Rng, len: usize) -> Self {
        Storage { words: (0..len.div_ceil(4)).map(|_| rng.next() as u32).collect(), len }
    }

    fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: the vector holds at least `len` bytes, all initialised.
        unsafe { core::slice::from_raw_parts_mut(self.words.as_mut_ptr().cast::<u8>(), self.len) }
    }
}

/// The byte of texel (`x`, `y`) in a SUPER_TILED layer whose padded row is
/// `pitch` bytes: 64x64 super-tiles left to right, inside one the texel's
/// index has, low to high, the bits x0 x1 y0 y1 x2 y2 x3 y3 x4 y4 x5 y5.
fn super_tiled_byte(x: u32, y: u32, pitch: u32) -> usize {
    let (u, v) = (x % 64, y % 64);
    let mut index = (u & 3) | (v & 3) << 2;
    for k in 2..6 {
        index |= ((u >> k) & 1) << (2 * k) | ((v >> k) & 1) << (2 * k + 1);
    }
    ((y / 64) * 64 * pitch + (x / 64) * 64 * 64 * 4 + 4 * index) as usize
}

fn linear_byte(x: u32, y: u32, pitch: u32) -> usize {
    (y * pitch + x * 4) as usize
}

fn texel_bytes(aspect: TexelAspect) -> usize {
    match aspect {
        TexelAspect::Depth => 4,
        TexelAspect::Stencil => 1,
        TexelAspect::Both => 8,
    }
}

/// The model's read of one D24S8 word (stencil in byte 0, depth in bytes
/// 1 to 3) into a texel of `aspect`.
fn model_read(word: &[u8], aspect: TexelAspect, texel: &mut [u8]) {
    let z24 = u32::from(word[1]) | u32::from(word[2]) << 8 | u32::from(word[3]) << 16;
    let z = ((f64::from(z24) * (1.0 / 16_777_215.0)) as f32).to_le_bytes();
    match aspect {
        TexelAspect::Depth => texel.copy_from_slice(&z),
        TexelAspect::Stencil => texel[0] = word[0],
        TexelAspect::Both => {
            texel[..4].copy_from_slice(&z);
            texel[4..].copy_from_slice(&[word[0], 0, 0, 0]);
        }
    }
}

/// The model's write of one texel of `aspect` into a D24S8 word.
fn model_write(word: &mut [u8], aspect: TexelAspect, texel: &[u8]) {
    if aspect != TexelAspect::Stencil {
        let z = f32::from_le_bytes([texel[0], texel[1], texel[2], texel[3]]);
        let z = if z.is_nan() { 0.0 } else { z.clamp(0.0, 1.0) };
        let z24 = ((f64::from(z) * 16_777_215.0 + 0.5) as u32).min(0xff_ffff);
        word[1..].copy_from_slice(&z24.to_le_bytes()[..3]);
    }
    match aspect {
        TexelAspect::Depth => {}
        TexelAspect::Stencil => word[0] = texel[0],
        TexelAspect::Both => word[0] = texel[4],
    }
}

/// `w` x `h` texels of `aspect`, tightly packed: depths in and around
/// [0, 1] with a NaN here and there, any stencil.
fn source(rng: &mut Rng, aspect: TexelAspect, w: u32, h: u32) -> Vec<u8> {
    let tb = texel_bytes(aspect);
    let mut v = rng.bytes((w * h) as usize * tb);
    if aspect != TexelAspect::Stencil {
        for t in v.chunks_exact_mut(tb) {
            let z = match rng.below(16) {
                0 => f32::NAN,
                1 => 0.0,
                2 => 1.0,
                _ => rng.below(1_250_000) as f32 / 1_000_000.0 - 0.125,
            };
            t[..4].copy_from_slice(&z.to_le_bytes());
        }
    }
    v
}

/// One layer of one level as the model sees it.
struct Plane {
    start: usize,
    pitch: u32,
    address: fn(u32, u32, u32) -> usize,
}

impl Plane {
    fn at(&self, x: u32, y: u32) -> usize {
        self.start + (self.address)(x, y, self.pitch)
    }
}

/// Run one rectangle's write and then its read against the model.
/// `write` and `read` are the crate's, on (storage, texels, pitch).
#[allow(clippy::too_many_arguments)]
fn case(
    rng: &mut Rng,
    storage: &mut Storage,
    plane: &Plane,
    (x, y, w, h): (u32, u32, u32, u32),
    aspect: TexelAspect,
    write: impl FnOnce(&mut [u8], &[u8], usize),
    read: impl FnOnce(&[u8], &mut [u8], usize),
    what: &str,
) {
    let tb = texel_bytes(aspect);
    let tight = w as usize * tb;
    let what = format!("{what} {aspect:?} {w}x{h}+{x}+{y}");

    let src = source(rng, aspect, w, h);
    let mut model = storage.bytes().to_vec();
    for j in 0..h {
        for i in 0..w {
            let at = plane.at(x + i, y + j);
            let from = j as usize * tight + i as usize * tb;
            model_write(&mut model[at..at + 4], aspect, &src[from..from + tb]);
        }
    }
    write(storage.bytes(), &src, tight);
    assert!(storage.bytes() == model.as_slice(), "write: {what}");

    /* rows an odd number of bytes apart, the gaps left alone; the storage
     * is new words, not the ones just written */
    *storage = Storage::random(rng, storage.len);
    let bytes = storage.bytes();
    let pitch = tight + 3;
    let mut want = vec![0xeeu8; pitch * h as usize];
    for j in 0..h {
        for i in 0..w {
            let at = plane.at(x + i, y + j);
            let to = j as usize * pitch + i as usize * tb;
            model_read(&bytes[at..at + 4], aspect, &mut want[to..to + tb]);
        }
    }
    let mut got = vec![0xeeu8; want.len()];
    read(bytes, &mut got, pitch);
    assert!(got == want, "read: {what}");
}

fn chain(kind: Kind, w: u32, h: u32, layers: u32, levels: u8) -> Layout {
    owned::depth_layout(kind, w, h, layers, levels).expect("a depth layout")
}

#[test]
fn super_tiled_rectangles_match_the_byte_model() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for (kind, w, h, layers, levels) in CHAINS {
        let lay = chain(kind, w, h, layers, levels);
        let mut storage = Storage::random(&mut rng, lay.bytes as usize);
        for level in 0..levels {
            let (lw, lh) = ((w >> level).max(1), (h >> level).max(1));
            for aspect in ASPECTS {
                for round in 0..ROUNDS {
                    let layer = rng.below(layers);
                    let (x, y, rw, rh) = rng.rect(round, lw, lh);
                    let plane = Plane {
                        start: lay.layer_offset(level, layer),
                        pitch: lw.div_ceil(64) * 64 * 4,
                        address: super_tiled_byte,
                    };
                    case(
                        &mut rng,
                        &mut storage,
                        &plane,
                        (x, y, rw, rh),
                        aspect,
                        |m, src, p| owned::write_depth_rect(&lay, m, level, layer, x, y, rw, rh, aspect, src, p),
                        |m, dst, p| owned::read_depth_rect(&lay, m, level, layer, x, y, rw, rh, aspect, dst, p),
                        &format!("{kind:?} {w}x{h} level {level} layer {layer}"),
                    );
                }
            }
        }
    }
}

#[test]
fn row_linear_window_rectangles_match_the_byte_model() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    for (w, h) in WINDOWS {
        let lay = chain(Kind::Tex2D, w, h, 1, 1);
        let mut storage = Storage::random(&mut rng, lay.bytes as usize);
        let plane = Plane { start: 0, pitch: w.div_ceil(64) * 64 * 4, address: linear_byte };
        for aspect in ASPECTS {
            for round in 0..ROUNDS {
                let (x, y, rw, rh) = rng.rect(round, w, h);
                case(
                    &mut rng,
                    &mut storage,
                    &plane,
                    (x, y, rw, rh),
                    aspect,
                    |m, src, p| owned::write_window_depth_rect(&lay, m, x, y, rw, rh, aspect, src, p),
                    |m, dst, p| owned::read_window_depth_rect(&lay, m, x, y, rw, rh, aspect, dst, p),
                    &format!("window {w}x{h}"),
                );
            }
        }
    }
}

#[test]
#[should_panic(expected = "off a 4-byte boundary")]
fn storage_off_a_word_boundary_is_refused() {
    let lay = chain(Kind::Tex2D, 8, 8, 1, 1);
    let mut rng = Rng(1);
    let mut storage = Storage::random(&mut rng, lay.bytes as usize + 1);
    let mut out = [0u8; 4];
    owned::read_depth_rect(&lay, &storage.bytes()[1..], 0, 0, 0, 0, 1, 1, TexelAspect::Depth, &mut out, 4);
}
