// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The fragment `NegZeroShared` refusals of
//! `dEQP-GLES2.functional.shaders.random.all_features.fragment.5` and `.85`
//! (plan #494 item negzero-fs, ledger-c4's U-6), against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_negzero_fs_*`. Both were refused
//! because the -0.0 fold of `glsl.rs` (`Tree::fold`, the constres design
//! of `docs/notes/mali-constres-lowering.md`, CR-2 and CR-3) left a compare
//! operand "a constant of unknown sign" where Mesa's constant folding has
//! a plain constant, or no constant at all:
//!
//! - `fragment.5`: `atan(vec2(1.25, 0))` of a constant global. Lane 0's
//!   expansion selects between `|x|` and `rcp(|x|)` on a known condition;
//!   `rcp(0.0)` has no sign, so the select had none either. A select of a
//!   known condition is now the arm it picks (`bcsel(true, b, c) -> b`).
//!   The polynomial after it is `ffma(+0.0, y, +0.0)`, and a zero product
//!   plus a zero addend has its sign from the operands, fused or not.
//! - `fragment.85`: `atan(tan(gl_FragColor)).t` in an `if` reads
//!   `gl_FragColor`, and an `else` block later in the shader stores
//!   constants to it. The union of the local's stores took those in. A
//!   store after the load in a shader with no loop never reaches it, and
//!   it is now left out.
//!
//! Past the -0.0 fold, the walk now folds a `log2` or `exp2` of constants
//! as Mesa's GLSL front end does (`log2f`/`exp2f` at fp32, then rounded
//! once to fp16; `const_tree32`), and reads `sqrt` of a uniform's half in
//! place (`FRSQ.f16` then `FRCP.f16`, as in fragment.85's reference):
//! [`shape_cfold`] and [`shape_sqrtu`]. Both programs then stop at an fp16
//! transcendental of computed lanes, a family of its own, so their byte
//! compares are `#[ignore]`d:
//!
//! - `fragment.5`: `acos(0.875)` (the front end's fold of `asin`'s body),
//!   `atan` of the varying `y`, `tan(u - float(d))` (U-2, fix-fs-transc16);
//! - `fragment.85`: `atan(sqrt(b))` and `atan(tan(gl_FragColor))`, `atan`
//!   of computed fp16 lanes (Mesa's `CSEL.v2u16` range reduction and its
//!   `FMA.v2f16` polynomial).
//!
//! [`no_negzero_refusal`] pins that neither is refused for the -0.0 any
//! more. The reduced shapes compile byte-equal to Mesa.
//!
//! Every reference was drawn with `tools/mali/deqp_ref.sh --instrument
//! shim` (Mesa 26.2.1's G610 drm-shim, `--uniform-values`). The dEQP pairs
//! are verbatim from `tools/cts/deqp-es2-programs.sh` (VK-GL-CTS 93bca01).
//! `fragment.5`'s draw is byte-equal to `deqp_constres_nzb_allfeat_fragment_5`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_negzero_fs
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references that compile byte-equal to Mesa's, without the
/// `deqp_negzero_fs_` prefix.
const LOWERED: &[&str] = &["shape_atan0", "shape_later", "shape_cfold", "shape_sqrtu"];

/// Every reference of this file, without the prefix.
const ALL: &[&str] =
    &["allfeat_fragment_5", "allfeat_fragment_85", "shape_atan0", "shape_later", "shape_cfold", "shape_sqrtu"];

/// The message of `MaliError::NegZeroShared` (mali_codegen.rs), in part.
const NEGZERO: &str = "a -0.0 that a comparison reads";

/// `random.all_features.fragment.5`: `atan` of a constant with a zero
/// lane, compared later (`h - tan(vec2(4, -0.625) * g) != f`).
#[test]
#[ignore = "an fp16 transcendental of computed lanes (atan of a varying, tan of a computed lane: U-2) is refused past the -0.0 fold"]
fn allfeat_fragment_5() {
    mali_ref::assert_matches("deqp_negzero_fs_allfeat_fragment_5");
}

/// `random.all_features.fragment.85`: a nested load of `gl_FragColor`
/// with constant stores in a later `else` block.
#[test]
#[ignore = "atan of computed fp16 lanes (atan(sqrt(b)), atan(tan(gl_FragColor))) is refused past the -0.0 fold"]
fn allfeat_fragment_85() {
    mali_ref::assert_matches("deqp_negzero_fs_allfeat_fragment_85");
}

/// `const vec2 g = atan(vec2(1.25, 0.0))` compared with a varying: the
/// select and `ffma` rules.
#[test]
fn shape_atan0() {
    mali_ref::assert_matches("deqp_negzero_fs_shape_atan0");
}

/// A nested compare of a local whose store of a value that may be -0.0
/// (`a2.y * 0.0`) is in a later `else` block: the program-order rule.
#[test]
fn shape_later() {
    mali_ref::assert_matches("deqp_negzero_fs_shape_later");
}

/// A `log2` and an `exp2` of constant expressions (a constructor of int
/// and bool conversions, a `const` global): the front end's fold at fp32,
/// rounded once to fp16 (fragment.5's `e`, fragment.85's `c` and `u`).
#[test]
fn shape_cfold() {
    mali_ref::assert_matches("deqp_negzero_fs_shape_cfold");
}

/// `sqrt` of a mediump uniform: `FRSQ.f16` of the uniform's half in
/// place, then `FRCP.f16` (fragment.85's `sqrt(b)`).
#[test]
fn shape_sqrtu() {
    mali_ref::assert_matches("deqp_negzero_fs_shape_sqrtu");
}

/// Neither dEQP case is refused for a -0.0 any more. Whatever refuses
/// them now is a gap of another family.
#[test]
fn no_negzero_refusal() {
    let mut bad = Vec::new();
    for name in ["allfeat_fragment_5", "allfeat_fragment_85"] {
        let r = mali_ref::Reference::load(&format!("deqp_negzero_fs_{name}"));
        if let Err(e) = mali_ref::compile_pair(&r.vs, &r.fs) {
            if e.contains(NEGZERO) || !mali_ref::is_gap(&e) {
                bad.push(format!("{name}: {e}"));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Every reference parses: both shaders have a `main`, each has its
/// `.license`, and the trace is the reference's own.
#[test]
fn references_parse() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut bad = Vec::new();
    for name in ALL {
        let full = format!("deqp_negzero_fs_{name}");
        let r = mali_ref::Reference::load(&full);
        if !r.vs.contains("void main") || !r.fs.contains("void main") {
            bad.push(format!("{name}: a shader has no main"));
        }
        for ext in ["vert", "frag"] {
            if !dir.join(format!("{full}.{ext}.license")).is_file() {
                bad.push(format!("{name}: no .{ext}.license"));
            }
        }
        if !r.json.contains(&format!("\"trace\": \"{full}.trace\"")) {
            bad.push(format!("{name}: the trace is not {full}.trace"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The contract of every `deqp_negzero_fs_*` reference
/// (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_negzero_fs_", LOWERED, &[]);
}
