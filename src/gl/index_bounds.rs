// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The smallest and the largest index of an indexed draw whose indices an
//! element buffer holds and the back end reads in place, for a back end
//! that needs them ([`crate::gl::hooks::index_bounds`]: the Mali's arch-7
//! path, whose vertex job shades the vertices from the smallest index to
//! the largest). Mesa 26.2.1's design (MIT):
//! `panfrost_get_index_buffer_bounded` (src/gallium/drivers/panfrost/
//! pan_helpers.c:110-146) looks the draw's (index size, start, count) up in
//! the buffer's min/max cache (`pan_minmax_cache`, src/panfrost/shared/
//! pan_minmax_cache.c), reads the indices on the CPU on a miss and adds
//! what it found; a write to the buffer drops every entry whose indices it
//! overlaps (`pan_minmax_cache_invalidate`, called by the transfer map and
//! unmap for writing, pan_resource.c:1794-1798 and :2418-2421).
//!
//! Here each buffer's cache is one [`Cache`], Mesa's: [`ENTRIES`] keys of
//! the index size, the count and the first index's byte offset (Mesa's
//! start in indices: an element buffer here may hold its first index at
//! any byte, `INDEX_ADDR_ALIGN`), replaced round-robin when full. The
//! caches of [`BUFFERS`] buffers are kept, by share group and name, the one
//! used longest ago given up for another buffer (Mesa keeps one a resource;
//! `GlBuffer` has no room left, its size is part of the C ABI). The writes
//! reach it from `buffer.rs`: every CPU write to a buffer's storage
//! ([`written`], from `note_write`: glBufferSubData, a write map,
//! glCopyBufferSubData, glReadPixels into a pack buffer, the transform
//! feedback capture), and a buffer's new storage, deletion or move
//! ([`forget`], from `release_retired` and `retired_moved`). Nothing is
//! kept, and no index read, for a back end that does not ask.

use super::types::GLuint;
use crate::util::{self, Global};

/// Entries of one buffer's cache (`PANFROST_MINMAX_SIZE`,
/// pan_minmax_cache.h:13).
pub const ENTRIES: usize = 64;
/// Buffers whose caches are kept at once.
pub const BUFFERS: usize = 32;

/// One buffer's cache (`struct pan_minmax_cache`): `keys[..size]` and
/// their `values` (min in the low word, max in the high one), `index` the
/// next to replace when full.
#[derive(Clone, Copy)]
struct Cache {
    group: u8,
    /// The buffer's name; 0 (never a buffer) marks a free slot.
    buffer: GLuint,
    /// When the cache was last looked in ([`Table::clock`]).
    used: u32,
    size: u32,
    index: u32,
    keys: [u64; ENTRIES],
    values: [u64; ENTRIES],
}

struct Table {
    caches: [Cache; BUFFERS],
    clock: u32,
}

/// The table, allocated at the first draw of a back end that asks
/// (null until then: the other back ends keep nothing).
static TABLE: Global<*mut Table> = Global::new(core::ptr::null_mut());

/// The CPU passes made over a draw's indices (the misses).
static PASSES: Global<u32> = Global::new(0);

/// `pan_calc_cache_key` (pan_minmax_cache.c:28-62): the count with the
/// index size's log2 in its top two bits, over the start; 0 (not cached)
/// for a count too large for that or a start past 32 bits.
fn key(size: u8, start: usize, count: u32) -> u64 {
    let log2 = match size {
        1 => 0u64,
        2 => 1,
        4 => 2,
        _ => return 0,
    };
    if count > 0x3fff_ffff || count == 0 || start > u32::MAX as usize {
        return 0;
    }
    (u64::from(count) | log2 << 30) << 32 | start as u64
}

impl Cache {
    /// `pan_minmax_cache_get`.
    fn get(&self, k: u64) -> Option<[u32; 2]> {
        let n = self.size as usize;
        self.keys[..n].iter().position(|&x| x == k).map(|i| [self.values[i] as u32, (self.values[i] >> 32) as u32])
    }

