// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! RGBA32I and RGBA32UI colour targets (gl_test 241 es3_precision_int, 242
//! es3_precision_uint): a 4x4 integer renderbuffer cleared with
//! glClearBufferiv/uiv to a sentinel and drawn by one triangle. The frame's
//! render target, its Framebuffer tile words and the draw's blend
//! descriptor against Mesa 26.2.1 panfrost's for the pipe formats
//! R32G32B32A32_SINT and R32G32B32A32_UINT on v10:
//!
//! - render target (`get_rt_formats`, src/panfrost/lib/pan_desc.c:678-713):
//!   no blendable format, so `Internal Format` RAW8 + log2(128 / 8) = RAW128
//!   (0x24), `Writeback Format` `pan_mfbd_raw_format(128)` = RAW128 (7), the
//!   swizzle the identity (`pan_translate_swizzle_4` of X Y Z W, 0x688);
//! - clear (`pan_pack_color` -> `pan_pack_raw`, pan_clear.c:72-113): the four
//!   32-bit values as they are, R in word 0 (`util_pack_color` packs a pure
//!   integer format from the union's integers);
//! - tile (`pan_select_tile_size`, pan_desc.c:607-648): 16 bytes a pixel,
//!   the G610's colour budget 16384 >> 4 = 1024 pixels (also the hardware
//!   bound), allocation 16 KiB;
//! - blend (`panfrost_emit_blend`, src/gallium/drivers/panfrost/
//!   pan_cmdstream.c:286-420, v10): enabled, opaque (blending is off for an
//!   integer buffer and every channel is written), no constant, the
//!   equation "replace" under mask 0xf, `Num Comps` 4, `RT` 0, and the
//!   conversion's memory format `pan_dithered_format_from_pipe_format`:
//!   with no blendable entry, the format's own `hw` word, `MALI_PACK_FMT`
//!   (pan_format.h:312-314) of RGBA32I (0xdd) / RGBA32UI (0x9d), order RGBA
//!   (pan_format.c:443, 547). v10's descriptor carries no register format:
//!   the shader's BLEND has it (`.s32` 4, `.u32` 6, or the 16-bit `.s16`/
//!   `.u16` of a mediump or lowp output: the compiler's `bir::RegFmt`).
//!
//! And the backend contract: [`yakogl_core::backend::rt_format_drawable`]
//! is true for the two surfaces in a Mali build and false for the other
//! integer ones, so the GL core hands the draw over.

use super::arena::Arena;
use super::cs::{Instr, Stream};
use super::frame::*;
use super::genxml::v10::*;
use std::collections::BTreeMap;
use yakogl_core::backend as core_backend;

const DESC: u64 = 0x7fff_fffd_0000;
/// The renderbuffer: 4x4 texels of 16 bytes, rows on 64 bytes.
const TARGET: u64 = 0x8000_0012_0000;
const ROW_STRIDE: u32 = 64;

fn meta(stage: ShaderStage) -> ShaderMeta<'static> {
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
            colour_outputs: u32::from(stage == ShaderStage::FRAGMENT),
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

/// The blend descriptor's address: registers 50 and 51 at the RUN_IDVS.
fn blend_at(words: &[u64]) -> u64 {
    let mut r = BTreeMap::new();
    for &w in words {
        match Instr::decode(w) {
            Ok(Instr::Move32(m)) => {
                r.insert(m.destination, m.immediate);
            }
            Ok(Instr::Move48(m)) => {
                r.insert(m.destination, m.immediate as u32);
                r.insert(m.destination + 1, (m.immediate >> 32) as u32);
            }
            Ok(Instr::RunIdvs(_)) => return (u64::from(r[&50]) | u64::from(r[&51]) << 32) & !63,
            _ => {}
        }
    }
    panic!("no RUN_IDVS in the stream")
}

