// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The exact widths of a fragment stage the GLSL passes rewrote (plan #494,
//! item fix-glsl-lane-widths), against the Mesa 26.2.1 drm-shim references
//! `tools/mali/testdata/deqp_lanewidths_*`.
//!
//! glsl.rs `run` built every fragment stage it rewrote (a reassociated
//! constant product, a run-time index ladder, a -0.0 compare) with an
//! empty lane table, so `width_of` (nir_fs/layout.rs) read the blanket
//! four lanes for a scalar built-in or value there, where the stage the
//! passes left alone has its exact width (`ir::Module::lanes_of`). It now
//! carries the front end's width of every instruction the passes left as
//! it was, through `ilt_trees`'s renumbering too, by the rule a vertex
//! stage already had; 0 for one they rewrote or added.
//!
//! - `reduced`: `shaders.random.all_features.fragment.9` reduced to the
//!   lines that keep it refused before (builtin16's pair check,
//!   nir_fs/fold.rs, `MaliError::Arithmetic`) and compiled after;
//!   byte-equal to Mesa's.
//! - `frag9`: `shaders.random.all_features.fragment.9` verbatim. It
//!   compiles now and its fragment program is Mesa's; its vertex shader
//!   differs (the FAU word after the attribute words, and 20 varying words
//!   against Mesa's 15), a difference of the vertex stage this item does
//!   not touch: `differs` in the contract.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_glsl_lane_widths
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references that compile byte-equal.
const MATCHED: &[&str] = &["reduced"];

/// The references that compile with a difference outside the fragment
/// program.
const DIFFERS: &[&str] = &["frag9"];

#[test]
fn reduced_all_features_fragment_9_is_mesa_s() {
    mali_ref::assert_matches("deqp_lanewidths_reduced");
}

/// all_features.fragment.9 compiles, and every difference left is in the
/// vertex stage: its fragment program is Mesa's.
#[test]
fn all_features_fragment_9_fragment_program_is_mesa_s() {
    let d = mali_ref::outcome("deqp_lanewidths_frag9").unwrap_or_else(|e| panic!("refused: {e}"));
    let fs: Vec<&String> = d.iter().filter(|m| m.starts_with("fs")).collect();
    assert!(fs.is_empty(), "the fragment program differs:\n{fs:?}");
}

#[test]
fn contract() {
    mali_ref::assert_contract("deqp_lanewidths_", MATCHED, DIFFERS);
}
