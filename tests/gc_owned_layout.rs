// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000: the layout of an owned (tiled-only) texture and the CPU write and
//! read of a rectangle in it (`src/vivante/owned.rs`, issue #24,
//! docs/notes/gc-tiled-storage.md).
//!
//! The level offsets, pitches and layer strides are checked against numbers
//! worked out by hand from Mesa 26.2.1's `setup_miptree`
//! (etnaviv_resource.c:311-345) for NPOT cubes, arrays and volumes; the 4x4
//! padding against the 4x4 geometry helpers (`tex_geom::tiled_layout`,
//! `volume_tiled_layout`, `second_plane_offset`), which are the same formula
//! with `paddingX` 4; and the 128-bit planes against the old twin's `tile_planes`
//! (a private function, since deleted: its loop is restated below).
//!
//! gate: test host-test,gpu-vivante,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-vivante"))]

use yakogl::backend::{GlesTextureBind, GLES_TEXTYPE_2D, GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_3D, GLES_TEXTYPE_CUBE};
use yakogl::vivante::owned::{owned_layout, read_rect, write_rect, Kind, Layout, BASE_ALIGN, WIDE_BASE_ALIGN};
use yakogl::vivante::tex_geom;

const BPPS: [u32; 5] = [1, 2, 4, 8, 16];

/// A deterministic byte stream (xorshift), different for every seed.
fn bytes(n: usize, seed: u32) -> Vec<u8> {
    let mut s = seed.wrapping_mul(2654435761) | 1;
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            (s >> 8) as u8
        })
        .collect()
}

fn layout(kind: Kind, bpp: u32, w: u32, h: u32, layers: u32, levels: u8, pad_x: u32) -> Layout {
    owned_layout(kind, bpp, w, h, layers, levels, pad_x).expect("a valid layout")
}

/// (off, pitch, layer_stride, layers) of every level.
fn table(l: &Layout) -> Vec<(u32, u32, u32, u32)> {
    l.level[..l.levels as usize].iter().map(|v| (v.off, v.pitch, v.layer_stride, v.layers)).collect()
}

#[test]
fn an_npot_cube_follows_setup_miptree() {
    /* 20x12 RGBA8, 3 levels, 16x4 padding:
     * L0 20x12 -> 32x12, pitch 128, layer 1536, 6 faces = 9216
     * L1 10x6  -> 16x8,  pitch 64,  layer 512,  3072, at 9216
     * L2 5x3   -> 16x4,  pitch 64,  layer 256,  1536, at 12288; total 13824 */
    let l = layout(Kind::Cube, 4, 20, 12, 1, 3, 16);
    assert_eq!(table(&l), [(0, 128, 1536, 6), (9216, 64, 512, 6), (12288, 64, 256, 6)]);
    assert_eq!(l.bytes, 13824);
    assert_eq!(l.align, BASE_ALIGN);
    assert_eq!(l.second_plane_offset(0), None);
    assert_eq!(l.layer_offset(1, 5), 9216 + 5 * 512);
    /* a cube is six faces whatever `layers` says */
    assert_eq!(layout(Kind::Cube, 4, 20, 12, 3, 3, 16), l);
}

#[test]
fn a_volume_halves_its_depth_per_level() {
    /* 20x12x5, 2-byte texels, 3 levels, 16x4 padding:
     * L0 32x12, pitch 64, slice 768, 5 slices -> 3840
     * L1 16x8,  pitch 32, slice 256, 2 slices at 3840 -> 4352
     * L2 16x4,  pitch 32, slice 128, 1 slice at 4352; total 4480 */
    let l = layout(Kind::Tex3D, 2, 20, 12, 5, 3, 16);
    assert_eq!(table(&l), [(0, 64, 768, 5), (3840, 32, 256, 2), (4352, 32, 128, 1)]);
    assert_eq!(l.bytes, 4480);
    assert_eq!(l.layer_offset(1, 1), 3840 + 256);
    /* 4x4x4 bytes with 4x4 padding: a 16-byte slice, but a level reserves
     * align(size, 64) per slice (Mesa: size += align(size, 64) * depth) */
    let s = layout(Kind::Tex3D, 1, 4, 4, 4, 3, 4);
    assert_eq!(table(&s), [(0, 4, 16, 4), (256, 4, 16, 2), (384, 4, 16, 1)]);
    assert_eq!(s.bytes, 448);
}

