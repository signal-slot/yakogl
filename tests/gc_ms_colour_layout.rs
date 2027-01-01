// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL: 4x colour held in its own storage (`src/vivante/ms_colour.rs`,
//! issue #24): the layout, the resolve window and the resolve engine's words.
//!
//! The expected numbers are worked out by hand from Mesa 26.2.1's etnaviv:
//! `align(2w, 64)` x `align(2h, 64)` texels of 4 bytes
//! (etnaviv_resource.c:311-346, :389-392), and a resolve of 16 x 4 pixels
//! granularity from a super-tile's corner (etnaviv_rs.c:659-675, :807-821).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test gc_ms_colour_layout
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online,msaa-fbo

#![cfg(all(feature = "host-test", feature = "gpu-vivante"))]

use yakogl::backend::*;
use yakogl::vivante::ms_colour::*;
use yakogl::vivante::owned::{owned_layout, Kind, PAD_X};

/// An image size, its storage and the window of a whole resolve.
struct Case {
    size: (u32, u32),
    padded: (u32, u32),
    pitch: u32,
    bytes: u32,
    whole: (u32, u32),
}

const fn case(size: (u32, u32), padded: (u32, u32), pitch: u32, bytes: u32, whole: (u32, u32)) -> Case {
    Case { size, padded, pitch, bytes, whole }
}

const CASES: [Case; 6] = [
    case((1, 1), (64, 64), 256, 16_384, (16, 4)),
    case((17, 5), (64, 64), 256, 16_384, (32, 8)),
    case((40, 40), (128, 128), 512, 65_536, (48, 40)),
    case((119, 131), (256, 320), 1_024, 327_680, (128, 132)),
    case((1920, 1080), (3840, 2176), 15_360, 33_423_360, (1920, 1080)),
    case((4096, 1024), (8192, 2048), 32_768, 67_108_864, (4096, 1024)),
];

/// A page-aligned storage and destination.
const SRC: u32 = 0x1000_0000;
const DST: u32 = 0x2000_0000;
/// The bits of a stride register outside its 18-bit STRIDE field that a
/// super-tiled source sets: TILING and SUPER_TILED_NEW.
const SUPER_BITS: u32 = 0x8800_0000;

fn layout(c: &Case) -> Layout {
    layout_of(c.size.0, c.size.1, GLES_SURF_RGBA8888).expect("a layout")
}

fn whole(l: &Layout) -> Rect {
    Rect { x: 0, y: 0, w: l.width, h: l.height }
}

/// An owned TILED level of the same size, as the GL core would allocate it.
fn tiled(l: &Layout) -> Dest {
    let o = owned_layout(Kind::Tex2D, 4, l.width, l.height, 1, 1, PAD_X).expect("an owned level").level[0];
    Dest { gpu: DST, layout: DestLayout::Tiled, pitch: o.pitch, rows: o.padded_height }
}

/// A linear image padded to the same 16 x 4 pixels.
fn linear(l: &Layout) -> Dest {
    Dest { layout: DestLayout::Linear, ..tiled(l) }
}

/// Rectangles at the image's corners, across super-tile edges and inside.
fn rects(l: &Layout) -> Vec<Rect> {
    let (w, h) = (l.width, l.height);
    let mut v = vec![
        whole(l),
        Rect { x: w - 1, y: h - 1, w: 1, h: 1 },
        Rect { x: 0, y: h - 1, w, h: 1 },
        Rect { x: w - 1, y: 0, w: 1, h },
        Rect { x: w / 2, y: h / 2, w: w - w / 2, h: h - h / 2 },
    ];
    if w > 33 && h > 33 {
        v.push(Rect { x: 31, y: 31, w: 2, h: 2 });
        v.push(Rect { x: 32, y: 32, w: 1, h: 1 });
    }
    v
}

#[test]
fn pitch_bytes_and_base_are_mesas() {
    for c in &CASES {
        for format in [GLES_SURF_RGBA8888, GLES_SURF_SRGB8_A8, GLES_SURF_XRGB8888] {
            let (w, h) = c.size;
            let l = layout_of(w, h, format).expect("a layout");
            assert_eq!((l.width, l.height, l.format), (w, h, format));
            assert_eq!((l.padded_width, l.padded_height), c.padded, "{w}x{h}");
            assert_eq!((l.pitch, l.bytes, l.align), (c.pitch, c.bytes, 4096), "{w}x{h}");
            /* the last pixel's 2x2 block is inside the level */
            let (sx, sy) = sample_origin(w - 1, h - 1);
            assert_eq!((sx, sy), (2 * (w - 1), 2 * (h - 1)));
            assert!(sx + 2 <= l.padded_width && sy + 2 <= l.padded_height, "{w}x{h}");
        }
    }
}

