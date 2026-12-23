//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler with the shader NIR path
//! (feature `mali-shader-nir`, src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md) against the Mesa 26.2.1 references
//! `tools/mali/testdata/deqp_opform2_*` (plan #435, item opform-rest): the
//! programs of the T6 GLES2 family ARITH_OPFORM
//! (tools/cts/t6-gles2-families.txt on
//! tools/cts/log/2026-12-22-t6-gles2-1c3a827e-final) that the old path
//! refuses and that `tools/mali/snir_deqp.py` did not find equal on the
//! shader NIR path after opform-lower (tests/mali_deqp_opform.rs). Each pair
//! is the dEQP-GLES2 program verbatim (the DEQP_ES2_PROGRAMS harvest at
//! da11eb6b, `deqp_shapes/opform2_*`); each expect.json is
//! `tools/mali/deqp_ref.sh --instrument shim`'s, equal but the trace name to
//! the corpus_diff.py reference snir_deqp.py reads.
//!
//! Two classes were left:
//!
//! * The six `matrix.{add,sub,mul}.dynamic_{lowp,mediump}_mat4_float_fragment`
//!   programs (`mat4*`): snir_deqp.py does not compare their words
//!   (deqp_measure_tests.rs `reference_moves_attributes`, written when
//!   gl_ref.py bound a matrix attribute to one location). gl_ref.py gives a
//!   matN attribute N locations since then, as the front end does, and the
//!   product compiles all six to Mesa's words: no lowering was needed.
//! * `rnd_proj43` (`random.all_features.fragment.43`):
//!   `texture2DProj(a, exp2(vec4(e, d, c, b).ywx).xyz)`. The translation
//!   refused it because the IR reads a vec3 as `.xyzz`, the same as a vec4
//!   whose w repeats z (from_ir/tex.rs `projective_width`). A value of
//!   exactly three lanes read whole is now taken as GLSL's vec3 `P`.
//!
//! [`LOWERED`] are byte-equal, the FAU words included; [`REFUSED`] are the
//! references still refused on the path (none). `contract` checks every
//! `deqp_opform2_*` reference on disk (`mali_ref::assert_contract`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_deqp_opform2
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

/// The references the product compiles to Mesa's words, without the
/// `deqp_opform2_` prefix.
const LOWERED: &[&str] = &[
    "mat4add_lowp",
    "mat4add_mediump",
    "mat4mul_lowp",
    "mat4mul_mediump",
    "mat4sub_lowp",
    "mat4sub_mediump",
    "rnd_proj43",
];

/// The references the product still refuses on the shader NIR path, without
/// the prefix. The lowering that lifts one moves it to [`LOWERED`].
const REFUSED: &[&str] = &[];

/// Each of [`LOWERED`] is byte-equal to Mesa's words.
#[test]
fn lowered() {
    let mut bad = Vec::new();
    for name in LOWERED {
        let name = format!("deqp_opform2_{name}");
        match std::panic::catch_unwind(|| mali_ref::outcome(&name)) {
            Ok(Ok(d)) if d.is_empty() => {}
            Ok(Ok(d)) => bad.push(format!("{name}: differs:\n  {}", d.join("\n  "))),
            Ok(Err(e)) => bad.push(format!("{name}: refused: {e}")),
            Err(_) => bad.push(format!("{name}: the compile panicked")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Each of [`REFUSED`] is still refused as a gap (one that compiles to
/// Mesa's words belongs in [`LOWERED`]).
#[test]
fn refused() {
    let mut bad = Vec::new();
    for name in REFUSED {
        let name = format!("deqp_opform2_{name}");
        match std::panic::catch_unwind(|| mali_ref::outcome(&name)) {
            Ok(Err(e)) if mali_ref::is_gap(&e) => {}
            Ok(Err(e)) => bad.push(format!("{name}: refused, not as a gap: {e}")),
            Ok(Ok(d)) if d.is_empty() => bad.push(format!("{name}: byte-equal now: move it to LOWERED")),
            Ok(Ok(_)) => {}
            Err(_) => bad.push(format!("{name}: the compile panicked")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Every reference on disk loads, names its own trace, and is in one of the
/// two lists.
#[test]
fn references_listed() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut bad = Vec::new();
    for e in std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let f = e.expect("a directory entry").file_name().into_string().expect("a UTF-8 name");
        let Some(name) = f.strip_prefix("deqp_opform2_").and_then(|n| n.strip_suffix(".expect.json")) else {
            continue;
        };
        if !LOWERED.contains(&name) && !REFUSED.contains(&name) {
            bad.push(format!("{name}: in neither LOWERED nor REFUSED"));
        }
        let r = mali_ref::Reference::load(&format!("deqp_opform2_{name}"));
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        if !r.json.contains(&format!("\"trace\": \"deqp_opform2_{name}.trace\"")) {
            bad.push(format!("{name}: the trace is not deqp_opform2_{name}.trace"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The contract of every `deqp_opform2_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_opform2_", LOWERED, &[]);
}
