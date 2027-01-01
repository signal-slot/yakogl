// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Index reuse for a non-indexed triangle list that repeats vertices
//! (feature `pvr-vertex-reuse`, off by default; fix 2 of
//! docs/notes/pvr-terrain-heavy-kick.md).
//!
//! The back end draws glDrawArrays with a `u16` list `0..N-1`, so the
//! hardware runs the vertex shader for every vertex, also for one whose
//! bytes it has just seen. Here equal vertices get one index: the list names,
//! for every vertex, the first vertex of its piece with the same bytes over
//! all the arrays the draw fetches. Triangle order and corner order are
//! unchanged, and equal inputs give equal outputs, so the picture is the
//! same; the hardware's vertex reuse window can then skip a repeat.
//!
//! **Pieces.** A draw longer than one 16-bit list is drawn in pieces of
//! [`PIECE`] vertices whose streams start at the piece's first vertex
//! (`draw_chunked` in backend.rs). The list follows them: entry `i` is
//! relative to the first vertex of the piece `i` lies in, and a vertex is
//! matched only inside its piece.
//!
//! **Where the bytes come from.** The back end is given GPU addresses only,
//! so the GL buffer object that owns an array's storage is looked up in the
//! context's buffer table ([`crate::gl::buffer_table`]) and read through its
//! CPU mapping.
//!
//! **When a list is dropped.** A list stands for the bytes it was made
//! from. Every CPU write the GPU is to see ends in `osal::cache_flush` of its
//! range, and the observer set here ([`osal::set_write_hook`]) marks every
//! list whose source ranges the flush touches; the next draw drops it. A
//! buffer that was deleted, given other storage or taken by another object
//! no longer matches the record a list remembers and is dropped the same
//! way.
//!
//! **Bounds.** Draws under [`MIN_VERTICES`] or over [`MAX_VERTICES`]
//! vertices are left alone. A list is made only for a draw seen again with
//! no write between (so a buffer rewritten every frame never gets one), and
//! after each drop the number of unwritten draws asked for doubles, up to
//! 64. A list that saves less than a quarter of the vertices is not kept,
//! and that is remembered until the next write. [`SLOTS`] lists at most.
//!
//! **Draws left alone** (a repeated vertex could be told apart, or its bytes
//! cannot be compared): a vertex shader that reads `gl_VertexID`; transform
//! feedback active; an instanced draw or an array with a divisor; an array
//! staged per draw (client memory, a converted format); a buffer that is
//! mapped, has no CPU view, or is not found; modes other than triangles;
//! a count that is not a multiple of three; a draw with a second index
//! list; a piece that does not start on a [`PIECE`] boundary.
//!
//! Not covered: a write through a `GL_MAP_FLUSH_EXPLICIT_BIT` mapping that
//! the application never flushed. GL leaves such bytes undefined.

use core::ffi::c_void;

use crate::backend::{GlesAttrib, GlesDraw, GLES_ATTRIBF_FLOAT32, GLES_ATTRIBF_RAW, GLES_PRIM_TRIANGLES};
use crate::gl::buffer_table;
use crate::osal::{self, OsalGpuMem, OSAL_MEM_DATA};
use crate::shaderc::ShcShader;
use crate::util::{self, Global};

/// Vertices of one piece of a long sequential triangle list: the most a
/// 16-bit list addresses, which is whole triangles (`draw_chunked`).
pub const PIECE: u32 = 0xFFFF;
const _: () = assert!(PIECE.is_multiple_of(3));
/// Draws of fewer vertices are left alone: nothing to gain.
pub const MIN_VERTICES: u32 = 3 * 1024;
/// Draws of more vertices are left alone: the bound on a list's memory
/// (two bytes a vertex) and on the time to make one.
pub const MAX_VERTICES: u32 = 1 << 20;
/// Slots of the table [`build`] matches vertices in (a power of two, at
/// least twice [`PIECE`]).
pub const TABLE_SLOTS: usize = 1 << 17;
/// Lists kept at once.
pub const SLOTS: usize = 4;
const MAX_STREAMS: usize = 16;

