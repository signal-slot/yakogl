// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The buffer records of a share group, found by buffer slot (a name, or the
//! slot a far name borrows: gl/names.rs).
//!
//! Slots `1 .. MAX_BUFFERS - 1` are `GlObjects::buffers[slot]`, the table the
//! C view (`struct gl_objects`) has. The slots past it, up to
//! [`MAX_BUFFER_NAMES`], have records in heap chunks of the share group,
//! taken when a slot first needs one and kept until the group is reset (its
//! last holder goes, or the slot is taken by a new group). An application
//! with a few hundred buffers uses no more memory than before; a vector map
//! that keeps thousands of small buffers takes heap memory as its names need
//! it (docs/notes/buffer-storage.md).
//!
//! Every read or write of a buffer record goes through [`record`] or
//! [`live`] (and `GlContext::buffer` / `buffer_ref` / `buffer_record`, which
//! call them). A slot becomes a buffer through [`create`] and stops being one
//! through [`free`] or [`move_record`], so the bitmap of the heap slots in use
//! stays the mirror of their `GlBuffer::used`.

use super::context::{objects, GlBuffer, MAX_BUFFERS, MAX_SHARE_GROUPS};
use super::high_water::{self, Table};
use super::types::GLuint;
use crate::osal::OsalGpuMem;
use crate::util::{self, Global};
use core::ffi::c_void;

/// Buffer slots a share group can hold at once, slot 0 (never a buffer)
/// included: glGenBuffers answers GL_OUT_OF_MEMORY past them. The first
/// MAX_BUFFERS are `GlObjects::buffers`; the others cost nothing until a
/// name needs one (heap chunks of [`CHUNK`] records), so this bounds only
/// the chunk directory and the used bitmap of each group (about 4 KiB).
///
/// Mapbox Streets v12 holds 1252 buffers after its first load and 6457 after
/// four more camera positions (issue #29184); the count was still growing
/// with the tile cache. 16384 is the power of two that leaves more than
/// twice the measured peak, the margin `vao::MAX_VERTEX_ARRAYS` has over the
/// same session's vertex arrays (4096 for 1255).
pub const MAX_BUFFER_NAMES: usize = 16384;
/// Records per heap chunk: 64 x 104 bytes (6.5 KiB on a 64-bit target).
const CHUNK: usize = 64;
/// Slots past `GlObjects::buffers`.
const HEAP_NAMES: usize = MAX_BUFFER_NAMES - MAX_BUFFERS;
const CHUNKS: usize = HEAP_NAMES.div_ceil(CHUNK);
const USED_WORDS: usize = HEAP_NAMES.div_ceil(64);

/* A draw stamp (`draw::StampAt::Buffer`) and a far name (names.rs) keep a
 * buffer slot in a u16. */
const _: () = assert!(MAX_BUFFER_NAMES <= u16::MAX as usize + 1);
const _: () = assert!(MAX_BUFFERS < MAX_BUFFER_NAMES && MAX_BUFFER_NAMES.is_multiple_of(64));

/// The buffers of one share group past `GlObjects::buffers`: record `i`
/// (slot `MAX_BUFFERS + i`) is `chunks[i / CHUNK][i % CHUNK]`, and bit `i` of
/// `used` mirrors its `GlBuffer::used`, so glGenBuffers finds a free slot
/// and the group's teardown finds the live ones without reading every
/// record. A chunk is a `util::calloc` block (all-zero is a free record).
struct BufferHeap {
    chunks: [*mut GlBuffer; CHUNKS],
    used: [u64; USED_WORDS],
}

/// Per share group (index = `GlContext::group`), beside `GROUPS`, so that the
/// `#[repr(C)]` objects the C suite reads do not change.
static HEAPS: Global<[BufferHeap; MAX_SHARE_GROUPS]> = Global::zeroed();

fn heap(group: u8) -> &'static mut BufferHeap {
    // SAFETY: single-threaded by contract (util::Global); no caller keeps a
    // reference into HEAPS across a call to this module.
    unsafe { &mut HEAPS.get()[group as usize % MAX_SHARE_GROUPS] }
}

/// A record as memset(0) leaves it: a free slot.
pub const FREE: GlBuffer = GlBuffer {
    used: false,
    target: 0,
    usage: 0,
    mem: OsalGpuMem::ZERO,
    size: 0,
    last_use: 0,
    mapped: core::ptr::null_mut(),
    map_off: 0,
    map_len: 0,
    map_access: 0,
};

/// The record of slot `h` of share group `group`, used or free. `None` for
/// slot 0 (never a buffer), a slot past [`MAX_BUFFER_NAMES`], and a heap
/// slot whose chunk is not taken (no buffer was ever made there since the
/// group was reset).
pub fn record(group: u8, h: GLuint) -> Option<&'static mut GlBuffer> {
    let h = h as usize;
    if h == 0 {
        return None;
    }
    if h < MAX_BUFFERS {
        return objects(group).buffers.get_mut(h);
    }
    let i = h - MAX_BUFFERS;
    if i >= HEAP_NAMES {
        return None;
    }
    let chunk = heap(group).chunks[i / CHUNK];
    // SAFETY: a non-null chunk is a live block of CHUNK records that only
    // this module hands out, freed only by `reset_group`.
    (!chunk.is_null()).then(|| unsafe { &mut *chunk.add(i % CHUNK) })
}

/// The buffer in slot `h` of `group`: [`record`], if it is in use.
pub fn live(group: u8, h: GLuint) -> Option<&'static mut GlBuffer> {
    record(group, h).filter(|b| b.used)
}

