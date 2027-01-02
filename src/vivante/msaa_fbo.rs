// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The samples of 4x surfaces in linear rows across jobs: one supertiled
//! scratch surface per live 4x colour target, kept in a [`MsaaStore`]
//! (docs/notes/es3-msaa-renderbuffers.md (b)5-7, (c3); src/core/msaa_hw/gc.rs).
//!
//! **Who uses it.** A 4x EGL pbuffer, and a 4x surface lent without EGL:
//! their colour is linear rows, so their samples live here, are resolved
//! into the rows where a job ends and are loaded back when lost. No
//! renderbuffer does (issue #24, docs/notes/gc-tiled-storage.md): a 4x
//! colour renderbuffer holds its samples in its own storage
//! (`ms_colour.rs`, gl/framebuffer.rs `rb_ms_colour_samples`) and is drawn
//! in place (`backend::ms_in_place`), with no slot, no reload, no padded
//! temporary and no resolve at a job's end; one the resolve engine cannot
//! average (a half-float format) is drawn single-sampled ([`unsupported`]).
//! The renderbuffer cases below (an identity and a generation, a
//! respecification, [`needs_pad`] for an owned level) remain for a caller
//! that hands such a target over; the GL core hands none.
//!
//! The window's 4x path is not this: it keeps the one `g().msaa` scratch of
//! `backend.rs` (`ensure_msaa`), behind the `gc_debug_msaa` knob as before.
//! This store serves the draws [`super::backend`] calls FBO draws and does
//! not draw in place: a draw with `samples > 1` that is not mirrored
//! (`flip_y` false: a surface stored y-up as a framebuffer object is, a 4x
//! pbuffer above all; never a top-down window), in a `msaa-fbo` build
//! ([`ON`]).
//!
//! **Keying.** A slot is keyed on the colour attachment's identity,
//! `GlesDraw::target_id` at generation `target_gen` (note (b)5): the GL core
//! bumps the generation when the renderbuffer is specified again, and
//! `attachment_gone` ([`gone`]) frees the slot when it is deleted or
//! respecified. An EGL surface has no GL object (`target_id` 0): its slot is
//! keyed on the id EGL names it by, `0x8000_0000 | page` of its colour buffer
//! ([`key_of`]), which eglDestroySurface hands to `attachment_gone` before
//! the buffer is freed. No renderbuffer or texture id has bit 31. Two small
//! surfaces can lie in one page (the OSAL aligns to 64 bytes) and so share that
//! id. Then [`slot`] also compares the address, and drops the samples of the
//! other surface; and [`gone`] may be told of one surface while the slot, and
//! the frame being recorded, are the other's: it submits that frame, which
//! resolves it, before it frees the slot. Either way the surface that lost its
//! slot keeps every pixel, and its next job starts from its resolved image (only
//! the samples of its edges are averaged). The slot also
//! records the target address (`Scratch::target`) for [`stored`],
//! [`touched`] and the [`released`] backstop. The store's size check (`SampleSize`: extent and bytes a
//! pixel) runs on every lookup, and the stored surface format is checked
//! here: a slot whose target was specified again with another extent or
//! format is freed and allocated afresh. A same-size respecification keeps
//! the address only after the GL core freed the old storage, and that free
//! reaches [`released`] first (`YakoglBackend::texture_released`, called
//! before the address can be handed out again, gl/context.rs
//! `release_storage_with`), which drops the slot: no stale sample survives.
//!
//! **Validity.** A slot is loadable (`Slot::needs_load`) once a job that drew
//! into it was submitted with its RS resolve ([`stored`]). Anything that
//! writes the target without its samples makes it not loadable
//! ([`touched`]): a single-sampled draw (a 4x FBO drawn 1x because
//! [`unsupported`] says so, or a 1x draw into the same address) and a CPU free of
//! the storage ([`released`]). The next job into a not-loadable slot starts
//! from the resolved image in every sample (`msaa_hw::gc::SampleLoad::
//! Broadcast`, the reload draw `backend.rs` builds), unless it begins with a
//! whole clear.
//!
//! **Memory.** Each slot's scratch is `msaa_hw::gc::scratch_bytes(w, h,
//! bpp)`, the padded supertiled surface, not the packed size the store asks
//! for (tests/msaa_hw_gc_api.rs, the handoff). Freed scratches go to
//! `osal::gpu_free`, which holds them until the kicks that may read them
//! have completed.

use crate::backend::{gles_surf_bytes_per_pixel, GlesDraw};
use crate::msaa_hw::gc as hw;
use crate::msaa_store::{MsaaStore, MSAA_SLOTS};
use crate::osal::{self, OsalGpuMem, OSAL_MEM_DATA};
use crate::util::Global;

