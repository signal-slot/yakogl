// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_cfold4_*` of group B (plan #435,
//! item cfold4-lower-b): the CONST_FOLD matrix and vector-subscript
//! indexing shapes, `coords = coords.yzwx * 0.5` (or `.yx`) in an unrolled
//! loop over a mediump vector local that copies a highp attribute, its
//! passes stored into a matrix column or a vector lane. The pairs are
//! verbatim from the `.qpa` (`tools/mali/testdata/deqp_shapes/cfold4_*`);
//! `tests/mali_ref` does the compare.
//!
//! The lowering is the vector chain of nir/chain16.rs (`vs_vchain16`) with
//! two more of its forms:
//! - `vs_vchain16_select`: a lane write at a constant index, the front
//!   end's `bcsel(i == ivec4(0, 1, ..), x, old)` once the loop is unrolled,
//!   is per aligned pair either one arm or a 16-bit select under the
//!   constant mask (`MUX.v2i16 r0, r0^.h00, r1^.h00, u5.w1`, u5.w1 =
//!   0xffff0000); `vs_vchain16_shrink` makes a two-lane product that such a
//!   select reads one lane of that lane's product.
//! - `vs_vchain16_index`: a read of a matrix's columns at a uniform index
//!   is `nir_lower_indirect_derefs`' bisection of the index with `ilt`, the
//!   lower half first, each column cut into its aligned pairs.
//!
//! A group-B shape that is not byte-equal on the old walks (`mali-old-walks`;
//! the shader NIR path, the default, gives Mesa's words for [`SNIR_LOWERED`])
//! is not asserted there: [`LEFT`]
//! pins it to the gap's refusal it has now (`mali_ref::refusal_change`),
//! never a back-end defect.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_a mali_deqp_cfold4_b::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The group-B shapes not byte-equal on the old walks, with the gap's text each is
/// refused with (nir/walk.rs at `vs_vchain16_plain`: a chain shader with a
/// kept loop keeps the constant product's refusal).
const LEFT: &[(&str, &str)] = &[
    /* both loops are bounded by `ui_two` only; Mesa unrolls them by the
     * matrix's two columns (no loop in its words, the reads an
     * ICMP_OR/MUX ladder with fp16 NaN 0x7e00 for the columns never
     * written); the old walks keep them as loops */
    ("idx_mat2_dyn_dynloop", TEXT_CPROD),
    /* the read loop over `ui_four` is kept, as Mesa keeps it, but a kept
     * loop of the old walks carries the back end's hidden pass counter (LOOP_CAP, the
     * deliberate deviation of docs/notes/mali-loop-board-failures.md), so
     * their words cannot be Mesa's */
    ("idx_vecsub_vec4_dynloop_sub", TEXT_CPROD),
];

/// The references only the shader NIR path (`cfg(mali_snir)`, the default
/// Mali build) compiles byte-equal; on the old walks (`mali-old-walks`) their
/// tests are ignored.
const SNIR_LOWERED: &[&str] = &["idx_mat2_dyn_dynloop", "idx_vecsub_vec4_dynloop_sub"];

const TEXT_CPROD: &str = "Valhall: a constant product in a shape Mesa's algebraic rules move or fold";

/// `tmp[i] = coords.x; coords = coords.yx * 0.5` for `i < 2`, then
/// `tmp.x + tmp.y`, a `shaders.indexing.vector_subscript` vertex case: the
/// second pass is `MUX.v2i16 r0, r0^.h00, r1^.h00, u5.w1`
/// of the narrowed x and `y * 0.5` alone (`FMA.v2f16 r1, r0.h11, ..`).
#[test]
fn idx_vecsub_vec2_component() {
    mali_ref::assert_matches("deqp_cfold4_idx_vecsub_vec2_component");
}

/// `tmp[i] = coords` into a mat4 for `i < 4`, then `tmp[ui_zero] + ..
/// + tmp[ui_three]`, a `shaders.indexing.matrix_subscript` vertex case: each
/// read is `ICMP_OR.s32.lt.m1` of the index with 1, 3 and 2 and two
/// `MUX.v2i16` per compare, a column's pair of two products a
/// `MKVEC.v2i16` before the first compare that selects it.
#[test]
fn idx_mat4_static_dyn() {
    mali_ref::assert_matches("deqp_cfold4_idx_mat4_static_dyn");
}

/// A mat2 written and read in loops bounded by `ui_two`.
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap; pinned by left_pinned")]
fn idx_mat2_dyn_dynloop() {
    mali_ref::assert_matches("deqp_cfold4_idx_mat2_dyn_dynloop");
}

/// A vec4's lanes written in a static loop, summed in a loop bounded by
/// `ui_four`.
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap; pinned by left_pinned")]
fn idx_vecsub_vec4_dynloop_sub() {
    mali_ref::assert_matches("deqp_cfold4_idx_vecsub_vec4_dynloop_sub");
}

/// On the old walks each shape of [`LEFT`] is refused as a gap or compiles to
/// Mesa's words (a change is printed), never a back-end defect.
#[test]
fn left_pinned() {
    let snir = if cfg!(mali_snir) { SNIR_LOWERED } else { &[] };
    let changed: Vec<String> = LEFT
        .iter()
        .filter(|(n, _)| !snir.contains(n))
        .filter_map(|(n, gap)| mali_ref::refusal_change(&format!("deqp_cfold4_{n}"), gap))
        .collect();
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}
