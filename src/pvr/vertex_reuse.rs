// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Index reuse for a non-indexed triangle list that repeats vertices
//! (feature `pvr-vertex-reuse`, not a default feature; the Kconfig option
//! that turns it on is on by default for the AM62P; fix 2 of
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
//! **Making a list.** The buffers' CPU mapping may be uncached (the AM62P's
//! carve-out is Normal non-cacheable, driver/src/pvr_fw_boot.c), where every
//! load is a memory access whatever its width. So the source is read once,
//! with aligned 64-bit loads, into a copy on the C heap that holds the
//! piece being matched, and vertices are hashed and compared in that copy
//! ([`step`]). The list is written with 64-bit stores.
//!
//! **A bounded step a draw.** A list is made over several draws of its
//! vertices: each draw reads at most [`STEP_BYTES`] source bytes and matches
//! at most [`STEP_VERTICES`] vertices, and is drawn with `0..N-1` until the
//! list is whole. One list is being made at a time; another draw's waits
//! its turn. A list being made is thrown away like a finished one when a
//! source is written or its buffer changes, and as soon as it can no longer
//! save a quarter of the vertices.
//!
//! **A draw that stops coming.** The module sees draws, not frames, so time
//! is counted in the draws (pieces) it is asked about, and every remembered
//! draw keeps the longest pause there has been between two of its own. The
//! draw whose list is being made has stopped when it has been away for more
//! than twice that pause and [`AWAY`] draws more; only then does a waiting
//! draw take the turn, and what was made of the first list is given back.
//! Draws that come several times a frame (a depth pass and a colour pass
//! of two meshes: A, A, B, B) therefore do not take the turn from each
//! other: while the first one keeps coming, at whatever place in the frame,
//! its pause stays inside the longest one seen. A draw whose pause grows
//! (a frame that gets longer) can lose its turn once; its longest pause is
//! then the new one.
//!
//! **Bounds.** Draws under [`MIN_VERTICES`] or over [`MAX_VERTICES`]
//! vertices are left alone. A list is started only for a draw seen again
//! with no write between (so a buffer rewritten every frame never gets
//! one), and after each drop the number of unwritten draws asked for
//! doubles, up to 64. A list that saves less than a quarter of the vertices
//! is not kept, and that is remembered until the next write, as is a list
//! there is no memory for: an array off a 4-byte boundary, or a piece whose
//! copy would be over [`COPY_MAX`] bytes. [`SLOTS`] lists at most.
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
/// (two bytes a vertex) and on the draws it takes to make one.
pub const MAX_VERTICES: u32 = 1 << 20;
/// Slots of the table [`build`] matches vertices in (a power of two, at
/// least twice [`PIECE`]).
pub const TABLE_SLOTS: usize = 1 << 17;
/// Lists kept at once.
pub const SLOTS: usize = 4;
const MAX_STREAMS: usize = 16;
/// Source bytes one [`step`] reads at most.
pub const STEP_BYTES: usize = 256 * 1024;
/// Vertices one [`step`] matches at most.
pub const STEP_VERTICES: usize = 16384;
/// The most bytes of one piece's copy: a draw whose piece is larger (a full
/// piece of more than 64 bytes a vertex) gets no list.
pub const COPY_MAX: usize = 4 << 20;
/// Draws (pieces) asked about, beyond twice its longest pause, before the
/// draw whose list is being made counts as gone ([`make`]).
pub const AWAY: u32 = 16;
/// Vertices loaded, matched and stored together inside a step.
const CHUNK: usize = 256;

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

/// What making lists has cost since the back end started (or [`reset`]).
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Work {
    /// Calls of [`step`] that did something.
    pub steps: u32,
    /// Loads from the source arrays (4 or 8 bytes each).
    pub loads: u64,
    /// Source bytes those loads read.
    pub bytes: u64,
    /// Stores into the list (2 or 8 bytes each).
    pub stores: u64,
}

/// How far a list is: the vertices done and the distinct ones among them
/// (summed over the pieces).
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Progress {
    pub done: usize,
    pub distinct: u32,
}

