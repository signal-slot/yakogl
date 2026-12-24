// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The arch-7 frame builder (src/mali/jm/) against `pf_tri`'s hand-built
//! frame (src/tri.rs, src/frame.rs), byte for byte: jm builds the same
//! triangle from the inputs a GL draw gives every arch's builder
//! (src/mali/draw.rs: the GL state, the vertex buffers, the target) and the
//! two programs' records as Mesa 26.2.1's Bifrost compiler describes the
//! committed shaders (src/tri_shaders.rs), at the same addresses.
//!
//! One placement differs, and the test states it: Mesa puts the varying
//! buffers in a GPU-only pool (`invisible_pool`,
//! src/gallium/drivers/panfrost/pan_cmdstream.c:2556-2570), and jm takes
//! them from a second arena for it, where `pf_tri` has them in its
//! descriptor buffer. The test lays that arena over `pf_tri`'s range for
//! them, so every address, and so every pointer, is the same; jm's
//! descriptor buffer holds zeros there, as `pf_tri`'s does (the GPU writes
//! the varyings).
//!
//! `cargo test -p yakogl-mali-panfrost --test jm_tri`

use yakogl::mali::arena::Arena;
use yakogl::mali::draw::{
    Cull, DepthStencilState, DrawCall, PushWord, StageInfo, Sysval, Target, TargetFormat, Topology, VertexAttribute,
    VertexBuffer, Viewport,
};
use yakogl::mali::genxml::v7::{Format, RegisterFileFormat, RgbComponentOrder};
use yakogl::mali::jm::draw::add_draw;
use yakogl::mali::jm::frame::{begin_frame, end_frame, Clear, Context, HeapRange, G31_TILE_BUDGET};
use yakogl::mali::jm::program::{
    MessagePreload, Program, ProgramInfo, Secondary, Stage, Varying, VaryingSlot, MAX_BLEND_TYPES,
};
use yakogl_mali_panfrost::frame::single_sample_positions;
use yakogl_mali_panfrost::tri::{self, Addrs, COLOURS, HEAP_BYTES, HEIGHT, POSITIONS, ROW_STRIDE, WIDTH};
use yakogl_mali_panfrost::tri_shaders;

/// `pf_tri`'s host addresses (src/tri.rs tests).
fn addrs() -> Addrs {
    Addrs {
        desc: 0xf7fe_0000,
        code: 0xf7ff_c000,
        color: 0xf7ff_0000,
        heap: yakogl_mali_panfrost::frame::HeapRange { base: 0xf800_0000, size: HEAP_BYTES },
        tiler_features: 0x209,
    }
}

const RGBA32F: u32 = Format::RGBA32F.0 << 12 | RgbComponentOrder::RGBA.0;

/// The vertex program's push words: the viewport scale and offset as
/// (scale x, offset x), (scale y, offset y), (scale z, offset z)
/// (tri_shaders.rs `vs_push`), slots 0 and 1 of its sysval block.
const VS_PUSH: [PushWord; 6] = [
    PushWord::Sysval { sysval: 0, component: 0 },
    PushWord::Sysval { sysval: 1, component: 0 },
    PushWord::Sysval { sysval: 0, component: 1 },
    PushWord::Sysval { sysval: 1, component: 1 },
    PushWord::Sysval { sysval: 0, component: 2 },
    PushWord::Sysval { sysval: 1, component: 2 },
];
const VS_SYSVALS: [Sysval; 2] = [Sysval::ViewportScale, Sysval::ViewportOffset];
/// The fragment program's: the blend constants, its first sysval slot.
const FS_PUSH: [PushWord; 4] = [
    PushWord::Sysval { sysval: 0, component: 0 },
    PushWord::Sysval { sysval: 0, component: 1 },
    PushWord::Sysval { sysval: 0, component: 2 },
    PushWord::Sysval { sysval: 0, component: 3 },
];
const FS_SYSVALS: [Sysval; 1] = [Sysval::BlendConstants];
/// v_col, location 0 of both stages, and gl_Position.
const VS_VARYINGS: [Varying; 2] = [
    Varying { slot: VaryingSlot::Position, format: 0, offset: 0 },
    Varying { slot: VaryingSlot::Generic(0), format: RGBA32F, offset: 0 },
];
const FS_VARYINGS: [Varying; 1] = [Varying { slot: VaryingSlot::Generic(0), format: RGBA32F, offset: 0 }];

