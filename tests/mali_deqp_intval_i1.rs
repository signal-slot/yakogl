// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//!
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references of INTVAL piece I1 (plan #435, item intval-lower-i1b): the
//! vertex shaders of `dEQP-GLES2.functional.uniform_api` whose product of
//! compares `v_vtxOut *= compare_vec4(texture2D(..), ..)` has texel leaves,
//! `tools/mali/testdata/deqp_ivtex_*` and `deqp_intval_uniapi_texmixed`,
//! `deqp_intval_uniapi_mixvec`. `tests/mali_ref` does the compare.
//!
//! Before this item every one of them was refused at nir.rs
//! `vs_chain_step` (the poisoned chain of more than three factors): a
//! look-up through a sampler that is a struct member was built at fp32
//! (the front end classes it High: it reads the struct's variable), so its
//! compares were 32-bit leaves no model of the chain takes. Mesa 26.2.1
//! narrows it at the store to `compare_vec4`'s mediump parameter and folds
//! the conversion into the look-up (`TEX_SINGLE...16`); nir.rs
//! `vs_tex_to_medium_local` does the same, and the leaves join the fp16
//! `fmax` tree the worklist model already gives. A sampler in an array of
//! structs takes Mesa's descriptor order (nir.rs `vs_sampler_key`: the
//! member's leaves over the array's elements, member by member).
//!
//! Every reference here reads a cube in its vertex shader: a build that
//! reports ES 2.0 reads it as the 2D array of its faces (`cube_noseam`,
//! docs/notes/mali-cube-noseam.md), other words than Mesa's, so the
//! byte-compares are ignored there and the ES 3.0 rows pin them.
//!
//! A reference the compiler refuses is `#[ignore]`d and `refusals_pinned`
//! holds its whole refusal text ([`REFUSED`]); the lowering that lifts one
//! moves it to [`LOWERED`] (byte-equal) or [`DIFFERS`] (compiles with other
//! words than Mesa's) in the same commit and drops its `#[ignore]`.
//! `deqp_intval_uniapi_texmixed` and `_mixvec` are pinned in
//! `tests/mali_deqp_intval_uniapi.rs` and `tests/mali_deqp_intval.rs` too.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_intval_i1
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const INT_VALUE: &str = "Valhall: an integer or boolean value is not lowered yet";
const FRAG_LANE: &str =
    "Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";
const TOO_LARGE: &str =
    "Valhall: a shader of more than 2048 IR values (or 1536 instructions before selection) is not lowered yet";
const CUBE_ELEMENT: &str =
    "Valhall: a cube map look-up through a sampler array element other than the first is not lowered yet";

/// The byte-equal references (full names).
const LOWERED: &[&str] = &["deqp_ivtex_arrinstruct", "deqp_ivtex_nested", "deqp_ivtex_structinarr"];

/// The references that compile with other words than Mesa's: none.
const DIFFERS: &[&str] = &[];

/// Every ignored reference with its whole `MaliError` message: the vertex
/// shader's (`INT_VALUE`: a chain I1 does not lower, `TOO_LARGE`), or the
/// fragment shader's once the vertex shader compiles.
const REFUSED: &[(&str, &str)] = &[
    ("deqp_intval_uniapi_mixvec", INT_VALUE),
    ("deqp_intval_uniapi_texmixed", FRAG_LANE),
    ("deqp_ivtex_rand21", INT_VALUE),
    ("deqp_ivtex_rand24", INT_VALUE),
    ("deqp_ivtex_rand25", INT_VALUE),
    ("deqp_ivtex_rand29", FRAG_LANE),
    ("deqp_ivtex_rand3", TOO_LARGE),
    ("deqp_ivtex_rand37", FRAG_LANE),
    ("deqp_ivtex_rand6", INT_VALUE),
    ("deqp_ivtex_rand72", FRAG_LANE),
    ("deqp_ivtex_rand79", INT_VALUE),
    ("deqp_ivtex_rand82", CUBE_ELEMENT),
    ("deqp_ivtex_rand94", INT_VALUE),
];

/// A fragment shader that reads the cases' varying and nothing else.
const PLAIN_FS: &str = "varying mediump float v_vtxOut;\n\
    void main (void) { gl_FragColor = vec4(v_vtxOut, v_vtxOut, v_vtxOut, 1.0); }\n";

/// `uniform_api.info_query.array_in_struct.sampler2D_samplerCube_vertex`: a
/// struct of samplers and sampler arrays, eight `compare_vec4` of look-ups.
#[test]
#[cfg_attr(
    feature = "report-es2",
    ignore = "a build that reports ES 2.0 compiles the cube look-ups of this vertex shader with other words than the ES 3.0 build's, whose reference this test pins; the ES 3.0 rows pin it"
)]
fn arrinstruct() {
    mali_ref::assert_matches("deqp_ivtex_arrinstruct");
}