/// The bytes of the copy [`step`] needs for `count` vertices of `streams`:
/// one piece of every array.
pub fn copy_bytes(streams: &[Stream], count: usize) -> usize {
    count.min(PIECE as usize) * streams.iter().map(|s| s.width).sum::<usize>()
}

/// `dst.len()` bytes (a multiple of four) from the 4-aligned `src`, each
/// read once, eight at a time where they lie on an 8-byte boundary. Returns
/// the loads.
///
/// # Safety
/// `src` must be readable for `dst.len()` bytes and a multiple of four.
unsafe fn load(src: *const u8, dst: &mut [u8]) -> u64 {
    let (mut i, mut loads) = (0, 0);
    while i < dst.len() {
        // SAFETY: inside the caller's range; `src + i` is 4-aligned, and
        // 8-aligned where eight bytes are read. Volatile: one load of this
        // width each, not a library copy of unknown width.
        unsafe {
            let at = src.add(i);
            if (at as usize).is_multiple_of(8) && dst.len() - i >= 8 {
                dst[i..i + 8].copy_from_slice(&(at as *const u64).read_volatile().to_ne_bytes());
                i += 8;
            } else {
                dst[i..i + 4].copy_from_slice(&(at as *const u32).read_volatile().to_ne_bytes());
                i += 4;
            }
        }
        loads += 1;
    }
    loads
}

/// `src` to `dst`, four entries a store where they lie on an 8-byte
/// boundary. Returns the stores.
///
/// # Safety
/// `dst` must be writable for `src.len()` entries.
unsafe fn store(dst: *mut u16, src: &[u16]) -> u64 {
    let (mut i, mut stores) = (0, 0);
    while i < src.len() {
        // SAFETY: inside the caller's range; `dst + i` is 2-aligned, and
        // 8-aligned where four entries are written.
        unsafe {
            let at = dst.add(i);
            if (at as usize).is_multiple_of(8) && src.len() - i >= 4 {
                let mut w = [0u8; 8];
                for (b, x) in w.as_chunks_mut::<2>().0.iter_mut().zip(&src[i..i + 4]) {
                    *b = x.to_ne_bytes();
                }
                (at as *mut u64).write_volatile(u64::from_ne_bytes(w));
                i += 4;
            } else {
                at.write_volatile(src[i]);
                i += 1;
            }
        }
        stores += 1;
    }
    stores
}

/// The copy's arrays: array `k` is `room * width` bytes, one after the
/// other.
struct Planes<'a> {
    streams: &'a [Stream<'a>],
    room: usize,
}

impl Planes<'_> {
    /// Vertex `i` of the piece in each array of `copy`.
    fn vertex<'c>(&self, copy: &'c [u8], i: usize) -> impl Iterator<Item = &'c [u8]> + use<'c, '_> {
        let mut at = 0;
        self.streams.iter().map(move |s| {
            let v = &copy[at + i * s.width..at + (i + 1) * s.width];
            at += self.room * s.width;
            v
        })
    }

    fn hash(&self, copy: &[u8], i: usize) -> u32 {
        let mut h = 0x811c_9dc5u32;
        for v in self.vertex(copy, i) {
            for w in v.as_chunks::<4>().0 {
                let w = u32::from_ne_bytes(*w);
                h = (h.rotate_left(5) ^ w).wrapping_mul(0x9e37_79b1);
            }
        }
        h ^ (h >> 15)
    }

    fn eq(&self, copy: &[u8], a: usize, b: usize) -> bool {
        self.vertex(copy, a).eq(self.vertex(copy, b))
    }
}

