// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A frame whose first render target slot has no surface: gl_test case 163
//! drawbuf0's glDrawBuffers({GL_NONE, GL_COLOR_ATTACHMENT1}) and one draw
//! of case 106's three-output program (issue #33; refused on the NanoPC-T6
//! in tools/cts/log/2026-12-11-t6-sweep-750dec0b/). The GL core gives it as
//! one colour target, attachment 1, with `targets[0].out_shift` 1
//! (tests/es3_mrt_gl.rs); the back end opens the frame with slot 0 empty
//! ([`begin_frame_slots`], `OpenFrame::empty_slots` 0b1). Mesa's frame for
//! it is `nr_cbufs` 2 with `cbufs[0]` NULL.
//!
//! What is checked, each from Mesa 26.2.1's code (the frame has no Mesa
//! trace of its own yet; board-drawbuf0 runs it):
//! - the framebuffer descriptor: `Render Target Count` 2, the FBD pointer's
//!   too; slot 0 is Mesa's render target for a NULL view (`pan_emit_rt`,
//!   pan_desc.c:999-1017: Write Enable off, R8G8B8A8, dithering, Tiled
//!   U-Interleaved, no clear) at tile-buffer offset 0, and slot 1 is the
//!   target, at offset 0 too (`pan_emit_rts` does not move `cbuf_offset`
//!   past a NULL view, :1328-1340), written and cleared;
//! - the blend array: slot 0's descriptor off, slot 1's the target's with
//!   `RT` 1, and the program's output 2 (past the slots) off, so
//!   `BLEND_DESC`'s count is 3; DCD1's render target mask is slot 1 only
//!   (`fb_rt_mask` has no bit for a NULL `cbufs[i]`, pan_context.c:457-462);
//! - a frame started from the target's old image: the colour preload's
//!   blend descriptor stores into slot 1 (`RT` 1, Mesa's descriptor of the
//!   slot it preloads, pan_fb_preload.c:143);
//! - what such a frame must not be, refused by name.

use super::arena::Arena;
use super::cs::{Instr, Stream};
use super::frame::*;
use super::genxml::v10::*;
use std::collections::BTreeMap;

const DESC: u64 = 0x7fff_fffd_0000;
const TARGET_GPU: u64 = 0x7fff_ffe0_0000;
const PRELOAD_BINARY: u64 = 0x7fff_ffff_c400;

fn meta(stage: ShaderStage, colour_outputs: u32) -> ShaderMeta<'static> {
    ShaderMeta {
        stage,
        register_allocation: ShaderRegisterAllocation::_32_PER_THREAD,
        preload: 0,
        sysvals: &[],
        push: &[],
        varyings: 0,
        varying_bytes: 0,
        secondary: None,
        no_psiz_offset: None,
        colour_outputs,
        samples_texture: false,
        requires_helper_threads: false,
        can_discard: false,
        writes_depth: false,
        writes_stencil: false,
        writes_coverage: false,
        writes_global: false,
        ubo: &[],
    }
}

/// Attachment 1 of the case: 64x64 RGBA8, linear.
fn target() -> Target {
    Target { gpu: TARGET_GPU, width: 64, height: 64, row_stride: 256, format: TargetFormat::Rgba8888, samples: 1 }
}

fn context(heap: u64) -> Context {
    Context {
        heap,
        geometry_buffer: 0x7fff_fffe_b000,
        geometry_buffer_size: GEOMETRY_BUFFER_BYTES,
        sample_positions: 0x7fff_ffff_f000,
        tiler_max_levels: 8,
        tiler_bin_budget: (2 << 20) - 64,
        tile_budget: TileBudget::G610,
    }
}

/// What the frame built: the descriptor arena, the registers set before
/// RUN_IDVS and the frame.
struct Built {
    desc: Vec<u8>,
    regs: BTreeMap<u32, u32>,
    frame: Frame,
}

