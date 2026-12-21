// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A dEQP-GLES2 vertex shader the Mali online compiler refused with "a
//! varying lane computed from no attribute (a constant or a uniform alone,
//! which Mesa's link moves or rewrites) is not lowered yet"
//! (`MaliError::VaryingNotFromAttribute`; plan #543, item varyconst, issue
//! #11251) for a defect of the old vertex walk, not for a shape it lacks.
//! The pair is the dEQP shader verbatim, the reference
//! `tools/mali/testdata/deqp_sncf2_af_vertex_88` (Mesa 26.2.1's G610
//! drm-shim, `--uniform-values`). `tests/mali_ref` does the compare.
//!
//! * `random.all_features.vertex.88`: the walk folds both of its `if`s, and
//!   `v_color` is `(0.0, -m, 0.25, 0.0)`, lane `y` the attribute `m`. The
//!   walk kept the origins (nir/walk.rs `varying_origins`, `local_origins`)
//!   of the stores of the side a folded `if` drops, so `v_color` stayed
//!   keyed to the dropped `log(log(d + ..))` of uniforms alone, and its
//!   constants were taken as flat beside an interpolated lane. The stores
//!   of a dropped side leave no origin now (`dropped`): Mesa's words, both
//!   stages.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_varyconst
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn all_features_vertex_88() {
    mali_ref::assert_matches("deqp_sncf2_af_vertex_88");
}