#[test]
fn only_the_formats_the_resolve_engine_averages_have_a_layout() {
    for format in 0..=u8::MAX {
        let held = matches!(format, GLES_SURF_RGBA8888 | GLES_SURF_SRGB8_A8 | GLES_SURF_XRGB8888);
        assert_eq!(layout_of(40, 40, format).is_some(), held, "surface format {format}");
    }
}

#[test]
fn a_size_the_registers_cannot_hold_has_no_layout() {
    let of = |w, h| layout_of(w, h, GLES_SURF_RGBA8888);
    assert_eq!(of(0, 8), None);
    assert_eq!(of(8, 0), None);
    /* 8160 pixels are 16320 samples, a pitch of 65280 and a stride of
     * 0x3fc00; the next supertile's is 0x40000, past bits 17:0 */
    assert_eq!(of(8160, 8).map(|l| l.pitch), Some(65_280));
    assert_eq!(of(8161, 8), None);
    assert_eq!(of(8, 32_736).map(|l| l.padded_height), Some(65_472));
    assert_eq!(of(8, 32_737), None);
    for big in [1 << 15, 1 << 31, u32::MAX] {
        assert_eq!(of(big, 8), None);
        assert_eq!(of(8, big), None);
    }
}

#[test]
fn a_window_covers_its_rectangle_and_stays_inside_both_paddings() {
    for c in &CASES {
        let l = layout(c);
        let d = tiled(&l);
        assert_eq!(window(&l, whole(&l)), Some(Rect { x: 0, y: 0, w: c.whole.0, h: c.whole.1 }), "{:?}", c.size);
        for r in rects(&l) {
            let v = window(&l, r).expect("a window");
            let at = format!("{:?} {r:?} {v:?}", c.size);
            assert!(v.x <= r.x && v.y <= r.y && v.x + v.w >= r.x + r.w && v.y + v.h >= r.y + r.h, "{at}");
            assert_eq!((v.x % 32, v.y % 32, v.w % 16, v.h % 4), (0, 0, 0, 0), "{at}");
            assert!(2 * (v.x + v.w) <= l.padded_width && 2 * (v.y + v.h) <= l.padded_height, "{at}");
            assert!(4 * (v.x + v.w) <= d.pitch && v.y + v.h <= d.rows, "{at}");
            /* no wider than it has to be */
            assert!(r.x - v.x < 32 && r.y - v.y < 32, "{at}");
            assert!(v.x + v.w - (r.x + r.w) < 16 && v.y + v.h - (r.y + r.h) < 4, "{at}");
        }
    }
}

#[test]
fn a_rectangle_outside_the_image_has_no_window() {
    let l = layout_of(40, 40, GLES_SURF_RGBA8888).unwrap();
    for (x, y, w, h) in [
        (0, 0, 0, 1),
        (0, 0, 1, 0),
        (40, 0, 1, 1),
        (0, 40, 1, 1),
        (0, 0, 41, 1),
        (39, 39, 1, 2),
        (1, 0, u32::MAX, 1),
        (u32::MAX, 0, 2, 1),
    ] {
        assert_eq!(window(&l, Rect { x, y, w, h }), None, "{x},{y} {w}x{h}");
    }
}

#[test]
fn strides_fit_their_fields_and_both_ends_of_a_resolve_stay_in_their_storage() {
    for c in &CASES {
        let l = layout(c);
        for dst in [linear(&l), tiled(&l)] {
            for r in rects(&l) {
                let v = window(&l, r).unwrap();
                let at = format!("{:?} {:?} {v:?}", c.size, dst.layout);
                let k = resolve_words(&l, SRC, v, &dst).expect("words");
                let shift = if dst.layout == DestLayout::Tiled { 4 } else { 1 };

                assert_eq!(k.src_stride & SUPER_BITS, SUPER_BITS, "{at}");
                assert_eq!(k.src_stride & !SUPER_BITS, c.pitch * 4, "{at}");
                assert!(c.pitch * 4 <= RS_STRIDE_MAX, "{at}");
                assert_eq!(k.dst_stride, dst.pitch * shift, "{at}");
                assert!(k.dst_stride <= RS_STRIDE_MAX, "{at}");
                assert_eq!((k.window & 0xffff, k.window >> 16), (2 * v.w, 2 * v.h), "{at}");

                /* the source starts on a super-tile (64 x 64 x 4 bytes):
                 * v.y / 32 rows of them down, v.x / 32 along; the last
                 * super-tile the window reads is inside the storage */
                let row = c.pitch * 64;
                assert_eq!(k.src - SRC, v.y / 32 * row + v.x / 32 * 16_384, "{at}");
                let last = (v.y + v.h - 1) / 32 * row + (v.x + v.w - 1) / 32 * 16_384 + 16_384;
                assert!(last <= l.bytes, "{at}");

                /* the destination starts at pixel (v.x, v.y): a row of 4x4
                 * tiles is four rows of pixels, a tile 64 bytes */
                let along = if dst.layout == DestLayout::Tiled { v.x / 4 * 64 } else { v.x * 4 };
                assert_eq!(k.dst - DST, v.y * dst.pitch + along, "{at}");
            }
        }
    }
}

