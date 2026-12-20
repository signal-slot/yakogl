// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The references whose programs have `const` matrix globals or locals
//! (`const highp mat2 in0 = mat2(...)`, tools/mali/testdata/<name>.expect.json,
//! Mesa 26.2.1's words) on the Mali's shader NIR path (feature
//! `mali-shader-nir`, src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md).
//!
//! The front end marks a `const` matrix's initializer
//! (`Origin::Column { konst }`, lower.rs `mark_const_columns`), so the
//! path no longer refuses every operation of such globals and every column
//! of one read alone ("the IR does not mark const", snir/from_ir/
//! mat_ctor.rs). Their columns are constant expressions (glsl_const.rs
//! `const_init`), evaluated where ast_to_hir evaluates, and a matrix
//! local declared with such an expression (`highp mat2 res = in0 / in1;`)
//! gets the folded matrix as its constant initializer, stored at the top of
//! `main` with the other locals' (mat_ctor.rs `local_initializers`,
//! ast_to_hir.cpp:4904), before the operation the body builds.
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product (the GL core's compile and link, `mali_ref::outcome`) is
//!   byte-equal to the reference in every region, the FAU words included.
//! - [`PATH_REFUSED`]: the path refuses the program at the step its text
//!   names (a later step than the const marking); the product, which then
//!   takes the old walk, is byte-equal, or refuses it at the gap named.
//!   A pair the path now compiles to Mesa's words is printed (move it to
//!   [`LOWERED`]); one it compiles to other words, or refuses at another
//!   step, fails.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_matconst
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs the path compiles to Mesa's words: a matrix local declared
/// with a sum, difference or quotient of `const` global matrices.
const LOWERED: &[&str] = &[
    "deqp_cfold2_const_other_rcp16",
    "deqp_cfold2_zero_operand_rcp16",
    "deqp_colour_rtne_sub_mat3_fs",
    "deqp_colour_rtne_sub_mat3_vs",
    "deqp_constop_mat3sub_vs",
    "deqp_constres_cfd_div_highp_mat4",
    "deqp_mixprec2_hp_mat2_add",
    "deqp_mixres_hp_mat2_div",
    "deqp_mixres_hp_mat3_add",
    "deqp_mixres_hp_mat4_div",
    "deqp_mixres_hp_mat4_sub",
    "deqp_newtext_fp16_sub_highp_mat3",
    "deqp_vsconst_fsdiv_highp_mat2",
    "deqp_vsconst_fsdiv_highp_mat3",
];

/// A matrix product of constants as a declaration's initializer: GLSL folds
/// it (its constant initializer), and the IR does not keep the product's
/// terms to evaluate it (glsl_const.rs `Glsl::Lost`).
const PRODUCT: &str = "glsl_const: a constant expression of an operation the IR does not keep (a matrix product";
/// `vec * m` or `m * vec` of a `const` matrix, its column read for several
/// terms (snir/from_ir, the matrix product's chains).
const SHARED: &str = "glsl_to_nir: a variable read once for several users (v * m, or a built-in's expansion)";
/// The same as a grafted right-hand side.
const GRAFTED: &str = "glsl_to_nir: a grafted right-hand side with a shared value or a matrix product";
/// The product's gap of the three fragment colour lane pairs.
const FCLANE: &str = "a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";

/// The programs the path refuses at a step after the const marking: (name,
/// the path's refusal, the product's gap or None for byte-equal).
const PATH_REFUSED: &[(&str, &str, Option<&str>)] = &[
    ("deqp_colour_rtne_mul_mat4_fs", PRODUCT, None),
    ("deqp_constprod_fma_matmul_const_vs", PRODUCT, None),
    ("deqp_fclres_mat3_mul_const_mp", PRODUCT, None),
    /* `const mat3 a = mat3(3.0) * mat3(4.0)` and two more const locals */
    ("deqp_fmaloc_fma_const_matmat", PRODUCT, None),
    ("deqp_fmaloc_fma_constmat_mat", PRODUCT, None),
    ("deqp_fsopform_ob_matmul_const_mat4", PRODUCT, None),
    ("deqp_mixprec6_mat3_mat3", PRODUCT, None),
    ("deqp_mixres_hp_mat2_mul", PRODUCT, None),
    ("deqp_fclres_link_dup_mat2", SHARED, Some(FCLANE)),
    ("deqp_fcr4_vdup_vec2_mat2_const_lp", SHARED, Some(FCLANE)),
    ("deqp_fmares_k6_const_highp_mat4_vec4", SHARED, None),
    ("deqp_fmares_k6_const_lowp_mat4_vec4", SHARED, None),
    ("deqp_fmares_k6_const_mediump_mat2_vec2", SHARED, None),
    ("deqp_mixprec6_mat4_vec4", SHARED, None),
    ("deqp_s3b_cf7m_vec2_mat2_vs_const_mp", SHARED, Some(FCLANE)),
    ("deqp_s3b_hpmat_mul_const_mat2_vec2", SHARED, None),
    ("deqp_fmaloc_fma_constmat_vec", GRAFTED, None),
    ("deqp_fmares_k6_const_lowp_mat3_vec3", GRAFTED, None),
];

/// The path's program of `vs` and `fs`, or its refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 64 << 20];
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

/// The path's differences from the reference: every one but the FAU
/// words, which the product's record fills after the path.
fn path_differences(name: &str) -> Result<Vec<String>, String> {
    let r = mali_ref::Reference::load(name);
    let pair = program(&r.vs, &r.fs)?;
    Ok(mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect())
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

#[test]
fn each_lowered_pair_is_mesa_s_words_on_the_path_and_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in LOWERED {
        match path_differences(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
        match mali_ref::outcome(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_path_refused_pair_stays_at_its_step_and_the_product_holds() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(name, step, gap) in PATH_REFUSED {
        match path_differences(name) {
            Err(e) if e.contains(step) => {}
            Err(e) => bad.push(format!("{name}: the path refuses at another step: {e}")),
            Ok(d) if d.is_empty() => println!("{name}: the path gives Mesa's words now; move it to LOWERED"),
            Ok(d) => bad.push(format!("{name}: the path compiles it, not to Mesa's words:\n  {}", d.join("\n  "))),
        }
        match gap {
            Some(gap) => {
                if let Some(m) = mali_ref::refusal_change(name, gap) {
                    bad.push(m);
                }
            }
            None => match mali_ref::outcome(name) {
                Ok(d) if d.is_empty() => {}
                Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
                Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
            },
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
