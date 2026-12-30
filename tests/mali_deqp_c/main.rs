// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali byte-compare tests `mali_deqp_fscubeharn` to `mali_deqp_kfold`
//! (by name) as one test target (issue #35131): one link and one process for
//! all of them in each row that runs it. Each module is one former file and
//! keeps its full name; its tests are `mali_deqp_<name>::<test>`.
//!
//! The compiler's scratch arena, keep arena and record cache are
//! process-wide, and the modules' tests run on threads of one process: a
//! module that compiles outside `mali_ref`, or forgets or keeps records,
//! takes the library's re-entrant `store::test_lock()`, never a mutex of its
//! own.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_c
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]

#[path = "../mali_ref/mod.rs"]
mod mali_ref;

mod mali_deqp_fscubeharn;
mod mali_deqp_fsint;
mod mali_deqp_fsint2;
mod mali_deqp_fsint3;
mod mali_deqp_fsintres;
mod mali_deqp_fsqrt_uniform;
mod mali_deqp_fstransc;
mod mali_deqp_fsunif;
mod mali_deqp_fsunif2;
mod mali_deqp_fsunif3;
mod mali_deqp_fsunif4;
mod mali_deqp_fsunif5;
mod mali_deqp_fsunif6;
mod mali_deqp_fsunif7;
mod mali_deqp_fsunires;
mod mali_deqp_gaps;
mod mali_deqp_glbump;
mod mali_deqp_halfswap_c1;
mod mali_deqp_halfswap_c236;
mod mali_deqp_halfswap_rest;
mod mali_deqp_highpfs;
mod mali_deqp_i2fbool;
mod mali_deqp_idxloc;
mod mali_deqp_intrnd;
mod mali_deqp_intval;
mod mali_deqp_intval3;
mod mali_deqp_intval4;
mod mali_deqp_intval5;
mod mali_deqp_intval_i2;
mod mali_deqp_intval_i2_ubo;
mod mali_deqp_intval_uniapi;
mod mali_deqp_intvalvs;
mod mali_deqp_irdef;
mod mali_deqp_irdefect;
mod mali_deqp_irindex;
mod mali_deqp_irindex2;
mod mali_deqp_irindex3;
mod mali_deqp_irindex4;
mod mali_deqp_irvalues;
mod mali_deqp_irx;
mod mali_deqp_kfold;
