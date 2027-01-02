// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! What the GL core asks the build's back end that is not an entry of its
//! table ([`crate::backend::YakoglBackend`]): [`BackendHooks`], a table of
//! functions the GL core declares and reads here and the build's back end
//! defines (`yakogl_gl_backend_hooks`: hooks.rs of the back end's crate),
//! the pattern of `g_backend`.
//!
//! The difference from the back end's table is who answers. `g_backend` is
//! whatever table is installed, a mock in the host tests; these are answered
//! by the GPU's back end of the build whatever table is installed, each from
//! its own state alone, so under a mock table an uninitialised back end
//! answers (no rendered depth, no deferred storage, nothing to write back)
//! and the narrow luminance/alpha store is the GPU's.

use crate::backend::{GlesTexType, GlesTextureBind};
use crate::gl::context::CAP_MIP_LEVELS;

/// One level's place in a layout the back end owns ([`OwnedLayout`]): bytes
/// from the storage's base, the row pitch in bytes the back end's engines
/// address it with, and the step in bytes from one layer (cube face, array
/// layer, 3D slice) to the next.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OwnedLevel {
    pub off: u32,
    pub pitch: u32,
    pub layer_stride: u32,
}

/// A storage layout the back end owns ([`owned_layout`]): the bytes and
/// the base alignment the GL core allocates, and every level of the chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnedLayout {
    pub bytes: u32,
    /// The base alignment in bytes (a power of two; 0 or 1: none beyond the
    /// heap's own).
    pub align: u32,
    /// The levels laid out: the `levels` [`owned_layout`] was asked for.
    pub levels: u8,
    pub level: [OwnedLevel; CAP_MIP_LEVELS],
}

/// Which part of a depth-stencil texel a [`TexelRect`] moves, and so the
/// texels the GL core hands over or gets back. Read only for a texture the
/// back end owns as depth (`GlesTextureBind::owned` ==
/// `GLES_TEXBIND_OWNED_DEPTH`); every other texture moves its texels whole
/// in its storage format, whatever this says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TexelAspect {
    /// The depth alone, as the GL core keeps it: one `f32` a texel (its
    /// R32F interface). A write keeps the texels' stencil.
    #[default]
    Depth,
    /// The stencil alone: one `u8` a texel. A write keeps the depth.
    Stencil,
    /// Both, 8 bytes a texel in GL's `FLOAT_32_UNSIGNED_INT_24_8_REV`
    /// order: the depth as an `f32`, then a `u32` whose low 8 bits are the
    /// stencil (the other 24 read 0 and are not written).
    Both,
}

/// A rectangle of one layer of one level of a texture, in texels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TexelRect {
    pub level: u8,
    pub layer: u32,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    /// The part of an owned depth texel moved ([`TexelAspect`]); ignored
    /// for every other texture.
    pub aspect: TexelAspect,
}

/// The answers of the build's back end; see the functions of this module,
/// one per entry, for what each is asked.
pub struct BackendHooks {
    /// [`narrow_la_texels`].
    pub narrow_la_texels: fn() -> bool,
    /// [`samples_rendered_depth`].
    pub samples_rendered_depth: fn(id: u32, w: u32, h: u32) -> bool,
    /// [`defers_depth_storage`].
    pub defers_depth_storage: fn() -> bool,
    /// [`storage_current`].
    pub storage_current: fn(b: &GlesTextureBind),
    /// [`window_msaa`].
    pub window_msaa: fn() -> bool,
    /// [`owned_layout`].
    pub owned_layout:
        fn(type_: GlesTexType, texfmt: u8, w: u32, h: u32, layers: u32, levels: u8) -> Option<OwnedLayout>,
    /// [`write_texels`].
    pub write_texels: unsafe fn(b: &GlesTextureBind, r: &TexelRect, src: *const u8, src_pitch: u32) -> bool,
    /// [`read_texels`].
    pub read_texels: unsafe fn(b: &GlesTextureBind, r: &TexelRect, dst: *mut u8, dst_pitch: u32) -> bool,
    /// The open frame a context switch sets aside ([`OpenFrameHooks`]).
    pub open_frame: OpenFrameHooks,
    /// [`index_bounds`].
    pub index_bounds: fn() -> bool,
    /// [`resolve_direct`].
    pub resolve_direct: fn(src: &GlesTextureBind, dst: &GlesTextureBind, r: &TexelRect) -> Option<u32>,
    /// [`renderer`].
    #[cfg(feature = "gpu-mali")]
    pub renderer: fn() -> &'static [u8],
    /// [`repeat_draw`].
    #[cfg(feature = "gpu-mali")]
    pub repeat_draw: fn() -> Option<RepeatDraw>,
    /// [`rig_reset`].
    #[cfg(feature = "host-test")]
    pub rig_reset: fn(),
}

