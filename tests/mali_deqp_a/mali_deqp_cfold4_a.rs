// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_cfold4_*` of group A (plan #435,
//! items cfold4-refs and cfold4-lower-a): the CONST_FOLD loop-indexing
//! shapes of temporaries and varyings, `coords = coords * 0.5` in a loop
//! over a mediump vector local that copies a highp attribute. The pairs are
//! verbatim from the `.qpa` (`tools/mali/testdata/deqp_shapes/cfold4_*`);
//! `tests/mali_ref` does the compare.
//!
//! The lowering is the vector chain of nir/chain16.rs (`vs_vchain16_ok`,
//! `vs_vchain16`): lower_precision narrows the local's whole tree
//! (`V2F32_TO_V2F16 r0, r0^, r1^`), each pass's constant times a 16-bit
//! product with a constant is folded at fp16, the folded one first
//! (nir_opt_algebraic.py:2406), and the lanes are joined by the narrowed
//! pair they read, so the sums fuse.
//!
//! A group-A shape that is not byte-equal on the old walks (`mali-old-walks`;
//! the shader NIR path, the default, gives Mesa's words for [`SNIR_LOWERED`])
//! is not asserted there: its test is `#[ignore]`d and [`LEFT`] pins it to a gap's refusal or a
//! compile (`mali_ref::refusal_change`), never a back-end defect.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_a mali_deqp_cfold4_a::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The group-A shapes not byte-equal on the old walks, with the gap's text each is
/// refused with now, or was refused with before the vector chain (`a
/// constant product ...`) for one that compiles.
const LEFT: &[(&str, &str)] = &[
    /* refused: the read loop over `ui_four` keeps its run-time index's
     * selects, more than the chain's own forms (nir/walk.rs at
     * `vs_vchain16_plain`); Mesa's sum is an ICMP_OR/MUX ladder with fp16
     * NaN (0x7e00) for the undefined lanes */
    ("idx_tmp_vec2_static_dynloop", TEXT_CPROD),
    /* the fragment shader's `res += var[i]` over `ui_four`: a 16-bit
     * select the fragment walk has no form of (nir_fs/instr_int.rs) */
    ("idx_varying_vec2_static_dynloop", TEXT_ARITH),
];

/// The references only the shader NIR path (`cfg(mali_snir)`, the default
/// Mali build) compiles byte-equal; on the old walks (`mali-old-walks`) their
/// tests are ignored.
const SNIR_LOWERED: &[&str] = &["idx_tmp_vec2_static_dynloop", "idx_varying_vec2_static_dynloop"];

const TEXT_CPROD: &str = "Valhall: a constant product in a shape Mesa's algebraic rules move or fold";

const TEXT_ARITH: &str = "Valhall: arithmetic other than +, -, * and a dot or matrix product";

/// `arr[i] = coords; coords *= 0.5` for `i < ui_four`, then the sum of the
/// four lanes (`indexing.tmp_array.vec4_dynamic_loop_write_static_read_vertex`):
/// `FMA.v2f16 r2, 0x34000000.h11, r0, r2^`, the folded 0.25 first.
#[test]
fn idx_tmp_vec4_dyn_staticloop() {
    mali_ref::assert_matches("deqp_cfold4_idx_tmp_vec4_dyn_staticloop");
}

/// (`indexing.tmp_array.vec2_static_loop_write_dynamic_loop_read_vertex`)
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap; pinned by left_pinned")]
fn idx_tmp_vec2_static_dynloop() {
    mali_ref::assert_matches("deqp_cfold4_idx_tmp_vec2_static_dynloop");
}

/// (`indexing.varying_array.vec2_static_loop_write_dynamic_loop_read`)
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap; pinned by left_pinned")]
fn idx_varying_vec2_static_dynloop() {
    mali_ref::assert_matches("deqp_cfold4_idx_varying_vec2_static_dynloop");
}

/// (`indexing.varying_array.vec4_dynamic_loop_write_static_loop_read`):
/// the vertex chain, and the fragment shader's unrolled `res += var[i]`
/// with each element loaded and converted in its pass, before the pass's
/// two `FADD.v2f16` (plan #494 fix-fs-cfold-chain16).
#[test]
fn idx_varying_vec4_dyn_staticloop() {
    mali_ref::assert_matches("deqp_cfold4_idx_varying_vec4_dyn_staticloop");
}

/// Each shape of [`LEFT`] is refused as a gap or compiles (a change is
/// printed), never a back-end defect.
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
