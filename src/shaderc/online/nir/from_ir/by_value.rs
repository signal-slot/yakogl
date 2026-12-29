// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The translator's facts about few of the module's values, held by value
//! id in the memory of those few.
//!
//! What most values have is in a table of one entry per value
//! (`Tx::vals`, `Tx::chain`, ..). A matrix product's holder, a nested
//! graft, a saturate and a temporary are had by fewer than one in a hundred,
//! and a table of each was 28 bytes for every value of the module, under
//! the whole walk (docs/notes/mali-shader-nir.md, "The scratch arena").

use super::Chain;
use crate::shaderc::online::arena::{AVec, Arena, ArenaError};

/// A `T` for some of the values: rows sorted by value id, found by binary
/// search.
pub(super) struct ByValue<'a, T: Copy> {
    rows: AVec<'a, (u32, T)>,
}

impl<'a, T: Copy> ByValue<'a, T> {
    pub(super) fn new() -> Self {
        ByValue { rows: AVec::new() }
    }

    fn find(&self, v: usize) -> Result<usize, usize> {
        self.rows.as_slice().binary_search_by(|r| (r.0 as usize).cmp(&v))
    }

    /// What value `v` has, None for nothing.
    pub(super) fn get(&self, v: usize) -> Option<T> {
        self.find(v).ok().map(|k| self.rows[k].1)
    }

    /// Value `v` has `x`, whatever it had.
    pub(super) fn set(&mut self, arena: &Arena<'a>, v: usize, x: T) -> Result<(), ArenaError> {
        match self.find(v) {
            Ok(k) => self.rows[k].1 = x,
            Err(k) => {
                self.rows.push(arena, (v as u32, x))?;
                self.rows.as_mut_slice()[k..].rotate_right(1);
            }
        }
        Ok(())
    }

    /// The rows (value id, what it has), by value id.
    pub(super) fn rows(&self) -> &[(u32, T)] {
        self.rows.as_slice()
    }

    /// What the values have, by value id, to be changed in place.
    pub(super) fn values_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.rows.as_mut_slice().iter_mut().map(|r| &mut r.1)
    }

    /// [`ByValue::get`] in a loop over ascending ids: `next` is the loop's
    /// place in the rows, 0 at its start. Rows may change what they hold
    /// between two calls; none may be added.
    pub(super) fn get_next(&self, next: &mut usize, v: usize) -> Option<T> {
        let rows = self.rows();
        while rows.get(*next).is_some_and(|r| (r.0 as usize) < v) {
            *next += 1;
        }
        rows.get(*next).filter(|r| r.0 as usize == v).map(|r| r.1)
    }

    /// The bytes the rows take in the arena, the room to grow included.
    #[cfg(any(test, feature = "host-test"))]
    pub(super) fn bytes(&self) -> usize {
        self.rows.raw().1 * size_of::<(u32, T)>()
    }
}

/// A value id in three bytes, so that a [`Chain`] of two ids is eight: a
/// stage of more values than [`Id24::COUNT`] is refused before one is made
/// (from_ir/mod.rs `translate`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Id24([u8; 3]);

impl Id24 {
    /// How many ids there are.
    pub(super) const COUNT: usize = 1 << 24;

    pub(super) fn new(v: u32) -> Id24 {
        debug_assert!((v as usize) < Self::COUNT);
        let [a, b, c, _] = v.to_le_bytes();
        Id24([a, b, c])
    }

    pub(super) fn get(self) -> u32 {
        let [a, b, c] = self.0;
        u32::from_le_bytes([a, b, c, 0])
    }
}

/* every value of the module has one */
const _: () = assert!(size_of::<Chain>() == 8);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_found_whatever_the_order_they_came_in() {
        let mut mem = [0u8; 4096];
        let a = Arena::new(&mut mem);
        let mut t = ByValue::new();
        assert_eq!(t.get(0), None);
        for v in [7usize, 3, 40, 0, 12, 3, 39, 41, 1, 2] {
            t.set(&a, v, v as u32 * 10).unwrap();
        }
        t.set(&a, 12, 5).unwrap();
        let rows = [(0, 0), (1, 10), (2, 20), (3, 30), (7, 70), (12, 5), (39, 390), (40, 400), (41, 410)];
        assert_eq!(t.rows(), rows);
        let mut next = 0;
        for v in 0..50 {
            let want = rows.iter().find(|r| r.0 == v as u32).map(|r| r.1);
            assert_eq!(t.get(v), want);
            /* a loop may skip ids */
            if v % 3 != 1 {
                assert_eq!(t.get_next(&mut next, v), want);
            }
        }
    }

    #[test]
    fn an_id_of_three_bytes_is_the_id() {
        for v in [0, 1, 0x1234, 0xab_cdef, Id24::COUNT as u32 - 1] {
            assert_eq!(Id24::new(v).get(), v);
        }
    }
}
