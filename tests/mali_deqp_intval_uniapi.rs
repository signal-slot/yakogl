// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_intval_uniapi_{texmixed,mixvec,
//! mixm16,mixm16odd}*` (plan #377, family intval, the `uniform_api`
//! sub-shapes; `docs/notes/mali-deqp-intval.md` section 12). `tests/mali_ref`
//! does the compare. `tests/mali_deqp_intval.rs` holds the family's other
//! references and leaves these to this file.
//!
//! * `texmixed` is `uniform_api.random.51` (a `_both` case: a `vec3`, a
//!   struct's `float[3]`, a struct's `mediump samplerCube` and `vec3`).
//!   Its vertex shader is Mesa's word for word since the struct member's
//!   look-up is fp16 (`src/shaderc/online/precision.rs`
//!   `Scan::medium_sampler`: the member's precision, Mesa's
//!   `ir_dereference_record::precision()`); its fragment shader's chain of
//!   fp32 struct member words is fcf2c step F2C-3, not this family's, and
//!   keeps its refusal.
//! * `texmixed_vs` is the same vertex shader with the fragment shader dEQP's
//!   generator writes for a vertex-only case (`generateFragmentSource` under
//!   `CASESHADERTYPE_VERTEX`: the varying as the colour), drawn with
//!   `tools/mali/deqp_ref.sh <vs> <fs> deqp_intval_uniapi_texmixed_vs
//!   --instrument shim --zero-uniforms` as `texmixed` was: the whole pair is
//!   byte-equal ([`LOWERED`]).
//! * `mixvec`, `mixm16` and `mixm16odd` (`uniform_api.random.41`, `.8`,
//!   `.74`) stay refused in the vertex shader ([`REFUSED`]).
//!
//! A refused reference is `#[ignore]`d and `refusals_pinned` holds its whole
//! refusal text; the lowering that lifts one moves it to [`LOWERED`] or
//! [`DIFFERS`] in the same commit.
//!
//! Not built with `report-es2`: a build that reports ES 2.0 compiles a
//! vertex cube look-up with other words than the ES 3.0 build's (a 2D
//! array's, as `tests/mali_vs_tex2d_cube.rs` says of its own), and every
//! reference here was drawn by Mesa's ES 3 context.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_intval_uniapi
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", not(feature = "report-es2")))]
mod mali_ref;

/// The references that compile and are byte-equal, without the
/// `deqp_intval_uniapi_` prefix.
const LOWERED: &[&str] = &["texmixed_vs"];

/// The references that compile with other words than Mesa's: none.
const DIFFERS: &[&str] = &[];

/// Every ignored reference with its whole `MaliError` message.
const REFUSED: &[(&str, &str)] =
    &[("mixm16", TEXT_INT), ("mixm16odd", TEXT_INT), ("mixvec", TEXT_INT), ("texmixed", TEXT_LANE)];

const TEXT_INT: &str = "Valhall: an integer or boolean value is not lowered yet";
/// The fragment shader's: its vertex shader compiles to Mesa's words
/// ([`texmixed_vs`] compares them).
const TEXT_LANE: &str =
    "Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";

/// `uniform_api.random.51`'s vertex shader beside the vertex-only case's
/// fragment shader: the chain `v_vtxOut *= compare_*(..)` of a `vec3`
/// uniform, three struct `float[3]` elements, the texels of
/// `textureCube(u_var2.m0, vec3(0.0))` and a struct `vec3`, one fp16 `FMAX`
/// tree and one `FCMP_OR.v2f16.lt.m1`; the look-up `TEX_SINGLE...16.cube`
/// (fp16 texels of the `mediump samplerCube` member).
#[test]
fn texmixed_vs() {
    mali_ref::assert_matches("deqp_intval_uniapi_texmixed_vs");
}

/// Refused today (see [`REFUSED`]): F2C-3's fp32 struct member chain in
/// the fragment shader.
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn texmixed() {
    mali_ref::assert_matches("deqp_intval_uniapi_texmixed");
}

