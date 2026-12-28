// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The frame builder on a G310v2 (the Forlinx OK3572-C and the i.MX 95:
//! GPU_ID product `PAN_PROD_ID(10, 12, 4)`, CORE_FEATURES 0x1,
//! docs/notes/mali-g310-vs-g610.md), whose tile buffer is half the G610's
//! (budgets 8192 for colour and 4096 for Z, [`TileBudget`]). Every other
//! frame test but the tile-budget ones draws on the G610's budgets, so none
//! shows what the builder does with the small buffer when a frame needs
//! many bytes a pixel: up to eight RGBA8 targets, RGBA16F, RGBA32F and
//! RGBA32UI targets, 4 samples, and a depth/stencil buffer beside colour.
//!
//! The rule is Mesa 26.2.1's `GENX(pan_select_tile_size)` (pan_desc.c:607-648,
//! `pan_cbuf_bytes_per_pixel` :569-593), written out again here from the
//! docs (the file is not vendored): the colour bytes a pixel are each
//! target's format bytes times its samples, summed; the tile is the colour
//! budget shifted right by their log2 (rounded up), bounded by the Z budget
//! shifted by the log2 of 4 bytes of depth a sample, and by 32x32; a tile
//! under 16 pixels is doubled; the colour allocation is `bytes * tile`
//! aligned to 1 KiB; render target `i`'s `internal_buffer_offset` is the
//! bytes of the targets before it times the tile (pan_desc.c:1008, :1030).
//! A tile that stays under 16 pixels (Mesa doubles it, :634-635, and its
//! caps `pan_get_max_cbufs` and `get_max_msaa` keep such a frame from being
//! asked for) is a frame the builder must refuse, not draw wrong; no frame
//! of at most eight targets of at most 16 bytes at 4 samples reaches it.

use super::arena::Arena;
use super::cs::Stream;
use super::frame::*;
use super::genxml::v10::*;
use super::model;

const DESC: u64 = 0x7fff_fffd_0000;
const TARGET_GPU: u64 = 0x7fff_ffe0_0000;
const ZS_GPU: u64 = 0x7fff_ffd0_0000;

/// The G310v2 model (the OK3572-C's GPU_ID 0xacb4_1000, the i.MX 95's
/// 0xac74_0001, CORE_FEATURES 1).
fn g310v2() -> TileBudget {
    let m = model::model(0xacb4_1000, 1).expect("the G310v2 row");
    assert_eq!(m.name, "G310v2");
    m.tile_budget()
}

fn bytes_of(f: TargetFormat) -> u32 {
    match f {
        TargetFormat::Rgba8888
        | TargetFormat::Xrgb8888
        | TargetFormat::Rgb565
        | TargetFormat::Srgb8A8
        | TargetFormat::Rgb10A2
        | TargetFormat::Raw(_) => 4,
        TargetFormat::Rgba16f => 8,
        TargetFormat::Rgba32i | TargetFormat::Rgba32ui => 16,
    }
}

/// Mesa's tile size, colour allocation and per-target buffer offsets for
/// `targets` at `samples` on `budget`; `None` where the tile stays under 16
/// pixels.
fn mesa(budget: TileBudget, samples: u32, formats: &[TargetFormat]) -> Option<(u32, u32, Vec<u32>)> {
    let bpp: u32 = formats.iter().map(|&f| bytes_of(f) * samples).sum::<u32>().max(4 * samples);
    let lg = |v: u32| if v <= 1 { 0 } else { 32 - (v - 1).leading_zeros() };
    let mut tile = budget.colour >> lg(bpp);
    tile = tile.min(budget.z >> lg(4 * samples));
    tile = tile.min(32 * 32);
    if tile < 16 {
        return None;
    }
    let mut offsets = Vec::new();
    let mut at = 0;
    for &f in formats {
        offsets.push(at);
        at += bytes_of(f) * samples * tile;
    }
    Some((tile, (bpp * tile).div_ceil(1024) * 1024, offsets))
}

fn target(i: u64, format: TargetFormat, samples: u32) -> Target {
    Target { gpu: TARGET_GPU + i * 0x8_0000, width: 64, height: 64, row_stride: 64 * bytes_of(format), format, samples }
}

/// What a built frame says about its tile.
#[derive(Debug, PartialEq, Eq)]
struct Tile {
    size: u32,
    allocation: u32,
    offsets: Vec<u32>,
    zs: bool,
}

