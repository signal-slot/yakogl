// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A fragment shader's flat varying in the Mali stage info and in the
//! draw (plan #494 item flat-vary-a, issue #11251).
//!
//! Mesa 26.2.1's Bifrost compiler sets `info.bifrost.uses_flat_shading`
//! when it emits a flat varying load (`bi_emit_load_vary`,
//! bifrost_compile.c:745-747), and panfrost then allows no rotating
//! primitives for the draw (`allow_rotating_primitives`,
//! pan_cmdstream.h:311-317: lines, or a flat-shaded fragment shader), so a
//! flat value is the provoking vertex's. Here the record carries the fact
//! (`MaliShader::uses_flat_shading`), `StageMeta` and `ShaderMeta` pass it
//! on, and the frame clears the draw's "Allow rotating primitives" (bit 15
//! of the primitive flags, r56) for it.
//!
//! - A program without a flat varying compiles on the shader NIR path with
//!   the flag clear, and its triangle draw allows rotating primitives.
//! - A program with one (dEQP-GLES2 basic_shader.61, whose uniform-only
//!   varying Mesa's link makes flat) compiles on the path with the flag set
//!   (plan #494 item flat-vary-b; its words are pinned to Mesa's in
//!   tests/mali_snir_m4forms.rs).
//! - The same record with the flag set draws with rotating primitives off,
//!   and nothing else in the stream moves.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_flat_shading_info
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir

#![cfg(all(feature = "host-test", feature = "gpu-mali", feature = "shaderc-online", mali_snir))]

use yakogl::mali::arena::Arena;
use yakogl::mali::cs::{Instr, Stream};
use yakogl::mali::frame::*;
use yakogl::mali::genxml::v10::*;
use yakogl::mali::program::StageMeta;
use yakogl::shaderc::online::mali::snir::{product, PassError};
use yakogl::shaderc::online::mali::MaliShader;

const DESC: u64 = 0x1000_0000;
const CODE: u64 = 0x2000_0000;
const SPDS: u64 = 0x3000_0000;
const CTX: u64 = 0x4000_0000;
const TARGET: u64 = 0x6000_0000;
const VERTICES: u64 = 0x7000_0000;

const VS_SYSVALS: [Sysval; 2] = [Sysval::ViewportScale, Sysval::ViewportOffset];
const VS_PUSH: [PushWord; 4] = [
    PushWord::Sysval { sysval: 0, component: 0 },
    PushWord::Sysval { sysval: 1, component: 0 },
    PushWord::Sysval { sysval: 0, component: 1 },
    PushWord::Sysval { sysval: 1, component: 1 },
];

/// A smooth varying of an attribute: nothing is loaded flat.
const SMOOTH_VS: &str = "attribute vec4 p;\nattribute vec4 c;\nvarying mediump vec4 v;\n\
                         void main() {\n    gl_Position = p;\n    v = c;\n}\n";
const SMOOTH_FS: &str = "precision mediump float;\nvarying mediump vec4 v;\nvoid main() { gl_FragColor = v; }\n";

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// The fragment record of the path's program of `vs` and `fs`, or its
/// refusal's text.
fn fragment_record(vs: &str, fs: &str) -> Result<MaliShader<'static>, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 64 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
    match product::compile_program(src, &a) {
        /* the record's arrays live in the dropped scratch; the frame
         * here draws placeholder binaries that read and write no
         * varying, so the record keeps none (the flag does not depend on
         * them) */
        Ok(p) => Ok(MaliShader {
            fau: &[],
            attributes: &[],
            varyings: &[],
            moved: &[],
            ubo: &[],
            samplers: &[],
            ..p.fs.info
        }),
        Err(PassError::Refused { pass, shape }) => Err(format!("{pass}: {shape}")),
        Err(PassError::Mali(e)) => Err(format!("{e:?}")),
    }
}

fn vs_meta() -> ShaderMeta<'static> {
    ShaderMeta {
        stage: ShaderStage::VERTEX,
        register_allocation: ShaderRegisterAllocation::_32_PER_THREAD,
        preload: 0x3800,
        secondary: None,
        info: StageInfo {
            sysvals: &VS_SYSVALS,
            push: &VS_PUSH,
            ubo: &[],
            varyings: 0,
            varying_bytes: 0,
            no_psiz_offset: None,
            colour_outputs: 0,
            samples_texture: false,
            requires_helper_threads: false,
            can_discard: false,
            uses_flat_shading: false,
            writes_depth: false,
            writes_stencil: false,
            writes_coverage: false,
            writes_global: false,
        },
    }
}

