// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES2.functional.shaders.invariance.highp.common_subexpression_2
//! on the Mali (plan #543, item after-regress): Pass on the NanoPC-T6 at
//! 78864907, "Detected variance between two invariant values" at 9eaa091b.
//!
//! The case draws with two programs that both declare `invariant
//! gl_Position` and compute it as `a_input + d`, `d = c / M / M`,
//! `c = a * a`. The first also reads `a`, `c` and `d` into an unrelated
//! varying, so `c` and `d` are read twice there and once in the second.
//!
//! Mesa's GLSL compiler runs `propagate_invariance` first
//! (glsl_parser_extras.cpp:2597): every local an invariant output's
//! assignment reads becomes invariant, so `do_rebalance_tree` and
//! `do_algebraic` skip the assignments to `a`, `c` and `d` too, and both
//! programs multiply by 1e-14 twice. glsl.rs skipped only the assignment
//! to the output itself, so where `d` stayed a local (the first program)
//! `reassociate_constant` folded `c * 1e-14 * 1e-14` into `c * 1e-28`.
//! Until 5ae5370d ("a graftable local read in a reduction follows
//! do_tree_grafting") the second program folded the same way and the two
//! agreed; 5ae5370d grafts `d` and `c` into the position's assignment, so
//! the second became Mesa's and the first did not.
//!
//! Both references are `tools/mali/deqp_ref.sh --instrument shim` draws of
//! the case's two programs (es2fShaderInvarianceTests.cpp:596-624, its
//! highp arguments). The second is byte-equal. The first is byte-equal in
//! its position program and its fragment shader; its varying program (the
//! unrelated `v_unrelated = a + b + c + d`, whose `b` is no local an
//! invariant output reads) differed from Mesa's at 78864907 already and
//! still does: what dEQP compares is the position.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_regress_invcse
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const FIRST: &str = "deqp_regress_invcse2_highp_0";
const SECOND: &str = "deqp_regress_invcse2_highp_1";

/// The words of the position program: the vertex shader's code up to its
/// varying program.
fn position(s: &mali_ref::Stage) -> &[u64] {
    let end = s.secondary.map_or(s.code.len(), |(offset, _, _)| offset as usize / 8);
    &s.code[..end]
}

#[test]
fn second_program_is_byte_equal() {
    mali_ref::assert_matches(SECOND);
}

#[test]
fn first_program_position_is_byte_equal() {
    let r = mali_ref::Reference::load(FIRST);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{FIRST}: refused: {e}"));
    let d: Vec<String> =
        mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.starts_with("vs.varying")).collect();
    assert!(d.is_empty(), "{FIRST}: differs from its reference:\n{}", d.join("\n"));
}

#[test]
fn both_programs_compute_one_position() {
    let compile = |name: &str| {
        let r = mali_ref::Reference::load(name);
        mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: refused: {e}"))
    };
    let (a, b) = (compile(FIRST), compile(SECOND));
    assert_eq!(position(&a.vs), position(&b.vs), "gl_Position is computed differently by the two programs");
}
