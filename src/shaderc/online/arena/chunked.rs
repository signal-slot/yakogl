// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! [`ChunkVec`]: a vector in an [`Arena`] that grows by one more chunk, so
//! that no entry moves once the first chunk is full.
//!
//! An [`AVec`] that outgrows its buffer takes one of twice the size and
//! leaves the old one to the arena's free blocks. For a table that grows
//! all through a long step while other things are allocated after it, the
//! buffers it left are a large part of what the arena holds when the step
//! ends: nothing as large as they are is asked for again. On dEQP-GLES2
//! `uniform_api.random.3` the shader NIR translation's def and source
//! tables end just past 16,384 entries, and more than a megabyte of what
//! the arena held then lay in such blocks (tests/mali_snir_arena_chunk.rs).
//!
//! A `ChunkVec` holds its entries in chunks of `1 << SHIFT`:
//!
//! - The first chunk is an `AVec`'s buffer in all but name. It starts at 8
//!   entries and doubles, in place when it is the arena's latest
//!   allocation and by moving otherwise, until it holds a whole chunk. A
//!   vector that never has more entries than a chunk therefore takes from
//!   the arena exactly what an `AVec` takes, call for call: most shaders'
//!   tables.
//! - Every chunk after it is allocated whole when the one before is full,
//!   and nothing moves. Their addresses are in a directory, an `AVec` of
//!   pointers (8 bytes a chunk, so its own doublings leave next to
//!   nothing).
//! - Only the last chunk may hold less than a whole one: after
//!   [`ChunkVec::relocated`] cut it to its entries and some room, or after
//!   a [`ChunkVec::reserve`] that asked for less. When it fills it grows
//!   to a whole chunk, moving at most that chunk's entries.
//!
//! An index below the length and the first chunk's size (`head`, kept beside
//! the length) is read from the first chunk directly, with the one compare a
//! slice's index takes. Past it an index is the chunk's number and the place
//! in it, `i >> SHIFT` and `i & MASK`, with the length's check and one more
//! load.

use super::{AVec, Arena, ArenaError, Kept};
use core::marker::PhantomData;
use core::mem::size_of;
use core::slice;

/// A growable vector in an [`Arena`] whose entries lie in chunks of
/// `1 << SHIFT` and do not move when it grows past the first chunk; see
/// the module's text. `SHIFT` is at least 3.
pub struct ChunkVec<'a, T: Copy, const SHIFT: u32> {
    /// The first chunk; dangling while `last_cap` is 0.
    first: *mut T,
    /// The chunks after the first.
    rest: AVec<'a, *mut T>,
    len: usize,
    /// How many of the entries lie in the first chunk, `len.min(CHUNK)`:
    /// the one bound an index into it needs. [`ChunkVec::set_len`] writes
    /// it with `len`, and nothing else writes either.
    head: usize,
    /// How many entries the last chunk has room for, a whole chunk's for
    /// every other; 0 when no chunk is allocated.
    last_cap: usize,
    _m: PhantomData<&'a mut [T]>,
}

impl<'a, T: Copy, const SHIFT: u32> ChunkVec<'a, T, SHIFT> {
    /// The entries of a whole chunk.
    pub const CHUNK: usize = {
        assert!(SHIFT >= 3 && SHIFT < usize::BITS && size_of::<T>() > 0);
        1 << SHIFT
    };

