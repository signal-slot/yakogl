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
//! `pair_members16`). `init_get_nested_both`'s nine links are one chain
//! since then too: its `mat4` array member is placed in the packed words
//! (vector16.rs `member_words`), all 96 of its words fit the packed table
//! (`MAX_PACKED`), and its 87 compare products are kept (`MAX_CMP_CHAIN`);
//! `init_render_nested`, the same checks in the fragment stage alone, too,
//! and the `array_in_struct` and nested cases of non-zero constants, whose
//! `mat4` and `mat2` array members are placed the same way.
//!
//! A reference that compiles with other words than Mesa's is in
//! [`DIFFERS`]; the step that lifts one makes its test [`assert_matches`]
//! and moves it to [`LOWERED`].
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
/// since before this file: the chain of plan #435 fclane-uapi-lower;
/// the other five since plan #494 fix-ftl-zero-pairs.
const LOWERED: &[&str] = &[
    "iq_struct_in_array",
    "init_get_nested_both",
    "init_render_nested",
    "iq_array_in_struct",
    "iq_nested",
    "ptr_render_array_in_struct",
];

/// The references that compile with other words than Mesa's.
const DIFFERS: &[&str] = &[];

/// Every difference of the compiled pair against the reference; gl_ref.py
/// set the struct members of every draw here.
fn assert_matches(name: &str) {
    let r = mali_ref::Reference::load(&format!("deqp_colbig_{name}"));
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

/// `uniform_api.value.initial.get_uniform.nested_structs_arrays.mat4_mat2_both`:
/// nine member links against 0.0, five `mat4` (two of them an array
/// member's elements) and four `mat2`, one chain of one compare.
#[test]
fn init_get_nested_both() {
    assert_matches("init_get_nested_both");
}

/// `uniform_api.value.initial.render.nested_structs_arrays.mat4_mat2_fragment`:
/// the same chain, the vertex stage without its checks.
#[test]
fn init_render_nested() {
    assert_matches("init_render_nested");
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
