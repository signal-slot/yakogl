// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's dEQP byte-compare tests from `mali_deqp_algrewrite` to
//! `mali_deqp_constprod`: each module is one shape or family.
//!
//! The modules of this directory are one test target: one link and one
//! process for all of them in each row that runs it, where each was its own
//! binary before (issue #35131). A module keeps its full name,
//! `mali_deqp_<name>`, has no gate line of its own (the target's row is the
//! line below) and uses `crate::mali_ref`. A module is run alone with the
//! filter `mali_deqp_<name>::`.
//!
//! The compiler's scratch arena, keep arena and record cache are
//! process-wide, and the modules' tests run on threads of one process.
//! `mali_ref`'s `route` takes the library's re-entrant `store::test_lock()`;
//! a module that compiles by itself, forgets records or opens the keep arena
//! takes that lock too, never a mutex of its own.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_a
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]

#[path = "../mali_ref/mod.rs"]
mod mali_ref;

mod mali_deqp_algrewrite;
mod mali_deqp_ar4dyn;
mod mali_deqp_arith;
mod mali_deqp_arithres;
mod mali_deqp_attrnum;
mod mali_deqp_audit;
mod mali_deqp_boolpix;
mod mali_deqp_cf1_uapi;
mod mali_deqp_cf2a_mixmask;
mod mali_deqp_cf2b_chainprod;
mod mali_deqp_cf9_divpair;
mod mali_deqp_cf_atlink;
mod mali_deqp_cfdead;
mod mali_deqp_cfold2;
mod mali_deqp_cfold3;
mod mali_deqp_cfold4;
mod mali_deqp_cfold4_a;
mod mali_deqp_cfold4_b;
mod mali_deqp_cfold4_c;
mod mali_deqp_cfold_r1;
mod mali_deqp_cfrand_r2;
mod mali_deqp_cfrand_r34;
mod mali_deqp_cmpwiden;
mod mali_deqp_colbig;
mod mali_deqp_colourpair;
mod mali_deqp_constfdot;
mod mali_deqp_constop;
mod mali_deqp_constop_rcp16;
mod mali_deqp_constprod;
