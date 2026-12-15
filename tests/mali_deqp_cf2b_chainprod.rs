// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_cf2b_chainprod_*` (plan #494, item
//! fix-cf2b-chainprod, contract CF2b of design-colourform-owners): dEQP's
//! uniform check `result *= compare_matN(u_var.member, K)` over a struct's
//! `mat4` and `mat2` members, eight (`array_in_struct`) and nine
//! (`nested_structs_arrays`) links, folded to one compare of one `fmax`
//! tree in the association of `Fs::chain_tree` (nir_fs/fs_bool.rs
//! `chain_product`). Both used to refuse as `MaliError::ColourForm` at
//! `chain_product`.
//!
//! Each pair is the dEQP-GLES2 case's verbatim
//! (`uniform_api.info_query.{array_in_struct,nested_structs_arrays}.mat4_mat2_fragment`,
//! VK-GL-CTS 93bca01; the `value.assigned.*` cases of the same shapes
//! differ in their constants only), drawn with `tools/mali/deqp_ref.sh
//! <vert> <frag> tools/mali/testdata/deqp_cf2b_chainprod_<shape>
//! --instrument shim`, that is `gl_ref.py --uniform-values` with every
//! struct member set, so each is compared with the members' values
//! ([`mali_ref::differences_members`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_cf2b_chainprod
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `name` compiles and is byte-equal to its reference in every region, its
/// struct members compared with gl_ref.py's values.
fn assert_matches(name: &str) {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

/// `mat4 m0; mat2 m1; mat4 m2[3]; mat2 m3[3]`: eight links, Mesa's tree
/// `fmax(fmax(fmax(fmax(fmax(fmax(L7, L6), L5), L4), fmax(L3, L2)), fmax(L1, L0))`.
#[test]
fn array_in_struct() {
    assert_matches("deqp_cf2b_chainprod_array_in_struct");
}

/// Nested structs of `mat4`, `mat2`, `mat4[2]` and `mat2` members: nine
/// links, Mesa's tree `fmax(fmax(fmax(fmax(fmax(L8, L7), L6), fmax(L5,
/// L4)), fmax(fmax(L3, L2), fmax(L1, L0)))`.
#[test]
fn nested_structs_arrays() {
    assert_matches("deqp_cf2b_chainprod_nested_structs_arrays");
}
