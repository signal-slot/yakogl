// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_colbig_*` (plan #435 item
//! fcfp16-refs, commit 426e8dc77): the `uniform_api` struct-member check
//! chains of mat4 and mat2 members that were refused as "a fragment colour
//! of more than 255 vectorised operations and operands" (COLOUR_TOO_LARGE).
//! Each pair is verbatim from the `.qpa` of `deqp-gles2` (VK-GL-CTS
//! 93bca01); each reference was drawn with `tools/mali/deqp_ref.sh`
//! (Mesa 26.2.1's G610 drm-shim, `--uniform-values`, struct members set).
//!
//! The `initial` cases check every member against 0.0: `a - 0.0` is
//! `fadd(a, -0.0)`, which Mesa folds, so each check is the narrowed lane's
//! own `fabs`, two of one narrowing one `FMAX.v2f16 r, r.abs.h00, r.abs.h11`
//! (plan #494 fix-ftl-zero-pairs, fs_bool.rs `narrowed_lane`, vector16.rs
//! `pair_members16`).
//!
//! A reference the compiler refuses is pinned at its refusal, one that
//! compiles with other words than Mesa's is in [`DIFFERS`]; the step that
//! lifts one makes its test [`assert_matches`] and moves it to [`LOWERED`].
//! `contract` checks every `deqp_colbig_*` reference on disk
//! (`mali_ref::assert_contract_with`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_colbig
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references that compile byte-equal, without the `deqp_colbig_`
/// prefix. `iq_struct_in_array` (its six links of non-zero constants)
/// since before this file: the chain of plan #435 fclane-uapi-lower.
const LOWERED: &[&str] = &["iq_struct_in_array"];

/// The references that compile with other words than Mesa's.
/// `init_get_nested_both`: its nine member links are not one chain (the
/// sixth, `ms2[0].mss1`, is a `mat2` whose tree has its columns the other
/// way round, which `Fs::narrowed_link` does not take), the `mat4` array
/// member `ms1` is not placed in the packed words (vector16.rs
/// `member_words`), and the struct's 96 words are more than `MAX_PACKED`.
const DIFFERS: &[&str] = &["init_get_nested_both"];

/// The refusal the struct-member chain of a fragment-only check has once it
/// is no longer too large (the same shader with non-zero constants has it).
const COLOUR_LANE: &str = "a gl_FragColor lane other than the varying's own lane or a constant";

/// Every difference of the compiled pair against the reference; gl_ref.py
/// set the struct members of every draw here.
fn assert_matches(name: &str) {
    let r = mali_ref::Reference::load(&format!("deqp_colbig_{name}"));
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

/// `uniform_api.value.initial.get_uniform.nested_structs_arrays.mat4_mat2_both`:
/// compiles ([`DIFFERS`]); the vertex stage is byte-equal.
#[test]
fn init_get_nested_both() {
    let r = mali_ref::Reference::load("deqp_colbig_init_get_nested_both");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.iter().all(|l| l.starts_with("fs")), "the vertex stage differs:\n{}", d.join("\n"));
}

/// The step that makes `init_get_nested_both` byte-equal.
#[test]
#[ignore = "compiles with other words; see DIFFERS"]
fn init_get_nested_both_matches() {
    assert_matches("init_get_nested_both");
}

/// `uniform_api.value.initial.render.nested_structs_arrays.mat4_mat2_fragment`.
#[test]
fn init_render_nested() {
    mali_ref::assert_refused_ref("deqp_colbig_init_render_nested", COLOUR_LANE);
}

/// Each of [`LOWERED`] byte-equal; every other reference compiles or is
/// refused as a gap.
#[test]
fn contract() {
    let outcome = |name: &str| {
        let r = mali_ref::Reference::load(name);
        mali_ref::compile_pair(&r.vs, &r.fs).map(|pair| mali_ref::differences_members(&r, &pair, true))
    };
    mali_ref::assert_contract_with("deqp_colbig_", LOWERED, DIFFERS, outcome);
}
