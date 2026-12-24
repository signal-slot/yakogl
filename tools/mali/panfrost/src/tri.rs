// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `pf_tri`'s frame: one triangle with a colour per vertex into a 64x64
//! linear RGBA8 target, as Mesa 26.2.1's gallium driver builds one draw on
//! the job manager (arch 7):
//!
//! - the vertex/tiler chain: one Indexed Vertex (IDVS) job, index 1, which
//!   runs the position program per vertex, tiles the triangle and runs the
//!   varying program for the vertices the tiler keeps (`GENX(jm_launch_draw)`,
//!   pan_jm.c:951-1027: `bi_should_idvs` picks IDVS for a vertex shader that
//!   does not write gl_PointSize, src/panfrost/compiler/bifrost/
//!   bifrost_nir.c:1171-1188);
//! - the fragment chain: one Fragment job over the frame's tiles with the
//!   framebuffer descriptor (frame.rs).
//!
//! Each is submitted on its own (`GENX(jm_submit_batch)`, pan_jm.c:190-230):
//! the vertex/tiler chain with requirements 0 (job slot 1), the fragment
//! chain with `PANFROST_JD_REQ_FS` (slot 0).
//!
//! The programs and every shader fact the descriptors take come from a
//! [`Bundle`] (bundle.rs): Mesa's compile of tri/pf_tri.{vert,frag}
//! ([`Bundle::mesa_tri`], the default) or a bundle yakogl's compile wrote
//! (`pf_tri --shaders`). The frame feeds what such a program reads: the
//! attributes `pos` and `col` (vec4 f32 per vertex, [`POSITIONS`],
//! [`COLOURS`]), the sysvals `viewport_scale`, `viewport_offset` and
//! `blend_constants` through UBO 1 and the push uniforms, generic varyings
//! of 16- or 32-bit floats, the position, render target 0 (RGBA8, blending
//! off). A program that needs more (a texture, a user uniform, a point
//! size, a varying of integers, a target past 0, depth or stencil) is
//! refused when the frame is built, by name. The expected picture is the
//! bundle's [`Scene`].
//!
//! `pan_cmdstream.c` and `pan_jm.c` are src/gallium/drivers/panfrost/.
//! What differs from Mesa's frame on purpose, and why, is the list in
//! `tri/tri_ref.allow` (README.md, "pf_tri").

use crate::bundle::{AluType, Base, Bundle, Message, Sysval, VsVarying};
use crate::frame::{
    self, fragment_job, framebuffer, single_sample_positions, tiler_context, tiler_heap, Chain, FbInfo, HeapRange,
    Layout, LinearRgba8,
};
use yakogl_mali_genxml::v7::{
    Attribute, AttributeBuffer, AttributeType, Blend, BlendEquation, BlendFixedFunction, BlendFunction, BlendMode,
    BlendOperandA, BlendOperandB, BlendOperandC, DepthSource, Draw, DrawMode, Format, Func, IndexedVertexJob,
    InternalBlend, InternalConversion, Invocation, JobType, LdVarPreload, LocalStorage, MessagePreload,
    MessagePreloadRegisterFormat, MessageType, PixelKill, Preload, Primitive, PrimitiveSize, RegisterFileFormat,
    RendererState, RgbComponentOrder, Sampler, ShaderRegisterAllocation, TilerPointer, UniformBuffer, VarTexPreload,
    Viewport,
};

pub const WIDTH: u32 = 64;
pub const HEIGHT: u32 = 64;
/// Bytes per row of the linear target: four bytes per pixel, no padding
/// (64-byte aligned already).
pub const ROW_STRIDE: u32 = WIDTH * 4;
pub const COLOR_BYTES: usize = (ROW_STRIDE * HEIGHT) as usize;

/// The clear colour, RGBA8 bytes. Alpha 0, so a pixel the triangle covers
/// (alpha 1.0, 255) is told from a cleared one by alpha alone.
pub const CLEAR: [u8; 4] = [0x40, 0x80, 0xc0, 0x00];

/// The three vertices in clip space (w = 1), in pixels (6.25, 5.125),
/// (58.75, 13.875), (24.125, 57.625) for the 64x64 viewport, x = 32 * ndc +
/// 32 (exact in f32). No side is axis-aligned, so the edges cross the pixel
/// grid at many phases; the few centres close to an edge are left to the
/// rasteriser ([`EDGE_BAND`]).
pub const POSITIONS: [[f32; 4]; 3] = [
    [(6.25 - 32.0) / 32.0, (5.125 - 32.0) / 32.0, 0.0, 1.0],
    [(58.75 - 32.0) / 32.0, (13.875 - 32.0) / 32.0, 0.0, 1.0],
    [(24.125 - 32.0) / 32.0, (57.625 - 32.0) / 32.0, 0.0, 1.0],
];
/// Red, green, blue, opaque.
pub const COLOURS: [[f32; 4]; 3] = [[1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]];

/// The tiler heap Mesa makes, 128 MiB (src/gallium/drivers/panfrost/
/// pan_device.c:101-102); it costs nothing up front, the kernel maps its
/// pages as the tiler touches them.
pub const HEAP_BYTES: u64 = 128 << 20;
/// The descriptor buffer: everything but the code, the target and the heap.
pub const DESC_BYTES: usize = 16 << 10;
/// The code buffer: one page, as Mesa's shader buffer.
pub const CODE_BYTES: usize = 4096;
/// The fragment program's alignment in the code buffer after the vertex
/// binary (Mesa's lands at +0x180, after the 0x160-byte vertex binary).
const FS_ALIGN: usize = 0x80;

/// What a program's colour output is, from the vertex colours [`COLOURS`]
/// interpolated at a pixel (`c`, 0..=1 per channel): the expected picture
/// of a [`Bundle`], chosen by its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scene {
    /// tri/pf_tri.{vert,frag}: `gl_FragColor = v_col`, the colour itself.
    Tri,
    /// tri/pf_mix.{vert,frag}: `v_bgr = col.bgr`, `v_g = col.g`, and
    /// `gl_FragColor = vec4(1.0 - v_bgr.x, v_bgr.y * 0.5 + 0.25, v_bgr.z +
    /// v_g * 0.5, 1.0)`: red 1 - B, green G / 2 + 1/4, blue R + G / 2,
    /// alpha 1. Each channel is affine in the colour, so interpolating
    /// the varyings and then shading is shading the interpolated colour.
    Mix,
}

