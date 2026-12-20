// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Multi-slot locals (the `deqp_snloc_*` references,
//! tools/mali/testdata/<name>.expect.json, Mesa 26.2.1's words) on the
//! Mali's shader NIR path (feature `mali-shader-nir`,
//! src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md).
//!
//! Each reference is a dEQP-GLES2 program the path's classifier
//! (snir/scope.rs) refused at 0b188bc8f as "a local of several slots (an
//! array, a struct, or a matrix written by column)": local arrays, struct
//! arrays, nested structs, matrices written by column. The translation
//! now takes those locals as Mesa does (one variable read and written
//! through its dereference chain, split by `nir_split_var_copies`,
//! `nir_split_struct_vars` and `nir_lower_vars_to_ssa`:
//! from_ir/aggregates.rs, from_ir/local_arrays.rs, from_ir/locals.rs), so
//! the classifier takes every stage of every reference
//! ([`no_reference_is_refused_as_a_local_of_several_slots`]).
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product (the GL core's compile and link, `mali_ref::assert_matches`)
//!   is byte-equal to the reference in every region.
//! - [`REFUSED`]: the product refuses the program at the gap it names; the
//!   path refuses it at a later step of its own (named in the comment),
//!   or, when it compiles the program, gives Mesa's words.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_snloc
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, scope, PassError};

/// The programs the path compiles to Mesa's words, in the product too.
const LOWERED: &[&str] = &["deqp_snloc_fs_arr_float_dyn"];

/// The product's gaps (the old walk's) of the programs it still refuses.
const ARITH: &str = "arithmetic other than +, -, * and a dot or matrix product";
const FRAGCOLOR: &str = "a gl_FragColor lane other than the varying's own lane or a constant";
const CONST_PRODUCT: &str = "a constant product in a shape Mesa's algebraic rules move or fold";
const VS_LOOP: &str = "a loop in a vertex shader";

/// The programs still refused, each with the product's gap; the path's
/// own step, when the test was written, in the comment.
const REFUSED: &[(&str, &str)] = &[
    /* the path: nir_lower_vars_to_explicit_types, a local variable left
     * after nir_lower_vars_to_ssa (Mesa keeps `arr[40]` in scratch:
     * STORE/LOAD through thread_local_pointer; select.rs has no
     * load_scratch/store_scratch) */
    ("deqp_snloc_fs_arr_vec2_const", ARITH),
    /* the path: glsl_to_nir, a matrix assignment the IR does not store
     * whole (`++m` of a matrix: the front end's IncDec column stores are
     * Origin::Plain, Mesa's assignment_tmp is not built, locals.rs) */
    ("deqp_snloc_fs_mat2_preinc", FRAGCOLOR),
    /* the path: glsl_to_nir, a select of a run-time index that is not the
     * elements of one array at one place of a chain (aggregates.rs) */
    ("deqp_snloc_fs_mat4_sub_loop", FRAGCOLOR),
    /* the path: the same select (aggregates.rs) */
    ("deqp_snloc_fs_struct_arr_loop", FRAGCOLOR),
    /* the path: glsl_to_nir, a run-time index that is no variable's read
     * (an expression, aggregates.rs) */
    ("deqp_snloc_fs_struct_arr_nested", ARITH),
    /* the path: glsl_to_nir, a structure or array parameter whose
     * argument is a 16-bit local (lower_precision's lowerp,
     * local_arrays.rs); behind it, a built-in's call a function returns
     * bare (`return max(..)`, user_calls.rs `returned_builtins`) */
    ("deqp_snloc_vs_arr_float_arg", ARITH),
    /* the path: the select of aggregates.rs */
    ("deqp_snloc_vs_arr_vec3_loop", CONST_PRODUCT),
    /* the path: the select of aggregates.rs */
    ("deqp_snloc_vs_arr_vec4_loop", CONST_PRODUCT),
    /* the path: the select of aggregates.rs */
    ("deqp_snloc_vs_mat3_sub_loop", CONST_PRODUCT),
    /* the path: the select of aggregates.rs */
    ("deqp_snloc_vs_struct_arr_loop", VS_LOOP),
    /* the path: glsl_to_nir, a structure with a mediump or lowp float
     * member (lower_precision converts its reads, aggregates.rs) */
    ("deqp_snloc_vs_struct_nested", ARITH),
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

/// Every reference of the file, the lowered and the refused.
fn every_name() -> impl Iterator<Item = &'static str> {
    LOWERED.iter().copied().chain(REFUSED.iter().map(|r| r.0))
}

#[test]
fn each_lowered_pair_is_mesa_s_words_on_the_path_and_in_the_product() {
    let _one = serial();
    for &name in LOWERED {
        match path_differences(name) {
            Ok(d) => assert!(d.is_empty(), "{name}: the path differs:\n  {}", d.join("\n  ")),
            Err(e) => panic!("{name}: the path refuses: {e}"),
        }
        mali_ref::assert_matches(name);
    }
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

/// The classifier takes every stage of every reference: none is refused
/// as a local of several slots, nor at any other condition of
/// `scope::owns` (the path refuses the ones it still refuses later, at a
/// step of its own).
#[test]
fn no_reference_is_refused_as_a_local_of_several_slots() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in every_name() {
        let r = mali_ref::Reference::load(name);
        if let Err(e) = program(&r.vs, &r.fs) {
            if e.starts_with(scope::PASS) {
                bad.push(format!("{name}: {e}"));
            }
        }
    }
    assert!(bad.is_empty(), "refused by the classifier:\n{}", bad.join("\n"));
}
