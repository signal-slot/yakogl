// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The matrix operations of plan #494's gles2-triage group O8 (C-MATOP) on
//! the Mali shader NIR path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md): the OK3572-C dEQP-GLES2 cases the path
//! refused at origin/main 5e05e7b79.
//!
//! - `v * m`: the front end reads the vector once for every column's dot
//!   product; lower_mat_op_to_vec reads it at each (from_ir/alu.rs
//!   `Tx::dot_read`), and a lowered product flattens its 32-bit matrix's
//!   `f2fmp` first (from_ir/locals.rs `Tx::dot_flatten`).
//! - `--m` of a whole matrix: one negated one for every column
//!   (from_ir/glsl_ir.rs `operators`, cf.rs `steps_by_one`).
//! - `res = m++` / `res = m--`: the columns read before the step are
//!   `_post_incdec_tmp` (from_ir/locals.rs `post_step_value`).
//! - A subtraction of constants the front end folded, and an output the
//!   front end shadows, which GLSL never grafts (from_ir/glsl_ir.rs).
//! - A local read once inside a projective look-up's coordinate: GLSL's
//!   inlining reads it twice (coordinate and projector), so it is not
//!   grafted and stays a variable (from_ir/glsl_ir.rs `grafts`,
//!   random.all_features.fragment.16).
//!
//! Each entry is the dEQP pair (the shader text of the DEQP_ES2_PROGRAMS
//! harvest at da11eb6b; the random ones are the text the host generator
//! makes with the boards' FMA contraction, tools/mali/selftest-host-rsg-fma.sh)
//! with Mesa 26.2.1's words drawn by `tools/mali/deqp_ref.sh --instrument
//! shim` as `tools/mali/testdata/deqp_snir_matop_*`; the path, reached
//! through `snir::product::compile_program`, must give those words byte for
//! byte. The FAU words are the product's record's, made after the path, so
//! they are not compared here (as tests/mali_snir_struct_dloop.rs).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_matop
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// Each program, without the `deqp_snir_matop_` prefix, and its
/// dEQP-GLES2 case under `functional.shaders.`.
const PROGRAMS: &[(&str, &str)] = &[
    ("mul_const_lowp", "matrix.mul.const_lowp_vec2_mat2_vertex"),
    ("mul_const_mediump", "matrix.mul.const_mediump_vec2_mat2_vertex"),
    ("mul_dynamic_lowp", "matrix.mul.dynamic_lowp_vec2_mat2_vertex"),
    ("mul_dynamic_mediump", "matrix.mul.dynamic_mediump_vec2_mat2_vertex"),
    ("mul_uniform_lowp", "matrix.mul.uniform_lowp_vec2_mat2_vertex"),
    ("mul_uniform_mediump", "matrix.mul.uniform_mediump_vec2_mat2_vertex"),
    ("mulswz_vec_mat", "misc.compound_assignment.mul_swizzled_vec_by_matrix_fragment"),
    ("postdec_lowp", "matrix.post_decrement.dynamic_lowp_mat2_fragment"),
    ("postdec_mediump", "matrix.post_decrement.dynamic_mediump_mat2_fragment"),
    ("postinc_lowp", "matrix.post_increment.dynamic_lowp_mat2_fragment"),
    ("postinc_mediump", "matrix.post_increment.dynamic_mediump_mat2_fragment"),
    ("predec_lowp", "matrix.pre_decrement.dynamic_lowp_mat2_fragment"),
    ("predec_mediump", "matrix.pre_decrement.dynamic_mediump_mat2_fragment"),
    ("af_fragment_87", "random.all_features.fragment.87"),
    ("af_vertex_87", "random.all_features.vertex.87"),
    ("tex_fragment_15", "random.texture.fragment.15"),
    ("af_fragment_16", "random.all_features.fragment.16"),
];

/// The group's programs the path still refuses, past the stop this group
/// lifted: the program, its case and a piece of its refusal's text. One
/// that compiles is compared with Mesa's words and moved to [`PROGRAMS`].
const LEFT: &[(&str, &str, &str)] = &[];

/// The path's program of `vs` and `fs`, or its refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("keep");
    let mut buf = vec![0u8; 16 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
    let p = match product::compile_program(src, &a) {
        Ok(p) => p,
        Err(PassError::Refused { pass, shape }) => return Err(format!("{pass}: {shape}")),
        Err(PassError::Mali(e)) => return Err(format!("{e:?}")),
    };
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

#[test]
fn each_program_is_mesa_s_words_on_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for (name, case) in PROGRAMS {
        let r = mali_ref::Reference::load(&format!("deqp_snir_matop_{name}"));
        match program(&r.vs, &r.fs) {
            Ok(pair) => {
                let d: Vec<String> =
                    mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
                if !d.is_empty() {
                    bad.push(format!("{name} ({case}):\n  {}", d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{name} ({case}): refused: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_left_program_refuses_at_its_stop() {
    let _one = serial();
    let mut bad = Vec::new();
    for (name, case, stop) in LEFT {
        let r = mali_ref::Reference::load(&format!("deqp_snir_matop_{name}"));
        match program(&r.vs, &r.fs) {
            Err(e) if e.contains(stop) => {}
            Err(e) => bad.push(format!("{name} ({case}): refused elsewhere: {e}")),
            Ok(_) => bad.push(format!("{name} ({case}): compiles; compare its words and move it to PROGRAMS")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}
