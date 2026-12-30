// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): the owned layout of a depth texture
//! and the texel hooks that move the GL core's R32F depth and its stencil
//! in and out of it (issue #24, item depth-owned-layout).
//!
//! A depth texture becomes one SUPER_TILED D24S8 resource, as Mesa's
//! etnaviv keeps it (`setup_miptree`, etnaviv_resource.c:311-343, with
//! `paddingX = paddingY = 64` and 4 bytes a texel). This file checks, for a
//! 2D chain, a cube chain and a 2D array chain:
//!
//! - every level's place against Mesa's figures written out here: pitch
//!   `align(w, 64) * 4`, layer stride `pitch * align(h, 64)`, the next
//!   level `align(layers * layer_stride, 64)` on;
//! - the byte of chosen texels against an independent formula of the
//!   super-tiled address (64x64 super-tiles of 4x4 tiles, x and y bits
//!   interleaved from the tile up: the order the pixel engine writes depth
//!   in, measured on the Armadillo-X2);
//! - round trips through `write_texels` / `read_texels` of every level and
//!   layer in the three aspects (depth, stencil, both), the depth rounded
//!   as Mesa's util_format packs Z24 (rounded to nearest, `z * 0xffffff + 0.5`);
//! - a depth-only write keeps the stencil bytes and a stencil-only write
//!   keeps the depth;
//! - the bytes a write changes lie inside the range `owned::touched` gives
//!   for the cache flush;
//! - the owned colour layouts did not move.
//!
//! The bindings here are made by hand over host memory; the GL core's
//! paths into the layout are tests/gc_tiled_storage_depth_gl.rs's.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_depth_texels
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]

use core::ffi::c_void;
use yakogl::backend::{
    owned_layout as hook_layout, read_texels, write_texels, GlesTextureBind, TexelAspect, TexelRect,
    GLES_TEXBIND_OWNED_DEPTH, GLES_TEXFMT_D24S8, GLES_TEXFMT_R32F, GLES_TEXFMT_RGBA8, GLES_TEXTYPE_2D,
    GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_3D, GLES_TEXTYPE_CUBE,
};
use yakogl::vivante::owned::{self, Kind, Layout};

/// One depth texture of the cases.
#[derive(Clone, Copy, Debug)]
struct Tex {
    type_: u8,
    kind: Kind,
    w: u32,
    h: u32,
    /// The array's layers (6 for a cube, 1 for 2D).
    layers: u32,
    levels: u8,
}

const CASES: [Tex; 4] = [
    Tex { type_: GLES_TEXTYPE_2D, kind: Kind::Tex2D, w: 150, h: 70, layers: 1, levels: 4 },
    Tex { type_: GLES_TEXTYPE_CUBE, kind: Kind::Cube, w: 33, h: 33, layers: 6, levels: 6 },
    Tex { type_: GLES_TEXTYPE_2D_ARRAY, kind: Kind::Array2D, w: 70, h: 129, layers: 3, levels: 3 },
    Tex { type_: GLES_TEXTYPE_2D, kind: Kind::Tex2D, w: 1, h: 1, layers: 1, levels: 1 },
];

fn align(v: u32, a: u32) -> u32 {
    v.div_ceil(a) * a
}

fn level_size(t: &Tex, l: u32) -> (u32, u32) {
    ((t.w >> l).max(1), (t.h >> l).max(1))
}

fn layout(t: &Tex) -> Layout {
    owned::layout_of(t.type_, GLES_TEXFMT_D24S8, t.w, t.h, t.layers, t.levels).expect("a depth layout")
}

/// The binding the GL core will hand the hooks for an owned depth texture:
/// its depth class R32F, `owned` 2, over `mem`.
fn bind(t: &Tex, mem: &mut [u8]) -> GlesTextureBind {
    GlesTextureBind {
        format: GLES_TEXFMT_R32F,
        type_: t.type_,
        layers: t.layers as u16,
        base_gpu: 0x4000_0000,
        cpu: mem.as_mut_ptr() as *const c_void,
        width: t.w,
        height: t.h,
        bytes: mem.len() as u32,
        mip_levels: t.levels,
        owned: GLES_TEXBIND_OWNED_DEPTH,
        ..GlesTextureBind::ZERO
    }
}

