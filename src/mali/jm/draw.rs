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
    draw_box, push_word, sysval, ubo_block_bytes, ComponentType, Cull, DrawCall, PushWord, SampledTexture, StencilFace,
    Sysval, TargetFormat, Topology, VertexAttribute,
};
use super::super::frame::{npot_divisor, FrameError, FIXED_POINT_SIZE, MAX_COLOUR_TARGETS};
use super::super::genxml::v7::{
    Attribute, AttributeBuffer, AttributeBufferContinuationNpot, AttributeType, Blend, BlendEquation,
    BlendFixedFunction, BlendFunction, BlendMode, BlendOperandA, BlendOperandB, BlendOperandC, BlendShader, ComputeJob,
    ComputeJobParameters, DepthSource, Draw, DrawMode, Format, IndexType, IndexedVertexJob, InternalBlend,
    InternalConversion, Invocation, JobType, LdVarPreload, MessagePreload, MessagePreloadRegisterFormat, MessageType,
    OcclusionMode, PixelKill, PointSizeArrayFormat, Preload, Primitive, PrimitiveSize, RendererState,
    RgbComponentOrder, ShaderRegisterAllocation, Stencil, TilerJob, TilerPointer, UniformBuffer, VarTexPreload,
    Viewport,
};
use super::frame::{local_storage_block, tile, tiler_context, Context, OpenFrame};
use super::packed::Packed;
use super::program::{AttributeBase, MessagePreload as Msg, Program, ProgramInfo, Stage, VaryingSlot};
use super::repeat::{
    AttributeBlocks, FragmentState, LastJob, Programs, StageConstants, SysvalState, TextureBlocks, SYSVALS_KEPT,
};
use super::target::{register_format, TileFormat};
use super::texture;

/// An instanced draw whose vertex and instance counts do not fit the
/// Invocation's 32 bits together, or whose varying buffers do not fit 32
/// bits.
pub const NOT_BUILT_INSTANCES: &str = "mali jm draw: an instanced draw of more vertices than one job runs is not built";
/// A blend Mesa runs in a blend shader, which the caller did not give
/// (`DrawCall::blend_shader`: the arch-7 compile refused its key, or the
/// key is not one it builds).
pub const NOT_BUILT_BLEND_SHADER: &str = "mali jm draw: this blend's blend shader is not built";
pub const NOT_BUILT_ALPHA_TO_COVERAGE: &str =
    "mali jm draw: alpha to coverage is not built (single-sampled targets only)";
/// A caller's input that breaks the contract.
pub const INVALID_STAGE: &str = "mali jm draw: the vertex or fragment program is of the other stage";
pub const INVALID_INDEX_BOUNDS: &str =
    "mali jm draw: an indexed draw needs its index bounds (min <= max), and a non-zero first vertex has no meaning there";
pub const INVALID_ATTRIBUTE_OFFSET: &str =
    "mali jm draw: a per-instance attribute's offset less the vertices before the draw's first does not fit 32 bits";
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
/// `offset_start` (G/pan_cmdstream.c:3387-3414).
fn vertex_range(d: &DrawCall<'_, Program<'_>>, bounds: Option<IndexBounds>) -> Result<(u32, i32), FrameError> {
    match (d.indices, bounds) {
        (None, _) => Ok((d.vertex_count, d.first_vertex as i32)),
        (Some(_), Some([lo, hi])) if lo <= hi && d.first_vertex == 0 => Ok((hi - lo + 1, lo as i32)),
        (Some(_), _) => Err(FrameError::Invalid(INVALID_INDEX_BOUNDS)),
    }
}

/// `pan_padded_vertex_count` (L/pan_encoder.h:53-95): the vertices one
/// instance of an instanced draw takes in the linear vertex number the
/// hardware counts, rounded up to the (2p + 1) << r with p below 8 that
/// the `Instance Size` and the modulus fields hold. 2^32 for a count whose
/// round-up is that.
fn padded_vertex_count(count: u32) -> u64 {
    if count < 10 {
        return u64::from(count);
    }
    if count < 20 {
        return u64::from(count).next_multiple_of(2);
    }
    let n = 28 - count.leading_zeros();
    let nibble = count >> n & 0xf;
    match nibble >> 1 & 3 {
        0 if nibble & 1 == 0 => 9 << n,
        0 => 5 << (n + 1),
        1 => 3 << (n + 2),
        2 => 7 << (n + 1),
        _ => 1u64 << (n + 4),
    }
}

/// How a draw's vertices are numbered (`panfrost_draw_get_vertex_count`,
/// G/pan_cmdstream.c:3416-3430).
#[derive(Clone, Copy)]
struct Instances {
    count: u32,
    /// Mesa's `padded_count`: the vertex count itself without instancing.
    padded: u32,
    /// The vertices of every instance together, padded: what the varying
    /// buffers hold.
    total: u32,
}

/// The [`Instances`] of a draw of `count` vertices an instance. With
/// index-driven vertex shading the count is rounded up to 4 first, so that
/// two instances' 16-byte positions share no cache line (:3419-3426).
fn instances(count: u32, instance_count: u32, idvs: bool) -> Result<Instances, FrameError> {
    if instance_count <= 1 {
        return Ok(Instances { count: 1, padded: count, total: count });
    }
    let too_many = FrameError::NotBuilt(NOT_BUILT_INSTANCES);
    let aligned = if idvs { count.checked_next_multiple_of(4).ok_or(too_many)? } else { count };
    let padded = u32::try_from(padded_vertex_count(aligned)).map_err(|_| too_many)?;
    let total = padded.checked_mul(instance_count).ok_or(too_many)?;
    Ok(Instances { count: instance_count, padded, total })
}

