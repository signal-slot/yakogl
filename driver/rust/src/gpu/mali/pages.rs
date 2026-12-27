// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The page bookkeeping of a GPU carve-out: which of its pages are in use,
//! and which page starts an allocation. A carve-out is mapped whole once,
//! so an allocation is a run of its pages and nothing else; this module
//! hands runs out first fit and takes them back. It knows no address, no
//! fence and no GPU: the NanoPC-T6's CSF OSAL (board::nanopc_t6_osal) holds
//! a free until its kick completes and then gives the run back here, and the
//! job-manager OSAL of a later stage takes the same type
//! (docs/notes/pre-study-orange-pi-zero-2w.md, "The job-manager kernel
//! side").
//!
//! `WORDS` words of 64 bits: at most `64 * WORDS` pages; the carve-out's
//! page count ([`PageRuns::alloc`]'s `pages`) may be fewer.

/// One bit a page: in use, and the first page of an allocation; every page
/// below `hint` is in use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageRuns<const WORDS: usize> {
    used: [u64; WORDS],
    head: [u64; WORDS],
    hint: usize,
}

fn bit(map: &[u64], i: usize) -> bool {
    map[i / 64] & 1 << (i % 64) != 0
}

fn set(map: &mut [u64], i: usize, on: bool) {
    if on {
        map[i / 64] |= 1 << (i % 64);
    } else {
        map[i / 64] &= !(1 << (i % 64));
    }
}

impl<const WORDS: usize> PageRuns<WORDS> {
    /// No page in use.
    pub const EMPTY: Self = PageRuns { used: [0; WORDS], head: [0; WORDS], hint: 0 };

    /// The most pages the maps hold.
    pub const CAPACITY: usize = 64 * WORDS;

    /// `n` free pages in a row, the lowest such run below `pages` (at most
    /// [`Self::CAPACITY`]): marked in use, its first page a head; the first
    /// page's index. `None` when no run is long enough (nothing changes).
    pub fn alloc(&mut self, pages: usize, n: usize) -> Option<usize> {
        self.alloc_within(pages, n, usize::MAX)
    }

    /// [`Self::alloc`] of a run that lies between two multiples of `span`
    /// pages: programs, on a GPU whose program counter does not carry past
    /// one.
    pub fn alloc_within(&mut self, pages: usize, n: usize, span: usize) -> Option<usize> {
        let pages = pages.min(Self::CAPACITY);
        let mut run = 0;
        let mut i = self.hint;
        while i < pages {
            if i.is_multiple_of(span) {
                run = 0;
            }
            if bit(&self.used, i) {
                run = 0;
            } else {
                run += 1;
                if run == n {
                    let first = i + 1 - n;
                    for p in first..=i {
                        set(&mut self.used, p, true);
                    }
                    set(&mut self.head, first, true);
                    while self.hint < pages && bit(&self.used, self.hint) {
                        self.hint += 1;
                    }
                    return Some(first);
                }
            }
            i += 1;
        }
        None
    }

    /// Whether `first` is the head of an allocation whose `n` pages are all
    /// in use: what a free must name. A page index past the maps is not.
    pub fn is_run(&self, first: usize, n: usize) -> bool {
        first < Self::CAPACITY
            && n <= Self::CAPACITY - first
            && bit(&self.head, first)
            && (first..first + n).all(|p| bit(&self.used, p))
    }

    /// The head mark of `first` taken away, its pages still in use: a free
    /// that is held (a second free of the same run then finds no head).
    pub fn unhead(&mut self, first: usize) {
        set(&mut self.head, first, false);
    }

    /// The `n` pages from `first` free again (and `first` no head).
    pub fn release(&mut self, first: usize, n: usize) {
        for p in first..first + n {
            set(&mut self.used, p, false);
        }
        set(&mut self.head, first, false);
        self.hint = self.hint.min(first);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_are_first_fit_and_come_back() {
        let mut r = PageRuns::<2>::EMPTY;
        assert_eq!(PageRuns::<2>::CAPACITY, 128);
        assert_eq!(r.alloc(100, 3), Some(0));
        assert_eq!(r.alloc(100, 2), Some(3));
        assert!(r.is_run(0, 3) && r.is_run(3, 2));
        assert!(!r.is_run(1, 2), "not a head");
        r.release(0, 3);
        // the hole at 0 takes a run that fits; a longer one goes after
        assert_eq!(r.alloc(100, 4), Some(5));
        assert_eq!(r.alloc(100, 3), Some(0));
        // a run across the word boundary
        assert_eq!(r.alloc(100, 60), Some(9));
        assert!(r.is_run(9, 60));
        // nothing long enough below the page count
        assert_eq!(r.alloc(100, 40), None);
        assert_eq!(r.alloc(200, 40), Some(69), "the count is capped at the maps' 128");
        assert_eq!(r.alloc(200, 40), None);
    }

    #[test]
    fn a_run_within_a_span_does_not_cross_its_multiples() {
        let mut r = PageRuns::<1>::EMPTY;
        assert_eq!(r.alloc(64, 13), Some(0));
        r.release(5, 2);
        // the hole at 5 is too short, 13 to 15 end at the boundary
        assert_eq!(r.alloc_within(64, 4, 16), Some(16));
        assert_eq!(r.alloc_within(64, 3, 16), Some(13));
        assert_eq!(r.alloc_within(64, 16, 16), Some(32));
        assert_eq!(r.alloc_within(64, 17, 16), None, "longer than a span");
        assert_eq!(r.alloc_within(64, 2, 16), Some(5));
        assert_eq!(r.alloc(64, 28), None);
        assert_eq!(r.alloc(64, 12), Some(20), "without a span, across nothing");
    }

    #[test]
    fn a_held_free_loses_its_head_but_keeps_its_pages() {
        let mut r = PageRuns::<1>::EMPTY;
        assert_eq!(r.alloc(64, 2), Some(0));
        r.unhead(0);
        assert!(!r.is_run(0, 2));
        assert_eq!(r.alloc(64, 1), Some(2), "the held pages stay in use");
        r.release(0, 2);
        assert_eq!(r.alloc(64, 2), Some(0));
        assert!(!r.is_run(63, 2) && !r.is_run(64, 1), "past the maps");
    }
}
