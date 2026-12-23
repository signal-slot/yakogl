// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000: the texture descriptor words of an owned (tiled-only) binding
//! (`src/vivante/owned_desc.rs`, issue #24, docs/notes/gc-tiled-storage.md
//! section 2 row 19).
//!
//! The expected words are written out as numbers, worked by hand from Mesa
//! 26.2.1's `etna_texture_desc_fill` (etnaviv_texture_desc.c:139-215) over
//! `setup_miptree`'s layout (etnaviv_resource.c:311-345) with 16x4 padding:
//! LINEAR_STRIDE `levels[0].stride`, SLICE `levels[0].layer_stride`, SIZE,
//! LOG_SIZE_EXT, VOLUME and 3D_CONFIG of the base level (`first_level`; a 2D
//! array's depth its `array_size`), BASELOD(first) | MAXLOD(last), and each
//! level at `bo + levels[l].offset`; the 128-bit companion's addresses moved
//! by `etna_resource_level_second_plane_offset` (:404-415). The log2 words
//! are `(int)(log2f(v) * 256)`.
//!
//! No golden stream under tools/vivante/testdata holds these shapes: its
//! committed descriptors are one single-level 2D texture each
//! (depth-view.golden, a super-tiled depth view), so nothing here is
//! compared against a capture. A mipmapped 2D chain is also checked against
//! `tex_layout::tiled_chain`, the W11 words the GPU mip chain samples with.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-vivante"))]

use yakogl::backend::{
    GlesTextureBind, GLES_TEXFMT_ETC2_RGB, GLES_TEXFMT_RGBA16F, GLES_TEXFMT_RGBA32F, GLES_TEXFMT_RGBA8,
    GLES_TEXTYPE_2D, GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_3D, GLES_TEXTYPE_CUBE,
};
use yakogl::vivante::owned::{owned_layout, Kind, Layout};
use yakogl::vivante::owned_desc::{kind_of, owned_descriptor, DescWords, OwnedDesc};
use yakogl::vivante::regs::*;
use yakogl::vivante::tex_layout;
use yakogl::vivante::texture::SEAMLESS_CUBE_MAP;

const BASE: u64 = 0x1000_0000;

fn bind(type_: u8, format: u8, base_level: u8, mip_levels: u8) -> GlesTextureBind {
    GlesTextureBind { type_, format, base_level, mip_levels, ..Default::default() }
}

fn w(d: &DescWords, reg: u32) -> u32 {
    d[reg as usize / 4]
}

fn lod(d: &DescWords, l: u32) -> u32 {
    d[texdesc_lod_addr(l) as usize / 4]
}

/// The words every case checks, by name, so a failure says which one.
struct Want {
    config0: u32,
    config1: u32,
    config2: u32,
    linear_stride: u32,
    size: u32,
    log_size: u32,
    baselod: u32,
    volume: u32,
    slice: u32,
    depth: u32,
    lods: &'static [u32],
}

fn check(name: &str, d: &DescWords, want: &Want) {
    let got = [
        ("CONFIG0", w(d, GC_TEXDESC_CONFIG0), want.config0),
        ("CONFIG1", w(d, GC_TEXDESC_CONFIG1), want.config1),
        ("CONFIG2", w(d, GC_TEXDESC_CONFIG2), want.config2),
        ("LINEAR_STRIDE", w(d, GC_TEXDESC_LINEAR_STRIDE), want.linear_stride),
        ("SIZE", w(d, GC_TEXDESC_SIZE), want.size),
        ("LOG_SIZE_EXT", w(d, GC_TEXDESC_LOG_SIZE_EXT), want.log_size),
        ("BASELOD", w(d, GC_TEXDESC_BASELOD), want.baselod),
        ("VOLUME", w(d, GC_TEXDESC_VOLUME), want.volume),
        ("SLICE", w(d, GC_TEXDESC_SLICE), want.slice),
        ("3D_CONFIG", w(d, GC_TEXDESC_3D_CONFIG), want.depth),
    ];
    for (reg, g, e) in got {
        assert_eq!(g, e, "{name}: {reg} 0x{g:08x}, want 0x{e:08x}");
    }
    for (l, off) in want.lods.iter().enumerate() {
        assert_eq!(lod(d, l as u32), BASE as u32 + off, "{name}: LOD_ADDR[{l}]");
    }
    /* the slots past the layout's levels, and every word no case names, stay 0 */
    for l in want.lods.len() as u32..16 {
        assert_eq!(lod(d, l), 0, "{name}: LOD_ADDR[{l}] past the chain");
    }
    let named = [
        GC_TEXDESC_CONFIG0,
        GC_TEXDESC_CONFIG1,
        GC_TEXDESC_CONFIG2,
        GC_TEXDESC_LINEAR_STRIDE,
        GC_TEXDESC_SIZE,
        GC_TEXDESC_LOG_SIZE_EXT,
        GC_TEXDESC_BASELOD,
        GC_TEXDESC_VOLUME,
        GC_TEXDESC_SLICE,
        GC_TEXDESC_3D_CONFIG,
    ];
    for (i, word) in d.iter().enumerate().skip(16) {
        if !named.contains(&(i as u32 * 4)) {
            assert_eq!(*word, 0, "{name}: word +0x{:02x} is not one the descriptor sets", i * 4);
        }
    }
}