/// The answer to [`repeat_draw`]: record the draw handed over last once
/// more, which is `d` with other indices (`index_count`, `index_buf_gpu`,
/// `index_min`, `index_max`), other values of its uniforms, and what
/// [`Other`] says: arrays elsewhere (`offset`, `buffer_gpu`,
/// `buffer_bytes`), other bindings of a stage's textures. `d` is the very
/// record of that draw: the back end knows it by its address. False, with
/// nothing recorded: the last draw was another, its frame has ended, or it
/// is none to repeat; the draw then comes the usual way.
#[cfg(feature = "gpu-mali")]
pub type RepeatDraw = fn(d: &crate::backend::GlesDraw, other: Other) -> bool;

/// What a repeated draw has of its own beside its indices or vertices and
/// its uniforms.
#[cfg(feature = "gpu-mali")]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Other {
    /// Where its arrays lie.
    pub arrays: bool,
    /// What the vertex and the fragment stage sample.
    pub textures: [bool; 2],
}

/// What the GL core asks a back end that can set an open frame aside at
/// `eglMakeCurrent` and submit it when something depends on it
/// (docs/notes/egl-open-frame-across-make-current.md). The PowerVR's;
/// every other back end answers [`OpenFrameHooks::NONE`], and the switch
/// submits the frame as before. See the functions of this module, one per
/// entry.
pub struct OpenFrameHooks {
    /// [`set_parking`].
    pub set_parking: fn(on: bool) -> bool,
    /// [`open_frame_target`].
    pub open_frame_target: fn() -> u64,
    /// [`park_frame`].
    pub park_frame: fn() -> bool,
    /// [`flush_recorded`].
    pub flush_recorded: fn() -> Option<i32>,
    /// [`kick_parked`].
    pub kick_parked: fn(kick: u32) -> bool,
    /// [`submit_parked`].
    pub submit_parked: fn(),
    /// [`last_kick`].
    pub last_kick: fn() -> Option<u32>,
}

impl OpenFrameHooks {
    /// A back end that keeps one open frame and never sets it aside.
    pub const NONE: OpenFrameHooks = OpenFrameHooks {
        set_parking: |_| false,
        open_frame_target: || 0,
        park_frame: || false,
        flush_recorded: || None,
        kick_parked: |_| false,
        submit_parked: || {},
        last_kick: || None,
    };
}

#[cfg(not(test))]
extern "Rust" {
    /// The build's answers. The back end's crate defines it (its hooks.rs),
    /// and a build links one back end: one definition in every link. This
    /// module reads it.
    static yakogl_gl_backend_hooks: BackendHooks;
}

/// The build's answers.
#[cfg(not(test))]
fn hooks() -> &'static BackendHooks {
    // SAFETY: an immutable static of this type, defined once in the link
    // (the back end's hooks.rs).
    unsafe { &yakogl_gl_backend_hooks }
}

/// This crate's own unit tests have no back end in their binary: the
/// answers are [`stand_in`]'s.
#[cfg(test)]
fn hooks() -> &'static BackendHooks {
    &stand_in::HOOKS
}

