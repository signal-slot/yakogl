// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The compiler's memory: one bump arena over a buffer the caller lends us.
//!
//! The `yakogl` crate is `no_std` with no dependencies and no allocator --
//! `grep -rn "use alloc::" src/` finds nothing -- because the product targets
//! are Zephyr and bare metal, where the GL core's only heap use is the copy
//! `glShaderSource` keeps. An in-process compiler therefore cannot allocate:
//! it is handed a `&mut [u8]` scratch buffer and everything it builds lives
//! inside it, with `u32` indices in place of pointers wherever a node refers
//! to another node.
//!
//! Running out of scratch is an ordinary, reportable outcome
//! ([`ArenaError::OutOfScratch`]), not a panic: the caller sees "this shader
//! needs a bigger buffer" and can say so in the info log. Every allocation
//! returns a `Result`, so no path can silently truncate -- absence has its
//! own representation, which is the rule the rest of this project runs on.

use core::cell::Cell;
use core::marker::PhantomData;
use core::mem::{align_of, size_of};
use core::slice;

mod chunked;
pub use chunked::ChunkVec;

/// Why an allocation failed. One variant today; it is an enum so that a
/// caller matches on a reason rather than on a bare `None`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ArenaError {
    /// The scratch buffer is too small for this compile.
    OutOfScratch,
}

/// How many given-back blocks the arena remembers; see `Arena::free`.
const FREE_SLOTS: usize = 16;

/// The most bytes the far-end vector ([`AVec::to_far_end`]) holds that
/// nothing uses: it grows by a quarter, and by this once a quarter is more.
///
/// The room is a trade. The region counts in [`Arena::peak`] whole, so what
/// is unused in it is taken from every other allocation; but each growth
/// moves every element, so a table of `n` bytes is copied about
/// `n / (2 * FAR_ROOM)` times over on its way. A quarter alone left up to a
/// fifth of the region unused, over 100 KB of a megabyte. A table shorter
/// than four times this grows as it would by quarters.
const FAR_ROOM: usize = 16 << 10;

/// The fill of [`Arena::rest`] in a host test's build.
///
/// A test's scratch is up to 64 MiB, of which a compile writes a small part,
/// and filling all of it was about half the run time of the Mali surveys.
/// Reading it to find the written part costs as much as filling it. A record
/// kept by the arenas would miss what reaches the buffer without one: its
/// owner's own writes, and a new buffer at a freed one's address. So the
/// record is the kernel's, per page (Linux 6.7: userfaultfd's asynchronous
/// write protection, read by the PAGEMAP_SCAN ioctl):
///
/// - a page is protected only here, right after it was filled;
/// - any write to it, whoever makes it, takes the protection away;
/// - a page that was unmapped and mapped again has none.
///
/// A page still present and protected therefore holds the fill. Every other
/// page is filled again, and all of them where the kernel does not offer
/// this (another system, an older kernel, a sandbox that refuses the call).
#[cfg(any(test, feature = "host-test"))]
mod poison {
    /// What scratch that nothing has written holds.
    pub const BYTE: u8 = 0xa5;

    /// Every byte of `s` [`BYTE`].
    pub fn fill(s: &mut [u8]) {
        #[cfg(all(target_os = "linux", target_env = "gnu", any(target_arch = "x86_64", target_arch = "aarch64")))]
        if s.len() >= written::LEAST && written::refill(s).is_some() {
            return;
        }
        s.fill(BYTE);
    }

    #[cfg(all(target_os = "linux", target_env = "gnu", any(target_arch = "x86_64", target_arch = "aarch64")))]
    pub mod written {
        extern crate std;
        use core::ffi::{c_int, c_long, c_ulong};
        use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

        /// A shorter buffer is filled whole: the calls cost more.
        pub const LEAST: usize = 1 << 20;
        /// The largest page size of the two architectures: the ranges given
        /// to the kernel start and end on it.
        const PAGE: usize = 64 << 10;

        extern "C" {
            fn syscall(number: c_long, ...) -> c_long;
            fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
        }

        /* <linux/userfaultfd.h> and <linux/fs.h> */
        #[cfg(target_arch = "x86_64")]
        const SYS_USERFAULTFD: c_long = 323;
        #[cfg(target_arch = "aarch64")]
        const SYS_USERFAULTFD: c_long = 282;
        const O_CLOEXEC: c_int = 0o2000000;
        const UFFD_USER_MODE_ONLY: c_int = 1;
        const UFFD_API: u64 = 0xaa;
        const UFFD_FEATURE_WP_ASYNC: u64 = 1 << 15;
        const REGISTER_MODE_WP: u64 = 1 << 1;
        const WRITEPROTECT_MODE_WP: u64 = 1;
        const PM_SCAN_CHECK_WPASYNC: u64 = 1 << 1;
        const PAGE_IS_WRITTEN: u64 = 1 << 1;
        const PAGE_IS_PRESENT: u64 = 1 << 3;

        /// `_IOWR(group, number, T)`.
        const fn iowr<T>(group: u8, number: u8) -> c_ulong {
            3 << 30 | (size_of::<T>() as c_ulong) << 16 | (group as c_ulong) << 8 | number as c_ulong
        }

        /// `struct uffdio_api`.
        #[repr(C)]
        struct Api {
            api: u64,
            features: u64,
            ioctls: u64,
        }

        /// `struct uffdio_register`.
        #[repr(C)]
        struct Register {
            start: u64,
            len: u64,
            mode: u64,
            ioctls: u64,
        }

        /// `struct uffdio_writeprotect`.
        #[repr(C)]
        struct WriteProtect {
            start: u64,
            len: u64,
            mode: u64,
        }

        /// `struct page_region`.
        #[repr(C)]
        #[derive(Clone, Copy)]
        struct Region {
            start: u64,
            end: u64,
            categories: u64,
        }

        /// `struct pm_scan_arg`.
        #[repr(C)]
        struct Scan {
            size: u64,
            flags: u64,
            start: u64,
            end: u64,
            walk_end: u64,
            vec: u64,
            vec_len: u64,
            max_pages: u64,
            category_inverted: u64,
            category_mask: u64,
            category_anyof_mask: u64,
            return_mask: u64,
        }

        /// The kernel's record of this process's writes.
        struct Tracker {
            uffd: OwnedFd,
            pagemap: std::fs::File,
            /// The process both descriptors speak of: in a child it forked
            /// they still name the parent's pages.
            pid: u32,
        }

        impl Tracker {
            fn new() -> Option<Tracker> {
                // SAFETY: userfaultfd(2) takes flags alone and returns a new
                // descriptor or -1.
                let fd = unsafe { syscall(SYS_USERFAULTFD, O_CLOEXEC | UFFD_USER_MODE_ONLY) };
                let fd = c_int::try_from(fd).ok().filter(|&fd| fd >= 0)?;
                // SAFETY: the descriptor is new and no one else's.
                let uffd = unsafe { OwnedFd::from_raw_fd(fd) };
                let mut api = Api { api: UFFD_API, features: UFFD_FEATURE_WP_ASYNC, ioctls: 0 };
                // SAFETY: UFFDIO_API reads and writes one `uffdio_api`.
                if unsafe { ioctl(uffd.as_raw_fd(), iowr::<Api>(0xaa, 0x3f), &mut api) } != 0 {
                    return None;
                }
                let pagemap = std::fs::File::open("/proc/self/pagemap").ok()?;
                Some(Tracker { uffd, pagemap, pid: std::process::id() })
            }

            /// Have the writes to `[start, end)` recorded, as they may be
            /// already: the protection of its pages stays as it is.
            fn register(&self, start: usize, end: usize) -> Option<()> {
                let mut r =
                    Register { start: start as u64, len: (end - start) as u64, mode: REGISTER_MODE_WP, ioctls: 0 };
                // SAFETY: UFFDIO_REGISTER reads and writes one
                // `uffdio_register`; it changes no byte of the range, and a
                // write to it goes on without a reader of the descriptor
                // (the asynchronous mode).
                (unsafe { ioctl(self.uffd.as_raw_fd(), iowr::<Register>(0xaa, 0x00), &mut r) } == 0).then_some(())
            }

            /// Record the writes to `[start, end)` from here on.
            fn protect(&self, start: usize, end: usize) -> Option<()> {
                let mut w = WriteProtect { start: start as u64, len: (end - start) as u64, mode: WRITEPROTECT_MODE_WP };
                // SAFETY: UFFDIO_WRITEPROTECT reads one
                // `uffdio_writeprotect`; as in `register`.
                (unsafe { ioctl(self.uffd.as_raw_fd(), iowr::<WriteProtect>(0xaa, 0x06), &mut w) } == 0).then_some(())
            }

            /// The pages of `[start, end)` that are present and not written
            /// since [`Tracker::protect`], in order, as many as `out` holds:
            /// their number, and where the scan stopped.
            fn unwritten(&self, start: usize, end: usize, out: &mut [Region]) -> Option<(usize, usize)> {
                let mut scan = Scan {
                    size: size_of::<Scan>() as u64,
                    flags: PM_SCAN_CHECK_WPASYNC,
                    start: start as u64,
                    end: end as u64,
                    walk_end: 0,
                    vec: out.as_mut_ptr() as u64,
                    vec_len: out.len() as u64,
                    max_pages: 0,
                    category_inverted: PAGE_IS_WRITTEN,
                    category_mask: PAGE_IS_WRITTEN | PAGE_IS_PRESENT,
                    category_anyof_mask: 0,
                    return_mask: PAGE_IS_PRESENT,
                };
                // SAFETY: PAGEMAP_SCAN reads and writes one `pm_scan_arg` and
                // writes at most `vec_len` regions at `vec`.
                let n = unsafe { ioctl(self.pagemap.as_raw_fd(), iowr::<Scan>(b'f', 16), &mut scan) };
                let n = usize::try_from(n).ok().filter(|&n| n <= out.len())?;
                let stop = scan.walk_end as usize;
                (stop > start && stop <= end).then_some((n, stop))
            }
        }

