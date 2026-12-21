// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES2 vertex shaders the Mali online compiler refused with "a
//! varying lane computed from no attribute (a constant or a uniform alone,
//! which Mesa's link moves or rewrites) is not lowered yet"
//! (`MaliError::VaryingNotFromAttribute`; plan #543, item varyconst, issue
//! #11251) for a defect of the old vertex walk, not for a shape it lacks.
//! The pairs are the dEQP shaders verbatim (the program set of
//! tools/cts/deqp-es2-programs.sh), the references
//! `tools/mali/testdata/deqp_varyconst_*` drawn with `tools/mali/deqp_ref.sh
//! --instrument shim` (Mesa 26.2.1's G610 drm-shim, `--uniform-values`).
//! `tests/mali_ref` does the compare.
//!
//! * `random.all_features.vertex.88` (`allfeat_vs_88`): the walk folds both
//!   of its `if`s, and `v_color` is `(0.0, -m, 0.25, 0.0)`, lane `y` the
//!   attribute `m`. The walk kept the origins (nir/walk.rs
//!   `varying_origins`, `local_origins`) of the stores of the side a folded
//!   `if` drops, so `v_color` stayed keyed to the dropped
//!   `log(log(d + ..))` of uniforms alone, and its constants were taken as
//!   flat beside an interpolated lane. A folded `if` leaves the origins of
//!   the side it keeps (`folded_origins`): Mesa's words, both stages.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_varyconst
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references the compiler makes byte-equal, without the
/// `deqp_varyconst_` prefix.
const LOWERED: &[&str] = &["allfeat_vs_88"];

/// The references that compile with other words than Mesa's.
const DIFFERS: &[&str] = &[];

#[test]
fn allfeat_vs_88() {
    mali_ref::assert_matches("deqp_varyconst_allfeat_vs_88");
}

/// The contract of every `deqp_varyconst_*` reference
/// (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_varyconst_", LOWERED, DIFFERS);
}
