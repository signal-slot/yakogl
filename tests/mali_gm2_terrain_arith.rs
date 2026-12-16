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
//! and fused differences (gm2_terrarith_8). The other references keep a
//! refusal, each pinned by its text so that one that moves is named.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_terrain_arith
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use std::sync::{Mutex, MutexGuard};

/// One test at a time: the compiler's scratch arena and record cache are
/// process-wide ([`mali_ref::compile_pair`] locks its own calls only).
static COMPILING: Mutex<()> = Mutex::new(());

fn one_at_a_time() -> MutexGuard<'static, ()> {
    COMPILING.lock().unwrap_or_else(|p| p.into_inner())
}

const VS: &str = "attribute vec4 a_pos;\nattribute vec4 a_x;\nvarying mediump vec4 x;\n\
                  void main(void)\n{\n    x = a_x;\n    gl_Position = a_pos;\n}\n";

const ARITH: &str = "arithmetic other than +, -, *";
const OPERAND: &str = "a fragment shader operand of a form or in a place no reference draws";
const LANE: &str = "a gl_FragColor lane other than the varying's own lane or a constant";
const MIXED: &str = "a fragment shader that mixes highp and mediump or lowp float values";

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

/// The references this item does not lower, each with the refusal it
/// keeps (docs/notes/mali-fs-arith.md 5.6); gm2_terrarith_7 compiles and
/// differs from Mesa's words (the vectorisation of two scalar chains).
#[test]
fn the_other_references_keep_their_refusals() {
    let _one = one_at_a_time();
    let pins = [
        ("gm2_terrarith_1", OPERAND),
        ("gm2_terrarith_4", OPERAND),
        ("gm2_terrarith_5", LANE),
        ("gm2_terrarith_6", LANE),
        ("gm2_terrarith_9", MIXED),
    ];
    let moved: Vec<String> = pins.iter().filter_map(|(n, t)| mali_ref::refusal_change(n, t)).collect();
    assert!(moved.is_empty(), "{}", moved.join("\n"));
    mali_ref::assert_contract(
        "gm2_terrarith_",
        &["gm2_terrarith_2", "gm2_terrarith_3", "gm2_terrarith_8"],
        &["gm2_terrarith_7"],
    );
}

/// What the rules do not take stays refused: `floor` of a uniform's lane
/// and of a select; a mediump operation on the highp helper's result
/// (Mesa narrows it at the return, gm2_terrarith_9) is not computed at
/// fp32.
#[test]
fn the_shapes_no_reference_draws_stay_refused() {
    let _one = one_at_a_time();
    let fs = |body: &str| format!("precision mediump float;\nuniform vec4 u;\nvarying vec4 x;\n{body}\n");
    mali_ref::assert_refused(VS, &fs("void main(void)\n{\n    gl_FragColor = floor(u);\n}"), ARITH);
    mali_ref::assert_refused(
        VS,
        &fs("void main(void)\n{\n    gl_FragColor = floor(x.x > 0.5 ? x : u);\n}"),
        "is not lowered yet",
    );
    mali_ref::assert_refused(
        VS,
        &fs("vec4 wrap(highp vec4 s)\n{\n    return mod((s * 13.0 + 1.0) * s, 97.0);\n}\n\
             void main(void)\n{\n    gl_FragColor = wrap(x) * 0.5;\n}"),
        MIXED,
    );
}