impl Scene {
    /// The scene of a bundle's program.
    pub fn of(name: &str) -> Result<Scene, String> {
        match name {
            "pf_tri" => Ok(Scene::Tri),
            "pf_mix" => Ok(Scene::Mix),
            _ => Err(format!("no expected picture for the program {name} (pf_tri, pf_mix)")),
        }
    }

    /// The colour the program writes for interpolated vertex colour `c`.
    pub fn shade(self, c: [f64; 4]) -> [f64; 4] {
        match self {
            Scene::Tri => c,
            Scene::Mix => [1.0 - c[2], c[1] * 0.5 + 0.25, c[0] + c[1] * 0.5, 1.0],
        }
    }
}

/// The GPU addresses of the frame's four buffers, as the kernel gave them
/// (or a host stand-in), and the GPU's TILER_FEATURES.
#[derive(Debug, Clone, Copy)]
pub struct Addrs {
    pub desc: u64,
    pub code: u64,
    pub color: u64,
    pub heap: HeapRange,
    pub tiler_features: u32,
}

/// The frame, packed: the two buffers' bytes and the two chain heads.
#[derive(Debug, Clone)]
pub struct Frame {
    pub desc: Layout,
    pub code: Layout,
    /// The fragment program's address.
    pub fs_code: u64,
    /// The vertex/tiler chain's head: the IDVS job.
    pub idvs_job: u64,
    /// The fragment chain's head.
    pub fragment_job: u64,
}

/// A `w` x `h` viewport at the origin, depth [0, 1], no scissor
/// (`panfrost_emit_viewport`, pan_cmdstream.c:774-855, the arm below arch 12):
/// unbounded x/y, the scissor the whole frame (inclusive maxima).
pub fn viewport(w: u32, h: u32) -> Viewport {
    Viewport {
        minimum_x: f32::NEG_INFINITY,
        minimum_y: f32::NEG_INFINITY,
        maximum_x: f32::INFINITY,
        maximum_y: f32::INFINITY,
        minimum_z: 0.0,
        maximum_z: 1.0,
        scissor_minimum_x: 0,
        scissor_minimum_y: 0,
        scissor_maximum_x: w - 1,
        scissor_maximum_y: h - 1,
    }
}

/// `Format` in a Pixel Format word: the format above the 12-bit component
/// order (v7.xml "Pixel Format"; `MALI_PACK_FMT`).
fn pixel_format(f: Format, order: RgbComponentOrder) -> u32 {
    (f.0 << 12) | order.0
}

/// `pan_varying_format` (src/panfrost/compiler/pan_nir_collect_varyings.c:
/// 15-55) and the format table's entry for it (src/panfrost/lib/
/// pan_format.c:451-454, 488, 538-548; on arch 7 R001 and RG01 are RGB1,
/// pan_format.h:305-306): the record format of `ncomps` components of
/// `ty`. Floats only: the frame refuses integer varyings.
fn varying_format(ty: AluType, ncomps: u8) -> Result<u32, String> {
    use RgbComponentOrder as O;
    let f = match (ty, ncomps) {
        (AluType::FLOAT32, 1) => (Format::R32F, O::RGB1),
        (AluType::FLOAT32, 2) => (Format::RG32F, O::RGB1),
        (AluType::FLOAT32, 3) => (Format::RGB32F, O::RGB1),
        (AluType::FLOAT32, 4) => (Format::RGBA32F, O::RGBA),
        (AluType::FLOAT16, 1) => (Format::R16F, O::RGB1),
        (AluType::FLOAT16, 2) => (Format::RG16F, O::RGB1),
        (AluType::FLOAT16, 3) => (Format::RGB16F, O::RGB1),
        (AluType::FLOAT16, 4) => (Format::RGBA16F, O::RGBA),
        _ => return Err(format!("a varying of {ncomps} x {ty:?} (the frame takes 16- and 32-bit floats)")),
    };
    Ok(pixel_format(f.0, f.1))
}

/// `pan_register_allocation` (src/panfrost/lib/pan_shader.h:31-37).
fn register_allocation(work_reg_count: u32) -> ShaderRegisterAllocation {
    if work_reg_count <= 32 {
        ShaderRegisterAllocation::_32_PER_THREAD
    } else {
        ShaderRegisterAllocation::_64_PER_THREAD
    }
}

/// `pan_make_preload` (pan_shader.h:70-92) of a vertex shader.
fn vertex_preload(preload: u64, fau_words: usize) -> Preload {
    let p = |r: u32| preload & (1 << r) != 0;
    let mut out = Preload::default();
    out.vertex.position_result_address_lo = p(58);
    out.vertex.position_result_address_hi = p(59);
    out.vertex.vertex_id = p(61);
    out.vertex.instance_id = p(62);
    // `pan_shader_prepare_bifrost_rsd` (:141-142): 64-bit FAU slots
    out.uniform_count = fau_words.div_ceil(2) as u32;
    out
}

/// What a program needs that the frame does not build, refused by name.
fn refuse_unbuilt(b: &Bundle) -> Result<(), String> {
    if b.gpu_id >> 28 != 7 {
        return Err(format!("the bundle is for gpu id {:#x}, not an arch-7 Mali", b.gpu_id));
    }
    for (st, s) in [("vertex", &b.vs.stage), ("fragment", &b.fs.stage)] {
        if s.tls_size != 0 {
            return Err(format!("the {st} shader needs thread storage (the frame has none)"));
        }
        if s.fau.iter().any(|&(ubo, _)| ubo != 1) {
            return Err(format!("the {st} shader pushes a word of UBO 0 (the frame has no user uniforms)"));
        }
        if s.ubo_count != if s.sysvals.is_empty() { 0 } else { 2 } {
            return Err(format!(
                "the {st} shader has {} uniform buffers (the frame has UBO 0 empty, UBO 1 the sysvals)",
                s.ubo_count
            ));
        }
    }
    if b.vs.varyings.contains(&VsVarying::None) {
        return Err("an empty vertex varying slot (the frame writes every record)".into());
    }
    if !b.vs.varyings.contains(&VsVarying::Position) {
        return Err("a vertex shader without gl_Position".into());
    }
    let f = &b.fs.flags;
    if f.writes_depth || f.writes_stencil || f.outputs_read != 0 {
        return Err("a fragment shader that writes depth or stencil or reads the target (the frame has neither)".into());
    }
    if (b.fs.outputs_written >> FRAG_RESULT_DATA0) & 1 == 0 || b.fs.blend.iter().all(|&(rt, _)| rt != 0) {
        return Err("a fragment shader that does not write render target 0".into());
    }
    Ok(())
}

