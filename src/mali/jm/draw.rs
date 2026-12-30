// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! One draw of the arch-7 builder: the descriptors Mesa 26.2.1's gallium
//! driver emits for a draw on the job manager (`panfrost_single_draw_direct`
//! and `GENX(jm_launch_draw)`) from the GL state of src/mali/draw.rs and
//! the two programs' [`ProgramInfo`], and the job or jobs that run it.
//!
//! `G/` is src/gallium/drivers/panfrost/, `L/` src/panfrost/lib/ of Mesa
//! 26.2.1 (MIT). Each descriptor follows the function it names; where the
//! bytes are pinned, the pin is tools/mali/panfrost's `pf_tri` frame (its
//! `tri_mesa_tests.rs` pins that frame to Mesa's own bytes, and the frame
//! passed on the board), which `tests/mali_jm_tri.rs` compares this
//! builder's frame with byte for byte.
//!
//! The allocation order is `pf_tri`'s: the per-draw varying buffers (in the
//! caller's GPU-only arena, Mesa's `invisible_pool`), the attribute buffers
//! and records, the varying buffers and records, both stages' sysval
//! blocks, uniform buffer tables, uniform blocks, push blocks and samplers,
//! the frame's local storage at its first draw, the viewport, the two
//! Renderer States, the frame's tiler heap and context at its first draw,
//! and the job. Each descriptor is 64-byte aligned where `pf_tri` aligns it
//! so (Mesa's pool aligns each to the descriptor's own alignment, at most
//! 64): only addresses differ from Mesa's order, never a field.

use super::super::arena::{Arena, Block, Pool};
use super::super::blend;
use super::super::draw::{
    draw_box, push_word, sysval, ubo_block_bytes, Cull, DrawCall, PushWord, StencilFace, TargetFormat, Topology,
};
use super::super::frame::FrameError;
use super::super::frame::{FIXED_POINT_SIZE, NOT_BUILT_FRAME_ROOM};
use super::super::genxml::v7::{
    Attribute, AttributeBuffer, AttributeType, Blend, BlendEquation, BlendFixedFunction, BlendFunction, BlendMode,
    BlendOperandA, BlendOperandB, BlendOperandC, BlendShader, ComputeJob, ComputeJobParameters, DepthSource, Draw,
    DrawMode, Format, IndexType, IndexedVertexJob, InternalBlend, InternalConversion, Invocation, JobType,
    LdVarPreload, MessagePreload, MessagePreloadRegisterFormat, MessageType, OcclusionMode, PixelKill,
    PointSizeArrayFormat, Preload, Primitive, PrimitiveSize, RendererState, RgbComponentOrder,
    ShaderRegisterAllocation, Stencil, TilerJob, TilerPointer, UniformBuffer, VarTexPreload, Viewport,
};
use super::frame::{local_storage_block, tiler_context, Context, OpenFrame, END_DESC_BYTES};
use super::job::{Chain, INVALID_JOB_INDEX};
use super::program::{AttributeBase, MessagePreload as Msg, Program, ProgramInfo, Stage, VaryingSlot};
use super::texture;

/// A draw the builder does not build yet.
pub const NOT_BUILT_INSTANCED: &str = "mali jm draw: instanced draws are not built yet";
/// A blend Mesa runs in a blend shader, which the caller did not give
/// (`DrawCall::blend_shader`: the arch-7 compile refused its key, or the
/// key is not one it builds).
pub const NOT_BUILT_BLEND_SHADER: &str = "mali jm draw: this blend's blend shader is not built";
pub const NOT_BUILT_ALPHA_TO_COVERAGE: &str =
    "mali jm draw: alpha to coverage is not built (single-sampled targets only)";
pub const NOT_BUILT_ATTRIBUTE_DIVISOR: &str = "mali jm draw: instance divisors are not built yet";
/// A caller's input that breaks the contract.
pub const INVALID_STAGE: &str = "mali jm draw: the vertex or fragment program is of the other stage";
pub const INVALID_INDEX_BOUNDS: &str =
    "mali jm draw: an indexed draw needs its index bounds (min <= max), and a non-zero first vertex has no meaning there";
pub const INVALID_UBO_COUNT: &str =
    "mali jm draw: a program's ubo_count leaves no room for its sysval or uniform block";
pub const INVALID_PUSH: &str = "mali jm draw: a push word names a sysval slot or a uniform outside the stage's";
pub const INVALID_BLEND_TYPES: &str = "mali jm draw: the fragment program names no register format for target 0";
pub const INVALID_BLEND_SHADER: &str =
    "mali jm draw: a blend shader outside the fragment program's 4 GiB window, or one the blend does not need";

/// `MALI_SPLIT_MIN_EFFICIENT` (v7.xml Invocation `Thread group split`).
const SPLIT_MIN_EFFICIENT: u32 = 2;

/// The special varying buffers (`enum pan_special_varying`, L/pan_shader
/// layout: GENERAL, POSITION, PSIZ, PNTCOORD, FACE, FRAGCOORD) this builder
/// makes; Bifrost has no others (`panfrost_bi_varying_present`,
/// G/pan_cmdstream.c:2585-2632).
const VARY_GENERAL: u32 = 0;
const VARY_POSITION: u32 = 1;
const VARY_PSIZ: u32 = 2;
const VARY_FRAGCOORD: u32 = 5;

/// `pan_varying_index` (G/pan_cmdstream.c:2575-2579).
fn varying_index(present: u32, v: u32) -> u32 {
    (present & ((1 << v) - 1)).count_ones()
}

/// `pan_register_allocation` (L/pan_shader.h): 32 registers a thread when
/// the program needs no more, else 64.
fn register_allocation(work_reg_count: u32) -> ShaderRegisterAllocation {
    if work_reg_count <= 32 {
        ShaderRegisterAllocation::_32_PER_THREAD
    } else {
        ShaderRegisterAllocation::_64_PER_THREAD
    }
}

/// `pan_make_preload` (L/pan_shader.h:74-104) of a vertex or fragment
/// stage, with the FAU slots.
fn preload(stage: Stage, regs: u64, uniform_count: u32) -> Preload {
    let has = |r: u32| regs >> r & 1 != 0;
    let mut p = Preload { uniform_count, ..Preload::default() };
    match stage {
        Stage::Vertex => {
            p.vertex.position_result_address_lo = has(58);
            p.vertex.position_result_address_hi = has(59);
            p.vertex.vertex_id = has(61);
            p.vertex.instance_id = has(62);
        }
        Stage::Fragment => {
            p.fragment.primitive_id = has(57);
            p.fragment.primitive_flags = has(58);
            p.fragment.fragment_position = has(59);
            p.fragment.sample_mask_id = has(61);
            p.fragment.coverage = true;
        }
    }
    p
}

