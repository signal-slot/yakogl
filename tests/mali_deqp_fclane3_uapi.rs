// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fclane3_uapi_*` (plan #435, items
//! fclane-refs-uapi and fclane-uapi-lower): the dEQP-GLES2 `uniform_api`
//! shapes the compiler refuses with the colour-lane text
//! (`MaliError::ColourForm`) that `tests/mali_deqp_fclane2.rs` does not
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
//!   bool, struct and plain matrix compares).
//!
//! Each reference was drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tools/mali/testdata/deqp_fclane3_uapi_<shape> --instrument shim`, that is
//! `gl_ref.py --uniform-values` with every struct member set
//! (`tools/mali/README-deqp_ref.md`), so a lowered reference is compared
//! with the members' values ([`mali_ref::differences_members`]).
//!
//! None compiles yet: each is in `REFUSALS` with the refusal it has now,
//! and `refusals_pinned` names any that moved. The lowering moves a
//! reference to `MATCHED` (its test then byte-compares it) or, while it
//! compiles to other words, to `DIFFERS`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fclane3_uapi
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const COLOUR_FORM: &str =
    "Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";

/// Every reference the compiler refuses and the refusal it gives it now.
const REFUSALS: &[(&str, &str)] = &[
    ("deqp_fclane3_uapi_mat_array", COLOUR_FORM),
    ("deqp_fclane3_uapi_mat_struct", COLOUR_FORM),
    ("deqp_fclane3_uapi_mixed_scalar_struct", COLOUR_FORM),
    ("deqp_fclane3_uapi_sampler_array_bvec", COLOUR_FORM),
    ("deqp_fclane3_uapi_unused_elems", COLOUR_FORM),
];

/// The references that compile byte-equal to Mesa's.
const MATCHED: &[&str] = &[];

/// The references that compile with other words than Mesa's.
const DIFFERS: &[&str] = &[];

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

/// `name` compiles and is byte-equal to its reference, its struct members
/// compared with gl_ref.py's values.
fn assert_matches(name: &str) {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

#[test]
fn matched_references_are_byte_equal() {
    for name in MATCHED {
        assert_matches(name);
    }
}

#[test]
fn refusals_pinned() {
    let mut named: Vec<&str> = REFUSALS.iter().map(|(n, _)| *n).chain(MATCHED.iter().chain(DIFFERS).copied()).collect();
    named.sort();
    assert_eq!(on_disk(), named, "a deqp_fclane3_uapi_* reference is neither pinned nor matched here");
    let mut moved: Vec<String> =
        REFUSALS.iter().filter_map(|(name, text)| mali_ref::refusal_change(name, text)).collect();
    for name in DIFFERS {
        let r = mali_ref::Reference::load(name);
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) if mali_ref::differences_members(&r, &pair, true).is_empty() => {
                moved.push(format!("{name}: now byte-equal; move it to MATCHED"))
            }
            Ok(_) => {}
            Err(e) => moved.push(format!("{name}: now refused: {e}")),
        }
    }
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}
