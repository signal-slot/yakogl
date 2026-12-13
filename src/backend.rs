// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The boundary between the GL core and a GPU command backend (`backend.h`):
//! the contract itself is `yakogl-core`'s (src/core/backend.rs: [`GlesDraw`],
//! [`YakoglBackend`], the core's view of the table), re-exported here whole
//! as the GL core has it (`yakogl_gl::backend`, with the functions that ask
//! the answers below).
//! What is here is what names the GPU's back end: the table this build links
//! as [`g_backend`], and the answers that are not entries of the table, which
//! the GL core reads through its own table of them
//! ([`crate::gl::hooks::BackendHooks`]). A back end that is a crate of its own
//! defines that table itself (src/pvr/hooks.rs, src/vivante/hooks.rs,
//! src/v3d/hooks.rs); the one below is the Mali's.

#[cfg(feature = "gpu-mali")]
pub use crate::gl::hooks::renderer;
#[cfg(feature = "host-test")]
pub use crate::gl::hooks::rig_reset;
#[cfg(feature = "gpu-mali")]
use crate::gl::hooks::BackendHooks;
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

/// What the GL core asks this build's back end outside its table
/// (src/gl/hooks.rs says what each entry is asked): the symbol the GL core
/// declares and reads, defined here for the Mali, the back end that is a
/// module of this crate. It answers from its own state alone, so a build on
/// a mock table (the host tests) links it without the OSAL's submit.
#[cfg(feature = "gpu-mali")]
#[no_mangle]
pub static yakogl_gl_backend_hooks: BackendHooks = BackendHooks {
    narrow_la_texels: hook_narrow_la_texels,
    samples_rendered_depth: hook_samples_rendered_depth,
    defers_depth_storage: hook_defers_depth_storage,
    storage_current: hook_storage_current,
    window_msaa: hook_window_msaa,
    renderer: crate::mali::backend::renderer,
    #[cfg(feature = "host-test")]
    rig_reset: hook_rig_reset,
};

/// `narrow_la_texels`: the Mali samples nothing narrow yet
/// (`mali::backend::SAMPLED_TEXFMTS`).
#[cfg(feature = "gpu-mali")]
fn hook_narrow_la_texels() -> bool {
    false
}

/// `samples_rendered_depth`: the back end's C entry point of the same
/// question.
#[cfg(feature = "gpu-mali")]
fn hook_samples_rendered_depth(id: u32, w: u32, h: u32) -> bool {
    crate::mali::backend::mali_depth_sampled(id, w, h)
}

/// `defers_depth_storage`: the Mali does not defer it.
#[cfg(feature = "gpu-mali")]
fn hook_defers_depth_storage() -> bool {
    false
}

/// `storage_current`: the Mali keeps no image of its own to write back.
#[cfg(feature = "gpu-mali")]
fn hook_storage_current(_: &GlesTextureBind) {}

/// `window_msaa`: the Mali multisamples a 4x window surface in every build.
#[cfg(feature = "gpu-mali")]
fn hook_window_msaa() -> bool {
    true
}

/// `rig_reset`: the Mali has no switch a rig puts back.
#[cfg(all(feature = "host-test", feature = "gpu-mali"))]
fn hook_rig_reset() {}
