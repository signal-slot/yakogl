// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the `tools/mali/testdata/deqp_t3gap_*` references: the
//! Mesa 26.2.1 references that a step of `docs/notes/mali-lowering-schedule.md`
//! section 5.4 (Train 3) lacked (plan #387 item `train3-refgaps`,
//! `docs/notes/mali-train3-refs.md`). Each is drawn on Mesa 26.2.1's G610
//! drm-shim with `tools/mali/deqp_ref.sh <vert> <frag> <prefix> --instrument shim`.
//!
//! ```text
//! reference                    case (dEQP-GLES2.functional.shaders.)             step
//! vsunif_array_member_dynidx   struct.local.array_member_dynamic_index_vertex    vsunif V3
//! vsunif_struct_array_dynidx   struct.local.struct_array_dynamic_index_vertex    vsunif V3
//! vsunif_nested_struct_array_dynidx
//!                              struct.local.nested_struct_array_dynamic_index_vertex   vsunif V3
//! mixprec2_rnd_tex145          random.texture.fragment.145                     mixprec2 M2-3
//! ```
//!
//! [`contract`] checks every `deqp_t3gap_*` reference on disk
//! (`mali_ref::assert_contract_with`): each of [`DIFFERS`] keeps compiling,
//! and every other one compiles or is refused as a gap, never a back-end
//! defect or a panic. A reference that gets better (byte-equal now, or
//! compiling where it was refused) is printed, not a failure. The shader NIR
//! path gives Mesa's words for all four ([`MATCHED`]); their tests are
//! `#[ignore]`d on the old walks only.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_d mali_deqp_t3gap::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references the compiler makes byte-equal, without the
/// `deqp_t3gap_` prefix: all four on the shader NIR path only.
#[cfg(mali_snir)]
const MATCHED: &[&str] = &[
    "vsunif_array_member_dynidx",
    "vsunif_nested_struct_array_dynidx",
    "vsunif_struct_array_dynidx",
    "mixprec2_rnd_tex145",
];
#[cfg(not(mali_snir))]
const MATCHED: &[&str] = &[];

/// The references the old walks compile with other words than Mesa's.
#[cfg(not(mali_snir))]
const DIFFERS: &[&str] =
    &["vsunif_array_member_dynidx", "vsunif_nested_struct_array_dynidx", "vsunif_struct_array_dynidx"];
#[cfg(mali_snir)]
const DIFFERS: &[&str] = &[];

fn reference(name: &str) -> mali_ref::Reference {
    mali_ref::Reference::load(&format!("deqp_t3gap_{name}"))
}

fn differences(name: &str) -> Result<Vec<String>, String> {
    let r = reference(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs)?;
    Ok(mali_ref::differences_members(&r, &pair, false))
}

fn assert_matches(name: &str) {
    let d = differences(name).unwrap_or_else(|e| panic!("deqp_t3gap_{name}: the pair is refused: {e}"));
    assert!(d.is_empty(), "deqp_t3gap_{name}: differs from its reference:\n{}", d.join("\n"));
}

/// The contract of every `deqp_t3gap_*` reference.
#[test]
fn contract() {
    mali_ref::assert_contract_with("deqp_t3gap_", MATCHED, DIFFERS, |name| {
        differences(name.strip_prefix("deqp_t3gap_").unwrap_or(name))
    });
}

/// The old walks compile it: `vs.varying` is 29 words both, the first
/// differing instruction is `[1]`, where they build an `ICMP_OR.u32.eq.m1` /
/// `CSEL.u32.eq` select tree against Mesa's `ICMP_OR.s32.lt.m1` one (step V3).
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "compiles but differs: vs.varying instruction 1 (Mesa's ICMP_OR.s32.lt.m1 select tree order against our ICMP_OR.u32.eq / CSEL tree; step V3)"
)]
fn vsunif_array_member_dynidx() {
    assert_matches("vsunif_array_member_dynidx");
}

/// On the old walks `vs.position` is 24 words against Mesa's 70: Mesa keeps
/// the nested struct array in thread-local storage (`STORE.*
/// thread_local_pointer`, step V4's mechanism); ours is a different
/// 24-word sequence.
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "compiles but differs: vs.position 24 words ours, 70 Mesa's (Mesa's thread-local storage of the nested struct array; step V4)"
)]
fn vsunif_nested_struct_array_dynidx() {
    assert_matches("vsunif_nested_struct_array_dynidx");
}

/// On the old walks `vs.varying` is 38 words both; the first differing
/// instruction is `[1]`, the same select-tree order as `array_member_dynidx` (step V3).
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "compiles but differs: vs.varying instruction 1 (Mesa's ICMP_OR.s32.lt.m1 select tree order against our ICMP_OR.u32.eq / CSEL tree; step V3)"
)]
fn vsunif_struct_array_dynidx() {
    assert_matches("vsunif_struct_array_dynidx");
}

/// The old walks refuse it as a gap, the mixed-precision text: a 32-bit `Fneg` operand of the fp32 product at
/// the return site (`mali-mixprec2-lowering.md` M2-3; `random.texture.fragment.145`
/// has no `.qpa` of the tip's host measure in the tree, so the source is the
/// null-target `deqp-gles2` run of `docs/notes/mali-train3-refs.md`).
#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "refused: a fragment shader that mixes highp and mediump or lowp float values (M2-3, the Fneg operand)"
)]
fn mixprec2_rnd_tex145() {
    assert_matches("mixprec2_rnd_tex145");
}