/// `FRAG_RESULT_DATA0` (shader_enums.h).
const FRAG_RESULT_DATA0: u32 = 4;

/// The vertex Renderer State: `pan_shader_prepare_rsd` for the IDVS vertex
/// shader (src/panfrost/lib/pan_shader.h:184-214 and, for its Bifrost part,
/// `pan_shader_prepare_bifrost_rsd`, :138-179) from the bundle's shader
/// info, the vertex program at `code`.
pub fn vertex_rsd(code: u64, b: &Bundle) -> RendererState {
    let vs = &b.vs;
    let mut r = RendererState::default();
    r.shader.shader = code;
    r.shader.attribute_count = vs.attributes.len() as u32;
    r.shader.varying_count = vs.varyings.len() as u32;
    r.properties.uniform_buffer_count = vs.stage.ubo_count;
    r.properties.shader_register_allocation = register_allocation(vs.stage.work_reg_count);
    r.preload = vertex_preload(vs.stage.preload, vs.stage.fau.len());
    if vs.secondary_enable {
        r.secondary_preload = vertex_preload(vs.secondary_preload, vs.stage.fau.len());
        r.secondary_shader = code + u64::from(vs.secondary_offset);
        r.properties.secondary_shader_register_allocation = register_allocation(vs.secondary_work_reg_count);
    }
    r
}

/// `pan_pack_message_preload` (pan_shader.h:110-134).
fn message_preload(m: &Message) -> MessagePreload {
    let fmt = |fp16| if fp16 { MessagePreloadRegisterFormat::F16 } else { MessagePreloadRegisterFormat::F32 };
    match *m {
        Message::Disabled => MessagePreload { type_: MessageType::DISABLED, ..MessagePreload::default() },
        Message::LdVar { index, fp16, ncomps } => MessagePreload {
            type_: MessageType::LD_VAR,
            ld_var: LdVarPreload { varying_index: index, register_format: fmt(fp16), num_components: ncomps },
            ..MessagePreload::default()
        },
        Message::VarTex { index, texture, fp16, skip, zero_lod } => MessagePreload {
            type_: MessageType::VAR_TEX,
            var_tex: VarTexPreload {
                varying_index: index,
                texture_index: texture,
                register_format: fmt(fp16),
                skip,
                zero_lod,
            },
            ..MessagePreload::default()
        },
    }
}

/// `best_early_mode` and `analyze` of src/panfrost/lib/pan_earlyzs.c:22-118
/// for this frame's state (no depth or stencil write and no occlusion
/// query, no alpha-to-coverage, depth and stencil tests that always pass,
/// the ZS tile buffer not read: `pan_earlyzs_get` from
/// `panfrost_prepare_fs_state`, pan_cmdstream.c:507-511), on arch 7:
/// (kill, update).
fn early_zs(b: &Bundle) -> (PixelKill, PixelKill) {
    let f = &b.fs.flags;
    let shader_writes_zs = f.writes_depth || f.writes_stencil;
    let late_update = shader_writes_zs;
    let late_kill = shader_writes_zs || f.writes_global;
    // no early_fragment_tests (bundle.rs): never forced early
    let best_early = PixelKill::WEAK_EARLY;
    let kill = if late_kill { PixelKill::FORCE_LATE } else { best_early };
    let update = if late_update { PixelKill::FORCE_LATE } else { best_early };
    (kill, update)
}

/// The fragment Renderer State: `panfrost_emit_frag_shader`
/// (pan_cmdstream.c:619-668) for the bundle's program and GL's default
/// state: the shader's part (`pan_shader_prepare_rsd`, as above, with the
/// fragment arm of `pan_shader_prepare_bifrost_rsd`, pan_shader.h:146-161:
/// coverage always preloaded, the message preloads, the waits), the
/// draw-time part (`panfrost_prepare_fs_state`, pan_cmdstream.c:485-617:
/// early-ZS from the shader's flags ([`early_zs`]), forward pixel kill
/// allowed when the shader can (`pan_allow_forward_pixel_to_kill`,
/// pan_cmdstream.h:98-112: `can_fpk`, render target 0 written, no
/// alpha-to-coverage, blending off), sample mask 0xffff, overdraw alpha
/// both, point sprite origin lower left), the rasterizer's
/// (`panfrost_create_rasterizer_state`, pan_cmdstream.c:4050-4076: depth
/// clip near and far, depth range fixed, aligned line ends) and the
/// depth/stencil state's (depth test off: ALWAYS,
/// `panfrost_create_depth_stencil_state`, pan_cmdstream.c:4222-4297).
pub fn fragment_rsd(fs_code: u64, b: &Bundle) -> RendererState {
    let fs = &b.fs;
    let f = &fs.flags;
    let mut r = RendererState::default();
    r.shader.shader = fs_code;
    r.shader.varying_count = fs.varyings.len() as u32;
    let (kill, update) = early_zs(b);
    let p = &mut r.properties;
    p.uniform_buffer_count = fs.stage.ubo_count;
    p.stencil_from_shader = f.writes_stencil;
    p.depth_source = if f.writes_depth { DepthSource::SHADER } else { DepthSource::FIXED_FUNCTION };
    p.shader_register_allocation = register_allocation(fs.stage.work_reg_count);
    p.shader_modifies_coverage = f.writes_coverage || f.can_discard;
    p.allow_forward_pixel_to_be_killed = !f.writes_global;
    p.shader_wait_dependency_6 = fs.wait_6;
    p.shader_wait_dependency_7 = fs.wait_7;
    let rt_written = (fs.outputs_written >> FRAG_RESULT_DATA0) & 1;
    p.allow_forward_pixel_to_kill = f.can_fpk() && rt_written == 1;
    p.pixel_kill_operation = kill;
    p.zs_update_operation = update;
    p.point_sprite_coord_origin_max_y = true;
    let m = &mut r.multisample_misc;
    m.evaluate_per_sample = f.sample_shading;
    m.sample_mask = 0xffff;
    m.fixed_function_depth_range_fixed = true;
    m.shader_depth_range_fixed = true;
    m.overdraw_alpha0 = true;
    m.overdraw_alpha1 = true;
    m.depth_function = Func::ALWAYS;
    m.fixed_function_near_discard = true;
    m.fixed_function_far_discard = true;
    r.stencil_mask_misc.aligned_line_ends = true;
    let pl = fs.stage.preload;
    r.preload.uniform_count = fs.stage.fau.len().div_ceil(2) as u32;
    r.preload.fragment.primitive_id = pl & (1 << 57) != 0;
    r.preload.fragment.primitive_flags = pl & (1 << 58) != 0;
    r.preload.fragment.fragment_position = pl & (1 << 59) != 0;
    r.preload.fragment.sample_mask_id = pl & (1 << 61) != 0;
    r.preload.fragment.coverage = true;
    r.message_preload_1 = message_preload(&fs.messages[0]);
    r.message_preload_2 = message_preload(&fs.messages[1]);
    r
}

