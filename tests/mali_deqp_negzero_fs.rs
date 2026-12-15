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
//! [`shape_cfold`] and [`shape_sqrtu`].
//!
//! Neither dEQP program is byte-equal yet: both are then refused with
//! `MaliError::Arithmetic` (`mali_codegen.rs`, "arithmetic other than
//! +, -, * ... is not lowered yet"), a gap of the fp16 transcendental
//! family of computed lanes (ledger-c4's U-2, plan #494 item
//! fix-fs-transc16), not of the -0.0 fold. Each construct alone, through
//! the same compile, and the rows of the Mesa reference it stands for
//! (the `.expect.json` `fs.fragment` text, 0-based):
//!
//! - `fragment.85`, `atan(sqrt(b))` (and `atan(b)` of a plain mediump
//!   uniform): refused at atan's range-reduction `bcsel` of a non-constant
//!   fp16 lane. Mesa rows 8-37: `FCMP_OR.v2f16.ge.m1` / `CSEL.v2u16.eq`
//!   range reduction, the `FMA.v2f16` polynomial of `u3`-`u5`, `MUX.v2i16`
//!   and the `LSHIFT_AND.v2i16` / `LSHIFT_OR.v2i16` sign transfer. No fp16
//!   `atan` of a non-constant lane is lowered in the fragment walk.
//! - `fragment.5`, `atan(vec3(y, -1.25, false))` of the varying `y`:
//!   the same `bcsel` refusal. Mesa rows 10-25 and 74-76.
//! - `fragment.5`, `tan(u - float(d))`: refused at its `fsin` of a
//!   computed fp16 lane. Mesa rows 62-88 (`FSIN_TABLE.u6`,
//!   `FCOS_TABLE.u6`, `FMA_RSCALE.f32`, `FRCP.f16`).
//! - `fragment.5`, `sqrt(asin(float(q)))` with `q` a `const bool`
//!   (false): refused at the `fsqrt` of the folded constant; Mesa folds
//!   it away (no row).
//! - `fragment.5`, `texture2DProj(a, sqrt(exp2(vec3(1, d, c) + b)))`:
//!   refused at the `fexp2` of a vector with constant and computed lanes.
//!   Mesa rows 116-141 (`FMA_RSCALE.f32` / `FEXP.f32`, `TEX_SINGLE`).
//!
//! [`refused_past_negzero`] pins that both are refused with that gap and
//! not for a -0.0; when the family lands they compile, and that test and
//! [`contract`] report the change for the owner to make them byte
//! compares. The reduced shapes compile byte-equal to Mesa.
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

/// The message of `MaliError::Arithmetic` (mali_codegen.rs), in part.
const ARITHMETIC: &str = "arithmetic other than +, -, *";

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

/// Both dEQP programs (`random.all_features.fragment.5`: `atan` of a
/// constant with a zero lane, compared later; `.85`: a nested load of
/// `gl_FragColor` with constant stores in a later `else` block) are no
/// longer refused for a -0.0: what refuses them now is the `Arithmetic`
/// gap of fp16 transcendentals of computed lanes (see the file's header,
/// case by case). A pair that compiles is printed for the owner of that
/// family, as [`mali_ref::assert_contract`] does.
#[test]
fn refused_past_negzero() {
    let mut bad = Vec::new();
    for name in ["allfeat_fragment_5", "allfeat_fragment_85"] {
        let r = mali_ref::Reference::load(&format!("deqp_negzero_fs_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(_) => println!("{name}: compiles past the transcendental gap"),
            Err(e) if e.contains(NEGZERO) => bad.push(format!("{name}: still refused for a -0.0: {e}")),
            Err(e) if !e.contains(ARITHMETIC) || !mali_ref::is_gap(&e) => bad.push(format!("{name}: {e}")),
            Err(_) => {}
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