/// The byte of texel (`x`, `y`) of a layer of a SUPER_TILED level whose
/// padded row is `pitch` bytes, written here from the description and not
/// from the crate: a row of super-tiles is 64 padded rows, a super-tile
/// 64 * 64 texels of 4 bytes after the one to its left, and inside it the
/// texel's index has, low to high, the bits x0 x1 y0 y1 (the 4x4 tile,
/// row-major) then x2 y2 x3 y3 x4 y4 x5 y5.
fn super_tiled_byte(x: u32, y: u32, pitch: u32) -> usize {
    let (sx, sy) = (x / 64, y / 64);
    let (u, v) = (x % 64, y % 64);
    let mut index = (u & 3) | (v & 3) << 2;
    for k in 2..6 {
        index |= ((u >> k) & 1) << (2 * k) | ((v >> k) & 1) << (2 * k + 1);
    }
    (sy * 64 * pitch) as usize + (sx * 64 * 64 * 4) as usize + 4 * index as usize
}

/// A depth of every texel: exact Z24 values at the corners, others spread.
fn depth_of(l: u32, layer: u32, x: u32, y: u32) -> f32 {
    match (x + y + l + layer) % 7 {
        0 => 0.0,
        1 => 1.0,
        _ => ((x * 7919 + y * 104_729 + layer * 31 + l * 1009) % 100_000) as f32 / 99_999.0,
    }
}

fn stencil_of(l: u32, layer: u32, x: u32, y: u32) -> u8 {
    (x * 3 + y * 5 + layer * 11 + l * 13 + 1) as u8
}

/// The Z24 round trip of a depth: packed rounded to nearest as GLES 3.0
/// converts a float to a fixed-point format (`z * 0xffffff + 0.5`, truncated),
/// `z24 * (1.0 / 0xffffff)` unpacked, in doubles (u_format_zs.c:91-96).
fn mesa_z24(z: f32) -> u32 {
    ((z as f64 * 16_777_215.0 + 0.5) as u32).min(0xff_ffff)
}

fn mesa_z32(z24: u32) -> f32 {
    (z24 as f64 * (1.0 / 16_777_215.0)) as f32
}

fn rect(level: u32, layer: u32, x: u32, y: u32, w: u32, h: u32, aspect: TexelAspect) -> TexelRect {
    TexelRect { level: level as u8, layer, x, y, w, h, aspect }
}

/// Write rectangle `r` from `texels` (tightly packed in the aspect's form).
fn write(b: &GlesTextureBind, r: &TexelRect, texels: &[u8]) {
    let pitch = r.w * owned::depth_texel_bytes(r.aspect);
    assert_eq!(texels.len(), (pitch * r.h) as usize);
    // SAFETY: `texels` holds r.h rows of `pitch` bytes; `b` names `mem`, alive.
    unsafe { write_texels(b, r, texels.as_ptr(), pitch) };
}

/// Read rectangle `r` into rows `pad` bytes wider than its texels.
fn read(b: &GlesTextureBind, r: &TexelRect, pad: u32) -> (Vec<u8>, usize) {
    let pitch = r.w * owned::depth_texel_bytes(r.aspect) + pad;
    let mut got = vec![0xeeu8; (pitch * r.h) as usize];
    // SAFETY: `got` holds r.h rows of `pitch` bytes; `b` names `mem`, alive.
    unsafe { read_texels(b, r, got.as_mut_ptr(), pitch) };
    (got, pitch as usize)
}

fn both_texels(l: u32, layer: u32, (x0, y0, w, h): (u32, u32, u32, u32)) -> Vec<u8> {
    let mut v = Vec::new();
    for y in y0..y0 + h {
        for x in x0..x0 + w {
            v.extend_from_slice(&depth_of(l, layer, x, y).to_le_bytes());
            v.extend_from_slice(&u32::from(stencil_of(l, layer, x, y)).to_le_bytes());
        }
    }
    v
}

fn word_at(mem: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(mem[at..at + 4].try_into().unwrap())
}