/// 4x framebuffer objects and y-up surfaces are drawn with their samples
/// kept (in their own storage, or in this store: module doc): the `msaa-fbo`
/// feature (note (a): off until the back end's host test passes and the
/// board has run it). Without it no FBO is ever 4x here (`max_samples` 0).
pub const ON: bool = cfg!(feature = "msaa-fbo");

/// One slot's scratch: the allocation and the surface format it was made for.
pub struct Scratch {
    pub mem: OsalGpuMem,
    pub format: u8,
    /// The colour target's GPU address (for `stored`, `touched`, `released`).
    pub target: u64,
}

static STORE: Global<MsaaStore<Scratch>> = Global::new(MsaaStore::new());

fn store() -> &'static mut MsaaStore<Scratch> {
    // SAFETY: single-threaded by contract; every entry point below takes the
    // store once and lets go of it before it returns.
    unsafe { STORE.get() }
}

fn free(mut s: Scratch) {
    osal::gpu_free(&mut s.mem);
}

/// Why a 4x FBO draw that is not drawn in its own samples
/// (`backend::ms_in_place`) cannot keep its samples here, or `None` when it can:
/// one colour target (the 8-RT bank is drawn in place, never through the
/// scratch, `emit_pe_state`), a surface the RS resolves
/// ([`hw::rs_resolve_format_of_surface`]: RGBA8888, the sRGB bytes, RGB565)
/// and the reload draw has a form for ([`hw::reload_draw`]).
/// Such a draw is drawn single-sampled (open point 4 of note (e)): the
/// resolved colour is right, its edges are not antialiased. A draw with no
/// colour surface at all and an owned depth/stencil image is the exception:
/// it has no samples of colour to keep, so it needs no slot here and is
/// drawn 4x into its depth image in place (`backend::ms_depth_only`).
///
/// Any size is kept (gc-msaa-pad). A target whose size is not the RS's
/// alignment is resolved over the padded rectangle into a temporary
/// (`backend.rs` `emit_resolve`, [`hw::rs_resolve_extent`]), and the CPU
/// then copies its own `w` x `h` into the storage once the job is done. That
/// copy needs the storage's CPU view (`GlesDraw::target_cpu`), which every
/// surface in linear rows has; one without it is drawn single-sampled.
pub fn unsupported(gl: &GlesDraw, hw_targets: usize) -> Option<&'static str> {
    if gl.target_gpu == 0 {
        Some("no colour target")
    } else if hw_targets != 1 {
        Some("more than one colour target")
    } else if needs_pad(gl) && gl.target_cpu.is_null() {
        Some("a padded resolve with no CPU view of the storage")
    } else if hw::rs_resolve_format_of_surface(gl.target_format).is_none()
        || hw::reload_draw(gl.target_format).is_none()
    {
        Some("a colour format the resolve engine does not average")
    } else {
        None
    }
}

/// Does the resolve of `gl`'s target go through the padded temporary? True
/// when the target's size is not the RS's alignment ([`hw::rs_resolvable`]):
/// the RS window cannot be the target itself. Never for a level of an owned
/// layout (`backend::owned_target`): its 16x4 padding takes the padded
/// window, and the RS writes it there TILED (`backend::emit_resolve`).
pub fn needs_pad(gl: &GlesDraw) -> bool {
    !hw::rs_resolvable(gl.target_w, gl.target_h) && !super::backend::owned_target(gl)
}

/// The bit of an id that names an EGL surface by its colour buffer's page; no
/// renderbuffer's or texture's id has it.
const SURFACE_ID: u32 = 0x8000_0000;

/// The store's key of `gl`'s colour target: its GL object's id, or for an EGL
/// surface (`target_id` 0) the id gl/egl.rs `destroy_surface` passes to
/// `attachment_gone`. The store itself never keeps id 0.
fn key_of(gl: &GlesDraw) -> u64 {
    u64::from(match gl.target_id {
        0 => SURFACE_ID | (gl.target_gpu >> 12) as u32,
        id => id,
    })
}