#[test]
fn an_array_keeps_its_layers_at_every_level() {
    /* 33x17, 3 layers, RGBA8, 4 levels, 16x4:
     * L0 48x20, pitch 192, layer 3840, x3 = 11520
     * L1 16x8 (16x8), pitch 64, layer 512, x3 = 1536 at 11520
     * L2 8x4 -> 16x4, pitch 64, layer 256, x3 = 768 at 13056
     * L3 4x2 -> 16x4, layer 256, x3 = 768 at 13824; total 14592 */
    let l = layout(Kind::Array2D, 4, 33, 17, 3, 4, 16);
    assert_eq!(table(&l), [(0, 192, 3840, 3), (11520, 64, 512, 3), (13056, 64, 256, 3), (13824, 64, 256, 3)]);
    assert_eq!(l.bytes, 14592);
}

#[test]
fn levels_and_layers_are_on_64_bytes_with_16x4_padding() {
    for bpp in BPPS {
        for (kind, w, h, n) in [
            (Kind::Tex2D, 1, 1, 1),
            (Kind::Tex2D, 257, 3, 1),
            (Kind::Cube, 17, 17, 6),
            (Kind::Cube, 256, 256, 6),
            (Kind::Array2D, 7, 9, 5),
            (Kind::Tex3D, 13, 5, 7),
            (Kind::Tex3D, 32, 32, 32),
        ] {
            let levels = 32 - u32::max(w, h).leading_zeros();
            let l = layout(kind, bpp, w, h, n, levels as u8, 16);
            let mut end = 0u32;
            for (i, v) in l.level[..l.levels as usize].iter().enumerate() {
                let ctx = format!("{kind:?} {w}x{h}x{n} bpp {bpp} level {i}");
                assert_eq!(v.off % 64, 0, "{ctx}: level offset");
                assert_eq!(v.layer_stride % 64, 0, "{ctx}: layer stride");
                assert_eq!(v.padded_width % 16, 0, "{ctx}");
                assert_eq!(v.padded_height % 4, 0, "{ctx}");
                assert!(v.padded_width >= v.width && v.padded_height >= v.height, "{ctx}");
                assert_eq!(v.pitch, v.padded_width * l.plane_bpp(), "{ctx}");
                assert_eq!(v.layer_stride, v.pitch * v.padded_height, "{ctx}");
                assert!(v.off >= end, "{ctx}: overlaps the level before");
                let planes = if bpp == 16 { 2 } else { 1 };
                end = v.off + v.layer_stride * v.layers * planes;
            }
            assert!(end <= l.bytes, "{kind:?} {w}x{h}x{n} bpp {bpp}: total");
        }
    }
}

#[test]
fn wide_texels_start_on_a_page() {
    for bpp in BPPS {
        let l = layout(Kind::Tex2D, bpp, 64, 64, 1, 1, 16);
        assert_eq!(l.align, if bpp >= 8 { WIDE_BASE_ALIGN } else { BASE_ALIGN }, "bpp {bpp}");
        assert_eq!(l.align, if bpp >= 8 { 4096 } else { 64 }, "bpp {bpp}");
    }
}