/// gl_test 241/242's frame into a 4x4 target of `format`: cleared to
/// `clear` (the bit patterns of glClearBuffer's integers), one triangle with
/// every channel written and GL_BLEND as the GL core hands it over (off for
/// an integer target; `blend` lets a test pass it on anyway). Returns the
/// descriptor arena, the frame and the blend descriptor's offset in it.
fn build(format: TargetFormat, clear: [u32; 4], blend: Option<super::blend::Blending>) -> (Vec<u8>, Frame, usize) {
    let (mut desc_m, mut code_m, mut spd_m, mut ctx_m) =
        (vec![0u8; 0x4000], vec![0u8; 0x800], vec![0u8; 0x100], vec![0u8; 0x200]);
    let mut words = vec![0u64; 512];
    let (frame, n);
    {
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
        let mut desc = Arena::new("desc", DESC, &mut desc_m).unwrap();
        let mut code = Arena::new("code", 0x7fff_ffff_c000, &mut code_m).unwrap();
        let mut spds = Arena::new("spds", 0x7fff_ffff_d000, &mut spd_m).unwrap();
        let bin = [0u8; 128];
        let vs = upload_program(&mut code, &mut spds, &bin, meta(ShaderStage::VERTEX)).unwrap();
        let fs = upload_program(&mut code, &mut spds, &bin, meta(ShaderStage::FRAGMENT)).unwrap();
        let target = Target { gpu: TARGET, width: 4, height: 4, row_stride: ROW_STRIDE, format, samples: 1 };
        let input = FrameInput {
            zs: None,
            target,
            clear_rgba: Some(clear.map(f32::from_bits)),
            draw: Some(DrawCall {
                zs: DepthStencilState::OFF,
                colour_mask: 0xf,
                front_cw: false,
                cull: Cull::None,
                vs: &vs,
                fs: &fs,
                primitive: Topology::Triangles,
                first_vertex: 0,
                vertex_count: 3,
                instance_count: 1,
                indices: None,
                attributes: &[],
                viewport: Viewport { x: 0, y: 0, width: 4, height: 4, near: 0.0, far: 1.0 },
                scissor: None,
                line_width: 1.0,
                flip_y: false,
                blend_color: [0.0; 4],
                blend,
                polygon_offset: None,
                sample_mask: 0xf,
                vs_uniforms: &[],
                fs_uniforms: &[],
                textures: &[],
                vs_textures: &[],
                occlusion_query: None,
                alpha_to_coverage: false,
                blend_shader: None,
            }),
        };
        let mut cs = Stream::new(&mut words, 92);
        frame = build_frame(&mut desc, &mut cs, &ctx, &input).expect("an integer target's frame builds");
        n = cs.words().len();
    }
    let blend = (blend_at(&words[..n]) - DESC) as usize;
    (desc_m, frame, blend)
}

/// The two formats, Mesa's memory format code of each, and the case's clear
/// sentinel (gl_test_es3_precision.inc: 0x5eadbee for int, 0xdeadbeef for
/// uint, G, B and A 0).
const CASES: [(&str, TargetFormat, u32, [u32; 4]); 2] = [
    ("RGBA32I", TargetFormat::Rgba32i, 0xdd, [0x05ea_dbee, 0, 0, 0]),
    ("RGBA32UI", TargetFormat::Rgba32ui, 0x9d, [0xdead_beef, 0, 0, 0]),
];

