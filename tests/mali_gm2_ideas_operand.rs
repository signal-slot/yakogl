// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2 ideas (20) fs c565's select on the `&&` of two fp16 compares on
//! the Mali (plan #508 fix-op-ideas, FS_OPERAND), against the Mesa 26.2.1
//! drm-shim references `tools/mali/testdata/gm2_ideasop_*` and `gm2_ideas_2`
//! (docs/notes/mali-ideas.md 5):
//!
//! - `a.w == 0.0 && b.w == 0.0` whose two compares are each read again by a
//!   later `if` stays the 16-bit `iand` of the two masks in Mesa
//!   (`LSHIFT_AND.v2i16 r1, r4^.h00, 0x0.b00, r1^`), and a select of two
//!   lanes on it is one `MUX.v2i16` of pairs: gm2_ideasop_8 and _9, byte
//!   for byte;
//! - a compare read only by the `&&` is nir_opt_algebraic.py:1213's
//!   `feq(fadd(fabs(a), fabs(b)), 0.0)` in Mesa, which the walk does not
//!   have: gm2_ideasop_1..3 stay refused as an operand form;
//! - c565 itself (gm2_ideas_2) and its function alone (gm2_ideasop_4, _6)
//!   pass the mask and stop at the next step, the fp32 select chain of a
//!   function's return and the divide of a uniform's lanes;
//! - `pow(max(0.0, dot(..)), #k)` (gm2_ideasop_7) is byte-equal.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_ideas_operand
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const FS_OPERAND: &str = "a fragment shader operand of a form or in a place no reference draws";
const COLOUR_FORM: &str = "a gl_FragColor lane other than the varying's own lane or a constant";

/// References of `names` that are not refused with `text`, each with what
/// it does instead.
fn not_refused_with(names: &[&str], text: &str) -> Vec<String> {
    names
        .iter()
        .filter_map(|n| match mali_ref::outcome(n) {
            Err(e) if e.contains(text) => None,
            Err(e) => Some(format!("{n}: refused with another text: {e}")),
            Ok(d) if d.is_empty() => Some(format!("{n}: compiles byte-equal now; move it to the byte-equal tests")),
            Ok(d) => Some(format!("{n}: compiles with other words than Mesa's: {}", d[0])),
        })
        .collect()
}

/// Three `if`s on a mediump local, the `&&` first: both compares are read
/// again, the masks are joined by `LSHIFT_AND.v2i16` and the select is one
/// `MUX.v2i16 r2, r3^, r2^, r1.h00` of pairs.
#[test]
fn gm2_ideasop_8_and_mask_read_again_matches_its_reference() {
    mali_ref::assert_matches("gm2_ideasop_8");
}

/// The same with the `&&` last.
#[test]
fn gm2_ideasop_9_and_mask_last_matches_its_reference() {
    mali_ref::assert_matches("gm2_ideasop_9");
}

/// `pow(max(0.0, dot(v.xyz, u.xyz)), 24.0)`, c565's specular term alone.
#[test]
fn gm2_ideasop_7_pow_matches_its_reference() {
    mali_ref::assert_matches("gm2_ideasop_7");
}

/// A compare that only the `&&` reads: Mesa folds the two `feq` into one
/// compare of `|a| + |b|`, a program the walk does not make.
#[test]
fn an_and_of_a_compare_read_once_stays_an_operand_refusal() {
    let moved = not_refused_with(&["gm2_ideasop_1", "gm2_ideasop_2", "gm2_ideasop_3"], FS_OPERAND);
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}

/// c565 whole and its four-return function: the `&&` mask is taken, and the
/// refusal is the next step's (a function's fp32 return selects, the
/// uniform's divide).
#[test]
fn c565_and_its_function_stop_after_the_mask() {
    let moved = not_refused_with(&["gm2_ideas_2", "gm2_ideasop_4", "gm2_ideasop_6"], COLOUR_FORM);
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}
