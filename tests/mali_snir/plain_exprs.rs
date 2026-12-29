// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Expressions of ordinary GLSL ES 1.00 programs (issue #34827), each at
//! highp (`_h`) and mediump (`_m`): small programs of our own under
//! `tools/mali/testdata/plain_*`, with Mesa 26.2.1's words drawn by
//! tools/mali/deqp_ref.sh --instrument shim. The path, reached through
//! `snir::product::compile_program`, must give those words byte for byte, a
//! kept loop's pass counter left out (`snir/loop_cap.rs`; Mesa has none).
//! The FAU words are the product's record's, made after the path, so they
//! are not compared here.
use crate::mali_ref;

use yakogl::shaderc::online::mali::snir::{loop_cap, product};

/// A look-up that reads a local, in a right-hand side GLSL grafts
/// (from_ir/glsl_ir.rs `grafts`): the local read once and twice, written
/// again between the look-up and its value's read (nothing is grafted
/// then), directly and through a second local, a coordinate from a
/// function's parameter, a vector's lane at a run-time index, a matrix
/// product, and the look-up in a branch and in a loop.
const LOOK_UPS: &[&str] = &[
    "plain_look_plain",
    "plain_look_twice",
    "plain_look_killed",
    "plain_look_nested_killed",
    "plain_look_fn",
    "plain_look_dot",
    "plain_look_lane",
    "plain_look_lane_only",
    "plain_look_product",
    "plain_look_product_once",
    "plain_look_if",
    "plain_look_loop",
    "plain_look_mix",
];

/// A call whose value a function returns bare (from_ir/user_calls.rs
/// `bare_retval`, `returned_call`): a built-in's, a look-up's or another
/// function's, as the function's one `return` and as one of several.
const RETURNED_CALLS: &[&str] = &[
    "plain_ret_exp",
    "plain_ret_two",
    "plain_ret_vec",
    "plain_ret_tex",
    "plain_ret_call",
    "plain_ret_call_early",
    "plain_ret_call_exp_early",
];

/// `any` and `all` in an `if`'s condition (from_ir/cf.rs
/// `calls_in_conds`): the whole condition, negated, with `&&` and `||`, of
/// two calls, before a `discard`, a `return` and a `break`, and of a
/// vector constructor of a wider vector.
const CONDITIONS: &[&str] = &[
    "plain_cond_any",
    "plain_cond_not_any",
    "plain_cond_or",
    "plain_cond_and",
    "plain_cond_all",
    "plain_cond_discard",
    "plain_cond_in_fn",
    "plain_cond_narrow",
    "plain_cond_narrow_all",
    "plain_cond_narrow_not",
    "plain_cond_narrow_or",
    "plain_cond_narrow_less",
    "plain_cond_while",
];

/// A matrix constructor of variables' values that a vector is multiplied by
/// (lower.rs `constructed_operand`): of a uniform's columns, two of them,
/// the same one twice, of a constant variable, and in a loop.
const CONSTRUCTED_MATRICES: &[&str] =
    &["plain_ctor_cols", "plain_ctor_two", "plain_ctor_same", "plain_ctor_constname", "plain_ctor_loop"];

/// The path's program of `vs` and `fs`, or its refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 64 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
    let p = product::compile_program(src, &a).map_err(mali_ref::path_refusal)?;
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

/// Each of `names`, at both precisions, is Mesa's words on the path.
fn are_mesa_s_words(names: &[&str]) {
    let _one = yakogl::shaderc::online::store::test_lock();
    let mut bad = Vec::new();
    for name in names.iter().flat_map(|n| [format!("{n}_h"), format!("{n}_m")]) {
        let r = mali_ref::Reference::load(&name);
        let differences = |p: &mali_ref::Pair| -> Vec<String> {
            mali_ref::differences(&r, p).into_iter().filter(|d| !d.contains(": FAU words ours")).collect()
        };
        match loop_cap::without(|| program(&r.vs, &r.fs)) {
            Ok(pair) => {
                let d = differences(&pair);
                if !d.is_empty() {
                    bad.push(format!("{name}:\n  {}", d.join("\n  ")));
                }
            }
            Err(e) => bad.push(format!("{name}: refused: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn look_ups_that_read_a_local_in_a_grafted_right_hand_side() {
    are_mesa_s_words(LOOK_UPS);
}

#[test]
fn calls_a_function_returns_bare() {
    are_mesa_s_words(RETURNED_CALLS);
}

#[test]
fn bool_built_ins_in_a_condition() {
    are_mesa_s_words(CONDITIONS);
}

#[test]
fn matrix_constructors_a_product_reads() {
    are_mesa_s_words(CONSTRUCTED_MATRICES);
}