/// A clear-only frame of `formats` at `samples` (one target a format, all
/// 64x64), with a depth/stencil buffer if `zs`, on `budget`.
fn build(budget: TileBudget, samples: u32, formats: &[TargetFormat], zs: bool) -> Result<Tile, FrameError> {
    let (mut desc_m, mut ctx_m) = (vec![0u8; 0x8000], vec![0u8; 0x200]);
    let mut words = vec![0u64; 512];
    let mut ctx_a = Arena::new("context", 0x7fff_ffff_b000, &mut ctx_m).unwrap();
    let heap = tiler_heap_descriptor(&mut ctx_a, 0x8000_00a0_0000, 2 << 20).unwrap();
    let ctx = Context {
        heap: heap.gpu,
        geometry_buffer: 0x7fff_fffe_b000,
        geometry_buffer_size: GEOMETRY_BUFFER_BYTES,
        sample_positions: 0x7fff_ffff_f000,
        tiler_max_levels: 8,
        tiler_bin_budget: (2 << 20) - 64,
        tile_budget: budget,
    };
    let mut desc = Arena::new("desc", DESC, &mut desc_m).unwrap();
    let all: Vec<Target> = formats.iter().enumerate().map(|(i, &f)| target(i as u64, f, samples)).collect();
    let mut cs = Stream::new(&mut words, 92);
    let open = begin_frame_targets(&mut desc, &mut cs, &all[1..])?;
    let zs_att = zs.then_some(ZsAttachment { gpu: ZS_GPU, row_stride: 256, clear_depth: 1.0, clear_stencil: 0 });
    let frame = end_frame(&open, &mut desc, &mut cs, &ctx, &all[0], [0.0; 4], zs_att)?;
    let fbd = frame.layout.fbd.expect("an FBD").gpu;
    let at = |gpu: u64, len: usize| &desc_m[(gpu - DESC) as usize..][..len];
    let p = FramebufferParameters::unpack(at(fbd, 64).try_into().unwrap()).unwrap();
    /* the offset is the 12 bits at bit 4 of the first word, in 16-byte
     * units (a RAW writeback mode does not unpack as an RGB target) */
    /* the render targets follow the 64 bytes of the parameters and, with a
     * depth/stencil buffer, the 64 of its extension */
    let rt0 = if zs { 192 } else { 128 };
    let offsets = (0..formats.len() as u64)
        .map(|i| {
            let b = at(fbd + rt0 + i * RgbRenderTarget::LENGTH as u64, 4);
            (u32::from_le_bytes(b.try_into().unwrap()) >> 4 & 0xfff) << 4
        })
        .collect();
    Ok(Tile { size: p.effective_tile_size, allocation: p.color_buffer_allocation, offsets, zs: p.has_zs_crc_extension })
}

use TargetFormat::*;

/// The frames' tile on a G310v2 is Mesa's, for the frames of one to eight
/// targets of every format at 1 and 4 samples, with and without a
/// depth/stencil buffer; none is below 16 pixels, none over the 8192-byte
/// colour budget, and the tile never exceeds the G610's.
#[test]
fn every_frame_s_tile_on_a_g310v2_is_mesa_s() {
    let budget = g310v2();
    assert_eq!(budget, TileBudget { colour: 8192, z: 4096 });
    let mut built = 0;
    for format in [Rgba8888, Rgba16f, Rgba32i, Rgba32ui] {
        for samples in [1, 4] {
            for n in 1..=MAX_COLOUR_TARGETS {
                let formats = vec![format; n];
                for zs in [false, true] {
                    let ours = build(budget, samples, &formats, zs);
                    let theirs = mesa(budget, samples, &formats);
                    let why = format!("{n} x {format:?}, {samples} samples, zs {zs}");
                    match (ours, theirs) {
                        (Ok(t), Some((size, allocation, offsets))) => {
                            assert_eq!((t.size, t.allocation, &t.offsets), (size, allocation, &offsets), "{why}");
                            assert!(t.size >= 16 && t.allocation <= budget.colour, "{why}: {t:?}");
                            assert_eq!(t.zs, zs, "{why}");
                            let g610 = mesa(TileBudget::G610, samples, &formats).unwrap().0;
                            assert!(t.size <= g610, "{why}");
                            built += 1;
                        }
                        (Err(_), None) => {}
                        (ours, theirs) => panic!("{why}: ours {ours:?}, Mesa's {theirs:?}"),
                    }
                }
            }
        }
    }
    assert!(built > 0);
}

/// The frames the G310v2 halves against the G610: four RGBA8 targets 512
/// pixels (16 bytes x 512 = 8192; the G610 has 1024 and 16384), 4x
/// RGBA8 256 (the Z budget: 4096 >> 4, where the G610's is 512), 4x RGBA32F
/// 64 pixels and 1024 bytes of colour 8192, and a depth/stencil buffer
/// beside colour changes nothing (Mesa counts the Z bytes whether there is
/// one or not).
#[test]
fn the_named_frames_on_a_g310v2() {
    let b = g310v2();
    let t = |s, f: &[TargetFormat], zs| {
        let t = build(b, s, f, zs).unwrap();
        (t.size, t.allocation)
    };
    assert_eq!(t(1, &[Rgba8888], false), (1024, 4096));
    assert_eq!(t(1, &[Rgba8888; 4], false), (512, 8192));
    assert_eq!(t(1, &[Rgba8888; 4], true), (512, 8192));
    assert_eq!(t(1, &[Rgba16f; 2], false), (512, 8192));
    assert_eq!(t(1, &[Rgba32ui], false), (512, 8192));
    assert_eq!(t(1, &[Rgba32i; 4], false), (128, 8192));
    assert_eq!(t(4, &[Rgba8888], false), (256, 4096));
    assert_eq!(t(4, &[Rgba8888], true), (256, 4096));
    assert_eq!(t(4, &[Rgba32ui], false), (128, 8192));
    assert_eq!(t(1, &[Rgba32ui; 8], false), (64, 8192));
    assert_eq!(t(4, &[Rgba32ui; 8], false), (16, 8192));
    /* the same frames on the G610, unchanged */
    let g = |s, f: &[TargetFormat]| {
        let t = build(TileBudget::G610, s, f, false).unwrap();
        (t.size, t.allocation)
    };
    assert_eq!(g(1, &[Rgba8888; 4]), (1024, 16384));
    assert_eq!(g(4, &[Rgba8888]), (512, 8192));
}