/// `pan_pack_message_preload` (L/pan_shader.h:110-136).
fn message_preload(m: &Msg) -> MessagePreload {
    let register_format = if m.fp16 { MessagePreloadRegisterFormat::F16 } else { MessagePreloadRegisterFormat::F32 };
    match (m.enabled, m.texture) {
        (true, true) => MessagePreload {
            type_: MessageType::VAR_TEX,
            var_tex: VarTexPreload {
                varying_index: m.varying_index,
                texture_index: m.texture_index,
                register_format,
                skip: m.skip,
                zero_lod: m.zero_lod,
            },
            ..MessagePreload::default()
        },
        (true, false) => MessagePreload {
            type_: MessageType::LD_VAR,
            ld_var: LdVarPreload { varying_index: m.varying_index, register_format, num_components: m.num_components },
            ..MessagePreload::default()
        },
        _ => MessagePreload { type_: MessageType::DISABLED, ..MessagePreload::default() },
    }
}

/// `pan_shader_prepare_rsd` with `pan_shader_prepare_bifrost_rsd`
/// (L/pan_shader.h:138-214): the program's part of a Renderer State.
pub(super) fn shader_rsd(p: &Program) -> RendererState {
    let i = &p.info;
    let mut r = RendererState::default();
    r.shader.shader = p.binary;
    r.shader.attribute_count = i.attribute_count;
    r.shader.varying_count = i.varyings.len() as u32;
    r.shader.texture_count = i.texture_count;
    r.shader.sampler_count = i.sampler_count;
    r.properties.shader_contains_barrier = i.info.requires_helper_threads;
    r.properties.uniform_buffer_count = i.ubo_count;
    let fau = i.uniform_count();
    r.properties.shader_register_allocation = register_allocation(i.work_reg_count);
    r.preload = preload(i.stage, i.preload, fau);
    match i.stage {
        Stage::Fragment => {
            r.properties.stencil_from_shader = i.info.writes_stencil;
            /* `pan_depth_source` */
            r.properties.depth_source =
                if i.info.writes_depth { DepthSource::SHADER } else { DepthSource::FIXED_FUNCTION };
            r.properties.shader_modifies_coverage = i.info.writes_coverage || i.info.can_discard;
            r.properties.allow_forward_pixel_to_be_killed = !i.info.writes_global;
            r.properties.shader_wait_dependency_6 = i.wait_6;
            r.properties.shader_wait_dependency_7 = i.wait_7;
            r.message_preload_1 = message_preload(&i.messages[0]);
            r.message_preload_2 = message_preload(&i.messages[1]);
        }
        Stage::Vertex => {
            if let Some(s) = i.secondary {
                r.secondary_preload = preload(Stage::Vertex, s.preload, fau);
                r.secondary_shader = p.binary + u64::from(s.offset);
                r.properties.secondary_shader_register_allocation = register_allocation(s.work_reg_count);
            }
        }
    }
    r
}

/// The Mali draw mode of a GL mode (`pan_draw_mode`, G/pan_cmdstream.h:161-186).
fn draw_mode(t: Topology) -> DrawMode {
    match t {
        Topology::Points => DrawMode::POINTS,
        Topology::Lines => DrawMode::LINES,
        Topology::LineStrip => DrawMode::LINE_STRIP,
        Topology::LineLoop => DrawMode::LINE_LOOP,
        Topology::Triangles => DrawMode::TRIANGLES,
        Topology::TriangleStrip => DrawMode::TRIANGLE_STRIP,
        Topology::TriangleFan => DrawMode::TRIANGLE_FAN,
    }
}

/// The index range of an indexed draw: its smallest and largest index,
/// which Mesa reads from the indices (`panfrost_get_index_buffer_bounded`,
/// G/pan_helpers.c) and the job manager needs (the vertex count and
/// `offset_start` follow it, G/pan_cmdstream.c:3403-3410). The GL core
/// has them (it holds the indices).
pub type IndexBounds = [u32; 2];

/// What [`add_draw`] allocated, by `pf_tri`'s region names; `None` for a
/// descriptor this draw has none of.
#[derive(Clone, Copy, Debug, Default)]
pub struct DrawBlocks {
    pub general_varyings: Option<Block>,
    pub positions: Option<Block>,
    pub point_sizes: Option<Block>,
    pub attribute_buffers: Option<Block>,
    pub attributes: Option<Block>,
    pub varying_buffers: Option<Block>,
    pub vertex_varyings: Option<Block>,
    pub fragment_varyings: Option<Block>,
    pub vertex_sysvals: Option<Block>,
    pub fragment_sysvals: Option<Block>,
    pub vertex_uniform_buffers: Option<Block>,
    pub fragment_uniform_buffers: Option<Block>,
    pub vertex_uniform_block: Option<Block>,
    pub fragment_uniform_block: Option<Block>,
    pub vertex_push_uniforms: Option<Block>,
    pub fragment_push_uniforms: Option<Block>,
    pub vertex_sampler: Option<Block>,
    pub fragment_sampler: Option<Block>,
    /// The stages' texture descriptor tables (`None` without a texture).
    pub vertex_textures: Option<Block>,
    pub fragment_textures: Option<Block>,
    pub viewport: Option<Block>,
    pub vertex_renderer_state: Option<Block>,
    pub fragment_renderer_state: Option<Block>,
    /// The Indexed Vertex job, or the tiler job of a vertex/tiler pair.
    pub tiler_job: Option<Block>,
    /// The vertex job of a vertex/tiler pair.
    pub vertex_job: Option<Block>,
}

/// The first and count of the vertices a draw shades, and Mesa's
/// `offset_start` (G/pan_cmdstream.c:3387-3431, non-instanced).
fn vertex_range(d: &DrawCall<'_, Program<'_>>, bounds: Option<IndexBounds>) -> Result<(u32, i32), FrameError> {
    match (d.indices, bounds) {
        (None, _) => Ok((d.vertex_count, d.first_vertex as i32)),
        (Some(_), Some([lo, hi])) if lo <= hi && d.first_vertex == 0 => Ok((hi - lo + 1, lo as i32)),
        (Some(_), _) => Err(FrameError::Invalid(INVALID_INDEX_BOUNDS)),
    }
}

/// The per-target blend facts of `panfrost_create_blend_state`
/// (G/pan_cmdstream.c:4364-4410) for target 0: enabled (a channel written),
/// opaque, the destination loaded, `alpha_zero_nop`, `alpha_one_store`.
struct BlendInfo {
    enabled: bool,
    opaque: bool,
    load_dest: bool,
    alpha_zero_nop: bool,
    alpha_one_store: bool,
}