        /// The tracker, None where the kernel offers none.
        fn tracker() -> Option<&'static Tracker> {
            static TRACKER: std::sync::OnceLock<Option<Tracker>> = std::sync::OnceLock::new();
            TRACKER.get_or_init(Tracker::new).as_ref().filter(|t| t.pid == std::process::id())
        }

        /// Whether `s` looks filled before, by a few of its bytes. A new
        /// buffer does not, and many tests make one for each compile: there
        /// is nothing to save in it, and protecting its pages costs a fault
        /// for each one written. Only the cost hangs on the answer.
        fn reused(s: &[u8]) -> bool {
            const SAMPLES: usize = 16;
            let filled = (0..SAMPLES).filter(|k| s[s.len() / SAMPLES * k + PAGE / 2] == super::BYTE);
            filled.count() >= SAMPLES / 2
        }

        /// [`super::fill`] of the pages of `s` written since the last one:
        /// how many bytes it wrote. None, with `s` in no known state, when
        /// the buffer is a new one or the kernel did not do its part.
        pub fn refill(s: &mut [u8]) -> Option<usize> {
            if !reused(s) {
                return None;
            }
            let t = tracker()?;
            let base = s.as_ptr() as usize;
            let end = base + s.len();
            let (first, last) = (base.next_multiple_of(PAGE), end / PAGE * PAGE);
            if first >= last {
                return None;
            }
            t.register(first, last)?;
            let mut wrote = 0;
            let mut fill = |from: usize, to: usize| {
                s[from - base..to - base].fill(super::BYTE);
                wrote += to - from;
            };
            fill(base, first);
            fill(last, end);
            let mut refresh = |from: usize, to: usize| {
                if from == to {
                    return Some(());
                }
                fill(from, to);
                t.protect(from, to)
            };
            let mut regions = [Region { start: 0, end: 0, categories: 0 }; 64];
            /* `[first, done)` holds the fill, `[first, seen)` was scanned */
            let (mut done, mut seen) = (first, first);
            while seen < last {
                let (n, stop) = t.unwritten(seen, last, &mut regions)?;
                for r in &regions[..n] {
                    refresh(done, r.start as usize)?;
                    done = r.end as usize;
                }
                seen = stop;
            }
            refresh(done, last)?;
            Some(wrote)
        }
    }
}

/// A bump allocator over a borrowed buffer.
///
/// Allocation takes `&self` (an interior-mutable bump pointer) so that the
/// references handed out live as long as the buffer rather than as long as a
/// `&mut` borrow of the arena; that is what lets a parser hold several arena
/// slices at once. Nothing is ever freed individually: the whole arena dies
/// when the borrow ends.
pub struct Arena<'a> {
    base: *mut u8,
    len: usize,
    head: Cell<usize>,
    /// Bytes a growing [`AVec`] left behind when it moved: a bump arena
    /// cannot take a buffer back, so every move abandons the old one.
    /// Counted so the phases that waste scratch can be named.
    abandoned: Cell<usize>,
    /// Blocks given back that were not the most recent allocation --
    /// chiefly the old buffer of a vector that grew by moving, which
    /// nothing can refer to any more -- as `(offset, len)`, `len` 0 for an
    /// empty slot. A later allocation that fits takes from the smallest
    /// block that holds it. Without this a vector that doubles leaves as
    /// much behind as it keeps, and the IR's instruction and node lists
    /// doubled their way to half a megabyte of garbage on dEQP's
    /// uniform_api.random.23 shape.
    free: [Cell<(usize, usize)>; FREE_SLOTS],
    /// The highest the bump pointer has been. [`Arena::used`] is where it is
    /// NOW, which [`Arena::reset_to`] can move back below the peak.
    peak: Cell<usize>,
    /// Allocations come from the buffer's END downwards
    /// ([`Arena::new_top_down`]): `head` still counts the bytes handed out,
    /// and they are `[len - head, len)`.
    top_down: bool,
    /// The bytes `[len - far, len)` at the buffer's end that one vector
    /// holds ([`AVec::to_far_end`]), 0 when none does. That vector grows
    /// downwards in place (its elements move down within the region), so
    /// it leaves nothing behind however the allocations from `head`
    /// interleave with its growth; the bump pointer never passes the
    /// region's start.
    far: Cell<usize>,
    /// The bytes `[len - parked, len)` that hold parked results
    /// ([`Arena::park`]), for as long as the arena; the far-end region ends
    /// below them.
    parked: Cell<usize>,
    /// The arena owns the exclusive borrow of the caller's buffer.
    _buf: PhantomData<&'a mut [u8]>,
}

impl<'a> Arena<'a> {
    /// Lend the arena a buffer for the lifetime of this compile.
    pub fn new(buf: &'a mut [u8]) -> Arena<'a> {
        Arena {
            base: buf.as_mut_ptr(),
            len: buf.len(),
            head: Cell::new(0),
            abandoned: Cell::new(0),
            free: [const { Cell::new((0, 0)) }; FREE_SLOTS],
            peak: Cell::new(0),
            top_down: false,
            far: Cell::new(0),
            parked: Cell::new(0),
            _buf: PhantomData,
        }
    }

    /// An arena that hands out the buffer from its END downwards: what it
    /// has handed out is always the last [`Arena::used`] bytes of the
    /// buffer.
    ///
    /// For the keep region (`store`), which places a record that lives as
    /// long as a shader object at the top of a free run and one a program
    /// holds at the bottom, so that the first kind, freed, rejoins the free
    /// run instead of leaving a hole below the second. A vector never grows
    /// in place here (its start would have to move), so it moves instead,
    /// which the free list recycles as it does upward.
    /// [`Arena::reset_to`] is the scratch's and is not available.
    pub fn new_top_down(buf: &'a mut [u8]) -> Arena<'a> {
        let a = Arena::new(buf);
        Arena { top_down: true, ..a }
    }

    /// Bytes handed out so far. The caller sizes its buffer from this after a
    /// compile, and a test asserts on it, so it is part of the interface.
    pub fn used(&self) -> usize {
        self.head.get()
    }

    /// Bytes still available (an upper bound: an aligned allocation may need
    /// padding first).
    pub fn left(&self) -> usize {
        self.far_start() - self.head.get()
    }

    /// The most the arena has held at once: what its buffer must be sized
    /// for, when a reset has moved `used` back since. The far-end vector's
    /// region counts ([`AVec::to_far_end`]).
    pub fn peak(&self) -> usize {
        self.peak.get().max(self.head.get() + self.far.get() + self.parked.get())
    }

    /// Start [`Arena::peak`] again from what the arena holds now, so that
    /// the peak read after a step is that step's: the tests that bound one
    /// pass's scratch (tests/mali_snir_arena_vars2.rs).
    pub fn restart_peak(&self) {
        self.peak.set(self.head.get() + self.far.get());
    }

    /// Where the far-end region starts (the buffer's length when no vector
    /// holds one).
    fn far_start(&self) -> usize {
        self.end() - self.far.get()
    }

    /// Where the parked results start: the buffer's length when there are
    /// none.
    fn end(&self) -> usize {
        self.len - self.parked.get()
    }

    /// Copy `s` to the buffer's end, below what was parked before, where it
    /// stays when [`Arena::reset_to`] or [`Arena::pack_above`] takes back
    /// all that was allocated: a step's result that outlives what the arena
    /// holds under it. Not while a vector holds the far end
    /// ([`AVec::to_far_end`]), and not in a top-down arena: both are
    /// [`ArenaError::OutOfScratch`], as no room is.
    pub fn park<T: Copy>(&self, s: &[T]) -> Result<&'a [T], ArenaError> {
        if s.is_empty() {
            return Ok(&[]);
        }
        if self.top_down || self.far.get() != 0 {
            return Err(ArenaError::OutOfScratch);
        }
        let bytes = core::mem::size_of_val(s);
        let start = self.far_place(self.end(), bytes, align_of::<T>()).ok_or(ArenaError::OutOfScratch)?;
        let p = self.base.wrapping_add(start) as *mut T;
        // SAFETY: `[start, start + bytes)` lies in the buffer above
        // everything handed out and below what is parked (far_place),
        // aligned for `T`; the elements of `s` are copied into all of it.
        let to = unsafe {
            core::ptr::copy_nonoverlapping(s.as_ptr(), p, s.len());
            slice::from_raw_parts(p, s.len())
        };
        self.parked.set(self.len - start);
        self.peak.set(self.peak());
        Ok(to)
    }

    /// Forget every remembered free block, so the next allocations come
    /// from the top: `lower::relocate` needs its table above everything it
    /// moves.
    pub fn forget_free(&self) {
        for slot in &self.free {
            slot.set((0, 0));
        }
    }

    /// The address of the buffer's first byte, for a caller that moves
    /// blocks within it (`lower::relocate`).
    pub fn base_addr(&self) -> usize {
        self.base as usize
    }

    /// The bytes of the remembered free blocks, which [`Arena::used`]
    /// counts and the next allocations can take: what the arena holds is
    /// the rest. For the tests that bound it
    /// (tests/mali_snir_arena_giveback.rs).
    #[cfg(any(test, feature = "host-test"))]
    pub fn reusable(&self) -> usize {
        self.free.iter().map(|slot| slot.get().1).sum()
    }

    /// Bytes abandoned by vectors that grew by moving; see the field.
    pub fn abandoned(&self) -> usize {
        self.abandoned.get()
    }

    /// Give a slice's memory back for reuse (the bump pointer if it is the
    /// latest allocation, else a remembered free block).
    ///
    /// # Safety
    /// Nothing may read or write `s` afterwards: every reference into it is
    /// dangling once this returns. The callers are the front end's phase
    /// boundaries, where a phase's whole output is consumed.
    pub unsafe fn give_back<T>(&self, s: &[T]) {
        /* In a test build the bytes are poisoned first, so a reader the
         * safety argument missed reads garbage and fails its test. */
        #[cfg(test)]
        unsafe {
            core::ptr::write_bytes(s.as_ptr() as *mut u8, 0xa5, core::mem::size_of_val(s));
        }
        self.recycle(s.as_ptr() as *mut u8, core::mem::size_of_val(s));
    }

    /// All that is left, in whole 8 bytes, for arenas of its own. The bytes
    /// are what earlier compiles left there, not zeros: the scratch is
    /// megabytes, of which a compile uses a small part, and a fill touches
    /// every page of it. A host test's build does fill it, with no zeros: a
    /// pass that reads what it did not write fails there. It writes only the
    /// pages written since its last fill where the kernel can name them
    /// ([`poison`]).
    pub fn rest(&self) -> Result<&'a mut [u8], ArenaError> {
        let n = self.left() & !7;
        // SAFETY: the buffer was lent as `&mut [u8]`, so each of its bytes
        // is a `u8` already, and `raw` hands them out once.
        let s = unsafe { self.alloc_uninit(n) }?;
        #[cfg(any(test, feature = "host-test"))]
        poison::fill(s);
        Ok(s)
    }

