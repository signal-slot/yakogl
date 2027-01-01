// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A twiddled copy of a static mipmapped 2D texture, which the draw's
//! descriptor then points at (feature `pvr-twiddled-maps`, off by default;
//! fix 3 of docs/notes/pvr-terrain-heavy-kick.md).
//!
//! The back end samples a plain 2D texture where the GL core stores it: rows
//! `stride` texels apart, the levels one after another (the STRIDE image
//! word, `build_tex_desc_lod` in backend.rs). Mesa twiddles every sampled
//! image, so texels near each other on the screen are near each other in
//! memory. Here a texture that stands still gets a second copy in that
//! layout, and a draw that walks its chain is described from the copy: a
//! TEXTYPE_2D image word with the copy's address. The texels, the filter and
//! the levels the sampler walks are the same, so the picture is the same.
//! The GL core's storage stays the texture: every CPU read and write, every
//! render and every other descriptor still goes there.
//!
//! **Layout.** The one the TPU already reads for the native 2D array
//! (`gl::native_array`, one layer): level `l` at
//! [`native_array::level_texel_off`] texels, its texels in
//! [`twiddle_index`] order over the level's own extent
//! ([`native_array::level_twiddle_extent`]), the whole chain to 1x1, the
//! size rounded up to 4 KiB ([`native_array::layer_bytes`]).
//!
//! **Which textures** ([`source_ok`]): RGBA8 in R,G,B,A order, a plain 2D
//! texture in the GL core's own layout, both sides a power of two, at least
//! [`MIN_TEXELS`] texels, with a write stamp (`content_gen` not 0: not an
//! EGLImage's storage), never rendered into (`target_kick` 0), with a CPU
//! view, and attached to no framebuffer of the current context.
//!
//! **Which draws** ([`draw_ok`]): those that sample it with a mipmap filter
//! over its whole chain from level 0. Any other draw of the texture is
//! described from the storage, as before; the copy stays.
//!
//! **When a copy is made.** At the [`QUIET_BINDS`]th such binding in a row
//! that finds the same storage, size and write stamp. A texture written
//! between draws never gets one.
//!
//! **When a copy is dropped** (the next descriptor is the storage's again):
//! - the texels were written on the CPU -- glTexImage2D, glTexSubImage2D,
//!   glCopyTexImage2D, glCopyTexSubImage2D, a CPU-made chain: every such
//!   write moves `content_gen` (gl/texture.rs `stamp_texels`);
//! - its chain was made again on the GPU (`pvr_generate_mipmap`, which
//!   stamps nothing): [`chain_made`];
//! - it became an EGLImage (`content_gen` 0);
//! - it was rendered into (`target_kick` not 0) or is attached to a
//!   framebuffer of the current context ([`attached`]);
//! - its storage is released -- the texture deleted or specified again
//!   (`YakoglBackend::texture_released`): [`released`];
//! - another texture needed its slot ([`SLOTS`], the one unused longest).
//!
//! A dropped copy's memory goes back through the back end's deferred free:
//! a frame not yet submitted may still sample it.
//!
//! **Bounds.** [`SLOTS`] textures are watched at once, and the copies
//! together take at most [`MAX_TOTAL_BYTES`]. A copy there is no room or no
//! memory for is not made, the draw samples the storage, and the texture is
//! not tried again until its texels change or its slot is taken.
//!
//! Not seen from here: a framebuffer of another context that holds the
//! texture. A render through it moves `target_kick`, which drops the copy;
//! the attachment alone changes no texel.

use crate::backend::{GlesTextureBind, GLES_TEXFMT_RGBA8, GLES_TEXTYPE_2D};
use crate::gl::consts::GL_TEXTURE;
use crate::gl::native_array;
use crate::gl::texture::twiddle_index;
use crate::osal::{self, OsalGpuMem, OSAL_MEM_DATA};
use crate::util::Global;

/// Bytes per RGBA8 texel.
const BPP: u32 = 4;
/// Bindings in a row that find the same texels before a copy is made.
pub const QUIET_BINDS: u32 = 3;
/// Textures watched at once (with or without a copy).
pub const SLOTS: usize = 8;
/// The most the copies take together: 16 MiB, which is eleven 512x512
/// chains or two 1024x1024 ones. A 2048x2048 chain (22 MiB) never gets a
/// copy.
pub const MAX_TOTAL_BYTES: u32 = 16 << 20;
/// Textures of fewer texels are left alone: level 0 fits a 16 KiB cache.
pub const MIN_TEXELS: u32 = 4096;
/// The most levels a chain here has (the image word's four bits).
pub const MAX_LEVELS: usize = 15;

/// One level of the source as the GL core stores it: `off` bytes from
/// level 0, rows `pitch` texels apart.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct SrcLevel {
    pub off: u32,
    pub pitch: u32,
}

