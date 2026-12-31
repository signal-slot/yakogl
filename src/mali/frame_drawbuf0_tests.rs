// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gl_test case 163 drawbuf0's frame (#33): glDrawBuffers({GL_NONE,
//! GL_COLOR_ATTACHMENT1}) and one draw of case 106's program, which writes
//! outputs 0, 1 and 2. The GL core hands the draw as one target, attachment
//! 1, with `targets[0].out_shift` 1; the back end opens the frame with slot
//! 0 empty ([`OpenFrame::empty_slots`], [`begin_frame_slots`]), as Mesa
//! keeps a NULL colour buffer in slot 0 (pan_desc.c:984-1001, 1323-1340;
//! pan_cmdstream.c:298-307; pan_context.c:457-462):
//! - the framebuffer has two render targets: slot 0 is Mesa's dummy (write
//!   off, RGBA8 tile buffer, Tiled U-Interleaved, no clear, tile-buffer
//!   offset 0), slot 1 the attachment (written back to its memory, cleared,
//!   at tile-buffer offset 0 too, as the dummy takes no tile-buffer room);
//! - the tile is sized as for the one RGBA8 target (the dummy counts as
//!   RGBA8 at the frame's samples, `MAX2(sum, 4 * nr_samples)`);
//! - the draw's blend descriptors: slot 0's off, slot 1's the attachment's
//!   with `RT` 1, and output 2's (past the two slots) off; BLEND_DESC
//!   counts all three; the render target mask is slot 1 alone, so output 0
//!   and output 2 go nowhere and output 1 lands in attachment 1;
//! - a frame that starts from attachment 1's old image draws it back with
//!   the program of slot mask 0b10 (`preload::colour_targets`), its blend
//!   descriptors a slot each: slot 0's off, slot 1's opaque with `RT` 1,
//!   one texture, attachment 1.
//!
//! Gate: the mali lib row of src/mali/check.rows (this crate's --lib tests).

use super::arena::Arena;
use super::cs::{Instr, Stream};
use super::frame::*;
use super::genxml::v10::*;
use std::collections::BTreeMap;

const DESC: u64 = 0x7fff_fffd_0000;
/// The attachments' memory: 64 rows of 256 bytes each, back to back.
const TARGET_GPU: u64 = 0x7fff_ffe0_0000;
/// Where the preload program is taken to be.
const BINARY: u64 = 0x7fff_ffff_e180;
/// Case 163's clear: grey.
const GREY: [f32; 4] = [128.0 / 255.0, 128.0 / 255.0, 128.0 / 255.0, 1.0];

pub(super) fn attachment(i: u64) -> Target {
    Target {
        gpu: TARGET_GPU + i * 0x4000,
        width: 64,
        height: 64,
        row_stride: 256,
        format: TargetFormat::Rgba8888,
        samples: 1,
    }
}

fn meta(stage: ShaderStage, colour_outputs: u32) -> ShaderMeta<'static> {
    ShaderMeta {
        stage,
        register_allocation: ShaderRegisterAllocation::_32_PER_THREAD,
        preload: 0,
        secondary: None,
        info: StageInfo {
            sysvals: &[],
            push: &[],
            varyings: 0,
            varying_bytes: 0,
            no_psiz_offset: None,
            colour_outputs,
            samples_texture: false,
            requires_helper_threads: false,
            can_discard: false,
            writes_depth: false,
            writes_stencil: false,
            writes_coverage: false,
            writes_global: false,
            uses_flat_shading: false,
            ubo: &[],
        },
    }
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

/// What a frame built: the descriptor arena, the RUN_IDVS registers (none
/// without a draw) and the frame.
pub(super) struct Built {
    pub(super) desc: Vec<u8>,
    pub(super) regs: BTreeMap<u32, u32>,
    pub(super) frame: Frame,
}

impl Built {
    pub(super) fn at(&self, gpu: u64, len: usize) -> &[u8] {
        let o = (gpu - DESC) as usize;
        &self.desc[o..o + len]
    }
    pub(super) fn d(&self, r: u32) -> u64 {
        u64::from(self.regs[&r]) | u64::from(self.regs[&(r + 1)]) << 32
    }
    pub(super) fn params(&self) -> FramebufferParameters {
        let fbd = self.frame.layout.fbd.unwrap().gpu;
        FramebufferParameters::unpack(self.at(fbd, 64).try_into().unwrap()).unwrap()
    }
    /// The render target descriptor of slot `s` (no Z/S extension).
    pub(super) fn rt(&self, s: u64) -> RgbRenderTarget {
        let fbd = self.frame.layout.fbd.unwrap().gpu;
        RgbRenderTarget::unpack_as(self.at(fbd + 128 + 64 * s, 64).try_into().unwrap(), &["Writeback Format"]).unwrap()
    }
}