    /// [`Arena::give_back`] of the latest allocation `s`, a room taken for
    /// arenas of its own that held `used` bytes at most: the peak counts
    /// those, not the room.
    ///
    /// # Safety
    /// As [`Arena::give_back`]'s.
    pub unsafe fn give_back_room(&self, s: &[u8], used: usize) {
        let start = (s.as_ptr() as usize).wrapping_sub(self.base as usize);
        if self.top_down || start.checked_add(s.len()) != Some(self.head.get()) {
            // SAFETY: the caller's promise.
            return unsafe { self.give_back(s) };
        }
        #[cfg(test)]
        // SAFETY: the caller's promise, as in `give_back`.
        unsafe {
            core::ptr::write_bytes(s.as_ptr() as *mut u8, 0xa5, s.len());
        }
        self.peak.set(self.peak.get().max(start + used.min(s.len()) + self.far.get() + self.parked.get()));
        self.head.set(start);
    }

    /// Give back `[ptr, ptr + bytes)`, which nothing refers to any more:
    /// the bump pointer moves back when it is the latest allocation, and
    /// otherwise the block is remembered for reuse (replacing a smaller
    /// remembered one when every slot is taken).
    fn recycle(&self, ptr: *mut u8, bytes: usize) {
        if bytes == 0 || self.release_last(ptr, bytes) {
            return;
        }
        let start = (ptr as usize).wrapping_sub(self.base as usize);
        /* the far-end region is its vector's alone */
        if start >= self.far_start() {
            return;
        }
        let mut victim = None;
        let mut smallest = bytes;
        for (k, slot) in self.free.iter().enumerate() {
            let (_, l) = slot.get();
            if l == 0 {
                victim = Some(k);
                break;
            }
            if l < smallest {
                smallest = l;
                victim = Some(k);
            }
        }
        if let Some(k) = victim {
            self.free[k].set((start, bytes));
        }
    }

    /// A block from the remembered ones that holds `bytes` at `align`: the
    /// smallest that does, carved from its front.
    fn take_free(&self, bytes: usize, align: usize) -> Option<*mut u8> {
        let addr = self.base as usize;
        let mut best: Option<(usize, usize, usize)> = None;
        for (k, slot) in self.free.iter().enumerate() {
            let (s, l) = slot.get();
            if l == 0 {
                continue;
            }
            let pad = (align - (addr.wrapping_add(s) % align)) % align;
            if pad.checked_add(bytes).is_some_and(|need| need <= l) && best.is_none_or(|(_, _, bl)| l < bl) {
                best = Some((k, pad, l));
            }
        }
        let (k, pad, _) = best?;
        let (s, l) = self.free[k].get();
        let used = pad + bytes;
        self.free[k].set((s + used, l - used));
        // SAFETY: `[s + pad, s + pad + bytes)` lies inside the remembered
        // block, which is inside the buffer and referred to by nothing.
        Some(unsafe { self.base.add(s + pad) })
    }

    /// Extend the allocation that ends at `end` (one past its last byte) by
    /// `more` bytes when it is the most recent one: the bump pointer simply
    /// moves. `false` when it is not the last, or the buffer has no room.
    fn grow_last(&self, end: *mut u8, more: usize) -> bool {
        if self.top_down {
            return false;
        }
        let head = self.head.get();
        if end as usize != (self.base as usize).wrapping_add(head) {
            return false;
        }
        match head.checked_add(more) {
            Some(n) if n <= self.far_start() => {
                self.head.set(n);
                true
            }
            _ => false,
        }
    }

    /// Move the bump pointer back to `mark` (an earlier [`Arena::used`]),
    /// forgetting every allocation made after it, and any remembered free
    /// block above it.
    ///
    /// # Safety
    /// Nothing allocated after `mark` may be read or written again: every
    /// reference into that range is dangling once this returns. The caller
    /// proves it by having copied out what it keeps (see
    /// `lower::relocate`) and dropping the originals.
    pub unsafe fn reset_to(&self, mark: usize) {
        debug_assert!(!self.top_down, "reset_to is the scratch's; a top-down arena has no such mark");
        if self.top_down || mark > self.head.get() {
            return;
        }
        self.peak.set(self.peak());
        for slot in &self.free {
            if slot.get().0 >= mark {
                slot.set((0, 0));
            }
        }
        self.head.set(mark);
    }

