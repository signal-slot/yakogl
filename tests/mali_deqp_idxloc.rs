// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mesa 26.2.1 references of the dEQP-GLES2 `shaders.indexing.*` cases
//! whose first refusal is a loop text and which index a local array, a
//! vector, a matrix, a uniform or a varying array at the loop's counter
//! (steps S2, S7 and S11 of `docs/notes/mali-loops-lowering.md`; plan #387
//! item idxloc-ref), and the four `struct` loops of S7. One reference per
//! shape of `docs/notes/mali-deqp-idxloc.md`, for a type no
//! `deqp_loops*_idx_*` reference covers. Each was drawn on Mesa's drm-shim
//! with `tools/mali/deqp_ref.sh --instrument shim`; the sources are rebuilt
//! from the dEQP generators (`es2fShaderIndexingTests.cpp`,
//! `es2fShaderStructTests.cpp`), as each `.license` says.
//!
//! [`matched`] byte-compares [`MATCHED`]. `contract` checks every
//! `deqp_idxloc_*` reference on disk (`mali_ref::assert_contract`): each of
//! [`MATCHED`] stays byte-equal, each of [`DIFFERS`] keeps compiling, and every
//! other one compiles or is refused as a gap, never a back-end defect or a
//! panic. The note gives the refusal measured after the loop (the loop folded
//! by hand) per shape. The lowering that lifts one moves it to [`MATCHED`] in
//! the same commit. Mesa keeps a loop in eight of them (`fs_tmp_float_cd`,
//! `fs_vec2_dl_static`, `fs_vec3_component_dl`, `vs_vec3_dl_component` and
//! the four `fs_struct_*`): those carry the pass counter the walk adds, so
//! compare them with `CapEdit` as `tests/mali_deqp_loops.rs` says; the other
//! ten have no loop in Mesa's words and are plain
//! [`mali_ref::assert_matches`]. `fs_struct_uni_nested_array` has
//! struct-member uniforms: its compare needs its name in `mali_ref`'s
//! `STRUCT_VALUES`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_idxloc
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// References whose pair compiles and matches Mesa's words byte for byte
/// (`mali_ref::assert_matches`). `fs_tmp_vec3_sl_dl`: a mediump loop that
/// reads a local array by its counter under a run-time bound, unrolled by
/// the array's length (nir_fs.rs `read_trips`; docs/notes/mali-deqp-loops.md
/// section 15). `fs_tmp_vec2_dl_sl`: its second fp16 `FMA` took its
/// operands in the other order until the pair's `fmul(#a, fmul(b, #c))` was
/// reassociated as nir_opt_algebraic.py:2406 does, the folded constant
/// first (nir_fs.rs `walk_nodes`; plan #387 mali-train-fsunires, step FR1).
/// `vs_var_float_dl_s`: `coords = coords * 0.5` at fp16, each pass's
/// constants folded and `var[2]`, `var[3]` one two-lane product (nir.rs
/// `vs_chain16`, `vectorize_cprod16`; docs/notes/mali-deqp-constop.md
/// section 17).
/// `fs_uni_vec3`: a mediump `vec3` uniform array read by the counter, its
/// last two passes and the one past the end flattened by Mesa's count of
/// vector operations (nir_fs.rs `Fs::uni_vec16`;
/// docs/notes/mali-deqp-uniarray.md section 17).
const MATCHED: &[&str] =
    &["fs_tmp_vec3_sl_dl", "fs_tmp_vec2_dl_sl", "vs_var_float_dl_s", "fs_uni_vec3", "vs_tmp_vec2_dl_sl"];

fn refusal(name: &str) -> Result<(), String> {
    let r = mali_ref::Reference::load(&format!("deqp_idxloc_{name}"));
    mali_ref::compile_pair(&r.vs, &r.fs).map(|_| ())
}

/// The contract of every `deqp_idxloc_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_idxloc_", MATCHED, DIFFERS);
}

/// References that compile at the tip with other words than Mesa's.
/// `vs_vec3_dl_component` (plan #402
/// `lower-vsloop4`, the VL4-D form of `docs/notes/mali-deqp-vsloop4.md`):
/// Mesa's instructions with the kept-loop cap's (`vs.varying` 36 words
/// ours, 33 Mesa's), some of them in another order, as
/// `deqp_vsloop4_idx_vec3_dl_direct`. `fs_vec2_dl_static` keeps its loop
/// as Mesa does (plan #377 `lower-loopundef`): Mesa's words with the
/// kept-loop cap's, compared with its `CapEdit`s in
/// `tests/mali_deqp_loopundef.rs`.
const DIFFERS: &[&str] = &["fs_vec2_dl_static", "vs_vec3_dl_component"];

#[test]
fn matched() {
    for name in MATCHED {
        mali_ref::assert_matches(&format!("deqp_idxloc_{name}"));
    }
}

#[test]
fn matched_compile() {
    for name in MATCHED {
        refusal(name).unwrap_or_else(|e| panic!("{name} is MATCHED but is refused: {e}"));
    }
}
