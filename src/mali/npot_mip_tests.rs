// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! D-NPOTMIP, the Mali half (plan #367, issues #32 and #20;
//! docs/notes/mali-npot-mip.md): the descriptor [`texture_of`] builds for
//! the mip chain of a non-power-of-two image, a single 2D one and stacked
//! faces or layers, and the view of it (GL_TEXTURE_BASE_LEVEL, the LOD
//! clamps, GL_TEXTURE_SWIZZLE_*).
//!
//! The binding is the one the GL core hands this backend, which lays such
//! a chain out (`npot_mip_chains` in src/gl/texture.rs;
//! `tests/mali_npot_mip.rs` drives it through the GL API): level l is `max(w >> l, 1)` x `max(h >> l, 1)`, every
//! level on level 0's row pitch, each starting on the next
//! [`MIP_LEVEL_ALIGN`] bytes after the one before (`chain_layout_npot` with
//! `lvl_align` 64). The expected offsets are computed here from that rule,
//! not from [`level_at`].
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --lib mali::backend::npot_mip_tests
//! ```

use super::*;
use crate::mali::genxml::v10::MipmapMode;

const BASE: u64 = 0x10_0000;

/// A trilinear RGBA8 2D binding of `w` x `h` with `levels` levels in place,
/// its rows on the 64-byte pitch the GL core gives this backend.
fn chain(w: u32, h: u32, levels: u8) -> backend::GlesTextureBind {
    backend::GlesTextureBind {
        format: backend::GLES_TEXFMT_RGBA8,
        type_: backend::GLES_TEXTYPE_2D,
        layers: 1,
        base_gpu: BASE,
        width: w,
        height: h,
        stride_texels: w.next_multiple_of(16),
        bytes: w.next_multiple_of(16) * 4 * h,
        linear_filter: 1,
        min_linear: 1,
        mip_filter: 2,
        mip_levels: levels,
        ..backend::GlesTextureBind::ZERO
    }
}

fn describe(t: &backend::GlesTextureBind) -> Result<frame::SampledTexture, FrameError> {
    let mut data_m = vec![0u8; 0x1000];
    let mut data = Pool::new("data", 0x20_0000, &mut data_m).unwrap();
    texture_of(Some(t), &mut data)
}

/// The chain's levels by the floor rule: each in place, at level 0's pitch,
/// on the next 64 bytes after the rows of the one before.
fn check_in_place(t: &backend::GlesTextureBind) {
    let (w, h, levels) = (t.width, t.height, u32::from(t.mip_levels));
    let tex = describe(t).unwrap_or_else(|e| panic!("{w}x{h}: {e:?}"));
    assert_eq!((tex.width, tex.height, tex.levels, tex.faces), (w, h, levels, 1));
    assert_eq!(tex.mipmap, MipmapMode::TRILINEAR);
    let pitch = t.stride_texels * 4;
    assert_eq!(pitch % 64, 0, "the GL core's pitch for this backend");
    let mut at = 0u64;
    for l in 0..levels as usize {
        assert_eq!(tex.level[l].gpu, BASE + at, "{w}x{h} level {l}: in place");
        assert_eq!(tex.level[l].row_stride, pitch, "{w}x{h} level {l}: level 0's pitch");
        let rows = u64::from((h >> l).max(1));
        at = (at + rows * u64::from(pitch)).next_multiple_of(64);
    }
}

/// glmark2 refract's colour texture at the 800x600 canvas: 1600x1200,
/// 11 levels (1600, 800, 400, 200, 100, 50, 25, 12, 6, 3, 1 wide), as
/// panfrost samples it.
#[test]
fn refracts_npot_chain_is_described_in_place() {
    check_in_place(&chain(1600, 1200, 11));
}

/// A chain whose width reaches 1 before its height, and one whose height
/// does: both run to 1x1.
#[test]
fn a_tall_and_a_wide_npot_chain_run_to_1x1() {
    check_in_place(&chain(24, 40, 6));
    check_in_place(&chain(40, 24, 6));
    check_in_place(&chain(3, 5, 3));
}

