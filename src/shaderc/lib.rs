// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The shader back ends of YakoGL: the in-process compiler with every GPU's
//! code generator, the precompiled tier, the offline table of the Mesa
//! reference, the link and the record keys ([`shaderc`], mod.rs). The library
//! (`yakogl`) re-exports the module under the path it has there
//! (`yakogl::shaderc`); use that path.
//!
//! This crate reads `yakogl-core` and nothing above it. Its files name
//! themselves and what they read by the paths they have in the library
//! (`crate::shaderc::...`, `crate::util::...`, `crate::gl::consts::...`,
//! `crate::vivante::regs::GC_NUM_CONSTANTS`): the modules below give
//! `yakogl-core`'s items those names here.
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
    "unit tests need the host-test feature: cargo test -p yakogl-shaderc --features host-test,gpu-powervr,shaderc-online"
);

/* `no-shader-table` removes the fallback, so a build that takes it must have a
 * back end needing none. Saying so here turns a confusing pile of missing-item
 * errors into one sentence. */
#[cfg(all(feature = "no-shader-table", not(feature = "shaderc-online"), not(feature = "precompiled-shaders")))]
compile_error!(
    "feature \"no-shader-table\" needs a back end that needs no Mesa table: enable \"shaderc-online\" or \"precompiled-shaders\""
);

/* A build has a shader back end: the in-process compiler, the precompiled
 * shaders alone (`precompiled-shaders` without the compiler), or the Mesa
 * reference as its table (`mesa-reference-table`, measurement images only;
 * build.rs sets `mesa_reference`), or more than one in the host tests. */
#[cfg(all(not(mesa_reference), not(feature = "shaderc-online"), not(feature = "precompiled-shaders")))]
compile_error!(
    "no shader back end: enable \"shaderc-online\" or \"precompiled-shaders\" (or, for a measurement image only, \"mesa-reference-table\")"
);
#[cfg(all(feature = "mesa-reference-table", feature = "no-shader-table"))]
compile_error!("features \"mesa-reference-table\" and \"no-shader-table\" contradict each other");

/* The V3D's only shader back end is the in-process compiler (no offline
 * table: docs/online-shaderc/v3d-backend.md), so a `gpu-v3d` build without
 * it, or with a table, is refused here by name
 * rather than built into a library that cannot compile a shader. */
#[cfg(all(feature = "gpu-v3d", not(feature = "shaderc-online")))]
compile_error!(
    "feature \"gpu-v3d\" needs \"shaderc-online\": the in-process compiler is the V3D's only shader back end"
);
#[cfg(all(feature = "gpu-v3d", mesa_reference))]
compile_error!(
    "feature \"gpu-v3d\" takes no table (\"no-shader-table\" in the host tests, no \"mesa-reference-table\"): there is no Mesa reference for the V3D"
);

/* The Mali-G610's only shader back end is the in-process compiler as well
 * (driver/docs/nanopc-t6-mali.md, "Shader compiler": our own Valhall back
 * end in src/shaderc/online/mali/, no table), refused here by name in the
 * same two ways. */
#[cfg(all(feature = "gpu-mali", not(feature = "shaderc-online")))]
compile_error!(
    "feature \"gpu-mali\" needs \"shaderc-online\": the in-process compiler is the Mali's only shader back end"
);
#[cfg(all(feature = "gpu-mali", mesa_reference))]
compile_error!(
    "feature \"gpu-mali\" takes no table (\"no-shader-table\" in the host tests, no \"mesa-reference-table\"): there is no Mesa reference table for the Mali"
);

// `glog!` and `glog_once!` are yakogl-core's; `macro_use` is for the calls
// that name the macro alone (the precompiled tier's), the re-export for
// those that name it by path (`crate::glog!(...)`).
#[cfg_attr(feature = "precompiled-shaders", macro_use)]
extern crate yakogl_core;
pub use yakogl_core::{backend, osal, target_key, util};
pub use yakogl_core::{glog, glog_once};
pub use yakogl_core::{HOST_TEST, REPORT_ES2};

