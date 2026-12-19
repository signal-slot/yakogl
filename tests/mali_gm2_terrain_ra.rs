// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali register allocator's retry in the full register file, as
//! Mesa's `bi_register_allocate` makes it (bi_ra.c:1274-1292): a program
//! the split file (r0-r15, r48-r63; 32 work registers, two threads a core)
//! does not hold is allocated again in all 64 registers, one thread a core,
//! and its descriptor says `64_PER_THREAD` (`pan_register_allocation`).
//! glmark2's terrain noise pass (terrain fs `1637` of
//! `tests/fixtures/mali_glmark2_verdicts.txt`) is one such program (plan
//! #508 terrain-1637-ra, rule 7 of docs/notes/mali-fs-arith.md 5.3); it
//! still stops earlier, at its own walk rules.
//!
//! The references `tools/mali/testdata/gm2_terrara_<n>` (Mesa 26.2.1
//! panfrost on drm-shim, `tools/mali/drm_shim_ref.sh run ...
//! --uniform-values`, `pan_ref_diff.py extract --draw`, `nir_refs.sh` for
//! the `.nir.sha`) are original shapes of one form: `n` highp vec4
//! temporaries of the varying, their sum, then each temporary read again
//! against the sum, so all `n` are live at once. Mesa's shaderdb lines:
//!
//! | Reference | n | Registers used | Threads | work_reg_count |
//! |---|---|---|---|---|
//! | gm2_terrara_1 | 6 | 31 | 2 | 32 |
//! | gm2_terrara_2 | 7 | 37 | 1 | 64 |
//! | gm2_terrara_3 | 10 | 49 | 1 | 64 |
//!
//! Each is compared in every region, the work register count (the
//! trace's `Register allocation`) included.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_terrain_ra
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use yakogl::mali::genxml::v10::ShaderRegisterAllocation;
use yakogl::mali::program::register_allocation;

/// The fragment program's work register count and the descriptor field
/// the frame builder makes of it.
fn fragment_registers(name: &str) -> (u8, ShaderRegisterAllocation) {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    (pair.fs.work_reg_count, register_allocation(pair.fs.work_reg_count))
}

/// 37 and 49 registers: the split file has no solution, the full file
/// has, and the words are Mesa's.
#[test]
fn a_program_past_the_split_file_takes_the_full_file() {
    for name in ["gm2_terrara_2", "gm2_terrara_3"] {
        mali_ref::assert_matches(name);
        assert_eq!(fragment_registers(name), (64, ShaderRegisterAllocation::_64_PER_THREAD), "{name}");
    }
}

/// 31 registers, the same form one temporary shorter: the split file
/// holds it, so nothing of the retry shows.
#[test]
fn a_program_the_split_file_holds_keeps_it() {
    mali_ref::assert_matches("gm2_terrara_1");
    assert_eq!(fragment_registers("gm2_terrara_1"), (32, ShaderRegisterAllocation::_32_PER_THREAD));
}

/// Byte-equal references from before the retry, split file programs of
/// both stages, are unchanged: a vertex pair with a varying program, and
/// the terrain helper's fp32 island.
#[test]
fn split_file_references_are_unchanged() {
    for name in ["gm2_terrarith_3", "gm2_terrarith_9"] {
        mali_ref::assert_matches(name);
        assert_eq!(fragment_registers(name).0, 32, "{name}");
    }
}