/// Run `f` with Vivante's back-end table installed and owned storage on
/// (the hook answers only then), and put both back as they were.
fn with_vivante_table<R>(f: impl FnOnce() -> R) -> R {
    // SAFETY: the tests of this file only read `g_backend` through the hook,
    // and the table is a static; the old pointer is restored below.
    let old = unsafe { yakogl::backend::g_backend };
    let was = owned::enabled();
    unsafe { yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante };
    owned::set_enabled(true);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    owned::set_enabled(was);
    unsafe { yakogl::backend::g_backend = old };
    r.unwrap_or_else(|e| std::panic::resume_unwind(e))
}

#[test]
fn the_depth_layout_is_mesa_s_super_tiled_d24s8_miptree() {
    for t in &CASES {
        let lay = layout(t);
        assert!(lay.is_super_tiled(), "{t:?}");
        assert_eq!(lay.kind, t.kind, "{t:?}");
        assert_eq!(Some(lay), owned::depth_layout(t.kind, t.w, t.h, t.layers, t.levels), "{t:?}");
        /* the base on a page (`owned::SUPER_BASE_ALIGN`, tests/gc_owned_depth_pictures.rs) */
        assert_eq!((lay.bpp, lay.pad_x, lay.levels, lay.align), (4, 64, t.levels, 4096), "{t:?}");
        let mut at = 0u32;
        for l in 0..u32::from(t.levels) {
            let (w, h) = level_size(t, l);
            let lv = lay.level[l as usize];
            let pitch = align(w, 64) * 4;
            let layer_stride = pitch * align(h, 64);
            assert_eq!(
                (lv.off, lv.width, lv.height, lv.padded_width, lv.padded_height),
                (at, w, h, align(w, 64), align(h, 64)),
                "{t:?} level {l}"
            );
            assert_eq!((lv.pitch, lv.layer_stride, lv.layers), (pitch, layer_stride, t.layers), "{t:?} level {l}");
            assert_eq!(lv.size, t.layers * layer_stride, "{t:?} level {l}");
            at += align(t.layers * layer_stride, 64);
        }
        assert_eq!(lay.bytes, at, "{t:?}");
        /* the hook gives the same places (asked only while owned storage
         * is on and the Vivante table is installed) */
        let hook = with_vivante_table(|| hook_layout(t.type_, GLES_TEXFMT_D24S8, t.w, t.h, t.layers, t.levels))
            .expect("the hook lays a depth texture out");
        assert_eq!((hook.bytes, hook.align, hook.levels), (lay.bytes, 4096, t.levels), "{t:?}");
        for l in 0..usize::from(t.levels) {
            let lv = lay.level[l];
            assert_eq!(
                (hook.level[l].off, hook.level[l].pitch, hook.level[l].layer_stride),
                (lv.off, lv.pitch, lv.layer_stride),
                "{t:?} level {l}"
            );
        }
    }
    /* no 3D depth texture */
    assert!(owned::layout_of(GLES_TEXTYPE_3D, GLES_TEXFMT_D24S8, 8, 8, 4, 1).is_none());
    assert!(owned::depth_layout(Kind::Tex3D, 8, 8, 4, 1).is_none());
}

#[test]
fn owned_colour_layouts_keep_their_tiled_padding() {
    for (type_, kind, layers) in [
        (GLES_TEXTYPE_2D, Kind::Tex2D, 1),
        (GLES_TEXTYPE_CUBE, Kind::Cube, 6),
        (GLES_TEXTYPE_2D_ARRAY, Kind::Array2D, 3),
    ] {
        for fmt in [GLES_TEXFMT_RGBA8, GLES_TEXFMT_R32F] {
            let l = owned::layout_of(type_, fmt, 70, 33, layers, 3).expect("a colour layout");
            assert!(!l.is_super_tiled());
            assert_eq!(l, owned::owned_layout(kind, 4, 70, 33, layers, 3, owned::PAD_X).unwrap());
            assert_eq!((l.pad_x, l.level[0].padded_width, l.level[0].padded_height), (16, 80, 36));
        }
    }
}