fn desc(layout: &Layout, t: &GlesTextureBind) -> OwnedDesc {
    owned_descriptor(layout, t, BASE).expect("an owned descriptor")
}

/* CONFIG1's swizzle R,G,B,A (0x00321000), HALIGN SIXTEEN (1 << 26) */
const SWZ: u32 = 0x0032_1000;
const H16: u32 = 0x0400_0000;
const ARRAY: u32 = 0x0100_0000;
const fn seamless() -> u32 {
    if SEAMLESS_CUBE_MAP {
        0x0200_0000
    } else {
        0
    }
}

/// A 20x20 RGBA8 cube, five levels (20, 10, 5, 2, 1): level l is six faces
/// of `align(w_l, 16) x align(h_l, 4)` texels, levels on 64 bytes.
#[test]
fn npot_cube_mipmapped() {
    let l = owned_layout(Kind::Cube, 4, 20, 20, 6, 5, 16).unwrap();
    let d = desc(&l, &bind(GLES_TEXTYPE_CUBE, GLES_TEXFMT_RGBA8, 0, 5));
    let want = Want {
        /* TYPE CUBE_MAP 5, FORMAT A8B8G8R8 9, ADDRESSING TILED 0 */
        config0: 0x0001_2005,
        config1: SWZ | H16 | seamless(),
        config2: 0x0003_0000,
        /* 32 texels * 4 */
        linear_stride: 0x80,
        size: 0x0014_0014,
        log_size: 0x0452_0452,
        baselod: 0x400,
        volume: 0,
        /* 128 * 20 */
        slice: 0xa00,
        depth: 1,
        /* 6 * 2560, + 6 * 768, + 6 * 512, + 6 * 256 */
        lods: &[0, 0x3c00, 0x4e00, 0x5a00, 0x6000],
    };
    check("cube", &d.words, &want);
    assert_eq!(d.companion, None);

    /* GL_TEXTURE_BASE_LEVEL 2: SIZE and LOG_SIZE the 5x5 level's, the level
     * addresses still level 0's chain */
    let d = desc(&l, &bind(GLES_TEXTYPE_CUBE, GLES_TEXFMT_RGBA8, 2, 5));
    check("cube base 2", &d.words, &Want { size: 0x0005_0005, log_size: 0x0252_0252, baselod: 0x402, ..want });
    /* a binding handing over three levels: MAXLOD 2 */
    let d = desc(&l, &bind(GLES_TEXTYPE_CUBE, GLES_TEXFMT_RGBA8, 0, 3));
    check("cube three levels", &d.words, &Want { baselod: 0x200, ..want });
}

/// A 30x18 RGBA8 2D array of 7 layers, three levels: every level holds the
/// seven layers; VOLUME and 3D_CONFIG are the layer count at every level.
#[test]
fn array_2d() {
    let l = owned_layout(Kind::Array2D, 4, 30, 18, 7, 3, 16).unwrap();
    let d = desc(&l, &bind(GLES_TEXTYPE_2D_ARRAY, GLES_TEXFMT_RGBA8, 0, 3));
    let want = Want {
        /* TYPE 3D (Mesa's translate_texture_target for an array), TEXTURE_ARRAY */
        config0: 0x0001_2003,
        config1: SWZ | H16 | ARRAY,
        config2: 0x0003_0000,
        linear_stride: 0x80,
        size: 0x0012_001e,
        log_size: 0x042b_04e8,
        baselod: 0x200,
        volume: 0x2ce,
        /* 128 * 20 */
        slice: 0xa00,
        depth: 7,
        /* 7 * 2560 = 17920, + 7 * 768 = 23296 */
        lods: &[0, 0x4600, 0x5b00],
    };
    check("2d array", &d.words, &want);
    /* the base level does not halve an array's layers */
    let d = desc(&l, &bind(GLES_TEXTYPE_2D_ARRAY, GLES_TEXFMT_RGBA8, 1, 3));
    check("2d array base 1", &d.words, &Want { size: 0x0009_000f, log_size: 0x032b_03e8, baselod: 0x201, ..want });
}

