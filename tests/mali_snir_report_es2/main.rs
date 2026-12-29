// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251)
//! in host tests that also run with `report-es2`.
//!
//! The modules of this directory are one test target: one link and one
//! process for all of them in each row that runs it, where each was its own
//! binary before (issue #33182). A test that runs in both feature sets
//! below is a module here: `mod <name>;` below and <name>.rs in this
//! directory, with no gate line of its own; any other test of the shader
//! NIR path is a module of tests/mali_snir/.
//!
//! The compiler's scratch arena, keep arena and record cache are
//! process-wide, and the modules' tests run on threads of one process: a
//! module serialises its compiles with the library's re-entrant
//! `store::test_lock()` (as mali_ref's `route` does), never with a mutex of
//! its own, which would not keep out another module's compile or
//! `forget_compiled`.
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir,report-es2
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]

#[path = "../mali_ref/mod.rs"]
mod mali_ref;

mod prroute4;
mod tex_sorder;
mod uapi_infoquery;
