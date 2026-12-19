// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the fragment walk's folded unit factor in the
//! tilt-shift step (`tilt_steps`, src/shaderc/online/mali/nir_fs/coords16.rs)
//! against its Mesa 26.2.1 reference (`tools/mali/testdata/foldfs_one1`,
//! drawn with `tools/mali/deqp_ref.sh --instrument shim`). Mesa
//! reassociates `(a * #b) * #c` on the halves lower_precision made and the
//! product `b * c`, rounded once to fp16, can be 1.0: then `fmul(a, 1.0)`
//! is `a` and the tap reads `a` itself.
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/* the mediump step `s = 0.1 * abs(..) / 0.09999`: the half 0x2e66 times
 * the half 10.0 of 1.0 / 0.09999 is 0.999755859375, rounded to the half 1.0
 * (0x3c00), so the tap at `s` reads `abs(..)` itself (the fp32 product,
 * 1.0001, is not 1.0) */
#[test]
fn tilt_folded_one_mediump() {
    mali_ref::assert_matches("foldfs_one1");
}
