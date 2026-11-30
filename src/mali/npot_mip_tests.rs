// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! D-NPOTMIP, the Mali half (plan #367, issues #32 and #20;
//! docs/notes/mali-npot-mip.md): the descriptor [`texture_of`] builds for
//! the mip chain of a single non-power-of-two 2D image, and what it still
//! refuses.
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

/// Stacked layers are not walked by the floor rule here (the GL core keeps
/// one level for them on this backend): an NPOT 2D array's or cube map's
/// chain is refused by name, a power-of-two array's is not.
#[test]
fn an_npot_stack_s_chain_is_refused_by_name() {
    let refused = |t: &backend::GlesTextureBind| match describe(t) {
        Err(FrameError::NotBuilt(why)) => why,
        Err(e) => panic!("another refusal: {e:?}"),
        Ok(_) => panic!("described"),
    };
    let mut array = chain(24, 80, 2);
    (array.type_, array.layers) = (backend::GLES_TEXTYPE_2D_ARRAY, 2);
    assert_eq!(refused(&array), NOT_BUILT_TEXTURE_NPOT_CHAIN);
    let mut cube = chain(24, 6 * 24, 2);
    (cube.type_, cube.layers) = (backend::GLES_TEXTYPE_CUBE, 6);
    assert_eq!(refused(&cube), NOT_BUILT_TEXTURE_NPOT_CHAIN);
    let mut pot = chain(16, 32, 2);
    (pot.type_, pot.layers) = (backend::GLES_TEXTYPE_2D_ARRAY, 2);
    assert!(describe(&pot).is_ok(), "a power-of-two array chain");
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
