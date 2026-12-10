// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The shared base of YakoGL: the modules every other part of the library
//! reads and that read nothing of it. The library (`yakogl`) re-exports each
//! under the path it has there (`yakogl::util`, `yakogl::msaa_store`,
//! `yakogl::gl::consts`, `yakogl::gl::types`, `yakogl::osal::render`); use
//! those paths.
#![cfg_attr(not(test), no_std)]
// The GL extension tokens keep the Khronos headers' spelling
// (GL_OES_texture_npot).
#![allow(non_upper_case_globals)]

/// The GL tokens (`yakogl::gl::consts`).
pub mod gl_consts;
/// The Khronos scalar types (`yakogl::gl::types`).
pub mod gl_types;
/// The samples every backend keeps for a multisample colour attachment
/// between jobs, keyed by the GL object (no backend uses it yet).
pub mod msaa_store;
/// The PowerVR render service's types (`yakogl::osal::render`).
pub mod osal_render;
pub mod util;
