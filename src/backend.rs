// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The boundary between the GL core and a GPU command backend (`backend.h`):
//! the contract itself is `yakogl-core`'s (src/core/backend.rs: [`GlesDraw`],
//! [`YakoglBackend`], the core's view of the table), re-exported here whole
//! as the GL core has it (`yakogl_gl::backend`, with the functions that ask
//! a back end what is not an entry of its table).
//! What is here is the table this build links as [`g_backend`]. The answers
//! that are not entries of the table ([`crate::gl::hooks::BackendHooks`])
//! are defined by the back end's crate (`hooks.rs` beside it).

#[cfg(feature = "gpu-mali")]
pub use crate::gl::hooks::renderer;
#[cfg(feature = "host-test")]
pub use crate::gl::hooks::rig_reset;
pub use yakogl_gl::backend::*;

/// The GPU backend of this build (`extern const struct yakogl_backend
/// *g_backend;`): the one the GPU feature selected, exactly one per build as
/// in the C (`-DYAKOGL_GPU_VIVANTE`). `yakogl-core` declares the symbol and
/// reads it. A host-test build has its null one instead (re-exported above):
/// the PowerVR table would pull the driver's C command generators into every
/// test binary, and a test installs its own table.
#[cfg(all(not(feature = "host-test"), feature = "gpu-powervr"))]
#[no_mangle]
pub static mut g_backend: *const YakoglBackend = &crate::pvr::backend::yakogl_backend_pvr;

/// The GPU backend of this build; see above.
#[cfg(all(not(feature = "host-test"), feature = "gpu-vivante"))]
#[no_mangle]
pub static mut g_backend: *const YakoglBackend = &crate::vivante::backend::yakogl_backend_vivante;

/// The V3D table a `gpu-v3d` build links as `g_backend`: the Raspberry Pi
/// 4's 4.2 table, or with `gpu-v3d71` (which implies `gpu-v3d`) the Pi 5's
/// 7.1 table (docs/notes/v3d71-gl-table.md section 4). Also in a host-test
/// build, where `g_backend` starts null, so a test can see the pick.
#[cfg(all(feature = "gpu-v3d", not(feature = "gpu-v3d71")))]
pub use crate::v3d::backend::yakogl_backend_v3d as v3d_table;
/// The V3D table a `gpu-v3d` build links as `g_backend`; see above.
#[cfg(feature = "gpu-v3d71")]
pub use crate::v3d::table71::yakogl_backend_v3d71 as v3d_table;

/// The GPU backend of this build; see above.
#[cfg(all(not(feature = "host-test"), feature = "gpu-v3d"))]
#[no_mangle]
pub static mut g_backend: *const YakoglBackend = &v3d_table;

/// The GPU backend of this build; see above.
#[cfg(all(not(feature = "host-test"), feature = "gpu-mali"))]
#[no_mangle]
pub static mut g_backend: *const YakoglBackend = &crate::mali::backend::yakogl_backend_mali;