/// The levels of the chain of a `w` x `h` texture, to 1x1.
pub fn chain_levels(w: u32, h: u32) -> u32 {
    native_array::chain_levels(w, h)
}

/// The bytes of the copy of a `w` x `h` texture: its whole chain, 4 KiB
/// aligned.
pub fn copy_bytes(w: u32, h: u32) -> u32 {
    native_array::layer_bytes(w, h, BPP, false)
}

/// Where the copy of a `w` x `h` texture holds texel (`x`, `y`) of level
/// `l`, in bytes from its start.
pub fn texel_off(w: u32, h: u32, l: u32, x: u32, y: u32) -> u32 {
    let (lw, lh) = native_array::level_twiddle_extent(w, h, l);
    (native_array::level_texel_off(w, h, l) + twiddle_index(x, y, lw, lh)) * BPP
}

/// Fill `dst` (at least [`copy_bytes`]) with the twiddled chain of the `w`
/// x `h` RGBA8 texture whose levels `levels` describe inside `src`. False,
/// with `dst` as it was, when the sizes are not powers of two, the levels
/// are not the whole chain, or a slice is too short.
pub fn twiddle(src: &[u8], levels: &[SrcLevel], w: u32, h: u32, dst: &mut [u8]) -> bool {
    if !w.is_power_of_two() || !h.is_power_of_two() || levels.len() as u32 != chain_levels(w, h) {
        return false;
    }
    let bytes = copy_bytes(w, h) as usize;
    let side = |s: u32, l: usize| (s >> l).max(1);
    let fits = levels.iter().enumerate().all(|(l, lv)| {
        let (lw, lh) = (side(w, l) as u64, side(h, l) as u64);
        lv.pitch as u64 >= lw && lv.off as u64 + ((lh - 1) * lv.pitch as u64 + lw) * BPP as u64 <= src.len() as u64
    });
    if !fits || dst.len() < bytes {
        return false;
    }
    dst[..bytes].fill(0);
    for (l, lv) in levels.iter().enumerate() {
        let (lw, lh) = (side(w, l), side(h, l));
        for y in 0..lh {
            let row = (lv.off + y * lv.pitch * BPP) as usize;
            for x in 0..lw {
                let s = row + (x * BPP) as usize;
                let d = texel_off(w, h, l as u32, x, y) as usize;
                dst[d..d + BPP as usize].copy_from_slice(&src[s..s + BPP as usize]);
            }
        }
    }
    true
}

/// Is the texture of `t` one a copy is kept for, as far as the binding
/// says (the framebuffers are [`attached`]'s)?
pub fn source_ok(t: &GlesTextureBind) -> bool {
    t.format == GLES_TEXFMT_RGBA8
        && t.type_ == GLES_TEXTYPE_2D
        && t.layers <= 1
        && t.owned == 0
        && t.bgra == 0
        && t.depth_id == 0
        && t.content_gen != 0
        && t.target_kick == 0
        && !t.cpu.is_null()
        && t.width.is_power_of_two()
        && t.height.is_power_of_two()
        && t.stride_texels == t.width
        && u64::from(t.width) * u64::from(t.height) >= u64::from(MIN_TEXELS)
        && chain_levels(t.width, t.height) as usize <= MAX_LEVELS
        && copy_bytes(t.width, t.height) <= MAX_TOTAL_BYTES
}

/// Does the draw binding `t` walk the texture's whole chain from level 0?
pub fn draw_ok(t: &GlesTextureBind) -> bool {
    t.incomplete == 0
        && t.base_level == 0
        && t.mip_filter != 0
        && u32::from(t.mip_levels) == chain_levels(t.width, t.height)
}

/// What the module did since the back end started.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Counters {
    /// Copies made.
    pub copies: u32,
    /// Copies dropped (every reason).
    pub dropped: u32,
    /// Copies not made: no memory, or over [`MAX_TOTAL_BYTES`].
    pub refused: u32,
    /// Descriptors pointed at a copy.
    pub binds: u32,
    /// Bytes the copies hold now.
    pub bytes: u32,
}

#[derive(Clone, Copy)]
struct Entry {
    /// The source: the storage's address (0: a free slot), its size and
    /// its write stamp.
    gpu: u64,
    w: u32,
    h: u32,
    stamp: u32,
    /// The texture's slot in the context's table, where [`attached`] found
    /// it last.
    slot: u32,
    /// Bindings in a row that found the source as recorded.
    quiet: u32,
    /// The copy (`impl_` null: none).
    mem: OsalGpuMem,
    /// A copy was tried and not made; not tried again for these texels.
    refused: bool,
    tick: u32,
}

const FREE: Entry =
    Entry { gpu: 0, w: 0, h: 0, stamp: 0, slot: 0, quiet: 0, mem: OsalGpuMem::ZERO, refused: false, tick: 0 };

