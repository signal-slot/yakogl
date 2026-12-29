// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gl_test cases 59 (`case_clearmask`) and 67 (`case_fbods`) draw through the
//! 7.1 table (src/v3d/table71.rs) on one context, as the rpi_5 gl_test image
//! runs them (driver/samples/zephyr/gl_test/src/main_rpi5.c: the list
//! 5,58,59,66,67,102 on the harness context, gl_test's `reset_state` before
//! each case).
//!
//! The other tests give each case a fresh context and a fresh table
//! (tests/v3d71_gl_table.rs, tests/v3d71_case59_draws.rs). This file checks
//! what only the board's shape reaches: 59 and 67 run after the other cases on
//! one context, with the kept D24S8 buffers the table holds per
//! `GlesDraw::ds_id` (table71.rs `ds_place`, `ZS_BUFS` slots; a buffer is freed
//! when the core calls `attachment_gone` for its object, hooked at
//! table71.rs:2893, and all of them when the context is destroyed,
//! `shutdown` -> `free_all`, table71.rs:827 and :702-712; tests/v3d71_gl_zs_free.rs).
//! This file's cases delete nothing, so here they stay held. Each case gives the same jobs as on a context of its
//! own, and neither 59 nor 67 meets the read-lost stencil refusal.
//!
//! The cases' GL calls and the rig are tests/v3d71_table_cases.rs's, included
//! here as the module `cases` as v3d71_gl_table.rs includes it, so its own
//! tests run in this binary as well.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_gl_5967
//! ```
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]

#[path = "v3d71_table_cases.rs"]
mod cases;

use cases::v3d71_table_rig::{kicks, live_allocs, log_lines, logs_with};
use cases::{gl, refusals, CaseFn, Gl, READS_STENCIL};
use yakogl::v3d::table71;

/// main_rpi5.c's list in its order, with each case's jobs (one per
/// `glFinish`, as Mesa's reference of the shape has them:
/// tests/v3d71_gl_table.rs's counts).
const LIST: [(u32, CaseFn, usize); 6] = [
    (5, gl::case_scissor, 2),
    (58, gl::case_clearscis, 3),
    (59, gl::case_clearmask, 4),
    (66, gl::case_clearvp, 3),
    (67, gl::case_fbods, 9),
    (102, gl::case_maskclear, 6),
];

/// Run `case` on the current context after gl_test's `reset_state`: it
/// passes with no refusal and adds `jobs` jobs.
///
/// # Safety
/// A context is current.
unsafe fn passes_here(n: u32, case: CaseFn, jobs: usize) {
    let before = kicks().len();
    gl::reset_state();
    let r = case();
    assert_eq!(r, Ok(()), "case {n}: {:?}", log_lines());
    assert!(refusals().is_empty(), "case {n}: {:?}", refusals());
    assert!(logs_with(READS_STENCIL).is_empty(), "case {n}: {:?}", log_lines());
    assert!(logs_with("was not recorded").is_empty(), "case {n}: {:?}", log_lines());
    assert_eq!(kicks().len() - before, jobs, "case {n}: its jobs on a shared context");
}

/// 59 and 67 again after the whole list, on the same context: the kept
/// buffers of the first run (a context still holding them: no renderbuffer was
/// deleted, so `attachment_gone` frees nothing) leave the second run its
/// slots; the table holds at most `ZS_BUFS` such buffers at once. (The list alone on one context is
/// tests/v3d71_table_cases.rs's `the_six_cases_in_the_boards_order_are_all_recorded`.)
#[test]
fn cases_59_and_67_pass_again_after_the_list_on_the_same_context() {
    let _g = Gl::new();
    for (n, case, jobs) in LIST.into_iter().chain([LIST[2], LIST[4]]) {
        // SAFETY: `_g`'s context is current.
        unsafe { passes_here(n, case, jobs) };
    }
    assert_eq!(table71::refused_draws(), 0, "{:?}", refusals());
}

/// A kept 64x64 D24S8 buffer's allocation: 16 KiB and 4 KiB of alignment
/// (tests/v3d71_case59_draws.rs `kept_images`).
const KEPT_64: usize = 64 * 64 * 4 + 4096;

/// 59 and 67 one after the other, more rounds than the table has kept
/// slots: each round passes, and the kept buffers stay within `ZS_BUFS`.
/// gl_test deletes its renderbuffers at the end of a case, and the name and
/// `ds_id` come back for the next one, so a walk over many cases on one
/// context does not run the slots out and fall back to the read-lost
/// refusal.
#[test]
fn cases_59_and_67_repeated_past_zs_bufs_keep_passing() {
    let _g = Gl::new();
    for _ in 0..=table71::ZS_BUFS {
        for (n, case, jobs) in [LIST[2], LIST[4]] {
            // SAFETY: `_g`'s context is current.
            unsafe { passes_here(n, case, jobs) };
        }
    }
    assert_eq!(table71::refused_draws(), 0, "{:?}", refusals());
    let kept = live_allocs().into_iter().filter(|a| a.1 == KEPT_64).count();
    assert!(
        (1..=table71::ZS_BUFS).contains(&kept),
        "{kept} kept 64x64 D24S8 buffers live, ZS_BUFS {}",
        table71::ZS_BUFS
    );
}
