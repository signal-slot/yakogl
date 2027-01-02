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
use crate::vivante::{ms_colour, owned};
pub use yakogl_gl::backend::*;

/// `crate::backend::samples_rendered_depth`'s GC answer: never. A depth
/// texture is owned D24S8 storage the pixel engine writes in place and the
/// texture unit samples in place (owned_desc.rs), and
/// `gl::texture::depth_for_draw` returns for such a texture before it asks.
/// No other depth image is sampled from where it was rendered: a texture
/// that is not owned has its depth resolved into its texels by the GL core.
fn gc_depth_sampled(_id: u32, _w: u32, _h: u32) -> bool {
    false
}

/// The GC7000's answers (src/gl/hooks.rs says what each entry is asked).
#[no_mangle]
pub static yakogl_gl_backend_hooks: BackendHooks = BackendHooks {
    narrow_la_texels: crate::vivante::backend::narrow_la_on,
    samples_rendered_depth: gc_depth_sampled,
    defers_depth_storage: hook_defers_depth_storage,
    storage_current: crate::vivante::storage::gc_storage_current,
    window_msaa: crate::vivante::backend::msaa_on,
    owned_layout: hook_owned_layout,
    write_texels: hook_write_texels,
    read_texels: crate::vivante::storage::gc_read_texels,
    /* one open frame, submitted at a context switch as before */
    open_frame: crate::gl::hooks::OpenFrameHooks::NONE,
    index_bounds: crate::gl::hooks::no_index_bounds,
    resolve_direct: hook_resolve_direct,
    #[cfg(feature = "host-test")]
    rig_reset: hook_rig_reset,
};

/// `defers_depth_storage`: the GC7000 does not defer it; a depth texture's
/// storage is allocated at once.
fn hook_defers_depth_storage() -> bool {
    false
}

/// `owned_layout`: the textures [`owned::layout_of`] names (steps A and B
/// of docs/notes/gc-tiled-storage.md: every texture of an uncompressed
/// format, GL_R32F included; the GL core asks about a depth texture,
/// whose texels share R32F, as `GLES_TEXFMT_D24S8`) are one TILED resource laid out by
/// [`owned::owned_layout`], while the installed `g_backend` table is the
/// GC7000's ([`vivante_table_installed`]); every other texture, and every
/// texture while a host test runs on a stand-in table, is the GL core's
/// linear chain.
///
/// A level's `pitch` and `layer_stride` are the engines': those of one
/// 8-byte plane for a 128-bit level, whose second plane follows the first
/// plane's layers ([`owned::Layout::second_plane_offset`]).
///
/// Asked with `GLES_TEXFMT_D24S8`, the answer is a depth texture's
/// SUPER_TILED D24S8 layout ([`owned::depth_layout`]), which the GL core
/// asks for every depth 2D texture, cube and 2D array.
///
/// Asked with `GLES_TEXTYPE_2D_MS`, the answer is where a 4x colour image of
/// `w` x `h` pixels keeps its samples ([`ms_layout`]): one level, its `pitch`
/// that of a row of samples.
fn hook_owned_layout(type_: GlesTexType, texfmt: u8, w: u32, h: u32, layers: u32, levels: u8) -> Option<OwnedLayout> {
    if !vivante_table_installed() || usize::from(levels) > CAP_MIP_LEVELS {
        return None;
    }
    if type_ == GLES_TEXTYPE_2D_MS {
        let l = ms_layout(texfmt, w, h).filter(|_| layers == 1 && levels == 1)?;
        let mut level = [OwnedLevel::default(); CAP_MIP_LEVELS];
        level[0] = OwnedLevel { off: 0, pitch: l.pitch, layer_stride: l.bytes };
        return Some(OwnedLayout { bytes: l.bytes, align: l.align, levels: 1, level });
    }
    let l = owned::layout_of(type_, texfmt, w, h, layers, levels)?;
    let mut level = [OwnedLevel::default(); CAP_MIP_LEVELS];
    for (to, from) in level.iter_mut().zip(&l.level[..usize::from(l.levels)]) {
        *to = OwnedLevel { off: from.off, pitch: from.pitch, layer_stride: from.layer_stride };
    }
    Some(OwnedLayout { bytes: l.bytes, align: l.align, levels: l.levels, level })
}

