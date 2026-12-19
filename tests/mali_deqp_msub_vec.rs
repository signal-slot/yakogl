// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the fragment walk's 16-bit lane pairing on the mat3 and
//! mat4 reads of dEQP-GLES2 `indexing.matrix_subscript.*_dynamic_loop_read_fragment`
//! against their Mesa 26.2.1 references (`tools/mali/testdata/msub_vec_*`,
//! drawn with `tools/mali/deqp_ref.sh`, the shim instrument). Each pair is
//! the one dEQP-GLES2 (VK-GL-CTS 93bca01) writes, verbatim.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_msub_vec
//! ```
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/* matrix_subscript.mat3_static_write_dynamic_loop_read_fragment (program
 * b34880a3d735d068): `res += tmp[i]` over a `mat3` of three stores */
#[test]
fn mat3_static_write_dynamic_loop_read() {
    mali_ref::assert_matches("msub_vec_mat3");
}

/* matrix_subscript.mat4_dynamic_loop_write_dynamic_loop_read_fragment
 * (program 6bacfd63651a1ead): `tmp[i] = coords` in one loop, `res += tmp[i]`
 * in the next */
#[test]
fn mat4_dynamic_loop_write_dynamic_loop_read() {
    mali_ref::assert_matches("msub_vec_mat4");
}
