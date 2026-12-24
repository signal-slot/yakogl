// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Function parameters and returns of aggregates on the Mali's shader NIR
//! path (feature `mali-shader-nir`, issue #11251,
//! docs/notes/mali-shader-nir.md): the OK3572-C dEQP-GLES2 not-pass cases
//! of gles2-triage's group O7 (contract C-FUNC-AGG, plan #494, issue
//! #27010), which both compiler paths refused. Each reference is the
//! case's own program (`tools/mali/testdata/deqp_snir_fagg_<name>`, the
//! case named in its `.license`), drawn on Mesa 26.2.1's drm-shim with
//! `tools/mali/deqp_ref.sh <vert> <frag>
//! tools/mali/testdata/deqp_snir_fagg_<name> --instrument shim` from the
//! sources of the DEQP_ES2_PROGRAMS harvest (tools/cts/deps.toml).
//!
//! What the translation builds now:
//!
//! - an array parameter whose argument is a 16-bit array (a mediump float
//!   local or global): lower_precision's 32-bit `lowerp`, converted
//!   element by element before the call and, for `out` and `inout`, back
//!   after it, the last element first (from_ir/local_arrays.rs,
//!   from_ir/user_calls.rs);
//! - a mediump or lowp float built-in's call returned bare (`return
//!   max(..)`): its 16-bit `<b>_retval`, returned through a `lowerp`
//!   (from_ir/user_calls.rs);
//! - `a || b` and `a && b` whose right operand has a side effect (a call
//!   with an `out` or array parameter), in a shader with a call:
//!   ast_to_hir's `if` with the temporary stored in both branches, made
//!   from the front end's `t = a; if (!a) { ..; t = b; }`
//!   (from_ir/user_calls.rs `short_circuit`);
//! - a parameter's copy back after a body that ends in an `if`
//!   (from_ir/aggregates.rs);
//! - an `if` whose two branches return (`if (c) return a; else return
//!   b;`): each branch stores `return_tmp` and sets nir_lower_returns' flag
//!   (lower.rs no longer refuses it);
//! - a matrix argument `u[0]` of a uniform array of one element: the
//!   variable's copy (from_ir/matrix_params.rs);
//! - an argument that reads an assignment's value (`f(float(g = a),
//!   modG(2), --g > 0, g)`): its `assignment_tmp`, read where the argument
//!   is stored, past the later stores to the variable (from_ir/glsl_ir.rs
//!   `defer_rhs`).
//!
//! The programs of [`EQUAL`] are Mesa's words in both stages, on the path
//! and in the product (the GL core's compile and link under
//! `mali-shader-nir`, `mali_ref::outcome`). [`PATH_ONLY`] is Mesa's words
//! on the path, while the product still gives the old path's refusal
//! (gles2-triage O15, the product's route). The programs of [`REST`] no
//! longer stop at a site of [`SITES`]; their state at this commit (each
//! refuses before any word, so none has a first differing word):
//!
//! | reference | case | stop |
//! |---|---|---|
//! | uapi_random_54 | uniform_api.random.54 | glsl_to_nir: a structure holding a sampler and a value of the uniform block (gles2-triage O4) |
//!
//! The contract's return half:
//!
//! - a function that returns a matrix (`mat3 func(mat3 a) { return
//!   -2.0*a; }`, functions.datatypes.mat3_fragment, mat3_vertex,
//!   mat4_vertex): lower_jumps' return value, `return_tmp` and
//!   `<name>_retval` are copies of the whole matrix, of the function's
//!   class, which nir_lower_vars_to_ssa leaves nothing of; the record has
//!   no value of it, the caller reads the columns (lower.rs
//!   `close_call_record`, `inline_body`, which refuses a matrix computed in
//!   another class than the function's). The literal's `neg` (`-2.0`,
//!   which no GLSL pass folds before lower_mat_op_to_vec) is the
//!   `mat_op_to_vec` temporary's value (from_ir/locals.rs
//!   `negated_literal`);
//! - the returns in loops (return.return_in_static_loop_dynamic_{fragment,
//!   vertex}, in [`EQUAL`]; return_in_dynamic_loop_dynamic_vertex and
//!   functions.control_flow.mixed_return_break_continue_vertex, in
//!   [`CAPPED`]) are tests/mali_snir_retloop.rs's (cf.rs `call_returns` and
//!   `lower_returns`). The programs of [`CAPPED`] keep a loop the back end
//!   counts: Mesa's words but for that pass counter, the back end's one
//!   deliberate deviation (src/shaderc/online/mali/snir/loop_cap.rs), left
//!   out of the compare as that test leaves it out
//!   (`mali_ref::differences_but_cap`).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_func_agg
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The programs that are Mesa's words in both stages, on the path and in
/// the product: `shaders.functions.array_arguments.copy_{global,local}_
/// {in,inout}_on_call_{fragment,vertex}` and
/// `shaders.functions.misc.argument_eval_order_{1,2}_fragment`,
/// `uniform_api.random.81`, and of the return half `shaders.functions.datatypes.{mat3_fragment, mat3_vertex,
/// mat4_vertex}` and `shaders.return.return_in_static_loop_dynamic_
/// {fragment,vertex}`.
const EQUAL: &[&str] = &[
    "arr_global_in_fs",
    "arr_global_in_vs",
    "arr_global_inout_fs",
    "arr_global_inout_vs",
    "arr_local_in_fs",
    "arr_local_in_vs",
    "arr_local_inout_fs",
    "arr_local_inout_vs",
    "evalorder1_fs",
    "evalorder2_fs",
    "mat3_fs",
    "mat3_vs",
    "mat4_vs",
    "ret_sloop_dyn_fs",
    "ret_sloop_dyn_vs",
    "uapi_random_81",
];

