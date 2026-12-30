// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali dEQP reference tests `mali_deqp_constres` to `mali_deqp_fsarx`
//! (by name), one module per family, as one test target: one link and one
//! process for all of them in each row that runs it, where each was its own
//! binary before (issue #35131). A module's own documentation says what it
//! pins. A module keeps its full name, `mali_deqp_` prefix included:
//! tools/check_tests_reach.py matches bare module names as words.
//!
//! The compiler's scratch arena, keep arena and record cache are
//! process-wide, and the modules' tests run on threads of one process: a
//! module serialises compiles of its own with the library's re-entrant
//! `store::test_lock()` (as mali_ref's `route` does), never with a mutex of
//! its own, which would not keep out another module's compile or
//! `forget_compiled`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_b
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]

#[path = "../mali_ref/mod.rs"]
mod mali_ref;

mod mali_deqp_constres;
mod mali_deqp_constrnd;
mod mali_deqp_ctrlflow;
mod mali_deqp_ctrlres;
mod mali_deqp_defects;
mod mali_deqp_fcf2c;
mod mali_deqp_fcfp16;
mod mali_deqp_fclane;
mod mali_deqp_fclane2;
mod mali_deqp_fclane3;
mod mali_deqp_fclane3_uapi;
mod mali_deqp_fclane4_uapi;
mod mali_deqp_fclres;
mod mali_deqp_fcr4;
mod mali_deqp_fexp2_wide32;
mod mali_deqp_ffma2;
mod mali_deqp_fmafuse_vs;
mod mali_deqp_fmaloc;
mod mali_deqp_fmares;
mod mali_deqp_fmares2;
mod mali_deqp_fmavs;
mod mali_deqp_fmavs_trig;
mod mali_deqp_fne_computed;
mod mali_deqp_foldfs_deg;
mod mali_deqp_foldfs_one;
mod mali_deqp_foldfs_one1;
mod mali_deqp_foldfs_rsq;
mod mali_deqp_foldfs_zero;
mod mali_deqp_foldvs_deg;
mod mali_deqp_foldvs_exact;
mod mali_deqp_foldvs_invzero;
mod mali_deqp_fr6u;
mod mali_deqp_fragcoord16_rest;
mod mali_deqp_fs16const;
mod mali_deqp_fs55;
mod mali_deqp_fsarr;
mod mali_deqp_fsarx;