/// `pan_blend_type_from_nir` (src/panfrost/lib/pan_blend.c:646-667).
fn blend_register_format(ty: AluType) -> Result<RegisterFileFormat, String> {
    Ok(match (ty.base, ty.bits) {
        (Base::Float, 16) => RegisterFileFormat::F16,
        (Base::Float, 32) => RegisterFileFormat::F32,
        (Base::Int, 32) => RegisterFileFormat::I32,
        (Base::Uint, 32) => RegisterFileFormat::U32,
        (Base::Int, 16) => RegisterFileFormat::I16,
        (Base::Uint, 16) => RegisterFileFormat::U16,
        _ => return Err(format!("a blend of {ty:?}")),
    })
}

/// Render target 0's Blend descriptor (`panfrost_emit_blend`,
/// pan_cmdstream.c:285-427): blending off in GL, so the fixed-function
/// unit stores the source (A = src, B = src, C = 0) as opaque, dithered
/// RGBA8 (`pan_dithered_format_from_pipe_format`: RGBA8 TB, RGBA order),
/// from the registers of the type the program's BLEND takes
/// (`bifrost.blend[0].type`, :419-420).
pub fn blend(b: &Bundle) -> Result<Blend, String> {
    let ty = b.fs.blend.iter().find(|x| x.0 == 0).map(|x| x.1).ok_or("no blend to render target 0")?;
    let src_only = BlendFunction {
        a: BlendOperandA::SRC,
        b: BlendOperandB::SRC,
        c: BlendOperandC::ZERO,
        ..BlendFunction::default()
    };
    Ok(Blend {
        enable: true,
        round_to_fb_precision: false,
        equation: BlendEquation { rgb: src_only, alpha: src_only, color_mask: 0xf },
        internal: InternalBlend {
            mode: BlendMode::OPAQUE,
            fixed_function: BlendFixedFunction {
                num_comps: 4,
                rt: 0,
                conversion: InternalConversion {
                    memory_format: pixel_format(Format::RGBA8_TB, RgbComponentOrder::RGBA),
                    register_format: blend_register_format(ty)?,
                    ..InternalConversion::default()
                },
                ..BlendFixedFunction::default()
            },
            ..InternalBlend::default()
        },
        ..Blend::default()
    })
}

/// A 1D attribute or varying buffer: `stride`-byte records, `size` bytes,
/// at a 64-byte aligned address (the Pointer keeps bits 6 and up).
fn buffer(pointer: u64, stride: u32, size: u32) -> AttributeBuffer {
    AttributeBuffer { type_: AttributeType::_1D, pointer, stride, size, ..AttributeBuffer::default() }
}

/// Packs a list of 16-byte records.
fn records<const N: usize>(items: &[[u8; N]]) -> Vec<u8> {
    items.iter().flat_map(|b| b.iter().copied()).collect()
}

/// The code buffer: the vertex binary at 0, the fragment program after it
/// at the next [`FS_ALIGN`] boundary; (bytes, fragment offset).
pub fn code(b: &Bundle) -> Result<(Vec<u8>, u64), String> {
    let fs_off = b.vs.stage.code.len().next_multiple_of(FS_ALIGN);
    let end = fs_off + b.fs.stage.code.len();
    if end > CODE_BYTES {
        return Err(format!("the programs take {end} bytes, the code buffer {CODE_BYTES}"));
    }
    let mut c = vec![0u8; CODE_BYTES];
    c[..b.vs.stage.code.len()].copy_from_slice(&b.vs.stage.code);
    c[fs_off..end].copy_from_slice(&b.fs.stage.code);
    Ok((c, fs_off as u64))
}

/// The varying buffers present (`panfrost_bi_varying_present`,
/// pan_cmdstream.c:2585-2620: general and position, point size refused)
/// and each one's index (`pan_varying_index`): general 0, position 1.
const GENERAL_BUFFER: u32 = 0;
const POSITION_BUFFER: u32 = 1;

/// A packed Attribute record (a varying's).
type Record = [u8; 8];

