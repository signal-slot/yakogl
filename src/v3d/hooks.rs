// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The boundary between the GL core and a GPU command backend, under the
//! path it has in the library (`crate::backend`): the GL core's module whole
//! (`yakogl-core`'s contract and the functions that ask the answers below),
//! and what the GL core asks this back end outside its table, the table of
//! hooks it declares and reads ([`crate::gl::hooks::BackendHooks`]). A build
//! links one back end's crate, so the symbol is defined once; each answer
//! reads the back end's own state alone, so a build on a mock table (the
//! host tests) links it without the C job builders.

use crate::gl::hooks::BackendHooks;
pub use yakogl_gl::backend::*;

/// The V3D's answers (src/gl/hooks.rs says what each entry is asked).
#[no_mangle]
pub static yakogl_gl_backend_hooks: BackendHooks = BackendHooks {
    narrow_la_texels: hook_narrow_la_texels,
    samples_rendered_depth: hook_samples_rendered_depth,
    defers_depth_storage: crate::v3d::backend::v3d_defers_depth_storage,
    storage_current: hook_storage_current,
    window_msaa: crate::v3d::backend::msaa_on,
    owned_layout: crate::gl::hooks::owns_no_layout,
    write_texels: crate::gl::hooks::no_texels_written,
    read_texels: crate::gl::hooks::no_texels_read,
    /* one open frame, submitted at a context switch as before */
    open_frame: crate::gl::hooks::OpenFrameHooks::NONE,
    index_bounds: crate::gl::hooks::no_index_bounds,
    resolve_direct: crate::gl::hooks::no_resolve_direct,
    #[cfg(feature = "host-test")]
    rig_reset: hook_rig_reset,
};

/// `narrow_la_texels`: the V3D always samples them narrow, as the TMU's R8
/// and RG8 with a swizzle.
fn hook_narrow_la_texels() -> bool {
    true
}

/// `samples_rendered_depth`: the table of the build answers, the 7.1 one or
/// the 4.2 one, each no while it is not initialised.
fn hook_samples_rendered_depth(id: u32, w: u32, h: u32) -> bool {
    #[cfg(feature = "gpu-v3d71")]
    if crate::v3d::table71::inited() {
        return crate::v3d::table71::depth_sampled(id, w, h);
    }
    crate::v3d::backend::v3d_depth_sampled(id, w, h)
}

/// `storage_current`: the table of the build writes level 0 back, the 7.1
/// one from a target's tiled image (src/v3d/table71tex.rs) or the 4.2 one
/// from its render image, each nothing while it is not initialised.
fn hook_storage_current(b: &GlesTextureBind) {
    #[cfg(feature = "gpu-v3d71")]
    if crate::v3d::table71::inited() {
        return crate::v3d::table71::storage_current(b);
    }
    crate::v3d::backend::v3d_storage_current(b)
}

/// `rig_reset`: the V3D has no switch a rig puts back.
#[cfg(feature = "host-test")]
fn hook_rig_reset() {}

/// The answers above as the GL core reads them, where a test can turn the
/// back end's switch.
#[cfg(test)]
mod tests {
    use crate::gl::hooks;
    use crate::testutil::TestGl;

    /// The GL core's question for the 4x EGL config is the V3D's MSAA
    /// switch: off, and on while the switch says so.
    #[test]
    fn the_window_msaa_answer_is_the_v3d_s_switch() {
        let _gl = TestGl::new(4, 4);
        assert!(!hooks::window_msaa());
        crate::v3d::backend::v3d_debug_set_msaa(1);
        let on = hooks::window_msaa();
        crate::v3d::backend::v3d_debug_set_msaa(0);
        assert!(on);
        assert!(!hooks::window_msaa());
    }
}
