// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_gaps_<family>_<shape>` (plan #377,
//! item ref-gaps-rest): the small dEQP shapes of
//! `tools/mali/testdata/deqp_shapes/index.tsv` that no other reference drew,
//! each drawn from its `deqp_shapes/<family>_<shape>` example pair with
//! `tools/mali/deqp_ref.sh` (the drm-shim instrument). One test per
//! reference. Five compile byte-equal and run ([`MATCHED`]); one kept loop
//! compiles to Mesa's words with the loop cap's ([`CAPPED`], compared in
//! `src/shaderc/online/mali/tests.rs`). Two compile and differ ([`DIFFERS`]); a
//! refused one's test is `#[ignore]`d. `contract` checks every `deqp_gaps_*`
//! reference on disk (`mali_ref::assert_contract`): each of [`MATCHED`] stays
//! byte-equal, each of [`DIFFERS`] and [`CAPPED`] keeps compiling, and every
//! other one compiles or is refused as a gap, never a back-end defect or a
//! panic. The lowering that moves one moves its entry in the same commit.
//!
//! What the comments of this module say is refused, ignored or other words
//! than Mesa's for a [`SNIR_LOWERED`] reference holds on the old walks
//! (`mali-old-walks`) only. On the default build, the shader NIR path, it is
//! Mesa's words and its test runs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_c mali_deqp_gaps::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references that compile byte-equal, without the `deqp_gaps_` prefix.
/// `mixprec_fs_mixed_other` since the walk leaves its dead int and float
/// values out (nir_fs.rs `ir_live`).
const MATCHED: &[&str] = &[
    "intval_bool_literal",
    "intval_float_compare",
    "intval_harness_isok",
    "intval_int_uniform",
    "intval_other",
    "mixprec_fs_mixed_other",
    /* plan #387 mali-train-4, cf-dead (cfdead.rs): the `if (true)` of the
     * inlined function's conditional return is its taken side */
    "mixprec_fs_varying_other",
];

/// The references that compile and differ from their expect.json.
/// `loops_fs_kept_for_index` since a mediump loop reading a local array by
/// its counter is unrolled by the array's length (nir_fs.rs `read_trips`):
/// its `coords.yzwx * 0.5` is our scalar products where Mesa's are two
/// `vec2` products then an `MKVEC.v2i16` and an unfused `FADD.v2f16`
/// (docs/notes/mali-deqp-loops.md section 15).
#[cfg(not(mali_snir))]
const DIFFERS: &[&str] = &["loops_fs_kept_for_index", "mixprec_fs_varying_plain"];
#[cfg(mali_snir)]
const DIFFERS: &[&str] = &[];

/// Mesa's words on the shader NIR path (the default build) only: the old
/// walks refuse these pairs or compile them with other words, so their tests
/// are ignored there.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &["loops_fs_kept_for_index", "mixprec_fs_varying_plain"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

/// The kept loops that compile: their words are Mesa's with the loop cap's
/// (the pass counter, which the shared compare does not edit), compared in
/// `src/shaderc/online/mali/tests.rs` (`deqp_gaps_<name>_is_mesa_26_2_1_with_the_loop_cap`).
const CAPPED: &[&str] = &["loops_fs_kept_while"];

/// intval/bool_literal: constant nested structs with bool and int fields in
/// the vertex shader (`constant_expressions.complex_types.nested_struct_vertex`).
#[test]
fn intval_bool_literal() {
    mali_ref::assert_matches("deqp_gaps_intval_bool_literal");
}

/// intval/float_compare: an if/else on a float varying compare
/// (`conditionals.if.if_else_fragment`).
#[test]
fn intval_float_compare() {
    mali_ref::assert_matches("deqp_gaps_intval_float_compare");
}

/// intval/harness_isok: the shader-library fragment harness alone, a
/// constant `out0` (`preprocessor.basic.empty_directive_fragment`).
#[test]
fn intval_harness_isok() {
    mali_ref::assert_matches("deqp_gaps_intval_harness_isok");
}

/// intval/int_uniform: an `ivec2` of a varying broadcast to `ivec4` and
/// compared with an `ivec4` uniform
/// (`swizzles.vector_swizzles.mediump_ivec2_gggg_fragment`).
#[test]
fn intval_int_uniform() {
    mali_ref::assert_matches("deqp_gaps_intval_int_uniform");
}

/// intval/other: `__LINE__` in a constant int
/// (`preprocessor.predefined_macros.line_1_fragment`).
#[test]
fn intval_other() {
    mali_ref::assert_matches("deqp_gaps_intval_other");
}

/// loops/fs_kept_for_index: a mat2 written and read in run-time-bound loops
/// of a mediump fragment shader
/// (`indexing.matrix_subscript.mat2_dynamic_loop_write_dynamic_loop_read_fragment`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks compile it with other words than Mesa's")]
fn loops_fs_kept_for_index() {
    mali_ref::assert_matches("deqp_gaps_loops_fs_kept_for_index");
}

/// loops/fs_kept_while: a while loop with a selected iteration count
/// (`loops.while_constant_iterations.select_iteration_count_fragment`).
/// A kept loop: it compiles, and its words are Mesa's with the loop cap's
/// ([`CAPPED`]).
#[test]
fn loops_fs_kept_while() {
    let r = mali_ref::Reference::load("deqp_gaps_loops_fs_kept_while");
    if let Err(e) = mali_ref::compile_pair(&r.vs, &r.fs) {
        panic!("deqp_gaps_loops_fs_kept_while: refused: {e}");
    }
}

/// mixprec/fs_mixed_other: a random-shader fragment shader of int, bool
/// and mediump float globals (`random.conditionals.fragment.27`); every
/// int value and `a` are dead.
#[test]
fn mixprec_fs_mixed_other() {
    mali_ref::assert_matches("deqp_gaps_mixprec_fs_mixed_other");
}

/// mixprec/fs_varying_other: a function returning one of two swizzles of a
/// mediump varying (`return.conditional_return_always_fragment`).
#[test]
fn mixprec_fs_varying_other() {
    mali_ref::assert_matches("deqp_gaps_mixprec_fs_varying_other");
}

/// mixprec/fs_varying_plain: a random-shader vertex shader of constant
/// vec4 chains into a plain mediump `v_color`
/// (`random.basic_expression.vertex.8`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks compile it with other words than Mesa's")]
fn mixprec_fs_varying_plain() {
    mali_ref::assert_matches("deqp_gaps_mixprec_fs_varying_plain");
}

/// The contract of every `deqp_gaps_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_gaps_", &[MATCHED, SNIR_LOWERED].concat(), &[DIFFERS, CAPPED].concat());
}
