// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fclane3_uapi_*` (plan #435, items
//! fclane-refs-uapi and fclane-uapi-lower): the dEQP-GLES2 `uniform_api`
//! shapes the compiler refused with the colour-lane text
//! (`MaliError::ColourForm`) that `tests/mali_deqp_b/mali_deqp_fclane2.rs` does not
//! cover. The shader pairs are verbatim from the host measure's .qpa:
//!
//! - `mat_array`: `uniform_api.info_query.basic_array.mat4_fragment`
//!   (`mediump mat4 u_var[3]`, every element compared with constants);
//! - `mat_struct`: `uniform_api.info_query.basic_struct.mat4_mat2_fragment`
//!   (`struct { mat4 m0; mat2 m1; }`);
//! - `unused_elems`: `uniform_api.info_query.unused_uniforms.float_vec4_fragment`
//!   (a struct of which `m0` and `m3[1]` are read);
//! - `sampler_array_bvec`: `uniform_api.random.0` (two look-ups of a
//!   `sampler2D[2]` beside a `bvec4`, the varying kept);
//! - `mixed_scalar_struct`: `uniform_api.random.20` (eight masks: int,
//!   bool, struct and plain matrix compares);
//! - `mat_int_array_elems`: `uniform_api.random.34` (mat3, mat2, `int[4]`
//!   and `ivec2[2]` array elements);
//! - `sampler_struct_bvec_arrays`: `uniform_api.random.47` (a sampler2D, a
//!   struct with an int array, `bvec4` array elements);
//! - `struct_bvec_mat_arrays`: `uniform_api.random.4` (a struct, a `bvec4[4]`
//!   element, a `mat3[2]` element, a mat4);
//! - `unused_mat4_mat2`: `uniform_api.info_query.unused_uniforms.mat4_mat2_fragment`
//!   (a struct of which `m0` and `m3[1]` are read).
//!
//! Each reference was drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tools/mali/testdata/deqp_fclane3_uapi_<shape> --instrument shim`, that is
//! `gl_ref.py --uniform-values` with every struct member set
//! (`tools/mali/README-deqp_ref.md`), so each is compared with the members'
//! values ([`mali_ref::differences_members`]).
//!
//! The struct shapes (step A of the uniform_api lowering: a chain of
//! checks of float struct members, nir_fs.rs `pair_members16`) are
//! byte-equal and their tests run (`MATCHED`), and so is `mat_array` (the
//! next step: a chain of a plain `mat4` array's elements checked against
//! constants, nir_fs.rs `LINK_ARR_MAT4` on `bool_colour`'s route, each
//! `compare_vec4`'s product after its own calls, `call_returns`);
//! `mat_int_array_elems` is byte-equal too since plan #494 fix-cf2a-mixmask,
//! and so is `unused_mat4_mat2` (all in `MATCHED`). The others
//! (`SNIR_MATCHED`) are byte-equal on the shader NIR path (`cfg(mali_snir)`,
//! the default Mali build), where their tests run. The old walks
//! (`mali-old-walks`) refuse them: there each test is ignored with its
//! refusal quoted, and `refusals_pinned` asserts each one's exact current
//! refusal and names every one that moved. A lowering of a reference a build
//! refuses removes the `ignore` and moves it from `REFUSALS` to `MATCHED`
//! together (or, while it compiles to other words, to `DIFFERS`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_b mali_deqp_fclane3_uapi::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// `name` compiles and is byte-equal to its reference in every region, its
/// struct members compared with gl_ref.py's values.
fn assert_matches(name: &str) {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

/// 80 words: per element four columns, each two `FADD_IMM.v2f16` of a
/// column's fp16 pairs and its constants then three `FMAX.v2f16` (the
/// `.abs` halves, `fmax(fmax(w, z), fmax(x, y))`), the column joins
/// `fmax(fmax(c3, c2), fmax(c0, c1))` after the fourth, the elements'
/// `fmax(fmax(e2, e1), e0)` and one `FCMP_OR.v2f16.lt.f1` against 0.05.
#[test]
fn uapi_mat_array() {
    assert_matches("deqp_fclane3_uapi_mat_array");
}

#[test]
fn uapi_mat_struct() {
    assert_matches("deqp_fclane3_uapi_mat_struct");
}

#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "old walks: refused: a gl_FragColor lane other than the varying's own lane or a constant; pinned by refusals_pinned"
)]
fn uapi_mixed_scalar_struct() {
    assert_matches("deqp_fclane3_uapi_mixed_scalar_struct");
}

