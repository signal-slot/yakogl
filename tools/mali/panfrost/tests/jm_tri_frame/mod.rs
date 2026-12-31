// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `pf_tri`'s triangle through the library's arch-7 frame builder
//! (src/mali/jm/), from the inputs a GL draw gives it, at the addresses the
//! caller names. tests/jm_tri.rs compares it with `pf_tri`'s own frame;
//! tests/opi_frame_blob.rs generates the Orange Pi Zero 2W probe's frame
//! from it.

#![allow(dead_code)]

use yakogl::mali::arena::{Arena, Pool};
use yakogl::mali::draw::{
    Cull, DepthStencilState, DrawCall, Target, TargetFormat, Topology, VertexAttribute, VertexBuffer, Viewport,
};
use yakogl::mali::jm::draw::add_draw;
use yakogl::mali::jm::frame::{begin_frame, end_frame, Clear, Context, HeapRange, G31_TILE_BUDGET};
use yakogl_mali_panfrost::frame::single_sample_positions;
use yakogl_mali_panfrost::tri::{self, Addrs, COLOURS, HEIGHT, POSITIONS, ROW_STRIDE, WIDTH};

use crate::jm_programs;

/// A block the builder made: its name in `pf_tri`'s layout, address, bytes.
pub type Region = (&'static str, u64, Vec<u8>);

/// The built frame.
pub struct Built {
    /// The descriptor buffer's used bytes; zeros where the varyings go.
    pub desc: Vec<u8>,
    pub regions: Vec<Region>,
    pub tiler_context: Option<u64>,
    /// The chains' heads.
    pub vertex_tiler: u64,
    pub fragment: u64,
}

fn f32_bytes(rows: &[[f32; 4]]) -> Vec<u8> {
    rows.iter().flatten().flat_map(|v| v.to_le_bytes()).collect()
}

/// The frame at `a`. `want` is `pf_tri`'s at the same addresses: the varyings'
/// arena is laid over its range for them.
pub fn build(a: &Addrs, want: &tri::Frame) -> Built {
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
    let mut vary = Pool::new("varyings", hole.gpu, &mut vary_mem).unwrap();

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
    let (vsp, fsp) = jm_programs::pf_tri(a.code);
    let attr = |b: yakogl::mali::arena::Block| VertexAttribute {
        buffer: VertexBuffer { gpu: b.gpu, size: b.len as u32 },
        offset: 0,
        stride: 16,
        components: 4,
        component: Default::default(),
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
    let regions = named
        .into_iter()
        .map(|(name, b)| {
            let b = b.unwrap_or_else(|| panic!("jm made no {name}"));
            let bytes = if matches!(name, "general varyings" | "positions") {
                vary.bytes(b).unwrap()
            } else {
                desc.bytes(b).unwrap()
            };
            (name, b.gpu, bytes.to_vec())
        })
        .collect();
    Built {
        desc: desc.used().to_vec(),
        regions,
        tiler_context: open.tiler_context,
        vertex_tiler: end.kick.vertex_tiler,
        fragment: end.kick.fragment,
    }
}
