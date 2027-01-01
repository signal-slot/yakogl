// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The shared base of YakoGL: what the GL core, the shader compiler and the
//! GPU back ends all read, and that reads none of them: the GL tokens and
//! types, the helpers, the OS abstraction, the backend contract, the shader
//! ABI, the GL limits and the extension list, and each GPU's facts that the
//! layers above its back end read ([`gpu`]). The library (`yakogl`)
//! re-exports each under the path it has there (`yakogl::util`,
//! `yakogl::osal`, `yakogl::backend`, `yakogl::shaderc::ShcShader`,
//! `yakogl::gl::consts`, `yakogl::gl::context::MAX_VARYING_VECTORS`, ...);
//! use those paths.
//!
//! `g_backend` is declared here and defined by the library, which knows the
//! GPU's table (in a `host-test` build it is defined here, null).
// Bare-metal targets stay no_std even with host-test, so that its
// compile_error below is what the build reports.
#![cfg_attr(any(not(feature = "host-test"), target_os = "none"), no_std)]
// The GL extension tokens keep the Khronos headers' spelling
// (GL_OES_texture_npot).
#![allow(non_upper_case_globals)]
#![allow(clippy::missing_safety_doc)]
#![allow(clippy::too_many_arguments)]

// The shared structs are pinned at their LP64 layout (the library's
// src/abi_layout.rs and the C headers): on any other data model those pins
// would not apply.
#[cfg(not(target_pointer_width = "64"))]
compile_error!("yakogl supports 64-bit (LP64) targets only: the C ABI layouts are pinned for LP64");

#[cfg(any(
    all(feature = "osal-linux", feature = "osal-zephyr"),
    all(feature = "osal-linux", feature = "osal-baremetal"),
    all(feature = "osal-zephyr", feature = "osal-baremetal"),
))]
compile_error!(
    "select at most one of the features osal-linux, osal-zephyr, osal-baremetal \
     (depend on yakogl with default-features = false)"
);

#[cfg(all(feature = "host-test", target_os = "none"))]
compile_error!("the host-test feature is for host unit tests only (it links std and starts without a GPU backend)");

#[cfg(all(test, not(feature = "host-test")))]
compile_error!(
    "unit tests need the host-test feature: cargo test --no-default-features --features host-test,gpu-powervr"
);

/* Exactly one GPU per build: one of the four features, never none and never
 * two. */
#[cfg(not(any(
    all(feature = "gpu-powervr", not(feature = "gpu-vivante"), not(feature = "gpu-v3d"), not(feature = "gpu-mali")),
    all(not(feature = "gpu-powervr"), feature = "gpu-vivante", not(feature = "gpu-v3d"), not(feature = "gpu-mali")),
    all(not(feature = "gpu-powervr"), not(feature = "gpu-vivante"), feature = "gpu-v3d", not(feature = "gpu-mali")),
    all(not(feature = "gpu-powervr"), not(feature = "gpu-vivante"), not(feature = "gpu-v3d"), feature = "gpu-mali"),
)))]
compile_error!(
    "enable exactly one GPU feature: \"gpu-powervr\" (AM62P), \"gpu-vivante\" (i.MX8MP), \"gpu-v3d\" (Raspberry Pi 4) or \"gpu-mali\" (NanoPC-T6)"
);

/// True in the host-test build (std linked, null `g_backend`). The C archive
/// crate (capi/) refuses to build against it.
pub const HOST_TEST: bool = cfg!(feature = "host-test");

/// True when this build reports OpenGL ES 2.0 rather than ES 3.0 (the cargo
/// feature `report-es2`, which CMake `-DYAKOGL_REPORT_ES2=ON`, Kconfig
/// `CONFIG_YAKOGL_REPORT_ES2` and `make REPORT_ES2=1` turn on; those three
/// default to on, so a C or Zephyr build reports ES 2.0 unless it asks for ES
/// 3.0 with `OFF` / `n` / `0`. The cargo feature alone defaults to off).
///
/// The entry points are the same either way: what changes is the version this
/// library claims and the few rules ES 3.0 dropped from ES 2.0. Claiming ES
/// 3.0 while behaving as ES 2.0 is not a middle ground -- a client reads
/// GL_MAJOR_VERSION and believes it -- so the two go together:
///
///  - `glGetString(GL_VERSION)` / `GL_SHADING_LANGUAGE_VERSION` name ES 2.0
///    and GLSL ES 1.00;
///  - the ES 3.0-only queries GL_MAJOR_VERSION, GL_MINOR_VERSION and
///    GL_NUM_EXTENSIONS are GL_INVALID_ENUM;
///  - GL_OES_texture_npot, GL_OES_depth_texture and
///    GL_OES_packed_depth_stencil are listed in GL_EXTENSIONS (ES 3.0 has
///    them in core). With the first, a non-power-of-two texture has a mip
///    chain and any wrap mode, as in ES 3.0, rather than ES 2.0 3.7.10's
///    "clamped to the edge and filtered without mipmaps"
///    (`gl::texture::NPOT_RESTRICTED`).
pub const REPORT_ES2: bool = cfg!(feature = "report-es2");

pub mod util;
#[macro_use]
pub mod osal;
/// The boundary between the GL core and a GPU command backend
/// (`yakogl::backend`).
pub mod backend;
/// Where a draw's CPU time goes, step by step (the GL core and the GC7000).
pub mod draw_steps;
/// The depth/stencil contents every backend keeps between kicks, and when
/// a buffer may be let go.
pub mod ds_retention;
/// The GL tokens (`yakogl::gl::consts`).
pub mod gl_consts;
/// The extension list of this build (`yakogl::gl::state`).
pub mod gl_extensions;
/// The GL limits the compiler and the back ends read
/// (`yakogl::gl::context`).
pub mod gl_limits;
/// The Khronos scalar types (`yakogl::gl::types`).
pub mod gl_types;
pub mod gpu;
/// The order of kick ids across the wrap of their counter.
pub mod kick_order;
/// Each back end's pure 4x multisample framebuffer words (no backend uses
/// them yet).
pub mod msaa_hw;
/// The samples every backend keeps for a multisample colour attachment
/// between jobs, keyed by the GL object (no backend uses it yet).
pub mod msaa_store;
/// The PowerVR render service's types (`yakogl::osal::render`).
pub mod osal_render;
/// The shader ABI (`yakogl::shaderc`).
pub mod shaderc;
/// Per-target and mixed integer/float colour-target keys (pure const code).
pub mod target_key;