/// One bounded step of the index list of `out.len()` vertices: `out[i]` is
/// the first vertex of `i`'s piece whose bytes equal `i`'s in every stream,
/// counted from the piece's first vertex. The step goes on from `p.done`
/// and stops after [`STEP_BYTES`] source bytes or [`STEP_VERTICES`]
/// vertices, whichever comes first, or at the list's end.
///
/// `table` ([`TABLE_SLOTS`] entries) and `copy` ([`copy_bytes`]) are the
/// list's scratch: the same two, untouched by others, at every step of one
/// list. The source is read through aligned loads only, `out` written
/// through aligned stores only, and both are counted in `work`.
///
/// Returns whether the list is whole, or None when it cannot be made: a
/// stream is shorter than the vertices, is off a 4-byte boundary (address,
/// stride or width), or `table` or `copy` is too small.
pub fn step(
    streams: &[Stream],
    out: &mut [u16],
    table: &mut [u16],
    copy: &mut [u8],
    p: &mut Progress,
    work: &mut Work,
) -> Option<bool> {
    let count = out.len();
    if table.len() < TABLE_SLOTS || !table.len().is_power_of_two() || copy.len() < copy_bytes(streams, count) {
        return None;
    }
    for s in streams {
        let need = match count {
            0 => 0,
            n => (n - 1).checked_mul(s.stride)?.checked_add(s.width)?,
        };
        let aligned = [s.bytes.as_ptr() as usize, s.stride, s.width].iter().all(|x| x.is_multiple_of(4));
        if s.bytes.len() < need || !aligned || s.width == 0 {
            return None;
        }
    }
    let vsize: usize = streams.iter().map(|s| s.width).sum();
    if vsize == 0 || p.done >= count {
        return Some(true);
    }
    let planes = Planes { streams, room: count.min(PIECE as usize) };
    let mask = table.len() - 1;
    let end = count.min(p.done + STEP_VERTICES.min(STEP_BYTES / vsize).max(1));
    work.steps += 1;
    while p.done < end {
        let i0 = p.done % PIECE as usize;
        let base = p.done - i0;
        if i0 == 0 {
            table.fill(0); /* a new piece */
        }
        let n = CHUNK.min(end - p.done).min(PIECE as usize - i0);
        /* the chunk's bytes, once, into the copy */
        let mut at = 0;
        for s in streams {
            let dst = &mut copy[at + i0 * s.width..at + (i0 + n) * s.width];
            // SAFETY: the stream holds vertices `p.done..p.done + n` and is
            // 4-aligned in address, stride and width (checked above).
            work.loads += unsafe {
                let src = s.bytes.as_ptr().add(p.done * s.stride);
                if s.stride == s.width {
                    load(src, dst)
                } else {
                    dst.chunks_exact_mut(s.width).enumerate().map(|(k, d)| load(src.add(k * s.stride), d)).sum()
                }
            };
            at += planes.room * s.width;
        }
        work.bytes += (n * vsize) as u64;
        /* matched in the copy */
        let mut idx = [0u16; CHUNK];
        for (k, x) in idx[..n].iter_mut().enumerate() {
            let i = i0 + k;
            let mut slot = planes.hash(copy, i) as usize & mask;
            *x = loop {
                match table[slot] {
                    0 => {
                        /* a piece has at most 0xFFFF vertices: i + 1 fits */
                        table[slot] = (i + 1) as u16;
                        p.distinct += 1;
                        break i as u16;
                    }
                    t if planes.eq(copy, usize::from(t) - 1, i) => break t - 1,
                    _ => slot = (slot + 1) & mask,
                }
            };
        }
        // SAFETY: entries `base + i0..base + i0 + n` of `out`.
        work.stores += unsafe { store(out.as_mut_ptr().add(base + i0), &idx[..n]) };
        p.done += n;
    }
    Some(p.done == count)
}

/// The whole index list of `out.len()` vertices, step after step ([`step`];
/// `table` and `copy` as there). Returns the distinct vertices (summed over
/// the pieces), or None when the list cannot be made.
pub fn build(streams: &[Stream], out: &mut [u16], table: &mut [u16], copy: &mut [u8]) -> Option<u32> {
    let (mut p, mut work) = (Progress::default(), Work::default());
    while !step(streams, out, table, copy, &mut p, &mut work)? {}
    Some(p.distinct)
}