/// The control: a power-of-two chain describes the same way.
#[test]
fn a_pot_chain_describes_the_same_way() {
    check_in_place(&chain(1024, 512, 11));
}

/// The chain of an NPOT 2D array and cube map: each level's layers stacked on
/// level 0's pitch, a level's side its floor (ES 3.0.6 3.8.10.4), the next
/// level on the next 64 bytes.
#[test]
fn an_npot_stack_s_chain_is_described_in_place() {
    for (type_, layers, w, h, levels) in [
        (backend::GLES_TEXTYPE_2D_ARRAY, 5u32, 57u32, 44u32, 6u8),
        (backend::GLES_TEXTYPE_2D_ARRAY, 2, 24, 40, 6),
        (backend::GLES_TEXTYPE_CUBE, 6, 57, 57, 6),
        (backend::GLES_TEXTYPE_2D_ARRAY, 2, 16, 16, 5),
    ] {
        let mut t = chain(w, layers * h, levels);
        (t.type_, t.layers) = (type_, layers as u16);
        let tex = describe(&t).unwrap_or_else(|e| panic!("{w}x{h}x{layers}: {e:?}"));
        assert_eq!((tex.width, tex.height, tex.levels, tex.faces), (w, h, u32::from(levels), layers));
        let pitch = t.stride_texels * 4;
        let mut at = 0u64;
        for l in 0..levels as usize {
            let rows = u64::from((h >> l).max(1));
            for face in 0..layers {
                let want = BASE + at + u64::from(face) * rows * u64::from(pitch);
                assert_eq!(tex.face_gpu(face, l as u32), want, "{w}x{h} level {l} layer {face}");
            }
            assert_eq!(tex.level[l].row_stride, pitch);
            at = (at + u64::from(layers) * rows * u64::from(pitch)).next_multiple_of(64);
        }
    }
}

/// GL_TEXTURE_BASE_LEVEL: the texture described is the chain from that level
/// on, its size level 0's halved that often, and the LOD clamps go to the
/// sampler as the state has them, clamped to its 5.8 fields.
#[test]
fn the_base_level_is_the_described_texture_s_first() {
    let whole = describe(&chain(57, 44, 6)).unwrap();
    let mut t = chain(57, 44, 6);
    t.base_level = 2;
    t.set_lod_range(0.5, 1.25);
    let tex = describe(&t).unwrap();
    assert_eq!((tex.width, tex.height, tex.levels), (14, 11, 4));
    for l in 0..4 {
        assert_eq!(tex.level[l], whole.level[l + 2]);
    }
    assert_eq!(tex.sampler_lods(), (0.5, 1.25));
    assert_eq!(whole.sampler_lods(), (0.0, 8191.0 / 256.0), "GL's default range, -1000 to 1000");
}

/// GL_TEXTURE_SWIZZLE_* over the view's own: a texture without alpha
/// (RGB1) read as (A, B, 0, R) is (1, B, 0, R).
#[test]
fn the_gl_swizzle_composes_with_the_view_s() {
    let mut t = chain(16, 16, 1);
    t.no_alpha = 1;
    t.swizzle = [
        backend::GLES_SWIZZLE_ALPHA,
        backend::GLES_SWIZZLE_BLUE,
        backend::GLES_SWIZZLE_ZERO,
        backend::GLES_SWIZZLE_RED,
    ];
    assert_eq!(describe(&t).unwrap().swizzle, frame::swizzle4(5, 2, 4, 0));
    t.swizzle = backend::GlesTextureBind::ZERO.swizzle;
    assert_eq!(describe(&t).unwrap().swizzle, frame::SWIZZLE_RGB1);
}

/// One level of an NPOT image was built before and still is.
#[test]
fn one_level_of_an_npot_image_is_unchanged() {
    let mut t = chain(1600, 1200, 1);
    t.mip_filter = 0;
    let tex = describe(&t).unwrap();
    assert_eq!((tex.levels, tex.mipmap), (1, MipmapMode::NONE));
    assert_eq!((tex.level[0].gpu, tex.level[0].row_stride), (BASE, 6400));
}
