// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali compiler against the `deqp_res_runtime_index_*`
//! references (Mesa 26.2.1, `tools/mali/testdata/`;
//! `docs/notes/mali-deqp-uniarray.md` section "runtime_index"): the uniarray
//! shape `runtime_index`, a uniform array read at a run-time index.
//! Sub-shape A is `shaders.indexing.uniform_array.float_dynamic_read_vertex`;
//! sub-shape B, `{float,vec2,vec3,vec4}_dynamic_loop_read_{fragment,vertex}`,
//! is the kept-loop form and is pinned in `tests/mali_deqp_loops2.rs` and
//! `tests/mali_deqp_idxloc.rs` (the note says what is left).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_uniarr_dyn
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The vertex walk's fp16 float element at a mediump int's index (nir.rs
/// `uniform_idx16`, a word an element as a vec2's): `LSHIFT_OR.i32` by 2,
/// `IADD_IMM.i32` of the array's byte offset and `LD_PKA.i16` sunk to its
/// first reader, as the vec2 form's `LD_PKA.i32` (`dyn_vec2_vs` of
/// `tests/mali_deqp_uniarray.rs`).
#[test]
fn float_dyn_vs() {
    mali_ref::assert_matches("deqp_res_runtime_index_float_dyn_vs");
}