/// The repository's root as a string literal, for the tests that read or
/// include a file of the tree by its path from there: this package's
/// directory is `src/shaderc`, two levels below it. Every such test is the
/// compiler's.
#[cfg(all(test, feature = "shaderc-online"))]
macro_rules! repo_root {
    () => {
        concat!(env!("CARGO_MANIFEST_DIR"), "/../..")
    };
}

#[path = "mod.rs"]
pub mod shaderc;

/// What the compiler reads of the GL core, under the paths it has in the
/// library: the tokens and scalar types, the limits and the extension list,
/// all yakogl-core's.
#[doc(hidden)]
pub mod gl {
    pub use yakogl_core::gl_consts as consts;
    pub use yakogl_core::gl_types as types;
    /// `yakogl::gl::context`'s limits.
    pub mod context {
        pub use yakogl_core::gl_limits::*;
    }
    /// `yakogl::gl::state`'s extension list.
    pub mod state {
        pub use yakogl_core::gl_extensions::advertises;
    }
}

/// What the compiler reads of the GC7000 back end, under the paths it has
/// in the library: the facts of `yakogl_core::gpu::vivante`, and for this
/// crate's tests etnaviv's clear shaders, which the round trip decodes.
#[cfg(feature = "gpu-vivante")]
#[doc(hidden)]
pub mod vivante {
    pub use yakogl_core::gpu::vivante::{knobs_lane_z, profile};
    /// `yakogl::vivante::backend`.
    pub mod backend {
        pub use yakogl_core::gpu::vivante::READS_LANE_Z_LITERALS;
    }
    /// `yakogl::vivante::regs`.
    pub mod regs {
        pub use yakogl_core::gpu::vivante::GC_NUM_CONSTANTS;
    }
    /// `yakogl::vivante::shader`.
    pub mod shader {
        pub use yakogl_core::gpu::vivante::{constant_files_fit, constant_registers};
    }
    /// `yakogl::vivante::state`.
    pub mod state {
        pub use yakogl_core::gpu::vivante::GC_MAX_VERTEX_ELEMENTS;
    }
    #[cfg(all(test, mesa_reference))]
    pub use crate::gc_clear_shader as mesa_clear_shader;
}
/// `yakogl::vivante::mesa_clear_shader` for this crate's tests (the library
/// compiles the same file for the back end's).
#[cfg(all(test, feature = "gpu-vivante", mesa_reference))]
#[path = "../../tests/reference/gc_clear_shader.rs"]
#[doc(hidden)]
pub mod gc_clear_shader;

/// The PowerVR driver's own programs under the paths they have in the
/// library, for this crate's tests: the encoder's builders are held to the
/// committed table, and to Mesa's programs for the same jobs.
#[cfg(all(test, feature = "gpu-powervr"))]
#[doc(hidden)]
pub mod pvr {
    pub use crate::pvr_internal as internal;
    #[cfg(mesa_reference)]
    pub use crate::pvr_mesa_internal as mesa_internal;
}
/// `yakogl::pvr::internal`, the committed table (src/pvr/internal.rs).
#[cfg(all(test, feature = "gpu-powervr"))]
#[path = "../pvr/internal.rs"]
#[doc(hidden)]
pub mod pvr_internal;
/// `yakogl::pvr::mesa_internal` (tests/reference/pvr_internal.rs).
#[cfg(all(test, feature = "gpu-powervr", mesa_reference))]
#[path = "../../tests/reference/pvr_internal.rs"]
#[doc(hidden)]
pub mod pvr_mesa_internal;

/// What the Valhall code generator's tests read of the Mali back end, under
/// the paths they have in the library: the two conversions the frame
/// builder applies to a pushed word.
#[cfg(all(test, feature = "gpu-mali"))]
#[doc(hidden)]
pub mod mali {
    /// `yakogl::mali::frame`.
    pub mod frame {
        pub use yakogl_core::gpu::mali::{f32_to_f16, fb_wpos_y_transform};
    }
}