/// The Invocation of a draw (`GENX(jm_launch_draw)`, G/pan_jm.c:964-980):
/// the vertices less one, then for an instanced draw the instances less
/// one above them (`pan_pack_work_groups_compute` of 1 by `count` by the
/// instances, L/pan_encoder.h:183-247).
fn invocation(count: u32, n: &Instances) -> Result<Invocation, FrameError> {
    let i = Invocation {
        invocations: count - 1,
        workgroups_z_shift: 32,
        thread_group_split: SPLIT_MIN_EFFICIENT,
        ..Invocation::default()
    };
    if n.count <= 1 {
        return Ok(i);
    }
    /* `util_logbase2_ceil` */
    let bits = |v: u32| u32::BITS - (v - 1).leading_zeros();
    let shift = bits(count);
    if shift + bits(n.count) > 32 {
        return Err(FrameError::NotBuilt(NOT_BUILT_INSTANCES));
    }
    Ok(Invocation { invocations: (count - 1) | ((n.count - 1) << shift), workgroups_z_shift: shift, ..i })
}

/// The Attribute Buffer of one attribute (`panfrost_emit_vertex_data`,
/// G/pan_cmdstream.c:2393-2460), `base` its type, address, stride and size
/// without instancing, and the continuation record an `1D NPOT Divisor`
/// one has after it.
///
/// - One instance: a per-instance array is its first element for every
///   vertex, stride 0.
/// - Several: a per-vertex array repeats every `padded` vertices (`1D
///   Modulus`), and a per-instance one moves on every `padded` times its
///   divisor of them (`1D POT Divisor`, `1D NPOT Divisor`). A product past
///   32 bits is past every vertex number a draw has, so such an array too
///   is its first element (Mesa's product wraps there).
fn attribute_buffer(
    base: AttributeBuffer,
    divisor: u32,
    n: &Instances,
) -> (AttributeBuffer, Option<AttributeBufferContinuationNpot>) {
    let first_element = AttributeBuffer { stride: 0, ..base };
    if n.count <= 1 {
        return (if divisor != 0 { first_element } else { base }, None);
    }
    if divisor == 0 {
        return (AttributeBuffer { type_: AttributeType::_1D_MODULUS, divisor: n.padded, ..base }, None);
    }
    let Some(hw) = n.padded.checked_mul(divisor) else { return (first_element, None) };
    if hw.is_power_of_two() {
        let divisor_r = hw.trailing_zeros();
        return (AttributeBuffer { type_: AttributeType::_1D_POT_DIVISOR, divisor_r, ..base }, None);
    }
    let (divisor_r, divisor_e, divisor_numerator) = npot_divisor(hw);
    (
        AttributeBuffer { type_: AttributeType::_1D_NPOT_DIVISOR, divisor_r, divisor_e, ..base },
        Some(AttributeBufferContinuationNpot { divisor_numerator, divisor, ..Default::default() }),
    )
}

/// What a draw does with one render target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Output {
    /// The channels it writes (bit 0 R .. 3 A).
    pub mask: u8,
    /// Its blend; None for off.
    pub blend: Option<blend::Blending>,
    /// The address of the target's blend shader, when it needs one
    /// ([`needs_shader`]).
    pub shader: Option<u64>,
}

/// A frame's outputs, by slot; those of an empty slot are not read.
pub type Outputs = [Output; MAX_COLOUR_TARGETS];

/// The per-target blend facts of `panfrost_create_blend_state`
/// (G/pan_cmdstream.c:4364-4410) of one target: enabled (a channel written),
/// opaque, the destination loaded, `alpha_zero_nop`, `alpha_one_store`.
#[derive(Clone, Copy, Default)]
struct BlendInfo {
    enabled: bool,
    opaque: bool,
    load_dest: bool,
    alpha_zero_nop: bool,
    alpha_one_store: bool,
}