#[test]
fn a_128_bit_level_is_two_g32r32_planes() {
    /* 8x8 cube, 2 levels, 16x4: an 8-byte plane row is 128 bytes, a face 1024;
     * L0 holds 6 faces twice (12288), plane 1 at 6144; L1 4x4 -> 16x4,
     * pitch 128, face 512, 6144 bytes, plane 1 at 3072; total 18432 */
    let c = layout(Kind::Cube, 16, 8, 8, 6, 2, 16);
    assert_eq!(table(&c), [(0, 128, 1024, 6), (12288, 128, 512, 6)]);
    assert_eq!(c.bytes, 18432);
    assert_eq!((c.second_plane_offset(0), c.second_plane_offset(1)), (Some(6144), Some(3072)));
    assert_eq!(c.align, 4096);
    /* 8x8x4 volume: level size 2048 a slice, 4 slices = 8192, plane 1 at
     * size * depth / 2 = 4096; L1 4x4x2: size 1024, plane 1 at 1024 */
    let v = layout(Kind::Tex3D, 16, 8, 8, 4, 2, 16);
    assert_eq!(table(&v), [(0, 128, 1024, 4), (8192, 128, 512, 2)]);
    assert_eq!((v.level[0].size, v.level[1].size), (2048, 1024));
    assert_eq!((v.second_plane_offset(0), v.second_plane_offset(1)), (Some(4096), Some(1024)));
    assert_eq!(v.bytes, 10240);
}

fn bind(kind: Kind, w: u32, h: u32, layers: u32, levels: u8) -> GlesTextureBind {
    GlesTextureBind {
        type_: match kind {
            Kind::Tex2D => GLES_TEXTYPE_2D,
            Kind::Cube => GLES_TEXTYPE_CUBE,
            Kind::Array2D => GLES_TEXTYPE_2D_ARRAY,
            Kind::Tex3D => GLES_TEXTYPE_3D,
        },
        width: w,
        height: h,
        layers: layers as u16,
        mip_levels: levels,
        ..Default::default()
    }
}

#[test]
fn four_by_four_padding_is_the_4x4_geometry() {
    for bpp in BPPS {
        for (kind, w, h, n, levels) in [
            (Kind::Tex2D, 13, 7, 1, 4),
            (Kind::Cube, 16, 16, 6, 5),
            (Kind::Cube, 20, 20, 6, 5),
            (Kind::Array2D, 9, 33, 3, 6),
            (Kind::Tex3D, 32, 32, 32, 6),
            (Kind::Tex3D, 20, 12, 5, 3),
        ] {
            let ctx = format!("{kind:?} {w}x{h}x{n} bpp {bpp}");
            let l = layout(kind, bpp, w, h, n, levels, 4);
            let t = bind(kind, w, h, n, levels);
            let layout_4x4 = if kind == Kind::Tex3D { tex_geom::volume_tiled_layout } else { tex_geom::tiled_layout };
            /* `bind` gives a cube the case's six layers */
            let (off, total) = layout_4x4(w, h, n, u32::from(levels), bpp);
            for i in 0..levels {
                assert_eq!(l.level[i as usize].off as usize, off[i as usize], "{ctx}: level {i}");
                let layers = if kind == Kind::Tex3D { (n >> i).max(1) } else { n };
                assert_eq!(l.level[i as usize].layers, layers, "{ctx}: level {i}");
                if bpp == 16 {
                    assert_eq!(
                        l.second_plane_offset(i).unwrap() as usize,
                        tex_geom::second_plane_offset(&t, i as u32),
                        "{ctx}: level {i} plane 1"
                    );
                }
            }
            /* the 4x4 stack ends where its last level's bytes end; Mesa
             * pads that level to 64 too (size += align(size, 64) * depth) */
            assert_eq!(l.bytes as usize, total.div_ceil(64) * 64, "{ctx}: total");
        }
    }
}