/// Does this build's backend sample GL_LUMINANCE, GL_ALPHA and
/// GL_LUMINANCE_ALPHA textures stored narrow
/// ([`crate::backend::GLES_TEXFMT_L8`] and the others)? The PowerVR and the
/// GC7000 do unless a `test-knobs` build has selected their RGBA8 arm
/// (`pvr_debug_set_narrow_la(0)`, `gc_debug_set_narrow_la(0)`, gl_test 132);
/// the V3D always, as the TMU's R8 and RG8 with a swizzle (Mesa's L8_UNORM,
/// A8_UNORM and L8A8_UNORM rows; the V3D's `texture::tmu_format`); the Mali
/// samples no narrow class (`mali::backend::SAMPLED_TEXFMTS`) and says no.
pub fn narrow_la_texels() -> bool {
    (hooks().narrow_la_texels)()
}

/// Will this build's backend sample the depth its jobs rendered for GL
/// object `id` (a depth texture's [`crate::backend::GlesDraw::depth_id`]
/// form, `w` x `h` at its level 0) from its own depth buffer at the next
/// draw, instead of the texels? Asked by the GL core right before a draw
/// that samples a depth texture whose rendered depth is newer than its
/// texels (`gl::texture::depth_for_draw`). True: the GL core does not
/// resolve the depth into the texels (no CPU detile of the buffer, and no
/// copy of the texels for the texture unit) and gives the draw's binding
/// [`GlesTextureBind::depth_id`] `id`; the texels stay stale until a CPU
/// read or write of them resolves them, as before. False: the GL core
/// resolves as before ([`crate::backend::depth_resolve`]).
///
/// The caller has submitted the kick that rendered the depth
/// ([`crate::backend::flush`]) so that the backend's record of what that job
/// stored is complete; the answer is a reading of that record, never a
/// submit or a wait of its own.
///
/// The V3D's answer (`v3d_depth_sampled`): yes when the buffer owned by
/// `id` holds stored depth of that size, single-sampled; on a V3D 7.1 build
/// the same of its table's kept image (`table71::depth_sampled`). The PowerVR's
/// (`pvr_depth_sampled`): yes when the buffer owned by `id` holds depth a
/// submitted kick stored, single-sampled, at that size; the TPU reads the
/// ISP's packed D24S8 as X8U24 (docs/notes/pvr-depth-sample.md). The
/// Mali's (`mali_depth_sampled`): yes when the attachment pair's linear
/// D24S8 buffer holds the depth a submitted frame stored, at that size, on
/// a row stride its texture unit reads; the draw's texture reads it as
/// Z24X8 UNORM, as panfrost samples a depth resource and as the Mali's own
/// depth preload reads the same buffer. The GC7000 answers no, always
/// (`gc_depth_sampled`, src/vivante/hooks.rs): its depth textures are owned
/// D24S8 storage the draw renders and samples in place, for which
/// `gl::texture::depth_for_draw` returns before it asks, and a depth
/// texture that is not owned is resolved into its texels.
///
/// Each back end answers only while it is initialised, which it is only
/// under its own table: the GL suite runs with a mock table on every GPU
/// build, and the answer there is no, so the host tests' mock tables
/// (`testutil`) keep the resolve. (The functions read their backend's state
/// alone, so a test binary on the mock table links without the C job
/// builders.)
pub fn samples_rendered_depth(id: u32, w: u32, h: u32) -> bool {
    (hooks().samples_rendered_depth)(id, w, h)
}

/// May the GL core leave a depth texture laid out with no pixels without its
/// R32F storage until something reads or writes its texels
/// (`gl::texture::ensure_storage`, docs/notes/v3d-depth-storage.md)? Only
/// where a draw samples rendered depth from the backend's own buffer
/// ([`samples_rendered_depth`]): the V3D and the PowerVR, while
/// initialised (`v3d_defers_depth_storage`, `pvr_defers_depth_storage`; not
/// the V3D 7.1, whose table does not defer it yet).
/// Everywhere else a draw samples the texels, resolved into them on the
/// CPU, and the storage is allocated at once as before.
pub fn defers_depth_storage() -> bool {
    (hooks().defers_depth_storage)()
}

