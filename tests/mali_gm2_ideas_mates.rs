// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2 ideas fs 1aca, cause 1 of plan #508 ideas-1aca-mates
//! (docs/notes/mali-fragcolor-lane.md section 5.6): `nir_opt_vectorize`'s
//! `alu_srcs_equal` on the constant of an unrolled loop's vector
//! instruction once `nir_opt_shrink_vectors` has kept each of its
//! components once. Lamp 1's `(0.3, 0.3, 0.5, 1.0)` is `(0.3, 0.5, 1.0)`,
//! so its z and w products are two lanes (`FMA.v2f16 .., 0x38000000.h11,
//! ..`, `FMA.v2f16 .., 0x3C000000.h11, ..`, then `MKVEC.v2i16`). Lamp 2's
//! `(0.2, 1.0)` keeps z and w one pair. `nir_fs/mates.rs`
//! (`loop_const_pair`) pairs them so. Before, the two constants always
//! shared, and the pair was taken again by `lane_tree`: `Defect(LaneCycle)`.
//!
//! The references `tools/mali/testdata/gm2_ideasmates_1..3` are Mesa 26.2.1
//! panfrost on drm-shim with `--uniform-values`, each under 255 pair
//! nodes. Past the cycle each stops at the next cause (the sums and the
//! colour word over the lone lanes; plan #508's next 1aca items), pinned
//! here. Once one compiles, it must be byte-equal.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_ideas_mates
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const LANE_CYCLE: &str = "LaneCycle";
const FS_OPERAND: &str = "a fragment shader operand of a form or in a place no reference draws";
const IR_INDEX: &str = "IrIndex";

/// Each reference is past the cycle. One that compiles is byte-equal to
/// Mesa's; one that does not stops where the next cause stands: the lone z
/// and w lanes read alone as a word of the colour (`IrIndex`, _1 and _3),
/// or under the material's product (FS_OPERAND, _2).
#[test]
fn ideasmates_pair_the_loop_constants_as_mesa_does() {
    for (name, next) in
        [("gm2_ideasmates_1", IR_INDEX), ("gm2_ideasmates_2", FS_OPERAND), ("gm2_ideasmates_3", IR_INDEX)]
    {
        match mali_ref::outcome(name) {
            Ok(d) => assert!(d.is_empty(), "{name}: compiles, not byte-equal: {}", d.join("\n")),
            Err(e) => {
                assert!(!e.contains(LANE_CYCLE), "{name}: the constants' lanes cycle again: {e}");
                assert!(e.contains(next), "{name}: refused elsewhere: {e}");
            }
        }
    }
}