    /// `pan_minmax_cache_add`.
    fn add(&mut self, k: u64, b: [u32; 2]) {
        let i = if self.size as usize == ENTRIES {
            let i = self.index as usize;
            self.index = (self.index + 1) % ENTRIES as u32;
            i
        } else {
            self.size += 1;
            self.size as usize - 1
        };
        self.keys[i] = k;
        self.values[i] = u64::from(b[0]) | u64::from(b[1]) << 32;
    }

    /// `pan_minmax_cache_invalidate`, in bytes: every entry whose indices
    /// overlap `[lo, hi)` goes.
    fn invalidate(&mut self, lo: usize, hi: usize) {
        let mut kept = 0;
        for i in 0..self.size as usize {
            let k = self.keys[i];
            let log2 = (k >> 62) as u32;
            let bytes = (((k >> 32) & 0x3fff_ffff) << log2) as usize;
            let start = (k & 0xffff_ffff) as usize;
            if lo.max(start) < hi.min(start + bytes) {
                continue;
            }
            self.keys[kept] = k;
            self.values[kept] = self.values[i];
            kept += 1;
        }
        self.size = kept as u32;
        self.index = 0;
    }
}

/// The table, allocated now if it is not yet; `None` when the heap has no
/// room.
fn table() -> Option<&'static mut Table> {
    // SAFETY: the GL core's single-threaded contract.
    let t = unsafe { TABLE.get() };
    if t.is_null() {
        // SAFETY: a zeroed block of the table's size; every field of it is
        // valid when all-zero (free slots, empty caches).
        *t = unsafe { util::calloc(1, core::mem::size_of::<Table>()) } as *mut Table;
    }
    // SAFETY: null, or the live block made above, which nothing else
    // references while this call runs.
    unsafe { t.as_mut() }
}

/// The table if it was ever made.
fn made() -> Option<&'static mut Table> {
    // SAFETY: as [`table`]: null or the live block.
    unsafe { TABLE.get().as_mut() }
}

/// The smallest and the largest of the `count` indices of `size` bytes
/// (1, 2 or 4, native endian) at byte `start` of buffer `buffer` of share
/// group `group`: from the buffer's cache, else read from the bytes
/// `read` gives (the buffer's from `start` on, called on a miss only) and
/// kept (`panfrost_get_index_buffer_bounded`, pan_helpers.c:127-145).
/// `None` for an index size that is none of those, or when `read` gives
/// nothing or fewer bytes than the indices.
pub fn bounds<R: AsRef<[u8]>>(
    group: u8,
    buffer: GLuint,
    start: usize,
    size: u8,
    count: u32,
    read: impl FnOnce() -> Option<R>,
) -> Option<[u32; 2]> {
    if !matches!(size, 1 | 2 | 4) {
        return None;
    }
    let k = key(size, start, count);
    let mut slot = None;
    if let Some(t) = table() {
        t.clock = t.clock.wrapping_add(1);
        let clock = t.clock;
        let at = match t.caches.iter().position(|c| c.buffer == buffer && c.group == group && buffer != 0) {
            Some(i) => i,
            None => {
                /* a free slot, else the one used longest ago */
                let free = t.caches.iter().position(|c| c.buffer == 0);
                let i = free
                    .unwrap_or_else(|| (0..BUFFERS).max_by_key(|&i| clock.wrapping_sub(t.caches[i].used)).unwrap_or(0));
                let c = &mut t.caches[i];
                (c.group, c.buffer, c.size, c.index) = (group, buffer, 0, 0);
                i
            }
        };
        t.caches[at].used = clock;
        if k != 0 {
            if let Some(b) = t.caches[at].get(k) {
                return Some(b);
            }
        }
        slot = Some(at);
    }
    let bytes = read()?;
    let bytes = bytes.as_ref();
    let n = (count as usize).checked_mul(usize::from(size))?;
    if bytes.len() < n {
        return None;
    }
    // SAFETY: the GL core's single-threaded contract.
    unsafe { *PASSES.get() += 1 };
    let mut b = [u32::MAX, 0];
    for i in bytes[..n].chunks_exact(usize::from(size)) {
        let v = match *i {
            [a] => u32::from(a),
            [a, c] => u32::from(u16::from_ne_bytes([a, c])),
            [a, c, d, e] => u32::from_ne_bytes([a, c, d, e]),
            _ => 0,
        };
        b = [b[0].min(v), b[1].max(v)];
    }
    if let (Some(at), Some(t), true) = (slot, made(), k != 0) {
        t.caches[at].add(k, b);
    }
    Some(b)
}

