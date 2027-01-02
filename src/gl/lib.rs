// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The OpenGL ES / EGL front end of YakoGL: the `gl*` and `egl*` entry
//! points, the context and object model and the draw resolver ([`gl`],
//! mod.rs), and the host tests' rig ([`testutil`]). The library (`yakogl`)
//! re-exports the module under the path it has there (`yakogl::gl`); use
//! that path.
//!
//! This crate reads `yakogl-core` and the shader back ends (`yakogl-shaderc`,
//! with the Mali's code generator in a `gpu-mali` build) and nothing above
//! them: it names no GPU back end. What it asks the build's back end outside
//! the back end's table goes through [`gl::hooks`], which the build's back
//! end defines. Its files name themselves and what they read by the paths
//! they have in the library (`crate::gl::...`, `crate::backend::...`,
//! `crate::shaderc::...`, `crate::vivante::profile::ACTIVE`): the modules
//! below give the other crates' items those names here.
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
    "unit tests need the host-test feature: cargo test -p yakogl-gl --no-default-features --features host-test,gpu-powervr"
);

// `glog!` and `glog_once!` are yakogl-core's; `macro_use` is for the calls
// that name the macro alone (`glog!(...)`), the re-export for those that
// name it by path (`crate::glog!(...)`).
#[macro_use]
extern crate yakogl_core;
pub use yakogl_core::{draw_steps, kick_order, osal, target_key, util};
pub use yakogl_core::{glog, glog_once};
pub use yakogl_core::{HOST_TEST, REPORT_ES2};

/// The shader back ends (the crate `yakogl-shaderc`, src/shaderc/).
#[cfg(not(feature = "gpu-mali"))]
pub use yakogl_shaderc::shaderc;
/// The shader back ends with the Mali's code generator in them
/// (`shaderc::online::mali`, the crate `yakogl-shaderc-mali`), as the
/// library names them in a `gpu-mali` build.
#[cfg(feature = "gpu-mali")]
pub use yakogl_shaderc_mali::shaderc;

#[path = "mod.rs"]
pub mod gl;

/// Unit-test support: the mock OSAL and back ends, `TestGl`. In this
/// crate's own unit tests, and for the tests of a crate above it behind
/// `testutil`.
#[cfg(any(test, feature = "testutil"))]
#[doc(hidden)]
pub mod testutil;

/// The boundary between the GL core and a GPU command backend, under the
/// path it has in the library: `yakogl-core`'s contract, and the answers of
/// the build's back end that are not entries of its table ([`gl::hooks`]).
pub mod backend {
    #[cfg(feature = "gpu-mali")]
    pub use crate::gl::hooks::renderer;
    #[cfg(feature = "host-test")]
    pub use crate::gl::hooks::rig_reset;
    pub use crate::gl::hooks::{
        defers_depth_storage, narrow_la_texels, owned_layout, read_texels, samples_rendered_depth, storage_current,
        window_msaa, write_texels, OwnedLayout, OwnedLevel, TexelAspect, TexelRect,
    };
    pub use yakogl_core::backend::*;
}

/// What the GL core reads of the GC7000 back end, under the paths it has in
/// the library: the facts of `yakogl_core::gpu::vivante`.
#[cfg(feature = "gpu-vivante")]
#[doc(hidden)]
pub mod vivante {
    pub use yakogl_core::gpu::vivante::profile;
    /// `yakogl::vivante::backend`.
    pub mod backend {
        pub use yakogl_core::gpu::vivante::{LINE_WIDTH_RANGE, NON_POWER_OF_TWO, PROGRAM_ALIGN};
    }
    /// `yakogl::vivante::state`.
    pub mod state {
        pub use yakogl_core::gpu::vivante::GC_MAX_SAMPLERS;
    }
    /// `yakogl::vivante::texture`.
    pub mod texture {
        pub use yakogl_core::gpu::vivante::{companion_slot, float_depth_compare, is_wide128, wide128_sampled};
    }
}

/// What the GL core reads of the PowerVR back end, under the paths it has in
/// the library: the facts of `yakogl_core::gpu::pvr`.
#[cfg(feature = "gpu-powervr")]
#[doc(hidden)]
pub mod pvr {
    pub use yakogl_core::gpu::pvr::{mrt_layout, target_keys};
    /// `yakogl::pvr::backend`.
    pub mod backend {
        pub use yakogl_core::gpu::pvr::{rt_class, surf_out_dwords};
    }
}

/// What the GL core reads of the Mali back end, under the path it has in
/// the library: the fact of `yakogl_core::gpu::mali`.
#[cfg(feature = "gpu-mali")]
#[doc(hidden)]
pub mod mali {
    /// `yakogl::mali::backend`.
    pub mod backend {
        pub use yakogl_core::gpu::mali::POINT_SIZE_MAX;
    }
}