/// The varying records of both stages (`panfrost_bi_emit_varying_descs`,
/// pan_cmdstream.c:2737-2824): (vertex records, fragment records). A
/// fragment slot reads the vertex slot of its location: the format's base
/// type from the fragment shader, its size and the component count from
/// the vertex shader, the vertex slot's offset; a fragment slot with no
/// vertex slot reads a constant. A vertex generic slot no fragment slot
/// reads is written as a constant (`loc_matched`); the position slot is
/// the position buffer's (`pan_emit_vary_special`, :2680-2686: SNAP_4).
/// Offset enable is off on Bifrost (`pan_emit_vary`, :2637-2647).
fn varying_records(b: &Bundle) -> Result<(Vec<Record>, Vec<Record>), String> {
    let pack = |buffer_index, format, offset: u32| -> Result<[u8; 8], String> {
        Attribute { buffer_index, offset_enable: false, format, offset: offset as i32 }
            .pack()
            .map_err(|e| format!("{e:?}"))
    };
    let constant = pixel_format(Format::CONSTANT, RgbComponentOrder::RGBA);
    let mut fs = Vec::new();
    let mut matched = Vec::new();
    for &(location, fty) in &b.fs.varyings {
        let vs_slot = b.vs.varyings.iter().find_map(|v| match *v {
            VsVarying::Generic { location: l, ty, ncomps, offset } if l == location => Some((ty, ncomps, offset)),
            _ => None,
        });
        match vs_slot {
            Some((vty, ncomps, offset)) => {
                matched.push(location);
                let ty = AluType { base: fty.base, bits: vty.bits };
                fs.push(pack(GENERAL_BUFFER, varying_format(ty, ncomps)?, offset)?);
            }
            None => fs.push(pack(0, constant, 0)?),
        }
    }
    let mut vs = Vec::new();
    for v in &b.vs.varyings {
        vs.push(match *v {
            VsVarying::Position => pack(POSITION_BUFFER, pixel_format(Format::SNAP_4, RgbComponentOrder::RGBA), 0)?,
            VsVarying::Generic { location, ty, ncomps, offset } if matched.contains(&location) => {
                pack(GENERAL_BUFFER, varying_format(ty, ncomps)?, offset)?
            }
            VsVarying::Generic { .. } => pack(0, constant, 0)?,
            VsVarying::None => return Err("an empty vertex varying slot".into()),
        });
    }
    Ok((vs, fs))
}

/// A sysval's vec4 for a `w` x `h` viewport at the origin, depth range
/// [0, 1] (`panfrost_upload_viewport_scale_sysval` and
/// `_offset_sysval`, pan_cmdstream.c:1060-1082; the blend constants are
/// GL's default, zero).
fn sysval_value(s: Sysval, w: u32, h: u32) -> [f32; 4] {
    let (hw, hh) = (w as f32 / 2.0, h as f32 / 2.0);
    match s {
        Sysval::ViewportScale => [hw, hh, 0.5, 0.0],
        Sysval::ViewportOffset => [hw, hh, 0.5, 0.0],
        Sysval::BlendConstants => [0.0; 4],
    }
}

/// A stage's sysval UBO (one vec4 each, in the table's order; the vec3
/// sysvals' fourth word zero, as Mesa leaves it) and its push uniforms: each
/// FAU word the UBO's word at its offset (`panfrost_emit_const_buf`,
/// pan_cmdstream.c:1490-1560).
fn sysvals_and_push(s: &crate::bundle::Stage) -> Result<(Vec<u8>, Vec<u8>), String> {
    let ubo: Vec<u8> =
        s.sysvals.iter().flat_map(|&v| sysval_value(v, WIDTH, HEIGHT)).flat_map(f32::to_le_bytes).collect();
    let mut push = Vec::new();
    for &(_, offset) in &s.fau {
        let o = offset as usize;
        let w = ubo.get(o..o + 4).ok_or_else(|| format!("a pushed word at UBO 1 + {o}, past the sysvals"))?;
        push.extend_from_slice(w);
    }
    Ok((ubo, push))
}

/// The vertex data of a GLSL attribute the frame feeds.
fn attribute_data(name: &str) -> Result<&'static [[f32; 4]; 3], String> {
    match name {
        "pos" => Ok(&POSITIONS),
        "col" => Ok(&COLOURS),
        _ => Err(format!("the attribute {name} (the frame feeds pos and col)")),
    }
}