/// Bytes `[lo, hi)` of buffer `buffer` of `group` were written: the
/// bounds of the indices there go (`pan_minmax_cache_invalidate`).
pub fn written(group: u8, buffer: GLuint, lo: usize, hi: usize) {
    if let Some(t) = made() {
        for c in t.caches.iter_mut().filter(|c| c.buffer == buffer && c.group == group && buffer != 0) {
            c.invalidate(lo, hi);
        }
    }
}

/// Buffer `buffer` of `group` (every buffer of it for `None`: the share
/// group's end) has new storage, is deleted or moved: its cache goes. When
/// a group ends and no buffer's cache is left, the table goes back to the
/// heap.
pub fn forget(group: u8, buffer: Option<GLuint>) {
    let Some(t) = made() else { return };
    for c in t.caches.iter_mut().filter(|c| c.buffer != 0 && c.group == group && buffer.is_none_or(|b| c.buffer == b)) {
        (c.buffer, c.size, c.index) = (0, 0, 0);
    }
    if buffer.is_none() && t.caches.iter().all(|c| c.buffer == 0) {
        free_table();
    }
}

/// Give the table back (null again).
fn free_table() {
    // SAFETY: the GL core's single-threaded contract; the block is this
    // module's own, and no reference to it outlives this call.
    unsafe {
        let t = TABLE.get();
        util::free(*t as *mut core::ffi::c_void);
        *t = core::ptr::null_mut();
    }
}

/// The CPU passes over a draw's indices so far (the cache's misses).
pub fn passes() -> u32 {
    // SAFETY: the GL core's single-threaded contract.
    unsafe { *PASSES.get() }
}

