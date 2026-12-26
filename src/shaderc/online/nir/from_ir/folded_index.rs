// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! An element written at an index the front end folded to a constant, as
//! GLSL indexes it at run time.
//!
//! `int i = 4; a[i++] = x;`: the front end knows `i` there and writes the
//! element `a[4]` (lower.rs `plan_indices`), stepping `i` after the value
//! (its read of `i`, `i + 1`, the store to `i`). GLSL evaluates the
//! left-hand side first: `i++`'s value is a copy, `_post_incdec_tmp = i`,
//! before the step `i = i + 1` (Mesa 26.2.1 ast_to_hir.cpp:1104-1118), and
//! the element is `a[_post_incdec_tmp]`, a dereference at the copy's read
//! (glsl_to_nir.cpp:2916-2929), made before the right-hand side
//! (:1918-1919). Mesa's NIR keeps that index a run-time value until
//! `nir_lower_vars_to_ssa` and constant folding resolve it.
//!
//! The origin table records such a store (`Origin::FoldedIndex`, its
//! argument the step's read of `i`): the copy is made at that read, before
//! the step's statement ([`Tx::folded_index_copy`], as statements.rs
//! `Tx::post_copy` makes the copy of an `x++` read as a value), and the
//! store's element is the array's at the copy's read
//! ([`Tx::folded_index_read`], aggregates.rs `Tx::store_slot_deref`). A
//! folded index of any other form is not recorded, and the module says so
//! (`Module::folds_an_index`, scope.rs).

use super::*;

/// The step's read of `i` that the store `v` is indexed by (its
/// `Origin::FoldedIndex`), or None for any other value.
fn index_of(m: &Module<'_>, v: ValueId) -> Option<ValueId> {
    let Some(Origin::FoldedIndex { arg }) = m.origin_of(v) else { return None };
    m.origin_args.get(arg as usize).map(|s| s.val)
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// Before the read `v`: `_post_incdec_tmp = i` when `v` is the step's
    /// read of a folded index, made once.
    pub(super) fn folded_index_copy(&mut self, v: ValueId) -> Result<(), PassError> {
        let m = self.m;
        if !matches!(m.def(v), Some(Op::LoadLocal { index: None, .. }))
            || !self.flat.get(v.0 as usize).is_some_and(|t| t.is_none())
        {
            return Ok(());
        }
        /* an index of a store is an argument of its origin ([`index_of`]):
         * most reads are none, asked of the short list first */
        if !m.origin_args.iter().any(|s| s.val == v)
            || !(0..m.instrs.len()).any(|k| index_of(m, ValueId(k as u32)) == Some(v))
        {
            return Ok(());
        }
        self.post_copy(v)
    }

    /// The index of the store `v` at a folded index: the read of its copy
    /// ([`Tx::folded_index_copy`]). None for any other store.
    pub(super) fn folded_index_read(&mut self, v: ValueId) -> Result<Option<DefId>, PassError> {
        let Some(x) = index_of(self.m, v) else { return Ok(None) };
        let read = self.post_copy_read(x)?;
        if self.b.sh.def(read.def).comps != 1 {
            return Err(shape("a folded index of more than one lane"));
        }
        Ok(Some(read.def))
    }
}