/// A 12x10x5 RGBA8 3D texture, four levels: level l holds `max(5 >> l, 1)`
/// slices and the next level starts `align(layer_stride, 64) * slices` on.
#[test]
fn volume_depth_halving() {
    let l = owned_layout(Kind::Tex3D, 4, 12, 10, 5, 4, 16).unwrap();
    let d = desc(&l, &bind(GLES_TEXTYPE_3D, GLES_TEXFMT_RGBA8, 0, 4));
    let want = Want {
        config0: 0x0001_2003,
        config1: SWZ | H16,
        config2: 0x0003_0000,
        /* 16 * 4 */
        linear_stride: 0x40,
        size: 0x000a_000c,
        log_size: 0x0352_0395,
        baselod: 0x300,
        volume: 0x252,
        /* 64 * 12 */
        slice: 0x300,
        depth: 5,
        /* 768 * 5 = 3840, + 512 * 2 = 4864, + 256 = 5120 */
        lods: &[0, 0xf00, 0x1300, 0x1400],
    };
    check("3d", &d.words, &want);
    /* base level 1: 6x5, two slices */
    let d = desc(&l, &bind(GLES_TEXTYPE_3D, GLES_TEXFMT_RGBA8, 1, 4));
    check(
        "3d base 1",
        &d.words,
        &Want { size: 0x0005_0006, log_size: 0x0252_0295, baselod: 0x301, volume: 0x100, depth: 2, ..want },
    );

    /* 4x4 padding (the HALIGN FOUR fallback): 12 texels a row, 48 bytes */
    let l = owned_layout(Kind::Tex3D, 4, 12, 10, 5, 4, 4).unwrap();
    let d = desc(&l, &bind(GLES_TEXTYPE_3D, GLES_TEXFMT_RGBA8, 0, 4));
    /* level 0: 48 * 12 = 576 a slice, 5 slices; level 1: 8 * 4 * 8 = 256 a
     * slice, 2; level 2: 4 * 4 * 4 = 64 */
    check(
        "3d halign four",
        &d.words,
        &Want { config1: SWZ, linear_stride: 0x30, slice: 0x240, lods: &[0, 0xb40, 0xd40, 0xd80], ..want },
    );
}

/// A 20x12 RGBA16F 2D texture, three levels of 8-byte texels.
#[test]
fn rgba16f() {
    let l = owned_layout(Kind::Tex2D, 8, 20, 12, 1, 3, 16).unwrap();
    let d = desc(&l, &bind(GLES_TEXTYPE_2D, GLES_TEXFMT_RGBA16F, 0, 3));
    let want = Want {
        /* TYPE 2D, FORMAT 0 (an EXT format, Mesa's COND(!ext, ...)) */
        config0: 0x0000_0002,
        /* FORMAT_EXT A16B16G16R16F 9 */
        config1: SWZ | H16 | 0x09,
        config2: 0x0003_0000,
        /* 32 * 8 */
        linear_stride: 0x100,
        size: 0x000c_0014,
        log_size: 0x0395_0452,
        baselod: 0x200,
        volume: 0,
        /* 256 * 12 */
        slice: 0xc00,
        depth: 1,
        /* 3072, + 16 * 8 * 8 = 1024 */
        lods: &[0, 0xc00, 0x1000],
    };
    check("rgba16f", &d.words, &want);
    assert_eq!(d.companion, None);
    /* a wide texture's base is a page: 64 bytes off one is refused */
    assert_eq!(owned_descriptor(&l, &bind(GLES_TEXTYPE_2D, GLES_TEXFMT_RGBA16F, 0, 3), BASE + 64), None);
}

