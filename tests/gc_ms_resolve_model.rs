// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL: the resolve words of 4x colour held in its own storage
//! (`src/vivante/ms_colour.rs`, issue #24) run through a model of the resolve
//! engine (`common/gc_ms_resolve_model.rs`) and give the right pixels.
//!
//! The storage is filled and the result is looked up by addresses worked out
//! here from the image's size (`align(2w, 64)` x `align(2h, 64)` samples,
//! etnaviv_resource.c:311-346, :389-392), never from `Layout`'s own pitch.
//! Each case compares the whole memory, so a byte changed outside the window
//! fails it too.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_ms_resolve_model
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante"))]

#[path = "common/gc_ms_resolve_model.rs"]
mod gc_ms_resolve_model;

use gc_ms_resolve_model::{decode, run, super_index, SuperOrder, Tiling};
use yakogl::backend::GLES_SURF_RGBA8888;
use yakogl::vivante::ms_colour::*;

const ORDERS: [SuperOrder; 2] = [SuperOrder::Drm, SuperOrder::Interleaved];
const DESTS: [DestLayout; 2] = [DestLayout::Linear, DestLayout::Tiled];

/// The memory starts here; the storage and the destination have `GUARD`
/// bytes before and after them.
const BASE: u32 = 0x1000_0000;
const GUARD: usize = 4096;

/// The colour of pixel (x, y): different for any two pixels less than 200
/// apart on both axes, each channel 20 to 219.
fn colour(x: usize, y: usize) -> [u8; 4] {
    [x % 200, y % 200, (x * 31 + y * 17) % 200, (x * 7 + y * 53) % 200].map(|v| (v + 20) as u8)
}

/// Sample (sx, sy): its pixel's colour and an offset. The four offsets of a
/// pixel are different and sum to 0, so the average is the colour exactly,
/// with no rounding; which sample has which depends on the pixel.
fn sample(sx: usize, sy: usize) -> [u8; 4] {
    let (x, y) = (sx / 2, sy / 2);
    let c = colour(x, y);
    core::array::from_fn(|ch| {
        let d = [-13i32, -4, 1, 16][(sx % 2 + 2 * (sy % 2) + x + 3 * y + ch) % 4];
        (i32::from(c[ch]) + d) as u8
    })
}

/// Memory with a 4x image of `w` x `h` pixels and a destination for it.
struct Scene {
    layout: Layout,
    dest: Dest,
    order: SuperOrder,
    mem: Vec<u8>,
    src_gpu: u32,
}

impl Scene {
    /// `extra` pixels more in a destination row than its padding needs.
    fn new(w: usize, h: usize, to: DestLayout, extra: usize, order: SuperOrder) -> Scene {
        let (pw, ph) = ((2 * w).next_multiple_of(64), (2 * h).next_multiple_of(64));
        let (pitch, rows) = ((w.next_multiple_of(16) + extra) * 4, h.next_multiple_of(4));
        let dst_at = GUARD + pw * ph * 4 + GUARD;
        /* bytes that no colour's neighbours give by chance: 240 to 250 */
        let mut mem: Vec<u8> = (0..dst_at + pitch * rows + GUARD).map(|i| 240 + (i % 11) as u8).collect();
        /* every sample of the storage, the padding's too: a window covers
         * part of it */
        for sy in 0..ph {
            for sx in 0..pw {
                let tile = (sy / 64) * (pw / 64) + sx / 64;
                let at = GUARD + (tile * 4096 + super_index(order, sx % 64, sy % 64)) * 4;
                mem[at..at + 4].copy_from_slice(&sample(sx, sy));
            }
        }
        Scene {
            layout: layout_of(w as u32, h as u32, GLES_SURF_RGBA8888).expect("a layout"),
            dest: Dest { gpu: BASE + dst_at as u32, layout: to, pitch: pitch as u32, rows: rows as u32 },
            order,
            mem,
            src_gpu: BASE + GUARD as u32,
        }
    }

