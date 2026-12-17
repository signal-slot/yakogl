// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fclane4_uapi_*` (plan #435, items
//! fclane-uapi-samp-refs and fclane4-uapi-test): the dEQP-GLES2
//! `uniform_api` shapes with a struct holding a sampler, and
//! `uniform_api.random.13`.
//!
//! Each reference was drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tools/mali/testdata/deqp_fclane4_uapi_<shape> --instrument shim` and
//! `gl_ref.py --uniform-values` (`tools/mali/README-deqp_ref.md`), so each
//! is compared with the members' values ([`mali_ref::differences_members`]).
//! A reference the compiler does not yet reproduce has an ignored test with
//! the refusal or the first difference quoted; a lowering removes the
//! `ignore`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fclane4_uapi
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

#[test]
#[ignore = "refused: Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet (MaliError::ColourForm)"]
fn uapi_basic_struct_samp() {
    assert_matches("deqp_fclane4_uapi_basic_struct_samp");
}

#[test]
#[ignore = "refused: Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet (MaliError::ColourForm)"]
fn uapi_nested_structs_samp() {
    assert_matches("deqp_fclane4_uapi_nested_structs_samp");
}

#[test]
#[ignore = "refused: Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet (MaliError::ColourForm)"]
fn uapi_struct_in_array_samp() {
    assert_matches("deqp_fclane4_uapi_struct_in_array_samp");
}

#[test]
#[ignore = "refused: Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet (MaliError::ColourForm)"]
fn uapi_random_13() {
    assert_matches("deqp_fclane4_uapi_random_13");
}
