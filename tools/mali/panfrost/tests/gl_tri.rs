// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `pf_gl` on the host (src/gl_tri.rs): the GL programs through YakoGL's
//! EGL and GL calls, the back end's arch-7 path (src/mali/backend_jm.rs)
//! and our G31 compile, over a mock OSAL that answers as the Orange Pi Zero
//! 2W's panfrost does (GPU_ID 0x70930000, TILER_FEATURES 0x209, one core,
//! 512 threads, no THREAD_TLS_ALLOC; src/osal.rs) and keeps every buffer
//! and every kick.
//!
//! The frame of `pf_tri`'s scene is then held to the frame jm builds with
//! Mesa 26.2.1's description of `pf_tri`'s programs (Bundle::mesa_tri's
//! binaries, tests/jm_programs.rs's records: what tests/jm_tri.rs holds
//! byte for byte to `pf_tri`'s own frame) and
//! jm_tri's draw, at the addresses the back end used: the descriptor
//! buffer byte for byte, the kick, the program bytes (Mesa's, padded), the
//! vertex data and the sample positions. So the GL path (the compile, its
//! description, the draw's state) adds nothing jm_tri's frame does not
//! have. panthor-gl's default program (the binary's default) is run too:
//! drawn with no refusal and nothing lost, one kick.
//!
//! `cargo test -p yakogl-mali-panfrost --test gl_tri`

use yakogl::mali::arch::{Arch, Heap, Jm};
use yakogl::mali::arena::{Arena, Pool};
use yakogl::mali::draw::{
    Cull, DepthStencilState, DrawCall, Target, TargetFormat, Topology, VertexAttribute, VertexBuffer, Viewport,
};
use yakogl::mali::jm::frame::G31_TILE_BUDGET;
use yakogl::mali::jm::program::Program;
use yakogl_mali_panfrost::bundle::Bundle;
use yakogl_mali_panfrost::gl_tri::{self, GlScene};
use yakogl_mali_panfrost::mock_g31;
use yakogl_mali_panfrost::tri::{self, COLOURS, HEAP_BYTES, POSITIONS};

mod jm_programs;

use mock_g31::{with, HEAP_GPU, TILER_FEATURES};

fn f32_bytes(rows: &[[f32; 4]]) -> Vec<u8> {
    rows.iter().flatten().flat_map(|v| v.to_le_bytes()).collect()
}