#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "old walks: refused: a gl_FragColor lane other than the varying's own lane or a constant; pinned by refusals_pinned"
)]
fn uapi_sampler_array_bvec() {
    assert_matches("deqp_fclane3_uapi_sampler_array_bvec");
}

#[test]
fn uapi_unused_elems() {
    assert_matches("deqp_fclane3_uapi_unused_elems");
}

/// Byte-equal since plan #494 fix-cf2a-mixmask: the product's masks pair as
/// in the program that keeps the varying (`Fs::mix_start`), and the
/// arrangement `mat3`, `mat2`, int, `vec3`, int is measured
/// (`Fs::mix_measured`; tests/mali_deqp_a/mali_deqp_cf2a_mixmask.rs `random34`).
#[test]
fn uapi_mat_int_array_elems() {
    assert_matches("deqp_fclane3_uapi_mat_int_array_elems");
}

#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "old walks: refused: a gl_FragColor lane other than the varying's own lane or a constant; pinned by refusals_pinned"
)]
fn uapi_sampler_struct_bvec_arrays() {
    assert_matches("deqp_fclane3_uapi_sampler_struct_bvec_arrays");
}

#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "old walks: refused: a gl_FragColor lane other than the varying's own lane or a constant; pinned by refusals_pinned"
)]
fn uapi_struct_bvec_mat_arrays() {
    assert_matches("deqp_fclane3_uapi_struct_bvec_mat_arrays");
}

#[test]
fn uapi_unused_mat4_mat2() {
    assert_matches("deqp_fclane3_uapi_unused_mat4_mat2");
}

const COLOUR_FORM: &str =
    "Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";

/// Every reference the old walks refuse and the refusal they give it (their
/// tests are ignored there; byte-equal on the shader NIR path).
const REFUSALS: &[(&str, &str)] = &[
    ("deqp_fclane3_uapi_mixed_scalar_struct", COLOUR_FORM),
    ("deqp_fclane3_uapi_sampler_array_bvec", COLOUR_FORM),
    ("deqp_fclane3_uapi_sampler_struct_bvec_arrays", COLOUR_FORM),
    ("deqp_fclane3_uapi_struct_bvec_mat_arrays", COLOUR_FORM),
];

/// The references that compile byte-equal to Mesa's (their tests run).
const MATCHED: &[&str] = &[
    "deqp_fclane3_uapi_mat_array",
    "deqp_fclane3_uapi_mat_struct",
    "deqp_fclane3_uapi_unused_elems",
    /* plan #494 fix-cf2a-mixmask */
    "deqp_fclane3_uapi_mat_int_array_elems",
    "deqp_fclane3_uapi_unused_mat4_mat2",
];

/// The references that compile with other words than Mesa's.
const DIFFERS: &[&str] = &[];

/// The references the shader NIR path (`cfg(mali_snir)`, the default Mali
/// build) compiles byte-equal to Mesa's and the old walks
/// (`mali-old-walks`) do not: the old walks refuse them, as [`REFUSALS`] pins.
const SNIR_MATCHED: &[&str] = &[
    "deqp_fclane3_uapi_mixed_scalar_struct",
    "deqp_fclane3_uapi_sampler_array_bvec",
    "deqp_fclane3_uapi_sampler_struct_bvec_arrays",
    "deqp_fclane3_uapi_struct_bvec_mat_arrays",
];

fn on_disk() -> Vec<String> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|f| f.starts_with("deqp_fclane3_uapi_"))
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    names.sort();
    names
}

#[test]
fn refusals_pinned() {
    let mut named: Vec<&str> = REFUSALS.iter().map(|(n, _)| *n).chain(MATCHED.iter().chain(DIFFERS).copied()).collect();
    named.sort();
    assert_eq!(on_disk(), named, "a deqp_fclane3_uapi_* reference is neither pinned nor matched here");
    let mut moved: Vec<String> = REFUSALS
        .iter()
        .filter(|(name, _)| !(cfg!(mali_snir) && SNIR_MATCHED.contains(name)))
        .filter_map(|(name, text)| mali_ref::refusal_change(name, text))
        .collect();
    for name in DIFFERS {
        let r = mali_ref::Reference::load(name);
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) if mali_ref::differences_members(&r, &pair, true).is_empty() => {
                println!("{name}: now byte-equal; move it to MATCHED")
            }
            Ok(_) => {}
            Err(e) => moved.push(format!("{name}: now refused: {e}")),
        }
    }
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}