/// An 8x8 RGBA32F 2D texture, four levels: two G32R32 planes, the companion
/// descriptor the same words with each level's address moved to its second
/// plane.
#[test]
fn rgba32f_planes() {
    let l = owned_layout(Kind::Tex2D, 16, 8, 8, 1, 4, 16).unwrap();
    let d = desc(&l, &bind(GLES_TEXTYPE_2D, GLES_TEXFMT_RGBA32F, 0, 4));
    let want = Want {
        config0: 0x0000_0002,
        /* FORMAT_EXT G32R32F 0xb, both planes */
        config1: SWZ | H16 | 0x0b,
        config2: 0x0003_0000,
        /* a plane's 16 texels * 8 */
        linear_stride: 0x80,
        size: 0x0008_0008,
        log_size: 0x0300_0300,
        baselod: 0x300,
        volume: 0,
        /* 128 * 8 */
        slice: 0x400,
        depth: 1,
        /* level 0: two planes of 1024; levels 1-3: two of 512 */
        lods: &[0, 0x800, 0xc00, 0x1000],
    };
    check("rgba32f", &d.words, &want);
    let c = d.companion.expect("a 128-bit binding has a companion");
    check("rgba32f companion", &c, &Want { lods: &[0x400, 0xa00, 0xe00, 0x1200], ..want });

    /* a 128-bit 2D array: the second plane follows all three layers' first */
    let l = owned_layout(Kind::Array2D, 16, 8, 8, 3, 2, 16).unwrap();
    let d = desc(&l, &bind(GLES_TEXTYPE_2D_ARRAY, GLES_TEXFMT_RGBA32F, 0, 2));
    let c = d.companion.unwrap();
    /* level 0: 3 * 1024 a plane, 6144 the level; level 1: 3 * 512 */
    assert_eq!([lod(&d.words, 0), lod(&d.words, 1)], [BASE as u32, BASE as u32 + 0x1800]);
    assert_eq!([lod(&c, 0), lod(&c, 1)], [BASE as u32 + 0xc00, BASE as u32 + 0x1800 + 0x600]);
    for reg in [GC_TEXDESC_CONFIG0, GC_TEXDESC_CONFIG1, GC_TEXDESC_SLICE, GC_TEXDESC_3D_CONFIG] {
        assert_eq!(w(&c, reg), w(&d.words, reg), "companion word 0x{reg:02x}");
    }
}

/// The level placement, stride, slice and HALIGN of a mipmapped RGBA8 2D
/// texture are those of `tex_layout::tiled_chain` (TILED, `rs_align`), which
/// the GPU mip chain's descriptor already uses.
#[test]
fn chain_2d_matches_tex_layout() {
    for (w0, h0, levels) in [(64, 64, 7), (100, 30, 7), (17, 5, 5), (1, 1, 1)] {
        let l = owned_layout(Kind::Tex2D, 4, w0, h0, 1, levels, 16).unwrap();
        let d = desc(&l, &bind(GLES_TEXTYPE_2D, GLES_TEXFMT_RGBA8, 0, levels));
        let c = tex_layout::tiled_chain(&tex_layout::Input {
            width: w0,
            height: h0,
            levels: levels as u32,
            bpp: 4,
            layout: tex_layout::Layout::Tiled,
            ts: tex_layout::Ts::None,
            rs_align: true,
            stride_texels: 0,
            base: BASE,
        })
        .unwrap();
        let name = format!("{w0}x{h0}");
        assert_eq!(w(&d.words, GC_TEXDESC_LINEAR_STRIDE), c.words.linear_stride, "{name}");
        assert_eq!(w(&d.words, GC_TEXDESC_SLICE), c.words.slice, "{name}");
        assert_eq!(w(&d.words, GC_TEXDESC_CONFIG1) & (0x7 << 26), c.words.config1_halign, "{name}");
        assert_eq!(w(&d.words, GC_TEXDESC_CONFIG0) & (0x3 << 20), c.words.config0_addressing, "{name}");
        for lv in 0..levels as u32 {
            assert_eq!(lod(&d.words, lv) as u64, BASE + c.level[lv as usize].offset, "{name} level {lv}");
        }
    }
}

/// What the function refuses: a binding and a layout of two textures, a
/// block format, a base off the layout's alignment or storage past 4 GiB,
/// and a base level the layout does not hold.
#[test]
fn refusals() {
    let cube = owned_layout(Kind::Cube, 4, 8, 8, 6, 4, 16).unwrap();
    let ok = bind(GLES_TEXTYPE_CUBE, GLES_TEXFMT_RGBA8, 0, 4);
    assert!(owned_descriptor(&cube, &ok, BASE).is_some());
    assert_eq!(owned_descriptor(&cube, &bind(GLES_TEXTYPE_2D, GLES_TEXFMT_RGBA8, 0, 4), BASE), None);
    assert_eq!(owned_descriptor(&cube, &bind(GLES_TEXTYPE_CUBE, GLES_TEXFMT_RGBA16F, 0, 4), BASE), None);
    assert_eq!(owned_descriptor(&cube, &bind(GLES_TEXTYPE_CUBE, GLES_TEXFMT_ETC2_RGB, 0, 4), BASE), None);
    assert_eq!(owned_descriptor(&cube, &ok, BASE + 32), None);
    assert_eq!(owned_descriptor(&cube, &ok, (1 << 32) - 64), None);
    assert!(owned_descriptor(&cube, &ok, (1 << 32) - u64::from(cube.bytes)).is_some());
    assert_eq!(owned_descriptor(&cube, &bind(GLES_TEXTYPE_CUBE, GLES_TEXFMT_RGBA8, 4, 4), BASE), None);
    assert_eq!(kind_of(GLES_TEXTYPE_3D), Some(Kind::Tex3D));
    assert_eq!(kind_of(yakogl::backend::GLES_TEXTYPE_3D_TWIDDLED), None);
}