#[test]
fn chosen_texels_sit_where_the_super_tiled_formula_says() {
    for t in &CASES {
        let lay = layout(t);
        let mut mem = vec![0u8; lay.bytes as usize];
        let b = bind(t, &mut mem);
        for l in 0..u32::from(t.levels) {
            let (w, h) = level_size(t, l);
            let lv = lay.level[l as usize];
            let picks = [(0, 0), (w - 1, h - 1), (w / 2, h / 3), (w.min(64) - 1, 0), (0, h.min(65) - 1), (w - 1, 0)];
            for layer in [0, t.layers - 1] {
                for (x, y) in picks {
                    /* depth 0.25 (0x400000), stencil 0xa5, all into one word */
                    let texel = [&0.25f32.to_le_bytes()[..], &0xa5u32.to_le_bytes()[..]].concat();
                    write(&b, &rect(l, layer, x, y, 1, 1, TexelAspect::Both), &texel);
                    let at = (lv.off + layer * lv.layer_stride) as usize + super_tiled_byte(x, y, lv.pitch);
                    let want = mesa_z24(0.25) << 8 | 0xa5;
                    assert_eq!(word_at(&mem, at), want, "{t:?} level {l} layer {layer} texel ({x}, {y})");
                    let nonzero = want.to_le_bytes().iter().filter(|v| **v != 0).count();
                    assert_eq!(mem.iter().filter(|v| **v != 0).count(), nonzero, "{t:?}: one word written");
                    mem[at..at + 4].fill(0);
                }
            }
        }
        /* a texel of the second super-tile column and row, where there is one */
        if t.w > 64 && t.h > 64 {
            let (x, y) = (64 + 5, 64 + 3);
            write(&b, &rect(0, 0, x, y, 1, 1, TexelAspect::Stencil), &[0x5a]);
            let pitch = align(t.w, 64) * 4;
            let at = pitch as usize * 64 + 64 * 64 * 4 + super_tiled_byte(5, 3, pitch);
            assert_eq!(word_at(&mem, at), 0x5a, "{t:?}");
        }
    }
}

#[test]
fn every_level_and_layer_round_trips_in_each_aspect() {
    for t in &CASES {
        let lay = layout(t);
        let mut mem = vec![0u8; lay.bytes as usize];
        let b = bind(t, &mut mem);
        for l in 0..u32::from(t.levels) {
            let (w, h) = level_size(t, l);
            for layer in 0..t.layers {
                write(&b, &rect(l, layer, 0, 0, w, h, TexelAspect::Both), &both_texels(l, layer, (0, 0, w, h)));
            }
        }
        for l in 0..u32::from(t.levels) {
            let (w, h) = level_size(t, l);
            for layer in 0..t.layers {
                for aspect in [TexelAspect::Depth, TexelAspect::Stencil, TexelAspect::Both] {
                    let tb = owned::depth_texel_bytes(aspect) as usize;
                    let (got, pitch) = read(&b, &rect(l, layer, 0, 0, w, h, aspect), 5);
                    for y in 0..h {
                        let row = &got[y as usize * pitch..][..pitch];
                        for x in 0..w {
                            let px = &row[x as usize * tb..][..tb];
                            let z = mesa_z32(mesa_z24(depth_of(l, layer, x, y)));
                            let s = stencil_of(l, layer, x, y);
                            let what = format!("{t:?} {aspect:?} level {l} layer {layer} ({x}, {y})");
                            match aspect {
                                TexelAspect::Depth => assert_eq!(px, z.to_le_bytes(), "{what}"),
                                TexelAspect::Stencil => assert_eq!(px, [s], "{what}"),
                                TexelAspect::Both => {
                                    assert_eq!(&px[..4], z.to_le_bytes(), "{what}");
                                    assert_eq!(&px[4..], u32::from(s).to_le_bytes(), "{what}");
                                }
                            }
                        }
                        assert!(
                            row[w as usize * tb..].iter().all(|v| *v == 0xee),
                            "{t:?} level {l} row {y}: past the row"
                        );
                    }
                }
            }
        }
        /* and a depth that went in R32F comes back as the same R32F once it
         * is a Z24 value */
        let r = rect(0, t.layers - 1, 0, 0, 1, 1, TexelAspect::Depth);
        let z = mesa_z32(0x12_3456);
        write(&b, &r, &z.to_le_bytes());
        assert_eq!(read(&b, &r, 0).0, z.to_le_bytes(), "{t:?}");
    }
}