fn stage_info<'a>(sysvals: &'a [Sysval], push: &'a [PushWord], varyings: u32, colour_outputs: u32) -> StageInfo<'a> {
    StageInfo {
        sysvals,
        push,
        ubo: &[],
        varyings,
        varying_bytes: if colour_outputs == 0 { 16 } else { 0 },
        no_psiz_offset: None,
        colour_outputs,
        samples_texture: false,
        requires_helper_threads: false,
        can_discard: false,
        uses_flat_shading: false,
        writes_depth: false,
        writes_stencil: false,
        writes_coverage: false,
        writes_global: false,
    }
}

/// The two programs as Mesa's compiler describes them (the trace's shader
/// info, as src/tri.rs `vertex_rsd` and `fragment_rsd` transcribe it):
/// both use at most 32 registers; the vertex shader is an IDVS pair whose
/// position program preloads the position result address and the vertex
/// and instance ids, its varying program the ids; the fragment shader
/// preloads v_col with an LD_VAR message (F16, four components) and waits
/// on dependency slot 6; its output is mediump (F16 registers).
fn programs(code: u64) -> (Program<'static>, Program<'static>) {
    let vs = ProgramInfo {
        stage: Stage::Vertex,
        info: stage_info(&VS_SYSVALS, &VS_PUSH, 2, 0),
        work_reg_count: 32,
        preload: 1 << 58 | 1 << 59 | 1 << 61 | 1 << 62,
        attribute_count: 2,
        varyings: &VS_VARYINGS,
        ubo_count: 2,
        texture_count: 0,
        sampler_count: 0,
        idvs: true,
        secondary: Some(Secondary {
            offset: tri_shaders::VS_VARYING_OFFSET as u32,
            work_reg_count: 32,
            preload: 1 << 61 | 1 << 62,
        }),
        messages: [MessagePreload::default(); 2],
        wait_6: false,
        wait_7: false,
        blend_types: [RegisterFileFormat::F32; MAX_BLEND_TYPES],
        can_fpk: false,
        early_fragment_tests: false,
        tls_size: 0,
    };
    let mut fs = ProgramInfo {
        stage: Stage::Fragment,
        info: stage_info(&FS_SYSVALS, &FS_PUSH, 1, 1),
        work_reg_count: 32,
        preload: 0,
        attribute_count: 0,
        varyings: &FS_VARYINGS,
        secondary: None,
        idvs: false,
        wait_6: true,
        can_fpk: true,
        ..vs
    };
    fs.messages[0] =
        MessagePreload { enabled: true, fp16: true, varying_index: 0, num_components: 4, ..MessagePreload::default() };
    fs.blend_types[0] = RegisterFileFormat::F16;
    (Program { binary: code, info: vs }, Program { binary: code + tri_shaders::FS_OFFSET, info: fs })
}

fn f32_bytes(rows: &[[f32; 4]]) -> Vec<u8> {
    rows.iter().flatten().flat_map(|v| v.to_le_bytes()).collect()
}