/// The frame at `a` with the programs of `b`.
pub fn build(a: &Addrs, b: &Bundle) -> Result<Frame, String> {
    let pk = |e: yakogl_mali_genxml::pack::PackError| format!("{e:?}");
    refuse_unbuilt(b)?;
    let mut d = Layout::new(a.desc, DESC_BYTES);
    let (code_bytes, fs_off) = code(b)?;
    let code = Layout::filled(a.code, code_bytes);
    let n = POSITIONS.len() as u32;

    // The vertex data: one buffer per attribute record, vec4 f32 per vertex.
    let f32s = |rows: &[[f32; 4]]| -> Vec<u8> { rows.iter().flatten().flat_map(|v| v.to_le_bytes()).collect() };
    let mut data = Vec::new();
    for name in &b.vs.attributes {
        let label = match name.as_str() {
            "pos" => "pos data",
            "col" => "col data",
            _ => "attribute data",
        };
        data.push(d.put(label, &f32s(attribute_data(name)?), 64));
    }
    // The varying buffers the IDVS job writes: the general one
    // (`generic_size_B` per vertex) and gl_Position (fp32 vec4)
    // (`panfrost_bi_emit_varying_descriptor`, pan_cmdstream.c:2843-2936).
    let stride = b.vs.generic_size;
    let vary_general = d.alloc("general varyings", (stride * n).max(16) as usize, 64);
    let vary_position = d.alloc("positions", 16 * n as usize, 64);
    let sample_positions = d.put("sample positions", &single_sample_positions(), 64);

    // Attribute buffers, one per record, then an empty record that stops
    // the Bifrost prefetch (`panfrost_emit_vertex_data`, pan_cmdstream.c:
    // 2499-2500). The records name each buffer at offset 0: the data is
    // 64-byte aligned, so Mesa's offset fix-up (:2514-2530) adds nothing.
    let mut bufs: Vec<[u8; 16]> =
        data.iter().map(|&p| buffer(p, 16, 16 * n).pack()).collect::<Result<_, _>>().map_err(pk)?;
    bufs.push(AttributeBuffer::default().pack().map_err(pk)?);
    let attr_bufs = d.put("attribute buffers", &records(&bufs), 64);
    let rgba32f = pixel_format(Format::RGBA32F, RgbComponentOrder::RGBA);
    let attrs: Vec<[u8; 8]> = (0..b.vs.attributes.len() as u32)
        .map(|i| Attribute { buffer_index: i, offset_enable: true, format: rgba32f, offset: 0 }.pack())
        .collect::<Result<_, _>>()
        .map_err(pk)?;
    let attrs = d.put("attributes", &records(&attrs), 64);
    // Varying buffers: the general one (a zeroed record when no generic
    // varying has bytes, :2913-2918), the position one, then a zeroed
    // record ("Suppress prefetch on Bifrost", :2895-2898).
    let general = if stride != 0 { buffer(vary_general, stride, stride * n).pack().map_err(pk)? } else { [0u8; 16] };
    let vary_bufs = d.put(
        "varying buffers",
        &records(&[general, buffer(vary_position, 16, 16 * n).pack().map_err(pk)?, [0u8; 16]]),
        64,
    );
    let (vs_records, fs_records) = varying_records(b)?;
    let vs_varyings = d.put("vertex varyings", &records(&vs_records), 64);
    let fs_varyings = d.put("fragment varyings", &records(&fs_records), 64);

    // The sysval uniform buffers (UBO 1) and the push uniforms
    // (`panfrost_emit_const_buf`); UBO 0, the program's own uniforms, is
    // empty (a null record).
    let (vs_sysvals, vs_push) = sysvals_and_push(&b.vs.stage)?;
    let (fs_sysvals, fs_push) = sysvals_and_push(&b.fs.stage)?;
    let vs_sysvals_at = d.put("vertex sysvals", &vs_sysvals, 16);
    let fs_sysvals_at = d.put("fragment sysvals", &fs_sysvals, 16);
    let ubos = |sysvals: u64, bytes: usize| -> Result<Vec<u8>, String> {
        // `panfrost_emit_ubo` (pan_cmdstream.c:1437-1459): entries of 16
        // bytes. A null UBO 0 is all zero (the trace's "ubuf_0 = 0x0").
        let mut v = vec![0u8; 8];
        v.extend_from_slice(&UniformBuffer { entries: (bytes / 16) as u32, pointer: sysvals }.pack().map_err(pk)?);
        Ok(v)
    };
    let vs_ubos = d.put("vertex uniform buffers", &ubos(vs_sysvals_at, vs_sysvals.len())?, 16);
    let fs_ubos = d.put("fragment uniform buffers", &ubos(fs_sysvals_at, fs_sysvals.len())?, 16);
    let vs_push = d.put("vertex push uniforms", &vs_push, 16);
    let fs_push = d.put("fragment push uniforms", &fs_push, 16);
    // "We always need at least 1 sampler for txf to work"
    // (`panfrost_emit_sampler_descriptors`, pan_cmdstream.c:2022-2029, and
    // `panfrost_upload_wa_sampler`, :2013-2020): a default
    // sampler per stage.
    let vs_sampler = d.put("vertex sampler", &Sampler::default().pack().map_err(pk)?, 32);
    let fs_sampler = d.put("fragment sampler", &Sampler::default().pack().map_err(pk)?, 32);

    // Thread storage: no stack, no workgroup memory (`emit_tls`,
    // pan_cmdstream.c:2960-2972; the G31 reports TLS_ALLOC 0 and a program
    // that spills is refused).
    let tls = d.put("local storage", &LocalStorage::default().pack().map_err(pk)?, 64);
    let viewport = d.put("viewport", &viewport(WIDTH, HEIGHT).pack().map_err(pk)?, 64);
    let vs_rsd = d.put("vertex renderer state", &vertex_rsd(a.code, b).pack().map_err(pk)?, 64);
    let fs_code = a.code + fs_off;
    let mut fs_state = fragment_rsd(fs_code, b).pack().map_err(pk)?.to_vec();
    fs_state.extend_from_slice(&blend(b)?.pack().map_err(pk)?);
    let fs_rsd = d.put("fragment renderer state", &fs_state, 64);

    // The tiler heap and context (frame.rs).
    let heap_desc = d.put("tiler heap", &tiler_heap(a.heap).pack().map_err(pk)?, 64);
    let max_levels = (a.tiler_features >> 8) & 0xf;
    let tiler_ctx =
        d.put("tiler context", &tiler_context(WIDTH, HEIGHT, max_levels, a.heap, heap_desc).pack().map_err(pk)?, 64);

    // The IDVS job (`jm_emit_tiler_job` and `jm_emit_vertex_draw`,
    // pan_jm.c:845-874 and 477-489, packed into an INDEXED_VERTEX_JOB as
    // pan_jm.c:1013-1021 does).
    let job = d.alloc("idvs job", IndexedVertexJob::LENGTH, 64);
    // Non-instanced: `invocations` is the vertex count less one, the rest
    // fixed (pan_jm.c:963-977).
    let invocation = Invocation {
        invocations: n - 1,
        workgroups_z_shift: 32,
        thread_group_split: 2, // MALI_SPLIT_MIN_EFFICIENT
        ..Invocation::default()
    };
    // `jm_emit_primitive` (pan_jm.c:693-765): triangles, not indexed, the
    // last vertex provokes (flatshade_first off), depth clip near and far,
    // the varying program runs when the shader has one
    // (`info.vs.secondary_enable`), task split 6.
    let primitive = Primitive {
        draw_mode: DrawMode::TRIANGLES,
        first_provoking_vertex: false,
        low_depth_cull: true,
        high_depth_cull: true,
        secondary_shader: b.vs.secondary_enable,
        job_task_split: 6,
        index_count: u64::from(n),
        ..Primitive::default()
    };
    // `panfrost_emit_primitive_size` (pan_cmdstream.h:144-157): not points,
    // so the line width, 1.0.
    let prim_size = PrimitiveSize { fixed_sized: 1.0, ..PrimitiveSize::default() };
    // `jm_emit_tiler_draw`, arch <= 8 arm (pan_jm.c:665-687): the fragment
    // side of the draw.
    let fragment_draw = Draw {
        position: vary_position,
        state: fs_rsd,
        viewport,
        varyings: fs_varyings,
        varying_buffers: vary_bufs,
        thread_storage: tls,
        uniform_buffers: fs_ubos,
        push_uniforms: fs_push,
        samplers: fs_sampler,
        ..Draw::default()
    };
    // `jm_emit_vertex_draw` (pan_jm.c:477-489).
    let vertex_draw = Draw {
        state: vs_rsd,
        attributes: attrs,
        attribute_buffers: attr_bufs,
        varyings: vs_varyings,
        varying_buffers: vary_bufs,
        thread_storage: tls,
        uniform_buffers: vs_ubos,
        push_uniforms: vs_push,
        samplers: vs_sampler,
        ..Draw::default()
    };
    d.write(job + IndexedVertexJob::INVOCATION_OFFSET as u64, &invocation.pack().map_err(pk)?);
    d.write(job + IndexedVertexJob::PRIMITIVE_OFFSET as u64, &primitive.pack().map_err(pk)?);
    d.write(job + IndexedVertexJob::PRIMITIVE_SIZE_OFFSET as u64, &prim_size.pack().map_err(pk)?);
    d.write(job + IndexedVertexJob::TILER_OFFSET as u64, &TilerPointer { address: tiler_ctx }.pack().map_err(pk)?);
    d.write(job + IndexedVertexJob::FRAGMENT_DRAW_OFFSET as u64, &fragment_draw.pack().map_err(pk)?);
    d.write(job + IndexedVertexJob::VERTEX_DRAW_OFFSET as u64, &vertex_draw.pack().map_err(pk)?);
    let mut vtc = Chain::default();
    vtc.add_job(&mut d, job, JobType::INDEXED_VERTEX, false, 0).map_err(pk)?;

    // The framebuffer (Mesa allocates it first, `GENX(jm_init_batch)`,
    // pan_jm.c:25-38; here it follows: only the addresses differ) and the
    // fragment job.
    let fb = FbInfo {
        target: LinearRgba8 { base: a.color, width: WIDTH, height: HEIGHT, row_stride: ROW_STRIDE },
        clear_rgba8: CLEAR,
        tiler_context: tiler_ctx,
        sample_positions,
        tib_budget: frame::G31_TIB_BUDGET,
    };
    let (fbd_bytes, tag) = framebuffer(&fb).map_err(pk)?;
    let fbd = d.put("framebuffer", &fbd_bytes, 64);
    let frag = fragment_job(&mut d, WIDTH, HEIGHT, fbd | tag).map_err(pk)?;
    Ok(Frame { desc: d, code, fs_code, idvs_job: vtc.first_job, fragment_job: frag })
}