impl Built {
    fn at(&self, gpu: u64, len: usize) -> &[u8] {
        let o = (gpu - DESC) as usize;
        &self.desc[o..o + len]
    }
    fn d(&self, r: u32) -> u64 {
        u64::from(self.regs[&r]) | u64::from(self.regs[&(r + 1)]) << 32
    }
    fn params(&self) -> FramebufferParameters {
        let fbd = self.frame.layout.fbd.expect("an FBD");
        FramebufferParameters::unpack(self.at(fbd.gpu, 64).try_into().unwrap()).unwrap()
    }
    /// Render target `k` (no ZS/CRC extension: right after the parameters
    /// and the extension's room).
    fn rt(&self, k: u64) -> RgbRenderTarget {
        let fbd = self.frame.layout.fbd.expect("an FBD");
        let at = fbd.gpu + 128 + k * RgbRenderTarget::LENGTH as u64;
        RgbRenderTarget::unpack_as(self.at(at, RgbRenderTarget::LENGTH).try_into().unwrap(), &["Writeback Format"])
            .unwrap()
    }
    /// Blend descriptor `k` of the draw's array.
    fn blend(&self, k: u64) -> Blend {
        let at = (self.d(50) & !63) + k * Blend::LENGTH as u64;
        unpack_blend(self.at(at, Blend::LENGTH))
    }
}

/// One frame of `target()` with render target slots `empty` that have no
/// surface: cleared to grey, or (`preload`) started from the old image;
/// one quad of a program writing outputs `outputs`.
fn build(empty: u8, outputs: u32, preload: bool) -> Result<Built, FrameError> {
    let (mut desc_m, mut code_m, mut spd_m, mut ctx_m) =
        (vec![0u8; 0x4000], vec![0u8; 0x800], vec![0u8; 0x100], vec![0u8; 0x200]);
    let mut words = vec![0u64; 512];
    let (len, frame);
    {
        let mut ctx_a = Arena::new("context", 0x7fff_ffff_b000, &mut ctx_m).unwrap();
        let heap = tiler_heap_descriptor(&mut ctx_a, 0x8000_00a0_0000, 2 << 20).unwrap();
        let ctx = context(heap.gpu);
        let mut desc = Arena::new("desc", DESC, &mut desc_m).unwrap();
        let mut code = Arena::new("code", 0x7fff_ffff_c000, &mut code_m).unwrap();
        let mut spds = Arena::new("spds", 0x7fff_ffff_d000, &mut spd_m).unwrap();
        let bin = [0u8; 128];
        let vs = upload_program(&mut code, &mut spds, &bin, meta(ShaderStage::VERTEX, 0)).unwrap();
        let fs = upload_program(&mut code, &mut spds, &bin, meta(ShaderStage::FRAGMENT, outputs)).unwrap();
        let attributes = [VertexAttribute {
            buffer: VertexBuffer { gpu: 0x7fff_ffec_c000, size: 96 },
            offset: 0,
            stride: 16,
            components: 4,
            instance_divisor: 0,
        }];
        let draw = DrawCall {
            zs: DepthStencilState::OFF,
            colour_mask: 0xf,
            front_cw: false,
            cull: Cull::None,
            vs: &vs,
            fs: &fs,
            primitive: Topology::Triangles,
            first_vertex: 0,
            vertex_count: 6,
            instance_count: 1,
            indices: None,
            attributes: &attributes,
            viewport: Viewport { x: 0, y: 0, width: 64, height: 64, near: 0.0, far: 1.0 },
            scissor: None,
            line_width: 1.0,
            flip_y: false,
            blend_color: [0.0; 4],
            blend: None,
            polygon_offset: None,
            sample_mask: 0xf,
            vs_uniforms: &[],
            fs_uniforms: &[],
            textures: &[],
            vs_textures: &[],
            occlusion_query: None,
            alpha_to_coverage: false,
            blend_shader: None,
        };
        let mut cs = Stream::new(&mut words, 92);
        let mut open = begin_frame_slots(&mut desc, &mut cs, &[], empty)?;
        if preload {
            open.colour_preload = Some(FrameShader { binary: PRELOAD_BINARY, preload: 0x3000 });
        }
        add_draw(&mut open, &mut desc, &mut cs, &ctx, &target(), false, &draw)?;
        let grey = 128.0 / 255.0;
        frame = end_frame(&open, &mut desc, &mut cs, &ctx, &target(), [grey, grey, grey, 1.0], None)?;
        len = cs.words().len();
    }
    let mut regs = BTreeMap::new();
    for &w in &words[..len] {
        match Instr::decode(w) {
            Ok(Instr::Move32(m)) => {
                regs.insert(m.destination, m.immediate);
            }
            Ok(Instr::Move48(m)) => {
                regs.insert(m.destination, m.immediate as u32);
                regs.insert(m.destination + 1, (m.immediate >> 32) as u32);
            }
            Ok(Instr::RunIdvs(_)) => break,
            _ => {}
        }
    }
    Ok(Built { desc: desc_m, regs, frame })
}

