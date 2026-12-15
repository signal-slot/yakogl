// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fclane4_uapi_*` (plan #435, item
//! fclane-uapi-samp-refs; plan #494, item fix-cf1-uapi-colour, contract CF1
//! of design-colourform-owners): dEQP-GLES2 `uniform_api` fragment shaders
//! whose colour is `vec4(result, result, result, 1.0)`, `result` the product
//! of the `compare_*` checks of uniforms. The shader pairs are verbatim from
//! the host measure's .qpa:
//!
//! - `basic_struct_samp`:
//!   `uniform_api.info_query.basic_struct.sampler2D_samplerCube_fragment`
//!   (a struct of a `sampler2D` and a `samplerCube`, each look-up compared
//!   with constants; the same pair as `deqp_texcoord_uapi_struct_cube`);
//! - `nested_structs_samp`:
//!   `uniform_api.info_query.nested_structs_arrays.sampler2D_samplerCube_fragment`;
//! - `struct_in_array_samp`:
//!   `uniform_api.info_query.struct_in_array.sampler2D_samplerCube_fragment`;
//! - `random_13`: `uniform_api.random.13` (matrices, floats, bool and int
//!   vectors of nested structs and arrays).
//!
//! Each reference was drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tools/mali/testdata/deqp_fclane4_uapi_<shape> --instrument shim`, so each
//! is compared with the members' values ([`mali_ref::differences_members`]).
//!
//! None compiles yet; each test is ignored and `refusals_pinned` holds each
//! one's whole refusal text ([`REFUSALS`]). What stands in the way
//! (plan #494 fix-cf1-uapi-colour):
//!
//! - the three `*_samp` shapes: Mesa folds every check, the cube look-up's
//!   texels included, into one `fmax` tree under one `FCMP_OR.v2f16.lt.f1`
//!   (the varying is the vertex shader's 1.0, propagated at the link). The
//!   walk's fold of dEQP's checks leaves a cube map's texels out
//!   (nir_fs/fs_bool.rs `chain_leaf`), so the colour's lane stays a nested
//!   select of the varying's lane by two masks, and nir_fs/vectorise.rs has
//!   no word for it beside the 1.0 (`ColourForm`, the last arm of
//!   `vectorise`). An arm there would draw the nested select as one
//!   `MUX.v2i16` per mask, not Mesa's words (`deqp_intval_uniapi_texmixed`,
//!   `uniform_api.random.51`, compiles that way to 66 words against Mesa's
//!   49; `uniform_api.value.initial.render.basic_struct.float_vec4_both`,
//!   whose varying the vertex shader computes, to two `FCMP_OR` and two
//!   `MUX.v2i16` where Mesa has one of each and the 1.0 a FAU half); and
//!   past the colour, the cube look-up beside the 2D one is refused as
//!   `TexCount` (nir_fs/selection.rs; `mali_deqp_texcoord.rs`'s `uapi_*`);
//! - `random_13`: refused at nir_fs/lane_tree.rs's last arm, not at
//!   vectorise.rs.
//!
//! The lowering that lifts one drops its `ignore` and moves it from
//! [`REFUSALS`] to [`MATCHED`] (or, while it compiles to other words, to
//! [`DIFFERS`]) in the same commit.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_cf1_uapi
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
#[ignore = "refused: the colour's nested select of the varying by a cube look-up's checks; pinned by refusals_pinned"]
fn uapi_basic_struct_samp() {
    assert_matches("deqp_fclane4_uapi_basic_struct_samp");
}

#[test]
#[ignore = "refused: the colour's nested select of the varying by a cube look-up's checks; pinned by refusals_pinned"]
fn uapi_nested_structs_samp() {
    assert_matches("deqp_fclane4_uapi_nested_structs_samp");
}

#[test]
#[ignore = "refused: the colour's nested select of the varying by a cube look-up's checks; pinned by refusals_pinned"]
fn uapi_struct_in_array_samp() {
    assert_matches("deqp_fclane4_uapi_struct_in_array_samp");
}

#[test]
#[ignore = "refused at nir_fs/lane_tree.rs's last arm; pinned by refusals_pinned"]
fn uapi_random_13() {
    assert_matches("deqp_fclane4_uapi_random_13");
}

const COLOUR_FORM: &str =
    "Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";

/// Every ignored reference above and its whole refusal text now.
const REFUSALS: &[(&str, &str)] = &[
    ("deqp_fclane4_uapi_basic_struct_samp", COLOUR_FORM),
    ("deqp_fclane4_uapi_nested_structs_samp", COLOUR_FORM),
    ("deqp_fclane4_uapi_random_13", COLOUR_FORM),
    ("deqp_fclane4_uapi_struct_in_array_samp", COLOUR_FORM),
];

/// The references that compile byte-equal to Mesa's (their tests run).
const MATCHED: &[&str] = &[];

/// The references that compile with other words than Mesa's.
const DIFFERS: &[&str] = &[];

fn on_disk() -> Vec<String> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| n.starts_with("deqp_fclane4_uapi_"))
        .collect();
    names.sort();
    names
}

/// Each reference on disk is listed once; each of [`REFUSALS`] is refused
/// with exactly its text, each of [`MATCHED`] is byte-equal and each of
/// [`DIFFERS`] compiles and differs. A move names the reference.
#[test]
fn refusals_pinned() {
    let mut named: Vec<&str> = REFUSALS.iter().map(|(n, _)| *n).chain(MATCHED.iter().chain(DIFFERS).copied()).collect();
    named.sort_unstable();
    assert_eq!(on_disk(), named, "a deqp_fclane4_uapi_* reference is neither pinned nor matched here");
    let mut moved = Vec::new();
    for (name, text) in REFUSALS {
        let r = mali_ref::Reference::load(name);
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(_) => moved.push(format!("{name}: now compiles; drop its ignore and move it to MATCHED or DIFFERS")),
            Err(e) if e != *text => moved.push(format!("{name}: the refusal changed to {e:?}")),
            Err(_) => {}
        }
    }
    for name in MATCHED {
        let r = mali_ref::Reference::load(name);
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) if mali_ref::differences_members(&r, &pair, true).is_empty() => {}
            Ok(_) => moved.push(format!("{name}: no longer byte-equal")),
            Err(e) => moved.push(format!("{name}: now refused: {e}")),
        }
    }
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