/// The sample storage of a 4x colour image of `w` x `h` pixels whose texels
/// are `texfmt` ([`ms_colour::layout_of`], which takes the surface format).
fn ms_layout(texfmt: u8, w: u32, h: u32) -> Option<ms_colour::Layout> {
    let surface = match texfmt {
        GLES_TEXFMT_RGBA8 => GLES_SURF_RGBA8888,
        GLES_TEXFMT_SRGB8_A8 => GLES_SURF_SRGB8_A8,
        _ => return None,
    };
    ms_colour::layout_of(w, h, surface)
}

/// Is the installed `g_backend` table the GC7000's? Compared by its name
/// pointer, not by the table's address: a host test may install a patched
/// copy of `yakogl_backend_vivante` (gc_tiled_storage_rt_scratch, _widen),
/// which is still this back end, while a stand-in table (the recording
/// mock and the tests' own tables) is not and keeps linear storage.
fn vivante_table_installed() -> bool {
    // SAFETY: g_backend is null or points at a static table.
    unsafe { (*core::ptr::addr_of!(g_backend)).as_ref() }
        .is_some_and(|t| core::ptr::eq(t.name, crate::vivante::backend::yakogl_backend_vivante.name))
}

/// Is `b` the depth and stencil of a window (`GLES_TEXBIND_OWNED_WINDOW_DEPTH`)?
/// Its storage has the size of a depth renderbuffer's layout and its words
/// row-linear ([`owned::window_depth_offset`], which says why).
pub(crate) fn window_depth(b: &GlesTextureBind) -> bool {
    b.owned == GLES_TEXBIND_OWNED_WINDOW_DEPTH
}

/// Does the storage of `b` hold D24S8 words, moved in the GL core's form of
/// a [`TexelAspect`]: an owned depth texture's or renderbuffer's, or a
/// window's ([`window_depth`])?
fn depth_words(b: &GlesTextureBind) -> bool {
    b.owned == GLES_TEXBIND_OWNED_DEPTH || window_depth(b)
}