/// A fixed-function, opaque or off blend descriptor.
fn unpack_blend(bytes: &[u8]) -> Blend {
    let arm = ["Internal.Fixed-Function.Conversion.Memory Format", "Internal.Fixed-Function.Conversion.Raw"];
    Blend::unpack_as(bytes.try_into().unwrap(), &arm).unwrap()
}

/// The descriptor of a slot the draw stores nothing into: enable off, mode
/// Off (`panfrost_emit_blend`, pan_cmdstream.c:298-307).
fn is_off(b: &Blend) -> bool {
    !b.enable && b.internal.mode == BlendMode::OFF && b.equation.color_mask == 0
}

/// Case 163's frame: slot 0 empty, the target in slot 1, the program's
/// outputs 0, 1 and 2; only output 1 is stored.
#[test]
fn a_first_draw_buffer_of_gl_none_stores_output_1_into_its_target() {
    let b = build(0b1, 0b111, false).expect("the frame of {NONE, ATT1} builds");

    /* two render targets: Mesa's NULL slot, then the target */
    let p = b.params();
    assert_eq!(p.render_target_count, 2);
    let fbd_pointer = FramebufferPointer::unpack(&b.frame.fbd_pointer.to_le_bytes()).unwrap();
    assert_eq!(fbd_pointer.render_target_count, 2);
    /* one RGBA8 target's tile: the NULL slot's RGBA8 dummy does not add
     * (`pan_cbuf_bytes_per_pixel` takes the larger, pan_desc.c:583-586) */
    assert_eq!((p.effective_tile_size, p.color_buffer_allocation), (1024, 4096));
    let null = b.rt(0);
    assert!(!null.write_enable, "slot 0 stores nothing");
    assert_eq!(null.internal_format, ColorBufferInternalFormat::R8G8B8A8);
    assert_eq!(null.writeback_block_format, BlockFormat::TILED_U_INTERLEAVED);
    assert!(null.dithering_enable && !null.clean_tile_write_enable);
    assert_eq!((null.internal_buffer_offset, null.writeback_buffer.base), (0, 0));
    assert_eq!(null.clear, RtClear::default());
    let t = b.rt(1);
    assert!(t.write_enable && t.clean_tile_write_enable, "slot 1 is the target, cleared");
    assert_eq!(t.internal_buffer_offset, 0, "a NULL slot takes no tile-buffer bytes");
    assert_eq!((t.writeback_buffer.base, t.writeback_buffer.row_stride), (TARGET_GPU, 256));
    assert_eq!(t.writeback_block_format, BlockFormat::LINEAR);
    assert_ne!(t.clear, RtClear::default(), "the grey clear");

    /* the blend array: slot 0 off, slot 1 the target's, output 2 off */
    assert_eq!(b.d(50) & 63, 3, "BLEND_DESC: the slots and the program's output past them");
    assert!(is_off(&b.blend(0)), "slot 0: {:?}", b.blend(0));
    let one = b.blend(1);
    assert!(one.enable && one.equation.color_mask == 0xf);
    assert_eq!(one.internal.mode, BlendMode::OPAQUE);
    assert_eq!(one.internal.fixed_function.rt, 1, "output 1 stores into slot 1");
    assert!(is_off(&b.blend(2)), "output 2: {:?}", b.blend(2));

    /* DCD1: the program writes outputs 0-2, slot 1 alone has a surface */
    let dcd1 = DcdFlags1::unpack(&b.regs[&58].to_le_bytes()).unwrap();
    assert_eq!(dcd1.render_target_mask, 0b10);
}

/// A program that writes outputs 0 and 1 only (no output past the slots):
/// the blend array is Mesa's `nr_cbufs`, 2.
#[test]
fn a_program_within_the_slots_takes_one_descriptor_a_slot() {
    let b = build(0b1, 0b11, false).expect("built");
    assert_eq!(b.d(50) & 63, 2);
    assert!(is_off(&b.blend(0)));
    assert_eq!(b.blend(1).internal.fixed_function.rt, 1);
    let dcd1 = DcdFlags1::unpack(&b.regs[&58].to_le_bytes()).unwrap();
    assert_eq!(dcd1.render_target_mask, 0b10);
}

