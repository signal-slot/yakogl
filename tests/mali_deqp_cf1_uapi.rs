// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the `tools/mali/testdata/deqp_cf1_uapi_*` references
//! (Mesa 26.2.1 on drm-shim, `tools/mali/deqp_ref.sh`) against the Mali
//! online compiler: dEQP-GLES2 `uniform_api.value.initial.get_uniform`
//! cases whose colour is `vec4(result, result, result, 1.0)`, `result` the
//! product of dEQP's checks of a uniform struct's members against their
//! initial value 0.0. The colour store refused as `MaliError::ColourForm`
//! (CF1 of plan #494 design-colourform-owners).
//!
//! The cause, fixed by plan #494 fix-cf1-uapi-colour: `abs(u - 0.0) < 0.05`
//! reaches the back end as `fabs(f2f16(W))`, with no `fadd`, and
//! `Fs::narrowed_lane` knew a struct member's check only as
//! `fabs(fadd(f2f16(W), -K))`. The chain's selects stayed nested
//! (`bcsel(c2, bcsel(c1, v, 0.0), 0.0)`) and no colour word took them.
//! A check against 0.0 is now a link of the chain (`Fs::link_bare`: all of
//! a link's lanes, and all of a chain's links, are checked against 0.0 or
//! none is), the chain is one compare of Mesa's `fmax` tree
//! (`Fs::chain_tree`, the same association as with other constants), and
//! `pair_members16` joins the `fabs` of a member's two lanes as it joins
//! the `fadd`s: one `fabs` of two lanes, over a `vec2` of the narrowings'
//! halves where the pair falls in two conversions (`MKVEC.v2i16`, then
//! `FMAX.v2f16 r1, r1^.abs.h00, r1^.abs.h11`).
//!
//! | Reference | Case (`value.initial.get_uniform.`) | Links |
//! |---|---|---|
//! | `basic_struct_float_vec4_fragment` | `basic_struct.float_vec4_fragment` | `float`, `vec4` |
//! | `basic_struct_float_vec4_both` | `basic_struct.float_vec4_both` | the same, the varying kept |
//! | `basic_struct_mat4_mat2_fragment` | `basic_struct.mat4_mat2_fragment` | `mat4`, `mat2` |
//! | `basic_struct_mat4_mat2_both` | `basic_struct.mat4_mat2_both` | the same, the varying kept |
//! | `struct_in_array_float_vec4_fragment` | `struct_in_array.float_vec4_fragment` | three structs' `float`, `vec4` |
//! | `struct_in_array_mat4_mat2_fragment` | `struct_in_array.mat4_mat2_fragment` | three structs' `mat4`, `mat2` |
//! | `struct_in_array_mat4_mat2_both` | `struct_in_array.mat4_mat2_both` | the same, the varying kept |
//! | `nested_structs_arrays_float_vec4_fragment` | `nested_structs_arrays.float_vec4_fragment` | nested structs' `float` and `vec4` members and arrays |
//! | `array_in_struct_float_vec4_fragment` | `array_in_struct.float_vec4_fragment` | `float`, `vec4`, `float[3]`, `vec4[3]` |
//!
//! Left refused: a chain of checks against 0.0 that reads a matrix array
//! member (`array_in_struct.mat4_mat2`, `nested_structs_arrays.mat4_mat2`),
//! whose tree was measured other than Mesa's.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_cf1_uapi
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `name` compiles and is byte-equal to its reference in every region, its
/// struct members compared with gl_ref.py's values (the references are
/// drawn with every struct member set, `tools/mali/README-deqp_ref.md`).
fn assert_matches(name: &str) {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

/// A `float` and a `vec4` member; the varying the link folds to 1.0. The
/// `vec4`'s pairs fall in two conversions each (`MKVEC.v2i16`).
#[test]
fn basic_struct_float_vec4_fragment() {
    assert_matches("deqp_cf1_uapi_basic_struct_float_vec4_fragment");
}

/// The same checks in both stages: the select of the varying's lane.
#[test]
fn basic_struct_float_vec4_both() {
    assert_matches("deqp_cf1_uapi_basic_struct_float_vec4_both");
}

/// A `mat4` and a `mat2` member, every column an aligned pair of words.
#[test]
fn basic_struct_mat4_mat2_fragment() {
    assert_matches("deqp_cf1_uapi_basic_struct_mat4_mat2_fragment");
}

/// The same checks in both stages.
#[test]
fn basic_struct_mat4_mat2_both() {
    assert_matches("deqp_cf1_uapi_basic_struct_mat4_mat2_both");
}

/// Three structs of a `float` and a `vec4`: six links.
#[test]
fn struct_in_array_float_vec4_fragment() {
    assert_matches("deqp_cf1_uapi_struct_in_array_float_vec4_fragment");
}

/// Three structs of a `mat4` and a `mat2`: six links.
#[test]
fn struct_in_array_mat4_mat2_fragment() {
    assert_matches("deqp_cf1_uapi_struct_in_array_mat4_mat2_fragment");
}

/// The same checks in both stages.
#[test]
fn struct_in_array_mat4_mat2_both() {
    assert_matches("deqp_cf1_uapi_struct_in_array_mat4_mat2_both");
}

/// Nested structs' `float` and `vec4` members, arrays of them included.
#[test]
fn nested_structs_arrays_float_vec4_fragment() {
    assert_matches("deqp_cf1_uapi_nested_structs_arrays_float_vec4_fragment");
}

/// A `float`, a `vec4` and an array of three of each: eight links.
#[test]
fn array_in_struct_float_vec4_fragment() {
    assert_matches("deqp_cf1_uapi_array_in_struct_float_vec4_fragment");
}