/// The GL core is about to read or write the texels of the 2D texture `b`
/// describes on the CPU: a backend that left level 0 of a render target in
/// its own image writes it into the storage first. The V3D's lazy raster
/// store (`v3d_storage_current`, docs/notes/v3d-lazy-raster.md): its jobs
/// store a sampled render target's render image alone. The GC's lazy TILED
/// shadow (`vivante::storage`, W10; nothing makes one yet) is written back
/// by its resolve engine. Each does nothing unless it is initialised and
/// holds such an image (the mock tables of the host tests never initialise
/// one).
pub fn storage_current(b: &GlesTextureBind) {
    (hooks().storage_current)(b)
}

/// Does the backend multisample a 4x window surface now? EGL offers its 4x
/// config only while it does (`gl::egl`): a config that says EGL_SAMPLES 4
/// over a single-sampled draw tells every application that asks for 4x
/// something the draw does not do. The GC7000 and the V3D answer with their
/// MSAA switch (`vivante::backend::msaa_on`, `v3d::backend::msaa_on`: off
/// until the board has measured it; `gc_debug_set_msaa`,
/// `v3d_debug_set_msaa` turn it on for that measurement), the Mali yes but
/// on an arch-7 GPU, the PowerVR always yes.
pub fn window_msaa() -> bool {
    (hooks().window_msaa)()
}

/// Does the back end own the storage layout of a texture of this target
/// ([`GlesTexType`]), format (`GLES_TEXFMT_*`), level-0 size, layer count
/// (6 for a cube, the depth of a 3D texture, 1 for 2D) and level count?
/// `None`: the GL core lays the texture out as its linear chain, as it does
/// for every texture of a back end that answers nothing else (the V3D, the
/// PowerVR, the Mali; a mock table's build too, docs/notes/gc-tiled-storage.md). `Some`: the GL core
/// allocates `bytes` on `align`, takes each level's offset from the layout,
/// and moves the texture's texels only through [`write_texels`] and
/// [`read_texels`] ("owned", `gl::texture::owned_layout_of`).
///
/// Asked only with what an allocation fixes and never for compressed or
/// imported (EGLImage) storage, so the answer is the same for the
/// texture's life: the GL core asks again whenever it needs the layout
/// instead of keeping it (`GlTexture` has no room left, its size is part of
/// the C ABI). The answer lays out exactly `levels` levels.
pub fn owned_layout(type_: GlesTexType, texfmt: u8, w: u32, h: u32, layers: u32, levels: u8) -> Option<OwnedLayout> {
    (hooks().owned_layout)(type_, texfmt, w, h, layers, levels)
}

/// Write rectangle `r` of owned texture `b` (an [`owned_layout`] answered
/// for it; `b` names its storage, format, type, size, layers and levels)
/// from `src`, rows `src_pitch` bytes apart, texels already in the
/// storage's format (`b.format`): the back end places them in its layout
/// and makes them visible to the GPU (cache flush). The GL core has waited
/// for the kicks that read or render the texture (`settle_texture`). Never
/// called for a texture that is not owned.
///
/// True when every texel was written; an empty rectangle is. False when none
/// was (storage without a CPU view, a rectangle outside the image, a kind the
/// CPU cannot write): the storage is then as it was, and the GL command that
/// gave the texels raises GL_OUT_OF_MEMORY.
///
/// # Safety
/// `src` holds `r.h` rows of `r.w` texels `src_pitch` bytes apart; `r` lies
/// inside the level and layer.
pub unsafe fn write_texels(b: &GlesTextureBind, r: &TexelRect, src: *const u8, src_pitch: u32) -> bool {
    // SAFETY: the caller's contract is the entry's.
    unsafe { (hooks().write_texels)(b, r, src, src_pitch) }
}

