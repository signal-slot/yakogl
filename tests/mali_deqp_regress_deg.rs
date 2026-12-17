// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against Mesa 26.2.1 for the
//! T6 dEQP-GLES2 regression of the `degrees`/`radians` fragment cases
//! (plan #435, item regress-fsunif-deg): `angle_and_trigonometry.
//! {degrees,radians}.mediump_vec3_fragment` passed in an older T6 campaign
//! and were refused at 750dec0b with the fragment operand text
//! (`MaliError::FsOperandForm`).
//!
//! The `deqp_regdeg_*` references are the dEQP programs of the host run
//! (`$CONNECTED_DEPS_DIR/deqp-es2-programs-*`), drawn with
//! `tools/mali/deqp_ref.sh` (the shim, `--uniform-values`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_regress_deg
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `angle_and_trigonometry.degrees.mediump_vec3_fragment`.
#[test]
fn degrees_mediump_vec3_fs() {
    mali_ref::assert_matches("deqp_regdeg_degrees_mediump_vec3_fs");
}

/// `angle_and_trigonometry.radians.mediump_vec3_fragment`.
#[test]
fn radians_mediump_vec3_fs() {
    mali_ref::assert_matches("deqp_regdeg_radians_mediump_vec3_fs");
}
