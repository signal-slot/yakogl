// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali compiler against the `deqp_res_runtime_index_*`
//! references (Mesa 26.2.1, `tools/mali/testdata/`;
//! `docs/notes/mali-deqp-uniarray.md` sections 13, 15 and 17): the uniarray
//! shape `runtime_index`, a uniform array read at a run-time index.
//! Sub-shape A is `shaders.indexing.uniform_array.float_dynamic_read_vertex`.
//! Sub-shape B is `{float,vec2,vec3,vec4}_dynamic_loop_read_{fragment,vertex}`,
//! `for (int i = 0; i < ui_four; i++) res += u_arr[i];`, which Mesa unrolls
//! by the array's length behind a guard per pass, with one pass past the
//! end. Its fragment `float`, `vec3` and `vec4` references are
//! `deqp_loops2_fs_idx_uni_float`, `deqp_idxloc_fs_uni_vec3` and
//! `deqp_loops2_fs_idx_uni_vec4` (compared in `tests/mali_deqp_loops2.rs`
//! and `tests/mali_deqp_idxloc.rs` too); the `vec2` one and the four vertex
//! ones are this prefix's.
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

/// `vec2_dynamic_loop_read_fragment`: the passes 2, 3 and the one past the
/// end flattened by the front end's peephole, which counts a vector
/// operation once a pair of fp16 lanes (nir_fs.rs `Fs::uni_vec16`), the
/// passes 0 and 1 kept as branches; their phis one `vec2` each
/// (`pair_phis16`: `MOV.i32.reconverge r0, u2.w0`).
#[test]
fn vec2_loop_fs() {
    mali_ref::assert_matches("deqp_res_runtime_index_vec2_dyn_fs");
}

/// The other fragment loop reads: `float` (pass 3 kept, no uniform read in
/// the front end's peephole), `vec3` and `vec4` (pass 2 kept: it counts 10).
#[test]
fn loop_fs_float_vec3_vec4() {
    for name in ["deqp_loops2_fs_idx_uni_float", "deqp_idxloc_fs_uni_vec3", "deqp_loops2_fs_idx_uni_vec4"] {
        mali_ref::assert_matches(name);
    }
}

/// `vec2_dynamic_loop_read_vertex`: the vertex walk's guarded unroll (nir.rs
/// `VsLadder`), the same ladder in the varying program; the position
/// program has none of it.
#[test]
fn vec2_loop_vs() {
    mali_ref::assert_matches("deqp_res_runtime_index_vec2_dyn_vs");
}

/// `float_dynamic_loop_read_vertex`, `vec3_dynamic_loop_read_vertex` and
/// `vec4_dynamic_loop_read_vertex`.
#[test]
fn loop_vs_float_vec3_vec4() {
    for name in [
        "deqp_res_runtime_index_float_loopdyn_vs",
        "deqp_res_runtime_index_vec3_dyn_vs",
        "deqp_res_runtime_index_vec4_dyn_vs",
    ] {
        mali_ref::assert_matches(name);
    }
}
