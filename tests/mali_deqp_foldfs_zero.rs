// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the fragment walk's 16-bit pair rules on a constant pair
//! of zeros of both signs, fold-audit-fs items 2 and 3, against their Mesa
//! 26.2.1 references (`tools/mali/testdata/foldfs_zero_*`, drawn with
//! `tools/mali/deqp_ref.sh --instrument shim`). nir_opt_algebraic's
//! `fmul(a, 0.0)`, `fmul(a, -0.0)`, `fadd(a, 0.0)` and `fadd(a, -0.0)` each
//! match a constant source whose every lane is that one constant, the sign
//! of a zero checked (nir_search.c), so a pair `(0.0, -0.0)` matches none:
//! Mesa keeps the operation (nir_fs.rs, the pair walk's `Rule`).
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/* `v_w + v_v * vec4(1.5, 2.5, 0.0, -0.0)`: the zw product is kept, an
 * FMA.v2f16 by the FAU word 0x80000000, not the folded 0.0 */
#[test]
fn zero_pair_product() {
    mali_ref::assert_matches("foldfs_zero_mul");
}

/* `(v_v * v_w) + vec4(1.5, 2.5, 0.0, -0.0)`: the zw sum is kept, an
 * FMA.v2f16 with the addend 0x80000000, not the product alone */
#[test]
fn zero_pair_sum() {
    mali_ref::assert_matches("foldfs_zero_add");
}
