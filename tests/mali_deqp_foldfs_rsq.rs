// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the fragment walk's fp16 constant folds of fold-audit-fs
//! items 4 and 6 against their Mesa 26.2.1 references
//! (`tools/mali/testdata/foldfs_rsq_*`, drawn with `tools/mali/deqp_ref.sh
//! --instrument shim`). Mesa folds a mediump constant after
//! lower_precision, on the half the constant rounds to: `inversesqrt` of a
//! constant lane (nir_fs.rs `fold_rsq16`) and the tilt-shift step's
//! product of two constants (nir_fs.rs `tilt_steps`) are folded on the
//! halves, the result rounded once.
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/* `inversesqrt(vec2(1.2, u_v.w))`: the constant lane is 0x3b4d, the frsq
 * of the half 0x3ccd, not 0x3b4e of the fp32 1.2 */
#[test]
fn rsq_const() {
    mali_ref::assert_matches("foldfs_rsq_const");
}

/* the tilt-shift step's `k * s` for k = 1.5 and 3.0 of `s = 0.1 *
 * abs(..) / 0.5`: the halves' product rounded once */
#[test]
fn tilt_step() {
    mali_ref::assert_matches("foldfs_rsq_tilt");
}
