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
//! `pan_cmdstream.c` and `pan_jm.c` are src/gallium/drivers/panfrost/.
//! What differs from Mesa's frame on purpose, and why, is the list in
//! `tri/tri_ref.allow` (README.md, "pf_tri").

use crate::frame::{
    self, fragment_job, framebuffer, single_sample_positions, tiler_context, tiler_heap, Chain, FbInfo, HeapRange,
    Layout, LinearRgba8,
};
use crate::tri_shaders;
use yakogl_mali_genxml::pack::PackError;
use yakogl_mali_genxml::v7::{
    Attribute, AttributeBuffer, AttributeType, Blend, BlendEquation, BlendFixedFunction, BlendFunction, BlendMode,
    BlendOperandA, BlendOperandB, BlendOperandC, DepthSource, Draw, DrawMode, Format, Func, IndexedVertexJob,
    InternalBlend, InternalConversion, Invocation, JobType, LdVarPreload, LocalStorage, MessagePreload,
    MessagePreloadRegisterFormat, MessageType, PixelKill, Primitive, PrimitiveSize, RegisterFileFormat, RendererState,
    RgbComponentOrder, Sampler, ShaderRegisterAllocation, TilerPointer, UniformBuffer, Viewport,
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

/// The vertex Renderer State: `pan_shader_prepare_rsd` for the IDVS vertex
/// shader (src/panfrost/lib/pan_shader.h:184-214 and, for its Bifrost
/// part, `pan_shader_prepare_bifrost_rsd`, :138-179) with the trace's shader info: two
/// attributes, two varying records (position and v_col), two uniform
/// buffers (UBO 0 empty, UBO 1 the sysvals), three FAU slots for both
/// programs, the varying program at its offset.
pub fn vertex_rsd(code: u64) -> RendererState {
    let mut r = RendererState::default();
    r.shader.shader = code;
    r.shader.attribute_count = 2;
    r.shader.varying_count = 2;
    r.properties.uniform_buffer_count = 2;
    r.properties.shader_register_allocation = ShaderRegisterAllocation::_32_PER_THREAD;
    r.properties.secondary_shader_register_allocation = ShaderRegisterAllocation::_32_PER_THREAD;
    r.preload.uniform_count = 3;
    r.preload.vertex.position_result_address_lo = true;
    r.preload.vertex.position_result_address_hi = true;
    r.preload.vertex.vertex_id = true;
    r.preload.vertex.instance_id = true;
    r.secondary_preload.uniform_count = 3;
    r.secondary_preload.vertex.vertex_id = true;
    r.secondary_preload.vertex.instance_id = true;
    r.secondary_shader = code + tri_shaders::VS_VARYING_OFFSET;
    r
}

/// The fragment Renderer State: `panfrost_emit_frag_shader`
/// (pan_cmdstream.c:619-668) for this program and GL's default state: the
/// shader's part (`pan_shader_prepare_rsd`, as above: one varying, two
/// uniform buffers, two FAU slots, coverage preloaded, the LD_VAR message
/// preload, wait dependency 6), the draw-time part
/// (`panfrost_prepare_fs_state`, pan_cmdstream.c:485-617: early-ZS weak
/// early from the shader's table with no depth/stencil, forward pixel kill
/// allowed, sample mask 0xffff, overdraw alpha both, point sprite origin
/// lower left), the rasterizer's (`panfrost_create_rasterizer_state`,
/// pan_cmdstream.c:4050-4076: depth clip near and far, depth range fixed,
/// aligned line ends) and the depth/stencil state's (depth test off: ALWAYS,
/// `panfrost_create_depth_stencil_state`, pan_cmdstream.c:4222-4297).
pub fn fragment_rsd(code: u64) -> RendererState {
    let mut r = RendererState::default();
    r.shader.shader = code + tri_shaders::FS_OFFSET;
    r.shader.varying_count = 1;
    let p = &mut r.properties;
    p.uniform_buffer_count = 2;
    p.depth_source = DepthSource::FIXED_FUNCTION;
    p.shader_register_allocation = ShaderRegisterAllocation::_32_PER_THREAD;
    p.allow_forward_pixel_to_kill = true;
    p.allow_forward_pixel_to_be_killed = true;
    p.pixel_kill_operation = PixelKill::WEAK_EARLY;
    p.zs_update_operation = PixelKill::WEAK_EARLY;
    p.point_sprite_coord_origin_max_y = true;
    p.shader_wait_dependency_6 = true;
    let m = &mut r.multisample_misc;
    m.sample_mask = 0xffff;
    m.fixed_function_depth_range_fixed = true;
    m.shader_depth_range_fixed = true;
    m.overdraw_alpha0 = true;
    m.overdraw_alpha1 = true;
    m.depth_function = Func::ALWAYS;
    m.fixed_function_near_discard = true;
    m.fixed_function_far_discard = true;
    r.stencil_mask_misc.aligned_line_ends = true;
    r.preload.uniform_count = 2;
    r.preload.fragment.coverage = true;
    r.message_preload_1 = MessagePreload {
        type_: MessageType::LD_VAR,
        ld_var: LdVarPreload {
            varying_index: 0,
            register_format: MessagePreloadRegisterFormat::F16,
            num_components: 4,
        },
        ..MessagePreload::default()
    };
    r
}

/// Render target 0's Blend descriptor (`panfrost_emit_blend`,
/// pan_cmdstream.c:285-427): blending off in GL, so the fixed-function
/// unit stores the source (A = src, B = src, C = 0) as opaque, dithered
/// RGBA8 (`pan_dithered_format_from_pipe_format`: RGBA8 TB, RGBA order),
/// from F16 registers (the fragment output is mediump).
pub fn blend() -> Blend {
    let src_only = BlendFunction {
        a: BlendOperandA::SRC,
        b: BlendOperandB::SRC,
        c: BlendOperandC::ZERO,
        ..BlendFunction::default()
    };
    Blend {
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
                    register_format: RegisterFileFormat::F16,
                    ..InternalConversion::default()
                },
                ..BlendFixedFunction::default()
            },
            ..InternalBlend::default()
        },
        ..Blend::default()
    }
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