/// Unit tests: the table and the pass count back to nothing.
#[cfg(any(test, feature = "testutil"))]
pub(crate) fn reset_for_tests() {
    free_table();
    // SAFETY: tests are serialised.
    unsafe { *PASSES.get() = 0 };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u16s(v: &[u16]) -> std::vec::Vec<u8> {
        v.iter().flat_map(|x| x.to_ne_bytes()).collect()
    }

    /// Mesa's key: the count and the size's log2 above the start.
    #[test]
    fn the_key_is_mesas() {
        assert_eq!(key(2, 6, 3), (3 | 1 << 30) << 32 | 6);
        assert_eq!(key(1, 0, 1), 1 << 32);
        assert_eq!(key(4, 4, 2), (2 | 2 << 30) << 32 | 4);
        assert_eq!(key(2, 0, 0x4000_0000), 0, "too many to cache");
        assert_eq!(key(3, 0, 1), 0);
    }

    /// An entry goes when a write overlaps its indices, in bytes whatever
    /// the index size, and stays when the write is beside them.
    #[test]
    fn a_write_drops_the_entries_it_overlaps() {
        // SAFETY: a zeroed Cache is an empty one.
        let mut c: Cache = unsafe { core::mem::zeroed() };
        c.add(key(2, 4, 3), [1, 2]); /* bytes 4..10 */
        c.add(key(1, 10, 2), [3, 4]); /* bytes 10..12 */
        c.invalidate(0, 4);
        assert_eq!((c.get(key(2, 4, 3)), c.get(key(1, 10, 2))), (Some([1, 2]), Some([3, 4])));
        c.invalidate(9, 10);
        assert_eq!((c.get(key(2, 4, 3)), c.get(key(1, 10, 2))), (None, Some([3, 4])));
        c.invalidate(11, 100);
        assert_eq!(c.get(key(1, 10, 2)), None);
        assert_eq!(c.size, 0);
    }

    /// A full cache replaces its entries round-robin, from the first.
    #[test]
    fn a_full_cache_replaces_round_robin() {
        // SAFETY: a zeroed Cache is an empty one.
        let mut c: Cache = unsafe { core::mem::zeroed() };
        for i in 0..ENTRIES {
            c.add(key(2, 2 * i, 1), [i as u32, i as u32]);
        }
        c.add(key(2, 1000, 1), [7, 7]);
        assert_eq!(c.get(key(2, 0, 1)), None);
        assert_eq!(c.get(key(2, 2, 1)), Some([1, 1]));
        assert_eq!(c.get(key(2, 1000, 1)), Some([7, 7]));
    }

    /// The whole path: a miss reads the indices, the same draw again is a
    /// hit, a write over them or a forgotten buffer reads them again, and
    /// the caches of two buffers (or of one name in two groups) are apart.
    #[test]
    fn bounds_read_once_until_written() {
        /* the guard of the library's globals; its rig starts from no table */
        let _gl = crate::testutil::TestGl::new(8, 8);
        let b = u16s(&[9, 5, 7, 5, 6, 8]);
        assert_eq!(bounds(0, 3, 2, 2, 3, || Some(&b[2..])), Some([5, 7]));
        assert_eq!(passes(), 1);
        assert_eq!(bounds(0, 3, 2, 2, 3, || Some(&b[2..])), Some([5, 7]));
        assert_eq!(passes(), 1, "a hit");
        let unread = || -> Option<&[u8]> { panic!("a hit reads no index") };
        assert_eq!(bounds(0, 3, 2, 2, 3, unread), Some([5, 7]));
        assert_eq!(bounds(0, 3, 0, 2, 6, || Some(&b)), Some([5, 9]), "another range of the same buffer");
        assert_eq!(bounds(1, 3, 2, 2, 3, || Some(&b[2..])), Some([5, 7]));
        assert_eq!(passes(), 3, "another group's buffer 3 has its own cache");
        written(0, 3, 12, 20);
        assert_eq!(bounds(0, 3, 2, 2, 3, || Some(&b[2..])), Some([5, 7]));
        assert_eq!(passes(), 3, "a write past the indices keeps them");
        let b2 = u16s(&[9, 1, 7, 5, 6, 8]);
        written(0, 3, 2, 4);
        assert_eq!(bounds(0, 3, 2, 2, 3, || Some(&b2[2..])), Some([1, 7]));
        assert_eq!(passes(), 4);
        forget(0, Some(3));
        assert_eq!(bounds(0, 3, 2, 2, 3, || Some(&b2[2..])), Some([1, 7]));
        assert_eq!(passes(), 5);
        assert_eq!(bounds(1, 3, 2, 2, 3, || Some(&b[2..])), Some([5, 7]), "group 1 kept its own");
        assert_eq!(passes(), 5);
        forget(1, None);
        assert!(made().is_some(), "group 0's cache keeps the table");
        assert_eq!(bounds(1, 3, 2, 2, 3, || Some(&b[2..])), Some([5, 7]));
        assert_eq!(passes(), 6);
        forget(0, None);
        forget(1, None);
        assert!(made().is_none(), "no cache left: the table goes back");
        assert_eq!(bounds(0, 3, 0, 2, 7, || Some(&b)), None, "fewer bytes than indices");
        reset_for_tests();
    }

    /// More buffers than the table keeps: the one used longest ago gives
    /// its cache up, and is read again when it comes back.
    #[test]
    fn the_buffer_used_longest_ago_gives_its_cache_up() {
        /* the guard of the library's globals; its rig starts from no table */
        let _gl = crate::testutil::TestGl::new(8, 8);
        let b = [1u8, 2, 3];
        for h in 1..=BUFFERS as GLuint {
            assert_eq!(bounds(0, h, 0, 1, 3, || Some(&b)), Some([1, 3]));
        }
        assert_eq!(bounds(0, 1, 0, 1, 3, || Some(&b)), Some([1, 3]));
        assert_eq!(passes(), BUFFERS as u32, "buffer 1 still cached");
        assert_eq!(bounds(0, 1000, 0, 1, 3, || Some(&b)), Some([1, 3]), "takes buffer 2's slot");
        assert_eq!(bounds(0, 1, 0, 1, 3, || Some(&b)), Some([1, 3]));
        assert_eq!(passes(), BUFFERS as u32 + 1);
        assert_eq!(bounds(0, 2, 0, 1, 3, || Some(&b)), Some([1, 3]));
        assert_eq!(passes(), BUFFERS as u32 + 2, "buffer 2 read again");
        reset_for_tests();
    }
}