/// The layout of owned binding `b` (its levels: the chain's, as the GL
/// core's `owned_bind` gives them; a window's depth: the D24S8 level its
/// storage was sized by), when `r` is a rectangle of its level
/// `r.level` that is not empty and the storage has a CPU view.
/// `None` (said once) for anything else: a binding [`owned::layout_of`]
/// does not own, storage with no CPU view or shorter than the layout, a
/// rectangle outside the level or the layer; and for a 4x image's samples,
/// which have no texel the CPU can address ([`ms_rect`] bounds those).
pub(crate) fn owned_rect(b: &GlesTextureBind, r: &TexelRect) -> Option<owned::Layout> {
    if b.owned == GLES_TEXBIND_OWNED_MS {
        crate::glog_once!("yakogl/vivante: the samples of a 4x image are not the CPU's to move: refused");
        return None;
    }
    let sized_as = GlesTextureBind { owned: if depth_words(b) { GLES_TEXBIND_OWNED_DEPTH } else { b.owned }, ..*b };
    let found = owned::bind_layout(&sized_as, b.mip_levels.max(1)).and_then(|l| {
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

/// [`owned_rect`] for a 4x image that holds its samples
/// (`GLES_TEXBIND_OWNED_MS`): its layout when `r`, in pixels, is a rectangle
/// of it that is not empty and the storage is as long as the layout. The
/// storage needs no CPU view.
pub(crate) fn ms_rect(b: &GlesTextureBind, r: &TexelRect) -> Option<ms_colour::Layout> {
    let found = ms_layout(b.format, b.width, b.height).filter(|l| {
        r.level == 0
            && r.layer == 0
            && r.w != 0
            && r.h != 0
            && r.x.checked_add(r.w).is_some_and(|e| e <= l.width)
            && r.y.checked_add(r.h).is_some_and(|e| e <= l.height)
            && b.bytes >= l.bytes
    });
    if found.is_none() {
        crate::glog_once!("yakogl/vivante: a pixel rectangle outside a 4x image's layout: not read");
    }
    found
}

/// The bytes of the storage of `b` a rectangle of `l` touches: the range of
/// [`owned::touched`] in the layer, and the same range of the second plane
/// of a 128-bit level; a window's depth: its rows
/// ([`owned::window_depth_touched`]).
pub(crate) fn touched_ranges(b: &GlesTextureBind, l: &owned::Layout, r: &TexelRect) -> [Option<(usize, usize)>; 2] {
    if window_depth(b) {
        return [Some(owned::window_depth_touched(l, r.x, r.y, r.w, r.h)), None];
    }
    let (at, n) = owned::touched(l, r.level, r.x, r.y, r.w, r.h);
    let first = l.layer_offset(r.level, r.layer) + at;
    [Some((first, n)), l.second_plane_offset(r.level).map(|p1| (first + p1 as usize, n))]
}

/// Bytes `r.h` rows of `r.w` texels of `bpp` bytes take, `pitch` apart.
pub(crate) fn rows_bytes(r: &TexelRect, bpp: u32, pitch: u32) -> usize {
    (r.h as usize - 1) * pitch as usize + r.w as usize * bpp as usize
}

/// Bytes a texel of `r` takes on the GL core's side of the hooks for
/// binding `b` laid out as `l`: the storage's texel, or for an owned depth
/// texture (`GLES_TEXBIND_OWNED_DEPTH`) and a window's depth the form `r.aspect` names
/// ([`owned::depth_texel_bytes`]: an R32F depth, a stencil byte, or both).
pub(crate) fn hook_texel_bytes(b: &GlesTextureBind, l: &owned::Layout, r: &TexelRect) -> u32 {
    if depth_words(b) {
        owned::depth_texel_bytes(r.aspect)
    } else {
        l.bpp
    }
}

/// `read_texels`' move of rectangle `r` of binding `b` (laid out as `l`)
/// out of `storage` into `to`, rows `pitch` bytes apart: the texels as
/// stored ([`owned::read_rect`]), or an owned depth texture's converted to
/// the GL core's form ([`owned::read_depth_rect`]; a window's depth from
/// its rows, [`owned::read_window_depth_rect`]).
pub(crate) fn read_owned(
    b: &GlesTextureBind,
    l: &owned::Layout,
    r: &TexelRect,
    storage: &[u8],
    to: &mut [u8],
    pitch: u32,
) {
    if window_depth(b) {
        owned::read_window_depth_rect(l, storage, r.x, r.y, r.w, r.h, r.aspect, to, pitch as usize);
    } else if b.owned == GLES_TEXBIND_OWNED_DEPTH {
        owned::read_depth_rect(l, storage, r.level, r.layer, r.x, r.y, r.w, r.h, r.aspect, to, pitch as usize);
    } else {
        owned::read_rect(l, storage, r.level, r.layer, r.x, r.y, r.w, r.h, to, pitch as usize);
    }
}

/// `write_texels`: the rectangle tiled into the texture's own storage where
/// its layout puts it ([`owned::write_rect`]; the two planes of a 128-bit
/// texel; an owned depth texture's R32F depth or stencil bytes converted
/// into its D24S8 words, [`owned::write_depth_rect`]; a window's into its
/// rows, [`owned::write_window_depth_rect`]), and the bytes written flushed
/// from the CPU's cache. False when nothing was written: the samples of a 4x
/// image, storage without a CPU view or a rectangle outside the layout
/// ([`owned_rect`]), or no `src`. An empty rectangle is true.
///
/// # Safety
/// The entry's: `src` holds `r.h` rows of `r.w` texels of `b.format` (of
/// `r.aspect`'s form for an owned depth texture), `src_pitch` bytes apart, and `b.cpu` is the storage's CPU view for
/// `b.bytes` bytes, which nothing else refers to during the call.
unsafe fn hook_write_texels(b: &GlesTextureBind, r: &TexelRect, src: *const u8, src_pitch: u32) -> bool {
    if r.w == 0 || r.h == 0 {
        return true; /* nothing given */
    }
    let Some(l) = owned_rect(b, r) else { return false };
    if src.is_null() {
        return false;
    }
    // SAFETY: the caller's contract: the rows of `r` at `src`, and the
    // storage of the layout's bytes at `b.cpu` (`owned_rect` checked
    // `b.bytes`), written by the GL core through this hook alone.
    let (from, storage) = unsafe {
        (
            core::slice::from_raw_parts(src, rows_bytes(r, hook_texel_bytes(b, &l, r), src_pitch)),
            core::slice::from_raw_parts_mut(b.cpu as *mut u8, l.bytes as usize),
        )
    };
    if window_depth(b) {
        owned::write_window_depth_rect(&l, storage, r.x, r.y, r.w, r.h, r.aspect, from, src_pitch as usize);
    } else if b.owned == GLES_TEXBIND_OWNED_DEPTH {
        owned::write_depth_rect(&l, storage, r.level, r.layer, r.x, r.y, r.w, r.h, r.aspect, from, src_pitch as usize);
    } else {
        owned::write_rect(&l, storage, r.level, r.layer, r.x, r.y, r.w, r.h, from, src_pitch as usize);
    }
    for (at, n) in touched_ranges(b, &l, r).into_iter().flatten() {
        // SAFETY: a range of the storage (`owned::touched` stays in the layer).
        unsafe { crate::osal::cache_flush(storage.as_mut_ptr().add(at) as *mut core::ffi::c_void, n) };
    }
    true
}

/// `resolve_direct`: the resolve engine averages pixels `r` of the 4x image
/// `src` (`GLES_TEXBIND_OWNED_MS`) straight into the same pixels of level
/// `r.level`, layer `r.layer` of `dst`, when it writes nothing else there
/// ([`ms_colour::direct_window`], which says what that takes). The
/// destination is an owned 4x4 TILED level of the source's texels (RGBA8 or
/// the sRGB bytes: the engine moves the four bytes as they lie, so both
/// sides hold one encoding and one channel order, which the GL core has
/// made sure of). `None`, with nothing recorded, for anything else: a
/// SUPER_TILED or wider destination, a rectangle outside either image,
/// storage shorter than its layout, an address past 32 bits, or no stream.
///
/// The job is recorded, not submitted: the answer is the kick that holds it
/// (`backend::resolve_direct`), which the GL core stamps the destination
/// with.
fn hook_resolve_direct(src: &GlesTextureBind, dst: &GlesTextureBind, r: &TexelRect) -> Option<u32> {
    if src.owned != GLES_TEXBIND_OWNED_MS || dst.owned != GLES_TEXBIND_OWNED || src.format != dst.format {
        return None;
    }
    let l = ms_layout(src.format, src.width, src.height).filter(|l| src.bytes >= l.bytes)?;
    let to = owned::bind_layout(dst, dst.mip_levels.max(1)).filter(|to| dst.bytes >= to.bytes)?;
    if to.is_super_tiled() || to.bpp != ms_colour::BPP {
        return None;
    }
    let lv = to.level[..usize::from(to.levels)].get(usize::from(r.level)).filter(|lv| r.layer < lv.layers)?;
    let rect = ms_colour::Rect { x: r.x, y: r.y, w: r.w, h: r.h };
    let win = ms_colour::direct_window(&l, rect, lv.width, lv.height)?;
    let layer = u64::try_from(to.layer_offset(r.level, r.layer)).ok()?;
    let dest = ms_colour::Dest {
        gpu: u32::try_from(dst.base_gpu.checked_add(layer)?).ok()?,
        layout: ms_colour::DestLayout::Tiled,
        pitch: lv.pitch,
        rows: lv.padded_height,
    };
    let words = ms_colour::resolve_words(&l, u32::try_from(src.base_gpu).ok()?, win, &dest)?;
    crate::vivante::backend::resolve_direct(&words, win)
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
    /// switch: off, and on while the test knob says so, which is all the
    /// knob does.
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