#[test]
fn every_texel_size_round_trips() {
    for bpp in BPPS {
        for pad_x in [16, 4] {
            for (kind, w, h, n, levels) in [
                (Kind::Tex2D, 37, 21, 1, 3),
                (Kind::Cube, 20, 20, 6, 3),
                (Kind::Array2D, 9, 5, 2, 2),
                (Kind::Tex3D, 6, 10, 3, 2),
            ] {
                let l = layout(kind, bpp, w, h, n, levels, pad_x);
                let mut storage = vec![0u8; l.bytes as usize];
                let b = bpp as usize;
                for lv in 0..levels {
                    let v = l.level[lv as usize];
                    for layer in 0..v.layers {
                        let pitch = v.width as usize * b + 5;
                        let src = bytes(pitch * v.height as usize, bpp * 1000 + lv as u32 * 10 + layer);
                        write_rect(&l, &mut storage, lv, layer, 0, 0, v.width, v.height, &src, pitch);
                    }
                }
                /* every write first, then every read: no level or layer
                 * overwrote another */
                for lv in 0..levels {
                    let v = l.level[lv as usize];
                    for layer in 0..v.layers {
                        let pitch = v.width as usize * b + 5;
                        let src = bytes(pitch * v.height as usize, bpp * 1000 + lv as u32 * 10 + layer);
                        let mut back = vec![0u8; pitch * v.height as usize];
                        read_rect(&l, &storage, lv, layer, 0, 0, v.width, v.height, &mut back, pitch);
                        for r in 0..v.height as usize {
                            let row = r * pitch..r * pitch + v.width as usize * b;
                            assert_eq!(
                                back[row.clone()],
                                src[row],
                                "{kind:?} bpp {bpp} pad {pad_x} level {lv} layer {layer} row {r}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn a_sub_rectangle_touches_only_its_texels() {
    for bpp in BPPS {
        /* layer 4 of level 1 of a 40x24 cube, rectangle 7x5 at (3, 2) */
        let l = layout(Kind::Cube, bpp, 40, 24, 6, 3, 16);
        let fill = bytes(l.bytes as usize, 77 + bpp);
        let mut storage = fill.clone();
        let b = bpp as usize;
        let (x, y, w, h) = (3u32, 2u32, 7u32, 5u32);
        let src = bytes(w as usize * b * h as usize, 5 + bpp);
        write_rect(&l, &mut storage, 1, 4, x, y, w, h, &src, w as usize * b);
        /* the bytes that changed are exactly the rectangle's: read the
         * whole layer back and compare texel by texel */
        let v = l.level[1];
        let lp = v.width as usize * b;
        let mut layer = vec![0u8; lp * v.height as usize];
        read_rect(&l, &storage, 1, 4, 0, 0, v.width, v.height, &mut layer, lp);
        let mut before = vec![0u8; layer.len()];
        read_rect(&l, &fill, 1, 4, 0, 0, v.width, v.height, &mut before, lp);
        for ty in 0..v.height {
            for tx in 0..v.width {
                let at = ty as usize * lp + tx as usize * b;
                let inside = (x..x + w).contains(&tx) && (y..y + h).contains(&ty);
                let want = if inside {
                    let s = (ty - y) as usize * w as usize * b + (tx - x) as usize * b;
                    &src[s..s + b]
                } else {
                    &before[at..at + b]
                };
                assert_eq!(&layer[at..at + b], want, "bpp {bpp} texel ({tx}, {ty})");
            }
        }
        /* and nothing outside layer 4 of level 1 (both planes of a 128-bit
         * one) moved */
        let start = l.layer_offset(1, 4);
        let plane = v.layer_stride as usize;
        let p1 = l.second_plane_offset(1).map(|p| start + p as usize);
        let mine = |i: usize| (start..start + plane).contains(&i) || p1.is_some_and(|p| (p..p + plane).contains(&i));
        for (i, (a, f)) in storage.iter().zip(&fill).enumerate() {
            if !mine(i) {
                assert_eq!(a, f, "bpp {bpp}: byte {i} outside the layer");
            }
        }
        assert_ne!(storage, fill, "bpp {bpp}: the write wrote nothing");
    }
}

/// The old twin's `tile_planes`, restated without
/// `unsafe`: one layer of 128-bit texels at `pitch` bytes a row into the two
/// G32R32 planes, each `tw` texels wide, 4x4-tiled at 8 bytes a texel.
fn tile_planes(src: &[u8], dst0: &mut [u8], dst1: &mut [u8], (lw, lh): (u32, u32), tw: u32, pitch: u32) {
    for ty in 0..lh.div_ceil(4) {
        for tx in 0..lw.div_ceil(4) {
            let x0 = tx * 4;
            let n = (lw - x0).min(4);
            let tile = ((ty * (tw / 4) + tx) * 16 * 8) as usize;
            for r in 0..(lh - ty * 4).min(4) {
                let from = ((ty * 4 + r) * pitch + x0 * 16) as usize;
                let to = tile + (r * 4 * 8) as usize;
                for i in 0..n as usize {
                    dst0[to + i * 8..to + i * 8 + 8].copy_from_slice(&src[from + i * 16..from + i * 16 + 8]);
                    dst1[to + i * 8..to + i * 8 + 8].copy_from_slice(&src[from + i * 16 + 8..from + i * 16 + 16]);
                }
            }
        }
    }
}

#[test]
fn the_128_bit_planes_match_the_twins_tile_planes() {
    for pad_x in [16, 4] {
        for (kind, w, h, n, levels) in
            [(Kind::Cube, 12, 12, 6, 3), (Kind::Array2D, 9, 6, 3, 2), (Kind::Tex3D, 8, 8, 4, 3)]
        {
            let l = layout(kind, 16, w, h, n, levels, pad_x);
            let mut got = vec![0u8; l.bytes as usize];
            let mut want = vec![0u8; l.bytes as usize];
            for lv in 0..levels {
                let v = l.level[lv as usize];
                let p1 = l.second_plane_offset(lv).unwrap() as usize;
                let plane = v.layer_stride as usize;
                for layer in 0..v.layers {
                    let pitch = v.width * 16;
                    let src = bytes((pitch * v.height) as usize, lv as u32 * 100 + layer);
                    write_rect(&l, &mut got, lv, layer, 0, 0, v.width, v.height, &src, pitch as usize);
                    let at = l.layer_offset(lv, layer);
                    let (head, tail) = want.split_at_mut(at + p1);
                    tile_planes(
                        &src,
                        &mut head[at..at + plane],
                        &mut tail[..plane],
                        (v.width, v.height),
                        v.padded_width,
                        pitch,
                    );
                }
            }
            assert_eq!(got, want, "{kind:?} {w}x{h}x{n} pad {pad_x}");
        }
    }
}

#[test]
fn invalid_arguments_have_no_layout() {
    assert!(owned_layout(Kind::Tex2D, 3, 4, 4, 1, 1, 16).is_none());
    assert!(owned_layout(Kind::Tex2D, 4, 4, 4, 1, 1, 8).is_none());
    assert!(owned_layout(Kind::Tex2D, 4, 0, 4, 1, 1, 16).is_none());
    assert!(owned_layout(Kind::Tex2D, 4, 4, 4, 1, 0, 16).is_none());
    assert!(owned_layout(Kind::Tex2D, 4, 4, 4, 1, 17, 16).is_none());
    assert!(owned_layout(Kind::Array2D, 4, 4, 4, 0, 1, 16).is_none());
    /* 2048 layers of 2048x2048 RGBA8 is 32 GiB: not a 32-bit layout */
    assert!(owned_layout(Kind::Array2D, 4, 2048, 2048, 2048, 1, 16).is_none());
}

#[test]
#[should_panic]
fn a_rectangle_outside_the_level_panics() {
    let l = layout(Kind::Tex2D, 4, 5, 5, 1, 1, 16);
    let mut storage = vec![0u8; l.bytes as usize];
    /* the level is 5 wide: x 3 + w 3 is out, though the padded row is 16 */
    write_rect(&l, &mut storage, 0, 0, 3, 0, 3, 1, &[0u8; 12], 12);
}
