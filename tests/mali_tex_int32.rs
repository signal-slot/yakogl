// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! RGBA32I and RGBA32UI textures on the Mali (gl_test 228
//! negapi_readpix_fmt's two integer steps, issue #4496): the back end lists
//! both classes as sampled, so the GL core stores glTexImage2D(GL_RGBA32I /
//! GL_RGBA32UI) natively instead of answering GL_INVALID_OPERATION, and a
//! binding of either is described as Mesa 26.2.1 panfrost describes a
//! sampler view of R32G32B32A32_SINT / _UINT on v10:
//!
//! - texture descriptor (`pan_sampled_texture_emit`,
//!   src/panfrost/lib/pan_texture.c:1272-1325; v10.xml:1327-1345): type
//!   Texture (2), dimension 2D (2), format `MALI_PACK_FMT(RGBA32I, RGBA, L)`
//!   = 0xdd << 12 / `MALI_PACK_FMT(RGBA32UI, RGBA, L)` = 0x9d << 12
//!   (pan_format.c:547, 443; pan_format.h:312-314), the identity swizzle
//!   0x688, no texel interleave (linear), the levels, LOD 0 to the last;
//! - plane (`emit_generic_plane`, pan_texture.c:425-459; v10.xml:1358-1369):
//!   type Plane (10), Generic (1), clump ordering Linear (2), clump format
//!   RAW128 (4: `pan_clump_format` of a 16-byte block, pan_texture.c:
//!   303-323), size the level's rows times its pitch, the level's address,
//!   the row stride, no slice stride, the level's extent.
//!
//! The expected words below are written from those field positions, not
//! from this crate's packer.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_tex_int32
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "gpu-mali", feature = "shaderc-online", not(feature = "report-es2")))]

use yakogl::backend::{self, GlesTextureBind};
use yakogl::mali::arena::Pool;
use yakogl::mali::backend::host_texture_of;
use yakogl::mali::frame::SampledTexture;

/// Where the binding's storage lies on the GPU (64-byte aligned, as the GL
/// core's allocations are).
const BASE: u64 = 0x8000_0040_0000;
/// Where the test says the planes go.
const SURFACES: u64 = 0x8000_0050_0000;

/// A complete 2D binding of `format`, `w` x `h` texels on a pitch of
/// `stride` texels, with `levels` levels, NEAREST filtered (an integer
/// texture is complete with NEAREST filters only, ES 3.0.6 3.8.13).
fn bind(format: u8, w: u32, h: u32, stride: u32, levels: u8) -> GlesTextureBind {
    GlesTextureBind {
        format,
        type_: backend::GLES_TEXTYPE_2D,
        layers: 1,
        base_gpu: BASE,
        width: w,
        height: h,
        stride_texels: stride,
        bytes: stride * 16 * h,
        mip_levels: levels,
        mip_filter: u8::from(levels > 1),
        ..Default::default()
    }
}

fn describe(b: &GlesTextureBind) -> SampledTexture {
    let mut mem = vec![0u8; 1 << 16];
    let mut pool = Pool::new("data", 0x4000_0000, &mut mem).unwrap();
    host_texture_of(b, &mut pool).unwrap_or_else(|e| panic!("format {}: refused: {e:?}", b.format))
}

fn words<const N: usize>(bytes: [u8; N]) -> Vec<u32> {
    bytes.chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect()
}

/// The two classes are in the Mali's sampled mask, and no other ES 3.0
/// class is.
#[test]
fn the_mali_samples_rgba32i_and_rgba32ui() {
    let m = backend::sampled_texfmts();
    assert_ne!(m & backend::gles_texfmt_bit(backend::GLES_TEXFMT_RGBA32I), 0);
    assert_ne!(m & backend::gles_texfmt_bit(backend::GLES_TEXFMT_RGBA32UI), 0);
    let both = backend::gles_texfmt_bit(backend::GLES_TEXFMT_RGBA32I)
        | backend::gles_texfmt_bit(backend::GLES_TEXFMT_RGBA32UI);
    assert_eq!(m, both, "only the two integer classes are listed");
}

/// A 32 x 32 texture of one level (case 228's size): every word of its
/// texture descriptor and its plane.
#[test]
fn a_32x32_texture_is_described_as_mesas() {
    for (format, word0) in
        [(backend::GLES_TEXFMT_RGBA32I, 0x3740_0022u32), (backend::GLES_TEXFMT_RGBA32UI, 0x2740_0022)]
    {
        let t = describe(&bind(format, 32, 32, 32, 1));
        assert_eq!(t.plane_count(), 1);
        let tex = words(t.texture(SURFACES).pack().unwrap());
        assert_eq!(
            tex,
            [
                word0,
                31 | 31 << 16, /* width - 1, height - 1 */
                0x688,         /* identity swizzle, linear, 1 level */
                0,             /* LOD 0..0, one sample */
                SURFACES as u32,
                (SURFACES >> 32) as u32,
                0, /* array size - 1 */
                0, /* depth - 1 */
            ],
            "format {format}: texture descriptor"
        );
        let plane = words(t.plane(0, 0).pack().unwrap());
        assert_eq!(
            plane,
            [
                10 | 1 << 4 | 2 << 8 | 4 << 24, /* Plane, Generic, Linear, RAW128 */
                512 * 32,                       /* size: 32 rows of 512 bytes */
                BASE as u32,
                (BASE >> 32) as u32,
                512, /* row stride: 32 texels of 16 bytes */
                0,
                0, /* no slice stride */
                31 | 31 << 16,
            ],
            "format {format}: plane"
        );
    }
}

/// A mip chain is read in place: level 1 starts on the next 64-byte boundary
/// after level 0's rows, on level 0's pitch, and the plane's clump stays
/// RAW128.
#[test]
fn a_chain_is_read_in_place_with_16_byte_texels() {
    let t = describe(&bind(backend::GLES_TEXFMT_RGBA32UI, 8, 8, 8, 4));
    assert_eq!(t.levels, 4);
    let mut at = 0u64;
    for l in 0..4u32 {
        let lv = t.level[l as usize];
        assert_eq!((lv.gpu - BASE, lv.row_stride), (at, 128), "level {l}");
        let plane = words(t.plane(0, l).pack().unwrap());
        assert_eq!(plane[0] >> 24, 4, "level {l}: RAW128");
        let side = (8 >> l).max(1);
        assert_eq!(plane[7], (side - 1) | (side - 1) << 16, "level {l}: extent");
        at = (at + u64::from(side) * 128).next_multiple_of(64);
    }
    let tex = words(t.texture(SURFACES).pack().unwrap());
    assert_eq!(tex[2] >> 16 & 0x1f, 3, "levels - 1");
}