/// The render target, the Framebuffer's tile words and the blend
/// descriptor are Mesa's for each format.
#[test]
fn rgba32i_and_rgba32ui_targets_are_mesa_s_words() {
    for (name, format, mali_format, clear) in CASES {
        let (desc, frame, blend) = build(format, clear, None);
        let fbd = ((frame.fbd_pointer & !63) - DESC) as usize;
        /* Mesa's render target 0 (pan_prepare_rt for a linear, cleared,
         * single-sampled view; `get_rt_formats` of the raw format) */
        let mesa_rt = RgbRenderTarget {
            writeback_mode: WritebackMode::COMPAT,
            internal_buffer_offset: 0,
            internal_format: ColorBufferInternalFormat::RAW128,
            write_enable: true,
            writeback_format: ColorFormat::RAW128,
            writeback_block_format: BlockFormat::LINEAR,
            writeback_msaa: Msaa::SINGLE,
            dithering_enable: true,
            swizzle: 0x688,
            clean_tile_write_enable: true,
            writeback_buffer: RtBuffer { base: TARGET, row_stride: ROW_STRIDE, surface_stride: 0 },
            clear: RtClear { color_0: clear[0], color_1: clear[1], color_2: clear[2], color_3: clear[3] },
            ..Default::default()
        }
        .pack()
        .unwrap();
        let rt = &desc[fbd + 0x80..fbd + 0xc0];
        assert_eq!(rt, mesa_rt, "{name}: the render target");
        /* the words themselves, so a packer defect shows too: RAW128 in
         * bits 26..31 and 35..39, the swizzle in 48..59, the clear raw */
        let w = |k: usize| u32::from_le_bytes(rt[4 * k..4 * k + 4].try_into().unwrap());
        assert_eq!(w(0) >> 26, 0x24, "{name}: Internal Format RAW128");
        assert_eq!(w(1) >> 3 & 0x1f, 7, "{name}: Writeback Format RAW128");
        assert_eq!(w(1) >> 16 & 0xfff, 0x688, "{name}: Swizzle RGBA");
        assert_eq!([w(12), w(13), w(14), w(15)], clear, "{name}: the clear's raw words");
        /* the Framebuffer: effective tile 2^10 pixels (bits 361..364), the
         * colour buffer allocation 16 KiB (bits 376..383, in KiB) */
        let p = u32::from_le_bytes(desc[fbd + 44..fbd + 48].try_into().unwrap());
        assert_eq!(p >> 9 & 0xf, 10, "{name}: Effective Tile Size 1024");
        assert_eq!(p >> 24, 16, "{name}: Color Buffer Allocation 16384");
        /* Mesa's blend descriptor of target 0 */
        let replace = BlendFunction {
            a: BlendOperandA::SRC,
            b: BlendOperandB::SRC,
            c: BlendOperandC::ZERO,
            ..Default::default()
        };
        let mesa_blend = Blend {
            load_destination: false,
            enable: true,
            round_to_fb_precision: false,
            blend_constant: 0,
            equation: BlendEquation { rgb: replace, alpha: replace, color_mask: 0xf },
            internal: InternalBlend {
                mode: BlendMode::OPAQUE,
                fixed_function: BlendFixedFunction {
                    num_comps: 4,
                    rt: 0,
                    conversion: InternalConversion {
                        memory_format: mali_format << 12 | RgbComponentOrder::RGBA.0,
                        raw: false,
                    },
                },
                ..Default::default()
            },
            ..Default::default()
        }
        .pack()
        .unwrap();
        let b = &desc[blend..blend + Blend::LENGTH];
        assert_eq!(b, mesa_blend, "{name}: the blend descriptor");
        let bw = |k: usize| u32::from_le_bytes(b[4 * k..4 * k + 4].try_into().unwrap());
        assert_eq!(bw(2) & 3, BlendMode::OPAQUE.0, "{name}: opaque");
        assert_eq!(bw(2) >> 3 & 3, 3, "{name}: Num Comps 4");
        assert_eq!(bw(3) & 0x3f_ffff, mali_format << 12, "{name}: the conversion's memory format");
    }
}

/// GL_BLEND reaching the frame for an integer target (it should not: the
/// GL core turns it off, ES 3.0 4.1.8) still gives the opaque descriptor,
/// as st/mesa's blend state for an integer colour buffer does.
#[test]
fn an_integer_target_is_never_blended() {
    use super::blend::{Base, Blending, Channel, Factor, Func};
    let src_alpha = Factor { base: Base::SrcAlpha, invert: false };
    let inv_src_alpha = Factor { base: Base::SrcAlpha, invert: true };
    let ch = Channel { func: Func::Add, src: src_alpha, dst: inv_src_alpha };
    let over = Blending { rgb: ch, alpha: ch };
    for (name, format, _, clear) in CASES {
        let (off, _, at_off) = build(format, clear, None);
        let (on, _, at_on) = build(format, clear, Some(over));
        assert_eq!(on[at_on..at_on + Blend::LENGTH], off[at_off..at_off + Blend::LENGTH], "{name}");
    }
}

/// The layout's sizes: 16 bytes a pixel in memory and in the tile buffer
/// (`pan_format_tib_size`, pan_format.h:127-139, of a 128-bit format).
#[test]
fn an_integer_target_is_sixteen_bytes_a_pixel() {
    for (name, format, _, _) in CASES {
        assert_eq!(format.bytes(), 16, "{name}");
        assert!(format.is_integer(), "{name}");
    }
    for f in [TargetFormat::Rgba8888, TargetFormat::Xrgb8888, TargetFormat::Rgb565, TargetFormat::Rgba16f] {
        assert!(!f.is_integer(), "{f:?}");
    }
}

/// The GL core draws into the two surfaces on the Mali and refuses the
/// other integer ones by name (`rt_format_drawable`, `INTEGER_RT_FORMATS`).
#[test]
fn rgba32i_and_rgba32ui_are_drawable_and_no_other_integer_surface() {
    use core_backend::{
        rt_format_drawable, GLES_SURF_INT_FIRST, GLES_SURF_INT_LAST, GLES_SURF_RGBA32I, GLES_SURF_RGBA32UI,
    };
    for f in GLES_SURF_INT_FIRST..=GLES_SURF_INT_LAST {
        let want = f == GLES_SURF_RGBA32I || f == GLES_SURF_RGBA32UI;
        assert_eq!(rt_format_drawable(f), want, "{}", core_backend::gles_surf_name(f));
    }
}