/// glDrawBuffers({GL_NONE, GL_NONE, GL_NONE, ATT3}): three empty slots
/// before the target, which is stored by output 3.
#[test]
fn three_empty_slots_put_the_target_in_slot_3() {
    let b = build(0b111, 0b1001, false).expect("built");
    assert_eq!(b.params().render_target_count, 4);
    for k in 0..3 {
        assert!(!b.rt(k).write_enable, "slot {k}");
        assert!(is_off(&b.blend(k)), "slot {k}");
    }
    assert!(b.rt(3).write_enable);
    assert_eq!(b.rt(3).internal_buffer_offset, 0);
    assert_eq!(b.blend(3).internal.fixed_function.rt, 3);
    assert_eq!(b.d(50) & 63, 4);
    let dcd1 = DcdFlags1::unpack(&b.regs[&58].to_le_bytes()).unwrap();
    assert_eq!(dcd1.render_target_mask, 0b1000);
}

/// Case 163's draw follows the frame that cleared both attachments, so its
/// frame starts from attachment 1's old image: the preload's descriptor
/// stores into slot 1, and the target is not cleared.
#[test]
fn the_preload_of_a_target_in_slot_1_stores_into_slot_1() {
    let b = build(0b1, 0b111, true).expect("the preloaded frame builds");
    let p = b.params();
    assert_eq!(p.pre_frame_0, PrePostFrameShaderMode::INTERSECT);
    let dcd = Draw::unpack(b.at(p.frame_shader_dcds, Draw::LENGTH).try_into().unwrap()).unwrap();
    assert_eq!(dcd.blend_count, 1);
    let blend = unpack_blend(b.at(dcd.blend, Blend::LENGTH));
    assert!(blend.enable);
    assert_eq!(blend.internal.fixed_function.rt, 1, "the preload draws slot 1 back");
    let t = b.rt(1);
    assert!(t.write_enable && !t.clean_tile_write_enable);
    assert_eq!(t.clear, RtClear::default());
    assert!(!b.rt(0).write_enable);
    /* the draw's own array is the one of the cleared frame */
    assert_eq!(b.blend(1).internal.fixed_function.rt, 1);
    assert!(is_off(&b.blend(0)));
}

/// A frame of one target and no empty slot keeps its preload into slot 0
/// and refuses, as before, a program writing past its target.
#[test]
fn a_frame_without_empty_slots_is_as_before() {
    let b = build(0, 0b1, true).expect("built");
    let p = b.params();
    let dcd = Draw::unpack(b.at(p.frame_shader_dcds, Draw::LENGTH).try_into().unwrap()).unwrap();
    let blend = unpack_blend(b.at(dcd.blend, Blend::LENGTH));
    assert_eq!(blend.internal.fixed_function.rt, 0);
    assert_eq!(b.params().render_target_count, 1);
    assert_eq!(b.d(50) & 63, 1);
    assert!(matches!(build(0, 0b11, false), Err(FrameError::NotBuilt(NOT_BUILT_FS_OUTPUTS))));
}

/// What a frame with empty slots must not be: an empty slot past the last
/// target, more than 8 slots, a frame with no colour surface, a program
/// past 8 outputs.
#[test]
fn what_empty_slots_must_not_be_is_refused_by_name() {
    assert!(matches!(build(0b10, 0b1, false), Err(FrameError::Invalid(INVALID_EMPTY_SLOT))));
    assert!(matches!(build(0b1, 0x1ff, false), Err(FrameError::NotBuilt(NOT_BUILT_FS_OUTPUTS))));
    let mut desc_m = vec![0u8; 0x1000];
    let mut words = vec![0u64; 64];
    let mut desc = Arena::new("desc", DESC, &mut desc_m).unwrap();
    let mut cs = Stream::new(&mut words, 92);
    let more = [target(); 7];
    let e = begin_frame_slots(&mut desc, &mut cs, &more, 0b1);
    assert!(matches!(e, Err(FrameError::NotBuilt(NOT_BUILT_MRT))));
    let mut open = begin_frame_depth_only(&mut desc, &mut cs).unwrap();
    open.empty_slots = 0b1;
    let e = end_frame(&open, &mut desc, &mut cs, &context(0), &target(), [0.0; 4], None);
    assert!(matches!(e, Err(FrameError::Invalid(INVALID_DEPTH_ONLY))));
    /* an empty slot set after the frame began, past its last target */
    let mut open = begin_frame_slots(&mut desc, &mut cs, &[], 0).unwrap();
    open.empty_slots = 0b10;
    let e = end_frame(&open, &mut desc, &mut cs, &context(0), &target(), [0.0; 4], None);
    assert!(matches!(e, Err(FrameError::Invalid(INVALID_EMPTY_SLOT))));
}
