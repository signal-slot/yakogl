// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali online compiler against the Mesa 26.2.1 references
//! `tools/mali/testdata/deqp_colbig_*` (plan #435, item fcfp16-refs): dEQP's
//! `uniform_api` struct cases with a `mat4` and a `mat2` member, whose
//! fragment colour was refused as "more than 255 vectorised operations and
//! operands" (`FragmentTooLarge`). `tests/mali_ref` does the compare; the
//! struct members' uniforms are set as gl_ref.py set them.
//!
//! `contract` checks every `deqp_colbig_*` reference on disk
//! (`mali_ref::assert_contract_with`): each of [`LOWERED`] stays byte-equal,
//! each of [`DIFFERS`] (compiles with other words than Mesa's) keeps
//! compiling, and every other one compiles or is refused as a gap, never a
//! back-end defect or a panic. `not_too_large` checks that none of them is
//! refused for its size again (plan #494, item fix-ftl-zero-pairs: a member
//! lane that checks ±0.0 no longer splits its vector's pairs, nir_fs/
//! vector16.rs `pair_members16`); the refusals left are the select chain's
//! (`ColourForm`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_colbig
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references that are byte-equal to Mesa's, without the `deqp_colbig_`
/// prefix. `uniform_api.info_query.struct_in_array.mat4_mat2_fragment`.
const LOWERED: &[&str] = &["iq_struct_in_array"];

/// The references that compile with other words than Mesa's (hazards).
/// `uniform_api.value.initial.get_uniform.nested_structs_arrays.mat4_mat2_both`:
/// it compiles since fix-ftl-zero-pairs, with more words than Mesa's and
/// the two struct arrays' words in another order in the FAU.
const DIFFERS: &[&str] = &["init_get_nested_both"];

/// The refusal for the fragment colour's size.
const TOO_LARGE: &str = "more than 255 vectorised operations";

fn outcome(name: &str) -> mali_ref::Outcome {
    let r = mali_ref::Reference::load(name);
    mali_ref::compile_pair(&r.vs, &r.fs).map(|pair| mali_ref::differences_members(&r, &pair, true))
}

/// The contract of every `deqp_colbig_*` reference.
#[test]
fn contract() {
    mali_ref::assert_contract_with("deqp_colbig_", LOWERED, DIFFERS, outcome);
}

/// No `deqp_colbig_*` reference is refused for its size.
#[test]
fn not_too_large() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut bad = Vec::new();
    for e in std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let file = e.unwrap_or_else(|e| panic!("{}: {e}", dir.display())).file_name();
        let Some(name) = file.to_str().and_then(|f| f.strip_suffix(".expect.json")) else { continue };
        if !name.starts_with("deqp_colbig_") {
            continue;
        }
        if let Err(text) = outcome(name) {
            if text.contains(TOO_LARGE) {
                bad.push(format!("{name}: {text}"));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// `uniform_api.info_query.struct_in_array.mat4_mat2_fragment`.
#[test]
fn iq_struct_in_array() {
    let d = outcome("deqp_colbig_iq_struct_in_array").unwrap_or_else(|e| panic!("the pair is refused: {e}"));
    assert!(d.is_empty(), "differs from its reference:\n{}", d.join("\n"));
}

/// `uniform_api.value.initial.get_uniform.nested_structs_arrays.mat4_mat2_both`:
/// the pair compiles ([`DIFFERS`]).
#[test]
fn init_get_nested_both() {
    assert!(outcome("deqp_colbig_init_get_nested_both").is_ok());
}