fn blend_info(d: &DrawCall<'_, Program<'_>>) -> BlendInfo {
    let mask = u32::from(d.colour_mask & 0xf);
    let b = d.blend.as_ref();
    BlendInfo {
        enabled: mask != 0,
        /* `pan_blend_is_opaque` (L/pan_blend.c:430-458): every channel
         * written and the equation a replace (or blending off) */
        opaque: mask == 0xf && b.is_none_or(blend::is_opaque),
        /* `pan_blend_reads_dest` (:573-600): a masked channel, or an
         * equation reading the destination */
        load_dest: mask != 0xf || b.is_some_and(blend::reads_dest),
        alpha_zero_nop: blend::alpha_zero_nop(b, mask),
        alpha_one_store: blend::alpha_one_store(b, mask),
    }
}

/// `panfrost_fs_required` (G/pan_cmdstream.h:199-233) for one colour
/// target: side effects, alpha to coverage, a channel written, or a depth
/// or stencil the shader writes.
fn fs_required(d: &DrawCall<'_, Program<'_>>) -> bool {
    let i = &d.fs.info.info;
    i.can_discard
        || i.writes_global
        || d.alpha_to_coverage
        || d.colour_mask & 0xf != 0
        || i.writes_depth
        || i.writes_stencil
}

/// The fragment Renderer State: `panfrost_emit_frag_shader`
/// (G/pan_cmdstream.c:619-668), the draw-time part
/// (`panfrost_prepare_fs_state`, :485-617) merged with the program's
/// ([`shader_rsd`]) or, without a fragment shader, with `pan_merge_empty_fs`
/// (:463-482), and the rasterizer's and depth/stencil state's words ORed
/// in (`panfrost_create_rasterizer_state`, :4050-4076;
/// `panfrost_create_depth_stencil_state`, :4222-4297).
fn fragment_rsd(d: &DrawCall<'_, Program<'_>>, required: bool, bi: &BlendInfo) -> RendererState {
    let fs = d.fs;
    let mut r = if required { shader_rsd(fs) } else { RendererState::default() };
    let p = &mut r.properties;
    let has_oq = d.occlusion_query.is_some();
    if required {
        /* `pan_earlyzs_get` of `pan_earlyzs_analyze` (L/pan_earlyzs.c:
         * 31-140) for arch 7 (no forced early update) with the tile
         * buffer's depth not read */
        let i = &fs.info.info;
        let shader_writes_zs = i.writes_depth || i.writes_stencil;
        let late_coverage = i.writes_coverage || i.can_discard || d.alpha_to_coverage;
        let mut late_update = shader_writes_zs || d.alpha_to_coverage;
        let mut late_kill = shader_writes_zs;
        late_update |= late_coverage && (d.zs.writes_zs() || has_oq);
        late_kill |= i.writes_global;
        let eft = fs.info.early_fragment_tests;
        late_update &= !eft;
        late_kill &= !eft;
        let best = |force_early: bool| {
            if d.zs.always_passes() && !force_early {
                PixelKill::WEAK_EARLY
            } else {
                PixelKill::FORCE_EARLY
            }
        };
        p.zs_update_operation = if late_update { PixelKill::FORCE_LATE } else { best(eft) };
        p.pixel_kill_operation = if late_kill { PixelKill::FORCE_LATE } else { best(eft) };
        /* `pan_allow_forward_pixel_to_kill` (G/pan_cmdstream.h:98-111):
         * one target, written unless masked off or not an output */
        let rt_written = fs.info.info.colour_outputs & u32::from(bi.enabled) & 1;
        p.allow_forward_pixel_to_kill = fs.info.can_fpk && rt_written == 1 && !d.alpha_to_coverage && !bi.load_dest;
    } else {
        /* `pan_merge_empty_fs` */
        p.shader_modifies_coverage = true;
        p.allow_forward_pixel_to_kill = true;
        p.allow_forward_pixel_to_be_killed = true;
        p.zs_update_operation = PixelKill::FORCE_EARLY;
        r.multisample_misc.overdraw_alpha0 = true;
        r.multisample_misc.overdraw_alpha1 = true;
    }
    /* single-sampled: `sample_mask` all, no per-sample shading */
    r.multisample_misc.sample_mask = 0xffff;
    /* sprite_coord_mode LOWER_LEFT: GL's UPPER_LEFT origin inverted for an
     * FBO, kept for a window (st_atom_rasterizer.c) */
    r.properties.point_sprite_coord_origin_max_y = !d.flip_y;
    /* `panfrost_overdraw_alpha` (G/pan_cmdstream.h:124-139): only a backed
     * target whose blend is off counts, by its flags */
    let overdraw = |flag: bool| bi.enabled || flag;
    r.multisample_misc.overdraw_alpha0 |= overdraw(bi.alpha_zero_nop);
    r.multisample_misc.overdraw_alpha1 |= overdraw(bi.alpha_one_store);
    r.stencil_mask_misc.alpha_to_coverage = d.alpha_to_coverage;
    if let Some([factor, units]) = d.polygon_offset {
        /* `panfrost_z_depth_offset` (:443-453): a fixed-point depth
         * buffer (D24S8, or none) doubles the units */
        r.depth_units = 2.0 * units;
        r.depth_factor = factor;
        r.stencil_mask_misc.front_facing_depth_bias = true;
        r.stencil_mask_misc.back_facing_depth_bias = true;
    }
    /* the rasterizer: depth clip near and far, no depth clamp, single
     * sampled, lines not rectangular (st/mesa: only when multisampling) */
    let m = &mut r.multisample_misc;
    m.fixed_function_near_discard = true;
    m.fixed_function_far_discard = true;
    m.fixed_function_depth_range_fixed = true;
    m.shader_depth_range_fixed = true;
    r.stencil_mask_misc.aligned_line_ends = true;
    /* the depth/stencil state; the faces are as Mesa packs them (the back
     * one the front when its test is off) */
    m.depth_function = d.zs.depth_func;
    m.depth_write_mask = d.zs.depth_write;
    let s = &mut r.stencil_mask_misc;
    s.stencil_enable = d.zs.stencil_test;
    s.stencil_mask_front = u32::from(d.zs.faces[0].write_mask);
    s.stencil_mask_back = u32::from(d.zs.faces[1].write_mask);
    let face = |f: &StencilFace| Stencil {
        reference_value: u32::from(f.reference),
        mask: u32::from(f.value_mask),
        compare_function: f.func,
        stencil_fail: f.fail,
        depth_fail: f.depth_fail,
        depth_pass: f.depth_pass,
    };
    r.stencil_front = face(&d.zs.faces[0]);
    r.stencil_back = face(&d.zs.faces[1]);
    r
}