#[test]
fn a_depth_write_keeps_the_stencil_and_a_stencil_write_keeps_the_depth() {
    for t in &CASES {
        let lay = layout(t);
        let mut mem = vec![0u8; lay.bytes as usize];
        let b = bind(t, &mut mem);
        let l = u32::from(t.levels) - 1;
        let (w, h) = level_size(t, l);
        let layer = t.layers / 2;
        write(&b, &rect(l, layer, 0, 0, w, h, TexelAspect::Both), &both_texels(l, layer, (0, 0, w, h)));
        /* depth 0.75 over the whole level */
        let depths: Vec<u8> = (0..w * h).flat_map(|_| 0.75f32.to_le_bytes()).collect();
        write(&b, &rect(l, layer, 0, 0, w, h, TexelAspect::Depth), &depths);
        let (got, pitch) = read(&b, &rect(l, layer, 0, 0, w, h, TexelAspect::Both), 0);
        for y in 0..h {
            for x in 0..w {
                let px = &got[y as usize * pitch + x as usize * 8..][..8];
                assert_eq!(&px[..4], mesa_z32(mesa_z24(0.75)).to_le_bytes(), "{t:?} ({x}, {y}) depth");
                assert_eq!(
                    &px[4..],
                    u32::from(stencil_of(l, layer, x, y)).to_le_bytes(),
                    "{t:?} ({x}, {y}) stencil kept"
                );
            }
        }
        /* stencil 0x3c over the whole level */
        write(&b, &rect(l, layer, 0, 0, w, h, TexelAspect::Stencil), &vec![0x3c; (w * h) as usize]);
        let (got, _) = read(&b, &rect(l, layer, 0, 0, w, h, TexelAspect::Both), 0);
        for px in got.chunks(8) {
            assert_eq!(&px[..4], mesa_z32(mesa_z24(0.75)).to_le_bytes(), "{t:?}: depth kept");
            assert_eq!(&px[4..], 0x3cu32.to_le_bytes(), "{t:?}: the new stencil");
        }
    }
}

#[test]
fn depth_is_packed_as_mesa_packs_z24() {
    let t = CASES[3];
    let lay = layout(&t);
    let mut mem = vec![0u8; lay.bytes as usize];
    let b = bind(&t, &mut mem);
    for (z, want) in [
        (0.0f32, 0u32),
        (1.0, 0xff_ffff),
        (0.5, 0x80_0000),  /* 8388607.5, rounded */
        (0.25, 0x40_0000), /* 4194303.75, rounded */
        (1.0e-7, 2),       /* 1.677..., rounded */
        (-0.5, 0),         /* clamped */
        (2.0, 0xff_ffff),  /* clamped */
        (f32::NAN, 0),     /* GL's NaN depth reads 0 here */
        (f32::INFINITY, 0xff_ffff),
    ] {
        write(&b, &rect(0, 0, 0, 0, 1, 1, TexelAspect::Depth), &z.to_le_bytes());
        assert_eq!(word_at(&mem, 0) >> 8, want, "depth {z}");
        assert_eq!(owned::z24_of(z), want, "z24_of({z})");
        assert_eq!(owned::z32_of(want), mesa_z32(want), "z32_of({want:#x})");
    }
}

#[test]
fn a_write_changes_only_bytes_inside_its_touched_range() {
    let t = CASES[2];
    let lay = layout(&t);
    for (l, layer, (x, y, w, h)) in
        [(0u32, 1u32, (3u32, 60u32, 66u32, 9u32)), (0, 2, (65, 2, 3, 3)), (1, 0, (0, 0, 35, 64))]
    {
        let mut mem = vec![0u8; lay.bytes as usize];
        let b = bind(&t, &mut mem);
        /* depth 0.5 and stencil 0xff: every word written is not zero */
        let texels: Vec<u8> = (0..w * h).flat_map(|_| [&0.5f32.to_le_bytes()[..], &[0xff, 0, 0, 0]].concat()).collect();
        write(&b, &rect(l, layer, x, y, w, h, TexelAspect::Both), &texels);
        let (at, n) = owned::touched(&lay, l as u8, x, y, w, h);
        let start = lay.layer_offset(l as u8, layer) + at;
        let changed: Vec<usize> = mem.iter().enumerate().filter(|(_, v)| **v != 0).map(|(i, _)| i).collect();
        assert!(!changed.is_empty());
        assert!(
            changed.iter().all(|i| (start..start + n).contains(i)),
            "level {l} layer {layer} rect {w}x{h}+{x}+{y}: a byte outside {start}..{}",
            start + n
        );
    }
}