    /// [`Arena::reset_to`] `mark`, keeping one slice: `s`, when it was
    /// allocated after `mark`, is moved down to the first place at or above
    /// `mark` aligned for `T`, and everything else allocated after `mark`
    /// is given back. A pass whose only result is `s` leaves just `s`
    /// behind, not its working tables (the V3D's register allocation and
    /// list orders, `v3d::chain::walk`). `s` itself when it lies below
    /// `mark` (a remembered free block), after the reset; when it is not
    /// this arena's, nothing is changed.
    ///
    /// # Safety
    /// As [`Arena::reset_to`]: nothing allocated after `mark` may be read
    /// or written again, `s` included (the returned slice replaces it).
    pub unsafe fn keep_only<T: Copy>(&self, mark: usize, s: &'a [T]) -> &'a [T] {
        let head = self.head.get();
        let bytes = core::mem::size_of_val(s);
        let start = (s.as_ptr() as usize).wrapping_sub(self.base as usize);
        if self.top_down || mark > head {
            return s;
        }
        if bytes == 0 || start.checked_add(bytes).is_some_and(|e| e <= mark) {
            // SAFETY: the caller's contract; `s` is not above `mark`.
            unsafe { self.reset_to(mark) };
            return s;
        }
        if start < mark || start.checked_add(bytes).is_none_or(|e| e > head) {
            return s;
        }
        let addr = self.base as usize;
        let pad = (align_of::<T>() - (addr.wrapping_add(mark) % align_of::<T>())) % align_of::<T>();
        /* `s` is aligned and starts at or above `mark`, so the first aligned
         * place at or above `mark` is at or below it */
        let dst = mark + pad;
        debug_assert!(dst <= start);
        // SAFETY: the caller's contract makes `[mark, head)` dead but for
        // `s`, which the reset below does not touch (it moves the pointer
        // and forgets free blocks, nothing else).
        unsafe { self.reset_to(mark) };
        // SAFETY: both ranges are inside the buffer (`dst + bytes <=
        // start + bytes <= head`); `copy` allows them to overlap.
        unsafe { core::ptr::copy(self.base.add(start), self.base.add(dst), bytes) };
        self.head.set(dst + bytes);
        // SAFETY: `[dst, dst + bytes)` now holds `s`'s elements, aligned for
        // `T`, and is handed out (below the bump pointer) to no one else.
        unsafe { slice::from_raw_parts(self.base.add(dst) as *const T, s.len()) }
    }

    /// Forget the remembered free blocks at or above `mark`, and cut a
    /// block that crosses `mark` back to below it: what
    /// [`Arena::pack_above`] is about to overwrite must not be handed out
    /// meanwhile (the list of blocks it moves is allocated after this).
    pub fn forget_free_from(&self, mark: usize) {
        for slot in &self.free {
            let (s, l) = slot.get();
            if s >= mark {
                slot.set((0, 0));
            } else if s + l > mark {
                slot.set((s, mark - s));
            }
        }
    }

    /// The offset of `p` from the buffer's start when it points at a byte
    /// handed out at or above `mark`, else None (below `mark`, a remembered
    /// free block's, another buffer's or a static's).
    pub fn offset_above(&self, mark: usize, p: *const u8) -> Option<usize> {
        let off = (p as usize).wrapping_sub(self.base as usize);
        (!self.top_down && off >= mark && off < self.head.get()).then_some(off)
    }

    /// The address of offset `off` of the buffer (a [`Kept::to`]).
    pub fn at(&self, off: usize) -> *mut u8 {
        self.base.wrapping_add(off)
    }

    /// Move the blocks `kept` names down to `mark`, packed in their order in
    /// the buffer, and return where the last one ends: the caller then
    /// points its references at the blocks' new places ([`Kept::to`]) and
    /// gives back everything above with [`Arena::reset_to`] that end.
    ///
    /// A block that starts below `mark` stays where it is (`to` is `at`);
    /// one that also ends above `mark` (a vector that grew in place across
    /// it) keeps its bytes, and the blocks above are packed after it.
    /// Blocks that overlap (two names in one string) move as one. Each
    /// block keeps its address modulo 16, so every alignment up to 16 holds.
    /// `kept` is sorted by `at`.
    ///
    /// # Safety
    /// Every byte at or above `mark` that is not in a block of `kept`, and
    /// not `kept` itself, is dead: nothing reads it again. `kept` lies
    /// below `mark` or above every block it names, [`Arena::forget_free_from`]
    /// `mark` was called before it was allocated, and the blocks are inside
    /// `[0, used())`.
    pub unsafe fn pack_above(&self, mark: usize, kept: &mut [Kept]) -> usize {
        kept.sort_unstable_by_key(|k| k.at);
        let mut cursor = mark;
        for k in kept.iter_mut().filter(|k| k.at < mark) {
            k.to = k.at;
            cursor = cursor.max(k.at + k.reserved);
        }
        /* the current run of overlapping blocks: [from, end) moves to `to` */
        let mut run: Option<(usize, usize, usize)> = None;
        let flush = |r: Option<(usize, usize, usize)>| {
            if let Some((from, end, to)) = r {
                // SAFETY: `[to, to + end - from)` lies at or below
                // `[from, end)` and at or above `mark`, and every byte there
                // is dead or the run's own (`copy` allows the overlap); the
                // runs are moved in order, so no run's source is written
                // before it moves.
                unsafe { core::ptr::copy(self.base.add(from), self.base.add(to), end - from) };
            }
        };
        for k in kept.iter_mut().filter(|k| k.at >= mark) {
            match run {
                Some((from, end, to)) if k.at < end => {
                    k.to = to + (k.at - from);
                    run = Some((from, end.max(k.at + k.room), to));
                }
                _ => {
                    if let Some((from, end, to)) = run {
                        flush(run);
                        cursor = to + (end - from);
                    }
                    let to = cursor + ((k.at % 16 + 16 - cursor % 16) % 16);
                    debug_assert!(to <= k.at);
                    k.to = to;
                    run = Some((k.at, k.at + k.room, to));
                }
            }
        }
        if let Some((from, end, to)) = run {
            flush(run);
            cursor = to + (end - from);
        }
        cursor
    }

    /// Fill `[from, used())` with `byte`: a test's way of making a stale
    /// reference into memory given back by [`Arena::reset_to`] read
    /// garbage instead of the value it used to hold.
    #[cfg(test)]
    pub fn poison_above(&self, from: usize, to: usize, byte: u8) {
        let to = to.min(self.len);
        if from < to {
            // SAFETY: `[from, to)` is inside the buffer, and the caller
            // says nothing live is there.
            unsafe { core::ptr::write_bytes(self.base.add(from), byte, to - from) };
        }
    }

    /// Give back the allocation `[ptr, ptr + bytes)` when it is the most
    /// recent one; `false` (and nothing happens) when it is not.
    fn release_last(&self, ptr: *mut u8, bytes: usize) -> bool {
        let head = self.head.get();
        let start = (ptr as usize).wrapping_sub(self.base as usize);
        if self.top_down {
            /* The latest allocation is the lowest: it starts where the
             * handed-out bytes do. Its alignment padding above it stays
             * handed out, as an upward arena's padding below does. */
            if start != self.len.wrapping_sub(head) || start.checked_add(bytes).is_none_or(|e| e > self.len) {
                return false;
            }
            self.peak.set(self.peak());
            self.head.set(self.len - (start + bytes));
            return true;
        }
        if start.checked_add(bytes) != Some(head) || start > head {
            return false;
        }
        self.peak.set(self.peak());
        self.head.set(start);
        true
    }

    /// The start of `bytes` bytes at `align` that end at or below `end`
    /// (an offset), and start at or above the bump pointer: the far-end
    /// region's place when it holds them. None when they do not fit.
    fn far_place(&self, end: usize, bytes: usize, align: usize) -> Option<usize> {
        let addr = self.base as usize;
        let lowest = end.checked_sub(bytes)?;
        let start = lowest.checked_sub(addr.wrapping_add(lowest) % align)?;
        (start >= self.head.get()).then_some(start)
    }

    /// Raw bytes, aligned for `T`, without initialising them.
    fn raw(&self, bytes: usize, align: usize) -> Result<*mut u8, ArenaError> {
        if let Some(p) = self.take_free(bytes, align) {
            return Ok(p);
        }
        let head = self.head.get();
        let addr = self.base as usize;
        if self.top_down {
            /* Below everything handed out, aligned down on the address. */
            let top = self.len - head;
            let Some(lowest) = top.checked_sub(bytes) else {
                return Err(ArenaError::OutOfScratch);
            };
            let Some(start) = lowest.checked_sub(addr.wrapping_add(lowest) % align) else {
                return Err(ArenaError::OutOfScratch);
            };
            self.head.set(self.len - start);
            // SAFETY: `start + bytes <= top <= self.len`, so the range is
            // inside the buffer, below every byte handed out before.
            return Ok(unsafe { self.base.add(start) });
        }
        /* Align relative to the buffer's start AND to the pointer itself: the
         * caller's buffer need not be aligned for T. */
        let pad = (align - (addr.wrapping_add(head) % align)) % align;
        let start = head.checked_add(pad).ok_or(ArenaError::OutOfScratch)?;
        let end = start.checked_add(bytes).ok_or(ArenaError::OutOfScratch)?;
        if end > self.far_start() {
            return Err(ArenaError::OutOfScratch);
        }
        self.head.set(end);
        // SAFETY: `start + bytes <= self.far_start() <= self.len`, so the
        // range is inside the buffer and below the far-end region, and the
        // bump pointer never hands the same byte out twice.
        Ok(unsafe { self.base.add(start) })
    }

    /// An uninitialised slice of `n` `T`s.
    ///
    /// # Safety
    /// The caller writes every element before reading any of it.
    unsafe fn alloc_uninit<T: Copy>(&self, n: usize) -> Result<&'a mut [T], ArenaError> {
        if n == 0 {
            return Ok(&mut []);
        }
        let bytes = size_of::<T>().checked_mul(n).ok_or(ArenaError::OutOfScratch)?;
        let p = self.raw(bytes, align_of::<T>())? as *mut T;
        // SAFETY: `p` is a fresh, correctly aligned region of `n * size_of::<T>()`
        // bytes that no other reference points into, and the caller's contract
        // is to initialise it. Its lifetime is the arena's buffer borrow.
        Ok(unsafe { slice::from_raw_parts_mut(p, n) })
    }

    /// `n` copies of `v`.
    pub fn alloc_filled<T: Copy>(&self, n: usize, v: T) -> Result<&'a mut [T], ArenaError> {
        // SAFETY: every element is written by the loop below before return.
        let s = unsafe { self.alloc_uninit::<T>(n) }?;
        for e in s.iter_mut() {
            *e = v;
        }
        Ok(s)
    }

    /// A copy of `src` inside the arena.
    pub fn alloc_copy<T: Copy>(&self, src: &[T]) -> Result<&'a mut [T], ArenaError> {
        // SAFETY: the copy below writes every element before return.
        let s = unsafe { self.alloc_uninit::<T>(src.len()) }?;
        s.copy_from_slice(src);
        Ok(s)
    }

    /// A copy of `src` as arena bytes, returned as `&str`.
    pub fn alloc_str(&self, src: &str) -> Result<&'a str, ArenaError> {
        let b = self.alloc_copy(src.as_bytes())?;
        // SAFETY: `b` is a byte-for-byte copy of a `&str`, so it is UTF-8.
        Ok(unsafe { core::str::from_utf8_unchecked(b) })
    }
}

/// A block [`Arena::pack_above`] moves: its offset `at` in the buffer,
/// the `bytes` that are kept, the `reserved` bytes it holds where it is
/// (a vector's capacity, which a block below the mark keeps), the `room`
/// it takes where it goes (from `bytes` to `reserved`), and the offset `to`
/// it went to. `id` is the caller's, to find it again.
#[derive(Clone, Copy, Debug, Default)]
pub struct Kept {
    pub at: usize,
    pub bytes: usize,
    pub reserved: usize,
    pub room: usize,
    pub to: usize,
    pub id: u32,
}

/// A growable vector in an [`Arena`].
///
/// Growth reallocates at the arena's top and copies, which wastes the old
/// block -- a bump allocator cannot reuse it. That is deliberate: a compiler
/// pass is short-lived and the waste is bounded by the final size, while the
/// alternative (counting every list before building it) doubles the parser.
/// `with_capacity` avoids the copies where the count is known.
pub struct AVec<'a, T: Copy> {
    ptr: *mut T,
    len: usize,
    cap: usize,
    _m: PhantomData<&'a mut [T]>,
}

