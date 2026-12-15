// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler's highp fragment `sign` of a
//! value that is not a constant (plan #494, item fix-fs-hsign;
//! `src/shaderc/online/mali/nir_fs/sign32.rs`) against the Mesa 26.2.1
//! references that stopped at it: Mesa's fp32 sign, `FCMP_OR.f32.lt.f1`
//! pairs and an `FADD.f32` a lane, narrowed at the colour's store.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_fs_hsign
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `dEQP-GLES2.functional.shaders.operator.common_functions.sign.highp_float_fragment`:
/// the scalar pair of a highp varying's lane.
#[test]
fn op_common_sign_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_common_sign_fs_highp");
}

/// `dEQP-GLES2.functional.shaders.operator.common_functions.sign.highp_vec3_fragment`:
/// every lane's `0 < a`, then every lane's `a < 0`, then the sums.
#[test]
fn highpfs_hp_sign_vec3() {
    mali_ref::assert_matches("deqp_highpfs_hp_sign_vec3");
}
