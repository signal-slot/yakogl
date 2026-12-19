// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2 ideas fs 1aca, cause 2 of plan #508 ideas-1aca-specular
//! (docs/notes/mali-fragcolor-lane.md section 5.7): the specular sum of an
//! unrolled loop, each lamp's `pow` times its constant vec4, lowered as
//! Mesa 26.2.1 draws it.
//!
//! - Lamp 1's `(0.3, 0.3, 0.5, 1.0)` shrinks to `(0.3, 0.5, 1.0)`, so its z
//!   and w lanes are one `ffma` each (`nir_fs/mates.rs`, `loop_pair_apart`;
//!   `nir_fs/vectorise.rs` packs them, `FMA.v2f16 .., 0x38000000.h11, ..`
//!   and `.., 0x3C000000.h11, ..`, then `MKVEC.v2i16`). A reader of one of
//!   them takes that lane, not a half of the packed word (`lane_tree`).
//! - Its x and y, one node of the walk, are Mesa's `vec2` on `.xx`
//!   sources, fused (`loop_vec2_op`: `FMA.v2f16 r1, r0.h00, u5.w0,
//!   r4.h00`), not one lane read twice.
//! - The next lamp's product of z and w is fused onto the packed word
//!   (`loop_used_once`: the walk's one node for x, y and z of `p * (0.2,
//!   0.2, 0.2, 1.0)` is read by one vector sum in Mesa;
//!   `FMA.v2f16 r0, r0^.h00, u7.w0, r2^`).
//!
//! The references `tools/mali/testdata/gm2_ideasspec_1..3` are Mesa 26.2.1
//! panfrost on drm-shim with `--uniform-values` (tools/mali/drm_shim_ref.sh),
//! each with its `.nir.sha`. Before these rules _1 and _2 were
//! `Defect(IrIndex)` (a half of the packed z and w read before its
//! `MKVEC`) and _3 `Defect(LaneCycle)`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_ideas_specular
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// Two lamps: lamp 1's z and w alone, packed as the colour's second word.
#[test]
fn gm2_ideasspec_1_matches_its_reference() {
    mali_ref::assert_matches("gm2_ideasspec_1");
}

/// 1aca's three lamps: lamp 2's z and w product fused onto lamp 1's packed
/// lanes.
#[test]
fn gm2_ideasspec_2_matches_its_reference() {
    mali_ref::assert_matches("gm2_ideasspec_2");
}

/// A third lamp of four different lanes.
#[test]
fn gm2_ideasspec_3_matches_its_reference() {
    mali_ref::assert_matches("gm2_ideasspec_3");
}