/// What the path has done since the back end started (or [`reset`]).
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Counters {
    /// Lists made to their end (kept or not) or given up as soon as they
    /// could not be kept.
    pub builds: u32,
    /// Lists made and not kept: too few repeats.
    pub rejected: u32,
    /// Pieces drawn with a list.
    pub pieces: u32,
    /// Lists, finished or being made, (or the memory of a refusal)
    /// dropped: the bytes were written, or a buffer was mapped, deleted,
    /// moved or taken by another object.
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
    /// The state's `tick` at its last draw (any piece).
    tick: u32,
    /// The longest pause between two of its draws, in ticks, since it was
    /// remembered.
    pause: u32,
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
    pause: 0,
};

/// The one list being made: entry `owner`'s ([`SLOTS`]: none).
struct Job {
    owner: usize,
    list: OsalGpuMem,
    /// The C heap block of the table and, after it, the copy.
    scratch: *mut u8,
    copy: usize,
    p: Progress,
}

const NO_JOB: Job = Job {
    owner: SLOTS,
    list: OsalGpuMem::ZERO,
    scratch: core::ptr::null_mut(),
    copy: 0,
    p: Progress { done: 0, distinct: 0 },
};

impl Job {
    /// Give the memory back; `free` takes the list.
    fn end(&mut self, free: fn(&mut OsalGpuMem)) {
        if !self.list.impl_.is_null() {
            free(&mut self.list);
        }
        if !self.scratch.is_null() {
            // SAFETY: the block `start` malloc'd; no reference into it is live.
            unsafe { util::free(self.scratch as *mut c_void) };
        }
        *self = NO_JOB;
    }
}

struct State {
    e: [Entry; SLOTS],
    job: Job,
    tick: u32,
    hooked: bool,
    counters: Counters,
    work: Work,
}

static STATE: Global<State> = Global::new(State {
    e: [FREE; SLOTS],
    job: NO_JOB,
    tick: 0,
    hooked: false,
    counters: Counters { builds: 0, rejected: 0, pieces: 0, dropped: 0 },
    work: Work { steps: 0, loads: 0, bytes: 0, stores: 0 },
});

/// The counters.
pub fn counters() -> Counters {
    // SAFETY: single-threaded by contract; no other reference is live.
    unsafe { STATE.get() }.counters
}