    /// Where pixel (x, y) of the destination is in the memory.
    fn dest_at(&self, x: usize, y: usize) -> usize {
        let (start, pitch) = ((self.dest.gpu - BASE) as usize, self.dest.pitch as usize);
        start
            + match self.dest.layout {
                DestLayout::Linear => y * pitch + x * 4,
                DestLayout::Tiled => (y / 4) * (pitch * 4) + (x / 4) * 64 + (y % 4) * 16 + (x % 4) * 4,
            }
    }

    fn words(&self, win: Rect) -> ResolveWords {
        resolve_words(&self.layout, self.src_gpu, win, &self.dest).expect("words")
    }

    /// The memory after a right resolve of `win`.
    fn resolved(&self, win: Rect) -> Vec<u8> {
        let mut mem = self.mem.clone();
        for y in win.y as usize..(win.y + win.h) as usize {
            for x in win.x as usize..(win.x + win.w) as usize {
                let at = self.dest_at(x, y);
                mem[at..at + 4].copy_from_slice(&colour(x, y));
            }
        }
        mem
    }

    /// The memory after the model has run `words`.
    fn ran(&self, words: &ResolveWords) -> Result<Vec<u8>, String> {
        let mut mem = self.mem.clone();
        run(words, self.order, BASE, &mut mem)?;
        Ok(mem)
    }

    /// Resolve `rect`, whose window must be `win`, and check every byte.
    fn check(&self, rect: Rect, win: Rect) {
        let l = &self.layout;
        let case = format!("{}x{} {rect:?} {:?} {:?}", l.width, l.height, self.dest, self.order);
        assert_eq!(window(l, rect), Some(win), "{case}");
        let got = self.ran(&self.words(win)).unwrap_or_else(|e| panic!("{case}: {e}"));
        /* the pixels by name first, for a message that says where */
        for y in 0..self.dest.rows as usize {
            for x in 0..self.dest.pitch as usize / 4 {
                let inside =
                    (win.x..win.x + win.w).contains(&(x as u32)) && (win.y..win.y + win.h).contains(&(y as u32));
                let at = self.dest_at(x, y);
                let want = if inside { &colour(x, y)[..] } else { &self.mem[at..at + 4] };
                assert_eq!(&got[at..at + 4], want, "{case}: pixel ({x}, {y}), in the window: {inside}");
            }
        }
        /* then the guards, the storage and everything else */
        let want = self.resolved(win);
        if let Some(i) = (0..want.len()).find(|&i| got[i] != want[i]) {
            panic!("{case}: byte {i:#x} is {} and not {}", got[i], want[i]);
        }
    }
}

const fn rect(x: u32, y: u32, w: u32, h: u32) -> Rect {
    Rect { x, y, w, h }
}

/// Run `check` for both destinations, a tight and a wider row, and both
/// orders of a super-tile.
fn check_all(w: usize, h: usize, cases: &[(Rect, Rect)]) {
    for to in DESTS {
        for extra in [0, 48] {
            for order in ORDERS {
                let scene = Scene::new(w, h, to, extra, order);
                for &(asked, win) in cases {
                    scene.check(asked, win);
                }
            }
        }
    }
}

#[test]
fn a_whole_image_is_averaged() {
    check_all(64, 64, &[(rect(0, 0, 64, 64), rect(0, 0, 64, 64))]);
    check_all(96, 32, &[(rect(0, 0, 96, 32), rect(0, 0, 96, 32))]);
}

/// The window goes out to 16 x 4 pixels, into both images' padding.
#[test]
fn a_size_that_is_no_multiple_of_a_tile_is_averaged() {
    check_all(1, 1, &[(rect(0, 0, 1, 1), rect(0, 0, 16, 4))]);
    check_all(17, 5, &[(rect(0, 0, 17, 5), rect(0, 0, 32, 8))]);
    check_all(33, 66, &[(rect(0, 0, 33, 66), rect(0, 0, 48, 68))]);
    check_all(119, 131, &[(rect(0, 0, 119, 131), rect(0, 0, 128, 132))]);
}