/// One array of a draw as [`build`] reads it: vertex `v` is the `width`
/// bytes at `v * stride`.
#[derive(Clone, Copy)]
pub struct Stream<'a> {
    pub bytes: &'a [u8],
    pub stride: usize,
    pub width: usize,
}

/// A list is worth keeping when it saves at least a quarter of the
/// vertices.
pub fn worth_keeping(count: u32, distinct: u32) -> bool {
    u64::from(distinct) * 4 <= u64::from(count) * 3
}

fn vertex_hash(streams: &[Stream], v: usize) -> u32 {
    let mut h = 0x811c_9dc5u32;
    for s in streams {
        for &b in &s.bytes[v * s.stride..v * s.stride + s.width] {
            h = (h ^ u32::from(b)).wrapping_mul(0x0100_0193);
        }
    }
    h ^ (h >> 15)
}

fn vertex_eq(streams: &[Stream], a: usize, b: usize) -> bool {
    streams
        .iter()
        .all(|s| s.bytes[a * s.stride..a * s.stride + s.width] == s.bytes[b * s.stride..b * s.stride + s.width])
}

/// The index list of `out.len()` vertices: `out[i]` is the first vertex of
/// `i`'s piece whose bytes equal `i`'s in every stream, counted from the
/// piece's first vertex. `table` is scratch of [`TABLE_SLOTS`] entries.
/// Returns the distinct vertices (summed over the pieces), or None when a
/// stream is shorter than the vertices or `table` is too small.
pub fn build(streams: &[Stream], out: &mut [u16], table: &mut [u16]) -> Option<u32> {
    let count = out.len();
    if table.len() < TABLE_SLOTS || !table.len().is_power_of_two() {
        return None;
    }
    for s in streams {
        let need = match count {
            0 => 0,
            n => (n - 1).checked_mul(s.stride)?.checked_add(s.width)?,
        };
        if s.bytes.len() < need {
            return None;
        }
    }
    let mask = table.len() - 1;
    let mut distinct = 0u32;
    for (p, piece) in out.chunks_mut(PIECE as usize).enumerate() {
        let base = p * PIECE as usize;
        table.fill(0);
        for i in 0..piece.len() {
            let mut slot = vertex_hash(streams, base + i) as usize & mask;
            piece[i] = loop {
                match table[slot] {
                    0 => {
                        /* a piece has at most 0xFFFF vertices: i + 1 fits */
                        table[slot] = (i + 1) as u16;
                        distinct += 1;
                        break i as u16;
                    }
                    t if vertex_eq(streams, base + usize::from(t) - 1, base + i) => break t - 1,
                    _ => slot = (slot + 1) & mask,
                }
            };
        }
    }
    Some(distinct)
}