/// The frame at `a`.
pub fn build(a: &Addrs) -> Result<Frame, PackError> {
    let mut d = Layout::new(a.desc, DESC_BYTES);
    let code = Layout::filled(a.code, tri_shaders::code());
    let n = POSITIONS.len() as u32;

    // The vertex data: one buffer per attribute, vec4 f32 per vertex.
    let f32s = |rows: &[[f32; 4]]| -> Vec<u8> { rows.iter().flatten().flat_map(|v| v.to_le_bytes()).collect() };
    let pos_data = d.put("pos data", &f32s(&POSITIONS), 64);
    let col_data = d.put("col data", &f32s(&COLOURS), 64);
    // The varying buffers the IDVS job writes: v_col (record 0 of the
    // general buffer) and gl_Position (fp32 vec4), 16 bytes per vertex each
    // (`panfrost_bi_emit_varying_descriptor`, pan_cmdstream.c:2843-2936).
    let vary_general = d.alloc("general varyings", 16 * n as usize, 64);
    let vary_position = d.alloc("positions", 16 * n as usize, 64);
    let sample_positions = d.put("sample positions", &single_sample_positions(), 64);

    // Attribute buffers: pos, col, then an empty record that stops the
    // Bifrost prefetch (`panfrost_emit_vertex_data`, pan_cmdstream.c:
    // 2499-2500). The records name each buffer at offset 0: the data is
    // 64-byte aligned, so Mesa's offset fix-up (:2514-2530) adds nothing.
    let attr_bufs = d.put(
        "attribute buffers",
        &records(&[
            buffer(pos_data, 16, 16 * n).pack()?,
            buffer(col_data, 16, 16 * n).pack()?,
            AttributeBuffer::default().pack()?,
        ]),
        64,
    );
    let rgba32f = pixel_format(Format::RGBA32F, RgbComponentOrder::RGBA);
    let attrs = d.put(
        "attributes",
        &records(&[
            Attribute { buffer_index: 0, offset_enable: true, format: rgba32f, offset: 0 }.pack()?,
            Attribute { buffer_index: 1, offset_enable: true, format: rgba32f, offset: 0 }.pack()?,
        ]),
        64,
    );
    // Varying buffers: the general one, the position one, then a zeroed
    // record ("Suppress prefetch on Bifrost", pan_cmdstream.c:2895-2898).
    let vary_bufs = d.put(
        "varying buffers",
        &records(&[buffer(vary_general, 16, 16 * n).pack()?, buffer(vary_position, 16, 16 * n).pack()?, [0u8; 16]]),
        64,
    );
    // Varying records (`panfrost_bi_emit_varying_descs`): the vertex
    // program writes gl_Position through record 0 (buffer 1, Snap 4) and
    // v_col through record 1 (buffer 0, RGBA32F); the fragment program reads
    // v_col through its record 0. Offset enable is off on Bifrost
    // (`pan_emit_vary`, pan_cmdstream.c:2636-2647).
    let vs_varyings = d.put(
        "vertex varyings",
        &records(&[
            Attribute {
                buffer_index: 1,
                offset_enable: false,
                format: pixel_format(Format::SNAP_4, RgbComponentOrder::RGBA),
                offset: 0,
            }
            .pack()?,
            Attribute { buffer_index: 0, offset_enable: false, format: rgba32f, offset: 0 }.pack()?,
        ]),
        64,
    );
    let fs_varyings = d.put(
        "fragment varyings",
        &Attribute { buffer_index: 0, offset_enable: false, format: rgba32f, offset: 0 }.pack()?,
        64,
    );

    // The sysval uniform buffers (UBO 1) and the push uniforms
    // (`panfrost_emit_const_buf`): the vertex stage's is the viewport scale
    // and offset (vec4 each), the fragment stage's the blend constants
    // (zero); UBO 0, the program's own uniforms, is empty (a null record).
    let vs_push = tri_shaders::vs_push(WIDTH, HEIGHT);
    let mut vs_sysvals = [0u8; 32];
    vs_sysvals[0..12].copy_from_slice(&vs_push_vec3(&vs_push, 0));
    vs_sysvals[16..28].copy_from_slice(&vs_push_vec3(&vs_push, 1));
    let vs_sysvals = d.put("vertex sysvals", &vs_sysvals, 16);
    let fs_sysvals = d.put("fragment sysvals", &[0u8; 16], 16);
    let ubos = |sysvals: u64, bytes: u32| -> Result<Vec<u8>, PackError> {
        // `panfrost_emit_ubo` (pan_cmdstream.c:1437-1459): entries of 16
        // bytes. A null UBO 0 is all zero (the trace's "ubuf_0 = 0x0").
        let mut v = vec![0u8; 8];
        v.extend_from_slice(&UniformBuffer { entries: bytes / 16, pointer: sysvals }.pack()?);
        Ok(v)
    };
    let vs_ubos = d.put("vertex uniform buffers", &ubos(vs_sysvals, 32)?, 16);
    let fs_ubos = d.put("fragment uniform buffers", &ubos(fs_sysvals, 16)?, 16);
    let vs_push = d.put("vertex push uniforms", &vs_push, 16);
    let fs_push = d.put("fragment push uniforms", &[0u8; 16], 16);
    // "We always need at least 1 sampler for txf to work"
    // (`panfrost_emit_sampler_descriptors`, pan_cmdstream.c:2022-2029, and
    // `panfrost_upload_wa_sampler`, :2013-2020): a default
    // sampler per stage.
    let vs_sampler = d.put("vertex sampler", &Sampler::default().pack()?, 32);
    let fs_sampler = d.put("fragment sampler", &Sampler::default().pack()?, 32);

    // Thread storage: no stack, no workgroup memory (`emit_tls`,
    // pan_cmdstream.c:2960-2972; the G31 reports TLS_ALLOC 0 and neither
    // program spills).
    let tls = d.put("local storage", &LocalStorage::default().pack()?, 64);
    let viewport = d.put("viewport", &viewport(WIDTH, HEIGHT).pack()?, 64);
    let vs_rsd = d.put("vertex renderer state", &vertex_rsd(a.code).pack()?, 64);
    let mut fs_state = fragment_rsd(a.code).pack()?.to_vec();
    fs_state.extend_from_slice(&blend().pack()?);
    let fs_rsd = d.put("fragment renderer state", &fs_state, 64);

    // The tiler heap and context (frame.rs).
    let heap_desc = d.put("tiler heap", &tiler_heap(a.heap).pack()?, 64);
    let max_levels = (a.tiler_features >> 8) & 0xf;
    let tiler_ctx = d.put("tiler context", &tiler_context(WIDTH, HEIGHT, max_levels, a.heap, heap_desc).pack()?, 64);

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
    // the varying program runs (secondary shader), task split 6.
    let primitive = Primitive {
        draw_mode: DrawMode::TRIANGLES,
        first_provoking_vertex: false,
        low_depth_cull: true,
        high_depth_cull: true,
        secondary_shader: true,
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
    d.write(job + IndexedVertexJob::INVOCATION_OFFSET as u64, &invocation.pack()?);
    d.write(job + IndexedVertexJob::PRIMITIVE_OFFSET as u64, &primitive.pack()?);
    d.write(job + IndexedVertexJob::PRIMITIVE_SIZE_OFFSET as u64, &prim_size.pack()?);
    d.write(job + IndexedVertexJob::TILER_OFFSET as u64, &TilerPointer { address: tiler_ctx }.pack()?);
    d.write(job + IndexedVertexJob::FRAGMENT_DRAW_OFFSET as u64, &fragment_draw.pack()?);
    d.write(job + IndexedVertexJob::VERTEX_DRAW_OFFSET as u64, &vertex_draw.pack()?);
    let mut vtc = Chain::default();
    vtc.add_job(&mut d, job, JobType::INDEXED_VERTEX, false, 0)?;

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
    let (fbd_bytes, tag) = framebuffer(&fb)?;
    let fbd = d.put("framebuffer", &fbd_bytes, 64);
    let frag = fragment_job(&mut d, WIDTH, HEIGHT, fbd | tag)?;
    Ok(Frame { desc: d, code, idvs_job: vtc.first_job, fragment_job: frag })
}

/// One vec3 of the vertex sysval block from the push words: the scale
/// (`which` 0) or the offset (1) of x, y, z, which the push block holds as
/// pairs (scale x, offset x), (scale y, offset y), (scale z, offset z), so
/// component c is word `2 * c + which`. Mesa's block holds the same two
/// vec3s, each padded to 16 bytes (the trace's UBO 1).
fn vs_push_vec3(push: &[u8; 24], which: usize) -> [u8; 12] {
    let mut v = [0u8; 12];
    for c in 0..3 {
        let w = 2 * c + which;
        v[4 * c..4 * c + 4].copy_from_slice(&push[4 * w..4 * w + 4]);
    }
    v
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
    /// Inside: the interpolated vertex colours (w = 1, so linear
    /// barycentrics), 0..=255 per channel.
    Covered([f64; 4]),
    /// Within [`EDGE_BAND`] of an edge: either of the two.
    Either([f64; 4]),
}

/// The expected picture at pixel (x, y), its centre at (x + 0.5, y + 0.5).
pub fn expected(x: u32, y: u32) -> Expect {
    let v = window_vertices();
    let p = [f64::from(x) + 0.5, f64::from(y) + 0.5];
    let area = edge(v[0], v[1], v[2]);
    let l = [edge(v[1], v[2], p) / area, edge(v[2], v[0], p) / area, edge(v[0], v[1], p) / area];
    let mut c = [0.0; 4];
    for (i, ch) in c.iter_mut().enumerate() {
        *ch = 255.0 * (0..3).map(|k| l[k] * f64::from(COLOURS[k][i])).sum::<f64>();
    }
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
/// picture: a covered pixel has alpha 255 and each colour channel within
/// [`TOLERANCE`]; an outside pixel is exactly [`CLEAR`]; a pixel in the
/// edge band either.
pub fn check(rgba: &[u8]) -> Verdict {
    let mut v = Verdict::default();
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let o = (y * ROW_STRIDE + 4 * x) as usize;
            let got: [u8; 4] = rgba[o..o + 4].try_into().expect("four bytes");
            let want = expected(x, y);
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
                if matches!(expected(x, y), Expect::Either(_)) {
                    either += 1;
                }
            }
        }
        // 19 for these vertices: on a 1/8 grid, the edges meet some
        // centres exactly (the tie-break rule decides those).
        assert!(either <= 24, "{either} pixels in the edge band");
    }

    #[test]
    fn the_expected_picture_checks_itself() {
        let mut img = vec![0u8; COLOR_BYTES];
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let o = (y * ROW_STRIDE + 4 * x) as usize;
                let px = match expected(x, y) {
                    Expect::Clear | Expect::Either(_) => CLEAR,
                    Expect::Covered(c) => c.map(|v| v.round() as u8),
                };
                img[o..o + 4].copy_from_slice(&px);
            }
        }
        let v = check(&img);
        assert!(v.pass(), "{v:?}");
        assert!(v.covered > 1000 && v.covered < 3000, "{}", v.covered);
        // A blank (cleared) target fails, with every covered pixel listed.
        let blank: Vec<u8> = CLEAR.iter().copied().cycle().take(COLOR_BYTES).collect();
        let b = check(&blank);
        assert!(!b.pass());
        assert_eq!(b.mismatches.len() as u32, v.covered_sure);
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
        let f = build(&host()).unwrap();
        assert!(f.desc.bytes.len() <= DESC_BYTES);
        assert_eq!(f.idvs_job % 64, 0);
        assert_eq!(f.fragment_job % 64, 0);
    }
}

#[cfg(test)]
#[path = "tri_mesa_tests.rs"]
mod mesa_tests;