impl<'a, T: Copy> AVec<'a, T> {
    /// An empty vector that has not allocated yet.
    pub fn new() -> AVec<'a, T> {
        AVec { ptr: core::ptr::NonNull::<T>::dangling().as_ptr(), len: 0, cap: 0, _m: PhantomData }
    }

    /// An empty vector with room for `cap` elements already reserved.
    pub fn with_capacity(a: &Arena<'a>, cap: usize) -> Result<AVec<'a, T>, ArenaError> {
        let mut v = AVec::new();
        v.reserve(a, cap)?;
        Ok(v)
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The buffer's address and capacity, to tell whether it moved.
    pub fn raw(&self) -> (usize, usize) {
        (self.ptr as usize, self.cap)
    }

    /// The vector's buffer as [`Arena::pack_above`] takes it: the elements'
    /// bytes kept, the capacity's bytes held, and the room it takes when it
    /// moves: its length and a quarter of it more, so that a pass that adds
    /// a few elements grows it in place, but never more than it holds now
    /// (the slack a doubling left goes back). None with no buffer, and for
    /// the far-end vector ([`AVec::to_far_end`]), which stays where it is.
    pub fn block(&self, a: &Arena<'a>, id: u32) -> Option<Kept> {
        if self.cap == 0 || size_of::<T>() == 0 || self.is_far(a) {
            return None;
        }
        let at = (self.ptr as usize).wrapping_sub(a.base as usize);
        if at >= a.len {
            return None;
        }
        let room = self.cap.min(self.len + self.len / 4);
        let (bytes, reserved) = (self.len * size_of::<T>(), self.cap * size_of::<T>());
        Some(Kept { at, bytes, reserved, room: room * size_of::<T>(), to: at, id })
    }

    /// The vector after [`Arena::pack_above`] moved its block `k`: at its
    /// new place with the room the block took there, as it was when it
    /// stayed below the mark.
    ///
    /// # Safety
    /// `k` is this vector's block, moved by `a.pack_above` with the mark
    /// `mark`, and nothing has been allocated since.
    pub unsafe fn relocated(&mut self, a: &Arena<'a>, mark: usize, k: &Kept) {
        if k.at < mark {
            return;
        }
        if self.len == 0 {
            *self = AVec::new();
            return;
        }
        self.ptr = a.at(k.to) as *mut T;
        self.cap = k.room / size_of::<T>();
    }

    /// Whether this is the vector that holds `a`'s far-end region
    /// ([`AVec::to_far_end`]).
    pub fn is_far(&self, a: &Arena<'a>) -> bool {
        a.far.get() != 0 && self.cap > 0 && self.ptr as usize == (a.base as usize).wrapping_add(a.far_start())
    }

    /// The capacity of the far-end region for `n` elements and room to
    /// grow: a quarter more, and no more than [`FAR_ROOM`] bytes of it.
    /// `T` has a size.
    fn far_cap(n: usize) -> usize {
        n + (n / 4).min(FAR_ROOM / size_of::<T>())
    }

    /// Move the vector to the end of `a`'s buffer, where it grows
    /// downwards in place: a table that grows while other allocations are
    /// made after it (a translation's instruction table) then leaves no
    /// old buffer behind at each doubling. One vector at a time holds the
    /// region: `false`, and nothing changes, when another does (or the
    /// arena is top-down, or `T` has no size). [`AVec::block`] leaves the
    /// vector out, so [`Arena::pack_above`] does not move it;
    /// [`AVec::from_far_end`] gives the region back. Of the room a vector
    /// brings that it does not fill, it keeps [`AVec::far_cap`]'s at most.
    pub fn to_far_end(&mut self, a: &Arena<'a>) -> Result<bool, ArenaError> {
        if a.top_down || a.far.get() != 0 || size_of::<T>() == 0 {
            return Ok(false);
        }
        let cap = self.cap.min(Self::far_cap(self.len)).max(8);
        let Some(start) = a.far_place(a.end(), cap * size_of::<T>(), align_of::<T>()) else {
            return Err(ArenaError::OutOfScratch);
        };
        let p = a.base.wrapping_add(start) as *mut T;
        // SAFETY: `[start, start + cap * size)` lies in the buffer above
        // everything handed out from `head` (far_place), aligned for `T`,
        // and is no one else's; the vector's own `[0, len)` is copied in.
        unsafe { core::ptr::copy_nonoverlapping(self.ptr, p, self.len) };
        a.far.set(a.end() - start);
        if self.cap > 0 {
            a.recycle(self.ptr as *mut u8, self.cap * size_of::<T>());
        }
        self.ptr = p;
        self.cap = cap;
        Ok(true)
    }

    /// Give the far-end region back: the vector moves to a block from the
    /// bump pointer, with room for its length and a quarter more (as
    /// [`AVec::block`] packs a table). The quarter is not cut to
    /// [`FAR_ROOM`] here: a vector that outgrows its room among other
    /// allocations doubles and moves, which takes more than the quarter.
    /// Nothing happens when it does not hold the region. The caller does this where little is allocated,
    /// after packing (`Shader::compact`), since for a moment the vector is
    /// in both places.
    pub fn from_far_end(&mut self, a: &Arena<'a>) -> Result<(), ArenaError> {
        if !self.is_far(a) {
            return Ok(());
        }
        let cap = (self.len + self.len / 4).max(8);
        // SAFETY: the copy below initialises `[0, len)`; the rest is not read.
        let fresh = unsafe { a.alloc_uninit::<T>(cap) }?;
        fresh[..self.len].copy_from_slice(self.as_slice());
        a.peak.set(a.peak());
        a.far.set(0);
        self.ptr = fresh.as_mut_ptr();
        self.cap = cap;
        Ok(())
    }

    /// Drop the elements from `len` on (nothing happens when the vector is
    /// no longer). The buffer keeps its capacity: [`AVec::block`] and
    /// [`AVec::fit_far`] give the slack back.
    pub fn truncate(&mut self, len: usize) {
        self.len = self.len.min(len);
    }

    /// Shrink the far-end region to the vector's length and the room a
    /// growth leaves ([`AVec::far_cap`]), when the vector holds the region
    /// and holds more than that: the elements move up to the buffer's end,
    /// and the bytes below them go back to the bump pointer's side. For a
    /// table whose entries were dropped ([`AVec::truncate`]); the region
    /// otherwise only grows.
    pub fn fit_far(&mut self, a: &Arena<'a>) {
        if !self.is_far(a) {
            return;
        }
        let cap = Self::far_cap(self.len).max(8);
        if cap >= self.cap {
            return;
        }
        let Some(start) = a.far_place(a.end(), cap * size_of::<T>(), align_of::<T>()) else { return };
        if start <= a.far_start() {
            return;
        }
        let p = a.base.wrapping_add(start) as *mut T;
        // SAFETY: `[start, start + cap * size)` lies inside the region the
        // vector holds (`start` is above the region's start, and it ends at
        // or below the buffer's end); the elements move up within it
        // (`copy` allows the overlap).
        unsafe { core::ptr::copy(self.ptr, p, self.len) };
        a.peak.set(a.peak());
        a.far.set(a.end() - start);
        self.ptr = p;
        self.cap = cap;
    }

    /// Room for `extra` more elements without another copy.
    pub fn reserve(&mut self, a: &Arena<'a>, extra: usize) -> Result<(), ArenaError> {
        let want = self.len.checked_add(extra).ok_or(ArenaError::OutOfScratch)?;
        if want <= self.cap {
            return Ok(());
        }
        let cap = want.max(self.cap * 2).max(8);
        /* The far-end vector grows downwards where it is: its elements
         * move down within the region, which takes the room below it. It
         * leaves no old buffer behind, so it grows by a quarter and by
         * FAR_ROOM at most, not by doubling: its slack is what it holds
         * that nothing uses */
        if self.is_far(a) {
            let cap = want.max(Self::far_cap(self.cap)).max(8);
            let end = a.far_start() + self.cap * size_of::<T>();
            let start = a.far_place(end, cap * size_of::<T>(), align_of::<T>()).ok_or(ArenaError::OutOfScratch)?;
            let p = a.base.wrapping_add(start) as *mut T;
            // SAFETY: `[start, end)` is in the buffer above everything
            // handed out from `head` (far_place) and is the region's or
            // free; the elements move down within it (`copy` allows the
            // overlap).
            unsafe { core::ptr::copy(self.ptr, p, self.len) };
            a.far.set(a.far.get() + (a.far_start() - start));
            self.ptr = p;
            self.cap = cap;
            return Ok(());
        }
        /* The vector is the arena's most recent allocation: grow it where it
         * is. A bump arena cannot free the old buffer of a move, so a vector
         * that doubles by moving leaves as much behind as it keeps. */
        if self.cap > 0 && size_of::<T>() > 0 {
            // SAFETY: `ptr + cap` is one past the end of this vector's own
            // allocation, which lies inside the arena's buffer.
            let end = unsafe { self.ptr.add(self.cap) } as *mut u8;
            if a.grow_last(end, (cap - self.cap) * size_of::<T>()) {
                self.cap = cap;
                return Ok(());
            }
        }
        // SAFETY: the copy below initialises `[0, len)`; the rest stays
        // uninitialised and is never read, because `as_slice` stops at `len`.
        let fresh = unsafe { a.alloc_uninit::<T>(cap) }?;
        fresh[..self.len].copy_from_slice(self.as_slice());
        a.abandoned.set(a.abandoned.get() + self.cap * size_of::<T>());
        /* Nothing refers to the old buffer: the vector is its only owner,
         * and every borrow of its elements ended before this `&mut self`
         * call. */
        if self.cap > 0 {
            a.recycle(self.ptr as *mut u8, self.cap * size_of::<T>());
        }
        self.ptr = fresh.as_mut_ptr();
        self.cap = cap;
        Ok(())
    }

    /// Drop the vector and give its buffer back to the arena, which is
    /// possible only while it is the arena's most recent allocation (a
    /// scratch list consumed before anything else was allocated). Otherwise
    /// the bytes stay where they are, as they always did.
    pub fn release(self, a: &Arena<'a>) {
        if self.is_far(a) {
            /* the far-end region goes back whole */
            a.peak.set(a.peak());
            a.far.set(0);
            return;
        }
        if self.cap > 0 && size_of::<T>() > 0 {
            a.recycle(self.ptr as *mut u8, self.cap * size_of::<T>());
        }
    }

    pub fn push(&mut self, a: &Arena<'a>, v: T) -> Result<(), ArenaError> {
        self.reserve(a, 1)?;
        // SAFETY: `reserve` guarantees `len < cap`, so this element is inside
        // the allocation.
        unsafe { self.ptr.add(self.len).write(v) };
        self.len += 1;
        Ok(())
    }

    pub fn extend_from_slice(&mut self, a: &Arena<'a>, src: &[T]) -> Result<(), ArenaError> {
        self.reserve(a, src.len())?;
        // SAFETY: `reserve` made room for `src.len()` elements at `len`.
        unsafe { slice::from_raw_parts_mut(self.ptr.add(self.len), src.len()) }.copy_from_slice(src);
        self.len += src.len();
        Ok(())
    }

    pub fn pop(&mut self) -> Option<T> {
        if self.len == 0 {
            return None;
        }
        self.len -= 1;
        // SAFETY: index `len` was initialised by the `push` that wrote it.
        Some(unsafe { self.ptr.add(self.len).read() })
    }

    pub fn as_slice(&self) -> &[T] {
        // SAFETY: `[0, len)` was initialised by the pushes that grew it, and
        // the allocation is alive for the arena's lifetime.
        unsafe { slice::from_raw_parts(self.ptr, self.len) }
    }

    pub fn as_mut_slice(&mut self) -> &mut [T] {
        // SAFETY: as in `as_slice`; `&mut self` makes the borrow exclusive.
        unsafe { slice::from_raw_parts_mut(self.ptr, self.len) }
    }

    /// The finished contents, borrowed for the arena's lifetime.
    pub fn into_slice(self) -> &'a [T] {
        // SAFETY: as in `as_slice`. `self` is consumed, so no other reference
        // to the elements survives this call.
        unsafe { slice::from_raw_parts(self.ptr, self.len) }
    }

    /// [`AVec::into_slice`], giving the capacity the vector did not fill
    /// back to `a` (the bump pointer when the buffer is the latest
    /// allocation, else a remembered free block): for a list that is one
    /// of many built by doubling and kept, whose slack would otherwise
    /// stay allocated as long as the lists do.
    pub fn into_fit(self, a: &Arena<'a>) -> &'a [T] {
        let slack = (self.cap - self.len) * size_of::<T>();
        if slack > 0 && !self.is_far(a) {
            // SAFETY: `[ptr + len, ptr + cap)` is the vector's own
            // allocation past its elements, which nothing refers to once
            // the vector is consumed.
            a.recycle(unsafe { self.ptr.add(self.len) } as *mut u8, slack);
        }
        self.into_slice()
    }
}

impl<T: Copy> Default for AVec<'_, T> {
    fn default() -> Self {
        AVec::new()
    }
}

