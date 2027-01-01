// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fsconstb_*` (plan #494, item
//! fix-fs-constbuiltin, causes U5c, U6, U7c, U8c): dEQP-GLES2 random
//! fragment shaders whose `exp2`, `sqrt`, float `!=` or `sign` of constant
//! lanes the fragment walk's arms (`nir_fs/instr_builtin.rs`) refused as
//! `MaliError::Arithmetic`. Mesa folds them all, no instruction, the result
//! a FAU half: a whole GLSL constant expression at fp32 by the front end
//! (`mesa_fold::fold_glsl`, rounded once to fp16), a constant lane of any
//! other value by NIR at fp16 (`mesa_fold::fold_nir_f16`). The folds are
//! `nir_fs/fold.rs` `fold_libm16`, `fold_sign`, `sign_consts` and
//! `fold_fne`.
//!
//! - `exponential_22` (random.exponential.fragment.22): `sqrt` of a vector
//!   of constants: byte-equal;
//! - `conditionals_35` (random.conditionals.fragment.35): `const bool b =
//!   vec3(..) + vec3(..) != vec3(..) - vec3(..)`: byte-equal;
//! - `exponential_25` (random.exponential.fragment.25): `exp2(-2.0)` folds
//!   to Mesa's 0.25 and the shader compiles; its words differ from Mesa's in
//!   a cause of its own, the same with the literal `0.25` written out: Mesa
//!   keeps the 16x4 constant `vec4(a, 1, -1, -2)` that two pair operations
//!   read through swizzles in registers (`IADD_IMM.i32 r1, 0x0,
//!   #0x3C003400`), where the walk makes each pair a FAU word;
//! - `all_features_62` (random.all_features.fragment.62): its highp `sign`
//!   and float `!=` of constants fold; the walk stops later, at `sin` of a
//!   computed fp16 lane (fix-fs-transc16's);
//! - `all_features_37` (random.all_features.fragment.37): its `exp2`s of
//!   constant lanes fold (the walk refused the first at the `exp2` arm on
//!   main's tip); the walk stops later, at `log2` of a computed fp16 lane
//!   (fix-fs-transc16's);
//! - `conditionals_{81,86}` (random.conditionals.fragment.81, .86): their
//!   `!=` of constants fold; they stop at the fragment if-lowering
//!   (ControlFlow);
//! - `conditionals_32` (random.conditionals.fragment.32): its `!=` of
//!   constants folds; it stops at a select operand form (FsOperandForm,
//!   "a lane alone first in a sum, a uniform first").
//!
//! The stops named for all_features_62, all_features_37 and
//! conditionals_{32,81,86} are the old walks'; the shader NIR path gives
//! Mesa's words for all five.
//!
//! The pairs are verbatim from the `.qpa` of `tools/mali/deqp-host-measure.sh`
//! (VK-GL-CTS 93bca01, its deqp built with the boards' multiply-add
//! contraction, issue #28603); the references are `tools/mali/deqp_ref.sh
//! --instrument shim`, the `.nir.sha` `tools/mali/nir_refs.sh`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_fs_constbuiltin
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `sqrt` of constant lanes folds: byte-equal.
#[test]
fn fsconstb_exponential_22() {
    mali_ref::assert_matches("deqp_fsconstb_exponential_22");
}

/// `!=` of two constant vectors folds: byte-equal.
#[test]
fn fsconstb_conditionals_35() {
    mali_ref::assert_matches("deqp_fsconstb_conditionals_35");
}

/// `exp2` of a constant folds and the pair compiles; the words of the
/// constant vector's pairs are another cause's (module text).
#[test]
fn fsconstb_exponential_25() {
    if let Err(e) = mali_ref::outcome("deqp_fsconstb_exponential_25") {
        panic!("deqp_fsconstb_exponential_25: refused: {e}");
    }
}

/// The constant `sign` and `!=` fold; byte-equal on the shader NIR path.
/// The old walks' next refusal is a later arm's gap (or Mesa's words).
#[test]
fn fsconstb_all_features_62() {
    if cfg!(mali_snir) {
        mali_ref::assert_matches("deqp_fsconstb_all_features_62");
    } else {
        mali_ref::assert_gap_or_compiles_ref(
            "deqp_fsconstb_all_features_62",
            "arithmetic other than +, -, * and a dot or matrix product",
        );
    }
}

/// The constant `exp2`s fold; byte-equal on the shader NIR path. The old
/// walks' next refusal is a later arm's gap (or Mesa's words).
#[test]
fn fsconstb_all_features_37() {
    if cfg!(mali_snir) {
        mali_ref::assert_matches("deqp_fsconstb_all_features_37");
    } else {
        mali_ref::assert_gap_or_compiles_ref(
            "deqp_fsconstb_all_features_37",
            "arithmetic other than +, -, * and a dot or matrix product",
        );
    }
}

/// The `!=` of constants fold; each is byte-equal on the shader NIR path.
/// The old walks stop each at its next refusal.
#[test]
fn fsconstb_conditionals_next() {
    let pins = [
        ("deqp_fsconstb_conditionals_32", "a fragment shader operand of a form or in a place no reference draws"),
        ("deqp_fsconstb_conditionals_81", "control flow ("),
        ("deqp_fsconstb_conditionals_86", "control flow ("),
    ];
    if cfg!(mali_snir) {
        pins.iter().for_each(|(n, _)| mali_ref::assert_matches(n));
        return;
    }
    let moved: Vec<String> = pins.iter().filter_map(|&(n, text)| mali_ref::refusal_change(n, text)).collect();
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}

/// Every `deqp_fsconstb_*` reference: the lowered ones stay byte-equal,
/// `exponential_25` compiles, the others compile or are refused as a gap,
/// never a back-end defect.
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_fsconstb_", &["exponential_22", "conditionals_35", "exponential_25"], &[]);
}