/// Is slot `h` of `group` free with its record at hand (no chunk to take)?
/// The far names (names.rs) and the orphans (`buffer::move_orphan`) borrow
/// only such slots, so they never take heap memory of their own.
pub fn free_at_hand(group: u8, h: GLuint) -> bool {
    record(group, h).is_some_and(|b| !b.used)
}

fn set_heap_bit(group: u8, h: usize, on: bool) {
    if let Some(i) = h.checked_sub(MAX_BUFFERS).filter(|&i| i < HEAP_NAMES) {
        let w = &mut heap(group).used[i / 64];
        if on {
            *w |= 1 << (i % 64);
        } else {
            *w &= !(1 << (i % 64));
        }
    }
}

/// Make free slot `h` of `group` a new buffer (no storage, no target): its
/// record zeroed and marked used, the heap chunk taken first when it is the
/// first slot of one. `None` for slot 0, a slot past [`MAX_BUFFER_NAMES`],
/// or a chunk the heap refused; the caller raises GL_OUT_OF_MEMORY.
pub fn create(group: u8, h: GLuint) -> Option<&'static mut GlBuffer> {
    let s = h as usize;
    if s == 0 || s >= MAX_BUFFER_NAMES {
        return None;
    }
    if s >= MAX_BUFFERS {
        let chunk = &mut heap(group).chunks[(s - MAX_BUFFERS) / CHUNK];
        if chunk.is_null() {
            // SAFETY: a plain heap allocation; all-zero records are free ones.
            *chunk = unsafe { util::calloc(CHUNK, core::mem::size_of::<GlBuffer>()) } as *mut GlBuffer;
            if chunk.is_null() {
                return None;
            }
        }
    }
    let b = record(group, h)?;
    *b = FREE;
    b.used = true;
    set_heap_bit(group, s, true);
    high_water::took(Table::Buffers, group);
    Some(b)
}

/// Slot `h` of `group` is free again: its record as memset(0) leaves it.
/// The caller has given its storage back. The chunk stays for the next
/// buffer made there.
pub fn free(group: u8, h: GLuint) {
    if let Some(b) = record(group, h) {
        if b.used {
            high_water::gave(Table::Buffers, group);
        }
        *b = FREE;
        set_heap_bit(group, h as usize, false);
    }
}

/// Move the record of slot `from` into the free slot `to` (a slot
/// [`free_at_hand`] answered for); `from` is free afterwards.
pub fn move_record(group: u8, from: GLuint, to: GLuint) {
    let Some(moved) = record(group, from).map(|b| core::mem::replace(b, FREE)) else { return };
    set_heap_bit(group, from as usize, false);
    if let Some(b) = record(group, to) {
        *b = moved;
        set_heap_bit(group, to as usize, true);
    }
}

/// The lowest free slot of `group`, without taking it: a slot of
/// `GlObjects::buffers`, else the lowest heap slot whose bit is clear (its
/// chunk may still have to be taken: [`create`]). `None` when every slot
/// below [`MAX_BUFFER_NAMES`] is in use.
pub fn lowest_free(group: u8) -> Option<GLuint> {
    if let Some(h) = (1..MAX_BUFFERS).find(|&h| !objects(group).buffers[h].used) {
        return Some(h as GLuint);
    }
    let used = &heap(group).used;
    let i = used.iter().position(|w| *w != u64::MAX).map(|w| w * 64 + used[w].trailing_ones() as usize)?;
    (i < HEAP_NAMES).then_some((MAX_BUFFERS + i) as GLuint)
}

/// The highest slot of `group` that is [`free_at_hand`] and that `ok`
/// accepts, searched from the top down (out of glGenBuffers' way, which
/// takes the lowest free slot).
pub fn highest_free_at_hand(group: u8, ok: impl Fn(GLuint) -> bool) -> Option<GLuint> {
    (1..MAX_BUFFER_NAMES as GLuint).rev().find(|&s| free_at_hand(group, s) && ok(s))
}

/// The slots of `group` in use, lowest first: `GlObjects::buffers`, then the
/// heap slots. Each record is read as the iterator reaches it, so the
/// caller may change (or free) the record of the slot it was handed.
pub fn live_slots(group: u8) -> impl Iterator<Item = GLuint> {
    let table = (1..MAX_BUFFERS).filter(move |&h| objects(group).buffers[h].used).map(|h| h as GLuint);
    let used = heap(group).used;
    let heap_slots = (0..USED_WORDS).flat_map(move |w| {
        let mut bits = used[w];
        core::iter::from_fn(move || {
            (bits != 0).then(|| {
                let b = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                (MAX_BUFFERS + w * 64 + b) as GLuint
            })
        })
    });
    table.chain(heap_slots)
}

/// Heap chunks share group `group` holds.
pub fn heap_chunks(group: u8) -> usize {
    heap(group).chunks.iter().filter(|p| !p.is_null()).count()
}

/// Share group `group` starts with no heap buffers: the chunks a group that
/// had the slot before took go back to the heap. The caller has freed the
/// storage of every buffer in them (`group_release_with`), or the group
/// had none.
pub fn reset_group(group: u8) {
    let h = heap(group);
    for chunk in h.chunks.iter_mut().filter(|p| !p.is_null()) {
        // SAFETY: a block `create` took from util::calloc, freed once (the
        // pointer is cleared with it).
        unsafe { util::free(*chunk as *mut c_void) };
        *chunk = core::ptr::null_mut();
    }
    h.used = [0; USED_WORDS];
    high_water::emptied(Table::Buffers, group);
}