/// What the path has done since the back end started (or [`reset`]).
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Counters {
    /// Lists made (kept or not).
    pub builds: u32,
    /// Lists made and not kept: too few repeats.
    pub rejected: u32,
    /// Pieces drawn with a list.
    pub pieces: u32,
    /// Lists (or the memory of a refusal) dropped: the bytes were written,
    /// or a buffer was mapped, deleted, moved or taken by another object.
    pub dropped: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Src {
    gpu: u64,
    offset: u32,
    stride: u32,
    width: u32,
    /// The buffer's slot in the share group and its CPU view when found.
    slot: u32,
    cpu: usize,
}

const NO_SRC: Src = Src { gpu: 0, offset: 0, stride: 0, width: 0, slot: 0, cpu: 0 };

#[derive(Clone, Copy)]
struct Entry {
    used: bool,
    group: u8,
    n: u8,
    src: [Src; MAX_STREAMS],
    count: u32,
    list: OsalGpuMem,
    built: bool,
    refused: bool,
    /// A source range was flushed since the last draw.
    written: bool,
    /// Draws seen with no write between.
    quiet: u32,
    drops: u32,
    tick: u32,
}

const FREE: Entry = Entry {
    used: false,
    group: 0,
    n: 0,
    src: [NO_SRC; MAX_STREAMS],
    count: 0,
    list: OsalGpuMem::ZERO,
    built: false,
    refused: false,
    written: false,
    quiet: 0,
    drops: 0,
    tick: 0,
};

struct State {
    e: [Entry; SLOTS],
    tick: u32,
    hooked: bool,
    counters: Counters,
}

static STATE: Global<State> = Global::new(State {
    e: [FREE; SLOTS],
    tick: 0,
    hooked: false,
    counters: Counters { builds: 0, rejected: 0, pieces: 0, dropped: 0 },
});

/// The counters.
pub fn counters() -> Counters {
    // SAFETY: single-threaded by contract; no other reference is live.
    unsafe { STATE.get() }.counters
}

/// [`counters`] for C: the `glmark2-counters:` line's `reuse.*` words. Each
/// pointer may be null.
///
/// # Safety
/// Each non-null pointer must be writable as a `u32`.
#[no_mangle]
pub unsafe extern "C" fn pvr_vertex_reuse_counters(
    builds: *mut u32,
    rejected: *mut u32,
    pieces: *mut u32,
    dropped: *mut u32,
) {
    let c = counters();
    for (out, v) in [(builds, c.builds), (rejected, c.rejected), (pieces, c.pieces), (dropped, c.dropped)] {
        if !out.is_null() {
            // SAFETY: non-null, and writable by the caller's contract.
            unsafe { *out = v };
        }
    }
}

/// Forget every list and give its memory back (`free`: the back end's
/// deferred free), remove the observer and zero the counters. The back
/// end's shutdown.
pub(super) fn reset(free: fn(&mut OsalGpuMem)) {
    // SAFETY: single-threaded by contract; no other reference is live.
    let st = unsafe { STATE.get() };
    for e in st.e.iter_mut() {
        if e.used && !e.list.impl_.is_null() {
            free(&mut e.list);
        }
        *e = FREE;
    }
    if st.hooked {
        osal::set_write_hook(None);
        st.hooked = false;
    }
    st.counters = Counters::default();
}

/// [`osal::set_write_hook`]'s observer: a flush that touches a source range
/// marks its entry. Allocates and frees nothing (the draw does).
fn written(cpu: *const c_void, n: usize) {
    // SAFETY: single-threaded by contract; `list_for` takes the observer
    // away for the one flush it makes while it holds the state.
    let st = unsafe { STATE.get() };
    let (lo, hi) = (cpu as usize, (cpu as usize).saturating_add(n));
    for e in st.e.iter_mut().filter(|e| e.used && !e.written) {
        let span = (e.count as usize).saturating_sub(1);
        e.written = e.src[..e.n as usize].iter().any(|s| {
            let a = s.cpu + s.offset as usize;
            let b = a + span * s.stride as usize + s.width as usize;
            lo < b && a < hi
        });
    }
}

/// The arrays of `d` the list is made from, or None when the draw is one
/// the module leaves alone.
fn sources(d: &GlesDraw, vs: &ShcShader, first: u32, count: u32) -> Option<([Src; MAX_STREAMS], usize)> {
    let total = d.index_count;
    if d.prim != GLES_PRIM_TRIANGLES
        || !(MIN_VERTICES..=MAX_VERTICES).contains(&total)
        || !total.is_multiple_of(3)
        || !first.is_multiple_of(PIECE)
        || first >= total
        || count != PIECE.min(total - first)
        || d.index_count2 != 0
        || d.instance_count > 1
        || vs.vs_vertex_id_reg1 != 0
        || d.num_attribs as usize > MAX_STREAMS
        || crate::gl::tf::active_now()
    {
        return None;
    }
    let mut src = [NO_SRC; MAX_STREAMS];
    let mut n = 0;
    for a in &d.attribs[..d.num_attribs as usize] {
        let a: &GlesAttrib = a;
        if a.per_instance != 0 || a.divisor != 0 {
            return None;
        }
        if a.stride == 0 {
            continue; /* one value for every vertex */
        }
        if !a.cpu.is_null()
            || a.cpu_bytes != 0
            || a.buffer_gpu == 0
            || a.buffer_bytes == 0
            || (a.format != GLES_ATTRIBF_FLOAT32 && a.format != GLES_ATTRIBF_RAW)
            || a.components == 0
            || a.components > 4
        {
            return None;
        }
        src[n] = Src {
            gpu: a.buffer_gpu,
            offset: a.offset,
            stride: a.stride,
            width: u32::from(a.components) * 4,
            slot: 0,
            cpu: 0,
        };
        n += 1;
    }
    (n != 0).then_some((src, n))
}

/// For the host tests: the arrays [`list_for`] would compare for vertices
/// `first..first + count` of the draw `d`, as (stride, width) pairs, or None
/// when the draw is one the module leaves alone. A draw the GL core never
/// hands the PowerVR back end (a second index list, a format its fetch does
/// not read in place) is tried this way.
#[cfg(feature = "host-test")]
pub fn arrays_compared(d: &GlesDraw, vs: &ShcShader, first: u32, count: u32) -> Option<Vec<(u32, u32)>> {
    sources(d, vs, first, count).map(|(src, n)| src[..n].iter().map(|s| (s.stride, s.width)).collect())
}

/// For the host tests: buffer `slot` of the current context's share group
/// is storage `gpu`, has a CPU view, is not mapped and holds `count`
/// elements of `width` bytes every `stride` from `offset` (what a list's
/// source must be, at first sight and at every later draw).
#[cfg(feature = "host-test")]
pub fn readable(slot: u32, gpu: u64, offset: u32, stride: u32, width: u32, count: u32) -> bool {
    let s = Src { gpu, offset, stride, width, slot, cpu: 0 };
    group().is_some_and(|g| holds(g, slot, &s, count).is_some())
}

/// The share group of the current context.
fn group() -> Option<u8> {
    // SAFETY: gl_ctx is null or points into the context pool; read only,
    // and the reference does not outlive this call.
    unsafe { crate::gl::context::gl_ctx.as_ref() }.map(|c| c.group)
}

/// Buffer `slot` of `group` still is the storage `s` names, readable and
/// not mapped, and holds `count` vertices of `s`.
fn holds(group: u8, slot: u32, s: &Src, count: u32) -> Option<usize> {
    let b = buffer_table::live(group, slot)?;
    let end = u64::from(s.offset) + u64::from(count - 1) * u64::from(s.stride) + u64::from(s.width);
    (b.mem.gpu == s.gpu && !b.mem.cpu.is_null() && b.mapped.is_null() && end <= b.mem.size as u64)
        .then_some(b.mem.cpu as usize)
}

/// Find the buffer of each source. False when one has none.
fn resolve(group: u8, src: &mut [Src], count: u32) -> bool {
    for h in buffer_table::live_slots(group) {
        for i in 0..src.len() {
            if src[i].cpu == 0 {
                if let Some(cpu) = holds(group, h, &src[i], count) {
                    (src[i].slot, src[i].cpu) = (h, cpu);
                }
            }
        }
    }
    src.iter().all(|s| s.cpu != 0)
}

fn make(e: &mut Entry, heap: u64, counters: &mut Counters) -> bool {
    let bytes = e.count as usize * 2;
    let mut list = OsalGpuMem::ZERO;
    if osal::gpu_alloc_now(heap, bytes, OSAL_MEM_DATA, &mut list) != 0 || list.cpu.is_null() {
        osal::gpu_free_now(&mut list);
        return false;
    }
    // SAFETY: util::malloc's block of TABLE_SLOTS u16, checked non-null,
    // freed below.
    let table = unsafe { util::malloc(TABLE_SLOTS * 2) } as *mut u16;
    if table.is_null() {
        osal::gpu_free_now(&mut list);
        return false;
    }
    let mut streams = [Stream { bytes: &[], stride: 0, width: 0 }; MAX_STREAMS];
    let n = e.n as usize;
    for (st, s) in streams.iter_mut().zip(&e.src[..n]) {
        let len = (e.count as usize - 1) * s.stride as usize + s.width as usize;
        // SAFETY: `holds` checked that these bytes lie inside the buffer's
        // live CPU mapping; nothing writes them during this call.
        let bytes = unsafe { core::slice::from_raw_parts((s.cpu + s.offset as usize) as *const u8, len) };
        *st = Stream { bytes, stride: s.stride as usize, width: s.width as usize };
    }
    // SAFETY: a fresh, CPU-mapped, allocator-aligned block of count * 2
    // bytes and the table above; nothing else references either.
    let (out, tab) = unsafe {
        (
            core::slice::from_raw_parts_mut(list.cpu as *mut u16, e.count as usize),
            core::slice::from_raw_parts_mut(table, TABLE_SLOTS),
        )
    };
    let distinct = build(&streams[..n], out, tab);
    // SAFETY: the block malloc'd above.
    unsafe { util::free(table as *mut c_void) };
    counters.builds += 1;
    match distinct {
        Some(k) if worth_keeping(e.count, k) => {
            /* the observer is off for this flush: the list is no entry's
             * source, and the caller holds the state */
            osal::set_write_hook(None);
            // SAFETY: the range just written, inside the live allocation.
            unsafe { osal::cache_flush(list.cpu, bytes) };
            osal::set_write_hook(Some(written));
            e.list = list;
            true
        }
        _ => {
            counters.rejected += 1;
            osal::gpu_free_now(&mut list);
            false
        }
    }
}

/// The GPU address of the index list for vertices `first..first + count` of
/// the sequential draw `d`, or None: the caller then draws with `0..N-1`.
/// `heap`: where a list is allocated; `free`: the back end's deferred free.
pub(super) fn list_for(
    d: &GlesDraw,
    vs: &ShcShader,
    first: u32,
    count: u32,
    heap: u64,
    free: fn(&mut OsalGpuMem),
) -> Option<u64> {
    let (mut src, n) = sources(d, vs, first, count)?;
    let group = group()?;
    let total = d.index_count;
    // SAFETY: single-threaded by contract; no other reference is live
    // (`make` takes the observer away for its flush).
    let st = unsafe { STATE.get() };
    let same = |e: &Entry| {
        e.used
            && e.group == group
            && e.count == total
            && e.n as usize == n
            && e.src[..n]
                .iter()
                .zip(&src[..n])
                .all(|(a, b)| (a.gpu, a.offset, a.stride, a.width) == (b.gpu, b.offset, b.stride, b.width))
    };
    st.tick = st.tick.wrapping_add(1);
    let Some(i) = st.e.iter().position(same) else {
        if first != 0 || !resolve(group, &mut src[..n], total) {
            return None;
        }
        /* first sight: remember it, in the slot unused longest */
        let i = match st.e.iter().position(|e| !e.used) {
            Some(i) => i,
            None => (0..SLOTS).max_by_key(|&k| st.tick.wrapping_sub(st.e[k].tick)).unwrap_or(0),
        };
        if st.e[i].used && !st.e[i].list.impl_.is_null() {
            free(&mut st.e[i].list);
        }
        st.e[i] = Entry { used: true, group, n: n as u8, src, count: total, tick: st.tick, ..FREE };
        if !st.hooked {
            osal::set_write_hook(Some(written));
            st.hooked = true;
        }
        return None;
    };
    let e = &mut st.e[i];
    e.tick = st.tick;
    /* the buffers are still the ones the entry read */
    let valid = e.src[..n].iter().all(|s| holds(group, s.slot, s, total) == Some(s.cpu));
    if !valid || e.written {
        if e.built || e.refused {
            st.counters.dropped += 1;
            e.drops += 1;
        }
        if !e.list.impl_.is_null() {
            free(&mut e.list);
        }
        if valid {
            (e.built, e.refused, e.written, e.quiet, e.list) = (false, false, false, 0, OsalGpuMem::ZERO);
        } else {
            *e = FREE; /* found again, if it can be, by a later draw */
        }
        return None;
    }
    if first == 0 {
        e.quiet = e.quiet.saturating_add(1);
        if !e.built && !e.refused && e.quiet >= 1 << e.drops.min(6) {
            if make(e, heap, &mut st.counters) {
                e.built = true;
            } else {
                e.refused = true;
            }
        }
    }
    if !e.built {
        return None;
    }
    st.counters.pieces += 1;
    Some(e.list.gpu + u64::from(first) * 2)
}