/// Read rectangle `r` of owned texture `b` into `dst`, rows `dst_pitch`
/// bytes apart, in the storage's format (the back end invalidates what it
/// reads). The GL core has waited for the kicks that write the texture.
/// Never called for a texture that is not owned.
///
/// True when every texel was read; an empty rectangle is.
/// False when the texels could not be read (no memory for the back end's
/// temporary, GPU work that did not complete, a rectangle outside the
/// image): `dst` is then as it was, and the GL command that needed the
/// texels raises GL_OUT_OF_MEMORY instead of using it.
///
/// # Safety
/// `dst` holds `r.h` rows of `r.w` texels `dst_pitch` bytes apart; `r`
/// lies inside the level and layer.
pub unsafe fn read_texels(b: &GlesTextureBind, r: &TexelRect, dst: *mut u8, dst_pitch: u32) -> bool {
    // SAFETY: the caller's contract is the entry's.
    unsafe { (hooks().read_texels)(b, r, dst, dst_pitch) }
}

/// Turn the parking of open frames on or off in the back end. True: the
/// back end parks (the PowerVR). False: it cannot, and the GL core leaves
/// its own switch off.
pub fn set_parking(on: bool) -> bool {
    (hooks().open_frame.set_parking)(on)
}

/// The address of colour attachment 0 of the frame the back end is
/// recording, when that frame could be parked now (0: none). The GL core
/// parks only a frame whose address is the storage of a texture of the
/// outgoing context's share group.
pub fn open_frame_target() -> u64 {
    (hooks().open_frame.open_frame_target)()
}

/// Set the frame being recorded aside instead of submitting it. False,
/// with nothing changed: the back end cannot (its limits, the note's
/// list), and the caller submits as before.
pub fn park_frame() -> bool {
    (hooks().open_frame.park_frame)()
}

/// Submit the frame being recorded and leave a parked one alone: the
/// submit of `eglSwapBuffers`. With nothing parked this is the installed
/// table's flush.
pub fn flush_recorded() -> i32 {
    (hooks().open_frame.flush_recorded)().unwrap_or_else(crate::backend::flush)
}

/// Is `kick` a number the parked frame was recorded under? A stamp with
/// such a number is kept when another frame's draw would restamp the
/// object, and a draw that depends on what carries it has the parked frame
/// submitted first ([`submit_parked`]).
pub fn kick_parked(kick: u32) -> bool {
    kick != 0 && (hooks().open_frame.kick_parked)(kick)
}

/// Submit the parked frame, before the thing the GL core found to depend
/// on it. Nothing with nothing parked.
pub fn submit_parked() {
    (hooks().open_frame.submit_parked)()
}

/// The number of the kick the back end will submit next when nothing
/// submitted is skipped: one past the last kick submitted. On a back end
/// that never parks this is `backend::kick_id()`; with a frame parked,
/// `kick_id()` is past the number taken out for it.
pub fn next_kick() -> u32 {
    match (hooks().open_frame.last_kick)() {
        Some(last) => crate::kick_order::next(last),
        None => crate::backend::kick_id(),
    }
}

/// Does the back end need the smallest and the largest index of an indexed
/// draw whose indices it reads in place from an element buffer
/// ([`crate::backend::GlesDraw::index_bounds_valid`])? A job-manager
/// Mali (arch 7, `mali::backend::needs_index_bounds`) does: its vertex job
/// shades the vertices from the smallest index to the largest, as Mesa's
/// job-manager draw does from its per-buffer min/max cache
/// (`panfrost_get_index_buffer_bounded`). The GL core then finds them
/// through its own cache of them (`gl::index_bounds`), one CPU pass over a
/// draw's indices until a write to the buffer drops them. A back end that
/// answers no ([`no_index_bounds`]) pays nothing: no pass, no cache.
pub fn index_bounds() -> bool {
    (hooks().index_bounds)()
}