struct State {
    e: [Entry; SLOTS],
    tick: u32,
    counters: Counters,
}

static STATE: Global<State> = Global::new(State {
    e: [FREE; SLOTS],
    tick: 0,
    counters: Counters { copies: 0, dropped: 0, refused: 0, binds: 0, bytes: 0 },
});

/// The counters.
pub fn counters() -> Counters {
    // SAFETY: single-threaded by contract; no other reference is live.
    unsafe { STATE.get() }.counters
}

/// [`counters`] for C: the `glmark2-counters:` line's `twid.*` words. Each
/// pointer may be null.
///
/// # Safety
/// Each non-null pointer must be writable as a `u32`.
#[no_mangle]
pub unsafe extern "C" fn pvr_twiddled_copy_counters(
    copies: *mut u32,
    dropped: *mut u32,
    refused: *mut u32,
    binds: *mut u32,
    bytes: *mut u32,
) {
    let c = counters();
    for (out, v) in [(copies, c.copies), (dropped, c.dropped), (refused, c.refused), (binds, c.binds), (bytes, c.bytes)]
    {
        if !out.is_null() {
            // SAFETY: non-null, and writable by the caller's contract.
            unsafe { *out = v };
        }
    }
}

/// Give an entry's copy back, if it has one.
fn drop_copy(e: &mut Entry, counters: &mut Counters, free: fn(&mut OsalGpuMem)) {
    if !e.mem.impl_.is_null() {
        counters.dropped += 1;
        counters.bytes = counters.bytes.saturating_sub(e.mem.size as u32);
        free(&mut e.mem);
    }
    e.mem = OsalGpuMem::ZERO;
}

/// Forget every texture and give the copies back (`free`: the back end's
/// deferred free, or nothing when the memory is kept), and zero the
/// counters. The back end's shutdown.
pub(super) fn reset(free: fn(&mut OsalGpuMem)) {
    // SAFETY: single-threaded by contract; no other reference is live.
    let st = unsafe { STATE.get() };
    for e in st.e.iter_mut() {
        drop_copy(e, &mut st.counters, free);
        *e = FREE;
    }
    st.counters = Counters::default();
}

/// The levels of the texture at `gpu` were made again on the GPU
/// (`pvr_generate_mipmap`): its copy goes, and the count of quiet bindings
/// starts again.
pub(super) fn chain_made(gpu: u64, free: fn(&mut OsalGpuMem)) {
    // SAFETY: single-threaded by contract; no other reference is live.
    let st = unsafe { STATE.get() };
    for e in st.e.iter_mut().filter(|e| e.gpu == gpu && gpu != 0) {
        drop_copy(e, &mut st.counters, free);
        (e.quiet, e.refused) = (0, false);
    }
}

/// Texel storage `[gpu, gpu + bytes)` is about to be released
/// (`YakoglBackend::texture_released`): a copy of it goes, so that a later
/// texture at the address cannot find it.
pub(super) fn released(gpu: u64, bytes: u64, free: fn(&mut OsalGpuMem)) {
    // SAFETY: single-threaded by contract; no other reference is live.
    let st = unsafe { STATE.get() };
    let end = gpu.saturating_add(bytes.max(1));
    for e in st.e.iter_mut().filter(|e| e.gpu != 0 && (gpu..end).contains(&e.gpu)) {
        drop_copy(e, &mut st.counters, free);
        *e = FREE;
    }
}

/// Is the texture whose storage is at `gpu` attached to a framebuffer of
/// the current context? `slot`: where it was found last (tried first, and
/// updated). True as well when no context is current or none of its
/// textures has that storage: nothing then says it is not.
fn attached(gpu: u64, slot: &mut u32) -> bool {
    // SAFETY: gl_ctx is null or points into the context pool; read only,
    // and the reference does not outlive this call.
    let Some(c) = (unsafe { crate::gl::context::gl_ctx.as_ref() }) else { return true };
    let texs = &c.objs_ref().textures;
    let is = |i: usize| texs.get(i).is_some_and(|t| t.mem.gpu == gpu);
    let ti = if is(*slot as usize) {
        *slot as usize
    } else {
        let Some(i) = (0..texs.len()).find(|&i| is(i)) else { return true };
        *slot = i as u32;
        i
    };
    c.framebuffers.iter().filter(|fb| fb.used).any(|fb| {
        [&fb.color, &fb.depth, &fb.stencil]
            .into_iter()
            .chain(fb.color_n.iter())
            .any(|a| a.type_ == GL_TEXTURE && a.name as usize == ti)
    })
}

/// What [`lookup`] found for a binding.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Found {
    /// Describe the texture from its storage.
    Storage,
    /// Describe it from the copy at this address.
    Copy(u64),
    /// The texture stood still long enough: [`make`] its copy now.
    Make,
}

