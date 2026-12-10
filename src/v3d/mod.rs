// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Broadcom V3D 4.2 backend of the Raspberry Pi 4, the sibling of
//! [`crate::vivante`] and [`crate::pvr`].
//!
//! `gl/draw.rs` resolves the current GL context into one
//! [`crate::backend::GlesDraw`] and calls the backend; this one records the
//! draw into a job built by the frame builder in `driver/src/v3d/` (through
//! FFI) and submits the job through the OSAL. The design is
//! `docs/online-shaderc/v3d-backend.md`, section "M6: the GL core on the V3D".
#![cfg(feature = "gpu-v3d")]
//!
//! | module | what it does |
//! | --- | --- |
//! | [`ffi`] | the job builder's C types and functions, pinned to its headers |
//! | [`state`] | the GL core's draw in gallium's terms (st/mesa's part), and the refusals |
//! | [`backend`] | jobs, their memory, the draw, the table |
//! | [`clear_mrt`] | the clear quad's fragment source for several colour attachments |
//! | `debug` | the `v3d_debug_*` test knobs (`test-knobs` only) |
//! | [`kick`] | the descriptor the OSAL's `submit()` takes |
//!
//! A `gpu-v3d71` build (the Raspberry Pi 5's V3D 7.1, which implies
//! `gpu-v3d`) adds the 7.1 table `table71` (`yakogl_backend_v3d71`, the
//! build's `g_backend`) and the pure 7.1 modules its glue (`glue71`) maps the
//! GL core's draws onto (docs/notes/v3d71-table71.md). Each of them is also
//! host-tested on its own, by the library's tests in `tests71`.
//!
//! The pure 7.1 modules and `backend71` are in every `gpu-v3d71` build: their
//! recording forms are core-only (no allocator, as the product library is
//! `no_std`, src/lib.rs). Only the texture modules (`table71tex`,
//! `texfill71`, `texglue71`, `texture71`, `tfuplan71`, `mip71`) keep their
//! `Vec`s and `String`s and stay `host-test`: the table's texture path is a
//! refusing stub without it.

pub mod backend;
pub mod clear_mrt;
/// Test knobs that belong to no one backend table (`test-knobs` only).
pub mod debug;
pub mod ffi;
pub mod kick;
pub mod state;
pub mod texture;

#[cfg(feature = "gpu-v3d71")]
pub mod admit71;
#[cfg(feature = "gpu-v3d71")]
#[allow(clippy::if_same_then_else)]
pub mod attr71;
#[cfg(feature = "gpu-v3d71")]
pub mod backend71;
#[cfg(feature = "gpu-v3d71")]
pub mod clearplan71;
#[cfg(feature = "gpu-v3d71")]
pub mod draw71;
#[cfg(feature = "gpu-v3d71")]
pub mod ffi71;
#[cfg(feature = "gpu-v3d71")]
pub mod fill71;
#[cfg(feature = "gpu-v3d71")]
pub mod format71;
#[cfg(feature = "gpu-v3d71")]
pub mod glue71;
#[cfg(feature = "gpu-v3d71")]
pub mod ident71;
#[cfg(feature = "gpu-v3d71")]
pub mod limits71;
#[cfg(all(feature = "gpu-v3d71", feature = "host-test"))]
pub mod mip71;
#[cfg(feature = "gpu-v3d71")]
pub mod prim71;
#[cfg(feature = "gpu-v3d71")]
pub mod record71;
#[cfg(feature = "gpu-v3d71")]
#[allow(clippy::eq_op)]
pub mod rt71;
#[cfg(feature = "gpu-v3d71")]
pub mod sampler71;
#[cfg(feature = "gpu-v3d71")]
pub mod table71;
#[cfg(all(feature = "gpu-v3d71", feature = "host-test"))]
pub mod table71tex;
#[cfg(all(feature = "gpu-v3d71", feature = "host-test"))]
pub mod texfill71;
#[cfg(all(feature = "gpu-v3d71", feature = "host-test"))]
pub mod texglue71;
#[cfg(feature = "gpu-v3d71")]
pub mod texstate71;
#[cfg(all(feature = "gpu-v3d71", feature = "host-test"))]
pub mod texture71;
#[cfg(feature = "gpu-v3d71")]
pub mod texuni71;
#[cfg(all(feature = "gpu-v3d71", feature = "host-test"))]
pub mod tfuplan71;
#[cfg(feature = "gpu-v3d71")]
pub mod uniform71;
#[cfg(feature = "gpu-v3d71")]
pub mod zskeep71;

/// The 7.1 frame-level packets: only the tests build them until backend71
/// emits its frame through them.
#[cfg(all(test, feature = "gpu-v3d71", feature = "host-test", not(feature = "report-es2")))]
mod frame71;

/// The host tests of the pure 7.1 modules. Those modules hold no
/// `feature = ...` other than `host-test`, so the tests give the same result
/// in every feature set: they run in the plain `gpu-v3d71` set, not again
/// beside `report-es2`.
#[cfg(all(test, feature = "gpu-v3d71", feature = "host-test", not(feature = "report-es2")))]
mod tests71;