/// What making the lists has read and written.
pub fn work() -> Work {
    // SAFETY: single-threaded by contract; no other reference is live.
    unsafe { STATE.get() }.work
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
    st.job.end(free);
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
    st.work = Work::default();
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

/// The memory of `e`'s list and its scratch, or None when there is none
/// (or the copy of a piece would be over [`COPY_MAX`]).
fn start(e: &Entry, owner: usize, heap: u64) -> Option<Job> {
    let vsize: usize = e.src[..e.n as usize].iter().map(|s| s.width as usize).sum();
    let copy = (e.count.min(PIECE) as usize).checked_mul(vsize).filter(|&b| b <= COPY_MAX)?;
    let mut list = OsalGpuMem::ZERO;
    if osal::gpu_alloc_now(heap, e.count as usize * 2, OSAL_MEM_DATA, &mut list) != 0 || list.cpu.is_null() {
        osal::gpu_free_now(&mut list);
        return None;
    }
    // SAFETY: util::malloc's block, checked non-null, freed by `Job::end`.
    let scratch = unsafe { util::malloc(TABLE_SLOTS * 2 + copy) } as *mut u8;
    if scratch.is_null() {
        osal::gpu_free_now(&mut list);
        return None;
    }
    Some(Job { owner, list, scratch, copy, p: Progress::default() })
}

/// One step of `e`'s list. Returns whether the list is whole, or None when
/// it cannot be made.
fn advance(e: &Entry, job: &mut Job, work: &mut Work) -> Option<bool> {
    let mut streams = [Stream { bytes: &[], stride: 0, width: 0 }; MAX_STREAMS];
    let n = e.n as usize;
    for (st, s) in streams.iter_mut().zip(&e.src[..n]) {
        let len = (e.count as usize - 1) * s.stride as usize + s.width as usize;
        // SAFETY: `holds` checked at this draw that these bytes lie inside
        // the buffer's live CPU mapping; nothing writes them during this
        // call.
        let bytes = unsafe { core::slice::from_raw_parts((s.cpu + s.offset as usize) as *const u8, len) };
        *st = Stream { bytes, stride: s.stride as usize, width: s.width as usize };
    }
    // SAFETY: the job's own blocks: a CPU-mapped, allocator-aligned list of
    // count * 2 bytes, and malloc's block of the table and the copy; nothing
    // else references either.
    let (out, table, copy) = unsafe {
        (
            core::slice::from_raw_parts_mut(job.list.cpu as *mut u16, e.count as usize),
            core::slice::from_raw_parts_mut(job.scratch as *mut u16, TABLE_SLOTS),
            core::slice::from_raw_parts_mut(job.scratch.add(TABLE_SLOTS * 2), job.copy),
        )
    };
    let from = job.p.done;
    let whole = step(&streams[..n], out, table, copy, &mut job.p, work)?;
    if job.p.done > from {
        /* the observer is off for this flush: the list is no entry's
         * source, and the caller holds the state */
        osal::set_write_hook(None);
        // SAFETY: the entries just written, inside the live allocation.
        unsafe { osal::cache_flush((job.list.cpu as *mut u16).add(from) as *mut c_void, (job.p.done - from) * 2) };
        osal::set_write_hook(Some(written));
    }
    Some(whole)
}

/// Entry `i` is due a list: start it, or take it one step on. At most one
/// [`step`] a call.
fn make(st: &mut State, i: usize, heap: u64) {
    let State { e: entries, job, counters, work, tick, .. } = st;
    if job.owner != i {
        if job.owner < SLOTS {
            /* another list is being made: wait, unless its draw has been
             * away for more than twice its longest pause and AWAY draws.
             * Draws repeated inside a frame cannot make that up: the pause
             * of a draw that still comes once a frame is a frame's. */
            let o = &entries[job.owner];
            if tick.wrapping_sub(o.tick) <= o.pause.saturating_mul(2).saturating_add(AWAY) {
                return;
            }
            entries[job.owner].quiet = 0;
            job.end(osal::gpu_free_now); /* no kick has seen it */
        }
        match start(&entries[i], i, heap) {
            Some(j) => *job = j,
            None => {
                entries[i].refused = true;
                return;
            }
        }
    }
    let e = &mut entries[i];
    let whole = advance(e, job, work);
    if whole.is_none() {
        e.refused = true; /* it cannot be made */
    } else if !worth_keeping(e.count, job.p.distinct) {
        /* the distinct vertices only grow: it can no longer be kept */
        counters.builds += 1;
        counters.rejected += 1;
        e.refused = true;
    } else if whole == Some(true) {
        counters.builds += 1;
        e.list = core::mem::replace(&mut job.list, OsalGpuMem::ZERO);
        e.built = true;
    } else {
        return; /* more at the next draw */
    }
    job.end(osal::gpu_free_now);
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
    // (`advance` takes the observer away for its flush).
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
        if st.job.owner == i {
            st.job.end(osal::gpu_free_now); /* no kick has seen it */
        }
        st.e[i] = Entry { used: true, group, n: n as u8, src, count: total, tick: st.tick, ..FREE };
        if !st.hooked {
            osal::set_write_hook(Some(written));
            st.hooked = true;
        }
        return None;
    };
    let making = st.job.owner == i;
    let e = &mut st.e[i];
    e.pause = e.pause.max(st.tick.wrapping_sub(e.tick));
    e.tick = st.tick;
    /* the buffers are still the ones the entry read */
    let valid = e.src[..n].iter().all(|s| holds(group, s.slot, s, total) == Some(s.cpu));
    if !valid || e.written {
        if making {
            st.job.end(osal::gpu_free_now); /* no kick has seen it */
        }
        if e.built || e.refused || making {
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
            make(st, i, heap);
        }
    }
    let e = &st.e[i];
    if !e.built {
        return None;
    }
    st.counters.pieces += 1;
    Some(e.list.gpu + u64::from(first) * 2)
}