/// [`BackendHooks::index_bounds`] of a back end that reads an element
/// buffer in place without its bounds.
pub fn no_index_bounds() -> bool {
    false
}

/// Have the back end's resolve engine average pixels `r` (`x`, `y`, `w`, `h`)
/// of the multisampled colour image `src`, which holds its samples
/// (`GLES_TEXBIND_OWNED_MS`), straight into the same pixels of owned image
/// `dst`, its level `r.level` and layer `r.layer`: a colour
/// glBlitFramebuffer out of a multisampled renderbuffer without the
/// temporary and the CPU copy (`gl::blit`).
///
/// `Some(kick)`: the job is recorded in kick `kick`, after everything
/// recorded before and not yet submitted; it writes pixels `r` of the
/// destination and no other pixel of it. The GL core stamps the destination
/// as rendered by that kick, so that every CPU reader and writer waits for
/// it. `None`, with nothing recorded: the engine cannot do this blit without
/// writing more (its window is wider than `r`), or at all; the GL core then
/// averages into a temporary and copies, as before. The GC7000's answer is
/// `vivante::hooks::hook_resolve_direct`; every other back end keeps no
/// such image and answers `None` ([`no_resolve_direct`]).
///
/// The caller has made sure of what the back end cannot see: both images
/// hold the same GL format in the same byte order, neither is stored
/// upside down, and the GPU work the blit depends on is recorded.
pub fn resolve_direct(src: &GlesTextureBind, dst: &GlesTextureBind, r: &TexelRect) -> Option<u32> {
    (hooks().resolve_direct)(src, dst, r)
}

/// [`BackendHooks::resolve_direct`] of a back end whose resolve never writes
/// a blit's destination itself.
pub fn no_resolve_direct(_: &GlesTextureBind, _: &GlesTextureBind, _: &TexelRect) -> Option<u32> {
    None
}

/// How the back end records the last draw again without its being built
/// (`gl::draw`'s draw_repeat.rs), None when it cannot: a job-manager Mali
/// can (`mali::backend::repeat_draw`).
#[cfg(feature = "gpu-mali")]
pub fn repeat_draw() -> Option<RepeatDraw> {
    (hooks().repeat_draw)()
}

/// `GL_RENDERER` on the Mali, NUL-terminated: the string of the model the
/// backend found at `init` (`mali::backend::renderer`), one that names no
/// model before that.
#[cfg(feature = "gpu-mali")]
pub fn renderer() -> &'static [u8] {
    (hooks().renderer)()
}

/// A host test's rig starts (`testutil`): the back end's test knobs the GL
/// core's answers follow go back to their defaults (the narrow
/// luminance/alpha store of the PowerVR and the GC7000), so a test that
/// selected another arm does not leave it to the next.
#[cfg(feature = "host-test")]
pub fn rig_reset() {
    (hooks().rig_reset)()
}

/// [`BackendHooks::owned_layout`] of a back end that owns no texture's
/// layout: every texture is the GL core's linear chain.
pub fn owns_no_layout(_: GlesTexType, _: u8, _: u32, _: u32, _: u32, _: u8) -> Option<OwnedLayout> {
    None
}

/// [`BackendHooks::write_texels`] of a back end that owns no texture's
/// layout ([`owns_no_layout`]): never called; writes nothing and says so.
///
/// # Safety
/// None needed: it touches nothing.
pub unsafe fn no_texels_written(_: &GlesTextureBind, _: &TexelRect, _: *const u8, _: u32) -> bool {
    false
}

/// [`BackendHooks::read_texels`] of a back end that owns no texture's
/// layout ([`owns_no_layout`]): never called; reads nothing and says so.
///
/// # Safety
/// None needed: it touches nothing.
pub unsafe fn no_texels_read(_: &GlesTextureBind, _: &TexelRect, _: *mut u8, _: u32) -> bool {
    false
}

