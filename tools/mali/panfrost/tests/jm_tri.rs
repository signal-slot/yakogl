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

use yakogl::mali::arena::{Arena, Pool};
use yakogl::mali::draw::{
    Cull, DepthStencilState, DrawCall, Target, TargetFormat, Topology, VertexAttribute, VertexBuffer, Viewport,
};
use yakogl::mali::jm::draw::add_draw;
use yakogl::mali::jm::frame::{begin_frame, end_frame, Clear, Context, HeapRange, G31_TILE_BUDGET};
use yakogl_mali_panfrost::bundle::Bundle;
use yakogl_mali_panfrost::frame::single_sample_positions;
use yakogl_mali_panfrost::tri::{self, Addrs, COLOURS, HEAP_BYTES, HEIGHT, POSITIONS, ROW_STRIDE, WIDTH};

mod jm_programs;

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

fn f32_bytes(rows: &[[f32; 4]]) -> Vec<u8> {
    rows.iter().flatten().flat_map(|v| v.to_le_bytes()).collect()
}

#[test]
fn jm_builds_pf_tri_s_frame() {
    let a = addrs();
    let want = tri::build(&a, &Bundle::mesa_tri()).unwrap();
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