/// The edge function of `a`, `b` at `p` (pixels): positive on one side.
fn edge(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

/// The vertices in framebuffer pixels (x = 32 * ndc + 32, likewise y; row
/// 0 of the target is y in [0, 1)).
pub fn window_vertices() -> [[f64; 2]; 3] {
    POSITIONS.map(|p| {
        [
            f64::from(p[0]) * f64::from(WIDTH) / 2.0 + f64::from(WIDTH) / 2.0,
            f64::from(p[1]) * f64::from(HEIGHT) / 2.0 + f64::from(HEIGHT) / 2.0,
        ]
    })
}

/// A pixel centre this close to an edge (in pixels) may fall either way:
/// the rasteriser snaps vertices to a fixed-point grid and breaks ties by
/// its own rule, so such a pixel may be cleared or covered.
pub const EDGE_BAND: f64 = 1.0 / 32.0;

/// What pixel (x, y) is expected to hold.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Expect {
    /// Outside the triangle: exactly [`CLEAR`].
    Clear,
    /// Inside: the scene's colour of the interpolated vertex colours
    /// (w = 1, so linear barycentrics), 0..=255 per channel.
    Covered([f64; 4]),
    /// Within [`EDGE_BAND`] of an edge: either of the two.
    Either([f64; 4]),
}

/// The expected picture of `scene` at pixel (x, y), its centre at
/// (x + 0.5, y + 0.5).
pub fn expected(scene: Scene, x: u32, y: u32) -> Expect {
    let v = window_vertices();
    let p = [f64::from(x) + 0.5, f64::from(y) + 0.5];
    let area = edge(v[0], v[1], v[2]);
    let l = [edge(v[1], v[2], p) / area, edge(v[2], v[0], p) / area, edge(v[0], v[1], p) / area];
    let mut colour = [0.0; 4];
    for (i, ch) in colour.iter_mut().enumerate() {
        *ch = (0..3).map(|k| l[k] * f64::from(COLOURS[k][i])).sum::<f64>();
    }
    let c = scene.shade(colour).map(|v| 255.0 * v);
    // The distance of the centre to each edge, in pixels.
    let edges = [(v[1], v[2]), (v[2], v[0]), (v[0], v[1])];
    let near = edges.iter().any(|&(a, b)| {
        let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        (edge(a, b, p) / len).abs() < EDGE_BAND
    });
    if near {
        Expect::Either(c.map(|v| v.clamp(0.0, 255.0)))
    } else if l.iter().all(|&w| w > 0.0) {
        Expect::Covered(c)
    } else {
        Expect::Clear
    }
}

/// How far each channel of a covered pixel may be from [`expected`]: the
/// varying is interpolated and blended at F16 (11-bit mantissa) and the
/// RGBA8 store is dithered (the render target's `Dithering Enable`, as
/// Mesa sets it).
pub const TOLERANCE: f64 = 3.0;

/// The comparison of a read-back target with the expected picture.
#[derive(Debug, Default)]
pub struct Verdict {
    /// Pixels expected covered, and those that may go either way.
    pub covered_sure: u32,
    pub covered_either: u32,
    /// Pixels with alpha 255 in the target.
    pub covered: u32,
    /// (x, y, got RGBA, what was expected).
    pub mismatches: Vec<(u32, u32, [u8; 4], Expect)>,
}

impl Verdict {
    pub fn pass(&self) -> bool {
        self.mismatches.is_empty()
            && self.covered >= self.covered_sure
            && self.covered <= self.covered_sure + self.covered_either
    }
}

fn near(got: [u8; 4], c: [f64; 4]) -> bool {
    (0..4).all(|i| (f64::from(got[i]) - c[i]).abs() <= TOLERANCE)
}

