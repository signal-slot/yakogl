// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against every Mesa 26.2.1
//! reference `tools/mali/testdata/deqp_intval_uniapi_*` (plan #377, family
//! intval, the `dEQP-GLES2.functional.uniform_api` sub-shapes;
//! `docs/notes/mali-deqp-intval.md` section 12), one test per reference
//! through `tests/mali_ref`.
//!
//! | Reference | Case (`uniform_api.`) | Made with | State |
//! |---|---|---|---|
//! | `bool_vs` | `value.assigned.by_value.render.basic.bool_vertex` | drm-shim | byte-equal (lower-intval-2) |
//! | `bool_initial_vs` | `value.initial.render.basic.bool_vertex` | drm-shim | byte-equal (lower-intval-2) |
//! | `mixm16odd` | `random.74` | drm-shim | vertex shader lowered (below); the pair is refused in the fragment shader |
//! | `mixm16` | `random.8` | drm-shim | vertex shader byte-equal (plan #494 fix-vs-chain-member16; tests/mali_deqp_c/mali_deqp_intval.rs `uniapi_mixm16_vertex_matches`); the pair is refused in the fragment shader |
//! | `mixvec` | `random.41` | drm-shim | vertex shader compiles with other words; the pair is refused in the fragment shader (a cube array element) |
//! | `texmixed` | `random.51` | drm-shim | refused, fragment shader (the vertex shader's struct-member look-ups compile since intval-lower-i1b) |
//!
//! The tests of the ones the old walks refuse are
//! ignored there. `contract` checks every
//! `deqp_intval_uniapi_*` reference on disk (`mali_ref::assert_contract`):
//! [`LOWERED`] stays byte-equal, and every other one compiles or is refused
//! as a gap, never a back-end defect or a panic. The lowering that lifts one
//! removes its `ignore` and lists it in [`LOWERED`] in the same commit.
//!
//! `mixm16odd` and `mixm16` were first made with `--instrument pan_shc`
//! (fp32 programs, not what Mesa's GL path compiles for mediump shaders) and
//! remade on the Mesa 26.2.1 drm-shim (`deqp_ref.sh --instrument shim
//! --zero-uniforms`: struct members, so every uniform word is 0). Both are
//! refused at the tip in the fragment shader. `mixm16odd`'s shaders are those of
//! `deqp_vsuniarr2_struct_nested`, drawn on drm-shim:
//! `mixm16odd_vertex_matches_shim` compares the vertex shader against that
//! reference's vertex regions (byte-equal since plan #377
//! lower-intval-uniapi, nir/chain_step.rs's mixed worklist model), and
//! `mixm16odd_words_equal_shim_twin` pins that the remade words are the
//! twin's.
//!
//! What the comments of this module say is refused, ignored or other words
//! than Mesa's for a [`SNIR_LOWERED`] reference holds on the old walks
//! (`mali-old-walks`) only. On the default build, the shader NIR path, it is
//! Mesa's words and its test runs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_c mali_deqp_intval_uniapi::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The byte-equal references, without the `deqp_intval_uniapi_` prefix.
const LOWERED: &[&str] = &["bool_initial_vs", "bool_vs"];

/// The references whose vertex shader reads a cube: a build that reports
/// ES 2.0 reads it as the 2D array of its faces (`cube_noseam`), other words
/// than the reference's, so their tests are ignored there and `contract` only
/// checks that they compile.
const VS_CUBE: &[&str] = &["mixvec", "texmixed"];

/// Mesa's words on the shader NIR path (the default build) only: the old
/// walks refuse these pairs or compile them with other words, so their tests
/// are ignored there.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &["mixm16", "mixm16odd", "mixvec", "texmixed"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

/// The drm-shim reference of `mixm16odd`'s shaders.
const SHIM_TWIN: &str = "deqp_vsuniarr2_struct_nested";

/// A fragment shader that reads the cases' varying and nothing else.
const PLAIN_FS: &str = "varying mediump float v_vtxOut;\n\
    void main (void) { gl_FragColor = vec4(v_vtxOut, v_vtxOut, v_vtxOut, 1.0); }\n";

#[test]
fn bool_initial_vs() {
    mali_ref::assert_matches("deqp_intval_uniapi_bool_initial_vs");
}

