// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The boundary between the GL core and a GPU command backend (`backend.h`):
//! the contract itself is `yakogl-core`'s (src/core/backend.rs: [`GlesDraw`],
//! [`YakoglBackend`], the core's view of the table), re-exported here whole.
//! What is here is what names the GPU's back end: the table this build links
//! as [`g_backend`], and the answers that are not entries of the table, which
//! the GL core reads through its own table of them
//! ([`crate::gl::hooks::BackendHooks`], defined here).

#[cfg(feature = "gpu-mali")]
pub use crate::gl::hooks::renderer;
#[cfg(feature = "host-test")]
pub use crate::gl::hooks::rig_reset;
use crate::gl::hooks::BackendHooks;
pub use crate::gl::hooks::{
    defers_depth_storage, narrow_la_texels, samples_rendered_depth, storage_current, window_msaa,
};
pub use yakogl_core::backend::*;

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
/// declares and reads, defined here, where the back ends are visible. Each
/// function below names the back ends with an answer, as `DEPTH_ONLY_TARGETS`
/// names its own; each back end answers from its own state alone, so a
/// build on a mock table (the host tests) links them without the C job
/// builders.
#[no_mangle]
pub static yakogl_gl_backend_hooks: BackendHooks = BackendHooks {
    narrow_la_texels: hook_narrow_la_texels,
    samples_rendered_depth: hook_samples_rendered_depth,
    defers_depth_storage: hook_defers_depth_storage,
    storage_current: hook_storage_current,
    window_msaa: hook_window_msaa,
    #[cfg(feature = "gpu-mali")]
    renderer: crate::mali::backend::renderer,
    #[cfg(feature = "host-test")]
    rig_reset: hook_rig_reset,
};

/// `narrow_la_texels`: the PowerVR's and the GC7000's switch, the V3D
/// always; the Mali samples nothing yet (`mali::backend::SAMPLED_TEXFMTS`).
fn hook_narrow_la_texels() -> bool {
    #[cfg(feature = "gpu-vivante")]
    {
        crate::vivante::backend::narrow_la_on()
    }
    #[cfg(feature = "gpu-v3d")]
    {
        true
    }
    #[cfg(feature = "gpu-powervr")]
    {
        crate::pvr::backend::narrow_la_on()
    }
    #[cfg(feature = "gpu-mali")]
    {
        false
    }
}

/// `samples_rendered_depth`: every back end has an answer.
fn hook_samples_rendered_depth(id: u32, w: u32, h: u32) -> bool {
    #[cfg(feature = "gpu-v3d")]
    {
        crate::v3d::backend::v3d_depth_sampled(id, w, h)
    }
    #[cfg(feature = "gpu-powervr")]
    {
        crate::pvr::backend::pvr_depth_sampled(id, w, h)
    }
    #[cfg(feature = "gpu-vivante")]
    {
        crate::vivante::depth_sample::gc_depth_sampled(id, w, h)
    }
    #[cfg(feature = "gpu-mali")]
    {
        crate::mali::backend::mali_depth_sampled(id, w, h)
    }
}

/// `defers_depth_storage`: the V3D and the PowerVR, while initialised.
fn hook_defers_depth_storage() -> bool {
    #[cfg(feature = "gpu-v3d")]
    {
        crate::v3d::backend::v3d_defers_depth_storage()
    }
    #[cfg(feature = "gpu-powervr")]
    {
        crate::pvr::backend::pvr_defers_depth_storage()
    }
    #[cfg(not(any(feature = "gpu-v3d", feature = "gpu-powervr")))]
    {
        false
    }
}

/// `storage_current`: the V3D's lazy raster store and the GC7000's lazy
/// TILED shadow.
fn hook_storage_current(b: &GlesTextureBind) {
    #[cfg(feature = "gpu-v3d")]
    crate::v3d::backend::v3d_storage_current(b);
    #[cfg(feature = "gpu-vivante")]
    crate::vivante::storage::gc_storage_current(b);
    #[cfg(not(any(feature = "gpu-v3d", feature = "gpu-vivante")))]
    let _ = b;
}

/// `window_msaa`: the V3D's and the GC7000's MSAA switch; the PowerVR and
/// the Mali multisample a 4x window surface in every build.
fn hook_window_msaa() -> bool {
    #[cfg(feature = "gpu-v3d")]
    {
        crate::v3d::backend::msaa_on()
    }
    #[cfg(feature = "gpu-vivante")]
    {
        crate::vivante::backend::msaa_on()
    }
    #[cfg(not(any(feature = "gpu-v3d", feature = "gpu-vivante")))]
    {
        true
    }
}

/// `rig_reset`: the narrow luminance/alpha store of the PowerVR and the
/// GC7000 is on again, whatever arm of the test knob a test selected.
#[cfg(feature = "host-test")]
fn hook_rig_reset() {
    #[cfg(all(feature = "gpu-powervr", feature = "test-knobs"))]
    crate::pvr::backend::pvr_debug_set_narrow_la(1);
    #[cfg(all(feature = "gpu-vivante", feature = "test-knobs"))]
    crate::vivante::backend::gc_debug_set_narrow_la(1);
}

/// The answers above as the GL core reads them, where a test can turn a
/// back end's switch: the knobs of a `test-knobs` build, and the V3D's.
#[cfg(all(
    test,
    any(feature = "gpu-v3d", all(feature = "test-knobs", any(feature = "gpu-powervr", feature = "gpu-vivante")))
))]
mod tests {
    use crate::gl::hooks;
    use crate::testutil::TestGl;

    /// The GL core's narrow luminance/alpha answer is the PowerVR's test
    /// knob, and a new rig starts at the knob's default whatever the test
    /// before it selected.
    #[cfg(all(feature = "gpu-powervr", feature = "test-knobs"))]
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

    /// The same on the GC7000, with its knob.
    #[cfg(all(feature = "gpu-vivante", feature = "test-knobs"))]
    #[test]
    fn the_narrow_la_answer_is_the_gc7000_s_knob_and_a_rig_puts_it_back() {
        let gl = TestGl::new(4, 4);
        assert!(hooks::narrow_la_texels(), "narrow by default");
        assert_eq!(crate::vivante::backend::gc_debug_set_narrow_la(0), 1);
        assert!(!hooks::narrow_la_texels(), "the RGBA8 arm");
        drop(gl);
        let _gl = TestGl::new(4, 4);
        assert!(hooks::narrow_la_texels(), "the next rig");
    }

    /// The GL core's question for the 4x EGL config is the GC7000's MSAA
    /// switch: off, and on while the test knob says so.
    #[cfg(all(feature = "gpu-vivante", feature = "test-knobs"))]
    #[test]
    fn the_window_msaa_answer_is_the_gc7000_s_switch() {
        let _gl = TestGl::new(4, 4);
        assert!(!hooks::window_msaa());
        crate::vivante::backend::gc_debug_set_msaa(1);
        let on = hooks::window_msaa();
        crate::vivante::backend::gc_debug_set_msaa(0);
        assert!(on);
        assert!(!hooks::window_msaa());
    }

    /// The same on the V3D, with its switch.
    #[cfg(feature = "gpu-v3d")]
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
