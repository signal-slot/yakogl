// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The boundary between the GL core and a GPU command backend, under the
//! path it has in the library (`crate::backend`): the GL core's module whole
//! (`yakogl-core`'s contract and the functions that ask the answers below),
//! and what the GL core asks this back end outside its table, the table of
//! hooks it declares and reads ([`crate::gl::hooks::BackendHooks`]). A build
//! links one back end's crate, so the symbol is defined once; each answer
//! reads the back end's own state alone, so a build on a mock table (the
//! host tests) links it without the OSAL's submit.

use crate::gl::hooks::BackendHooks;
pub use yakogl_gl::backend::*;

/// The Mali's answers (src/gl/hooks.rs says what each entry is asked).
#[no_mangle]
pub static yakogl_gl_backend_hooks: BackendHooks = BackendHooks {
    narrow_la_texels: hook_narrow_la_texels,
    samples_rendered_depth: hook_samples_rendered_depth,
    defers_depth_storage: hook_defers_depth_storage,
    storage_current: hook_storage_current,
    window_msaa: hook_window_msaa,
    owned_layout: crate::gl::hooks::owns_no_layout,
    write_texels: crate::gl::hooks::no_texels_written,
    read_texels: crate::gl::hooks::no_texels_read,
    /* one open frame, submitted at a context switch as before */
    open_frame: crate::gl::hooks::OpenFrameHooks::NONE,
    index_bounds: hook_index_bounds,
    resolve_direct: crate::gl::hooks::no_resolve_direct,
    renderer: crate::mali::backend::renderer,
    repeat_draw: crate::mali::backend::repeat_draw,
    #[cfg(feature = "host-test")]
    rig_reset: hook_rig_reset,
};

/// `narrow_la_texels`: the Mali samples nothing narrow yet
/// (`mali::backend::SAMPLED_TEXFMTS`).
fn hook_narrow_la_texels() -> bool {
    false
}

/// `samples_rendered_depth`: the back end's C entry point of the same
/// question.
fn hook_samples_rendered_depth(id: u32, w: u32, h: u32) -> bool {
    crate::mali::backend::mali_depth_sampled(id, w, h)
}

/// `defers_depth_storage`: the Mali does not defer it; a depth texture's
/// storage is allocated at once.
fn hook_defers_depth_storage() -> bool {
    false
}

/// `storage_current`: the Mali keeps no image of its own to write back.
fn hook_storage_current(_: &GlesTextureBind) {}

/// `window_msaa`: the Mali multisamples a 4x window surface in every build,
/// but not on an arch-7 GPU (src/mali/jm/frame.rs `NOT_BUILT_TARGET`).
fn hook_window_msaa() -> bool {
    !yakogl_core::gpu::mali::job_manager()
}

/// `index_bounds`: the arch-7 path's vertex job needs an in-place indexed
/// draw's bounds; arch 10 does not.
fn hook_index_bounds() -> bool {
    crate::mali::backend::needs_index_bounds()
}

/// `rig_reset`: the Mali has no switch a rig puts back.
#[cfg(feature = "host-test")]
fn hook_rig_reset() {}
