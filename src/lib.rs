// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! YakoGL: a portable, source-compatible OpenGL ES 2.0 (+ the ES 3.0 entry
//! points Qt's RHI uses) and EGL library for GPUs that have no operating
//! system driver.
//!
//! The C ABI is the product: applications compile against the Khronos headers
//! in `include/` and link `libyakogl.a`. Everything in this crate that a C
//! caller can see (`gl*`, `egl*`, `g_osal`, the structs in `include/`) is
//! `#[repr(C)]` / `extern "C"` and matches those headers.
//!
//! Layering (DESIGN.md):
//!   gl/       API entry points, context + object model, the draw resolver
//!   backend   the GPU-agnostic backend contract (`GlesDraw`, `YakoglBackend`)
//!   pvr/      the PowerVR BXS backend and its command generators
//!   shaderc/  the shader back end (offline table keyed by GLSL SHA-256)
//!   osal/     the OS abstraction (Zephyr, bare metal, Linux host)
//!
//! What every layer reads and that reads none of them is the crate
//! `yakogl-core` (src/core/: `util`, `osal`, the backend contract, the shader
//! ABI, the GL tokens and limits), re-exported here under these paths;
//! `shaderc/` is the crate `yakogl-shaderc`, re-exported as `shaderc`,
//! `gl/` the crate `yakogl-gl`, re-exported as `gl`, `pvr/` the crate
//! `yakogl-pvr`, re-exported as `pvr`, `vivante/` the crate
//! `yakogl-vivante`, re-exported as `vivante`, `v3d/` the crate
//! `yakogl-v3d`, re-exported as `v3d`, and `mali/` the crate `yakogl-mali`,
//! re-exported as `mali`. This crate is the facade over them: what it
//! defines itself is `g_backend`, the table of the build's GPU
//! (src/backend.rs, where the back end is known), and the layout assertions
//! of the C ABI that `yakogl-tools abi-layout` writes (src/abi_layout.rs).
//!
//! Threading: like the C library it replaces, YakoGL is single-threaded by
//! contract (one thread issues GL/EGL calls). Global state lives in
//! [`util::Global`] cells; see its safety note.
//!
//! Linking (README.md, "Linking"): this crate is an rlib without a panic
//! handler. C applications link `libyakogl.a`, which the `yakogl-capi` crate
//! (capi/) builds around it together with the panic handler and the C parts;
//! a Rust application depends on this crate, provides the one panic handler of
//! its image, and has the build system link the C parts (the OSAL, the
//! driver's command generators).
// Bare-metal targets stay no_std even with host-test, so that its
// compile_error below is what the build reports.
#![cfg_attr(any(not(feature = "host-test"), target_os = "none"), no_std)]
// `g_backend` is the C symbol's name.
#![allow(non_upper_case_globals)]

// The rules every build is held to before this crate is compiled are
// yakogl-core's (src/core/lib.rs), the lowest crate that reads the features
// they name: LP64 only (the shared structs are pinned at their LP64 layout,
// src/abi_layout.rs and the C headers, the driver structs mirrored in
// src/pvr/ffi.rs), at most one OSAL, no host-test on a bare-metal target,
// exactly one GPU. The rules about the shader back end (one in every build,
// `no-shader-table` and `mesa-reference-table`, the V3D's and the Mali's
// compiler) are yakogl-shaderc's (src/shaderc/lib.rs), for the same reason.

// This crate's own unit tests, as yakogl-core's.
#[cfg(all(test, not(feature = "host-test")))]
compile_error!(
    "unit tests need the host-test feature: cargo test --no-default-features --features host-test,gpu-powervr"
);

pub use yakogl_core::{HOST_TEST, REPORT_ES2};

// `glog!` and `glog_once!` are yakogl-core's (src/core/osal/mod.rs); their
// expansions name `$crate::util` and `$crate::osal`, which are that crate's.
// Re-exported for an application that names them by this crate's path.
pub use yakogl_core::osal;
pub use yakogl_core::util;
pub use yakogl_core::{glog, glog_once};
mod abi_layout;
pub mod backend;
pub use yakogl_core::draw_steps;
pub use yakogl_core::ds_retention;
pub use yakogl_core::msaa_hw;
pub use yakogl_core::msaa_store;
pub use yakogl_core::target_key;
/// The OpenGL ES / EGL front end (the crate `yakogl-gl`, src/gl/).
pub use yakogl_gl::gl;
/// The NanoPC-T6's Mali-G610 backend (the crate `yakogl-mali`, src/mali/;
/// only in a `gpu-mali` build).
#[cfg(feature = "gpu-mali")]
pub use yakogl_mali::mali;
/// The PowerVR BXS-4-64 backend (the crate `yakogl-pvr`, src/pvr/; only in
/// a `gpu-powervr` build).
#[cfg(feature = "gpu-powervr")]
pub use yakogl_pvr::pvr;
/// The shader back ends (the crate `yakogl-shaderc`, src/shaderc/).
#[cfg(not(feature = "gpu-mali"))]
pub use yakogl_shaderc::shaderc;
/// The shader back ends: `yakogl-shaderc`'s module with the Mali's code
/// generator in it (`shaderc::online::mali`, the crate
/// `yakogl-shaderc-mali`, src/shaderc/online/mali/lib.rs).
#[cfg(feature = "gpu-mali")]
pub use yakogl_shaderc_mali::shaderc;
/// The Raspberry Pi 4's V3D 4.2 backend and the Pi 5's V3D 7.1 (the crate
/// `yakogl-v3d`, src/v3d/; only in a `gpu-v3d` build).
#[cfg(feature = "gpu-v3d")]
pub use yakogl_v3d::v3d;
/// The i.MX8MP's Vivante GC7000 backend (the crate `yakogl-vivante`,
/// src/vivante/; only in a `gpu-vivante` build).
#[cfg(feature = "gpu-vivante")]
pub use yakogl_vivante::vivante;
/// The GC7000's SAMP_CTRL0 depth compare, through the public encoder.
#[cfg(all(test, feature = "gpu-vivante", feature = "host-test"))]
mod shadow_compare_tests;