/// A fixed-function blend descriptor's internal word (its second 8 bytes).
pub(super) fn internal(b: &[u8]) -> InternalBlend {
    InternalBlend::unpack_as(
        b[8..16].try_into().unwrap(),
        &["Fixed-Function.Conversion.Memory Format", "Fixed-Function.Conversion.Raw"],
    )
    .unwrap()
}

/// A blend descriptor that is off: `Enable` (bit 9) clear and mode Off.
pub(super) fn is_off(b: &[u8]) -> bool {
    b[1] & 0x2 == 0 && internal(b).mode == BlendMode::OFF
}

/// The frame of `more` targets after target 0 `t`, with slots `empty`
/// empty: cleared grey and one quad of a program writing `outputs`, or
/// (`preload`) started from the targets' old images with no draw.
pub(super) fn build(t: Target, more: &[Target], empty: u8, outputs: u32, preload: bool) -> Result<Built, FrameError> {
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
            buffer: VertexBuffer { gpu: 0x7fff_ffec_c000, size: 48 },
            offset: 0,
            stride: 8,
            components: 2,
            component: Default::default(),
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
        let mut open = begin_frame_slots(&mut desc, &mut cs, more, empty)?;
        if preload {
            open.colour_preload = Some(FrameShader { binary: BINARY, preload: 0x3000 });
        } else {
            add_draw(&mut open, &mut desc, &mut cs, &ctx, &t, false, &draw)?;
        }
        let need = open.end_desc_bytes();
        let before = desc.top();
        frame = end_frame(&open, &mut desc, &mut cs, &ctx, &t, GREY, None)?;
        assert!(desc.top() - before <= need, "the end took {} bytes, {need} reserved", desc.top() - before);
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

/// Case 163's frame: draw buffers {GL_NONE, ATT1}, case 106's program.
fn drawbuf0() -> Built {
    build(attachment(1), &[], 0b1, 0b111, false).expect("the {NONE, ATT1} frame builds")
}

/// The framebuffer: two render targets, slot 0 Mesa's dummy, slot 1
/// attachment 1, the tile as for one RGBA8 target.
#[test]
fn slot_0_is_the_dummy_and_slot_1_attachment_1() {
    let b = drawbuf0();
    let p = b.params();
    assert_eq!(p.render_target_count, 2, "a render target a slot");
    let fbd_ptr = FramebufferPointer::unpack(&b.frame.fbd_pointer.to_le_bytes()).unwrap();
    assert_eq!(fbd_ptr.render_target_count, 2, "the FBD pointer's count");

    let one = build(attachment(1), &[], 0, 0b1, false).expect("one target builds");
    let q = one.params();
    assert_eq!(
        (p.effective_tile_size, p.color_buffer_allocation),
        (q.effective_tile_size, q.color_buffer_allocation),
        "the dummy is RGBA8: the tile of one RGBA8 target"
    );

    let dummy = b.rt(0);
    assert!(!dummy.write_enable, "slot 0 stores nothing");
    assert_eq!(dummy.internal_format, ColorBufferInternalFormat::R8G8B8A8);
    assert_eq!(dummy.writeback_block_format, BlockFormat::TILED_U_INTERLEAVED);
    assert_eq!(dummy.internal_buffer_offset, 0);
    assert!(dummy.dithering_enable && !dummy.clean_tile_write_enable);
    assert_eq!(dummy.clear, RtClear::default(), "slot 0 is not cleared");
    assert_eq!(dummy.writeback_buffer.base, 0, "slot 0 has no memory");

    let real = b.rt(1);
    let single = one.rt(0);
    assert!(real.write_enable, "slot 1 is written back");
    assert_eq!(real.writeback_buffer.base, attachment(1).gpu, "slot 1 is attachment 1");
    assert_eq!(real.writeback_buffer.row_stride, 256);
    assert_eq!(real.internal_buffer_offset, 0, "the dummy takes no tile-buffer room");
    assert!(real.clean_tile_write_enable, "slot 1 starts from its clear");
    assert_eq!(real.clear, single.clear, "slot 1's clear is the frame's grey");
    assert_eq!(real.internal_format, single.internal_format);
    assert_eq!(real.swizzle, single.swizzle);
}

/// The draw: slot 0's blend off, slot 1's attachment 1's (`RT` 1), output
/// 2's off; the render target mask slot 1 alone.
#[test]
fn the_draw_writes_slot_1_alone() {
    let b = drawbuf0();
    let one = build(attachment(1), &[], 0, 0b1, false).expect("one target builds");
    let d50 = b.d(50);
    assert_eq!(d50 & 63, 3, "a descriptor a slot and one for output 2");
    let blend = |s: u64| b.at((d50 & !63) + s * Blend::LENGTH as u64, Blend::LENGTH);
    assert!(is_off(blend(0)), "slot 0 is off: {:02x?}", blend(0));
    assert!(is_off(blend(2)), "output 2 is off: {:02x?}", blend(2));
    let ours = internal(blend(1));
    assert!(blend(1)[1] & 0x2 != 0, "slot 1's blend is enabled");
    assert_eq!(ours.fixed_function.rt, 1, "slot 1's descriptor writes render target 1");
    /* the one-target frame's descriptor but for its `RT` */
    let single = one.at(one.d(50) & !63, Blend::LENGTH);
    assert_eq!(blend(1)[..8], single[..8], "attachment 1's flags and equation are the single target's");
    let mut want = internal(single);
    want.fixed_function.rt = 1;
    assert_eq!(ours, want, "attachment 1's internal word is the single target's but for RT");
    let dcd1 = DcdFlags1::unpack(&b.regs[&58].to_le_bytes()).unwrap();
    assert_eq!(dcd1.render_target_mask, 0b10, "output 1 only reaches a render target");
}

/// A frame that starts from attachment 1's old image: the preload of slot
/// mask 0b10, a descriptor a slot (slot 0's off, slot 1's opaque into
/// render target 1), one texture, attachment 1.
#[test]
fn the_preload_draws_attachment_1_back_into_slot_1() {
    let b = build(attachment(1), &[], 0b1, 0b111, true).expect("the preloaded frame builds");
    let p = b.params();
    assert_eq!(p.render_target_count, 2);
    assert_eq!(p.pre_frame_0, PrePostFrameShaderMode::INTERSECT, "every target is preloaded");
    let dcd = Draw::unpack(b.at(p.frame_shader_dcds, Draw::LENGTH).try_into().unwrap()).unwrap();
    assert_eq!(dcd.blend_count, 2, "a blend descriptor a slot");
    let blend = |s: u64| b.at(dcd.blend + s * 16, 16);
    assert!(is_off(blend(0)), "slot 0 is not drawn back");
    let bd = internal(blend(1));
    assert!(blend(1)[1] & 0x2 != 0 && bd.mode == BlendMode::OPAQUE, "slot 1 is drawn back opaque");
    assert_eq!(bd.fixed_function.rt, 1, "into render target 1");
    let table = dcd.shader.resources & !0x3f;
    let entry = Resource::unpack(b.at(table + 3 * 16, 16).try_into().unwrap()).unwrap();
    assert_eq!(entry.size, 32, "one texture");
    let tex = Texture::unpack(b.at(entry.address, 32).try_into().unwrap()).unwrap();
    let plane = GenericPlane::unpack(b.at(tex.surfaces, 32).try_into().unwrap()).unwrap();
    assert_eq!(plane.pointer, attachment(1).gpu, "the texture reads attachment 1");
    assert!(!b.rt(1).clean_tile_write_enable, "slot 1 is preloaded, not cleared");

    /* the program the back end picks for it: the preloaded target's slot */
    let mut desc_m = vec![0u8; 0x1000];
    let mut words = vec![0u64; 64];
    let mut desc = Arena::new("desc", DESC, &mut desc_m).unwrap();
    let mut cs = Stream::new(&mut words, 92);
    let open = begin_frame_slots(&mut desc, &mut cs, &[], 0b1).unwrap();
    assert_eq!((open.slot_count(), open.slot_mask(0b1)), (2, 0b10));
    let open = begin_frame_slots(&mut desc, &mut cs, &[attachment(2)], 0b101).unwrap();
    assert_eq!((open.slot_count(), open.slot_mask(0b11), open.slot_mask(0b10)), (4, 0b1010, 0b1000));
}

/// What empty slots may not be: past the last target, past eight slots, or
/// in a frame with no colour surface (that frame's own refusal); and a
/// program writing past the eight render targets is refused by name.
#[test]
fn what_empty_slots_may_not_be_is_refused_by_name() {
    let invalid = |r: Result<Built, FrameError>| matches!(r, Err(FrameError::Invalid(INVALID_EMPTY_SLOTS)));
    assert!(invalid(build(attachment(1), &[], 0b10, 0b1, false)), "a trailing empty slot");
    assert!(invalid(build(attachment(1), &[], 0xfe, 0b1, false)), "slots past the last target");
    let eight: Vec<Target> = (2..9).map(attachment).collect();
    assert!(invalid(build(attachment(1), &eight, 0b1, 0b1, false)), "nine slots");
    let refused = build(attachment(1), &[], 0b1, 0x1ff, false);
    assert!(matches!(refused, Err(FrameError::NotBuilt(NOT_BUILT_FS_OUTPUTS))), "output 8");

    let mut desc_m = vec![0u8; 0x1000];
    let mut words = vec![0u64; 64];
    let mut desc = Arena::new("desc", DESC, &mut desc_m).unwrap();
    let mut cs = Stream::new(&mut words, 92);
    let mut open = begin_frame_depth_only(&mut desc, &mut cs).unwrap();
    open.empty_slots = 0b1;
    let e = end_frame(&open, &mut desc, &mut cs, &context(0), &attachment(1), [0.0; 4], None);
    assert!(matches!(e, Err(FrameError::Invalid(INVALID_DEPTH_ONLY))), "{e:?}");
}
