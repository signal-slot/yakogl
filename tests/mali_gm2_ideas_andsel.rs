// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2 ideas (20) fs c565's function with an undivided last return on
//! the Mali (plan #508 ideas-c565-andsel), against the Mesa 26.2.1 drm-shim
//! reference `tools/mali/testdata/gm2_ideasop_6` byte for byte
//! (docs/notes/mali-ideas.md 5.6):
//!
//! - the last return `n.xyz - m.xyz` is the first return's `vec3(n - m)`
//!   (one `fadd` after CSE), the outer `if` fits the GL linker's peephole
//!   limit and its select on the kept `&&` is 32-bit too: `LSHIFT_AND.v2i16`,
//!   `S16_TO_S32` of the mask and one `CSEL.u32.eq` per lane over the inner
//!   chain, each lane narrowed after (`FADD.f32 r.h0`).
//!
//! c565 itself (gm2_ideas_2) and its function alone (gm2_ideasop_4), whose
//! last return divides, keep the 16-bit one-lane selects of 5.4
//! (`tests/mali_gm2_ideas_operand.rs`); they are checked here too, so that
//! this form does not take theirs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_ideas_andsel
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The function with an undivided last return: every select of the chain
/// 32-bit, the `&&`'s last.
#[test]
fn gm2_ideasop_6_the_wide_and_select_matches_its_reference() {
    mali_ref::assert_matches("gm2_ideasop_6");
}

/// The divided last return keeps the 16-bit one-lane `MUX.v2i16` on the
/// `iand` over the narrowed chain.
#[test]
fn gm2_ideasop_4_the_divided_chain_keeps_its_one_lane_selects() {
    mali_ref::assert_matches("gm2_ideasop_4");
}

/// c565 whole.
#[test]
fn gm2_ideas_2_c565_keeps_matching_its_reference() {
    mali_ref::assert_matches("gm2_ideas_2");
}
