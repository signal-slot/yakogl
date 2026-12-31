// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A frame whose draws spent its descriptor arena can still be ended
//! (issue #25327): [`add_draw`] keeps back what the frame's end takes
//! ([`OpenFrame::end_desc_bytes`]), so the draw that does not fit is the
//! one refused ([`NOT_BUILT_FRAME_ROOM`], the caller goes on in a second
//! frame), never the frame's end.
//!
//! Each kind of end is tried: none, a colour preload, a depth, a stencil or
//! a depth/stencil preload, both, and a 4x frame that keeps its samples
//! (its end then resolves them, [`resolve_frame`]). Each frame is filled
//! with draws until one is refused, from arena bases that put the blocks
//! at every padding a 64-byte alignment gives, and is then ended: the end
//! must fit, and take no more than the bytes kept back for it.

use super::arena::Arena;
use super::cs::Stream;
use super::frame::*;
use super::frame_preload_tests::{meta, one_draw};
use super::genxml::v10::*;

const TARGET: Target = Target {
    gpu: 0x7fff_fffe_4000,
    width: 64,
    height: 64,
    row_stride: 256,
    format: TargetFormat::Rgba8888,
    samples: 1,
};
const ZS: u64 = 0x7fff_fffe_0000;
/// The 4x frame's sample store: four planes of the target's size.
const STORE: SampleStore = SampleStore { gpu: 0x7fff_fff0_0000, surface_stride: 0x4000, reload: true, resolve: false };
const PRELOAD: FrameShader = FrameShader { binary: 0x7fff_ffff_e100, preload: 0x3000 };

/// One kind of frame end: what the frame preloads and keeps.
#[derive(Clone, Copy, Debug)]
struct End {
    colour: bool,
    /// The depth and the stencil preload, if any.
    zs: Option<(bool, bool)>,
    /// A 4x frame that keeps its samples in [`STORE`].
    store: bool,
}

/// Fill a frame of kind `end` with draws until one is refused, from a
/// descriptor arena at `base`, and end it. Returns the draws it held, the
/// bytes the end took and the bytes kept back for it.
fn fill_and_end(end: End, base: u64) -> (u32, usize, usize) {
    let (mut desc_m, mut code_m, mut spd_m, mut ctx_m) =
        (vec![0u8; 0x4000], vec![0u8; 0x800], vec![0u8; 0x100], vec![0u8; 0x200]);
    /* far more stream words than the descriptors' draws take: the arena is
     * what runs out */
    let mut words = vec![0u64; 8192];
    let mut ctx_a = Arena::new("context", 0x7fff_ffff_b000, &mut ctx_m).unwrap();
    let heap = tiler_heap_descriptor(&mut ctx_a, 0x8000_00a0_0000, 2 << 20).unwrap();
    let ctx = Context {
        heap: heap.gpu,
        geometry_buffer: 0x7fff_fffe_b000,
        geometry_buffer_size: GEOMETRY_BUFFER_BYTES,
        sample_positions: 0x7fff_ffff_f000,
        tiler_max_levels: 8,
        tiler_bin_budget: (2 << 20) - 64,
        tile_budget: TileBudget::G610,
    };
    let mut desc = Arena::new("desc", base, &mut desc_m).unwrap();
    let mut code = Arena::new("code", 0x7fff_ffff_c000, &mut code_m).unwrap();
    let mut spds = Arena::new("spds", 0x7fff_ffff_d000, &mut spd_m).unwrap();
    let bin = [0u8; 128];
    let vs = upload_program(&mut code, &mut spds, &bin, meta(ShaderStage::VERTEX)).unwrap();
    let fs = upload_program(&mut code, &mut spds, &bin, meta(ShaderStage::FRAGMENT)).unwrap();
    let attributes = [VertexAttribute {
        buffer: VertexBuffer { gpu: 0x7fff_ffec_c000, size: 96 },
        offset: 0,
        stride: 16,
        components: 4,
        component: Default::default(),
        instance_divisor: 0,
    }];
    let target = Target { samples: if end.store { 4 } else { 1 }, ..TARGET };
    let draw = one_draw(&vs, &fs, &attributes, target, end.zs.is_some());
    let mut cs = Stream::new(&mut words, 92);
    let mut open = begin_frame(&mut desc, &mut cs).unwrap();
    if end.colour {
        open.colour_preload = Some(PRELOAD);
    }
    if let Some((z, s)) = end.zs {
        open.zs_preload = Some(ZsPreload { shader: PRELOAD, z, s, cleared: false });
    }
    if end.store {
        open.sample_store = Some(STORE);
    }
    let zs = end.zs.map(|_| ZsAttachment { gpu: ZS, row_stride: 256, clear_depth: 1.0, clear_stencil: 0 });
    let refused = loop {
        if let Err(e) = add_draw(&mut open, &mut desc, &mut cs, &ctx, &target, zs.is_some(), &draw) {
            break e;
        }
    };
    assert_eq!(refused, FrameError::NotBuilt(NOT_BUILT_FRAME_ROOM), "{end:?} at {base:#x}");
    let (kept, before) = (open.end_desc_bytes(), desc.top());
    end_frame(&open, &mut desc, &mut cs, &ctx, &target, [0.0; 4], zs)
        .unwrap_or_else(|e| panic!("{end:?} at {base:#x}: the end of a full frame: {e:?}"));
    for _ in 0..open.stores_written() {
        resolve_frame(&mut desc, &mut cs, &ctx, &target, STORE, PRELOAD)
            .unwrap_or_else(|e| panic!("{end:?} at {base:#x}: the resolve of a full frame: {e:?}"));
    }
    (open.draws, desc.top() - before, kept)
}

#[test]
fn a_frame_whose_draws_spent_its_descriptors_still_ends() {
    let zs = [None, Some((true, false)), Some((false, true)), Some((true, true))];
    let mut ends: Vec<End> = zs.iter().map(|&zs| End { colour: false, zs, store: false }).collect();
    ends.extend(zs.iter().map(|&zs| End { colour: true, zs, store: false }));
    ends.push(End { colour: true, zs: None, store: true });
    for end in ends {
        for base in [0x7fff_fff8_0000u64, 0x7fff_fff8_0010, 0x7fff_fff8_0020, 0x7fff_fff8_0030] {
            let (draws, took, kept) = fill_and_end(end, base);
            assert!(draws > 1, "{end:?} at {base:#x}: {draws} draws");
            assert!(took <= kept, "{end:?} at {base:#x}: the end took {took} bytes, {kept} were kept back for it");
            if !end.colour && end.zs.is_none() && !end.store {
                assert_eq!(kept, 0, "a frame that ends with no frame shader keeps nothing back");
            }
        }
    }
}
