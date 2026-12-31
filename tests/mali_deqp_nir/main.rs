// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali dEQP-GLES2 byte-compares that run in more than one build of the
//! compiler: the default one, the one that names the shader NIR path
//! (feature `mali-shader-nir`, issue #11251) and the old walks alone
//! (`mali-old-walks`). Each module is one family of `deqp_*` references.
//!
//! The modules of this directory are one test target: one link and one
//! process for all of them in each row that runs it, where each was its own
//! binary before (issue #35131). A module keeps its full name,
//! `mali_deqp_<name>`: tools/check_tests_reach.py finds a module by its
//! bare name as a word, and a short one (`loops2`, `opform`) is a word of
//! many other files. A module has no gate line of its own; the target's
//! rows are the lines below. A test for the shader NIR path alone is a
//! module of tests/mali_snir/.
//!
//! The compiler's scratch arena, keep arena and record cache are
//! process-wide, and the modules' tests run on threads of one process: a
//! module that compiles other than through mali_ref takes the library's
//! re-entrant `store::test_lock()` (as mali_ref's `route` does), never a
//! mutex of its own, which would not keep out another module's compile or
//! `forget_compiled`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_deqp_nir
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]

#[path = "../mali_ref/mod.rs"]
mod mali_ref;

mod mali_deqp_cflow2;
mod mali_deqp_discard_dynloop;
mod mali_deqp_fsopform;
mod mali_deqp_fsopform2;
mod mali_deqp_fssel;
mod mali_deqp_intval_i1;
mod mali_deqp_link_offset_rest;
mod mali_deqp_loopret;
mod mali_deqp_loops2;
mod mali_deqp_loops_guard;
mod mali_deqp_misc3;
mod mali_deqp_opform;
mod mali_deqp_rebalance;
mod mali_deqp_regress_tmparr;
mod mali_deqp_vscprod;
mod mali_deqp_vsloop;
mod mali_deqp_vsloop2;
mod mali_deqp_vsloop3;
mod mali_deqp_vsunif;