/// The blend unit's view of the tile buffer: the dithered blendable format
/// (`pan_dithered_format_from_pipe_format`, L/pan_format.h:355-363, from
/// `pan_blendable_formats`, L/pan_format.c:15-123: `MALI_BLEND_AU_R8G8B8A8`
/// for the 8-bit layouts, `MALI_BLEND_AU_R5G6B5A0` in RGB1 order for
/// RGB565). [`super::frame::begin_frame`] refuses the other layouts.
fn blend_memory_format(f: TargetFormat) -> u32 {
    blend_memory_format_with(f, true)
}

/// The same, dithered or not (`GENX(pan_dithered_format_from_pipe_format)`'s
/// `dithered`: RGB565's AU and PU words; RGBA8's tile buffer format has
/// one).
pub(super) fn blend_memory_format_with(f: TargetFormat, dithered: bool) -> u32 {
    match (f, dithered) {
        (TargetFormat::Rgb565, true) => Format::R5G6B5_AU.0 << 12 | RgbComponentOrder::RGB1.0,
        (TargetFormat::Rgb565, false) => Format::R5G6B5_PU.0 << 12 | RgbComponentOrder::RGB1.0,
        _ => Format::RGBA8_TB.0 << 12 | RgbComponentOrder::RGBA.0,
    }
}

/// A Blend descriptor that writes nothing: "Disable blending", enable off,
/// mode Off, the rest zero (`panfrost_emit_blend`, G/pan_cmdstream.c:300-312;
/// `pan_preload_emit_blend` without a view, G/pan_fb_preload.c:108-114).
pub(super) fn blend_off() -> Result<[u8; 16], FrameError> {
    let replace =
        BlendFunction { a: BlendOperandA::SRC, b: BlendOperandB::SRC, c: BlendOperandC::ZERO, ..Default::default() };
    /* "Disable blending": enable off, mode Off, the rest zero. The
     * packer refuses the equation's zero operands, which v7.xml does not
     * name, so the word is packed as a replace and zeroed after */
    let off = Blend {
        enable: false,
        equation: BlendEquation { rgb: replace, alpha: replace, color_mask: 0 },
        internal: InternalBlend { mode: BlendMode::OFF, ..InternalBlend::default() },
        ..Blend::default()
    };
    let mut b = off.pack()?;
    b[4..8].fill(0);
    Ok(b)
}

/// Render target 0's Blend descriptor (`panfrost_emit_blend`,
/// G/pan_cmdstream.c:285-427): off for a target no channel of which is
/// written; a blend shader's when the blend needs one; else opaque or fixed
/// function with the tile buffer's dithered format and the shader's
/// register format.
fn blend_descriptor(d: &DrawCall<'_, Program<'_>>, bi: &BlendInfo, format: u32) -> Result<[u8; 16], FrameError> {
    let replace =
        BlendFunction { a: BlendOperandA::SRC, b: BlendOperandB::SRC, c: BlendOperandC::ZERO, ..Default::default() };
    if !bi.enabled {
        return blend_off();
    }
    /* an equation fixed function cannot do, or a constant whose channels
     * it reads differ (`panfrost_get_blend`, G/pan_context.c:170-200), is
     * a blend shader's, which the caller names; an opaque blend never is
     * (:186-187) */
    let needs_shader = !bi.opaque && d.blend.as_ref().is_some_and(|b| blend::needs_shader(b, &d.blend_color));
    match (needs_shader, d.blend_shader) {
        (true, Some(pc)) => return blend_shader_descriptor(d, bi, pc),
        (true, None) => return Err(FrameError::NotBuilt(NOT_BUILT_BLEND_SHADER)),
        (false, Some(_)) => return Err(FrameError::Invalid(INVALID_BLEND_SHADER)),
        (false, None) => {}
    }
    let mask = u32::from(d.colour_mask & 0xf);
    let equation = match &d.blend {
        Some(b) => blend::equation(b, mask),
        None => BlendEquation { rgb: replace, alpha: replace, color_mask: mask },
    };
    let constant_mask = d.blend.as_ref().map_or(0, blend::constant_mask);
    let blend_constant = if constant_mask != 0 {
        let chan = if format >> 12 == Format::R5G6B5_AU.0 { 5 } else { 8 };
        blend::constant(constant_mask, &d.blend_color).map_or(0, |c| blend::pack_constant(c, chan))
    } else {
        0
    };
    let mode = if bi.opaque { BlendMode::OPAQUE } else { BlendMode::FIXED_FUNCTION };
    let mut memory_format = format;
    if mode == BlendMode::FIXED_FUNCTION && memory_format & 0xff == RgbComponentOrder::RGB1.0 {
        memory_format = memory_format & !0xff | RgbComponentOrder::RGBA.0;
    }
    let register_format = d.fs.info.blend_types[0];
    let b = Blend {
        load_destination: bi.load_dest,
        enable: true,
        /* GL_DITHER is on by default and the GL core does not turn it off */
        round_to_fb_precision: false,
        blend_constant,
        equation,
        internal: InternalBlend {
            mode,
            fixed_function: BlendFixedFunction {
                num_comps: 4,
                rt: 0,
                alpha_zero_nop: !bi.opaque && bi.alpha_zero_nop,
                alpha_one_store: !bi.opaque && bi.alpha_one_store,
                conversion: InternalConversion { memory_format, register_format, ..InternalConversion::default() },
            },
            ..InternalBlend::default()
        },
        ..Blend::default()
    };
    Ok(b.pack()?)
}

/// Render target 0's Blend descriptor with the blend shader at `pc`
/// (`panfrost_emit_blend`, G/pan_cmdstream.c:330-385 on v7): word 0's
/// flags without a constant (the shader reads the constants from the
/// sysvals), no equation (word 1 zero), mode Shader with the low 32 bits
/// of the shader's address and the fragment program's return address
/// (`binary + bifrost.blend[0].return_offset`, 0 when the program ends with
/// its `BLEND`). The two programs share the upper 32 bits (Mesa asserts
/// it, :366-372).
fn blend_shader_descriptor(d: &DrawCall<'_, Program<'_>>, bi: &BlendInfo, pc: u64) -> Result<[u8; 16], FrameError> {
    let fs = d.fs;
    if pc >> 32 != fs.binary >> 32 || pc & 0xf != 0 {
        return Err(FrameError::Invalid(INVALID_BLEND_SHADER));
    }
    let ret = fs.info.blend_returns[0];
    let return_value = if ret != 0 { (fs.binary + u64::from(ret)) as u32 } else { 0 };
    let replace =
        BlendFunction { a: BlendOperandA::SRC, b: BlendOperandB::SRC, c: BlendOperandC::ZERO, ..Default::default() };
    let b = Blend {
        load_destination: bi.load_dest,
        enable: true,
        /* GL_DITHER is on by default and the GL core does not turn it off */
        round_to_fb_precision: false,
        equation: BlendEquation { rgb: replace, alpha: replace, color_mask: 0 },
        internal: InternalBlend {
            mode: BlendMode::SHADER,
            shader: BlendShader { return_value, pc: pc as u32 },
            ..InternalBlend::default()
        },
        ..Blend::default()
    };
    /* the packer refuses the equation's zero operands, which v7.xml does
     * not name: packed as a replace and zeroed after, as `blend_off` */
    let mut out = b.pack()?;
    out[4..8].fill(0);
    Ok(out)
}