/// The 64x64 RGBA8 resolve the board ran (docs/notes/gc-msaa-addresses.md,
/// section 2), and the same one into a TILED level: DEST_TILED and the stride
/// times four.
#[test]
fn a_64x64_resolve_is_the_measured_words() {
    let l = layout_of(64, 64, GLES_SURF_RGBA8888).unwrap();
    let v = window(&l, whole(&l)).unwrap();
    let to_linear = ResolveWords {
        config: 0x0000_06e6,
        src: SRC,
        src_stride: 0x8800_0800,
        dst: DST,
        dst_stride: 0x100,
        window: 0x0080_0080,
    };
    assert_eq!(resolve_words(&l, SRC, v, &linear(&l)), Some(to_linear));
    let to_tiled = ResolveWords { config: 0x0000_46e6, dst_stride: 0x400, ..to_linear };
    assert_eq!(resolve_words(&l, SRC, v, &tiled(&l)), Some(to_tiled));
}

/// An XRGB8888 window asks with X8R8G8B8 (5) in both format fields of
/// `RS_CONFIG`; the storage, addresses, strides and window are RGBA8888's.
#[test]
fn an_xrgb8888_resolve_differs_from_rgba8888_in_rs_config_alone() {
    for c in &CASES {
        let rgba = layout(c);
        let xrgb = layout_of(c.size.0, c.size.1, GLES_SURF_XRGB8888).expect("a layout");
        for (dst, config) in [(linear(&rgba), 0x0000_05e5), (tiled(&rgba), 0x0000_45e5)] {
            for r in rects(&rgba) {
                let v = window(&rgba, r).expect("a window");
                assert_eq!(window(&xrgb, r), Some(v));
                let want = resolve_words(&rgba, SRC, v, &dst).expect("words");
                let got = resolve_words(&xrgb, SRC, v, &dst);
                assert_eq!(got, Some(ResolveWords { config, ..want }), "{:?} {:?} {v:?}", c.size, dst.layout);
            }
        }
    }
}

#[test]
fn a_resolve_the_engine_cannot_do_has_no_words() {
    let l = layout_of(40, 40, GLES_SURF_RGBA8888).unwrap();
    let v = window(&l, whole(&l)).unwrap();
    let d = linear(&l);
    assert!(resolve_words(&l, SRC, v, &d).is_some());

    /* a destination without the 16 x 4 padding: 40 pixels a row, or 39 rows */
    assert_eq!(resolve_words(&l, SRC, v, &Dest { pitch: 160, ..d }), None);
    assert_eq!(resolve_words(&l, SRC, v, &Dest { rows: 39, ..d }), None);
    /* a stride past bits 17:0, which a tiled one reaches four times sooner */
    assert!(resolve_words(&l, SRC, v, &Dest { pitch: 0x3_ffc0, ..d }).is_some());
    assert_eq!(resolve_words(&l, SRC, v, &Dest { pitch: 0x4_0000, ..d }), None);
    assert_eq!(resolve_words(&l, SRC, v, &Dest { pitch: 0x1_0000, ..tiled(&l) }), None);
    /* addresses off their alignment or past 32 bits */
    assert_eq!(resolve_words(&l, SRC + 64, v, &d), None);
    assert_eq!(resolve_words(&l, SRC, v, &Dest { gpu: DST + 4, ..d }), None);
    let low = window(&l, Rect { x: 0, y: 32, w: 40, h: 8 }).unwrap();
    assert_eq!(resolve_words(&l, SRC, low, &Dest { gpu: 0xffff_ffc0, ..d }), None);
    /* windows `window` never gives */
    for bad in [
        Rect { x: 16, ..v },
        Rect { y: 4, ..v },
        Rect { w: 40, ..v },
        Rect { h: 38, ..v },
        Rect { w: 0, ..v },
        Rect { h: 0, ..v },
        Rect { w: 80, ..v },
        Rect { x: 64, w: 16, ..v },
    ] {
        assert_eq!(resolve_words(&l, SRC, bad, &d), None, "{bad:?}");
    }
}
