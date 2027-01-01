// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Arm Mali-G610 back end of YakoGL ([`mali`], mod.rs) and its answers
//! to what the GL core asks a back end outside its table ([`backend`],
//! hooks.rs). The library (`yakogl`) re-exports the module under the path it
//! has there (`yakogl::mali`); use that path. Without `gpu-mali` the crate
//! is empty.
//!
//! This crate reads `yakogl-core` and the GL front end (`yakogl-gl`, and
//! through it the shader back ends) and nothing above them. Its files name
//! themselves and what they read by the paths they have in the library
//! (`crate::mali::...`, `crate::gl::...`, `crate::backend::...`,
//! `crate::shaderc::...`): the re-exports below give the other crates' items
//! those names here.
#![cfg(feature = "gpu-mali")]
// Bare-metal targets stay no_std even with host-test, so that yakogl-core's
// compile_error is what the build reports.
#![cfg_attr(any(not(feature = "host-test"), target_os = "none"), no_std)]
#![allow(non_upper_case_globals)]
#![allow(clippy::missing_safety_doc)]
#![allow(clippy::too_many_arguments)]
// Clippy from 2026-10 widens needless_range_loop to loops whose index also
// names the slot (handle allocators, parallel arrays); an iterator there reads
// worse than the index.
#![allow(clippy::needless_range_loop)]

// This crate's own unit tests, as yakogl-core's.
#[cfg(all(test, not(feature = "host-test")))]
compile_error!(
    "unit tests need the host-test feature: cargo test -p yakogl-mali --no-default-features --features host-test,gpu-mali"
);

// `glog!` and `glog_once!` are yakogl-core's; `macro_use` is for the calls
// that name the macro alone (`glog!(...)`), the re-export for those that
// name it by path (`crate::glog!(...)`).
#[macro_use]
extern crate yakogl_core;
pub use yakogl_core::{draw_steps, ds_retention, kick_order, msaa_hw, msaa_store, osal, util};
pub use yakogl_core::{glog, glog_once};
pub use yakogl_core::{HOST_TEST, REPORT_ES2};
/// The GL front end and the shader back ends, as the library names them.
pub use yakogl_gl::{gl, shaderc};

/// The host tests' rig (`yakogl-gl`'s, src/gl/testutil.rs): the
/// dev-dependency on that crate turns it on.
#[cfg(test)]
pub use yakogl_gl::testutil;

/// The repository's root as a string literal, for the tests that read a file
/// of the tree by its path from there: this package's directory is
/// `src/mali`, two levels below it.
#[cfg(test)]
macro_rules! repo_root {
    () => {
        concat!(env!("CARGO_MANIFEST_DIR"), "/../..")
    };
}

#[path = "mod.rs"]
pub mod mali;

/// The boundary between the GL core and a GPU command backend, under the
/// path it has in the library, and this back end's table of answers.
#[path = "hooks.rs"]
pub mod backend;
