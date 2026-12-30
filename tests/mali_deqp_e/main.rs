// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Mali dEQP references against Mesa 26.2.1: the files that were
//! `tests/mali_deqp_*.rs` with the gate line below and names after
//! `mali_deqp_texcoord`, each now a module of this one test target
//! (issue #35131): one link and one process for all of them.
//!
//! A module keeps its file's full name, `mali_deqp_` prefix included:
//! tools/check_tests_reach.py matches bare module names as words. A module
//! has no gate line of its own; its row is this target's.
//!
//! The compiler's scratch arena, keep arena and record cache are
//! process-wide, and the modules' tests run on threads of one process.
//! `mali_ref` serialises each pair it compiles; a module that compiles
//! directly, calls `forget_compiled` or uses `begin_keep` holds the
//! library's re-entrant `store::test_lock()`, never a mutex of its own.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_e
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]

#[path = "../mali_ref/mod.rs"]
mod mali_ref;

mod mali_deqp_texhighp;
mod mali_deqp_texlook;
mod mali_deqp_texmisc;
mod mali_deqp_texmiscres;
mod mali_deqp_ubo_fallback;
mod mali_deqp_uniarr_dyn;
mod mali_deqp_uniarray;
mod mali_deqp_unif2;
mod mali_deqp_unifmp;
mod mali_deqp_unitype;
mod mali_deqp_unitype4;
mod mali_deqp_varyconst;
mod mali_deqp_varydup;
mod mali_deqp_varylink;
mod mali_deqp_varylink2;
mod mali_deqp_varyload;
mod mali_deqp_varyload2;
mod mali_deqp_varyres;
mod mali_deqp_vconst_varying;
mod mali_deqp_vlx;
mod mali_deqp_vrinflow;
mod mali_deqp_vs16ref;
mod mali_deqp_vsboolchain;
mod mali_deqp_vsconst;
mod mali_deqp_vsconst2;
mod mali_deqp_vsconst3;
mod mali_deqp_vsdiff_rest;
mod mali_deqp_vsfold;
mod mali_deqp_vsloop4;
mod mali_deqp_vsloop5;
mod mali_deqp_vsloopvary;
mod mali_deqp_vsmix;
mod mali_deqp_vsuarr;
mod mali_deqp_vsuniarr;
mod mali_deqp_vsuniarr2;
mod mali_deqp_vsuniarr3;
mod mali_deqp_vsunif3;
mod mali_deqp_zero_kept;
