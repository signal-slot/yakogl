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
//! | `mixm16odd` | `random.74` | pan_shc | vertex shader lowered (below); the pair is refused in the fragment shader |
//! | `mixm16` | `random.8` | pan_shc | refused, vertex shader |
//! | `mixvec` | `random.41` | drm-shim | refused, vertex shader (`textureCube` in it) |
//! | `texmixed` | `random.51` | drm-shim | refused, vertex shader (`textureCube` in it) |
//!
//! The refused ones are `#[ignore]`d and their whole refusal text is
//! pinned ([`REFUSED`], `refusals_pinned`): the lowering that lifts one
//! moves it in the same commit.
//!
//! `mixm16odd` and `mixm16` were made with `--instrument pan_shc`, whose
//! SPIR-V path does not lower mediump to fp16 (`tools/mali/deqp_ref.sh`'s
//! header): their words are fp32 programs, not what Mesa's GL path compiles
//! for these mediump shaders, so this compiler cannot be byte-equal to them
//! and be right. `mixm16odd`'s shaders are those of
//! `deqp_vsuniarr2_struct_nested`, drawn on drm-shim:
//! `mixm16odd_vertex_matches_shim` compares the vertex shader against that
//! reference's vertex regions (byte-equal since plan #377
//! lower-intval-uniapi, nir.rs `vs_member16_measured`), and
//! `mixm16odd_pan_shc_reference_is_fp32` holds the difference of the two
//! references, so that remaking `mixm16odd` on drm-shim is noticed here.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_intval_uniapi
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const INT_VALUE: &str = "Valhall: an integer or boolean value is not lowered yet";
const FRAG_LANE: &str =
    "Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";

/// The byte-equal references, without the `deqp_intval_uniapi_` prefix.
const LOWERED: &[&str] = &["bool_initial_vs", "bool_vs"];

/// Every ignored reference with its whole `MaliError` message.
const REFUSED: &[(&str, &str)] =
    &[("mixm16", INT_VALUE), ("mixm16odd", FRAG_LANE), ("mixvec", INT_VALUE), ("texmixed", INT_VALUE)];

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

/// Refused today (see [`REFUSED`]); the lowering that lifts it removes the `ignore`.
#[test]
#[ignore = "an integer or boolean value is not lowered yet"]
fn mixm16() {
    mali_ref::assert_matches("deqp_intval_uniapi_mixm16");
}

/// Refused today in the fragment shader (see [`REFUSED`]); its reference
/// is pan_shc's fp32 program (the module's header).
#[test]
#[ignore = "a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet"]
fn mixm16odd() {
    mali_ref::assert_matches("deqp_intval_uniapi_mixm16odd");
}

/// Refused today (see [`REFUSED`]); the lowering that lifts it removes the `ignore`.
#[test]
#[ignore = "an integer or boolean value is not lowered yet"]
fn mixvec() {
    mali_ref::assert_matches("deqp_intval_uniapi_mixvec");
}

/// Refused today (see [`REFUSED`]); the lowering that lifts it removes the `ignore`.
#[test]
#[ignore = "an integer or boolean value is not lowered yet"]
fn texmixed() {
    mali_ref::assert_matches("deqp_intval_uniapi_texmixed");
}

/// `mixm16odd`'s vertex shader (uniform_api.random.74: a float's compare,
/// `bool == false`, a struct's `mat3` member compared with zeros and
/// `ivec3 == ivec3(0)`, one statement chain) is byte-equal to Mesa's GL
/// path: the position and varying programs, their facts and FAU words of
/// its drm-shim reference ([`SHIM_TWIN`], drawn with its struct members
/// set). The fragment shader is a plain one, since the case's own is still
/// refused; the fragment region is not compared.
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

/// `mixm16odd`'s pan_shc reference is not the drm-shim reference of the
/// same shaders: the position program is the same, the varying program is
/// pan_shc's fp32 one (25 words of `FCMP.f32` against the drm-shim draw's
/// 35 of `V2F32_TO_V2F16` and `FMAX.v2f16`). When this fails the reference
/// was remade on drm-shim: compare it with `assert_matches` then.
#[test]
fn mixm16odd_pan_shc_reference_is_fp32() {
    let own = mali_ref::Reference::load("deqp_intval_uniapi_mixm16odd");
    let shim = mali_ref::Reference::load(SHIM_TWIN);
    assert_eq!((own.vs == shim.vs, own.fs == shim.fs), (true, true), "{SHIM_TWIN} has other shaders now");
    assert_eq!(words(&own.json, "vs.position"), words(&shim.json, "vs.position"));
    assert_ne!(words(&own.json, "vs.varying"), words(&shim.json, "vs.varying"));
    assert_ne!(words(&own.json, "fs.fragment"), words(&shim.json, "fs.fragment"));
}

/// Each refused reference is refused with exactly its text in [`REFUSED`]
/// (the whole `MaliError` message), and the two lists cover every
/// `deqp_intval_uniapi_*` reference on disk.
#[test]
fn refusals_pinned() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_intval_uniapi_")?.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    on_disk.sort();
    let mut listed: Vec<&str> = LOWERED.iter().copied().chain(REFUSED.iter().map(|(n, _)| *n)).collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_intval_uniapi_* reference has no test here");
    let mut changed = Vec::new();
    for (name, refused) in REFUSED {
        let r = mali_ref::Reference::load(&format!("deqp_intval_uniapi_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(_) => changed.push(format!("{name}: now compiles; move it to LOWERED")),
            Err(e) if e != *refused => changed.push(format!("{name}: the refusal changed to {e:?}")),
            Err(_) => {}
        }
    }
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}