fn blend_info(o: &Output) -> BlendInfo {
    let mask = u32::from(o.mask & 0xf);
    let b = o.blend.as_ref();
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

/// The slots of the frame's targets (`backed`) whose facts `f` holds of.
fn slots(bi: &[BlendInfo; MAX_COLOUR_TARGETS], backed: u32, f: impl Fn(&BlendInfo) -> bool) -> u32 {
    backed & bi.iter().enumerate().fold(0, |m, (i, b)| m | u32::from(f(b)) << i)
}

/// `panfrost_fs_required` (G/pan_cmdstream.h:199-233): side effects, alpha
/// to coverage, a channel of a target written (`enabled`, by slot), or a
/// depth or stencil the shader writes.
fn fs_required(d: &DrawCall<'_, Program<'_>>, enabled: u32) -> bool {
    let i = &d.fs.info.info;
    i.can_discard || i.writes_global || d.alpha_to_coverage || enabled != 0 || i.writes_depth || i.writes_stencil
}

/// The fragment Renderer State: `panfrost_emit_frag_shader`
/// (G/pan_cmdstream.c:619-668), the draw-time part
/// (`panfrost_prepare_fs_state`, :485-617) merged with the program's
/// ([`shader_rsd`]) or, without a fragment shader, with `pan_merge_empty_fs`
/// (:463-482), and the rasterizer's and depth/stencil state's words ORed
/// in (`panfrost_create_rasterizer_state`, :4050-4076;
/// `panfrost_create_depth_stencil_state`, :4222-4297).
fn fragment_rsd(
    d: &DrawCall<'_, Program<'_>>,
    required: bool,
    bi: &[BlendInfo; MAX_COLOUR_TARGETS],
    backed: u32,
) -> RendererState {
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
         * every target written (not masked off, an output of the program)
         * and none read */
        let rt_written = fs.info.info.colour_outputs & slots(bi, backed, |b| b.enabled);
        p.allow_forward_pixel_to_kill = fs.info.can_fpk
            && backed & !rt_written == 0
            && !d.alpha_to_coverage
            && slots(bi, backed, |b| b.load_dest) == 0;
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
     * target whose blend is off counts, by its flags. Its argument is
     * `zero` and its callers give 0 for alpha0 and 1 for alpha1
     * (G/pan_cmdstream.c:598-599), so alpha0 takes `alpha_one_store` and
     * alpha1 `alpha_zero_nop`: these are the words the GPU gets */
    r.multisample_misc.overdraw_alpha0 |= slots(bi, backed, |b| !b.enabled && !b.alpha_one_store) == 0;
    r.multisample_misc.overdraw_alpha1 |= slots(bi, backed, |b| !b.enabled && !b.alpha_zero_nop) == 0;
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

/// Whether blend `b` (None: off) into layout `t` in slot `rt`, with a
/// channel written and not opaque, is a blend shader's (`panfrost_get_blend`,
/// G/pan_context.c:170-200): any into a layout the fixed-function unit does
/// not blend, a colour mask alone too; and on arch 7 any that reads the
/// blend constant past target 0 (`pan_blend_supports_constant`,
/// L/pan_blend.h:93-97).
pub fn needs_shader(b: Option<&blend::Blending>, colour: &[f32; 4], t: TargetFormat, rt: usize) -> bool {
    t.raw().is_some() || b.is_some_and(|b| blend::needs_shader(b, colour) || (rt > 0 && blend::constant_mask(b) != 0))
}

/// The Blend descriptor of render target `rt`, whose output is `o`
/// (`panfrost_emit_blend`, G/pan_cmdstream.c:285-427): off for a target no channel of which is
/// written; a blend shader's when the blend needs one; else opaque or fixed
/// function with the tile buffer's dithered format and the shader's
/// register format.
fn blend_descriptor(
    d: &DrawCall<'_, Program<'_>>,
    o: &Output,
    bi: &BlendInfo,
    t: TargetFormat,
    rt: usize,
    packed: &mut Packed,
) -> Result<[u8; 16], FrameError> {
    let replace =
        BlendFunction { a: BlendOperandA::SRC, b: BlendOperandB::SRC, c: BlendOperandC::ZERO, ..Default::default() };
    if !bi.enabled {
        return blend_off();
    }
    let f = tile(t)?;
    /* an equation fixed function cannot do, or a constant whose channels
     * it reads differ (`panfrost_get_blend`, G/pan_context.c:170-200), is
     * a blend shader's, which the caller names; an opaque blend never is
     * (:186-187) */
    let needs_shader = !bi.opaque && needs_shader(o.blend.as_ref(), &d.blend_color, t, rt);
    match (needs_shader, o.shader) {
        (true, Some(pc)) => return blend_shader_descriptor(d, bi, &f, pc, rt),
        (true, None) => return Err(FrameError::NotBuilt(NOT_BUILT_BLEND_SHADER)),
        (false, Some(_)) => return Err(FrameError::Invalid(INVALID_BLEND_SHADER)),
        (false, None) => {}
    }
    let mask = u32::from(o.mask & 0xf);
    let equation = match &o.blend {
        Some(b) => blend::equation(b, mask),
        None => BlendEquation { rgb: replace, alpha: replace, color_mask: mask },
    };
    let constant_mask = o.blend.as_ref().map_or(0, blend::constant_mask);
    let blend_constant = if constant_mask != 0 {
        blend::constant(constant_mask, &d.blend_color).map_or(0, |c| blend::pack_constant(c, t.chan_size()))
    } else {
        0
    };
    let mode = if bi.opaque { BlendMode::OPAQUE } else { BlendMode::FIXED_FUNCTION };
    let mut memory_format = f.blend[1];
    if mode == BlendMode::FIXED_FUNCTION && memory_format & 0xff == RgbComponentOrder::RGB1.0 {
        memory_format = memory_format & !0xff | RgbComponentOrder::RGBA.0;
    }
    let mut register = d.fs.info.blend_types[rt];
    if d.fs.info.untyped_colour_outputs {
        register = register_format(register, t);
    }
    let b = Blend {
        load_destination: bi.load_dest,
        enable: true,
        srgb: f.srgb,
        /* GL_DITHER is on by default and the GL core does not turn it off */
        round_to_fb_precision: false,
        blend_constant,
        equation,
        internal: InternalBlend {
            mode,
            fixed_function: BlendFixedFunction {
                num_comps: 4,
                rt: rt as u32,
                alpha_zero_nop: !bi.opaque && bi.alpha_zero_nop,
                alpha_one_store: !bi.opaque && bi.alpha_one_store,
                conversion: InternalConversion {
                    memory_format,
                    register_format: register,
                    ..InternalConversion::default()
                },
            },
            ..InternalBlend::default()
        },
        ..Blend::default()
    };
    packed.blend.get(&b, Blend::pack)
}

/// The Blend descriptor of target `rt` with the blend shader at `pc`
/// (`panfrost_emit_blend`, G/pan_cmdstream.c:330-385 on v7): word 0's
/// flags without a constant (the shader reads the constants from the
/// sysvals), no equation (word 1 zero), mode Shader with the low 32 bits
/// of the shader's address and the fragment program's return address
/// (`binary + bifrost.blend[rt].return_offset`, 0 when the program ends with
/// its `BLEND`). The two programs share the upper 32 bits (Mesa asserts
/// it, :366-372).
fn blend_shader_descriptor(
    d: &DrawCall<'_, Program<'_>>,
    bi: &BlendInfo,
    f: &TileFormat,
    pc: u64,
    rt: usize,
) -> Result<[u8; 16], FrameError> {
    let fs = d.fs;
    if pc >> 32 != fs.binary >> 32 || pc & 0xf != 0 {
        return Err(FrameError::Invalid(INVALID_BLEND_SHADER));
    }
    let ret = fs.info.blend_returns[rt];
    let return_value = if ret != 0 { (fs.binary + u64::from(ret)) as u32 } else { 0 };
    let replace =
        BlendFunction { a: BlendOperandA::SRC, b: BlendOperandB::SRC, c: BlendOperandC::ZERO, ..Default::default() };
    let b = Blend {
        load_destination: bi.load_dest,
        enable: true,
        srgb: f.srgb,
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
        desc.put(out, i * Attribute::LENGTH, &rec.pack()?)?;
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
        desc.put(table, at, &UniformBuffer { entries, pointer: gpu }.pack()?)?;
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

/// What [`attribute_tables`] reads of how a draw's vertices are numbered:
/// nothing for one instance, else the padded vertex count, and where the
/// vertices start if an array moves with the instances.
fn numbering(list: &[VertexAttribute], inst: &Instances, offset_start: i32) -> Option<(u32, i32)> {
    let per_instance = list.iter().any(|a| a.instance_divisor != 0);
    (inst.count > 1).then_some((inst.padded, if per_instance { offset_start } else { 0 }))
}

/// The attributes (`panfrost_emit_vertex_data`, :2305-2555): one buffer
/// an attribute, its address rounded down to 64 bytes and the record's
/// offset carrying the rest, the count rounded up to even (twice the
/// count for an instanced draw: a divisor that is no power of two takes
/// two records, the first at an even index), then an empty buffer that
/// stops the Bifrost prefetch; unbound attributes the shader reads are
/// constants. Beside the program and the arrays it reads what [`numbering`]
/// gives.
fn attribute_tables(
    desc: &mut Arena,
    vs: &VertexInputs<'_>,
    list: &[VertexAttribute],
    inst: &Instances,
    offset_start: i32,
) -> Result<(Block, Option<Block>), FrameError> {
    let nbufs = list.len();
    let records = vs.count.max(nbufs);
    let instanced = inst.count > 1;
    let room = if instanced { nbufs * 2 } else { nbufs.next_multiple_of(2) } + 1;
    let attr_bufs = desc.alloc(AttributeBuffer::LENGTH * room, 64)?;
    let attributes = if records == 0 { None } else { Some(desc.alloc(Attribute::LENGTH * records, 64)?) };
    /* the next record of the buffer array (Mesa's `k`) */
    let mut at_buf = 0;
    for (i, a) in list.iter().enumerate() {
        let raw = a.buffer.gpu + u64::from(a.offset);
        let addr = raw & !63;
        let size = (u64::from(a.buffer.size) + (raw - addr)).saturating_sub(u64::from(a.offset)) as u32;
        let buf =
            AttributeBuffer { type_: AttributeType::_1D, pointer: addr, stride: a.stride, size, ..Default::default() };
        let (buf, continuation) = attribute_buffer(buf, a.instance_divisor, inst);
        if continuation.is_some() {
            /* "Records with continuations must be aligned" (:2435) */
            at_buf = usize::next_multiple_of(at_buf, 2);
        }
        let buffer_index = at_buf as u32;
        desc.put(attr_bufs, at_buf * AttributeBuffer::LENGTH, &buf.pack()?)?;
        at_buf += 1;
        if let Some(c) = continuation {
            desc.put(attr_bufs, at_buf * AttributeBuffer::LENGTH, &c.pack()?)?;
            at_buf += 1;
        }
        /* the hardware adds `offset_start` to the element's number, which
         * for a per-instance array counts instances: taken off again
         * ("per-instance data needs to be offset in response to a delayed
         * start in an indexed draw", :2538-2542) */
        let delay =
            if instanced && a.instance_divisor != 0 { i64::from(buf.stride) * i64::from(offset_start) } else { 0 };
        let offset =
            i32::try_from((raw - addr) as i64 - delay).map_err(|_| FrameError::Invalid(INVALID_ATTRIBUTE_OFFSET))?;
        /* the format of `components` 32-bit floats (pan_format.c:451-454:
         * R32F, RG32F, RGB32F, RGBA32F; the component order RGB1 below four),
         * or of 32-bit integers for an int or uint input, whose load
         * converts nothing (:435-443, :537-547: the same orders), which the
         * GL core widened glVertexAttribIPointer's array to; or the format
         * of the array's own narrower type */
        let order = if a.components < 4 { RgbComponentOrder::RGB1 } else { RgbComponentOrder::RGBA };
        let base = vs.types.get(i).copied().unwrap_or(AttributeBase::Float);
        let f = match (a.component, base) {
            (ComponentType::Word32, AttributeBase::Int) => Format::R32I.0 + 8 * (a.components - 1),
            (ComponentType::Word32, AttributeBase::Uint) => Format::R32UI.0 + 8 * (a.components - 1),
            (c, _) => c.format(a.components),
        };
        let rec = Attribute { buffer_index, offset_enable: true, format: f << 12 | order.0, offset };
        if let Some(at) = attributes {
            desc.put(at, i * Attribute::LENGTH, &rec.pack()?)?;
        }
    }
    /* "We need an empty attrib buf to stop the prefetching on Bifrost":
     * packed with its defaults (a 1D buffer at 0) right after the last
     * buffer, the even-rounding's spare slot after it left zero
     * (:2498-2500) */
    desc.put(attr_bufs, at_buf * AttributeBuffer::LENGTH, &AttributeBuffer::default().pack()?)?;
    if let Some(at) = attributes {
        for i in nbufs..records {
            /* MALI_PACK_FMT(CONSTANT, 0000, L) */
            let constant = Attribute { format: Format::CONSTANT.0 << 12, ..Attribute::default() };
            desc.put(at, i * Attribute::LENGTH, &constant.pack()?)?;
        }
    }
    Ok((attr_bufs, attributes))
}

/// The fragment Renderer State with a Blend descriptor a target behind it.
/// [`FragmentState`] has all it reads of the draw but the program and the
/// frame's targets.
fn fragment_states(
    desc: &mut Arena,
    open: &mut OpenFrame,
    d: &DrawCall<'_, Program<'_>>,
    outputs: &Outputs,
) -> Result<Block, FrameError> {
    let backed = open.backed();
    let bi = outputs.each_ref().map(blend_info);
    let required = fs_required(d, slots(&bi, backed, |b| b.enabled));
    /* one descriptor a target, and one for each output past them
     * (dEQP fragdata.valid_dynamic_index stores all of gl_FragData's 8):
     * off, so that every BLEND the program runs reads one that writes
     * nothing, as arch 10's frame has them (src/mali/frame.rs). Mesa packs
     * the targets' alone (`MAX2(nr_cbufs, 1)`, G/pan_cmdstream.c:684-701),
     * and the other BLENDs read what its pool holds after them */
    let outputs_written = (u32::BITS - d.fs.info.info.colour_outputs.leading_zeros()) as usize;
    let blends = outputs_written.max(open.rt_count).max(1);
    let fs_rsd = desc.alloc(RendererState::LENGTH + Blend::LENGTH * blends, 64)?;
    desc.put(fs_rsd, 0, &open.packed.fragment.get(&fragment_rsd(d, required, &bi, backed), RendererState::pack)?)?;
    for k in 0..blends {
        let b = match open.rts.get(k).copied().flatten() {
            Some(rt) => blend_descriptor(d, &outputs[k], &bi[k], rt.target.format, k, &mut open.packed)?,
            None => blend_off()?,
        };
        desc.put(fs_rsd, RendererState::LENGTH + Blend::LENGTH * k, &b)?;
    }
    Ok(fs_rsd)
}

/// Adds draw `d` to the frame: its descriptors in `desc`, its varying
/// buffers in `varyings` (GPU-only memory, Mesa's `invisible_pool`, a pool
/// its owner grows as Mesa's grows by BOs, G/pan_job.c:84-86), its
/// job or jobs on the frame's vertex/tiler chain. `bounds` are the index
/// bounds of an indexed draw. A draw whose box is empty (the viewport and
/// scissor leave no pixel) is not drawn (`scissor_culls_everything`,
/// G/pan_cmdstream.c:819-820): `Ok(None)`.
///
/// Every target takes the draw's one mask and blend, and target 0 its blend
/// shader; [`add_draw_outputs`] takes them a target.
pub fn add_draw(
    desc: &mut Arena,
    varyings: &mut Pool,
    ctx: &Context,
    open: &mut OpenFrame,
    d: &DrawCall<'_, Program<'_>>,
    bounds: Option<IndexBounds>,
) -> Result<Option<DrawBlocks>, FrameError> {
    let mut outputs = [Output { mask: d.colour_mask, blend: d.blend, shader: None }; MAX_COLOUR_TARGETS];
    outputs[0].shader = d.blend_shader;
    add_draw_outputs(desc, varyings, ctx, open, d, &outputs, bounds)
}

/// [`add_draw`] with what the draw does with each target; `d`'s own mask,
/// blend and blend shader are not read.
pub fn add_draw_outputs(
    desc: &mut Arena,
    varyings: &mut Pool,
    ctx: &Context,
    open: &mut OpenFrame,
    d: &DrawCall<'_, Program<'_>>,
    outputs: &Outputs,
    bounds: Option<IndexBounds>,
) -> Result<Option<DrawBlocks>, FrameError> {
    /* the last draw is this one from here on, however it ends: only the job
     * below may be drawn again */
    open.repeat.last = None;
    let (vs, fs) = (&d.vs.info, &d.fs.info);
    if vs.stage != Stage::Vertex || fs.stage != Stage::Fragment {
        return Err(FrameError::Invalid(INVALID_STAGE));
    }
    let not_built = |c: bool, why| if c { Err(FrameError::NotBuilt(why)) } else { Ok(()) };
    not_built(d.alpha_to_coverage, NOT_BUILT_ALPHA_TO_COVERAGE)?;
    let (count, offset_start) = vertex_range(d, bounds)?;
    if count == 0 || d.instance_count == 0 {
        return Ok(None);
    }
    let inst = instances(count, d.instance_count, vs.idvs)?;
    let t = open.target;
    let Some([minx, miny, maxx, maxy]) = draw_box(d, &t) else {
        return Ok(None);
    };
    let same_programs = open.repeat.begin(Programs::of(d));
    /* what a program asks of the uniforms, checked at its first draw */
    for (p, uniforms) in [(vs, d.vs_uniforms), (fs, d.fs_uniforms)].into_iter().filter(|_| !same_programs) {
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
    if !same_programs {
        open.repeat.push_of(vs.info.push, fs.info.push);
    }
    let mut out = DrawBlocks::default();
    let writes_psiz = vs.varyings.iter().any(|v| v.slot == VaryingSlot::PointSize);

    /* the varying buffers (`panfrost_bi_emit_varying_descriptor`,
     * G/pan_cmdstream.c:2840-2936): general (stride `generic_size_B`) and
     * position always, point size when written, one record a buffer and a
     * zeroed one ("Suppress prefetch on Bifrost"); every instance has its
     * own vertices in them (:3484-3486) */
    let present = 1 << VARY_GENERAL | 1 << VARY_POSITION | u32::from(writes_psiz) << VARY_PSIZ;
    let stride = vs.info.varying_bytes;
    let vary_buf = |a: &mut Pool, stride: u32| -> Result<(Block, AttributeBuffer), FrameError> {
        let size = stride.checked_mul(inst.total).ok_or(FrameError::NotBuilt(NOT_BUILT_INSTANCES))?;
        let b = a.alloc_gpu_only(size as usize, 64)?;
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

    /* the attributes: the last draw's tables for the same arrays */
    let numbering = numbering(d.attributes, &inst, offset_start);
    let kept =
        open.repeat.attributes.as_ref().filter(|k| k.are(d.attributes, numbering)).map(|k| (k.buffers, k.records));
    let (attr_bufs, attributes) = match kept {
        Some(b) => b,
        None => {
            let inputs = VertexInputs { count: vs.attribute_count as usize, types: vs.attribute_types };
            let (buffers, records) = attribute_tables(desc, &inputs, d.attributes, &inst, offset_start)?;
            if open.repeat.keeps() {
                open.repeat.attributes = AttributeBlocks::new(d.attributes, numbering, buffers, records);
            }
            (buffers, records)
        }
    };
    out.attribute_buffers = Some(attr_bufs);
    out.attributes = attributes;
    let vary_bufs = desc.alloc(AttributeBuffer::LENGTH * nvbufs, 64)?;
    for (i, r) in vbufs.iter().take(nvbufs - 1).enumerate() {
        desc.write(vary_bufs, i * AttributeBuffer::LENGTH, r)?;
    }
    out.varying_buffers = Some(vary_bufs);
    /* what the programs alone decide: the varying records, and the vertex
     * Renderer State below */
    (out.vertex_varyings, out.fragment_varyings) = match open.repeat.varyings {
        Some(v) => v,
        None => {
            let v = (varying_records(desc, vs, fs, present)?, varying_records(desc, fs, vs, present)?);
            open.repeat.varyings = open.repeat.keeps().then_some(v);
            v
        }
    };

    /* the uniforms of both stages (`panfrost_emit_const_buf`,
     * :1503-1651): the sysval blocks, the UBO tables, the uniform blocks,
     * the push blocks (`fau.count` words, as Mesa uploads them) */
    let flip = d.flip_y.then_some(t.height);
    let stages = [(vs, d.vs_uniforms, d.vs_textures), (fs, d.fs_uniforms, d.textures)];
    let state = SysvalState::of(d);
    if open.repeat.sysvals != Some(state) {
        for (kept, (p, _, textures)) in open.repeat.constants.iter_mut().zip(&stages) {
            *kept = StageConstants::default();
            if p.info.sysvals.is_empty() {
                continue;
            }
            let values = &mut kept.values;
            let b = desc.alloc_words(4 * p.info.sysvals.len(), 16, |out| {
                for (i, (four, s)) in out.as_chunks_mut::<4>().0.iter_mut().zip(p.info.sysvals).enumerate() {
                    let v = core::array::from_fn(|c| sysval(*s, c, &d.viewport, flip, &d.blend_color, textures));
                    *four = v.map(u32::to_le_bytes);
                    if let Some(k) = values.get_mut(i) {
                        *k = v;
                    }
                }
            })?;
            kept.block = Some(b);
        }
        /* a texture's size is the draw's own: [`SysvalState`] has none */
        let sizes = stages.iter().any(|(p, ..)| p.info.sysvals.iter().any(|s| matches!(s, Sysval::TextureSize { .. })));
        open.repeat.sysvals = (open.repeat.keeps() && !sizes).then_some(state);
    }
    let sys = open.repeat.constants.map(|c| c.block);
    out.vertex_sysvals = sys[0];
    out.fragment_sysvals = sys[1];
    /* the uniform blocks are uploaded after the tables in Mesa
     * (`panfrost_map_constant_buffer_gpu` after the table's allocation);
     * the tables name them, so their places are taken first */
    let mut table_blocks = [None, None];
    let mut tables = [None, None];
    for (k, (p, ..)) in stages.iter().enumerate() {
        let n = p.ubo_count.checked_sub(u32::from(sys[k].is_some())).ok_or(FrameError::Invalid(INVALID_UBO_COUNT))?
            as usize
            + 1;
        /* the last draw's, which names nothing but the sysvals */
        tables[k] = match open.repeat.constants[k].table.filter(|_| p.info.ubo.is_empty()) {
            Some(b) => Some(b),
            None => Some(desc.alloc(UniformBuffer::LENGTH * n, 16)?),
        };
    }
    for (k, (p, uniforms, _)) in stages.iter().enumerate() {
        let bytes = ubo_block_bytes(p.info.ubo);
        if bytes > 0 {
            let b = desc.alloc_words(bytes / 4, 16, |out| {
                for r in p.info.ubo {
                    for (w, o) in out[r.word()..][..r.words()].iter_mut().enumerate() {
                        *o = r.value(w, uniforms).to_le_bytes();
                    }
                }
            })?;
            table_blocks[k] = Some((b, bytes));
        }
    }
    for (k, kept) in open.repeat.constants.iter_mut().enumerate().filter(|(_, kept)| kept.table.is_none()) {
        let tb = tables[k].ok_or(FrameError::Invalid(INVALID_UBO_COUNT))?;
        ubo_table(desc, tb, sys[k], table_blocks[k])?;
        kept.table = table_blocks[k].is_none().then_some(tb);
    }
    out.vertex_uniform_buffers = tables[0];
    out.fragment_uniform_buffers = tables[1];
    out.vertex_uniform_block = table_blocks[0].map(|b| b.0);
    out.fragment_uniform_block = table_blocks[1].map(|b| b.0);
    let mut push = [None, None];
    for (k, (p, uniforms, textures)) in stages.iter().enumerate() {
        if !p.info.push.is_empty() {
            /* the Renderer State's uniform_count counts 64-bit slots, so
             * an odd count's last slot reads one word past the program's:
             * zero (Mesa's is whatever its fresh pool holds, zero on a
             * first frame) rather than a stale word of the arena */
            let n = p.info.push.len();
            let values = &open.repeat.constants[k].values;
            let b = desc.alloc_words(n.next_multiple_of(2), 16, |out| {
                if open.repeat.push[k].fill(out, uniforms, values, n) {
                    return;
                }
                for (o, w) in out.iter_mut().zip(p.info.push) {
                    let word = match *w {
                        PushWord::Uniform { dword } => uniforms[dword],
                        PushWord::Sysval { sysval, component } if sysval < SYSVALS_KEPT => values[sysval][component],
                        w => push_word(w, p.info.sysvals, d, t.height, uniforms, textures),
                    };
                    *o = word.to_le_bytes();
                }
            })?;
            push[k] = Some(b);
        }
    }
    out.vertex_push_uniforms = push[0];
    out.fragment_push_uniforms = push[1];
    /* each stage's textures and samplers (texture.rs): "We always need
     * at least 1 sampler for txf to work" (`panfrost_emit_sampler_descriptors`,
     * :2022-2043), so a stage without textures has the workaround one */
    let mut tables_of =
        |textures: &[_], kept: &mut Option<TextureBlocks>| match kept.as_ref().filter(|k| k.are(textures)) {
            Some(k) => Ok(k.tables),
            None => {
                let t = texture::stage_tables(desc, &mut open.packed, textures)?;
                *kept = TextureBlocks::new(textures, t);
                Ok::<_, FrameError>(t)
            }
        };
    let (vs_tex, vs_samplers) = tables_of(d.vs_textures, &mut open.repeat.vertex_textures)?;
    let (fs_tex, fs_samplers) = tables_of(d.textures, &mut open.repeat.fragment_textures)?;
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
    let key = [near.to_bits(), far.to_bits(), minx, miny, maxx, maxy];
    let vp = || Viewport {
        minimum_z: near.min(far),
        maximum_z: near.max(far),
        scissor_minimum_x: minx,
        scissor_minimum_y: miny,
        scissor_maximum_x: maxx - 1,
        scissor_maximum_y: maxy - 1,
        ..Viewport::default()
    };
    let viewport = match open.repeat.viewport.filter(|k| k.0 == key) {
        Some((_, b)) => b,
        None => {
            let b = desc.upload(&open.packed.viewport.get(&vp(), Viewport::pack)?, 64)?;
            open.repeat.viewport = Some((key, b));
            b
        }
    };
    out.viewport = Some(viewport);

    /* the Renderer States */
    let vs_rsd = match open.repeat.vertex_state {
        Some(b) => b,
        None => {
            let b = desc.upload(&open.packed.vertex.get(&shader_rsd(d.vs), RendererState::pack)?, 64)?;
            open.repeat.vertex_state = open.repeat.keeps().then_some(b);
            b
        }
    };
    out.vertex_renderer_state = Some(vs_rsd);
    let state = FragmentState::of(d, outputs);
    let fs_rsd = match open.repeat.fragment.filter(|k| k.0 == state) {
        Some((_, b)) => b,
        None => {
            let b = fragment_states(desc, open, d, outputs)?;
            open.repeat.fragment = open.repeat.keeps().then_some((state, b));
            b
        }
    };
    out.fragment_renderer_state = Some(fs_rsd);

    /* the tiler context, at the frame's first draw (`jm_emit_tiler_desc`,
     * G/pan_jm.c:409-460; Mesa makes it after the job, inside
     * `jm_emit_tiler_job`) */
    let tiler = tiler_context(desc, ctx, open)?;

    /* the job (`GENX(jm_launch_draw)`, G/pan_jm.c:951-1027) */
    let invocation = invocation(count, &inst)?.pack()?;
    /* `jm_emit_draw_descs` (:461-473) */
    let instance_size = if inst.count > 1 { inst.padded } else { 1 };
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
        instance_size,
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
        instance_size,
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
        let bytes = &mut open.repeat.job.0;
        put(bytes, IndexedVertexJob::INVOCATION_OFFSET, invocation);
        put(bytes, IndexedVertexJob::PRIMITIVE_OFFSET, primitive);
        put(bytes, IndexedVertexJob::PRIMITIVE_SIZE_OFFSET, prim_size);
        put(bytes, IndexedVertexJob::TILER_OFFSET, tiler_ptr);
        put(bytes, IndexedVertexJob::FRAGMENT_DRAW_OFFSET, fragment_draw);
        put(bytes, IndexedVertexJob::VERTEX_DRAW_OFFSET, vertex_draw);
        let job = desc.upload(bytes, 64)?;
        let words = [vs.info.push.len(), fs.info.push.len()];
        /* a program that writes its point size has two jobs, below */
        if inst.count == 1 && !writes_psiz && open.repeat.whole(words) {
            open.repeat.varying_buffers = [vbufs[0], vbufs[1], [0; AttributeBuffer::LENGTH]];
            open.repeat.last = Some(LastJob { varying_bytes: stride, push: words });
        }
        open.vtc.add_job(desc, job, JobType::INDEXED_VERTEX, false, 0)?;
        out.tiler_job = Some(job);
    } else {
        /* a vertex job, then a tiler job that waits for it
         * (`jm_emit_vertex_job`, :491-512; `jm_push_vertex_tiler_jobs`,
         * :935-947) */
        let vjob = desc.alloc(ComputeJob::LENGTH, 64)?;
        let tjob = desc.alloc(TilerJob::LENGTH, 64)?;
        desc.put(vjob, ComputeJob::INVOCATION_OFFSET, &invocation)?;
        desc.put(vjob, ComputeJob::PARAMETERS_OFFSET, &ComputeJobParameters { job_task_split: 5 }.pack()?)?;
        desc.put(vjob, ComputeJob::DRAW_OFFSET, &vertex_draw)?;
        desc.put(tjob, TilerJob::INVOCATION_OFFSET, &invocation)?;
        desc.put(tjob, TilerJob::PRIMITIVE_OFFSET, &primitive)?;
        desc.put(tjob, TilerJob::PRIMITIVE_SIZE_OFFSET, &prim_size)?;
        desc.put(tjob, TilerJob::TILER_OFFSET, &tiler_ptr)?;
        desc.put(tjob, TilerJob::DRAW_OFFSET, &fragment_draw)?;
        let v = open.vtc.add_job(desc, vjob, JobType::VERTEX, false, 0)?;
        open.vtc.add_job(desc, tjob, JobType::TILER, false, v)?;
        out.vertex_job = Some(vjob);
        out.tiler_job = Some(tjob);
    }
    Ok(Some(out))
}

/// `v` at byte `at` of `b`.
#[inline(always)]
fn put<const N: usize>(b: &mut [u8; IndexedVertexJob::LENGTH], at: usize, v: [u8; N]) {
    if let Some(to) = b.get_mut(at..).and_then(|b| b.first_chunk_mut::<N>()) {
        *to = v;
    }
}

/// Where in its section a job has what differs between a draw and the same
/// draw again (v7.xml, in bytes). tools/mali/panfrost/tests/jm_draw_repeat.rs
/// holds the jobs written with these against packed ones.
const PRIMITIVE_DRAW_MODE: usize = 0;
const PRIMITIVE_BASE_VERTEX: usize = 4;
const PRIMITIVE_INDEX_COUNT: usize = 12;
const PRIMITIVE_INDICES: usize = 16;
const DRAW_OFFSET_START: usize = 4;
const DRAW_POSITION: usize = 16;
const DRAW_TEXTURES: usize = 32;
const DRAW_SAMPLERS: usize = 40;
const DRAW_PUSH: usize = 48;
const DRAW_ATTRIBUTE_BUFFERS: usize = 64;
const DRAW_ATTRIBUTES: usize = 72;
const DRAW_VARYING_BUFFERS: usize = 80;
/// The bits of an Attribute Buffer's first eight bytes that are its
/// pointer's (`Pointer`, bits 6..=55 of an address of 64-byte steps).
const BUFFER_POINTER: u64 = (1 << 56) - 64;

/// The attribute records of a vertex program
/// ([`ProgramInfo::attribute_count`], [`ProgramInfo::attribute_types`]).
#[derive(Clone, Copy, Debug)]
pub struct VertexInputs<'a> {
    pub count: usize,
    pub types: &'a [AttributeBase],
}

/// What a draw that is the last one again has of its own.
#[derive(Clone, Copy, Debug)]
pub struct Again<'a> {
    /// The last draw's, or another one of triangles for one of triangles.
    pub primitive: Topology,
    pub index_count: u32,
    /// 0 for a draw without, whose vertices start at 0.
    pub indices: u64,
    pub bounds: IndexBounds,
    /// Each stage's uniform storage.
    pub uniforms: [&'a [u32]; 2],
    /// The vertex program's inputs and their arrays, when these are
    /// elsewhere.
    pub arrays: Option<(VertexInputs<'a>, &'a [VertexAttribute])>,
    /// What each stage samples, when it is not what it did.
    pub textures: [Option<&'a [SampledTexture]>; 2],
}

/// The last draw's job written for `bounds`' vertices ([`repeat_draw`]).
fn patch(b: &mut [u8; IndexedVertexJob::LENGTH], a: &Again<'_>, varyings: u64, position: u64) {
    const PRIMITIVE: usize = IndexedVertexJob::PRIMITIVE_OFFSET;
    let [lo, hi] = a.bounds;
    put(b, IndexedVertexJob::INVOCATION_OFFSET, (hi - lo).to_le_bytes());
    put(b, PRIMITIVE + PRIMITIVE_DRAW_MODE, [draw_mode(a.primitive).0 as u8]);
    put(b, PRIMITIVE + PRIMITIVE_BASE_VERTEX, lo.wrapping_neg().to_le_bytes());
    put(b, PRIMITIVE + PRIMITIVE_INDEX_COUNT, (a.index_count - 1).to_le_bytes());
    put(b, PRIMITIVE + PRIMITIVE_INDICES, a.indices.to_le_bytes());
    put(b, IndexedVertexJob::FRAGMENT_DRAW_OFFSET + DRAW_POSITION, position.to_le_bytes());
    for draw in [IndexedVertexJob::FRAGMENT_DRAW_OFFSET, IndexedVertexJob::VERTEX_DRAW_OFFSET] {
        put(b, draw + DRAW_OFFSET_START, lo.to_le_bytes());
        /* a stage without varyings names no buffers of them */
        if b[draw + DRAW_VARYING_BUFFERS..draw + DRAW_VARYING_BUFFERS + 8] != [0; 8] {
            put(b, draw + DRAW_VARYING_BUFFERS, varyings.to_le_bytes());
        }
    }
}

/// The frame's last draw again with what `a` gives: the blocks that
/// [`add_draw`] would make for it, in its order, and the last job with their
/// addresses. False, and nothing done, when the last draw left no job
/// ([`Repeat::last`](super::repeat::Repeat::last)). After an error the
/// caller puts the frame back, as after [`add_draw`]'s.
pub fn repeat_draw(
    desc: &mut Arena,
    varyings: &mut Pool,
    open: &mut OpenFrame,
    a: &Again<'_>,
) -> Result<bool, FrameError> {
    let Some(last) = open.repeat.last else { return Ok(false) };
    let [lo, hi] = a.bounds;
    let count = hi.checked_sub(lo).and_then(|n| n.checked_add(1)).filter(|_| a.index_count != 0);
    let count = count.ok_or(FrameError::Invalid(INVALID_INDEX_BOUNDS))?;
    let r = &mut open.repeat;
    let mut vary_buf = |rec: &mut [u8; AttributeBuffer::LENGTH], stride: u32| -> Result<u64, FrameError> {
        let size = stride.checked_mul(count).ok_or(FrameError::NotBuilt(NOT_BUILT_INSTANCES))?;
        let gpu = varyings.alloc_gpu_only(size as usize, 64)?.gpu;
        let [w0, w1] = [&rec[..8], &rec[8..]].map(|b| b.try_into().map_or(0, u64::from_le_bytes));
        let w0 = w0 & !BUFFER_POINTER | gpu & BUFFER_POINTER;
        let w1 = w1 & u64::from(u32::MAX) | u64::from(size) << 32;
        rec[..8].copy_from_slice(&w0.to_le_bytes());
        rec[8..].copy_from_slice(&w1.to_le_bytes());
        Ok(gpu)
    };
    let [general, positions, _] = &mut r.varying_buffers;
    if last.varying_bytes > 0 {
        vary_buf(general, last.varying_bytes)?;
    }
    let position = vary_buf(positions, 16)?;
    if let Some((vs, list)) = a.arrays {
        let inst = Instances { count: 1, padded: count, total: count };
        let (buffers, records) = attribute_tables(desc, &vs, list, &inst, lo as i32)?;
        r.attributes = AttributeBlocks::new(list, None, buffers, records);
        let draw = IndexedVertexJob::VERTEX_DRAW_OFFSET;
        put(&mut r.job.0, draw + DRAW_ATTRIBUTE_BUFFERS, buffers.gpu.to_le_bytes());
        put(&mut r.job.0, draw + DRAW_ATTRIBUTES, records.map_or(0, |b| b.gpu).to_le_bytes());
    }
    let varying_buffers = desc.upload(r.varying_buffers.as_flattened(), 64)?;
    let draws = [IndexedVertexJob::VERTEX_DRAW_OFFSET, IndexedVertexJob::FRAGMENT_DRAW_OFFSET];
    for (k, draw) in draws.into_iter().enumerate().filter(|(k, _)| last.push[*k] != 0) {
        let (n, mut filled) = (last.push[k], false);
        let b = desc.alloc_words(n.next_multiple_of(2), 16, |out| {
            filled = r.push[k].fill(out, a.uniforms[k], &r.constants[k].values, n);
        })?;
        if !filled {
            return Err(FrameError::Invalid(INVALID_PUSH));
        }
        put(&mut r.job.0, draw + DRAW_PUSH, b.gpu.to_le_bytes());
    }
    for (k, textures) in a.textures.into_iter().enumerate() {
        let Some(textures) = textures else { continue };
        let kept = if k == 0 { &mut r.vertex_textures } else { &mut r.fragment_textures };
        if kept.as_ref().is_some_and(|k| k.are(textures)) {
            continue;
        }
        let t = texture::stage_tables(desc, &mut open.packed, textures)?;
        *kept = TextureBlocks::new(textures, t);
        put(&mut r.job.0, draws[k] + DRAW_TEXTURES, t.0.map_or(0, |b| b.gpu).to_le_bytes());
        put(&mut r.job.0, draws[k] + DRAW_SAMPLERS, t.1.gpu.to_le_bytes());
    }
    patch(&mut r.job.0, a, varying_buffers.gpu, position);
    let job = desc.upload(&r.job.0, 64)?;
    open.vtc.add_job(desc, job, JobType::INDEXED_VERTEX, false, 0)?;
    Ok(true)
}