/// A draw binds `t`. `free`: the back end's deferred free, for a copy this
/// binding shows to be stale.
pub(super) fn lookup(t: &GlesTextureBind, free: fn(&mut OsalGpuMem)) -> Found {
    // SAFETY: single-threaded by contract; no other reference is live.
    let st = unsafe { STATE.get() };
    st.tick = st.tick.wrapping_add(1);
    let at = st.e.iter().position(|e| e.gpu == t.base_gpu && t.base_gpu != 0);
    let mut slot = at.map_or(0, |i| st.e[i].slot);
    if !source_ok(t) || attached(t.base_gpu, &mut slot) {
        if let Some(i) = at {
            drop_copy(&mut st.e[i], &mut st.counters, free);
            st.e[i] = FREE;
        }
        return Found::Storage;
    }
    let Some(i) = at else {
        if !draw_ok(t) {
            return Found::Storage;
        }
        /* first sight: a free slot, else the one unused longest */
        let i = match st.e.iter().position(|e| e.gpu == 0) {
            Some(i) => i,
            None => (0..SLOTS).max_by_key(|&k| st.tick.wrapping_sub(st.e[k].tick)).unwrap_or(0),
        };
        drop_copy(&mut st.e[i], &mut st.counters, free);
        st.e[i] = Entry {
            gpu: t.base_gpu,
            w: t.width,
            h: t.height,
            stamp: t.content_gen,
            slot,
            quiet: 1,
            tick: st.tick,
            ..FREE
        };
        return Found::Storage;
    };
    let e = &mut st.e[i];
    (e.tick, e.slot) = (st.tick, slot);
    if (e.w, e.h, e.stamp) != (t.width, t.height, t.content_gen) {
        /* other texels at the address: the count starts again */
        drop_copy(e, &mut st.counters, free);
        (e.w, e.h, e.stamp, e.quiet, e.refused) = (t.width, t.height, t.content_gen, 0, false);
    }
    if !draw_ok(t) {
        return Found::Storage;
    }
    e.quiet = e.quiet.saturating_add(1);
    if !e.mem.impl_.is_null() {
        st.counters.binds += 1;
        return Found::Copy(e.mem.gpu);
    }
    if e.refused || e.quiet < QUIET_BINDS {
        return Found::Storage;
    }
    Found::Make
}

/// Make the copy [`lookup`] asked for (`Found::Make`, for this `t`) from
/// the storage's CPU view, whose levels `levels` describe and whose GPU
/// writers the caller has waited for. `heap`: where it is allocated. The
/// copy's address, or None: no room under [`MAX_TOTAL_BYTES`] or no memory,
/// and the draw samples the storage.
pub(super) fn make(t: &GlesTextureBind, levels: &[SrcLevel], heap: u64) -> Option<u64> {
    // SAFETY: single-threaded by contract; no other reference is live.
    let st = unsafe { STATE.get() };
    let e = st.e.iter_mut().find(|e| e.gpu == t.base_gpu && t.base_gpu != 0 && e.mem.impl_.is_null())?;
    let bytes = copy_bytes(t.width, t.height);
    let last = levels.last()?;
    let n = levels.len() as u32 - 1;
    let (lw, lh) = ((t.width >> n).max(1), (t.height >> n).max(1));
    let src_bytes = last.off as usize + (((lh - 1) * last.pitch + lw) * BPP) as usize;
    let mut mem = OsalGpuMem::ZERO;
    let made = st.counters.bytes.saturating_add(bytes) <= MAX_TOTAL_BYTES
        && osal::gpu_alloc_now(heap, bytes as usize, OSAL_MEM_DATA, &mut mem) == 0
        && !mem.cpu.is_null()
        && {
            // SAFETY: the storage's CPU view holds the levels the strided
            // descriptor of this binding has the TPU walk (`levels`, to the
            // last texel of the last one), and nothing writes them during
            // this call; the copy is a fresh CPU-mapped block of `bytes`.
            unsafe {
                osal::cache_invd(t.cpu as *mut core::ffi::c_void, src_bytes);
                let src = core::slice::from_raw_parts(t.cpu as *const u8, src_bytes);
                let dst = core::slice::from_raw_parts_mut(mem.cpu as *mut u8, bytes as usize);
                let ok = twiddle(src, levels, t.width, t.height, dst);
                osal::cache_flush(mem.cpu, bytes as usize);
                ok
            }
        };
    if !made {
        if !mem.impl_.is_null() {
            osal::gpu_free_now(&mut mem);
        }
        e.refused = true;
        st.counters.refused += 1;
        return None;
    }
    e.mem = mem;
    st.counters.copies += 1;
    st.counters.binds += 1;
    st.counters.bytes += mem.size.min(u32::MAX as usize) as u32;
    Some(mem.gpu)
}
