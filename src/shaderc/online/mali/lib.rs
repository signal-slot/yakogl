// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's code generator of YakoGL's in-process compiler: the Valhall
//! back end (mod.rs), under the path it has in the library,
//! [`shaderc::online::mali`]. The library (`yakogl`) re-exports [`shaderc`]
//! in a `gpu-mali` build (`yakogl::shaderc`); use that path.
//!
//! This crate is a layer above `yakogl-shaderc`: it reads the front end,
//! and the front end calls it through the table it declares
//! (`shaderc::online::mali_codegen`), which entry.rs defines. Its files
//! name themselves and what they read by the paths they have in the
//! library (`crate::shaderc::online::mali::...`, `super::ir`,
//! `crate::util::...`): [`shaderc`] here is `yakogl-shaderc`'s module with
//! this crate's `online::mali` in it, and the other names are
//! `yakogl-shaderc`'s.
// Bare-metal targets stay no_std even with host-test, so that yakogl-core's
// compile_error is what the build reports.
#![cfg_attr(any(not(feature = "host-test"), target_os = "none"), no_std)]
#![allow(non_upper_case_globals)]
#![allow(clippy::missing_safety_doc)]
#![allow(clippy::too_many_arguments)]
// As yakogl-shaderc: an iterator reads worse than the index where the index
// also names the slot.
#![allow(clippy::needless_range_loop)]

// This crate's own unit tests, as yakogl-core's.
#[cfg(all(test, not(feature = "host-test")))]
compile_error!(
    "unit tests need the host-test feature: cargo test -p yakogl-shaderc-mali --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table"
);

pub use yakogl_shaderc::{backend, gl, osal, target_key, util};
pub use yakogl_shaderc::{glog, glog_once};
pub use yakogl_shaderc::{HOST_TEST, REPORT_ES2};

/// The repository's root as a string literal, for the tests that read or
/// include a file of the tree by its path from there: this package's
/// directory is `src/shaderc/online/mali`, four levels below it.
#[cfg(test)]
macro_rules! repo_root {
    () => {
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../../..")
    };
}

/// `yakogl-shaderc`'s `shaderc`, and in its `online` this crate's module
/// `mali`: every path of the shader back ends as the library has it. The
/// `#[path]` of each inline module is this directory, where mod.rs is.
#[path = "."]
pub mod shaderc {
    pub use yakogl_shaderc::shaderc::*;

    /// `yakogl-shaderc`'s `shaderc::online`, with the code generator.
    #[path = "."]
    pub mod online {
        pub use yakogl_shaderc::shaderc::online::*;

        /// The shader NIR (`yakogl-shaderc-nir`), which the back end's
        /// shader NIR path (mali/snir/) runs: in the builds that have that
        /// path (mod.rs).
        #[cfg(any(feature = "host-test", feature = "mali-shader-nir"))]
        pub use yakogl_shaderc_nir::shaderc::online::nir;

        /// The Arm Mali-G610 (Valhall) back end.
        #[path = "mod.rs"]
        pub mod mali;

        /// `online::backend`, and for this crate's tests its tests
        /// (../backend_tests.rs): they compile shaders through the back
        /// end's entry points, so on the Mali they run in this binary,
        /// which has the code generator, under the names they have on
        /// every GPU.
        #[cfg(test)]
        #[path = ".."]
        pub mod backend {
            pub use yakogl_shaderc::shaderc::online::backend::*;

            // What backend.rs imports and its tests name through it.
            use super::store;
            use crate::shaderc::sha256::sha256;
            use crate::shaderc::{LodKey, ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};
            use crate::util::{cstr_bytes, EINVAL};
            use core::ffi::{c_char, c_void};

            #[path = "backend_tests.rs"]
            mod tests;
        }

        /// The triangle sample's shader texts through the compiler, as
        /// `online::backend`'s tests.
        #[cfg(test)]
        #[path = "../triangle_sample_tests.rs"]
        mod triangle_sample_tests;
    }
}

/// What the code generator's tests read of the Mali back end, under the
/// paths they have in the library: the two conversions the frame builder
/// applies to a pushed word.
#[cfg(test)]
#[doc(hidden)]
pub mod mali {
    /// `yakogl::mali::frame`.
    pub mod frame {
        pub use yakogl_core::gpu::mali::{f32_to_f16, fb_wpos_y_transform};
    }
}