/// Mesa's words on the path; the product still refuses the program
/// (none now: `uniform_api.random.81`'s waited for the product's scratch,
/// tests/mali_snir_routegap.rs).
const PATH_ONLY: &[&str] = &[];

/// The programs that pass the sites and stop later (this file's head).
const REST: &[&str] = &["uapi_random_54"];

/// Mesa's words but for a kept loop's pass counter, through the back
/// end's entry points (this file's head):
/// `shaders.functions.control_flow.mixed_return_break_continue_vertex` and
/// `shaders.return.return_in_dynamic_loop_dynamic_vertex`.
const CAPPED: &[&str] = &["mixed_rbc_vs", "ret_dloop_dyn_vs"];

/// The refusal texts of the sites that are built now.
const SITES: &[&str] = &[
    "a structure or array parameter whose argument is a 16-bit local",
    "a 16-bit built-in's call a function returns bare",
    "an if whose two branches return",
    "a matrix argument that is an expression or an element at a run-time index",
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

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// The reference `deqp_snir_fagg_<name>`.
fn full(name: &str) -> String {
    format!("deqp_snir_fagg_{name}")
}

/// The path's differences from the reference `r` (the FAU words are the
/// record's, made after the path: left out), or its refusal.
fn on_the_path(r: &mali_ref::Reference) -> Result<Vec<String>, String> {
    let pair = program(&r.vs, &r.fs)?;
    Ok(mali_ref::differences(r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect())
}

#[test]
fn the_equal_programs_are_mesa_s_words_on_the_path() {
    let _one = serial();
    for name in EQUAL.iter().chain(PATH_ONLY) {
        let r = mali_ref::Reference::load(&full(name));
        let d = on_the_path(&r).unwrap_or_else(|e| panic!("{name}: the path refuses: {e}"));
        assert!(d.is_empty(), "{name}: the path differs:\n  {}", d.join("\n  "));
    }
}

#[test]
fn the_equal_programs_are_mesa_s_words_in_the_product() {
    let _one = serial();
    for name in EQUAL {
        match mali_ref::outcome(&full(name)) {
            Ok(d) => assert!(d.is_empty(), "{name}: the product differs:\n  {}", d.join("\n  ")),
            Err(e) => panic!("{name}: the product refuses: {e}"),
        }
    }
    /* never other words than Mesa's: the product's own state is printed */
    for name in PATH_ONLY {
        match mali_ref::outcome(&full(name)) {
            Ok(d) => {
                assert!(d.is_empty(), "{name}: the product differs:\n  {}", d.join("\n  "));
                println!("{name}: the product compiles Mesa's words: move it to EQUAL");
            }
            Err(e) => println!("{name}: the product refuses: {e}"),
        }
    }
}

/// None of the other programs stops at a site built now; where one
/// compiles, it is Mesa's words (printed: move it to EQUAL).
#[test]
fn the_rest_pass_the_sites() {
    let _one = serial();
    for name in REST {
        let r = mali_ref::Reference::load(&full(name));
        match on_the_path(&r) {
            Err(e) => {
                assert!(!SITES.iter().any(|s| e.contains(s)), "{name}: the path still stops at a built site: {e}");
                println!("{name}: refused later: {e}");
            }
            Ok(d) => {
                assert!(d.is_empty(), "{name}: the path differs:\n  {}", d.join("\n  "));
                println!("{name}: Mesa's words: move it to EQUAL");
            }
        }
    }
}

/// The programs of [`CAPPED`] are taken on the path and, through the
/// back end's entry points, are Mesa's words but for a kept loop's pass
/// counter (`mali_ref::differences_but_cap`, as
/// tests/mali_snir_retloop.rs).
#[test]
fn the_capped_programs_are_mesa_s_words_but_for_the_pass_counter() {
    let _one = serial();
    for name in CAPPED {
        let r = mali_ref::Reference::load(&full(name));
        on_the_path(&r).unwrap_or_else(|e| panic!("{name}: the path refuses: {e}"));
        let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
        let d = mali_ref::differences_but_cap(&r, &pair);
        assert!(d.is_empty(), "{name}: differs from its reference:\n  {}", d.join("\n  "));
    }
}
