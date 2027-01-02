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

/// The PowerVR's answers (src/gl/hooks.rs says what each entry is asked).
#[no_mangle]
pub static yakogl_gl_backend_hooks: BackendHooks = BackendHooks {
    narrow_la_texels: crate::pvr::backend::narrow_la_on,
    samples_rendered_depth: crate::pvr::backend::pvr_depth_sampled,
    defers_depth_storage: crate::pvr::backend::pvr_defers_depth_storage,
    storage_current: hook_storage_current,
    window_msaa: hook_window_msaa,
    owned_layout: crate::gl::hooks::owns_no_layout,
    write_texels: crate::gl::hooks::no_texels_written,
    read_texels: crate::gl::hooks::no_texels_read,
    /* a texture frame is set aside at a context switch
     * (docs/notes/egl-open-frame-across-make-current.md) */
    open_frame: crate::gl::hooks::OpenFrameHooks {
        set_parking: crate::pvr::backend::pvr_set_parking,
        open_frame_target: crate::pvr::backend::pvr_open_frame_target,
        park_frame: crate::pvr::backend::pvr_park_frame,
        flush_recorded: crate::pvr::backend::pvr_flush_recorded,
        kick_parked: crate::pvr::backend::pvr_kick_parked,
        submit_parked: crate::pvr::backend::pvr_submit_parked,
        last_kick: crate::pvr::backend::pvr_last_kick,
    },
    index_bounds: crate::gl::hooks::no_index_bounds,
    resolve_direct: crate::gl::hooks::no_resolve_direct,
    #[cfg(feature = "host-test")]
    rig_reset: hook_rig_reset,
};

/// `storage_current`: the PowerVR keeps no image of its own to write back.
fn hook_storage_current(_: &GlesTextureBind) {}

/// `window_msaa`: the PowerVR multisamples a 4x window surface in every
/// build.
fn hook_window_msaa() -> bool {
    true
}

/// `rig_reset`: the narrow luminance/alpha store is on again, whatever arm
/// of the test knob a test selected.
#[cfg(feature = "host-test")]
fn hook_rig_reset() {
    #[cfg(feature = "test-knobs")]
    crate::pvr::backend::pvr_debug_set_narrow_la(1);
}

/// The answers above as the GL core reads them, where a test can turn the
/// back end's switch: the knob of a `test-knobs` build.
#[cfg(all(test, feature = "test-knobs"))]
mod tests {
    use crate::gl::hooks;
    use crate::testutil::TestGl;

    /// The GL core's narrow luminance/alpha answer is the PowerVR's test
    /// knob, and a new rig starts at the knob's default whatever the test
    /// before it selected.
    #[test]
    fn the_narrow_la_answer_is_the_powervr_s_knob_and_a_rig_puts_it_back() {
        let gl = TestGl::new(4, 4);
        assert!(hooks::narrow_la_texels(), "narrow by default");
        crate::pvr::backend::pvr_debug_set_narrow_la(0);
        assert!(!hooks::narrow_la_texels(), "the RGBA8 arm");
        drop(gl);
        let _gl = TestGl::new(4, 4);
        assert!(hooks::narrow_la_texels(), "the next rig");
    }
}
