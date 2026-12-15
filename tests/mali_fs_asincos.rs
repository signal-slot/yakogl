// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A mediump fragment shader's `asin` and `acos` (plan #494, item
//! fix-fs-asincos; F10 of `docs/notes/mali-arithres-lowering.md`): the walk
//! builds Mesa 26.2.1's `build_asin` whole at fp32 where the front end's
//! expansion ends (`src/shaderc/online/mali/nir_fs/asincos.rs`), so the
//! highp `Fsign` of the argument is no longer the refusal.
//!
//! The references are the dEQP-GLES2 pairs of
//! `operator.angle_and_trigonometry.{asin,acos}` drawn with
//! `tools/mali/deqp_ref.sh --instrument shim` (the `deqp_arith_op_angle_*`
//! scalars, `deqp_fsarx_g_acos_vec2`, and `deqp_asincos_*_mediump_vec3`,
//! the vec3 cases from `tools/cts/deqp-es2-programs.sh`'s program set).
//! Each must get past the walk. What stops it later, if anything, is another
//! item's gap and moves with that item, so it is not named here; a pair that
//! compiles must be byte-equal.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_fs_asincos
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `MaliError::Arithmetic`'s text: the walk's refusal before this item.
const ARITH: &str = "arithmetic other than +, -, * and a dot or matrix product";

/// The references whose walk this item lowers.
const PINNED: &[&str] = &[
    "deqp_arith_op_angle_acos_fs_highp",
    "deqp_arith_op_angle_acos_fs_mediump",
    "deqp_arith_op_angle_asin_fs_highp",
    "deqp_arith_op_angle_asin_fs_mediump",
    "deqp_fsarx_g_acos_vec2",
    "deqp_asincos_asin_mediump_vec3",
    "deqp_asincos_acos_mediump_vec3",
];

/// No pinned reference is refused in the walk: each is byte-equal to its
/// reference, or stopped by a later gap. All that fail are named at once.
#[test]
fn walk_takes_asin_acos() {
    let bad: Vec<String> = PINNED
        .iter()
        .filter_map(|n| match mali_ref::outcome(n) {
            Ok(d) if d.is_empty() => None,
            Ok(d) => Some(format!("{n}: compiles, but differs from its reference:\n{}", d.join("\n"))),
            Err(e) if e.contains(ARITH) || !mali_ref::is_gap(&e) => Some(format!("{n}: {e}")),
            Err(_) => None,
        })
        .collect();
    assert!(bad.is_empty(), "references the walk does not take:\n{}", bad.join("\n"));
}

/// An `asin` whose result is read by arithmetic (not only stored) is not
/// taken: Mesa's fp32 result would meet the mediump product, which no
/// reference draws. It keeps the walk's refusal.
#[test]
fn asin_read_by_arithmetic_is_not_taken() {
    let r = mali_ref::Reference::load("deqp_arith_op_angle_asin_fs_mediump");
    let fs = r.fs.replace("res = asin(in0);", "res = asin(in0) * in0;");
    assert_ne!(fs, r.fs);
    mali_ref::assert_gap_or_compiles(&r.vs, &fs, ARITH);
}