/// The origin goes back to a super-tile (32 pixels), the far edges out to
/// 16 x 4; the destination around the window keeps its bytes.
#[test]
fn a_sub_rectangle_writes_its_window_and_nothing_else() {
    check_all(
        119,
        131,
        &[
            /* its own window */
            (rect(32, 64, 48, 20), rect(32, 64, 48, 20)),
            /* larger on all four sides */
            (rect(37, 41, 20, 9), rect(32, 32, 32, 20)),
            /* across a super-tile's corner */
            (rect(31, 31, 2, 2), rect(0, 0, 48, 36)),
            /* one pixel: the last one, in the padding's tile */
            (rect(118, 130, 1, 1), rect(96, 128, 32, 4)),
            /* a column and a row */
            (rect(70, 0, 1, 131), rect(64, 0, 16, 132)),
            (rect(0, 99, 119, 1), rect(0, 96, 128, 4)),
        ],
    );
}

/// The words say what they are meant to: a super-tiled source averaged 2 x 2
/// into a linear or a TILED destination.
#[test]
fn the_words_decode_to_the_resolve_that_was_asked() {
    for (to, tiling) in DESTS.into_iter().zip([Tiling::Linear, Tiling::Tiled]) {
        let scene = Scene::new(119, 131, to, 0, SuperOrder::Drm);
        let job = decode(&scene.words(rect(32, 32, 32, 20))).expect("a job");
        assert_eq!((job.source.tiling, job.source.pitch), (Tiling::SuperTiled, 256 * 4));
        assert_eq!((job.dest.tiling, job.dest.pitch), (tiling, 128 * 4));
        assert_eq!((job.scale, job.pixels), ((2, 2), (32, 20)));
    }
}

/// A wrong word is seen: the checks above are not true of any words.
#[test]
fn a_wrong_word_gives_another_picture() {
    let win = rect(32, 32, 32, 36);
    for to in DESTS {
        for order in ORDERS {
            let scene = Scene::new(119, 131, to, 48, order);
            let (good, want) = (scene.words(win), scene.resolved(win));
            assert!(scene.ran(&good).as_ref() == Ok(&want));
            let tile_row = if to == DestLayout::Tiled { 4 } else { 1 };
            for (what, bad) in [
                ("source pitch", ResolveWords { src_stride: good.src_stride - 64 * 4 * 4, ..good }),
                ("destination pitch", ResolveWords { dst_stride: good.dst_stride - 64 * tile_row, ..good }),
                ("window width", ResolveWords { window: good.window - 32, ..good }),
                ("window height", ResolveWords { window: good.window + (8 << 16), ..good }),
                ("window in pixels", ResolveWords { window: 32 | 36 << 16, ..good }),
                ("source address", ResolveWords { src: good.src + 64 * 64 * 4, ..good }),
                ("destination address", ResolveWords { dst: good.dst + 64, ..good }),
                ("no downsample", ResolveWords { config: good.config & !0x60, ..good }),
                ("destination tiling", ResolveWords { config: good.config ^ 0x4000, ..good }),
                ("source tiling", ResolveWords { config: good.config & !0x80, ..good }),
            ] {
                assert!(scene.ran(&bad).as_ref() != Ok(&want), "{what}: {to:?} {order:?}");
            }
        }
    }
}

/// The model's two super-tile orders: every pixel once, and the places
/// drm_fourcc.h's description gives (2x4 tiles a group, 8x4 groups).
#[test]
fn a_super_tile_holds_each_pixel_once() {
    for order in ORDERS {
        let mut seen = vec![false; 4096];
        for (x, y) in (0..4096).map(|i| (i % 64, i / 64)) {
            assert!(!std::mem::replace(&mut seen[super_index(order, x, y)], true), "{order:?} ({x}, {y})");
        }
    }
    let at = |order| [(3, 3), (4, 0), (0, 4), (8, 0), (0, 16), (63, 63)].map(|(x, y)| super_index(order, x, y));
    assert_eq!(at(SuperOrder::Drm), [15, 16, 32, 128, 1024, 4095]);
    assert_eq!(at(SuperOrder::Interleaved), [15, 16, 32, 64, 512, 4095]);
}
