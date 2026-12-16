// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the `tools/mali/testdata/deqp_cf2b_chainprod_*` references
//! (Mesa 26.2.1 on drm-shim, `tools/mali/deqp_ref.sh --instrument shim`)
//! against the Mali online compiler: dEQP-GLES2 `uniform_api` struct cases
//! with `mat4` and `mat2` members and arrays of them, whose fragment shader
//! checks every member with a chain of compares, `result *=
//! compare_matN(u_var.m, matN(..))`, selected into one colour. The colour
//! store refused them as `MaliError::ColourForm` at `Fs::chain_product` (no
//! chain mask; CF2b of plan #494 design-colourform-owners).
//!
//! Three causes, fixed together by plan #494 fix-cf2b-chainprod:
//!
//! - `Fs::cmp_product` kept the chain of the first `MAX_CMP_CHAIN` products
//!   of compare selects and of none after them. `compare_mat4` makes fifteen
//!   and `compare_mat2` three, so a later `mat2`'s second column was no
//!   product to the table and joined in front of the first, `fmax(c1, c0)`:
//!   no link of `Fs::narrowed_link`, hence no mask. The table now keeps the
//!   latest products (a factor is a product made shortly before its own);
//!   Mesa's tree is `fmax(c0, c1)` for every `mat2`.
//! - `member_words` (nir_fs/vector16.rs) placed no matrix array member, so
//!   `m2[3]` and `m3[3]`'s words were narrowed lane by lane (`FADD.f32
//!   r1.h0, u12.w0, 0x0.neg`) where Mesa converts each aligned pair
//!   (`V2F32_TO_V2F16 r1, u12.w0, u12.w1`, then `FADD_IMM.v2f16`).
//! - It placed the first `MAX_PACKED` words only; the nested struct reads
//!   more, and the words past the table were narrowed alone the same way.
//!
//! The select chain's own limits (`MAX_SEL_LEAVES`, `Fs::chain_tree`'s
//! model) are as they were: these shaders' chains fit them once every link
//! is a link.
//!
//! | Reference | Shaders | Struct |
//! |---|---|---|
//! | `array` | `uniform_api.value.assigned.by_pointer.render.array_in_struct.mat4_mat2_fragment`, verbatim | `mat4`, `mat2`, `mat4[3]`, `mat2[3]` |
//! | `nested` | `...render.nested_structs_arrays.mat4_mat2_fragment`, verbatim | `mat4`, `{mat2, mat4[2], {mat4, mat2}[2]}`, `mat2` |
//! | `array_both` | `array`'s fragment shader with a vertex shader of the same checks, in the form dEQP's `_both` cases write (`v_vtxOut *= compare_..`), constructed | as `array`, in both stages |
//! | `nested_both` | the same of `nested` | as `nested`, in both stages |
//!
//! The vertex shader of `array` and `nested` stores 1.0 to the varying, so
//! the link folds it and the colour is `b2f` of the chain's one mask
//! (`Fs::chain_product`); in the `_both` pairs the varying stays and the
//! colour is its select by the mask (`Fs::chain_fold`). Each reference was
//! drawn with every struct member set (`gl_ref.py --uniform-values`), so
//! each is compared with the members' values
//! (`mali_ref::differences_members`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_cf2b_chainprod
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// [`mali_ref::assert_matches`] of a reference whose struct members
/// gl_ref.py set: its FAU words are compared with the members' values.
fn assert_matches_members(name: &str) {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

/// A struct of `mat4`, `mat2` and arrays of three of each; the varying the
/// link folds to 1.0.
#[test]
fn array() {
    assert_matches_members("deqp_cf2b_chainprod_array");
}

/// The same members in nested structs; the varying the link folds to 1.0.
#[test]
fn nested() {
    assert_matches_members("deqp_cf2b_chainprod_nested");
}

/// `array` with the vertex shader running the same checks.
#[test]
fn array_both() {
    assert_matches_members("deqp_cf2b_chainprod_array_both");
}

/// `nested` with the vertex shader running the same checks.
#[test]
fn nested_both() {
    assert_matches_members("deqp_cf2b_chainprod_nested_both");
}