/// The varying records of one stage (`panfrost_bi_emit_varying_descs`,
/// G/pan_cmdstream.c:2740-2826, and `panfrost_bi_emit_varying`, :2705-2738):
/// gl_Position and gl_PointSize their special buffers, a generic varying
/// the other stage has too the general buffer at the vertex shader's
/// offset in this stage's own format, any other a constant. The two
/// formats differ when the vertex shader stores a highp varying as uint32
/// and the fragment shader interpolates it as fp32 (:2795-2801: the
/// fragment record takes its own base type with the vertex shader's size
/// and count, which the program's record already holds); a fragment record
/// in the vertex shader's format would read the stored bits as integers.
fn varying_records(
    desc: &mut Arena,
    this: &ProgramInfo,
    other: &ProgramInfo,
    present: u32,
) -> Result<Option<Block>, FrameError> {
    if this.varyings.is_empty() {
        return Ok(None);
    }
    let out = desc.alloc(Attribute::LENGTH * this.varyings.len(), 64)?;
    let (vs, _fs) = if this.stage == Stage::Vertex { (this, other) } else { (other, this) };
    for (i, v) in this.varyings.iter().enumerate() {
        let special = |buf: u32, f: Format| Attribute {
            buffer_index: varying_index(present, buf),
            offset_enable: false,
            format: f.0 << 12,
            offset: 0,
        };
        let rec = match v.slot {
            VaryingSlot::Position if this.stage == Stage::Vertex => special(VARY_POSITION, Format::SNAP_4),
            VaryingSlot::Position => special(VARY_FRAGCOORD, Format::RGBA32F),
            VaryingSlot::PointSize => special(VARY_PSIZ, Format::R16F),
            VaryingSlot::Generic(_) => {
                let linked = other.varyings.iter().any(|o| o.slot == v.slot);
                let src = vs.varyings.iter().find(|o| o.slot == v.slot);
                match (linked, src) {
                    (true, Some(s)) => {
                        Attribute { buffer_index: 0, offset_enable: false, format: v.format, offset: s.offset as i32 }
                    }
                    _ => {
                        Attribute { buffer_index: 0, offset_enable: false, format: Format::CONSTANT.0 << 12, offset: 0 }
                    }
                }
            }
        };
        desc.write(out, i * Attribute::LENGTH, &rec.pack()?)?;
    }
    Ok(Some(out))
}

/// One stage's uniform buffer table (`panfrost_emit_const_buf`,
/// G/pan_cmdstream.c:1503-1577): `ubo_count` less the sysval buffer, plus
/// one, entries of 16-byte units; the sysval block at UBO 1
/// (`PAN_UBO_SYSVALS`, G/pan_context.h:320), the uniform block at UBO 0.
fn ubo_table(
    desc: &mut Arena,
    table: Block,
    sysvals: Option<Block>,
    block: Option<(Block, usize)>,
) -> Result<(), FrameError> {
    let mut put = |idx: usize, gpu: u64, bytes: usize| -> Result<(), FrameError> {
        let at = idx * UniformBuffer::LENGTH;
        if at + UniformBuffer::LENGTH > table.len {
            return Err(FrameError::Invalid(INVALID_UBO_COUNT));
        }
        /* `panfrost_emit_ubo` (:1437-1459): 16-byte entries, at most 4096 */
        let entries = (bytes.div_ceil(16) as u32).min(4096);
        desc.write(table, at, &UniformBuffer { entries, pointer: gpu }.pack()?)?;
        Ok(())
    };
    if let Some(s) = sysvals {
        put(1, s.gpu, s.len)?;
    }
    if let Some((b, bytes)) = block {
        put(0, b.gpu, bytes)?;
    }
    Ok(())
}

/// Whether the draw's `jobs` jobs, allocated in `desc`, can go on `chain`.
/// Every refusal is made here, before the first of them is linked:
/// [`Chain::add_job`] writes the previous header's `Next`, which no rewind of
/// the arena takes back. A chain that holds jobs takes no draw that leaves
/// less than the frame's end needs ([`END_DESC_BYTES`], as arch 10's
/// `frame::add_draw`), so a frame that holds its draws can always be ended.
fn room_to_link(desc: &Arena, chain: &Chain, jobs: u16) -> Result<(), FrameError> {
    if chain.first_job != 0 && desc.capacity() - desc.top() < END_DESC_BYTES {
        return Err(FrameError::NotBuilt(NOT_BUILT_FRAME_ROOM));
    }
    if chain.job_index.checked_add(jobs).is_none() {
        return Err(FrameError::Invalid(INVALID_JOB_INDEX));
    }
    Ok(())
}

