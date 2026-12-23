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

/// The GC7000's answers (src/gl/hooks.rs says what each entry is asked).
#[no_mangle]
pub static yakogl_gl_backend_hooks: BackendHooks = BackendHooks {
    narrow_la_texels: crate::vivante::backend::narrow_la_on,
    samples_rendered_depth: crate::vivante::depth_sample::gc_depth_sampled,
    defers_depth_storage: hook_defers_depth_storage,
    storage_current: crate::vivante::storage::gc_storage_current,
    window_msaa: crate::vivante::backend::msaa_on,
    owned_layout: hook_owned_layout,
    write_texels: hook_write_texels,
    read_texels: hook_read_texels,
    #[cfg(feature = "host-test")]
    rig_reset: hook_rig_reset,
};

/// `defers_depth_storage`: the GC7000 does not defer it; a depth texture's
/// storage is allocated at once.
fn hook_defers_depth_storage() -> bool {
    false
}

/// `owned_layout`: the GC7000 owns no texture's layout yet; every texture
/// is the GL core's linear chain, with the tiled twin of `tiled_copy` where
/// the texture unit needs one. docs/notes/gc-tiled-storage.md item
/// tiled-alloc-upload answers here for its classes.
fn hook_owned_layout(
    _type: GlesTexType,
    _texfmt: u8,
    _w: u32,
    _h: u32,
    _layers: u32,
    _levels: u8,
) -> Option<OwnedLayout> {
    None
}

/// `write_texels`: never called while [`hook_owned_layout`] owns nothing.
///
/// # Safety
/// None needed: it touches nothing.
unsafe fn hook_write_texels(_b: &GlesTextureBind, _r: &TexelRect, _src: *const u8, _src_pitch: u32) {}

/// `read_texels`: never called while [`hook_owned_layout`] owns nothing.
///
/// # Safety
/// None needed: it touches nothing.
unsafe fn hook_read_texels(_b: &GlesTextureBind, _r: &TexelRect, _dst: *mut u8, _dst_pitch: u32) {}

/// `rig_reset`: the narrow luminance/alpha store is on again, whatever arm
/// of the test knob a test selected.
#[cfg(feature = "host-test")]
fn hook_rig_reset() {
    #[cfg(feature = "test-knobs")]
    crate::vivante::backend::gc_debug_set_narrow_la(1);
}

/// The answers above as the GL core reads them, where a test can turn the
/// back end's switch: the knobs of a `test-knobs` build.
#[cfg(all(test, feature = "test-knobs"))]
mod tests {
    use crate::gl::hooks;
    use crate::testutil::TestGl;

    /// The GL core's narrow luminance/alpha answer is the GC7000's test
    /// knob, and a new rig starts at the knob's default whatever the test
    /// before it selected.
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
}
