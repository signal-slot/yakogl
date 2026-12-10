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
//! ABI, the GL tokens and limits), re-exported here under these paths.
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
#![allow(non_upper_case_globals)]
#![allow(clippy::missing_safety_doc)]
#![allow(clippy::too_many_arguments)]
// Clippy from 2026-10 widens needless_range_loop to loops whose index also
// names the slot (handle allocators, parallel arrays); an iterator there reads
// worse than the index.
#![allow(clippy::needless_range_loop)]

// The rules every build is held to before this crate is compiled are
// yakogl-core's (src/core/lib.rs), the lowest crate that reads the features
// they name: LP64 only (the shared structs are pinned at their LP64 layout,
// src/abi_layout.rs and the C headers, the driver structs mirrored in
// src/pvr/ffi.rs), at most one OSAL, no host-test on a bare-metal target,
// exactly one GPU.

// This crate's own unit tests, as yakogl-core's.
#[cfg(all(test, not(feature = "host-test")))]
compile_error!(
    "unit tests need the host-test feature: cargo test --no-default-features --features host-test,gpu-powervr"
);

pub use yakogl_core::{HOST_TEST, REPORT_ES2};

// `glog!` and `glog_once!` are yakogl-core's (src/core/osal/mod.rs); their
// expansions name `$crate::util` and `$crate::osal`, which are that crate's.
// `macro_use` is for the calls that name the macro alone (`glog!(...)`), the
// re-export for those that name it by path (`crate::glog!(...)`).
#[macro_use]
extern crate yakogl_core;
pub use yakogl_core::osal;
pub use yakogl_core::util;
pub use yakogl_core::{glog, glog_once};
mod abi_layout;
pub mod backend;
pub use yakogl_core::draw_steps;
pub use yakogl_core::ds_retention;
pub mod gl;
/// The NanoPC-T6's Mali-G610 backend (only in a `gpu-mali` build).
pub mod mali;
pub use yakogl_core::msaa_hw;
pub use yakogl_core::msaa_store;
/// The PowerVR BXS-4-64 backend (only in a `gpu-powervr` build).
pub mod pvr;
pub mod shaderc;
pub use yakogl_core::target_key;
/// The Raspberry Pi 4's V3D 4.2 backend (only in a `gpu-v3d` build).
pub mod v3d;
/// The i.MX8MP's Vivante GC7000 backend (only in a `gpu-vivante` build).
pub mod vivante;

#[cfg(test)]
pub mod testutil;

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
