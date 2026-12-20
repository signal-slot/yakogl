// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The fragment exp, log, exp2, log2, pow and sqrt-of-log programs of the
//! dEQP-GLES2 tree on the Mali shader NIR path (feature `mali-shader-nir`,
//! src/shaderc/online/mali/snir/, issue #11251, docs/notes/
//! mali-shader-nir.md; plan #494 item snir-explog, the EXPLOG class of
//! snir-map-farith). Measured with tools/mali/snir_deqp.py over the
//! not-pass cases of the OK3572-C slices at 02d37ba7: no fragment program
//! stops on the path at one of these built-ins any more (the translation
//! builds them as glsl_to_nir does, snir/builtins/exp.rs, log.rs, pow.rs
//! and the one-opcode calls of from_ir/call.rs), and every program the
//! old path refuses whose fragment shader calls one of them and whose
//! stages the path selects gives Mesa's words but one, which is a
//! difference of another class (constant_expressions.complex_types.
//! nested_builtin_funcs_fragment: the operand order of `isOk` around a
//! folded constant, a literal constant differs alike).
//!
//! - [`LOWERED`]: the path compiles each program to Mesa's words, and the
//!   product (the GL core's compile and link, `mali_ref::outcome`) is
//!   byte-equal to the reference in every region, the FAU words included.
//!   The dEQP programs no snir test pinned (the harvest's program id; a
//!   program with an older reference of the same sources is pinned by
//!   that reference's name), then shape pairs of the EXPLOG parts of the
//!   two programs below (`shape_*`).
//! - [`REFUSED`]: the whole programs of random.all_features.fragment.81
//!   (`gl_FragColor = sqrt(log2(a))`) and random.exponential.fragment.15
//!   (`exp` of int conversions): their first stop on the path is another
//!   class's (a call to tan, the TAN class; a swizzle of a swizzle, SWZK).
//!   The product refuses each at the gap it names (`mali_ref::
//!   refusal_change`: a gap that closes or moves is printed, not a
//!   failure); the path refuses it at a step of its own, or, when it
//!   compiles the program, gives Mesa's words.
//!
//! Each reference is `tools/mali/testdata/<name>.{vert,frag,expect.json}`,
//! drawn with `tools/mali/deqp_ref.sh <vert> <frag> <prefix>` (Mesa
//! 26.2.1, panfrost on the drm-shim); each `.license` names its case.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_explog
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs the path compiles to Mesa's words.
const LOWERED: &[&str] = &[
    /* shaders.operator.exponential.*_fragment */
    "deqp_snir_explog_bcfbdfcc2631acb5",       /* log2.highp_vec2 */
    "deqp_snir_explog_06b5ae8380af57eb",       /* log2.highp_vec4 */
    "deqp_mixres_hp_log2",                     /* log2.highp_float */
    "deqp_highpfs_hp_log2_vec3",               /* log2.highp_vec3 */
    "deqp_highpfs_hp_exp2_float",              /* exp2.highp_float */
    "deqp_highpfs_hp_exp2_vec2",               /* exp2.highp_vec2 */
    "deqp_arith_op_exponential_exp2_fs_highp", /* exp2.highp_vec3 */
    "deqp_c1_fexp2v_highp_vec4",               /* exp2.highp_vec4 */
    /* shaders.random.exponential.fragment.* */
    "deqp_snir_explog_92c4cee5831a9aaf", /* .5 */
    "deqp_snir_explog_621d307705bd02ee", /* .24 */
    "deqp_snir_explog_5059d03baba05c44", /* .28 */
    "deqp_snir_explog_461fbdbeb05038dc", /* .37 */
    "deqp_snir_explog_2b7717710b1e7b51", /* .52 */
    "deqp_fexp2w32_exponential_55",      /* .55 */
    "deqp_snir_explog_33b054c5e6fb4ec5", /* .62 */
    "deqp_fexp2w32_exponential_76",      /* .76 */
    "deqp_snir_explog_6b9b96d011467f5b", /* .86 */
    /* shaders.random.all_features.fragment.12 */
    "deqp_snir_explog_8aaf6ff5babe4065",
    /* the EXPLOG parts of the REFUSED programs: sqrt(log2(a)) of a
     * mediump vec4 varying (all_features.fragment.81), exp of int and
     * bool conversions and log2(log(j)) (exponential.fragment.15) */
    "deqp_snir_explog_shape_sqrtlog2",
    "deqp_snir_explog_shape_expivec",
    "deqp_snir_explog_shape_loglog",
];

/// The programs whose first stop on the path is another class's, each
/// with the product's gap; the path's own step, when the test was
/// written, in the comment.
const REFUSED: &[(&str, &str)] = &[
    /* shaders.random.all_features.fragment.81; the path: a call to tan
     * (Mesa's body is not translated yet, the TAN class) */
    (
        "deqp_snir_explog_5dec10211fab342e",
        "arithmetic other than +, -, * and a dot or matrix product (in a fragment shader: +, -, * and abs)",
    ),
    /* shaders.random.exponential.fragment.15; the path: a swizzle of a
     * swizzle (the SWZK class) */
    ("deqp_fcoord16_exp15", "a gl_FragColor lane other than the varying's own lane or a constant"),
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
fn each_explog_program_is_mesa_s_words_on_the_path_and_in_the_product() {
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
fn each_program_of_another_class_stays_at_a_gap_or_gives_mesa_s_words() {
    let _one = serial();
    let mut bad = Vec::new();
    for &(name, gap) in REFUSED {
        if let Some(m) = mali_ref::refusal_change(name, gap) {
            bad.push(m);
        }
        match path_differences(name) {
            Err(e) => println!("{name}: the path refuses: {e}"),
            Ok(d) if d.is_empty() => println!("{name}: the path gives Mesa's words now; move it to LOWERED"),
            Ok(d) => bad.push(format!("{name}: the path compiles it, not to Mesa's words:\n  {}", d.join("\n  "))),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
