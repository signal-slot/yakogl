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

use crate::gl::context::CAP_MIP_LEVELS;
use crate::gl::hooks::BackendHooks;
use crate::vivante::owned;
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

/// `owned_layout`: the textures [`owned::layout_of`] names (step A of
/// docs/notes/gc-tiled-storage.md: the layered classes and the 8-byte and
/// 16-byte texels) are one TILED resource laid out by
/// [`owned::owned_layout`], while [`owned::enabled`]; every other texture,
/// and every texture while it is off, is the GL core's linear chain, with
/// the tiled twin of `tiled_copy` where the texture unit needs one.
///
/// A level's `pitch` and `layer_stride` are the engines': those of one
/// 8-byte plane for a 128-bit level, whose second plane follows the first
/// plane's layers ([`owned::Layout::second_plane_offset`]).
fn hook_owned_layout(type_: GlesTexType, texfmt: u8, w: u32, h: u32, layers: u32, levels: u8) -> Option<OwnedLayout> {
    if !owned::enabled() || usize::from(levels) > CAP_MIP_LEVELS {
        return None;
    }
    let l = owned::layout_of(type_, texfmt, w, h, layers, levels)?;
    let mut level = [OwnedLevel::default(); CAP_MIP_LEVELS];
    for (to, from) in level.iter_mut().zip(&l.level[..usize::from(l.levels)]) {
        *to = OwnedLevel { off: from.off, pitch: from.pitch, layer_stride: from.layer_stride };
    }
    Some(OwnedLayout { bytes: l.bytes, align: l.align, levels: l.levels, level })
}

/// The layout of owned binding `b` (its levels: the chain's, as the GL
/// core's `owned_bind` gives them), when `r` is a rectangle of its level
/// `r.level` that is not empty and the storage has a CPU view.
/// `None` (said once) for anything else: a binding [`owned::layout_of`]
/// does not own, storage with no CPU view or shorter than the layout, a
/// rectangle outside the level or the layer.
fn owned_rect(b: &GlesTextureBind, r: &TexelRect) -> Option<owned::Layout> {
    let found = owned::bind_layout(b, b.mip_levels.max(1)).and_then(|l| {
        let lv = *l.level[..usize::from(l.levels)].get(usize::from(r.level))?;
        let inside = r.layer < lv.layers
            && r.x.checked_add(r.w).is_some_and(|e| e <= lv.width)
            && r.y.checked_add(r.h).is_some_and(|e| e <= lv.height);
        (inside && !b.cpu.is_null() && b.bytes >= l.bytes).then_some(l)
    });
    if found.is_none() {
        crate::glog_once!("yakogl/vivante: a texel rectangle outside an owned texture's layout: not moved");
    }
    found.filter(|_| r.w != 0 && r.h != 0)
}

/// The bytes of the storage a rectangle of `l` touches: the range of
/// [`owned::touched`] in the layer, and the same range of the second plane
/// of a 128-bit level.
fn touched_ranges(l: &owned::Layout, r: &TexelRect) -> [Option<(usize, usize)>; 2] {
    let (at, n) = owned::touched(l, r.level, r.x, r.y, r.w, r.h);
    let first = l.layer_offset(r.level, r.layer) + at;
    [Some((first, n)), l.second_plane_offset(r.level).map(|p1| (first + p1 as usize, n))]
}

/// Bytes `r.h` rows of `r.w` texels of `bpp` bytes take, `pitch` apart.
fn rows_bytes(r: &TexelRect, bpp: u32, pitch: u32) -> usize {
    (r.h as usize - 1) * pitch as usize + r.w as usize * bpp as usize
}

/// `write_texels`: the rectangle tiled into the texture's own storage where
/// its layout puts it ([`owned::write_rect`]; the two planes of a 128-bit
/// texel), and the bytes written flushed from the CPU's cache.
///
/// # Safety
/// The entry's: `src` holds `r.h` rows of `r.w` texels of `b.format`,
/// `src_pitch` bytes apart, and `b.cpu` is the storage's CPU view for
/// `b.bytes` bytes, which nothing else refers to during the call.
unsafe fn hook_write_texels(b: &GlesTextureBind, r: &TexelRect, src: *const u8, src_pitch: u32) {
    let Some(l) = owned_rect(b, r) else { return };
    if src.is_null() {
        return;
    }
    // SAFETY: the caller's contract: the rows of `r` at `src`, and the
    // storage of the layout's bytes at `b.cpu` (`owned_rect` checked
    // `b.bytes`), written by the GL core through this hook alone.
    let (from, storage) = unsafe {
        (
            core::slice::from_raw_parts(src, rows_bytes(r, l.bpp, src_pitch)),
            core::slice::from_raw_parts_mut(b.cpu as *mut u8, l.bytes as usize),
        )
    };
    owned::write_rect(&l, storage, r.level, r.layer, r.x, r.y, r.w, r.h, from, src_pitch as usize);
    for (at, n) in touched_ranges(&l, r).into_iter().flatten() {
        // SAFETY: a range of the storage (`owned::touched` stays in the layer).
        unsafe { crate::osal::cache_flush(storage.as_mut_ptr().add(at) as *mut core::ffi::c_void, n) };
    }
}

/// `read_texels`: the rectangle untiled from the texture's own storage
/// ([`owned::read_rect`]), behind an invalidate of the bytes it reads. The
/// GL core has waited for the kicks that write the texture.
///
/// # Safety
/// The entry's: `dst` holds `r.h` rows of `r.w` texels of `b.format`,
/// `dst_pitch` bytes apart, and `b.cpu` is the storage's CPU view for
/// `b.bytes` bytes.
unsafe fn hook_read_texels(b: &GlesTextureBind, r: &TexelRect, dst: *mut u8, dst_pitch: u32) {
    let Some(l) = owned_rect(b, r) else { return };
    if dst.is_null() {
        return;
    }
    for (at, n) in touched_ranges(&l, r).into_iter().flatten() {
        // SAFETY: a range of the storage (`owned::touched` stays in the layer).
        unsafe { crate::osal::cache_invd((b.cpu as *mut u8).add(at) as *mut core::ffi::c_void, n) };
    }
    // SAFETY: the caller's contract: room for the rows of `r` at `dst`, and
    // the storage of the layout's bytes at `b.cpu`.
    let (to, storage) = unsafe {
        (
            core::slice::from_raw_parts_mut(dst, rows_bytes(r, l.bpp, dst_pitch)),
            core::slice::from_raw_parts(b.cpu as *const u8, l.bytes as usize),
        )
    };
    owned::read_rect(&l, storage, r.level, r.layer, r.x, r.y, r.w, r.h, to, dst_pitch as usize);
}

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