    /// An empty vector that has not allocated yet.
    pub fn new() -> Self {
        ChunkVec {
            first: core::ptr::NonNull::<T>::dangling().as_ptr(),
            rest: AVec::new(),
            len: 0,
            head: 0,
            last_cap: 0,
            _m: PhantomData,
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The length, and `head` with it. The entries below `len` are written.
    #[inline]
    fn set_len(&mut self, len: usize) {
        self.len = len;
        self.head = len.min(Self::CHUNK);
    }

    /// How many chunks are allocated.
    fn chunks_held(&self) -> usize {
        if self.last_cap == 0 {
            0
        } else {
            1 + self.rest.len()
        }
    }

    /// How many chunks hold the entries.
    fn chunks_used(&self) -> usize {
        self.len.div_ceil(Self::CHUNK)
    }

    /// How many entries the allocated chunks have room for.
    pub fn capacity(&self) -> usize {
        self.rest.len() * Self::CHUNK + self.last_cap
    }

    /// Chunk `c`'s address; `c` is below [`ChunkVec::chunks_held`].
    fn chunk(&self, c: usize) -> *mut T {
        if c == 0 {
            self.first
        } else {
            self.rest[c - 1]
        }
    }

    fn set_chunk(&mut self, c: usize, p: *mut T) {
        if c == 0 {
            self.first = p;
        } else {
            self.rest[c - 1] = p;
        }
    }

    /// How many entries chunk `c` has room for.
    fn chunk_cap(&self, c: usize) -> usize {
        if c + 1 == self.chunks_held() {
            self.last_cap
        } else {
            Self::CHUNK
        }
    }

    /// How many of the entries lie in chunk `c`.
    fn chunk_fill(&self, c: usize) -> usize {
        self.len.saturating_sub(c * Self::CHUNK).min(Self::CHUNK)
    }

    /// Where entry `i` lies; `i` is below the capacity.
    #[inline]
    fn slot(&self, i: usize) -> *mut T {
        let c = i >> SHIFT;
        let chunk = if c == 0 {
            self.first
        } else {
            // SAFETY: `i` is below the capacity, so chunk `c` is allocated
            // and the directory has its entry `c - 1`.
            unsafe { *self.rest.ptr.add(c - 1) }
        };
        // SAFETY: the place is inside chunk `c`'s allocation (`i` is below
        // the capacity, and only the last chunk holds less than a whole).
        unsafe { chunk.add(i & (Self::CHUNK - 1)) }
    }

    /// Where entry `i` lies; panics when `i` is not below the length.
    #[inline]
    fn at(&self, i: usize) -> *mut T {
        if i < self.head {
            // SAFETY: `head` is at most the length and a whole chunk, so
            // entry `i` was written and lies in the first chunk's allocation.
            unsafe { self.first.add(i) }
        } else {
            self.far(i)
        }
    }

    /// [`ChunkVec::at`] for an entry that is not in the first chunk.
    #[inline]
    fn far(&self, i: usize) -> *mut T {
        assert!(i < self.len, "index out of bounds: the len is {} but the index is {i}", self.len);
        // SAFETY: `i` is below the length and not below `head`, so `head` is
        // a whole chunk and `i >> SHIFT` at least 1. That chunk is allocated
        // with room for entry `i`, and the directory has its address.
        unsafe { (*self.rest.ptr.add((i >> SHIFT) - 1)).add(i & (Self::CHUNK - 1)) }
    }

    /// The last chunk's address and the vector's capacity, to tell whether
    /// a chunk moved or the vector grew (an `AVec`'s [`AVec::raw`]).
    pub fn raw(&self) -> (usize, usize) {
        let last = self.chunks_held().checked_sub(1).map_or(self.first, |c| self.chunk(c));
        (last as usize, self.capacity())
    }

    /// Room for `extra` more entries without another allocation. The first
    /// chunk grows as an [`AVec`] does; past it the room is the chunks
    /// that are missing, the last one no larger than was asked for.
    pub fn reserve(&mut self, a: &Arena<'a>, extra: usize) -> Result<(), ArenaError> {
        let want = self.len.checked_add(extra).ok_or(ArenaError::OutOfScratch)?;
        self.grow_to(a, want, false)
    }

    /// Room for `want` entries in all. A chunk past the first is made, or
    /// grown, to a whole chunk when `whole`, else to what `want` takes.
    fn grow_to(&mut self, a: &Arena<'a>, want: usize, whole: bool) -> Result<(), ArenaError> {
        while self.capacity() < want {
            let held = self.chunks_held();
            if held == 0 || self.last_cap < Self::CHUNK {
                let need = want - held.saturating_sub(1) * Self::CHUNK;
                let cap = match (held <= 1, whole) {
                    (true, _) => need.max(self.last_cap * 2).max(8),
                    (false, true) => Self::CHUNK,
                    (false, false) => need.max(8),
                };
                self.grow_last(a, cap.min(Self::CHUNK))?;
            } else {
                let need = want - held * Self::CHUNK;
                let cap = if whole { Self::CHUNK } else { need.max(8).min(Self::CHUNK) };
                /* the directory first: a chunk it had no room to name
                 * would be lost */
                self.rest.reserve(a, 1)?;
                // SAFETY: no entry of the chunk is read before a push or a
                // copy wrote it: the readers stop at `len`.
                let fresh = unsafe { a.alloc_uninit::<T>(cap) }?;
                self.rest.push(a, fresh.as_mut_ptr())?;
                self.last_cap = cap;
            }
        }
        Ok(())
    }

    /// Give the last chunk room for `cap` entries, more than it has: where
    /// it is when it is the arena's latest allocation, else in a new place
    /// (the old one goes to the arena's free blocks).
    fn grow_last(&mut self, a: &Arena<'a>, cap: usize) -> Result<(), ArenaError> {
        let c = self.chunks_held().saturating_sub(1);
        let old = if self.last_cap == 0 { self.first } else { self.chunk(c) };
        if self.last_cap > 0 {
            // SAFETY: `old + last_cap` is one past the end of the chunk's
            // own allocation, which lies inside the arena's buffer.
            let end = unsafe { old.add(self.last_cap) } as *mut u8;
            if a.grow_last(end, (cap - self.last_cap) * size_of::<T>()) {
                self.last_cap = cap;
                return Ok(());
            }
        }
        let fill = self.chunk_fill(c);
        // SAFETY: the copy below initialises `[0, fill)`; the rest is not
        // read before it is written (the readers stop at `len`).
        let fresh = unsafe { a.alloc_uninit::<T>(cap) }?;
        // SAFETY: the chunk's first `fill` entries were written by the
        // pushes that counted them, and the two allocations are disjoint.
        unsafe { core::ptr::copy_nonoverlapping(old, fresh.as_mut_ptr(), fill) };
        if self.last_cap > 0 {
            a.abandoned.set(a.abandoned.get() + self.last_cap * size_of::<T>());
            /* nothing refers to the old chunk: the vector is its only
             * owner, and every borrow of its entries ended before this
             * `&mut self` call */
            a.recycle(old as *mut u8, self.last_cap * size_of::<T>());
        }
        self.last_cap = cap;
        self.set_chunk(c, fresh.as_mut_ptr());
        Ok(())
    }

    pub fn push(&mut self, a: &Arena<'a>, v: T) -> Result<(), ArenaError> {
        if self.len == self.capacity() {
            self.grow_to(a, self.len + 1, true)?;
        }
        // SAFETY: `len` is below the capacity, so the slot is allocated.
        unsafe { self.slot(self.len).write(v) };
        self.set_len(self.len + 1);
        Ok(())
    }

    pub fn extend_from_slice(&mut self, a: &Arena<'a>, mut src: &[T]) -> Result<(), ArenaError> {
        self.reserve(a, src.len())?;
        while !src.is_empty() {
            let n = src.len().min(Self::CHUNK - (self.len & (Self::CHUNK - 1)));
            // SAFETY: `reserve` made room for all of `src`, and the `n`
            // entries from `len` on lie in one chunk.
            unsafe { slice::from_raw_parts_mut(self.slot(self.len), n) }.copy_from_slice(&src[..n]);
            self.set_len(self.len + n);
            src = &src[n..];
        }
        Ok(())
    }

    pub fn pop(&mut self) -> Option<T> {
        if self.len == 0 {
            return None;
        }
        self.set_len(self.len - 1);
        // SAFETY: entry `len` was written by the push that counted it.
        Some(unsafe { self.slot(self.len).read() })
    }

    /// Where a run of `n` entries that would start at entry `at` starts so
    /// that it lies in one chunk: `at`, or the next chunk's first entry
    /// when the rest of `at`'s chunk does not hold it. `n` is at most a
    /// chunk's entries.
    pub const fn run_place(at: usize, n: usize) -> usize {
        if (at & (Self::CHUNK - 1)) + n > Self::CHUNK {
            (at | (Self::CHUNK - 1)) + 1
        } else {
            at
        }
    }

    /// Room for a run of `n` entries in one chunk at the vector's end, to
    /// be read as a slice ([`ChunkVec::run`]): the entries `pad` up to the
    /// next chunk when the last one's rest does not hold the run
    /// ([`ChunkVec::run_place`]), and the run itself, each entry `v`. The
    /// run's first entry; no run is longer than a chunk.
    pub fn push_run(&mut self, a: &Arena<'a>, n: usize, pad: T, v: T) -> Result<usize, ArenaError> {
        if n > Self::CHUNK {
            return Err(ArenaError::OutOfScratch);
        }
        let at = Self::run_place(self.len, n);
        for _ in self.len..at {
            self.push(a, pad)?;
        }
        for _ in 0..n {
            self.push(a, v)?;
        }
        Ok(at)
    }

    /// The `n` entries from `at` on, which lie in one chunk
    /// ([`ChunkVec::push_run`] made them so).
    pub fn run(&self, at: usize, n: usize) -> &[T] {
        if n == 0 {
            return &[];
        }
        assert!(at + n <= self.len && (at & (Self::CHUNK - 1)) + n <= Self::CHUNK, "a run of {n} at {at}");
        // SAFETY: the entries are below `len`, so written, and in one
        // chunk's allocation; alive as long as the borrow of the vector.
        unsafe { slice::from_raw_parts(self.slot(at), n) }
    }

    /// [`ChunkVec::run`], to write the entries.
    pub fn run_mut(&mut self, at: usize, n: usize) -> &mut [T] {
        if n == 0 {
            return &mut [];
        }
        assert!(at + n <= self.len && (at & (Self::CHUNK - 1)) + n <= Self::CHUNK, "a run of {n} at {at}");
        // SAFETY: as `run`; `&mut self` makes the borrow exclusive.
        unsafe { slice::from_raw_parts_mut(self.slot(at), n) }
    }

    /// Drop the entries from `len` on (nothing happens when the vector is
    /// no longer). The chunks stay allocated, for the entries pushed next;
    /// [`ChunkVec::relocated`] gives back those that hold none.
    pub fn truncate(&mut self, len: usize) {
        self.set_len(self.len.min(len));
    }

    pub fn get(&self, i: usize) -> Option<&T> {
        // SAFETY: entry `i` is below `len`: written, and alive as long as
        // the borrow of the vector.
        (i < self.len).then(|| unsafe { &*self.slot(i) })
    }

    pub fn get_mut(&mut self, i: usize) -> Option<&mut T> {
        // SAFETY: as `get`; `&mut self` makes the borrow exclusive.
        (i < self.len).then(|| unsafe { &mut *self.slot(i) })
    }

    /// The entries, chunk by chunk in their order: every slice a whole
    /// chunk but the last.
    pub fn chunks(&self) -> impl Iterator<Item = &[T]> + '_ {
        // SAFETY: a chunk's first `chunk_fill` entries were written, and
        // the allocation is alive for the arena's lifetime.
        (0..self.chunks_used()).map(move |c| unsafe { slice::from_raw_parts(self.chunk(c), self.chunk_fill(c)) })
    }

    /// [`ChunkVec::chunks`], to write the entries.
    pub fn chunks_mut(&mut self) -> impl Iterator<Item = &mut [T]> + '_ {
        let this = &*self;
        // SAFETY: as `chunks`; the chunks are disjoint allocations and
        // `&mut self` is held for as long as the slices are.
        (0..this.chunks_used()).map(move |c| unsafe { slice::from_raw_parts_mut(this.chunk(c), this.chunk_fill(c)) })
    }