/// The answers in this crate's own unit tests, whose binary holds no back
/// end: what each GPU's back end answers under a mock table (it is not
/// initialised there: no rendered depth to sample, no deferred storage,
/// nothing to write back, no model found), with the two switches a test of
/// the GL core turns to see both of its arms. The tests beside each
/// definition of the table hold the real answers to the back ends' switches
/// (`backend::tests`).
#[cfg(test)]
pub(crate) mod stand_in {
    use super::BackendHooks;
    use core::sync::atomic::{AtomicBool, Ordering};

    /// The narrow luminance/alpha store: every GPU's default but the Mali's,
    /// which samples no narrow class.
    const NARROW_LA: bool = !cfg!(feature = "gpu-mali");
    /// The 4x window surface: the PowerVR and the Mali; the GC7000's and
    /// the V3D's switch is off by default.
    const WINDOW_MSAA: bool = !cfg!(any(feature = "gpu-vivante", feature = "gpu-v3d"));

    static NARROW_LA_NOW: AtomicBool = AtomicBool::new(NARROW_LA);
    static WINDOW_MSAA_NOW: AtomicBool = AtomicBool::new(WINDOW_MSAA);
    /// The index bounds: no back end asks under a mock table.
    static INDEX_BOUNDS_NOW: AtomicBool = AtomicBool::new(false);

    /// The back end's narrow luminance/alpha switch, as its test knob sets
    /// it (`pvr_debug_set_narrow_la`, `gc_debug_set_narrow_la`); the next
    /// rig puts the default back.
    #[cfg(all(feature = "test-knobs", any(feature = "gpu-powervr", feature = "gpu-vivante")))]
    pub(crate) fn set_narrow_la(on: bool) {
        NARROW_LA_NOW.store(on, Ordering::Relaxed);
    }

    /// The back end's MSAA switch (`gc_debug_set_msaa`,
    /// `v3d_debug_set_msaa`); the next rig puts the default back.
    #[cfg(any(feature = "gpu-v3d", all(feature = "gpu-vivante", feature = "test-knobs")))]
    pub(crate) fn set_window_msaa(on: bool) {
        WINDOW_MSAA_NOW.store(on, Ordering::Relaxed);
    }

    /// A back end that asks for an in-place indexed draw's index bounds
    /// (the Mali's arch-7 path); the next rig puts the default back.
    pub(crate) fn set_index_bounds(on: bool) {
        INDEX_BOUNDS_NOW.store(on, Ordering::Relaxed);
    }

    #[cfg(feature = "host-test")]
    fn rig_reset() {
        NARROW_LA_NOW.store(NARROW_LA, Ordering::Relaxed);
        WINDOW_MSAA_NOW.store(WINDOW_MSAA, Ordering::Relaxed);
        INDEX_BOUNDS_NOW.store(false, Ordering::Relaxed);
    }

    pub(super) static HOOKS: BackendHooks = BackendHooks {
        narrow_la_texels: || NARROW_LA_NOW.load(Ordering::Relaxed),
        samples_rendered_depth: |_, _, _| false,
        defers_depth_storage: || false,
        storage_current: |_| {},
        window_msaa: || WINDOW_MSAA_NOW.load(Ordering::Relaxed),
        owned_layout: super::owns_no_layout,
        write_texels: super::no_texels_written,
        read_texels: super::no_texels_read,
        open_frame: super::OpenFrameHooks::NONE,
        index_bounds: || INDEX_BOUNDS_NOW.load(Ordering::Relaxed),
        resolve_direct: super::no_resolve_direct,
        #[cfg(feature = "gpu-mali")]
        renderer: || b"Arm Mali (YakoGL)\0",
        #[cfg(feature = "gpu-mali")]
        repeat_draw: || None,
        #[cfg(feature = "host-test")]
        rig_reset,
    };
}