/// Refused today (see [`REFUSED`]).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn mixvec() {
    mali_ref::assert_matches("deqp_intval_uniapi_mixvec");
}

/// Refused today (see [`REFUSED`]).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn mixm16() {
    mali_ref::assert_matches("deqp_intval_uniapi_mixm16");
}

/// Refused today (see [`REFUSED`]).
#[test]
#[ignore = "refused; pinned by refusals_pinned"]
fn mixm16odd() {
    mali_ref::assert_matches("deqp_intval_uniapi_mixm16odd");
}

/// The references of this file on disk: `deqp_intval_uniapi_*` but the
/// `bool_*` ones of `tests/mali_deqp_intval.rs`.
fn on_disk() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/tools/mali/testdata"))
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_intval_uniapi_")?.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| !n.starts_with("bool_"))
        .collect();
    v.sort();
    v
}

/// Each refused reference is refused with exactly its text in [`REFUSED`],
/// each of [`DIFFERS`] compiles and differs, each of [`LOWERED`] is
/// byte-equal, and the three lists cover every reference of this file on
/// disk.
#[test]
fn refusals_pinned() {
    let mut listed: Vec<&str> = LOWERED.iter().chain(DIFFERS).copied().chain(REFUSED.iter().map(|(n, _)| *n)).collect();
    listed.sort_unstable();
    assert_eq!(on_disk(), listed, "a deqp_intval_uniapi_* reference has no outcome here");
    let mut changed = Vec::new();
    for (name, refused) in REFUSED {
        let r = mali_ref::Reference::load(&format!("deqp_intval_uniapi_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                let to = if mali_ref::differences(&r, &pair).is_empty() { "LOWERED" } else { "DIFFERS" };
                changed.push(format!("{name}: now compiles; move it to {to}"));
            }
            Err(e) if e != *refused => changed.push(format!("{name}: the refusal changed to {e:?}")),
            Err(_) => {}
        }
    }
    for name in DIFFERS {
        let r = mali_ref::Reference::load(&format!("deqp_intval_uniapi_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) if mali_ref::differences(&r, &pair).is_empty() => {
                changed.push(format!("{name}: now byte-equal; move it to LOWERED"))
            }
            Ok(_) => {}
            Err(e) => changed.push(format!("{name}: now refused: {e}")),
        }
    }
    for name in LOWERED {
        let r = mali_ref::Reference::load(&format!("deqp_intval_uniapi_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                if let Some(d) = mali_ref::differences(&r, &pair).first() {
                    changed.push(format!("{name}: no longer byte-equal: {d}"));
                }
            }
            Err(e) => changed.push(format!("{name}: now refused: {e}")),
        }
    }
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

/// The vertex regions of `texmixed` (the `_both` case) are the vertex-only
/// case's: one vertex shader, one Mesa program, so [`texmixed_vs`]'s
/// byte-compare holds for `texmixed`'s vertex stage too.
#[test]
fn texmixed_vertex_regions_are_texmixed_vs() {
    let region = |name: &str, key: &str| {
        let json =
            std::fs::read_to_string(format!("{}/tools/mali/testdata/{name}.expect.json", env!("CARGO_MANIFEST_DIR")))
                .expect("expect.json");
        let at = json.find(&format!("\"{key}\"")).unwrap_or_else(|| panic!("{name}: no {key}"));
        let words = &json[at..];
        let words = &words[words.find("\"words\"").expect("words")..];
        words[..words.find(']').expect("]")].to_string()
    };
    let a = mali_ref::Reference::load("deqp_intval_uniapi_texmixed");
    let b = mali_ref::Reference::load("deqp_intval_uniapi_texmixed_vs");
    assert_eq!(a.vs, b.vs, "one vertex shader text");
    for key in ["vs.position", "vs.varying"] {
        assert_eq!(region("deqp_intval_uniapi_texmixed", key), region("deqp_intval_uniapi_texmixed_vs", key), "{key}");
    }
}