    /// The entries in their order.
    pub fn iter(&self) -> impl Iterator<Item = &T> + '_ {
        self.chunks().flatten()
    }

    /// [`ChunkVec::iter`], to write the entries.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> + '_ {
        self.chunks_mut().flatten()
    }

    /// A copy in `a`, with room for the entries and a quarter of them more
    /// (as a packed vector has, [`ChunkVec::blocks`]).
    pub fn copy_in(&self, a: &Arena<'a>) -> Result<Self, ArenaError> {
        let mut t = Self::new();
        t.reserve(a, self.len + self.len / 4)?;
        for chunk in self.chunks() {
            t.extend_from_slice(a, chunk)?;
        }
        Ok(t)
    }

    /// Drop the vector and give its chunks back to the arena: the bump
    /// pointer for a chunk that is the latest allocation, a remembered
    /// free block for another.
    pub fn release(self, a: &Arena<'a>) {
        for c in (0..self.chunks_held()).rev() {
            a.recycle(self.chunk(c) as *mut u8, self.chunk_cap(c) * size_of::<T>());
        }
        self.rest.release(a);
    }

    /// The vector's chunks and its directory as [`Arena::pack_above`]
    /// takes them, each with the id `id`: the chunks that hold entries,
    /// the last of them with room for its entries and a quarter of the
    /// vector's length more, but never more than it has (what an
    /// [`AVec::block`] takes, when the first chunk is the only one). A
    /// chunk that holds no entry is not listed: [`ChunkVec::relocated`]
    /// drops it. The first chunk is listed though it holds none. The
    /// directory keeps the room of the chunks that go until the vector is
    /// packed once more: 8 bytes each.
    pub fn blocks(&self, a: &Arena<'a>, id: u32, put: &mut dyn FnMut(Kept)) {
        /* the directory whenever it has a buffer, also of a vector that
         * holds no chunk any more: `relocated` takes it by its block */
        self.rest.block(a, id).into_iter().for_each(&mut *put);
        if self.last_cap == 0 {
            return;
        }
        let used = self.chunks_used().max(1);
        for c in 0..used {
            let at = (self.chunk(c) as usize).wrapping_sub(a.base as usize);
            if at >= a.len {
                continue;
            }
            let (fill, cap) = (self.chunk_fill(c), self.chunk_cap(c));
            let room = if c + 1 == used { cap.min(fill + self.len / 4) } else { cap };
            let size = size_of::<T>();
            put(Kept { at, bytes: fill * size, reserved: cap * size, room: room * size, to: at, id });
        }
    }

    /// The vector after [`Arena::pack_above`] moved the blocks of `list`
    /// with the mark `mark`, its own ([`ChunkVec::blocks`] with `id`) among
    /// them: each chunk at its new place, the last with the room its block
    /// took there. The chunks that hold no entry go: one above `mark` with
    /// all that is dead there, the bytes below `mark` of another to the
    /// arena's free blocks.
    ///
    /// # Safety
    /// `list` holds every block `blocks` listed with `id`, and no other
    /// block with that id; `a.pack_above` moved it with the mark `mark`,
    /// and nothing has been allocated since.
    pub unsafe fn relocated(&mut self, a: &Arena<'a>, mark: usize, list: &[Kept], id: u32) {
        let base = a.base as usize;
        let moved = |p: usize| list.iter().find(|k| k.id == id && k.at == p.wrapping_sub(base));
        /* the directory first: where it was may hold other bytes already,
         * and the chunks' places are read from it. It moved whole, so the
         * chunks that go are still named in it */
        if let Some(k) = moved(self.rest.ptr as usize).filter(|_| self.rest.cap > 0) {
            // SAFETY: the directory's block, the caller's contract.
            unsafe { self.rest.relocated(a, mark, k) };
        }
        let held = self.chunks_held();
        if held == 0 {
            return;
        }
        let used = self.chunks_used().max(1);
        for c in used..held {
            let p = self.chunk(c);
            let at = (p as usize).wrapping_sub(base);
            if at < mark {
                /* what lies above the mark is no longer the chunk's */
                a.recycle(p as *mut u8, (self.chunk_cap(c) * size_of::<T>()).min(mark - at));
            }
        }
        if used < held {
            self.rest.truncate(used - 1);
            self.last_cap = Self::CHUNK;
        }
        for c in 0..used {
            let k = moved(self.chunk(c) as usize);
            debug_assert!(k.is_some(), "a chunk that holds entries was listed");
            let Some(k) = k.filter(|k| k.at >= mark) else { continue };
            self.set_chunk(c, a.at(k.to) as *mut T);
            if c + 1 == used {
                self.last_cap = k.room / size_of::<T>();
            }
        }
        if self.last_cap == 0 {
            /* an empty vector's first chunk, moved with no room */
            self.first = core::ptr::NonNull::<T>::dangling().as_ptr();
        }
    }
}