#[test]
fn bool_vs() {
    mali_ref::assert_matches("deqp_intval_uniapi_bool_vs");
}

/// The old walks refuse the fragment shader.
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn mixm16() {
    mali_ref::assert_matches("deqp_intval_uniapi_mixm16");
}

/// Refused in the fragment shader; its reference
/// is a drm-shim one (the module's header).
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn mixm16odd() {
    mali_ref::assert_matches("deqp_intval_uniapi_mixm16odd");
}

/// The old walks refuse the fragment shader.
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
#[cfg_attr(
    all(feature = "report-es2", mali_snir),
    ignore = "a build that reports ES 2.0 compiles the cube look-ups of this vertex shader with other words than the ES 3.0 build's, whose reference this test pins; the ES 3.0 rows pin it"
)]
fn mixvec() {
    mali_ref::assert_matches("deqp_intval_uniapi_mixvec");
}

/// The old walks refuse the fragment shader.
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
#[cfg_attr(
    all(feature = "report-es2", mali_snir),
    ignore = "a build that reports ES 2.0 compiles the cube look-ups of this vertex shader with other words than the ES 3.0 build's, whose reference this test pins; the ES 3.0 rows pin it"
)]
fn texmixed() {
    mali_ref::assert_matches("deqp_intval_uniapi_texmixed");
}

/// `mixm16odd`'s vertex shader (uniform_api.random.74: a float's compare,
/// `bool == false`, a struct's `mat3` member compared with zeros and
/// `ivec3 == ivec3(0)`, one statement chain) is byte-equal to Mesa's GL
/// path: the position and varying programs, their facts and FAU words of
/// its drm-shim reference ([`SHIM_TWIN`], drawn with its struct members
/// set). The fragment shader is a plain one, since the case's own is
/// refused on the old walks; the fragment region is not compared.
#[test]
fn mixm16odd_vertex_matches_shim() {
    let own = mali_ref::Reference::load("deqp_intval_uniapi_mixm16odd");
    let shim = mali_ref::Reference::load(SHIM_TWIN);
    assert_eq!(own.vs, shim.vs, "{SHIM_TWIN} is no longer mixm16odd's vertex shader");
    let pair =
        mali_ref::compile_pair(&own.vs, PLAIN_FS).unwrap_or_else(|e| panic!("the vertex shader is refused: {e}"));
    let d: Vec<String> =
        mali_ref::differences_members(&shim, &pair, true).into_iter().filter(|l| !l.starts_with("fs")).collect();
    assert!(d.is_empty(), "mixm16odd's vertex shader differs from {SHIM_TWIN}:\n{}", d.join("\n"));
}

/// The text of a region's `words` list in an expect.json.
fn words<'a>(json: &'a str, region: &str) -> &'a str {
    let r = &json[json.find(&format!("\"{region}\"")).unwrap_or_else(|| panic!("no {region}"))..];
    let w = &r[r.find("\"words\"").expect("words")..];
    &w[..w.find(']').expect("the list's end")]
}

/// `mixm16odd`'s drm-shim reference has the words of its twin's, region by
/// region (the position, varying and fragment programs). Drawn with
/// `--zero-uniforms`, so the FAU words are not compared.
#[test]
fn mixm16odd_words_equal_shim_twin() {
    let own = mali_ref::Reference::load("deqp_intval_uniapi_mixm16odd");
    let shim = mali_ref::Reference::load(SHIM_TWIN);
    assert_eq!((own.vs == shim.vs, own.fs == shim.fs), (true, true), "{SHIM_TWIN} has other shaders now");
    for region in ["vs.position", "vs.varying", "fs.fragment"] {
        assert_eq!(words(&own.json, region), words(&shim.json, region), "{region}");
    }
}

/// The contract of every `deqp_intval_uniapi_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    let mut lowered = [LOWERED, SNIR_LOWERED].concat();
    let mut differs: Vec<&str> = Vec::new();
    if cfg!(feature = "report-es2") {
        differs.extend(lowered.iter().copied().filter(|n| VS_CUBE.contains(n)));
        lowered.retain(|n| !VS_CUBE.contains(n));
    }
    mali_ref::assert_contract("deqp_intval_uniapi_", &lowered, &differs);
}