/// Compares `rgba` (the linear target, row 0 first) with the expected
/// picture of `scene`: a covered pixel has alpha 255 and each colour channel within
/// [`TOLERANCE`]; an outside pixel is exactly [`CLEAR`]; a pixel in the
/// edge band either.
pub fn check(scene: Scene, rgba: &[u8]) -> Verdict {
    let mut v = Verdict::default();
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let o = (y * ROW_STRIDE + 4 * x) as usize;
            let got: [u8; 4] = rgba[o..o + 4].try_into().expect("four bytes");
            let want = expected(scene, x, y);
            if got[3] == 255 {
                v.covered += 1;
            }
            let ok = match want {
                Expect::Clear => got == CLEAR,
                Expect::Covered(c) => {
                    v.covered_sure += 1;
                    near(got, c)
                }
                Expect::Either(c) => {
                    v.covered_either += 1;
                    got == CLEAR || near(got, c)
                }
            };
            if !ok {
                v.mismatches.push((x, y, got, want));
            }
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn few_pixels_are_in_the_edge_band() {
        let mut either = 0;
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                if matches!(expected(Scene::Tri, x, y), Expect::Either(_)) {
                    either += 1;
                }
            }
        }
        // 19 for these vertices: on a 1/8 grid, the edges meet some
        // centres exactly (the tie-break rule decides those).
        assert!(either <= 24, "{either} pixels in the edge band");
    }

    fn picture(scene: Scene) -> Vec<u8> {
        let mut img = vec![0u8; COLOR_BYTES];
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let o = (y * ROW_STRIDE + 4 * x) as usize;
                let px = match expected(scene, x, y) {
                    Expect::Clear | Expect::Either(_) => CLEAR,
                    Expect::Covered(c) => c.map(|v| v.round() as u8),
                };
                img[o..o + 4].copy_from_slice(&px);
            }
        }
        img
    }

    #[test]
    fn the_expected_picture_checks_itself() {
        for scene in [Scene::Tri, Scene::Mix] {
            let v = check(scene, &picture(scene));
            assert!(v.pass(), "{v:?}");
            assert!(v.covered > 1000 && v.covered < 3000, "{}", v.covered);
            // A blank (cleared) target fails, with every covered pixel listed.
            let blank: Vec<u8> = CLEAR.iter().copied().cycle().take(COLOR_BYTES).collect();
            let b = check(scene, &blank);
            assert!(!b.pass());
            assert_eq!(b.mismatches.len() as u32, v.covered_sure);
        }
        // The two pictures differ: pf_tri's picture is not pf_mix's.
        assert!(!check(Scene::Mix, &picture(Scene::Tri)).pass());
        assert!(!check(Scene::Tri, &picture(Scene::Mix)).pass());
    }

    /// pf_mix's colours at the three corners: red (1, 0, 0) to (1, 1/4,
    /// 1), green to (1, 3/4, 1/2), blue to (0, 1/4, 0), alpha 1.
    #[test]
    fn pf_mix_shades_the_corners() {
        let s = Scene::Mix;
        assert_eq!(s.shade([1.0, 0.0, 0.0, 1.0]), [1.0, 0.25, 1.0, 1.0]);
        assert_eq!(s.shade([0.0, 1.0, 0.0, 1.0]), [1.0, 0.75, 0.5, 1.0]);
        assert_eq!(s.shade([0.0, 0.0, 1.0, 1.0]), [0.0, 0.25, 0.0, 1.0]);
        assert!(Scene::of("pf_other").is_err());
    }

    fn host() -> Addrs {
        Addrs {
            desc: 0xf7fe_0000,
            code: 0xf7ff_c000,
            color: 0xf7ff_0000,
            heap: HeapRange { base: 0xf800_0000, size: HEAP_BYTES },
            tiler_features: 0x209,
        }
    }

    #[test]
    fn the_frame_builds_and_fits() {
        for b in [Bundle::mesa_tri(), Bundle::parse(PF_MIX).unwrap()] {
            let f = build(&host(), &b).unwrap();
            assert!(f.desc.bytes.len() <= DESC_BYTES);
            assert_eq!(f.idvs_job % 64, 0);
            assert_eq!(f.fragment_job % 64, 0);
        }
    }

    const PF_MIX: &str = include_str!("../tri/pf_mix.bundle");

    /// pf_mix's frame takes its facts from the bundle: three components
    /// of v_bgr/v_g packed in one RGB32F record, 12 bytes a vertex in the
    /// general buffer, the fragment record F32 of three components from the
    /// vertex slot (`pan_cmdstream.c`), a three-component LD_VAR preload;
    /// as Mesa's own frame for these sources (the drm-shim trace: record
    /// format RGB32F RGB1, stride 0xc, preload LD_VAR F16 3 components).
    #[test]
    fn pf_mix_s_frame_follows_its_bundle() {
        let b = Bundle::parse(PF_MIX).unwrap();
        let f = build(&host(), &b).unwrap();
        let region = |n: &str| f.desc.region(n).unwrap().1.to_vec();
        let rgb32f = pixel_format(Format::RGB32F, RgbComponentOrder::RGB1);
        let rec = |b: &[u8]| Attribute::unpack(&b[..8].try_into().unwrap()).unwrap();
        let vs = region("vertex varyings");
        assert_eq!(rec(&vs[8..]), Attribute { buffer_index: 0, offset_enable: false, format: rgb32f, offset: 0 });
        let fs = region("fragment varyings");
        assert_eq!(rec(&fs), Attribute { buffer_index: 0, offset_enable: false, format: rgb32f, offset: 0 });
        let bufs = region("varying buffers");
        let general = AttributeBuffer::unpack_as(&bufs[..16].try_into().unwrap(), &["Divisor"]).unwrap();
        assert_eq!((general.stride, general.size), (12, 36));
        let r = fragment_rsd(f.fs_code, &b);
        assert_eq!(r.message_preload_1.ld_var.num_components, 3);
        assert_eq!(&region("fragment renderer state")[..RendererState::LENGTH], &r.pack().unwrap()[..]);
        assert_eq!(f.fs_code - host().code, 0x180, "after the 0x160-byte vertex binary");
        let code = &f.code.bytes;
        assert_eq!(&code[0x180..0x180 + b.fs.stage.code.len()], &b.fs.stage.code[..]);
    }

    /// What the frame does not build is refused by name, not drawn wrong.
    #[test]
    fn what_the_frame_lacks_is_refused() {
        let mut b = Bundle::mesa_tri();
        b.fs.flags.writes_depth = true;
        assert!(build(&host(), &b).unwrap_err().contains("depth"));
        let mut b = Bundle::mesa_tri();
        b.vs.attributes[1] = "normal".into();
        assert!(build(&host(), &b).unwrap_err().contains("normal"));
        let mut b = Bundle::mesa_tri();
        b.vs.stage.fau.push((0, 0));
        assert!(build(&host(), &b).unwrap_err().contains("UBO 0"));
        let mut b = Bundle::mesa_tri();
        b.vs.stage.tls_size = 16;
        assert!(build(&host(), &b).unwrap_err().contains("thread storage"));
    }
}

#[cfg(test)]
#[path = "tri_mesa_tests.rs"]
mod mesa_tests;