#[test]
fn jm_builds_pf_tri_s_frame() {
    let a = addrs();
    let want = tri::build(&a, &yakogl_mali_panfrost::bundle::Bundle::mesa_tri()).unwrap();
    let region = |name: &str| want.desc.region(name).unwrap_or_else(|| panic!("pf_tri has no region {name}"));

    let mut desc_mem = vec![0u8; tri::DESC_BYTES];
    let mut desc = Arena::new("desc", a.desc, &mut desc_mem).unwrap();
    /* the vertex data, as pf_tri places it */
    let pos = desc.upload(&f32_bytes(&POSITIONS), 64).unwrap();
    let col = desc.upload(&f32_bytes(&COLOURS), 64).unwrap();
    /* the varyings' range (the GPU-only arena below), then the device's
     * sample positions */
    let (vary_at, _) = region("general varyings");
    let (pos_at, pos_bytes) = region("positions");
    let vary_len = (pos_at - vary_at) as usize + pos_bytes.len();
    let hole = desc.alloc(vary_len.next_multiple_of(64), 64).unwrap();
    assert_eq!(hole.gpu, vary_at);
    let samples = desc.upload(&single_sample_positions(), 64).unwrap();
    assert_eq!(samples.gpu, region("sample positions").0);
    let mut vary_mem = vec![0u8; hole.len];
    let mut vary = Arena::new("varyings", hole.gpu, &mut vary_mem).unwrap();

    let ctx = Context {
        heap: HeapRange { base: a.heap.base, size: a.heap.size },
        sample_positions: samples.gpu,
        tiler_max_levels: (a.tiler_features >> 8) & 0xf,
        tile_budget: G31_TILE_BUDGET,
    };
    let target = Target {
        gpu: a.color,
        width: WIDTH,
        height: HEIGHT,
        row_stride: ROW_STRIDE,
        format: TargetFormat::Rgba8888,
        samples: 1,
    };
    let clear = Clear { colour: Some(tri::CLEAR.map(|c| f32::from(c) / 255.0)) };
    let mut open = begin_frame(target, None, clear).unwrap();
    let (vsp, fsp) = programs(a.code);
    let attr = |b: yakogl::mali::arena::Block| VertexAttribute {
        buffer: VertexBuffer { gpu: b.gpu, size: b.len as u32 },
        offset: 0,
        stride: 16,
        components: 4,
        instance_divisor: 0,
    };
    let attributes = [attr(pos), attr(col)];
    let d = DrawCall {
        vs: &vsp,
        fs: &fsp,
        primitive: Topology::Triangles,
        first_vertex: 0,
        vertex_count: 3,
        instance_count: 1,
        indices: None,
        attributes: &attributes,
        viewport: Viewport { x: 0, y: 0, width: WIDTH as i32, height: HEIGHT as i32, near: 0.0, far: 1.0 },
        scissor: None,
        line_width: 1.0,
        flip_y: false,
        blend_color: [0.0; 4],
        blend: None,
        blend_shader: None,
        polygon_offset: None,
        sample_mask: 0xff,
        vs_uniforms: &[],
        fs_uniforms: &[],
        zs: DepthStencilState::OFF,
        colour_mask: 0xf,
        front_cw: false,
        cull: Cull::None,
        textures: &[],
        vs_textures: &[],
        occlusion_query: None,
        alpha_to_coverage: false,
    };
    let blocks = add_draw(&mut desc, &mut vary, &ctx, &mut open, &d, None).unwrap().expect("the triangle is drawn");
    let end = end_frame(&mut desc, &ctx, &mut open, None).unwrap();

    /* each of pf_tri's regions, by name: the same address and bytes */
    let named = [
        ("general varyings", blocks.general_varyings),
        ("positions", blocks.positions),
        ("attribute buffers", blocks.attribute_buffers),
        ("attributes", blocks.attributes),
        ("varying buffers", blocks.varying_buffers),
        ("vertex varyings", blocks.vertex_varyings),
        ("fragment varyings", blocks.fragment_varyings),
        ("vertex sysvals", blocks.vertex_sysvals),
        ("fragment sysvals", blocks.fragment_sysvals),
        ("vertex uniform buffers", blocks.vertex_uniform_buffers),
        ("fragment uniform buffers", blocks.fragment_uniform_buffers),
        ("vertex push uniforms", blocks.vertex_push_uniforms),
        ("fragment push uniforms", blocks.fragment_push_uniforms),
        ("vertex sampler", blocks.vertex_sampler),
        ("fragment sampler", blocks.fragment_sampler),
        ("local storage", open.local_storage),
        ("viewport", blocks.viewport),
        ("vertex renderer state", blocks.vertex_renderer_state),
        ("fragment renderer state", blocks.fragment_renderer_state),
        ("idvs job", blocks.tiler_job),
        ("framebuffer", Some(end.framebuffer)),
        ("fragment job", Some(end.fragment_job)),
    ];
    for (name, b) in named {
        let b = b.unwrap_or_else(|| panic!("jm made no {name}"));
        let (gpu, bytes) = region(name);
        assert_eq!(b.gpu, gpu, "{name}: address");
        let mine = if matches!(name, "general varyings" | "positions") {
            vary.bytes(b).unwrap()
        } else {
            desc.bytes(b).unwrap()
        };
        assert_eq!(mine, bytes, "{name}: bytes");
    }
    assert_eq!(open.tiler_context, Some(region("tiler context").0));
    /* the whole buffer: nothing else written, nothing placed elsewhere */
    assert_eq!(desc.used(), &want.desc.bytes[..], "the descriptor buffer");
    assert_eq!(end.kick.vertex_tiler, want.idvs_job);
    assert_eq!(end.kick.fragment, want.fragment_job);
}