/// The command stream of one draw of `primitive` whose fragment shader is
/// `fs` (its meta through `StageMeta`, as the back end makes it).
fn draw_words(fs: &MaliShader<'_>, primitive: Topology) -> Vec<u64> {
    let stage = StageMeta::of(fs).expect("a fragment record");
    let (mut desc_m, mut code_m, mut spd_m, mut ctx_m) =
        (vec![0u8; 0x2000], vec![0u8; 0x400], vec![0u8; 0x100], vec![0u8; 0x400]);
    let mut words = vec![0u64; 128];
    let mut code = Arena::new("code", CODE, &mut code_m).expect("arena");
    let mut spds = Arena::new("spds", SPDS, &mut spd_m).expect("arena");
    let bin = [0x11u8; 56];
    let vs = upload_program(&mut code, &mut spds, &bin, vs_meta()).expect("vs");
    let fs = upload_program(&mut code, &mut spds, &bin, stage.meta()).expect("fs");
    let mut c = Arena::new("ctx", CTX, &mut ctx_m).expect("arena");
    let ctx = build_context(&mut c, 0x8000_0000, 2 << 20, 0x9000_0000, 8, TileBudget::G610).expect("context");
    let attributes = [VertexAttribute {
        buffer: VertexBuffer { gpu: VERTICES, size: 1 << 16 },
        offset: 0,
        stride: 8,
        components: 2,
        component: Default::default(),
        instance_divisor: 0,
    }];
    let t = Target { gpu: TARGET, width: 64, height: 64, row_stride: 256, format: TargetFormat::Rgba8888, samples: 1 };
    let d = DrawCall {
        zs: DepthStencilState::OFF,
        colour_mask: 0xf,
        front_cw: false,
        cull: Cull::None,
        textures: &[],
        vs_textures: &[],
        occlusion_query: None,
        alpha_to_coverage: false,
        blend_shader: None,
        vs: &vs,
        fs: &fs,
        primitive,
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
    };
    let mut desc = Arena::new("desc", DESC, &mut desc_m).expect("arena");
    let mut cs = Stream::new(&mut words, 92);
    let mut o = begin_frame(&mut desc, &mut cs).expect("begin");
    add_draw(&mut o, &mut desc, &mut cs, &ctx, &t, false, &d).expect("draw");
    let n = cs.words().len();
    words.truncate(n);
    words
}

/// The draw's primitive flags (the `MOVE32 r56` before its `RUN_IDVS`).
fn primitive_flags(words: &[u64]) -> PrimitiveFlags {
    let mut r56 = None;
    for &w in words {
        match Instr::decode(w) {
            Ok(Instr::Move32(m)) if m.destination == 56 => r56 = Some(m.immediate),
            Ok(Instr::RunIdvs(_)) => break,
            _ => {}
        }
    }
    PrimitiveFlags::unpack(&r56.expect("the draw writes r56").to_le_bytes()).expect("unpacks")
}

#[test]
fn a_program_without_a_flat_varying_leaves_the_flag_and_allows_rotating() {
    let _one = serial();
    let fs = fragment_record(SMOOTH_VS, SMOOTH_FS).expect("the path compiles a smooth varying");
    assert!(!fs.uses_flat_shading, "no flat load: the flag is clear");
    assert!(!StageMeta::of(&fs).expect("meta").meta().info.uses_flat_shading, "the meta carries it");
    assert!(primitive_flags(&draw_words(&fs, Topology::Triangles)).allow_rotating_primitives);
    /* lines never rotate, flat or not */
    assert!(!primitive_flags(&draw_words(&fs, Topology::Lines)).allow_rotating_primitives);
}

#[test]
fn a_program_with_a_flat_varying_sets_the_flag() {
    let _one = serial();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let read =
        |ext: &str| std::fs::read_to_string(dir.join(format!("deqp_snir_m4f_bs61.{ext}"))).expect("the reference");
    let fs = fragment_record(&read("vert"), &read("frag")).expect("the path compiles a flat program");
    assert!(fs.uses_flat_shading, "a flat load: the flag is set");
    assert!(StageMeta::of(&fs).expect("meta").meta().info.uses_flat_shading, "the meta carries it");
    assert!(!primitive_flags(&draw_words(&fs, Topology::Triangles)).allow_rotating_primitives);
}

#[test]
fn a_record_with_the_flag_draws_without_rotating_primitives() {
    let _one = serial();
    let smooth = fragment_record(SMOOTH_VS, SMOOTH_FS).expect("the path compiles a smooth varying");
    let flat = MaliShader { uses_flat_shading: true, ..smooth };
    assert!(StageMeta::of(&flat).expect("meta").meta().info.uses_flat_shading, "the meta carries the flag");
    let (a, b) = (draw_words(&smooth, Topology::Triangles), draw_words(&flat, Topology::Triangles));
    let (fa, fb) = (primitive_flags(&a), primitive_flags(&b));
    assert!(fa.allow_rotating_primitives && !fb.allow_rotating_primitives);
    assert_eq!(PrimitiveFlags { allow_rotating_primitives: true, ..fb }, fa, "only bit 15 of r56 moves");
    /* nothing else in the stream: the r56 word alone differs */
    assert_eq!(a.len(), b.len());
    let moved: Vec<usize> = (0..a.len()).filter(|&i| a[i] != b[i]).collect();
    assert_eq!(moved.len(), 1, "one word moves: {moved:?}");
    assert!(matches!(Instr::decode(b[moved[0]]), Ok(Instr::Move32(m)) if m.destination == 56));
    /* a line draw is the same with and without the flag */
    assert_eq!(draw_words(&smooth, Topology::Lines), draw_words(&flat, Topology::Lines));
}