impl<T: Copy, const SHIFT: u32> Default for ChunkVec<'_, T, SHIFT> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Copy, const SHIFT: u32> core::ops::Index<usize> for ChunkVec<'_, T, SHIFT> {
    type Output = T;
    #[inline]
    fn index(&self, i: usize) -> &T {
        // SAFETY: `at` gives entry `i`'s place, below `len`: written, and
        // alive as long as the borrow of the vector.
        unsafe { &*self.at(i) }
    }
}

impl<T: Copy, const SHIFT: u32> core::ops::IndexMut<usize> for ChunkVec<'_, T, SHIFT> {
    #[inline]
    fn index_mut(&mut self, i: usize) -> &mut T {
        // SAFETY: as `index`; `&mut self` makes the borrow exclusive.
        unsafe { &mut *self.at(i) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::vec::Vec;

    /// Chunks of 16 entries.
    type V<'a> = ChunkVec<'a, u32, 4>;

    fn filled<'a>(a: &Arena<'a>, n: u32) -> V<'a> {
        let mut v = V::new();
        for i in 0..n {
            v.push(a, i).expect("room");
        }
        v
    }

    fn entries(v: &V<'_>) -> Vec<u32> {
        v.iter().copied().collect()
    }

    /// [`ChunkVec::blocks`] packed above `mark` and taken again, as
    /// `Shader::compact` does it: the arena's top afterwards.
    fn packed<'a>(a: &Arena<'a>, v: &mut V<'a>, mark: usize) -> usize {
        a.forget_free_from(mark);
        let mut list = Vec::new();
        v.blocks(a, 7, &mut |k| list.push(k));
        // SAFETY: the test allocates nothing above `mark` that it reads
        // again but through `v`, and `list` is not in the arena.
        unsafe {
            let end = a.pack_above(mark, &mut list);
            v.relocated(a, mark, &list, 7);
            a.poison_above(end, a.used(), 0xee);
            a.reset_to(end);
            end
        }
    }

    #[test]
    fn entries_keep_their_values_and_order_across_chunks() {
        let mut buf = [0u8; 4096];
        let a = Arena::new(&mut buf);
        let mut v = filled(&a, 100);
        assert_eq!(v.len(), 100);
        assert_eq!(entries(&v), (0..100).collect::<Vec<_>>());
        assert_eq!(v.chunks().map(<[u32]>::len).collect::<Vec<_>>(), [16, 16, 16, 16, 16, 16, 4]);
        v[37] = 1000;
        *v.get_mut(99).expect("the last entry") += 1;
        v.iter_mut().take(2).for_each(|e| *e += 5);
        assert_eq!((v[0], v[1], v[2], v[37], v[99]), (5, 6, 2, 1000, 100));
        assert_eq!((v.get(99), v.get(100)), (Some(&100), None));
        assert_eq!(v.pop(), Some(100));
        v.truncate(40);
        assert_eq!((v.pop(), v.len()), (Some(39), 39));
    }

    #[test]
    #[should_panic(expected = "index out of bounds")]
    fn an_index_past_the_length_panics() {
        let mut buf = [0u8; 4096];
        let a = Arena::new(&mut buf);
        let mut v = filled(&a, 20);
        v.truncate(17);
        let _ = v[17];
    }

    /// Every entry read and written by its index, which `at` finds, against
    /// what `iter` gives, which takes the chunks as slices; and the index
    /// that is one too many.
    fn indices_agree(v: &mut V<'_>, what: &str) {
        assert_eq!(v.head, v.len().min(V::CHUNK), "{what}");
        for (i, e) in entries(v).into_iter().enumerate() {
            assert_eq!(v[i], e, "{what}: entry {i}");
            v[i] = e + 1000;
            assert_eq!(v.get(i), Some(&(e + 1000)), "{what}: entry {i} written");
            v[i] = e;
        }
        assert_eq!(v.get(v.len()), None, "{what}");
    }

    #[test]
    fn an_index_finds_its_entry_on_both_sides_of_a_chunk_boundary() {
        let mut buf = [0u8; 8192];
        let a = Arena::new(&mut buf);
        let mut v = V::new();
        for i in 0..50u32 {
            v.push(&a, i).expect("room");
            a.alloc_filled(3, 0xddu8).expect("room");
            indices_agree(&mut v, "pushed");
        }
        assert_eq!((v[0], v[15], v[16], v[31], v[32], v[49]), (0, 15, 16, 31, 32, 49));
        /* across the boundary in one call, from each side of it */
        for n in [0, 15, 16, 17] {
            let mut w = filled(&a, n);
            w.extend_from_slice(&a, &(n..40).collect::<Vec<_>>()).expect("room");
            indices_agree(&mut w, "extended");
            assert_eq!(entries(&w), (0..40).collect::<Vec<_>>());
            indices_agree(&mut w.copy_in(&a).expect("room"), "copied");
        }
    }

    #[test]
    fn an_index_finds_its_entry_after_a_truncate_and_after_a_pop() {
        let mut buf = [0u8; 8192];
        let a = Arena::new(&mut buf);
        for n in [33, 32, 17, 16, 15, 1, 0] {
            let mut v = filled(&a, 40);
            v.truncate(n);
            indices_agree(&mut v, "truncated");
            v.truncate(n + 1);
            assert_eq!(v.len(), n);
            v.push(&a, 77).expect("room");
            assert_eq!(v[n], 77);
            indices_agree(&mut v, "pushed after a truncate");
        }
        let mut v = filled(&a, 34);
        for i in (0..34).rev() {
            assert_eq!(v.pop(), Some(i));
            indices_agree(&mut v, "popped");
        }
        assert_eq!((v.pop(), v.head), (None, 0));
    }

    #[test]
    fn an_index_finds_its_entry_after_the_packer_moved_the_vector() {
        for n in [40, 17, 16, 15, 3, 0] {
            let mut buf = [0u8; 8192];
            let a = Arena::new(&mut buf);
            let mark = a.used();
            a.alloc_filled(64, 0xddu8).expect("room");
            let mut v = V::new();
            for i in 0..60u32 {
                v.push(&a, i).expect("room");
                a.alloc_filled(3, 0xddu8).expect("room");
            }
            let first = v.first;
            v.truncate(n);
            packed(&a, &mut v, mark);
            assert_ne!(v.first, first);
            indices_agree(&mut v, "packed");
            assert_eq!(entries(&v), (0..n as u32).collect::<Vec<_>>());
            /* and when it grows again from there */
            for i in n as u32..50 {
                v.push(&a, i).expect("room");
            }
            indices_agree(&mut v, "grown after it was packed");
            assert_eq!(entries(&v), (0..50).collect::<Vec<_>>());
        }
    }

    /// An index past the length, in the first chunk and at its end, where
    /// the entry's place is allocated.
    #[test]
    #[should_panic(expected = "index out of bounds: the len is 5 but the index is 5")]
    fn an_index_past_the_length_panics_in_the_first_chunk() {
        let mut buf = [0u8; 4096];
        let a = Arena::new(&mut buf);
        let mut v = filled(&a, 20);
        v.truncate(5);
        let _ = v[5];
    }

    #[test]
    #[should_panic(expected = "index out of bounds: the len is 16 but the index is 16")]
    fn an_index_past_the_length_panics_at_the_end_of_the_first_chunk() {
        let mut buf = [0u8; 4096];
        let a = Arena::new(&mut buf);
        let mut v = filled(&a, 20);
        v.truncate(16);
        v[16] = 1;
    }

    #[test]
    fn no_entry_moves_once_the_first_chunk_is_whole() {
        let mut buf = [0u8; 8192];
        let a = Arena::new(&mut buf);
        let mut v = filled(&a, 16);
        let at = |v: &V<'_>, i: usize| &v[i] as *const u32 as usize;
        let (first, last) = (at(&v, 0), at(&v, 15));
        let mut places = Vec::new();
        for i in 16..200u32 {
            /* something else after each push, so no chunk is the latest
             * allocation when the next is made */
            a.alloc_filled(3, 0u8).expect("room");
            v.push(&a, i).expect("room");
            places.push(at(&v, i as usize));
        }
        assert_eq!((at(&v, 0), at(&v, 15)), (first, last));
        assert_eq!(places, (16..200).map(|i| at(&v, i)).collect::<Vec<_>>());
        assert_eq!(entries(&v), (0..200).collect::<Vec<_>>());
        /* a whole chunk each time, and nothing left behind but the
         * directory's first eight pointers when it took sixteen */
        assert_eq!((v.capacity(), a.abandoned()), (208, 8 * size_of::<*mut u32>()));
    }

    #[test]
    fn a_vector_of_one_chunk_takes_what_an_avec_takes() {
        let (mut b1, mut b2) = ([0u8; 2048], [0u8; 2048]);
        let (a1, a2) = (Arena::new(&mut b1), Arena::new(&mut b2));
        let mut c = V::new();
        let mut v = AVec::<u32>::new();
        for i in 0..16u32 {
            c.push(&a1, i).expect("room");
            v.push(&a2, i).expect("room");
            if i % 5 == 0 {
                a1.alloc_filled(7, 0u8).expect("room");
                a2.alloc_filled(7, 0u8).expect("room");
            }
            assert_eq!((a1.used(), a1.abandoned(), a1.reusable()), (a2.used(), a2.abandoned(), a2.reusable()));
            assert_eq!(c.raw().1, v.raw().1);
        }
        /* and packed: the same block */
        let (mut k1, mut k2) = (Vec::new(), Vec::new());
        c.truncate(9);
        v.truncate(9);
        c.blocks(&a1, 0, &mut |k| k1.push((k.at, k.bytes, k.reserved, k.room)));
        v.block(&a2, 0).into_iter().for_each(|k| k2.push((k.at, k.bytes, k.reserved, k.room)));
        assert_eq!(k1, k2);
        assert_eq!(k1.len(), 1);
    }

    #[test]
    fn reserve_takes_no_more_than_was_asked_for() {
        let mut buf = [0u8; 4096];
        let a = Arena::new(&mut buf);
        let mut v = V::new();
        v.reserve(&a, 43).expect("room");
        assert_eq!(v.capacity(), 43);
        let used = a.used();
        v.extend_from_slice(&a, &(0..43).collect::<Vec<u32>>()).expect("room");
        assert_eq!((a.used(), v.len()), (used, 43));
        /* the last chunk becomes a whole one when a push fills it */
        v.push(&a, 43).expect("room");
        assert_eq!(v.capacity(), 48);
        assert_eq!(entries(&v), (0..44).collect::<Vec<_>>());
        let copy = v.copy_in(&a).expect("room");
        /* 44 and a quarter more is 55: three whole chunks and the least a
         * chunk is made with, 8 */
        assert_eq!((entries(&copy), copy.capacity()), (entries(&v), 56));
    }

    #[test]
    fn a_vector_that_outgrows_the_arena_reports_it() {
        let mut buf = [0u8; 256];
        let a = Arena::new(&mut buf);
        let mut v = V::new();
        let mut pushed = 0u32;
        while v.push(&a, pushed).is_ok() {
            pushed += 1;
            assert!(pushed < 1000, "256 bytes cannot hold this many entries");
        }
        assert_eq!(v.push(&a, 0), Err(ArenaError::OutOfScratch));
        assert_eq!(entries(&v), (0..pushed).collect::<Vec<_>>());
    }

    #[test]
    fn packing_moves_the_chunks_down_and_cuts_a_partly_filled_last_one() {
        let mut buf = [0u8; 8192];
        let a = Arena::new(&mut buf);
        let mark = a.used();
        let mut v = V::new();
        for i in 0..70u32 {
            v.push(&a, i).expect("room");
            a.alloc_filled(40, 0xddu8).expect("room");
        }
        assert_eq!(v.capacity(), 80);
        let end = packed(&a, &mut v, mark);
        /* 64 entries in four whole chunks, 6 and 70 / 4 more in the last
         * (it had 16), and the directory's four of eight pointers */
        assert_eq!(v.capacity(), 80);
        assert!(end - mark <= 80 * 4 + 5 * 8 + 6 * 16, "the packed vector takes {} bytes", end - mark);
        assert_eq!(entries(&v), (0..70).collect::<Vec<_>>());
        /* the same once more with fewer entries in the last chunk */
        v.truncate(66);
        a.alloc_filled(100, 0xddu8).expect("room");
        packed(&a, &mut v, mark);
        assert_eq!(v.capacity(), 64 + 2 + 16 - 2);
        v.truncate(65);
        packed(&a, &mut v, mark);
        assert_eq!(v.capacity(), 64 + 1 + 15);
        v.truncate(60);
        a.alloc_filled(100, 0xddu8).expect("room");
        packed(&a, &mut v, mark);
        assert_eq!(v.capacity(), 64);
        /* it grows from there, and what it held is still there */
        for i in 60..150u32 {
            v.push(&a, i).expect("room");
            a.alloc_filled(3, 0xddu8).expect("room");
        }
        assert_eq!(entries(&v), (0..150).collect::<Vec<_>>());
    }

    #[test]
    fn a_cut_last_chunk_grows_to_a_whole_one() {
        let mut buf = [0u8; 8192];
        let a = Arena::new(&mut buf);
        let mark = a.used();
        let mut v = filled(&a, 33);
        a.alloc_filled(64, 0xddu8).expect("room");
        packed(&a, &mut v, mark);
        assert_eq!(v.capacity(), 32 + 1 + 8);
        /* the latest allocation: in place */
        let third = &v[32] as *const u32;
        for i in 33..42u32 {
            v.push(&a, i).expect("room");
        }
        assert_eq!((v.capacity(), &v[32] as *const u32, a.abandoned()), (48, third, 0));
        /* not the latest: the chunk moves, alone */
        v.truncate(34);
        packed(&a, &mut v, mark);
        assert_eq!(v.capacity(), 32 + 2 + 8);
        let second = &v[16] as *const u32;
        a.alloc_filled(64, 0xddu8).expect("room");
        for i in 34..43u32 {
            v.push(&a, i).expect("room");
        }
        assert_eq!((v.capacity(), &v[16] as *const u32, a.abandoned()), (48, second, 10 * 4));
        assert_ne!(&v[32] as *const u32, third);
        assert_eq!(entries(&v), (0..43).collect::<Vec<_>>());
    }

    #[test]
    fn a_run_lies_in_one_chunk_and_reads_as_a_slice() {
        let mut buf = [0u8; 8192];
        let a = Arena::new(&mut buf);
        let mut v = filled(&a, 13);
        assert_eq!((V::run_place(13, 3), V::run_place(13, 4), V::run_place(16, 16)), (13, 16, 16));
        /* the rest of the chunk holds it */
        assert_eq!(v.push_run(&a, 3, 99, 7), Ok(13));
        assert_eq!(v.run(13, 3), [7, 7, 7]);
        /* it does not: the run starts the next chunk */
        v.truncate(13);
        assert_eq!(v.push_run(&a, 4, 99, 7), Ok(16));
        assert_eq!((v.len(), v.run(13, 3), v.run(16, 4)), (20, &[99, 99, 99][..], &[7, 7, 7, 7][..]));
        v.run_mut(17, 2).copy_from_slice(&[1, 2]);
        assert_eq!((v[16], v[17], v[18], v[19]), (7, 1, 2, 7));
        /* a whole chunk is a run, more is not, and none is empty anywhere */
        assert_eq!(v.push_run(&a, 16, 99, 5), Ok(32));
        assert_eq!(v.push_run(&a, 17, 99, 5), Err(ArenaError::OutOfScratch));
        assert_eq!((v.push_run(&a, 0, 99, 5), v.len()), (Ok(48), 48));
        assert!(v.run(48, 0).is_empty() && v.run_mut(1000, 0).is_empty());
    }

    #[test]
    #[should_panic(expected = "a run of 4 at 14")]
    fn a_run_across_two_chunks_panics() {
        let mut buf = [0u8; 1024];
        let a = Arena::new(&mut buf);
        let v = filled(&a, 20);
        let _ = v.run(14, 4);
    }

    #[test]
    fn chunks_below_the_mark_stay_and_those_above_it_move() {
        let mut buf = [0u8; 8192];
        let a = Arena::new(&mut buf);
        let mut v = filled(&a, 40);
        a.alloc_filled(64, 0xddu8).expect("room");
        let mark = a.used();
        let below = &v[39] as *const u32;
        for i in 40..90u32 {
            a.alloc_filled(24, 0xddu8).expect("room");
            v.push(&a, i).expect("room");
        }
        let end = packed(&a, &mut v, mark);
        assert_eq!(&v[39] as *const u32, below);
        /* three whole chunks (entries 48 to 95) and the directory moved
         * down to the mark; the last chunk is cut to 10 + 90 / 4 of 16 */
        assert!(end - mark <= 3 * 64 + 8 * 8 + 3 * 16, "{} bytes above the mark", end - mark);
        assert_eq!((entries(&v), v.capacity()), ((0..90).collect::<Vec<_>>(), 96));
    }

    #[test]
    fn a_chunk_that_holds_no_entry_goes_when_the_vector_is_packed() {
        let mut buf = [0u8; 8192];
        let a = Arena::new(&mut buf);
        let mut v = filled(&a, 100);
        let mark = a.used();
        a.alloc_filled(64, 0xddu8).expect("room");
        /* the chunks stay for the entries pushed next */
        v.truncate(20);
        let used = a.used();
        for i in 20..100u32 {
            v.push(&a, i).expect("room");
        }
        assert_eq!((a.used(), v.capacity()), (used, 112));
        v.truncate(20);
        /* all of them below the mark: the five that hold nothing go to
         * the free blocks, and the next allocations take them */
        assert_eq!(a.reusable(), 0);
        let end = packed(&a, &mut v, mark);
        assert_eq!((end, v.capacity(), a.reusable()), (mark, 32, 5 * 64));
        a.alloc_filled(64, 0xddu8).expect("room");
        assert_eq!(a.used(), mark);
        for i in 20..60u32 {
            v.push(&a, i).expect("room");
        }
        assert_eq!(entries(&v), (0..60).collect::<Vec<_>>());
    }

    #[test]
    fn an_empty_vector_packs_to_nothing() {
        let mut buf = [0u8; 4096];
        let a = Arena::new(&mut buf);
        let mark = a.used();
        let mut v = filled(&a, 50);
        v.truncate(0);
        /* the directory's three pointers stay this once */
        let end = packed(&a, &mut v, mark);
        assert_eq!((end, v.capacity(), v.len()), (mark + 3 * size_of::<*mut u32>(), 0, 0));
        assert_eq!(packed(&a, &mut v, mark), mark);
        v.push(&a, 3).expect("room");
        assert_eq!(entries(&v), [3]);
        /* one that never allocated */
        let mut w = V::new();
        assert_eq!(packed(&a, &mut w, a.used()), a.used());
        assert!(w.is_empty() && w.iter().next().is_none());
    }

    #[test]
    fn release_gives_the_chunks_back() {
        let mut buf = [0u8; 4096];
        let a = Arena::new(&mut buf);
        let mark = a.used();
        let v = filled(&a, 16);
        v.release(&a);
        assert_eq!(a.used(), mark);
    }
}
