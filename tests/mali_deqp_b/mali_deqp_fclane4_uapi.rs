// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fclane4_uapi_*` (plan #435, item
//! fclane-uapi-samp-refs): dEQP-GLES2 `uniform_api` shapes with samplers.
//! Each reference is compared with the members' values
//! ([`mali_ref::differences_members`]).
//!
//! Each test the compiler does not make byte-equal is ignored with its
//! refusal quoted. `contract` (which runs) checks every
//! `deqp_fclane4_uapi_*` reference on disk (`mali_ref::assert_contract_with`):
//! each compiles or is refused as a gap, never a back-end defect or a
//! panic, and one that gets better is printed, not a failure. A lowering
//! that makes one byte-equal removes its `ignore` and lists it in
//! `MATCHED`.
//!
//! On the shader NIR path (`cfg(mali_snir)`, the default Mali build) the
//! references of [`SNIR_MATCHED`] compile byte-equal to Mesa's: their tests
//! run there and `contract` keeps them byte-equal. What this file says of
//! them as refused or as compiling to other words is the old walks'
//! (`mali-old-walks`), which the ignores and lists under
//! `cfg(not(mali_snir))` hold.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_b mali_deqp_fclane4_uapi::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// `name` compiles and is byte-equal to its reference in every region.
fn assert_matches(name: &str) {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "old walks: refused: Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet"
)]
fn uapi_basic_struct_samp() {
    assert_matches("deqp_fclane4_uapi_basic_struct_samp");
}

#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "old walks: refused: Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet"
)]
fn uapi_nested_structs_samp() {
    assert_matches("deqp_fclane4_uapi_nested_structs_samp");
}

#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "old walks: refused: Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet"
)]
fn uapi_struct_in_array_samp() {
    assert_matches("deqp_fclane4_uapi_struct_in_array_samp");
}

#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "old walks: refused: Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet"
)]
fn uapi_random_13() {
    assert_matches("deqp_fclane4_uapi_random_13");
}

/// The references the compiler makes byte-equal.
const MATCHED: &[&str] = &[];

/// The references the shader NIR path (`cfg(mali_snir)`, the default Mali
/// build) compiles byte-equal to Mesa's and the old walks
/// (`mali-old-walks`) do not: their tests are ignored on the old walks only.
const SNIR_MATCHED: &[&str] = &[
    "deqp_fclane4_uapi_basic_struct_samp",
    "deqp_fclane4_uapi_nested_structs_samp",
    "deqp_fclane4_uapi_random_13",
    "deqp_fclane4_uapi_struct_in_array_samp",
];

/// [`MATCHED`], and [`SNIR_MATCHED`] on the shader NIR path.
fn matched() -> Vec<&'static str> {
    let mut v = MATCHED.to_vec();
    if cfg!(mali_snir) {
        v.extend_from_slice(SNIR_MATCHED);
    }
    v
}

/// The contract of every `deqp_fclane4_uapi_*` reference, compared with the
/// members' values.
#[test]
fn contract() {
    mali_ref::assert_contract_with("deqp_fclane4_uapi_", &matched(), &[], |name| {
        let r = mali_ref::Reference::load(name);
        mali_ref::compile_pair(&r.vs, &r.fs).map(|pair| mali_ref::differences_members(&r, &pair, true))
    });
}
