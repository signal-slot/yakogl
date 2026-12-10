// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! What the GL core, the shader compiler and the backend contract read of
//! one GPU's back end without calling it: limits, layout helpers and test
//! knobs, per GPU. Each back end re-exports its module's items under the
//! paths they have there (`yakogl::vivante::backend::LINE_WIDTH_RANGE`).

/// The NanoPC-T6's Mali-G610 (only in a `gpu-mali` build).
#[cfg(feature = "gpu-mali")]
pub mod mali;
/// The PowerVR BXS-4-64 (only in a `gpu-powervr` build).
#[cfg(feature = "gpu-powervr")]
pub mod pvr;
/// The Raspberry Pi's V3D (only in a `gpu-v3d` build).
#[cfg(feature = "gpu-v3d")]
pub mod v3d;
/// The i.MX8MP's Vivante GC7000 (only in a `gpu-vivante` build).
#[cfg(feature = "gpu-vivante")]
pub mod vivante;
