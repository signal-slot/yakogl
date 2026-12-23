// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali shader NIR path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md) selects a texture look-up in a vertex
//! shader. The selection refused it ("a texture look-up in a vertex
//! shader"), and a vertex cube look-up's coordinate intrinsics
//! (`cubeface_pan`, `cube_ssel_pan`, `cube_tsel_pan`) as "an intrinsic other
//! than the vertex ones of step 1"; 74c57b0ff lifted both refusals.
//! Mesa's `bi_emit_tex_valhall` (bifrost_compile.c:3488-3574) and the cube intrinsics (:2109-2137) take
//! any stage: the look-up is the fragment one, `nir_lower_tex`'s
//! `lower_invalid_implicit_lod` having made its implicit level the zero
//! one, and its texture and sampler descriptors are the vertex stage's own
//! tables (`VsRecord::textures`, `samplers`, `cube_textures`).
//!
//! Each program here is a dEQP-GLES2 program (gles2-triage O10, C-VS-TEX
//! of plan #494) that stopped there and is now Mesa 26.2.1's words and
//! facts on the path (the FAU words are the product's record's, made after
//! the path). `deqp_snir_vstex_<name>` is the program of
//! uniform_api.<case>:
//!
//! | name | case (the program's first; its other cases share it) |
//! |---|---|
//! | rnd0, rnd33, rnd55, rnd96 | random.0, .33, .55, .96 |
//! | iq_ais | info_query.array_in_struct.sampler2D_samplerCube_both (also value.assigned.basic_array_assign_{full,partial}.array_in_struct and value.assigned.by_{pointer,value}.{get_uniform,render}.array_in_struct) |
//! | iq_bs, iq_nsa, iq_sia | info_query.{basic_struct,nested_structs_arrays,struct_in_array}.sampler2D_samplerCube_both (also value.assigned.by_{pointer,value}.{get_uniform,render}.<same>) |
//! | init_ais, init_bs, init_nsa, init_sia | value.initial.get_uniform.{array_in_struct,basic_struct,nested_structs_arrays,struct_in_array}.sampler2D_samplerCube_both |
//!
//! The references (tools/mali/testdata/, Mesa 26.2.1's G610 drm-shim) were
//! drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> tools/mali/testdata/deqp_snir_vstex_<name> --instrument shim --zero-uniforms`
//! (gl_ref.py sets no sampler member) from the sources of the program set
//! of tools/cts/deqp-es2-programs.sh. The path is reached here through
//! `snir::product::compile_program`.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_vs_tex
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs with a vertex look-up, Mesa's words on the path.
const PROGRAMS: &[&str] = &[
    "deqp_snir_vstex_rnd0",
    "deqp_snir_vstex_rnd33",
    "deqp_snir_vstex_rnd55",
    "deqp_snir_vstex_rnd96",
    "deqp_snir_vstex_iq_ais",
    "deqp_snir_vstex_iq_bs",
    "deqp_snir_vstex_iq_nsa",
    "deqp_snir_vstex_iq_sia",
    "deqp_snir_vstex_init_ais",
    "deqp_snir_vstex_init_bs",
    "deqp_snir_vstex_init_nsa",
    "deqp_snir_vstex_init_sia",
];

/// The texts of the two refusals this file is about.
const SITES: &[&str] = &["a texture look-up in a vertex shader", "an intrinsic other than the vertex ones of step 1"];

/// The path's program of `vs` and `fs`, or its refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 16 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
    let p = match product::compile_program(src, &a) {
        Ok(p) => p,
        Err(PassError::Refused { pass, shape }) => return Err(format!("{pass}: {shape}")),
        Err(PassError::Mali(e)) => return Err(format!("{e:?}")),
    };
    /* the uniform rows are the record's, like the FAU words: none here */
    let stage = |c: &yakogl::shaderc::online::mali::StageCode<'_>| mali_ref::Stage {
        code: c.code.to_vec(),
        work_reg_count: c.info.work_reg_count,
        preload: c.info.preload,
        secondary: c.info.secondary.map(|s| (s.offset, s.preload, s.work_reg_count)),
        no_psiz: c.info.no_psiz_offset,
        fau: c.info.fau.to_vec(),
        uniforms: Vec::new(),
    };
    Ok(mali_ref::Pair { vs: stage(&p.vs), fs: stage(&p.fs) })
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

#[test]
fn each_program_with_a_vertex_look_up_is_mesa_s_words_on_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in PROGRAMS {
        let r = mali_ref::Reference::load(name);
        match program(&r.vs, &r.fs) {
            Ok(pair) => {
                /* the FAU words are the record's (mali::record fills them
                 * from the program's layout after the path), not the
                 * path's: every other difference */
                let d: Vec<String> =
                    mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
                if !d.is_empty() {
                    bad.push(format!("{name}:\n  {}", d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{name}: refused: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The vertex stage publishes its own look-ups' descriptors: a first
/// sampler, and the structure's cube at index 1 (iq_bs, both read in both
/// stages), each stage its own list.
#[test]
fn the_vertex_stage_publishes_its_samplers() {
    let _one = serial();
    let r = mali_ref::Reference::load("deqp_snir_vstex_iq_bs");
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 16 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let src = product::Sources { vs: r.vs.as_bytes(), fs: r.fs.as_bytes(), map: None };
    let p = product::compile_program(src, &a).unwrap_or_else(|e| panic!("refused: {e:?}"));
    for (stage, c) in [("vertex", &p.vs), ("fragment", &p.fs)] {
        assert!(c.info.sampler.is_some(), "{stage}: no sampler published");
        assert_eq!(c.info.cube_samplers, 0b10, "{stage}");
    }
}

/// A vertex look-up of each form the selection takes (2D and cube, at the
/// implicit level and at an explicit one, read in the position or in a
/// varying) is built, not refused by either site.
#[test]
fn vertex_look_ups_are_not_refused_by_name() {
    let _one = serial();
    let fs = "precision mediump float;\nvarying mediump vec4 v_c;\nvoid main() { gl_FragColor = v_c; }\n";
    for body in [
        "v_c = texture2D(s, a_position.xy);",
        "v_c = texture2DLod(s, a_position.xy, 1.0);",
        "v_c = textureCube(c, a_position.xyz);",
        "v_c = textureCubeLod(c, a_position.xyz, 0.5) + texture2D(s, a_position.zw);",
        "v_c = a_position; gl_Position += texture2D(s, a_position.xy);",
    ] {
        let vs = format!(
            "attribute highp vec4 a_position;\nuniform highp sampler2D s;\nuniform highp samplerCube c;\n\
             varying mediump vec4 v_c;\nvoid main() {{ gl_Position = a_position; {body} }}\n"
        );
        if let Err(e) = program(&vs, fs) {
            assert!(!SITES.iter().any(|s| e.contains(s)), "{body}: {e}");
        }
    }
}