/// The scratch of the 4x target of `gl`, made now when there is none, and
/// whether it holds the samples of the jobs before (`needs_load`). Keyed on
/// [`key_of`] at generation `target_gen` (module doc); a slot of another surface
/// format, or of another EGL surface in the same page, is freed first, one of
/// another extent or pixel size by the store itself. `None` when there is no
/// memory for it: the caller draws into a scratch of this job only
/// (`SampleLoad::Broadcast` with no slot).
pub(super) fn slot(gl: &GlesDraw, heap: u64) -> Option<(u64, bool)> {
    let st = store();
    let key = key_of(gl);
    /* an EGL surface's key is only its page: the address tells it from
     * another surface there, whose samples must not be loaded for this one */
    let other = |s: &Scratch| s.format != gl.target_format || (gl.target_id == 0 && s.target != gl.target_gpu);
    if st.get(key).is_some_and(|s| other(&s.handle)) {
        st.gone(key, free);
    }
    let (w, h, format) = (gl.target_w, gl.target_h, gl.target_format);
    let bpp = gles_surf_bytes_per_pixel(format);
    let size = hw::sample_size(w, h, bpp);
    let s = st.get_or_alloc(
        key,
        gl.target_gen,
        size,
        /* the padded supertiled surface, not the packed bytes asked for */
        |_packed| {
            let mut mem = OsalGpuMem::ZERO;
            (osal::gpu_alloc(heap, hw::scratch_bytes(w, h, bpp) as usize, OSAL_MEM_DATA, &mut mem) == 0)
                .then_some(Scratch { mem, format, target: gl.target_gpu })
        },
        free,
    )?;
    Some((s.handle.mem.gpu, s.needs_load()))
}

/// The id of the slot whose target is at `target_gpu`.
fn id_at(target_gpu: u64) -> Option<u64> {
    store().iter().find(|s| s.handle.target == target_gpu).map(|s| s.id)
}

/// The job that drew into the 4x target at `target_gpu` was submitted with
/// its RS resolve: its scratch holds every sample of everything drawn so far.
pub(super) fn stored(target_gpu: u64) {
    if let Some(s) = id_at(target_gpu).and_then(|id| store().get(id)) {
        s.mark_stored();
    }
}

/// A draw wrote the surface at `target_gpu` without its samples (drawn
/// single-sampled): the kept samples no longer match the resolved image.
pub(super) fn touched(target_gpu: u64) {
    if let Some(s) = id_at(target_gpu).and_then(|id| store().get(id)) {
        s.mark_cleared();
    }
}

/// The colour attachment `id` is gone (`YakoglBackend::attachment_gone`:
/// deleted or specified again, or a destroyed surface's `0x8000_0000 | page`):
/// its slot is freed.
///
/// A surface's id can name the slot of a live surface in the same page (module
/// doc), and the frame being recorded may be drawing into that slot's scratch.
/// So the frame is submitted first: its resolve puts what it drew into the
/// live surface, and the next draw there begins a job of its own with a
/// reload. Freed under the open frame, the slot would be made afresh by that
/// draw in the middle of the job, and the resolve would read the new scratch.
/// A GL object's id names that object alone, whose contents are undefined
/// from here on: nothing of it has to reach its storage.
pub(super) fn gone(id: u32) {
    if id & SURFACE_ID != 0 && store().get(u64::from(id)).is_some() {
        /* a submit that fails has lost the frame, and is counted */
        super::backend::submit_counted("submit before a surface's samples go");
    }
    store().gone(u64::from(id), free);
}

/// The GL core drops the storage `[base, base + bytes)`
/// (`YakoglBackend::texture_released`): the slot of a target in it is freed,
/// a backstop for `attachment_gone`.
pub(super) fn released(base: u64, bytes: u64) {
    let end = base.saturating_add(bytes);
    let mut gone = [0u64; MSAA_SLOTS];
    let mut n = 0;
    for s in store().iter() {
        if (base..end).contains(&s.handle.target) && n < gone.len() {
            gone[n] = s.id;
            n += 1;
        }
    }
    for id in &gone[..n] {
        store().gone(*id, free);
    }
}

/// Free every slot (`gc_shutdown`).
pub(super) fn release_all() {
    store().clear(free);
}

/// What the store keeps for the 4x target at `target_gpu`: its scratch's GPU
/// address and whether a job would draw on from its samples. A read-only
/// probe for the host tests (tests/es3_msaa_gc.rs).
pub fn kept(target_gpu: u64) -> Option<(u64, bool)> {
    let id = id_at(target_gpu)?;
    store().get(id).map(|s| (s.handle.mem.gpu, s.needs_load()))
}

/// The same probe by attachment identity: the slot of `target_id` and its
/// generation (the host tests).
pub fn kept_id(target_id: u32) -> Option<(u64, u32, bool)> {
    store().get(u64::from(target_id)).map(|s| (s.handle.mem.gpu, s.gen, s.needs_load()))
}

/// Slots in use (the host tests).
pub fn slots() -> usize {
    store().len()
}
