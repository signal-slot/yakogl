// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2 ideas (20) fs c565 on the Mali (plan #508 fix-op-ideas,
//! FS_OPERAND), against the Mesa 26.2.1 drm-shim references
//! `tools/mali/testdata/gm2_ideasop_*` and `gm2_ideas_2`
//! (docs/notes/mali-ideas.md 5):
//!
//! - `a.w == 0.0 && b.w == 0.0` whose two compares are each read again by a
//!   later `if` stays the 16-bit `iand` of the two masks in Mesa
//!   (`LSHIFT_AND.v2i16 r1, r4^.h00, 0x0.b00, r1^`), and a mediump local's
//!   select of two lanes on it is one `MUX.v2i16` of pairs: gm2_ideasop_8
//!   and _9, byte for byte;
//! - c565's function, an inlined call's three early returns over a
//!   difference of quotients: the two inner `if`s 32-bit selects of the
//!   widened sides (`F16_TO_F32`, `S16_TO_S32`, `CSEL.u32.eq`), the `&&`'s
//!   a 16-bit select of each lane over the chain narrowed (`FADD.f32 r.h0`,
//!   `MUX.v2i16`), and the uniform's divide fused (`FRCP.f16 r4,
//!   u2.w1.h11`, `FMA.v2f16 r1, u2.w0, r4^.h00, r1^.neg`): gm2_ideasop_4
//!   (the function alone) and gm2_ideas_2 (c565 whole), byte for byte;
//! - a compare read only by the `&&` is nir_opt_algebraic.py:1213's
//!   `feq(fadd(fabs(a), fabs(b)), 0.0)` in Mesa, which the walk does not
//!   have: gm2_ideasop_1..3 stay refused as an operand form on the old
//!   walks, and are byte-equal on the shader NIR path (`mali-shader-nir`);
//! - the same function with an undivided last return (gm2_ideasop_6), 32-bit
//!   at every level in Mesa, is `tests/mali_gm2_ideas_andsel.rs`'s;
//! - `pow(max(0.0, dot(..)), #k)` (gm2_ideasop_7) is byte-equal.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_ideas_operand
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[cfg(not(feature = "mali-shader-nir"))]
const FS_OPERAND: &str = "a fragment shader operand of a form or in a place no reference draws";

/// References of `names` that are not refused with `text`, each with what
/// it does instead.
#[cfg(not(feature = "mali-shader-nir"))]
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
#[cfg(not(feature = "mali-shader-nir"))]
#[test]
fn an_and_of_a_compare_read_once_stays_an_operand_refusal() {
    let moved = not_refused_with(&["gm2_ideasop_1", "gm2_ideasop_2", "gm2_ideasop_3"], FS_OPERAND);
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}

/// The same three on the shader NIR path, which runs Mesa's
/// nir_opt_algebraic: byte-equal to their references.
#[cfg(feature = "mali-shader-nir")]
#[test]
fn an_and_of_a_compare_read_once_matches_its_reference_on_the_shader_nir_path() {
    for n in ["gm2_ideasop_1", "gm2_ideasop_2", "gm2_ideasop_3"] {
        mali_ref::assert_matches(n);
    }
}

/// c565's function alone, normalized: the fp32 selects of the two inner
/// `if`s, the `&&`'s one-lane selects over the chain narrowed, the `vec2`
/// of x and y where `normalize`'s product reads them.
#[test]
fn gm2_ideasop_4_the_return_chain_matches_its_reference() {
    mali_ref::assert_matches("gm2_ideasop_4");
}

/// c565 whole (its text is the corpus's `ideas` fragment shader c565's).
#[test]
fn gm2_ideas_2_c565_matches_its_reference() {
    mali_ref::assert_matches("gm2_ideas_2");
}
