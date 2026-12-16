// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler's fragment `sin` of a computed
//! fp32 value (plan #494, item fix-fs-transc-chain, issue #28397;
//! `src/shaderc/online/mali/nir_fs/instr_builtin.rs`) against the Mesa
//! 26.2.1 reference of the dEQP case that stopped at it: the kernel of one
//! `sin` reads the fp32 result of the one before it.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_fs_transc_chain
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `dEQP-GLES2.functional.flush_finish.*`: `highp vec4 color = v_coord;`
/// of a mediump varying, then `color = sin(color)` ten times, unrolled.
#[test]
fn flush_finish() {
    mali_ref::assert_matches("deqp_flush_finish");
}

/// The same chain through the `cos` kernel, three deep.
#[test]
fn flush_finish_cos() {
    mali_ref::assert_matches("deqp_flush_finish_cos");
}

/// The same chain through the `log2` kernel, three deep.
#[test]
fn flush_finish_log2() {
    mali_ref::assert_matches("deqp_flush_finish_log2");
}
