// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The dEQP-GLES2 `fragment_ops.interaction.basic_shader.*` cases that fail on
//! the OK3572-C at 02d37ba7 (`tools/cts/log/*-ok3572-gles2-*-02d37ba7/cases.tsv`,
//! "Compile failed") because the compiler of that commit refused their
//! programs, and whose programs the OLD (default) path now compiles to
//! Mesa 26.2.1's words, vertex and fragment stage (plan #494 item
//! pin-fragops-c1, group C1 of rt-a-fragops). Each program has a reference
//! drawn by `tools/mali/deqp_ref.sh --instrument shim`
//! (`tools/mali/testdata/deqp_fragops_c1_basic_shader_<n>`); the harvested
//! text is the board's (`deqp-es2-programs-da11eb6b`).
//!
//! Left out (the old path at the tip does not give Mesa's words): .6 (vertex
//! FAU words differ), .41 (fs 15 words, reference 13), .76 (fs 17, 16), .91
//! (fs 32, reference 33), and refused: .4 .10 .21 .28 .51 .68 .80 (operand
//! form), .8 .46 .65 .73 (colour lane), .30 .99 (mediump uniform), .61
//! (algebraic shape), .85 (control flow).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_fragops_c1
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const PREFIX: &str = "deqp_fragops_c1_";

/// Every pinned case and the reference that holds its program.
const CASES: &[(&str, &str)] = &[
    ("dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.0", "deqp_fragops_c1_basic_shader_0"),
    ("dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.13", "deqp_fragops_c1_basic_shader_13"),
    ("dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.25", "deqp_fragops_c1_basic_shader_25"),
    ("dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.26", "deqp_fragops_c1_basic_shader_26"),
    ("dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.33", "deqp_fragops_c1_basic_shader_33"),
    ("dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.36", "deqp_fragops_c1_basic_shader_36"),
    ("dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.39", "deqp_fragops_c1_basic_shader_39"),
    ("dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.42", "deqp_fragops_c1_basic_shader_42"),
    ("dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.43", "deqp_fragops_c1_basic_shader_43"),
    ("dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.45", "deqp_fragops_c1_basic_shader_45"),
    ("dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.48", "deqp_fragops_c1_basic_shader_48"),
    ("dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.50", "deqp_fragops_c1_basic_shader_50"),
    ("dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.52", "deqp_fragops_c1_basic_shader_52"),
    ("dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.54", "deqp_fragops_c1_basic_shader_54"),
    ("dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.55", "deqp_fragops_c1_basic_shader_55"),
    ("dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.72", "deqp_fragops_c1_basic_shader_72"),
    ("dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.77", "deqp_fragops_c1_basic_shader_77"),
    ("dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.95", "deqp_fragops_c1_basic_shader_95"),
    ("dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.98", "deqp_fragops_c1_basic_shader_98"),
];

#[test]
fn pinned_cases_are_mesa_s_words() {
    for &(_, r) in CASES {
        mali_ref::assert_matches(r);
    }
}

/// Every `deqp_fragops_c1_*` reference on disk is a row of [`CASES`] and
/// stays byte-equal.
#[test]
fn contract() {
    let own: Vec<&str> = CASES.iter().map(|&(_, r)| r).collect();
    mali_ref::assert_contract(PREFIX, &own, &[]);
}