/// `uniform_api.info_query.nested_structs_arrays.sampler2D_samplerCube_vertex`:
/// nested structs with sampler leaves, an array of structs among them
/// (Mesa's descriptor order 4, 6, 5, 7 for `m1.ms2[*]`).
#[test]
#[cfg_attr(
    feature = "report-es2",
    ignore = "a build that reports ES 2.0 compiles the cube look-ups of this vertex shader with other words than the ES 3.0 build's, whose reference this test pins; the ES 3.0 rows pin it"
)]
fn nested() {
    mali_ref::assert_matches("deqp_ivtex_nested");
}

/// `uniform_api.info_query.struct_in_array.sampler2D_samplerCube_vertex`:
/// three structs of a `sampler2D` and a `samplerCube` (Mesa's descriptor
/// order 0, 3, 1, 4, 2, 5).
#[test]
#[cfg_attr(
    feature = "report-es2",
    ignore = "a build that reports ES 2.0 compiles the cube look-ups of this vertex shader with other words than the ES 3.0 build's, whose reference this test pins; the ES 3.0 rows pin it"
)]
fn structinarr() {
    mali_ref::assert_matches("deqp_ivtex_structinarr");
}

/// `uniform_api.random.37`'s vertex shader (two struct-member look-ups,
/// five `compare_bvec2` and a `compare_bool`) is byte-equal to Mesa's: the
/// position and varying programs, their facts and FAU words. The fragment
/// shader is a plain one, since the case's own is still refused
/// ([`REFUSED`]); the fragment region is not compared.
#[test]
#[cfg_attr(
    feature = "report-es2",
    ignore = "a build that reports ES 2.0 compiles the cube look-ups of this vertex shader with other words than the ES 3.0 build's, whose reference this test pins; the ES 3.0 rows pin it"
)]
fn rand37_vertex_matches() {
    let r = mali_ref::Reference::load("deqp_ivtex_rand37");
    let pair = mali_ref::compile_pair(&r.vs, PLAIN_FS).unwrap_or_else(|e| panic!("the vertex shader is refused: {e}"));
    let d: Vec<String> =
        mali_ref::differences_members(&r, &pair, true).into_iter().filter(|l| !l.starts_with("fs")).collect();
    assert!(d.is_empty(), "rand37's vertex shader differs from its reference:\n{}", d.join("\n"));
}

/// Refused today (see [`REFUSED`]); the lowering that lifts it removes the `ignore`.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn refused_assert_matches() {
    for (name, _) in REFUSED {
        mali_ref::assert_matches(name);
    }
}

/// Each refused reference is refused with exactly its text in [`REFUSED`]
/// (the whole `MaliError` message), each of [`DIFFERS`] compiles and
/// differs, and the lists cover every `deqp_ivtex_*` reference on disk and
/// the two `deqp_intval_uniapi_*` ones of I1.
#[test]
fn refusals_pinned() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| n.starts_with("deqp_ivtex_"))
        .chain(["deqp_intval_uniapi_mixvec".to_string(), "deqp_intval_uniapi_texmixed".to_string()])
        .collect();
    on_disk.sort();
    let mut listed: Vec<&str> =
        LOWERED.iter().chain(DIFFERS.iter()).copied().chain(REFUSED.iter().map(|(n, _)| *n)).collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "an I1 reference has no test here");
    let mut changed = Vec::new();
    for (name, refused) in REFUSED {
        let r = mali_ref::Reference::load(name);
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(_) => changed.push(format!("{name}: now compiles; move it to LOWERED or DIFFERS")),
            Err(e) if e != *refused => changed.push(format!("{name}: the refusal changed to {e:?}")),
            Err(_) => {}
        }
    }
    for name in DIFFERS {
        let r = mali_ref::Reference::load(name);
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(p) if mali_ref::differences(&r, &p).is_empty() => {
                changed.push(format!("{name}: now byte-equal; move it to LOWERED"))
            }
            Ok(_) => {}
            Err(e) => changed.push(format!("{name}: refused now: {e}")),
        }
    }
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}
