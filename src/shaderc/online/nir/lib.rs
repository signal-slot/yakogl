// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The shader NIR of YakoGL's in-process compiler: Mesa's NIR and its
//! GPU-independent passes (mod.rs), under the path it has in the library,
//! [`shaderc::online::nir`]. The library (`yakogl`) re-exports
//! [`shaderc`] in a `gpu-mali` build (`yakogl::shaderc`); use that path.
//!
//! This crate is a layer above `yakogl-shaderc`: it reads the front end
//! (the IR, the arena, the store) and turns its IR into NIR (`from_ir`).
//! The code generator of a GPU is a layer above this one: it runs the
//! passes here, then its own (the Mali's: `shaderc::online::mali::snir`).
//! The files name themselves and what they read by the paths they have in
//! the library (`crate::shaderc::online::...`, `super::...`):
//! [`shaderc`] here is `yakogl-shaderc`'s module with this crate's
//! `online::nir` in it.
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
    "unit tests need the host-test feature: cargo test -p yakogl-shaderc-nir --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table"
);

/// The repository's root as a string literal, for the tests that read or
/// include a file of the tree by its path from there: this package's
/// directory is `src/shaderc/online/nir`, four levels below it.
#[cfg(test)]
macro_rules! repo_root {
    () => {
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../../..")
    };
}

/// `yakogl-shaderc`'s `shaderc`, and in its `online` this crate's module
/// `nir`. The `#[path]` of each inline module is this directory, where
/// mod.rs is.
#[path = "."]
pub mod shaderc {
    pub use yakogl_shaderc::shaderc::*;

    /// `yakogl-shaderc`'s `shaderc::online`, with the shader NIR.
    // (with `nir` left out, below, the inline module has no file under it)
    #[path = "."]
    #[cfg_attr(not(any(test, feature = "host-test", mali_snir)), allow(unused_attributes))]
    pub mod online {
        pub use yakogl_shaderc::shaderc::online::*;

        // The error every pass returns and its defects. Both are the Mali's
        // code generator's for now (`online::mali_codegen`, which a
        // `gpu-mali` build has), and the files name them as they did when
        // they were the code generator's module `mali::snir`: `MaliError`
        // and `Defect` of the module above them (issue #30694 takes the
        // shader NIR to the other GPUs).
        #[cfg(any(test, feature = "host-test", mali_snir))]
        use yakogl_shaderc::shaderc::online::mali_codegen::{Defect, MaliError};

        /// The shader NIR: Mesa's NIR and its GPU-independent passes. A
        /// `gpu-mali` build takes this crate whatever its path; with
        /// `mali-old-walks` and no `host-test` nothing runs the shader NIR
        /// and yakogl-shaderc leaves out what it reads of the front end
        /// (`glsl::passes_nir`), so the module is not built there
        /// (mod.rs's `cfg`; `cfg(mali_snir)`, src/shaderc/mali_snir_cfg.rs).
        #[path = "mod.rs"]
        pub mod nir;

        /// The code generator's table in this crate's test binary.
        #[cfg(test)]
        mod test_codegen;
    }
}
