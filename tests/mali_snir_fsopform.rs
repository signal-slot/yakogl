// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The fragment operand forms of the `deqp_fsopform2_*` references (the
//! old walk's operand-form refusal, nir_fs/selection.rs; its own test is
//! tests/mali_deqp_fsopform2.rs) on the Mali's shader NIR path (feature
//! `mali-shader-nir`, src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md). The programs are the references in
//! tools/mali/testdata/<name>.expect.json, Mesa 26.2.1's words.
//!
//! Three steps of the path make `mk_mulb`, `const_negsrc` and
//! `splat_negsrc` Mesa's words:
//!
//! - a matrix output's copy at the end of the shader is split by column as
//!   an array's (snir/io_vs.rs `lower_outputs_to_temporaries`:
//!   `split_deref_copy_instr` takes a matrix as it takes an array,
//!   nir_split_var_copies.c), where the path refused every matrix output
//!   (`v_mat4` of `mk_mulb`);
//! - the guard of GLSL's `reassociate_constant` (snir/glsl_const.rs
//!   `reassociation`) no longer refuses a literal plus a sum of two
//!   literals (`float(4.5) + float(-0.0) + float(-4.5)` of `const_negsrc`):
//!   the walk stops at a sum of two constants and moves nothing, in GLSL
//!   and in mali/glsl.rs alike;
//! - a `const` matrix's initializer is marked `const` like a vector's
//!   (lower.rs `declare_var`, `Origin::Column { konst }`), so a mediump or
//!   lowp one is stored at 16 bits (statements.rs `half_const`, its
//!   constant and its copy at fp16 in mat_ctor.rs): `const lowp mat2 in0`
//!   of `splat_negsrc`.
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product (the GL core's compile and link, `mali_ref::outcome`) is
//!   byte-equal to the reference in every region, the FAU words included.
//! - [`OLD_WALK`]: the path refuses the program at a step of its own and
//!   the product, which then takes the old walk, is byte-equal.
//! - [`REFUSED`]: the product refuses the program at the gap it names
//!   (`mali_ref::refusal_change`: a gap that closes or moves is printed,
//!   not a failure); the path refuses it at a step of its own, or, when it
//!   compiles the program, gives Mesa's words.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_fsopform
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs the path compiles to Mesa's words.
const LOWERED: &[&str] = &[
    /* `abs(v_in0.zxy)` of lowp lanes */
    "deqp_fsopform2_abs_fmaa",
    /* a constant pair's negated lane */
    "deqp_fsopform2_mk_negsrc",
    "deqp_fsopform2_splat_adda",
    /* `u_in0 / u_in1` of lowp mat4s */
    "deqp_fsopform2_mk_fmab",
    /* a negated product as an FMA's addend */
    "deqp_fsopform2_neg_fmac",
    /* `u_in0 * u_in1` of lowp mat3s */
    "deqp_fsopform2_op_addb",
    /* `v_mat4 * v_coords`: the vertex shader's `lowp mat4` output, copied
     * column by column */
    "deqp_fsopform2_mk_mulb",
    /* `c * (d + K)` with a dead sum of three literals: the guard of
     * reassociate_constant leaves a sum of two literals alone */
    "deqp_fsopform2_const_negsrc",
    /* `in0 - v_coords` of a `const lowp mat2` global: the front end marks
     * the matrix's initializer `const` (`Origin::Column { konst }`), so
     * the global is stored at 16 bits */
    "deqp_fsopform2_splat_negsrc",
    /* `res = tmpValue--` of a lowp mat4: the step's one negated once for
     * every column (from_ir/glsl_ir.rs `step_readers`), and the value
     * before the step (from_ir/locals.rs `post_step_value`) */
    "deqp_fsopform2_mk_adda",
];

/// The programs the path refuses and the product compiles byte-equal on
/// the old walk; the path's step, when the test was written, in the
/// comment.
const OLD_WALK: &[&str] = &[];

/// The programs still refused, each with the product's gap; the path's
/// own step, when the test was written, in the comment.
const REFUSED: &[(&str, &str)] = &[];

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
fn each_old_walk_pair_is_byte_equal_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in OLD_WALK {
        match path_differences(name) {
            Err(e) => println!("{name}: the path refuses: {e}"),
            Ok(d) if d.is_empty() => println!("{name}: the path gives Mesa's words now; move it to LOWERED"),
            Ok(d) => bad.push(format!("{name}: the path compiles it, not to Mesa's words:\n  {}", d.join("\n  "))),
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
fn each_refused_pair_stays_at_a_gap_or_gives_mesa_s_words() {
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