impl<T: Copy> core::ops::Index<usize> for AVec<'_, T> {
    type Output = T;
    fn index(&self, i: usize) -> &T {
        &self.as_slice()[i]
    }
}

impl<T: Copy> core::ops::IndexMut<usize> for AVec<'_, T> {
    fn index_mut(&mut self, i: usize) -> &mut T {
        &mut self.as_mut_slice()[i]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A room given back with what its own arenas held raises the peak by
    /// that much and leaves the arena as it was before the room.
    #[test]
    fn a_room_counts_what_it_held() {
        let mut mem = [0u8; 1024];
        let a = Arena::new(&mut mem);
        let kept = a.alloc_filled(100, 1u8).expect("room");
        let room = a.rest().expect("room");
        assert_eq!((room.len(), a.left()), (920, 4), "whole 8 bytes of it");
        assert!(room.iter().all(|&b| b == 0xa5), "a host test's room holds no zeros");
        let used = {
            let own = Arena::new(&mut room[..]);
            own.alloc_filled(40, 2u8).expect("room");
            own.peak()
        };
        // SAFETY: nothing refers to `room` any more.
        unsafe { a.give_back_room(room, used) };
        assert_eq!((used, a.used(), a.peak()), (40, 100, 140));
        assert!(kept.iter().all(|&b| b == 1));
    }

    /// Every byte `rest` hands out over a buffer reads as the fill, whatever
    /// was written there since the last one and by whom. The buffer is long
    /// enough for the kernel's record of the written pages ([`poison`]).
    #[test]
    fn scratch_nothing_wrote_reads_as_the_fill_after_a_larger_compile() {
        const LEN: usize = 8 << 20;
        fn check(buf: &mut [u8], after: &str) {
            let a = Arena::new(buf);
            let room = a.rest().expect("room");
            let bad = room.iter().position(|&b| b != 0xa5);
            assert_eq!((room.len(), bad), (LEN & !7, None), "after {after}");
        }
        let mut buf = std::vec![0u8; LEN];
        check(&mut buf, "nothing: zeros");
        check(&mut buf, "a fill");

        /* a compile that uses most of the room, then smaller ones */
        for used in [LEN - 4096, 3 << 20, 100, 1] {
            let a = Arena::new(&mut buf);
            let room = a.rest().expect("room");
            Arena::new(&mut room[..]).alloc_filled(used, 1u8).expect("room");
            // SAFETY: nothing refers to `room` any more.
            unsafe { a.give_back_room(room, used) };
            let again = a.rest().expect("room");
            assert!(again.iter().all(|&b| b == 0xa5), "the same arena, after {used} bytes");
            again[again.len() / 2] = 2;
            // SAFETY: as above.
            unsafe { a.give_back(again) };
            check(&mut buf, "a compile in a room given back");
        }

        /* both ends of a room, and arenas nested in it */
        {
            let a = Arena::new(&mut buf);
            let own = Arena::new(a.rest().expect("room"));
            let mut far: AVec<u32> = AVec::new();
            assert!(far.to_far_end(&own).expect("room"));
            for i in 0..5000 {
                far.push(&own, i).expect("room");
            }
            let down = Arena::new_top_down(own.rest().expect("room"));
            down.alloc_filled(70_000, 3u8).expect("room");
            Arena::new(down.rest().expect("room")).alloc_filled(70_000, 4u8).expect("room");
        }
        check(&mut buf, "nested arenas from both ends");
        Arena::new(&mut buf).park(&[5u8; 9000]).expect("room");
        check(&mut buf, "a parked result");

        /* its owner's writes, with no arena: a byte here and there, more
         * separate pages than one scan names, and all of it */
        for at in [0, 1, 4095, 4096, LEN / 2 + 7, LEN - 1] {
            buf[at] = 0;
            check(&mut buf, "one byte");
        }
        buf.iter_mut().step_by(3 * 4096).for_each(|b| *b = 6);
        check(&mut buf, "every third page");
        buf.fill(0);
        check(&mut buf, "zeros");

        /* new buffers, likely at the address of the one before */
        drop(buf);
        for _ in 0..4 {
            check(&mut std::vec![0u8; LEN], "a new buffer");
        }
    }

    /// Where the kernel records the writes, a fill writes the written pages
    /// and the few bytes at the ends that share a page with others: not the
    /// whole buffer.
    #[test]
    #[cfg(all(target_os = "linux", target_env = "gnu", any(target_arch = "x86_64", target_arch = "aarch64")))]
    fn a_second_fill_writes_only_what_was_written() {
        const LEN: usize = 8 << 20;
        let mut buf = std::vec![0u8; LEN];
        assert_eq!(poison::written::refill(&mut buf), None, "a new buffer is filled whole");
        poison::fill(&mut buf);
        let Some(first) = poison::written::refill(&mut buf) else {
            std::println!("this kernel does not record writes: every fill is whole");
            return;
        };
        assert_eq!(first, LEN, "no write was recorded before");
        let ends = poison::written::refill(&mut buf).expect("as before");
        assert!(ends < 128 << 10, "{ends} bytes with nothing written");
        buf[LEN / 2] = 0;
        let one = poison::written::refill(&mut buf).expect("as before");
        assert!(one > ends && one <= ends + (2 << 20), "{one} bytes with one page written, {ends} with none");
        assert!(buf.iter().all(|&b| b == 0xa5));
    }

    #[test]
    fn allocations_are_aligned_and_disjoint() {
        /* A deliberately misaligned view of the buffer: the caller's scratch
         * need not be aligned for anything we put in it. */
        let mut buf = [0u8; 1024];
        let a = Arena::new(&mut buf[1..]);
        let x = a.alloc_filled::<u32>(3, 7).expect("u32s");
        let y = a.alloc_copy::<u64>(&[1, 2]).expect("u64s");
        assert_eq!(x.as_ptr() as usize % align_of::<u32>(), 0, "u32 slice is aligned");
        assert_eq!(y.as_ptr() as usize % align_of::<u64>(), 0, "u64 slice is aligned");
        assert_eq!(x, [7, 7, 7]);
        assert_eq!(y, [1, 2]);
        let xr = x.as_ptr() as usize..x.as_ptr() as usize + 12;
        assert!(!xr.contains(&(y.as_ptr() as usize)), "the two allocations do not overlap");
    }

    /// A far-end vector whose elements were dropped gives the region's
    /// slack back and keeps the elements left; it still grows where it is.
    #[test]
    fn fit_far_gives_a_truncated_far_end_vector_s_room_back() {
        let mut buf = std::vec![0u8; 4096];
        let a = Arena::new(&mut buf[..]);
        let mut v: AVec<u32> = AVec::new();
        assert!(v.to_far_end(&a).expect("the far end is free"));
        for i in 0..200 {
            v.push(&a, i).expect("room");
        }
        let full = a.left();
        v.truncate(10);
        v.fit_far(&a);
        assert!(v.is_far(&a), "still the far end's");
        assert!(a.left() >= full + 180 * 4, "the dropped elements' room is back: {} then {}", full, a.left());
        assert_eq!(v.as_slice(), [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
        assert!(a.peak() >= 200 * 4, "the peak keeps what the region held");
        for i in 10..40 {
            v.push(&a, i).expect("room");
        }
        assert_eq!(v.len(), 40);
        assert!(v.as_slice().iter().copied().eq(0..40));
        /* a longer truncate, and a vector not at the far end, change nothing */
        v.truncate(100);
        assert_eq!(v.len(), 40);
        let mut w: AVec<u8> = AVec::new();
        w.push(&a, 1).expect("room");
        let used = a.used();
        w.fit_far(&a);
        assert_eq!((a.used(), w.as_slice()), (used, &[1u8][..]));
    }

    /// However long the far-end vector is, it holds at most [`FAR_ROOM`]
    /// bytes that nothing uses: after a growth, after `fit_far`, and when a
    /// vector that doubled moves there. A growth still adds a quarter or
    /// that much, so the elements are not moved at every push. Revert check:
    /// a plain quarter in `reserve` or in `fit_far`, or the whole capacity
    /// kept in `to_far_end`, fails its step.
    #[test]
    fn the_far_end_vector_s_unused_room_is_bounded() {
        type Entry = [u64; 7];
        const SIZE: usize = size_of::<Entry>();
        let unused = |v: &AVec<Entry>| (v.raw().1 - v.len()) * SIZE;
        let mut buf = std::vec![0u8; 4 << 20];
        let a = Arena::new(&mut buf[..]);
        let mut v: AVec<Entry> = AVec::new();
        assert!(v.to_far_end(&a).expect("the far end is free"));
        for i in 0..20_000u64 {
            let before = v.raw().1;
            v.push(&a, [i; 7]).expect("room");
            assert!(unused(&v) <= FAR_ROOM, "{} bytes unused at {} entries", unused(&v), v.len());
            let (grown, quarter) = (v.raw().1 - before, before / 4);
            assert!(grown == 0 || grown >= quarter.min(FAR_ROOM / SIZE), "{before} entries grew by {grown}");
        }
        assert!(v.as_slice().iter().copied().eq((0..20_000).map(|i| [i; 7])), "every element survived the growth");
        v.truncate(10_000);
        v.fit_far(&a);
        assert!(v.is_far(&a) && unused(&v) <= FAR_ROOM, "{} bytes unused after fit_far", unused(&v));
        assert!(v.as_slice().iter().copied().eq((0..10_000).map(|i| [i; 7])));
        v.release(&a);

        let mut v: AVec<Entry> = AVec::new();
        for i in 0..9_000 {
            v.push(&a, [i; 7]).expect("room");
        }
        assert!(unused(&v) > FAR_ROOM, "it doubled");
        assert!(v.to_far_end(&a).expect("room"));
        assert!(unused(&v) <= FAR_ROOM, "{} bytes unused after the move", unused(&v));
        assert!(v.as_slice().iter().copied().eq((0..9_000).map(|i| [i; 7])));
    }

    /// `into_fit` gives the unused capacity back: to the bump pointer for
    /// the latest allocation, else as a block the next allocation takes.
    #[test]
    fn into_fit_gives_the_unused_capacity_back() {
        let mut buf = std::vec![0u8; 4096];
        let a = Arena::new(&mut buf[..]);
        let mut v: AVec<u32> = AVec::with_capacity(&a, 64).expect("room");
        v.extend_from_slice(&a, &[1, 2, 3]).expect("room");
        let top = a.used();
        let s = v.into_fit(&a);
        assert_eq!(s, [1, 2, 3]);
        assert_eq!(a.used(), top - 61 * 4, "the latest allocation ends at its elements");
        let mut v: AVec<u32> = AVec::with_capacity(&a, 64).expect("room");
        v.extend_from_slice(&a, &[4, 5]).expect("room");
        let _above = a.alloc_filled::<u8>(8, 0).expect("room");
        let top = a.used();
        let s = v.into_fit(&a);
        let reused = a.alloc_filled::<u32>(62, 7).expect("the slack holds it");
        assert_eq!(a.used(), top, "taken from the vector's slack, not from the top");
        assert_eq!(reused.as_ptr() as usize, s.as_ptr() as usize + 8);
        assert_eq!(s, [4, 5]);
    }

    /// A parked result stays whole while everything else goes and comes
    /// again, the far-end region ends below it, and it counts in `left` and
    /// `peak`.
    #[test]
    fn a_parked_result_outlives_a_reset() {
        let mut buf = std::vec![0u8; 4096];
        let a = Arena::new(&mut buf[1..]);
        let one = a.alloc_copy::<u64>(&[1, 2, 3]).expect("room");
        let one = a.park(one).expect("room at the end");
        let two = a.park(a.alloc_copy::<u32>(&[4, 5, 6]).expect("room")).expect("room at the end");
        assert_eq!(one.as_ptr() as usize % align_of::<u64>(), 0, "aligned");
        // SAFETY: only the parked slices are read again.
        unsafe { a.reset_to(0) };
        let left = a.left();
        assert!(left <= a.len - 36, "the parked bytes are not handed out");
        let mut v: AVec<u64> = AVec::new();
        assert!(v.to_far_end(&a).expect("room"));
        assert!(a.park(&[9u8]).is_err(), "not under a far-end vector");
        while v.push(&a, 7).is_ok() {}
        assert!(a.alloc_filled::<u8>(a.left(), 7).is_ok());
        assert_eq!((one, two), (&[1u64, 2, 3][..], &[4u32, 5, 6][..]));
        assert_eq!(a.peak(), a.len, "the parked bytes count");
    }

    /// `keep_only` leaves the kept slice, moved down to the mark, and gives
    /// back the rest; a slice from below the mark stays where it is.
    #[test]
    fn keep_only_moves_the_kept_slice_down_and_gives_back_the_rest() {
        let mut buf = std::vec![0u8; 4096];
        let a = Arena::new(&mut buf[1..]);
        let before = a.alloc_filled::<u8>(3, 1).expect("bytes");
        let mark = a.used();
        let _work = a.alloc_filled::<u64>(40, 5).expect("tables");
        let out = a.alloc_copy::<u32>(&[10, 11, 12, 13]).expect("result");
        let _more = a.alloc_filled::<u8>(100, 6).expect("more");
        // SAFETY: nothing allocated after `mark` but `out` is read again.
        let kept = unsafe { a.keep_only(mark, out) };
        assert_eq!(kept, [10, 11, 12, 13]);
        assert_eq!(kept.as_ptr() as usize % align_of::<u32>(), 0, "aligned");
        assert!(kept.as_ptr() as usize - a.base_addr() < mark + 4, "at the first aligned place above the mark");
        assert_eq!(a.used(), kept.as_ptr() as usize - a.base_addr() + 16, "the rest given back");
        assert_eq!(before, [1, 1, 1]);
        /* an empty result: everything after the mark given back */
        let mark2 = a.used();
        let _w = a.alloc_filled::<u64>(8, 0).expect("tables");
        // SAFETY: as above.
        assert!(unsafe { a.keep_only::<u32>(mark2, &[]) }.is_empty());
        assert_eq!(a.used(), mark2);
    }

    /// A top-down arena hands out the END of its buffer: what it has handed
    /// out is exactly the last `used()` bytes, every allocation aligned,
    /// disjoint and below the one before; full is reported, not a panic.
    #[test]
    fn a_top_down_arena_hands_out_the_end_of_its_buffer() {
        let mut buf = [0u8; 1024];
        let base = buf.as_ptr() as usize + 1;
        let a = Arena::new_top_down(&mut buf[1..]);
        let x = a.alloc_filled::<u32>(3, 7).expect("u32s");
        let y = a.alloc_copy::<u64>(&[1, 2]).expect("u64s");
        let z = a.alloc_str("abc").expect("a str");
        assert_eq!((x.as_ptr() as usize % 4, y.as_ptr() as usize % 8), (0, 0), "aligned");
        assert_eq!((&x[..], &y[..], z), (&[7u32, 7, 7][..], &[1u64, 2][..], "abc"));
        let (xs, ys, zs) = (x.as_ptr() as usize, y.as_ptr() as usize, z.as_ptr() as usize);
        assert!(zs + 3 <= ys && ys + 16 <= xs && xs + 12 <= base + 1023, "each below the one before");
        assert_eq!(zs, base + 1023 - a.used(), "the handed-out bytes are the buffer's last used()");
        /* The latest allocation given back moves the bump pointer back up
         * (release_last's top-down arm; without it the bytes are only
         * remembered as a free block and used() stays). */
        let used = a.used();
        // SAFETY: nothing reads `z` again.
        unsafe { a.give_back(z.as_bytes()) };
        assert_eq!(a.used(), used - 3, "given back at the bottom");
        let full = Arena::new_top_down(&mut buf[..16]);
        assert!(full.alloc_filled::<u32>(4, 0).is_ok(), "16 bytes hold four u32");
        assert_eq!(full.alloc_filled::<u32>(1, 0), Err(ArenaError::OutOfScratch), "the next one does not fit");
        assert_eq!(full.left(), 0);
    }

    /// Top-down, a vector cannot grow in place (its start would move): it
    /// moves, keeps its elements, and its old buffers are recycled without
    /// aliasing, as upward.
    #[test]
    fn a_top_down_vector_grows_by_moving_and_keeps_its_contents() {
        let mut buf = std::vec![0u8; 1 << 20];
        let a = Arena::new_top_down(&mut buf);
        let (mut x, mut y) = (AVec::<u64>::new(), AVec::<u64>::new());
        for i in 0..4000u64 {
            x.push(&a, i).expect("room");
            y.push(&a, !i).expect("room");
        }
        let small = a.alloc_filled(4, 9u64).expect("room");
        assert!(x.as_slice().iter().copied().eq(0..4000), "x kept its elements");
        assert!(y.as_slice().iter().copied().eq((0..4000).map(|i: u64| !i)), "y kept its elements");
        assert_eq!(*small, [9u64; 4]);
        assert!(a.abandoned() > 0, "the vectors moved");
    }

    /// `grow_last` never extends a top-down allocation. Its upward test
    /// (the allocation's end is `base + head`) can hold top-down by
    /// coincidence: 16 bytes then 32 in a 64-byte buffer put the second at
    /// `[16, 48)`, and `head` is 48. Growing it would hand out `[48, 56)`,
    /// which the first allocation owns. Revert check: without the
    /// `top_down` arm of `grow_last` this fails.
    #[test]
    fn a_top_down_allocation_is_never_grown_in_place() {
        let mut buf = [0u8; 64];
        let base = buf.as_ptr() as usize;
        let a = Arena::new_top_down(&mut buf);
        let first = a.alloc_filled::<u8>(16, 1).expect("room");
        let second = a.alloc_filled::<u8>(32, 2).expect("room");
        let end = second.as_ptr() as usize + second.len();
        assert_eq!((end, a.used()), (base + 48, 48), "the coincidence this test is about");
        assert!(!a.grow_last(end as *mut u8, 8), "grown into the first allocation");
        assert_eq!(*first, [1u8; 16]);
    }

    #[test]
    fn a_full_arena_reports_rather_than_panics() {
        let mut buf = [0u8; 16];
        let a = Arena::new(&mut buf);
        assert!(a.alloc_filled::<u32>(4, 0).is_ok(), "16 bytes hold four u32");
        assert_eq!(a.alloc_filled::<u32>(1, 0), Err(ArenaError::OutOfScratch), "the next one does not fit");
        assert_eq!(a.left(), 0);
    }

    #[test]
    fn a_vec_keeps_its_contents_across_growth() {
        let mut buf = [0u8; 4096];
        let a = Arena::new(&mut buf);
        let mut v = AVec::<u32>::new();
        for i in 0..100u32 {
            v.push(&a, i).expect("push");
        }
        assert_eq!(v.len(), 100);
        assert!(v.as_slice().iter().copied().eq(0..100), "growth kept every element in order");
        assert_eq!(v.pop(), Some(99));
        assert_eq!(v.into_slice().len(), 99, "the copies did not lose an element");
    }

    #[test]
    fn a_vec_that_outgrows_the_arena_reports_it() {
        let mut buf = [0u8; 64];
        let a = Arena::new(&mut buf);
        let mut v = AVec::<u32>::new();
        let mut err = None;
        for i in 0..1000u32 {
            if let Err(e) = v.push(&a, i) {
                err = Some(e);
                break;
            }
        }
        assert_eq!(err, Some(ArenaError::OutOfScratch), "growth stops with a reason, not a panic");
    }

    /// A vector growing alone grows where it is: no copy, nothing left
    /// behind. Revert check: drop the `grow_last` arm of `reserve` and the
    /// arena uses about twice the bytes.
    #[test]
    fn a_vector_that_is_the_last_allocation_grows_in_place() {
        let mut buf = std::vec![0u8; 1 << 16];
        let a = Arena::new(&mut buf);
        let mut v = AVec::<u32>::new();
        for i in 0..1000u32 {
            v.push(&a, i).expect("room");
        }
        assert!(v.as_slice().iter().copied().eq(0..1000));
        assert!(a.used() <= 1024 * 4 + 8, "grew in place: {} bytes used", a.used());
        assert_eq!(a.abandoned(), 0);
    }

    /// Two vectors growing in turn: each move leaves its old buffer behind,
    /// and later allocations are carved from those blocks instead of taking
    /// fresh bytes -- without the recycled memory ever aliasing a live
    /// element. Revert check: make `recycle` forget the block and the
    /// small allocations below move `used`.
    #[test]
    fn a_moved_vectors_old_buffer_is_reused_and_never_aliased() {
        let mut buf = std::vec![0u8; 1 << 20];
        let a = Arena::new(&mut buf);
        let (mut x, mut y) = (AVec::<u64>::new(), AVec::<u64>::new());
        for i in 0..4000u64 {
            x.push(&a, i).expect("room");
            y.push(&a, !i).expect("room");
        }
        let before = a.used();
        assert!(a.abandoned() > 30_000, "the two vectors moved: {}", a.abandoned());
        let mut smalls = std::vec::Vec::new();
        for k in 0..500u64 {
            smalls.push(a.alloc_filled(4, k).expect("room"));
        }
        assert_eq!(a.used(), before, "16 KB of small allocations came out of the moved buffers");
        assert!(x.as_slice().iter().copied().eq(0..4000), "x kept its elements");
        assert!(y.as_slice().iter().copied().eq((0..4000).map(|i: u64| !i)), "y kept its elements");
        for (k, s) in smalls.iter().enumerate() {
            assert_eq!(**s, [k as u64; 4], "no two allocations overlap");
        }
    }

    /// The far-end vector grows in place while allocations interleave
    /// from the bump pointer: nothing is abandoned, its elements survive
    /// every growth, the region counts in `peak` and `left`, and
    /// `pack_above` leaves it where it is.
    #[test]
    fn the_far_end_vector_grows_in_place_beside_other_allocations() {
        let mut buf = [0u8; 1 << 15];
        let a = Arena::new(&mut buf[1..]);
        let mut far: AVec<u64> = AVec::new();
        far.push(&a, 7).expect("first");
        assert!(far.to_far_end(&a).expect("room"), "the far end is free");
        assert!(far.is_far(&a));
        let mut other: AVec<u32> = AVec::new();
        for i in 0..600u64 {
            far.push(&a, i).expect("the far vector grows");
            other.push(&a, i as u32).expect("the bump pointer's vector grows");
            let _ = a.alloc_filled::<u8>(3, 1).expect("a small allocation");
        }
        assert!(far.is_far(&a), "growth kept the vector at the far end");
        assert_eq!(far.raw().0 % align_of::<u64>(), 0, "aligned");
        assert_eq!(far.as_slice()[0], 7);
        assert!(far.as_slice()[1..].iter().copied().eq(0..600u64), "every element survived the growth");
        let held = far.raw().1 * size_of::<u64>();
        assert!(a.left() + a.used() + held <= a.len, "the region is not handed out");
        assert!(a.peak() >= a.used() + held, "the region counts in the peak");
        assert!(far.block(&a, 0).is_none(), "pack_above leaves the far vector out");
        /* a second vector cannot take the far end */
        let mut second: AVec<u8> = AVec::new();
        assert!(!second.to_far_end(&a).expect("no error"), "one vector holds the far end at a time");
        /* back to the bump pointer, the region free again */
        let before = far.as_slice().to_vec();
        far.from_far_end(&a).expect("room for the copy");
        assert!(!far.is_far(&a));
        assert_eq!(far.as_slice(), &before[..]);
        assert_eq!(a.left(), a.len - a.used(), "the far end is given back");
        assert!(second.to_far_end(&a).expect("room"), "the far end is free for another vector");
        second.release(&a);
        assert_eq!(a.left(), a.len - a.used(), "release gives the far end back");
    }

    /// The bump pointer and the far end meet: each side's next
    /// allocation that would cross the other is refused, nothing overlaps.
    #[test]
    fn the_far_end_and_the_bump_pointer_do_not_cross() {
        let mut buf = [0u8; 1024];
        let a = Arena::new(&mut buf);
        let mut far: AVec<u32> = AVec::new();
        assert!(far.to_far_end(&a).expect("room"));
        while far.push(&a, 1).is_ok() {
            let _ = a.alloc_filled::<u8>(16, 0);
        }
        let start = far.raw().0 - a.base as usize;
        assert!(a.used() <= start, "the bump pointer stops below the far end");
        assert_eq!(a.alloc_filled::<u8>(start - a.used() + 1, 0), Err(ArenaError::OutOfScratch));
        assert!(far.as_slice().iter().all(|&x| x == 1), "no allocation overwrote the far vector");
    }

    #[test]
    fn strings_are_copied_into_the_arena() {
        let mut buf = [0u8; 64];
        let a = Arena::new(&mut buf);
        let s = a.alloc_str("v_uv").expect("str");
        assert_eq!(s, "v_uv");
        assert!(a.used() >= 4);
    }
}
