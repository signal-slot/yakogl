// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the fragment walk's unit-factor fold in the tilt-shift
//! step (`tilt_steps`, src/shaderc/online/mali/nir_fs/coords16.rs) against
//! its Mesa 26.2.1 references (`tools/mali/testdata/foldfs_one_*`, drawn
//! with `tools/mali/deqp_ref.sh --instrument shim`). Mesa drops
//! `fmul(a, 1.0)` after lower_precision, on the half the constant rounds
//! to: a mediump factor 1.0001 is the half 1.0 and its product is `a`. The
//! highp control keeps the fp32 1.0001 and its multiply.
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/* mediump `1.0001 * s` of the step `s = 0.1 * abs(..) / 0.5`: the factor
 * rounds to 0x3c00, the tap reads `s` itself */
#[test]
fn tilt_one_mediump() {
    mali_ref::assert_matches("foldfs_one_mp");
}

/* the highp step `1.0001 * s` of the same coordinate, as the colour: the
 * fp32 1.0001 is not 1.0, the multiply stays (FAU 0x3f800347) */
#[test]
fn tilt_one_highp() {
    mali_ref::assert_matches("foldfs_one_hp");
}
