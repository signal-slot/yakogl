// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali dEQP byte-compare tests named `mali_deqp_lanefp16` to
//! `mali_deqp_texcoord` as one test target (issue #35131): each module is
//! one former `tests/<name>.rs` and keeps that name, so a test is
//! `<name>::<test>` in this target.
//!
//! The compiler's scratch arena and record cache are process-wide, and the
//! modules' tests run on threads of one process: every module compiles
//! through `mali_ref`'s `route`, which holds `store::test_lock()`. A module
//! that compiles beside it takes that lock too, never a mutex of its own.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_d
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]

#[path = "../mali_ref/mod.rs"]
mod mali_ref;

mod mali_deqp_lanefp16;
mod mali_deqp_loops;
mod mali_deqp_loops3;
mod mali_deqp_loops4;
mod mali_deqp_loopundef;
mod mali_deqp_loopvs;
mod mali_deqp_misc;
mod mali_deqp_misc2;
mod mali_deqp_missing;
mod mali_deqp_mixcol;
mod mali_deqp_mixprec;
mod mali_deqp_mixprec2;
mod mali_deqp_mixprec3;
mod mali_deqp_mixprec4;
mod mali_deqp_mixprec5;
mod mali_deqp_mixprec6;
mod mali_deqp_mixres;
mod mali_deqp_mpunif;
mod mali_deqp_msub_vec;
mod mali_deqp_negchain_rest;
mod mali_deqp_negzero;
mod mali_deqp_negzero2;
mod mali_deqp_negzero_fs;
mod mali_deqp_negzero_vs;
mod mali_deqp_newtext;
mod mali_deqp_nonfin;
mod mali_deqp_pinned_refs;
mod mali_deqp_posvary;
mod mali_deqp_posvaryres;
mod mali_deqp_precmix;
mod mali_deqp_precunknown;
mod mali_deqp_regress_deg;
mod mali_deqp_regress_invcse;
mod mali_deqp_res3;
mod mali_deqp_rest2_linkoff;
mod mali_deqp_stateq_uniform_types;
mod mali_deqp_structmember;
mod mali_deqp_sweep226;
mod mali_deqp_swz_ivec;
mod mali_deqp_swz_ivec_vs;
mod mali_deqp_t3gap;
mod mali_deqp_t4gap;
mod mali_deqp_tc5;
mod mali_deqp_texcoord;
