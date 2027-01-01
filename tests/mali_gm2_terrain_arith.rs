// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The arithmetic of glmark2's terrain noise pass (terrain fs `1637` of
//! `tests/fixtures/mali_glmark2_verdicts.txt`, the ARITH refusal) on the
//! Mali, against the Mesa 26.2.1 drm-shim references
//! `tools/mali/testdata/gm2_terrarith_1..9` (docs/notes/mali-fs-arith.md
//! section 5; plan #508 fix-arith-terrain).
//!
//! Lowered, byte for byte in every region: `mod` by a constant at fp16
//! (gm2_terrarith_2), the same in a helper with a highp parameter, which
//! stays fp32 (gm2_terrarith_3), and the gradients' `floor`s of products
//! and fused differences (gm2_terrarith_8). On the old walks the other
//! references keep a refusal, each pinned by its text so that one that moves
//! is named (gm2_terrarith_7 compiles to other words); the shader NIR path
//! gives Mesa's words for those of this file's pins and for _7.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_terrain_arith
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use std::sync::{Mutex, MutexGuard};

/// One test at a time: the compiler's scratch arena and record cache are
/// process-wide ([`mali_ref::compile_pair`] locks its own calls only).
static COMPILING: Mutex<()> = Mutex::new(());

fn one_at_a_time() -> MutexGuard<'static, ()> {
    COMPILING.lock().unwrap_or_else(|p| p.into_inner())
}

#[cfg(not(mali_snir))]
const VS: &str = "attribute vec4 a_pos;\nattribute vec4 a_x;\nvarying mediump vec4 x;\n\
                  void main(void)\n{\n    x = a_x;\n    gl_Position = a_pos;\n}\n";

#[cfg(not(mali_snir))]
const ARITH: &str = "arithmetic other than +, -, *";
const OPERAND: &str = "a fragment shader operand of a form or in a place no reference draws";
const LANE: &str = "a gl_FragColor lane other than the varying's own lane or a constant";

/// `mod(x * 5.0 + 0.5, 37.0)`: the product by the folded `1/37` an `FMA`
/// with -0.0, `FROUND.v2f16.rtn` of the pair, then `FMA.v2f16 r0, u3.w0,
/// r2^, r0^` with `-37.0` first; both constants pushed pairs.
#[test]
fn mod_by_a_constant_matches_its_reference() {
    let _one = one_at_a_time();
    mali_ref::assert_matches("gm2_terrarith_2");
}

/// The same `mod` in a helper whose parameter is highp: every operation
/// of the helper a scalar fp32 one on the load's own words (`FMA.f32`,
/// `FROUND.f32.rtn`), `1/97` an fp32 FAU word, the result narrowed a lane
/// at the colour.
#[test]
fn the_highp_helper_stays_fp32_and_matches_its_reference() {
    let _one = one_at_a_time();
    mali_ref::assert_matches("gm2_terrarith_3");
}

/// `floor(j * 0.25)` and `floor(j - 4.0 * a)`: the first `floor` one
/// instruction for its two readers, `j - 4a` one `FMA` of the negated
/// product, and 0.75 and 3.0 both pushed.
#[test]
fn the_gradient_floors_match_their_reference() {
    let _one = one_at_a_time();
    mali_ref::assert_matches("gm2_terrarith_8");
}

/// The references this item does not lower, each byte-equal on the shader
/// NIR path and with the refusal the old walks keep
/// (docs/notes/mali-fs-arith.md 5.6; gm2_terrarith_9 is
/// tests/mali_gm2_terrain_highp.rs's); on the old walks gm2_terrarith_7
/// compiles and differs from Mesa's words (the vectorisation of two scalar
/// chains).
#[test]
fn the_other_references_keep_their_refusals() {
    let _one = one_at_a_time();
    let pins = [("gm2_terrarith_1", OPERAND), ("gm2_terrarith_4", OPERAND), ("gm2_terrarith_5", LANE)];
    if cfg!(mali_snir) {
        pins.iter().for_each(|(n, _)| mali_ref::assert_matches(n));
        mali_ref::assert_matches("gm2_terrarith_7");
    } else {
        let moved: Vec<String> = pins.iter().filter_map(|(n, t)| mali_ref::refusal_change(n, t)).collect();
        assert!(moved.is_empty(), "{}", moved.join("\n"));
    }
    mali_ref::assert_contract(
        "gm2_terrarith_",
        /* gm2_terrarith_6 is tests/mali_gm2_terrain_fsat.rs's (rule 4) */
        &["gm2_terrarith_2", "gm2_terrarith_3", "gm2_terrarith_6", "gm2_terrarith_8"],
        &["gm2_terrarith_7"],
    );
}

/// What the rules do not take stays held back on the old walks: `floor` of
/// a uniform's lane and of a select, each its Mesa reference's pair
/// (gm2snir_terrarith_floor_u, gm2snir_terrarith_floor_sel). Refused as a
/// gap, or byte-equal to the reference (printed), it passes; admitted with
/// other words than Mesa's, it fails (`mali_ref::assert_held`). (A mediump
/// operation on the highp helper's result, gm2_terrarith_9, is
/// tests/mali_gm2_terrain_highp.rs's.) The shader NIR path takes both: the
/// test below.
#[cfg(not(mali_snir))]
#[test]
fn the_shapes_no_reference_draws_stay_refused() {
    let _one = one_at_a_time();
    let fs = |body: &str| format!("precision mediump float;\nuniform vec4 u;\nvarying vec4 x;\n{body}\n");
    for (name, body, gap) in [
        ("gm2snir_terrarith_floor_u", "void main(void)\n{\n    gl_FragColor = floor(u);\n}", ARITH),
        (
            "gm2snir_terrarith_floor_sel",
            "void main(void)\n{\n    gl_FragColor = floor(x.x > 0.5 ? x : u);\n}",
            "is not lowered yet",
        ),
    ] {
        let r = mali_ref::Reference::load(name);
        assert_eq!(
            (r.vs.as_str(), r.fs.as_str()),
            (VS, fs(body).as_str()),
            "{name}: the reference is the shape's pair"
        );
        mali_ref::assert_held(name, gap);
    }
}

/// The same two shapes on the shader NIR path, byte-equal to their Mesa
/// references: `floor(u)` (gm2snir_terrarith_floor_u), and `floor` of a
/// `?:` of a mediump varying and a mediump uniform, whose temporary is
/// mediump as lower_precision makes it (both lone reads are lowerable,
/// lower_precision.cpp:345-355): the select of 16-bit pairs
/// (gm2snir_terrarith_floor_sel).
#[cfg(mali_snir)]
#[test]
fn the_shapes_without_a_glmark2_reference_match_mesa_on_the_shader_nir_path() {
    let _one = one_at_a_time();
    mali_ref::assert_matches("gm2snir_terrarith_floor_u");
    mali_ref::assert_matches("gm2snir_terrarith_floor_sel");
}
