// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn t1() {
    mali_ref::assert_matches("deqp_fmaloc_fma_atan");
}
#[test]
fn t2() {
    mali_ref::assert_matches("deqp_fmaloc_fma_atan2");
}
#[test]
fn t3() {
    mali_ref::assert_matches("deqp_fmares2_k10_atan_highp_vec3");
}
#[test]
fn t4() {
    mali_ref::assert_matches("deqp_fmares2_k10_atan2_highp_vec4");
}
#[test]
fn t5() {
    mali_ref::assert_matches("deqp_fmares2_k10_random_allfeat95");
}
#[test]
fn t6() {
    mali_ref::assert_matches("deqp_kfold_k5_random_trig17_vs");
}