/// Adds draw `d` to the frame: its descriptors in `desc`, its varying
/// buffers in `varyings` (GPU-only memory, Mesa's `invisible_pool`, a pool
/// its owner grows as Mesa's grows by BOs, G/pan_job.c:84-86), its
/// job or jobs on the frame's vertex/tiler chain. `bounds` are the index
/// bounds of an indexed draw. A draw whose box is empty (the viewport and
/// scissor leave no pixel) is not drawn (`scissor_culls_everything`,
/// G/pan_cmdstream.c:819-820): `Ok(None)`.
pub fn add_draw(
    desc: &mut Arena,
    varyings: &mut Pool,
    ctx: &Context,
    open: &mut OpenFrame,
    d: &DrawCall<'_, Program<'_>>,
    bounds: Option<IndexBounds>,
) -> Result<Option<DrawBlocks>, FrameError> {
    let (vs, fs) = (&d.vs.info, &d.fs.info);
    if vs.stage != Stage::Vertex || fs.stage != Stage::Fragment {
        return Err(FrameError::Invalid(INVALID_STAGE));
    }
    let not_built = |c: bool, why| if c { Err(FrameError::NotBuilt(why)) } else { Ok(()) };
    not_built(d.instance_count > 1, NOT_BUILT_INSTANCED)?;
    not_built(d.alpha_to_coverage, NOT_BUILT_ALPHA_TO_COVERAGE)?;
    not_built(d.attributes.iter().any(|a| a.instance_divisor != 0), NOT_BUILT_ATTRIBUTE_DIVISOR)?;
    let (count, offset_start) = vertex_range(d, bounds)?;
    if count == 0 || d.instance_count == 0 {
        return Ok(None);
    }
    let t = open.target;
    let Some([minx, miny, maxx, maxy]) = draw_box(d, &t) else {
        return Ok(None);
    };
    for (p, uniforms) in [(vs, d.vs_uniforms), (fs, d.fs_uniforms)] {
        let ok = p.info.push.iter().all(|w| match *w {
            PushWord::Sysval { sysval, component } => sysval < p.info.sysvals.len() && component < 4,
            PushWord::Uniform { dword } => dword < uniforms.len(),
            PushWord::UniformHalves { lo, hi } => lo < uniforms.len() && hi.is_none_or(|h| h < uniforms.len()),
            _ => true,
        }) && p.info.ubo.iter().all(|r| r.dword() + r.comps() <= uniforms.len());
        if !ok {
            return Err(FrameError::Invalid(INVALID_PUSH));
        }
    }
    let mut out = DrawBlocks::default();
    let writes_psiz = vs.varyings.iter().any(|v| v.slot == VaryingSlot::PointSize);

    /* the varying buffers (`panfrost_bi_emit_varying_descriptor`,
     * G/pan_cmdstream.c:2840-2936): general (stride `generic_size_B`) and
     * position always, point size when written, one record a buffer and a
     * zeroed one ("Suppress prefetch on Bifrost") */
    let present = 1 << VARY_GENERAL | 1 << VARY_POSITION | u32::from(writes_psiz) << VARY_PSIZ;
    let stride = vs.info.varying_bytes;
    let vary_buf = |a: &mut Pool, stride: u32| -> Result<(Block, AttributeBuffer), FrameError> {
        let size = stride * count;
        let b = a.alloc(size as usize, 64)?;
        Ok((b, AttributeBuffer { type_: AttributeType::_1D, pointer: b.gpu, stride, size, ..Default::default() }))
    };
    let mut vbufs = [[0u8; AttributeBuffer::LENGTH]; 4];
    if stride > 0 {
        let (b, rec) = vary_buf(varyings, stride)?;
        out.general_varyings = Some(b);
        vbufs[0] = rec.pack()?;
    }
    let (pos, rec) = vary_buf(varyings, 16)?;
    out.positions = Some(pos);
    vbufs[1] = rec.pack()?;
    if writes_psiz {
        let (b, rec) = vary_buf(varyings, 2)?;
        out.point_sizes = Some(b);
        vbufs[2] = rec.pack()?;
    }
    /* the buffers and the zeroed record after them */
    let nvbufs = present.count_ones() as usize + 1;

    /* the attributes (`panfrost_emit_vertex_data`, :2305-2555): one buffer
     * an attribute, its address rounded down to 64 bytes and the record's
     * offset carrying the rest, the count rounded up to even, then an empty
     * buffer that stops the Bifrost prefetch; unbound attributes the
     * shader reads are constants */
    let nbufs = d.attributes.len();
    let records = (vs.attribute_count as usize).max(nbufs);
    let attr_bufs = desc.alloc(AttributeBuffer::LENGTH * (nbufs.next_multiple_of(2) + 1), 64)?;
    out.attribute_buffers = Some(attr_bufs);
    let attributes = if records == 0 { None } else { Some(desc.alloc(Attribute::LENGTH * records, 64)?) };
    out.attributes = attributes;
    for (i, a) in d.attributes.iter().enumerate() {
        let raw = a.buffer.gpu + u64::from(a.offset);
        let addr = raw & !63;
        let size = (u64::from(a.buffer.size) + (raw - addr)).saturating_sub(u64::from(a.offset)) as u32;
        let buf =
            AttributeBuffer { type_: AttributeType::_1D, pointer: addr, stride: a.stride, size, ..Default::default() };
        desc.write(attr_bufs, i * AttributeBuffer::LENGTH, &buf.pack()?)?;
        /* the format of `components` 32-bit floats (pan_format.c:451-454:
         * R32F, RG32F, RGB32F, RGBA32F; the component order RGB1 below four),
         * or of 32-bit integers for an int or uint input, whose load
         * converts nothing (:435-443, :537-547: the same orders), which the
         * GL core widened glVertexAttribIPointer's array to */
        let order = if a.components < 4 { RgbComponentOrder::RGB1 } else { RgbComponentOrder::RGBA };
        let base = vs.attribute_types.get(i).copied().unwrap_or(AttributeBase::Float);
        let f = match (base, a.components) {
            (AttributeBase::Float, 1) => Format::R32F,
            (AttributeBase::Float, 2) => Format::RG32F,
            (AttributeBase::Float, 3) => Format::RGB32F,
            (AttributeBase::Float, _) => Format::RGBA32F,
            (AttributeBase::Int, 1) => Format::R32I,
            (AttributeBase::Int, 2) => Format::RG32I,
            (AttributeBase::Int, 3) => Format::RGB32I,
            (AttributeBase::Int, _) => Format::RGBA32I,
            (AttributeBase::Uint, 1) => Format::R32UI,
            (AttributeBase::Uint, 2) => Format::RG32UI,
            (AttributeBase::Uint, 3) => Format::RGB32UI,
            (AttributeBase::Uint, _) => Format::RGBA32UI,
        };
        let rec = Attribute {
            buffer_index: i as u32,
            offset_enable: true,
            format: f.0 << 12 | order.0,
            offset: (raw - addr) as i32,
        };
        if let Some(at) = attributes {
            desc.write(at, i * Attribute::LENGTH, &rec.pack()?)?;
        }
    }
    /* "We need an empty attrib buf to stop the prefetching on Bifrost":
     * packed with its defaults (a 1D buffer at 0) right after the last
     * buffer, the even-rounding's spare slot after it left zero
     * (:2498-2500) */
    desc.write(attr_bufs, nbufs * AttributeBuffer::LENGTH, &AttributeBuffer::default().pack()?)?;
    if let Some(at) = attributes {
        for i in nbufs..records {
            /* MALI_PACK_FMT(CONSTANT, 0000, L) */
            let constant = Attribute { format: Format::CONSTANT.0 << 12, ..Attribute::default() };
            desc.write(at, i * Attribute::LENGTH, &constant.pack()?)?;
        }
    }
    let vary_bufs = desc.alloc(AttributeBuffer::LENGTH * nvbufs, 64)?;
    for (i, r) in vbufs.iter().take(nvbufs - 1).enumerate() {
        desc.write(vary_bufs, i * AttributeBuffer::LENGTH, r)?;
    }
    out.varying_buffers = Some(vary_bufs);
    out.vertex_varyings = varying_records(desc, vs, fs, present)?;
    out.fragment_varyings = varying_records(desc, fs, vs, present)?;

    /* the uniforms of both stages (`panfrost_emit_const_buf`,
     * :1503-1651): the sysval blocks, the UBO tables, the uniform blocks,
     * the push blocks (`fau.count` words, as Mesa uploads them) */
    let flip = d.flip_y.then_some(t.height);
    let stages = [(vs, d.vs_uniforms), (fs, d.fs_uniforms)];
    let mut sys = [None, None];
    for (k, (p, _)) in stages.iter().enumerate() {
        if !p.info.sysvals.is_empty() {
            let b = desc.alloc(16 * p.info.sysvals.len(), 16)?;
            for (i, s) in p.info.sysvals.iter().enumerate() {
                for c in 0..4 {
                    let v = sysval(*s, c, &d.viewport, flip, &d.blend_color);
                    desc.write(b, 16 * i + 4 * c, &v.to_le_bytes())?;
                }
            }
            sys[k] = Some(b);
        }
    }
    out.vertex_sysvals = sys[0];
    out.fragment_sysvals = sys[1];
    /* the uniform blocks are uploaded after the tables in Mesa
     * (`panfrost_map_constant_buffer_gpu` after the table's allocation);
     * the tables name them, so their places are taken first */
    let mut table_blocks = [None, None];
    let mut tables = [None, None];
    for (k, (p, _)) in stages.iter().enumerate() {
        let n = p.ubo_count.checked_sub(u32::from(sys[k].is_some())).ok_or(FrameError::Invalid(INVALID_UBO_COUNT))?
            as usize
            + 1;
        tables[k] = Some(desc.alloc(UniformBuffer::LENGTH * n, 16)?);
    }
    for (k, (p, uniforms)) in stages.iter().enumerate() {
        let bytes = ubo_block_bytes(p.info.ubo);
        if bytes > 0 {
            let b = desc.alloc(bytes, 16)?;
            for r in p.info.ubo {
                for w in 0..r.words() {
                    desc.write(b, 4 * (r.word() + w), &r.value(w, uniforms).to_le_bytes())?;
                }
            }
            table_blocks[k] = Some((b, bytes));
        }
    }
    for k in 0..2 {
        let tb = tables[k].ok_or(FrameError::Invalid(INVALID_UBO_COUNT))?;
        ubo_table(desc, tb, sys[k], table_blocks[k])?;
    }
    out.vertex_uniform_buffers = tables[0];
    out.fragment_uniform_buffers = tables[1];
    out.vertex_uniform_block = table_blocks[0].map(|b| b.0);
    out.fragment_uniform_block = table_blocks[1].map(|b| b.0);
    let mut push = [None, None];
    for (k, (p, uniforms)) in stages.iter().enumerate() {
        if !p.info.push.is_empty() {
            /* the Renderer State's uniform_count counts 64-bit slots, so
             * an odd count's last slot reads one word past the program's:
             * zero (Mesa's is whatever its fresh pool holds, zero on a
             * first frame) rather than a stale word of the arena */
            let n = p.info.push.len();
            let b = desc.alloc(4 * n.next_multiple_of(2), 16)?;
            for (i, w) in p.info.push.iter().enumerate() {
                desc.write(b, 4 * i, &push_word(*w, p.info.sysvals, d, t.height, uniforms).to_le_bytes())?;
            }
            if n % 2 == 1 {
                desc.write(b, 4 * n, &0u32.to_le_bytes())?;
            }
            push[k] = Some(b);
        }
    }
    out.vertex_push_uniforms = push[0];
    out.fragment_push_uniforms = push[1];
    /* each stage's textures and samplers (texture.rs): "We always need
     * at least 1 sampler for txf to work" (`panfrost_emit_sampler_descriptors`,
     * :2022-2043), so a stage without textures has the workaround one */
    let (vs_tex, vs_samplers) = texture::stage_tables(desc, d.vs_textures)?;
    let (fs_tex, fs_samplers) = texture::stage_tables(desc, d.textures)?;
    out.vertex_sampler = Some(vs_samplers);
    out.fragment_sampler = Some(fs_samplers);
    out.vertex_textures = vs_tex;
    out.fragment_textures = fs_tex;

    /* the frame's local storage, at its first draw; its contents at the
     * frame's end (`emit_tls`, :2960-2972) */
    open.tls_size = open.tls_size.max(vs.tls_size).max(fs.tls_size);
    let tls = local_storage_block(desc, open)?;

    /* the viewport (`panfrost_emit_viewport`, :774-855, the arm below arch
     * 12): the depth range ordered and saturated, the box inclusive */
    let (near, far) = (d.viewport.near.clamp(0.0, 1.0), d.viewport.far.clamp(0.0, 1.0));
    let vp = Viewport {
        minimum_z: near.min(far),
        maximum_z: near.max(far),
        scissor_minimum_x: minx,
        scissor_minimum_y: miny,
        scissor_maximum_x: maxx - 1,
        scissor_maximum_y: maxy - 1,
        ..Viewport::default()
    };
    let viewport = desc.upload(&vp.pack()?, 64)?;
    out.viewport = Some(viewport);

    /* the Renderer States */
    let vs_rsd = desc.upload(&shader_rsd(d.vs).pack()?, 64)?;
    out.vertex_renderer_state = Some(vs_rsd);
    let required = fs_required(d);
    let bi = blend_info(d);
    /* one descriptor for the one target, and one for each output past it
     * (dEQP fragdata.valid_dynamic_index stores all of gl_FragData's 8):
     * off, so that every BLEND the program runs reads one that writes
     * nothing, as arch 10's frame has them (src/mali/frame.rs). Mesa packs
     * the targets' alone (`MAX2(nr_cbufs, 1)`, G/pan_cmdstream.c:684-701),
     * and the other BLENDs read what its pool holds after them */
    let blends = (u32::BITS - d.fs.info.info.colour_outputs.leading_zeros()).max(1) as usize;
    let fs_rsd = desc.alloc(RendererState::LENGTH + Blend::LENGTH * blends, 64)?;
    desc.write(fs_rsd, 0, &fragment_rsd(d, required, &bi).pack()?)?;
    desc.write(fs_rsd, RendererState::LENGTH, &blend_descriptor(d, &bi, blend_memory_format(t.format))?)?;
    for k in 1..blends {
        desc.write(fs_rsd, RendererState::LENGTH + Blend::LENGTH * k, &blend_off()?)?;
    }
    out.fragment_renderer_state = Some(fs_rsd);

    /* the tiler context, at the frame's first draw (`jm_emit_tiler_desc`,
     * G/pan_jm.c:409-460; Mesa makes it after the job, inside
     * `jm_emit_tiler_job`) */
    let tiler = tiler_context(desc, ctx, open)?;

    /* the job (`GENX(jm_launch_draw)`, G/pan_jm.c:951-1027) */
    let invocation = Invocation {
        invocations: count - 1,
        workgroups_z_shift: 32,
        thread_group_split: SPLIT_MIN_EFFICIENT,
        ..Invocation::default()
    }
    .pack()?;
    let points = d.primitive == Topology::Points;
    let lines = d.primitive.lines();
    let psiz_array = writes_psiz && points;
    /* `jm_emit_primitive` (:693-765) for arch 7 */
    let primitive = Primitive {
        draw_mode: draw_mode(d.primitive),
        point_size_array_format: if psiz_array { PointSizeArrayFormat::FP16 } else { PointSizeArrayFormat::NONE },
        /* lines take the provoking vertex from the draw's
         * `flat_shading_vertex`; GL's is the last (flatshade_first off) */
        first_provoking_vertex: lines,
        low_depth_cull: true,
        high_depth_cull: true,
        secondary_shader: vs.secondary.is_some(),
        job_task_split: 6,
        index_count: u64::from(d.vertex_count),
        index_type: match d.indices {
            Some(i) if i.size == 4 => IndexType::UINT32,
            Some(_) => IndexType::UINT16,
            None => IndexType::NONE,
        },
        base_vertex_offset: if d.indices.is_some() { -offset_start } else { 0 },
        indices: d.indices.map_or(0, |i| i.gpu),
        ..Primitive::default()
    }
    .pack()?;
    /* `panfrost_emit_primitive_size` (G/pan_cmdstream.h:144-157) */
    let prim_size = if psiz_array {
        PrimitiveSize { size_array: out.point_sizes.map_or(0, |b| b.gpu), ..PrimitiveSize::default() }
    } else {
        PrimitiveSize { fixed_sized: if points { FIXED_POINT_SIZE } else { d.line_width }, ..PrimitiveSize::default() }
    }
    .pack()?;
    /* `jm_emit_tiler_draw` (:514-691), the arm below arch 9, with
     * `jm_emit_draw_descs` (:461-473) */
    let culls = d.primitive.polygon() && d.cull != Cull::None;
    let cull_front = culls && ((d.cull == Cull::Cw) == d.front_cw);
    let varyings_or_0 = |b: Option<Block>| b.map_or(0, |b| b.gpu);
    let fragment_draw = Draw {
        /* gallium's front_ccw: GL's for a window, inverted for an FBO */
        front_face_ccw: d.front_cw != d.flip_y,
        cull_front_face: cull_front,
        cull_back_face: culls && !cull_front,
        occlusion_query: if d.occlusion_query.is_some() { OcclusionMode::PREDICATE } else { OcclusionMode::DISABLED },
        occlusion: d.occlusion_query.unwrap_or(0),
        position: pos.gpu,
        state: fs_rsd.gpu,
        viewport: viewport.gpu,
        varyings: varyings_or_0(out.fragment_varyings),
        varying_buffers: if out.fragment_varyings.is_some() { vary_bufs.gpu } else { 0 },
        thread_storage: tls,
        offset_start,
        uniform_buffers: tables[1].map_or(0, |b| b.gpu),
        push_uniforms: varyings_or_0(push[1]),
        samplers: out.fragment_sampler.map_or(0, |b| b.gpu),
        textures: varyings_or_0(out.fragment_textures),
        ..Draw::default()
    }
    .pack()?;
    /* `jm_emit_vertex_draw` (:477-489) */
    let vertex_draw = Draw {
        state: vs_rsd.gpu,
        attributes: attributes.map_or(0, |b| b.gpu),
        attribute_buffers: attr_bufs.gpu,
        varyings: varyings_or_0(out.vertex_varyings),
        varying_buffers: if out.vertex_varyings.is_some() { vary_bufs.gpu } else { 0 },
        thread_storage: tls,
        offset_start,
        uniform_buffers: tables[0].map_or(0, |b| b.gpu),
        push_uniforms: varyings_or_0(push[0]),
        samplers: out.vertex_sampler.map_or(0, |b| b.gpu),
        textures: varyings_or_0(out.vertex_textures),
        ..Draw::default()
    }
    .pack()?;
    let tiler_ptr = TilerPointer { address: tiler }.pack()?;
    if vs.idvs {
        let job = desc.alloc(IndexedVertexJob::LENGTH, 64)?;
        desc.write(job, IndexedVertexJob::INVOCATION_OFFSET, &invocation)?;
        desc.write(job, IndexedVertexJob::PRIMITIVE_OFFSET, &primitive)?;
        desc.write(job, IndexedVertexJob::PRIMITIVE_SIZE_OFFSET, &prim_size)?;
        desc.write(job, IndexedVertexJob::TILER_OFFSET, &tiler_ptr)?;
        desc.write(job, IndexedVertexJob::FRAGMENT_DRAW_OFFSET, &fragment_draw)?;
        desc.write(job, IndexedVertexJob::VERTEX_DRAW_OFFSET, &vertex_draw)?;
        room_to_link(desc, &open.vtc, 1)?;
        open.vtc.add_job(desc, job, JobType::INDEXED_VERTEX, false, 0)?;
        out.tiler_job = Some(job);
    } else {
        /* a vertex job, then a tiler job that waits for it
         * (`jm_emit_vertex_job`, :491-512; `jm_push_vertex_tiler_jobs`,
         * :935-947) */
        let vjob = desc.alloc(ComputeJob::LENGTH, 64)?;
        let tjob = desc.alloc(TilerJob::LENGTH, 64)?;
        desc.write(vjob, ComputeJob::INVOCATION_OFFSET, &invocation)?;
        desc.write(vjob, ComputeJob::PARAMETERS_OFFSET, &ComputeJobParameters { job_task_split: 5 }.pack()?)?;
        desc.write(vjob, ComputeJob::DRAW_OFFSET, &vertex_draw)?;
        desc.write(tjob, TilerJob::INVOCATION_OFFSET, &invocation)?;
        desc.write(tjob, TilerJob::PRIMITIVE_OFFSET, &primitive)?;
        desc.write(tjob, TilerJob::PRIMITIVE_SIZE_OFFSET, &prim_size)?;
        desc.write(tjob, TilerJob::TILER_OFFSET, &tiler_ptr)?;
        desc.write(tjob, TilerJob::DRAW_OFFSET, &fragment_draw)?;
        room_to_link(desc, &open.vtc, 2)?;
        let v = open.vtc.add_job(desc, vjob, JobType::VERTEX, false, 0)?;
        open.vtc.add_job(desc, tjob, JobType::TILER, false, v)?;
        out.vertex_job = Some(vjob);
        out.tiler_job = Some(tjob);
    }
    Ok(Some(out))
}