#[test]
fn pf_gl_draws_jm_tri_s_frame_through_gl() {
    mock_g31::install();
    let r = gl_tri::run(GlScene::PfTri).expect("the pf_tri scene runs");
    assert_eq!((r.lost, r.refused), (0, 0), "work lost, draws refused");
    let (bufs, kicks) = with(|m| {
        let bufs: Vec<(u64, Vec<u8>)> = m.bufs.iter().map(|(g, b, _)| (*g, b.to_vec())).collect();
        (bufs, m.kicks.clone())
    });
    assert_eq!(kicks.len(), 1, "one kick");
    /* the back end's buffers in its allocation order (backend_jm.rs
     * `bring_up`): the context, then each slot's desc, data, code, spds
     * and cs; the first frame is slot 0's */
    let [(ctx_gpu, ctx_mem), (desc_gpu, desc_mem), (data_gpu, data_mem), (code_gpu, code_mem), _, (vary_gpu, _)] =
        <[(u64, Vec<u8>); 6]>::try_from(bufs[..6].to_vec()).expect("six buffers");

    /* the replay: jm's frame of jm_tri's draw with Mesa's programs, at the
     * same addresses */
    let mut ctx_copy = vec![0u8; ctx_mem.len()];
    let mut ctx_arena = Arena::new("context", ctx_gpu, &mut ctx_copy).unwrap();
    let ctx = Jm::build_context(
        &mut ctx_arena,
        Heap { gpu: HEAP_GPU, chunk_size: 0, size: HEAP_BYTES },
        0,
        Jm::tiler_max_levels(TILER_FEATURES),
        G31_TILE_BUDGET,
    )
    .unwrap();
    assert_eq!(ctx_arena.used(), &ctx_mem[..ctx_arena.used().len()], "the context: the sample positions");
    let mut desc_copy = vec![0u8; desc_mem.len()];
    let mut desc = Arena::new("desc", desc_gpu, &mut desc_copy).unwrap();
    let mut code_copy = vec![0u8; code_mem.len()];
    let mut code = Arena::new("code", code_gpu, &mut code_copy).unwrap();
    let mut spds_copy = vec![0u8; 4096];
    let mut spds = Arena::new("spds", 0, &mut spds_copy).unwrap();
    let mut vary_copy = vec![0u8; 8 * 48 * 1024];
    let mut vary = Pool::new("varyings", vary_gpu, &mut vary_copy).unwrap();
    let target = Target {
        gpu: 0,
        width: tri::WIDTH,
        height: tri::HEIGHT,
        row_stride: tri::ROW_STRIDE,
        format: TargetFormat::Rgba8888,
        samples: 1,
    };
    /* the target: the FBO's texture, the buffer that holds the fill
     * pattern glTexImage2D wrote (the mock's GPU writes nothing) */
    let tex = bufs.iter().find(|(_, m)| m.len() >= 4 * 64 * 64 && m[..4] == gl_tri::FILL).expect("the texture");
    let target = Target { gpu: tex.0, ..target };
    let clear = tri::CLEAR.map(|c| f32::from(c) / 255.0);
    let mut open = Jm::begin_frame_slots(&mut desc, &mut vary, &target, Some(clear), &[], 0).unwrap();
    let mesa = Bundle::mesa_tri();
    let (vi, fi) = jm_programs::pf_tri(0);
    let (vi, fi) = (vi.info, fi.info);
    let vsp: Program = Jm::upload_program_cached(&mut open, &mut code, &mut spds, &mesa.vs.stage.code, vi).unwrap();
    let fsp: Program = Jm::upload_program_cached(&mut open, &mut code, &mut spds, &mesa.fs.stage.code, fi).unwrap();
    let attr = |gpu: u64| VertexAttribute {
        buffer: VertexBuffer { gpu, size: 48 },
        offset: 0,
        stride: 16,
        components: 4,
        component: Default::default(),
        instance_divisor: 0,
    };
    let attributes = [attr(data_gpu), attr(data_gpu + 48)];
    let w = tri::WIDTH as i32;
    let h = tri::HEIGHT as i32;
    let d = DrawCall {
        vs: &vsp,
        fs: &fsp,
        primitive: Topology::Triangles,
        first_vertex: 0,
        vertex_count: 3,
        instance_count: 1,
        indices: None,
        attributes: &attributes,
        viewport: Viewport { x: 0, y: 0, width: w, height: h, near: 0.0, far: 1.0 },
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
    Jm::add_draw(&mut open, &mut desc, &mut vary, &ctx, &target, false, &d, None).unwrap();
    let end = Jm::end_frame(&mut open, &mut desc, &mut vary, &ctx, &target, clear, None).unwrap();

    /* the descriptor buffer, byte for byte, and the kick */
    let n = desc.used().len();
    eprintln!(
        "gl_tri: descriptors {n:#x} bytes, programs {:#x} bytes, kick {:#x}/{:#x}",
        code.used().len(),
        end.kick.vertex_tiler,
        end.kick.fragment
    );
    assert!(n > 0 && end.kick.vertex_tiler != 0 && end.kick.fragment != 0, "a frame to compare");
    assert_eq!(&desc_mem[..n], desc.used(), "the descriptor buffer");
    assert!(desc_mem[n..].iter().all(|&b| b == 0), "nothing past the replay's descriptors");
    assert_eq!((kicks[0].vertex_tiler, kicks[0].fragment), (end.kick.vertex_tiler, end.kick.fragment), "the kick");
    /* the programs: ours where Mesa's are, Mesa's bytes and then zeros */
    let mesa_code = code.used().to_vec();
    assert!(code_mem.len() >= mesa_code.len());
    for (k, (&ours, &theirs)) in code_mem.iter().zip(&mesa_code).enumerate() {
        assert_eq!(ours, theirs, "program byte {k:#x}");
    }
    /* the vertex data the attribute buffers name */
    assert_eq!(&data_mem[..48], f32_bytes(&POSITIONS).as_slice(), "pos");
    assert_eq!(&data_mem[48..96], f32_bytes(&COLOURS).as_slice(), "col");

    /* panthor-gl's default program: drawn, nothing lost or refused */
    let r = gl_tri::run(GlScene::Red).expect("the red scene runs");
    assert_eq!((r.lost, r.refused), (0, 0), "red: work lost, draws refused");
    assert_eq!(with(|m| m.kicks.len()), 2, "red: one more kick");
}

/// A binary the frame holds under a program's name is found without a look at
/// its bytes; another program's same bytes share the block; what a refused
/// draw uploaded is forgotten under its name too.
#[test]
fn a_program_is_found_by_its_name() {
    use yakogl::mali::arch::JmBinary;
    let name = |n: u32, vertex| JmBinary { serial: core::num::NonZeroU32::new(n).unwrap(), vertex };
    let (mut desc_mem, mut code_mem, mut vary_mem) = (vec![0u8; 4096], vec![0u8; 4096], vec![0u8; 4096]);
    let mut desc = Arena::new("desc", 0x1_0000, &mut desc_mem).unwrap();
    let mut code = Arena::new("code", 0x2_0000, &mut code_mem).unwrap();
    let mut vary = Pool::new("varyings", 0x3_0000, &mut vary_mem).unwrap();
    let target =
        Target { gpu: 0x4_0000, width: 16, height: 16, row_stride: 64, format: TargetFormat::Rgba8888, samples: 1 };
    let mut open = Jm::begin_frame_slots(&mut desc, &mut vary, &target, Some([0.0; 4]), &[], 0).unwrap();
    let info = jm_programs::pf_tri(0).0.info;
    let up =
        |open: &mut _, code: &mut Arena, n, bytes: &[u8]| Jm::upload_named(open, code, n, bytes, info).unwrap().binary;
    let a = up(&mut open, &mut code, name(1, true), &[1; 40]);
    let top = code.top();
    /* the name decides, so the bytes given here are not looked at */
    assert_eq!(up(&mut open, &mut code, name(1, true), &[2; 40]), a);
    assert_eq!(up(&mut open, &mut code, name(2, true), &[1; 40]), a, "the same bytes");
    assert_eq!((code.top(), open.programs.hits), (top, 2));
    let b = up(&mut open, &mut code, name(1, false), &[3; 40]);
    assert_ne!(b, a, "the other stage");
    /* the draw is refused: its binary goes, the ones before it stay */
    code.rewind(top);
    open.programs.forget_from(top);
    assert_eq!(up(&mut open, &mut code, name(1, true), &[2; 40]), a);
    assert_eq!(up(&mut open, &mut code, name(1, false), &[4; 40]), b, "uploaded again, in the same place");
    assert_eq!(code.used()[top..top + 40], [4; 40]);
}
