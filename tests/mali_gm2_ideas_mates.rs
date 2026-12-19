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
//! nodes. Past the cycle each stopped at the next cause (the sums and the
//! colour word over the lone lanes); with plan #508 ideas-1aca-specular's
//! rules (tests/mali_gm2_ideas_specular.rs) each compiles, not byte-equal
//! yet for causes of their own, pinned here.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_ideas_mates
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// Each reference is past the cycle and compiles, with as many words as
/// Mesa's, not byte-equal yet: _1 and _2 load `v_dir` (`reflect`'s
/// operand) before the first lamp's direction, Mesa after it, and the
/// registers follow; _3's last lamp reads lamp 2's z sum as the low half
/// of its x and y word, one node of the walk (`FMA.v2f16 r3, r0.h00,
/// 0x38000000.h11, r1.h00`), Mesa as the low half of the z and w word
/// (`r3^.h00`). A reference that becomes byte-equal is printed.
#[test]
fn ideasmates_pair_the_loop_constants_as_mesa_does() {
    for name in ["gm2_ideasmates_1", "gm2_ideasmates_2", "gm2_ideasmates_3"] {
        let d = mali_ref::outcome(name).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
        if d.is_empty() {
            println!("{name}: byte-equal now");
            continue;
        }
        let words = d[0].lines().next().unwrap_or("");
        let same = words
            .strip_prefix("fs.fragment: ")
            .and_then(|w| w.split_once(" words ours, "))
            .is_some_and(|(o, r)| r.strip_suffix(" reference") == Some(o));
        assert!(d.len() == 1 && same, "{name}: differs elsewhere: {}", d.join("\n"));
    }
}
