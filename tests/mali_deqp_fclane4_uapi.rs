// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fclane4_uapi_*` (plan #435, item
//! fclane-uapi-samp-refs): dEQP-GLES2 `uniform_api` shapes with samplers.
//! Each reference is compared with the members' values
//! ([`mali_ref::differences_members`]).
//!
//! None is byte-equal yet: every pair is refused with the colour-lane text
//! (`MaliError::ColourForm`). Each test is ignored with the refusal quoted,
//! and `refusals_pinned` (which runs) asserts each exact refusal and names
//! every one that moved; a lowering removes the `ignore` and the name from
//! `REFUSED` together.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fclane4_uapi
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `name` compiles and is byte-equal to its reference in every region.
fn assert_matches(name: &str) {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

#[test]
#[ignore = "refused: Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet"]
fn uapi_basic_struct_samp() {
    assert_matches("deqp_fclane4_uapi_basic_struct_samp");
}

#[test]
#[ignore = "refused: Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet"]
fn uapi_nested_structs_samp() {
    assert_matches("deqp_fclane4_uapi_nested_structs_samp");
}

#[test]
#[ignore = "refused: Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet"]
fn uapi_struct_in_array_samp() {
    assert_matches("deqp_fclane4_uapi_struct_in_array_samp");
}

#[test]
#[ignore = "refused: Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet"]
fn uapi_random_13() {
    assert_matches("deqp_fclane4_uapi_random_13");
}

/// The references still refused, and the refusal each gives.
const REFUSED: [&str; 4] = [
    "deqp_fclane4_uapi_basic_struct_samp",
    "deqp_fclane4_uapi_nested_structs_samp",
    "deqp_fclane4_uapi_struct_in_array_samp",
    "deqp_fclane4_uapi_random_13",
];

#[test]
fn refusals_pinned() {
    let want = "Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";
    let mut moved = Vec::new();
    for name in REFUSED {
        let r = mali_ref::Reference::load(name);
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Err(e) if e.to_string() == want => {}
            Err(e) => moved.push(format!("{name}: now refused with: {e}")),
            Ok(_) => moved.push(format!("{name}: now compiles; move it to a plain test")),
        }
    }
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}
