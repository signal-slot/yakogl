// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! An assignment in `main` of operations of constants to a whole named
//! variable: not built.
//!
//! A global's initializer is recorded (`Origin::GlobalInit`) and built
//! (statements.rs); a local's declaration (`Origin::Init`) too. Any other
//! whole store of a named local from operations of constants alone is
//! refused: the IR does not say whether the source wrote the operations
//! or a folded constant.

use crate::shaderc::online::ir::{Module, Op, Origin, ValueId};

use super::int_bool::constant_tree;
use super::{shape, Chain, PassError};

/// Refuses a whole store of a named local from operations of constants
/// alone that is not the declaration's initializer.
pub(super) fn global_initializers(m: &Module<'_>, chain: &[Chain]) -> Result<(), PassError> {
    for (i, op) in m.instrs.iter().enumerate() {
        let Op::StoreLocal { local, index: None, src, write_mask } = *op else { continue };
        /* an assignment GLSL removes (statements.rs) */
        if chain.get(i) == Some(&Chain::Dead) {
            continue;
        }
        let Some(d) = m.locals.get(local.0 as usize) else { continue };
        let full = (1u8 << d.ty.comps.clamp(1, 4)) - 1;
        if d.name.is_empty()
            || write_mask & full != full
            || matches!(m.origin_of(ValueId(i as u32)), Some(Origin::Init { .. } | Origin::GlobalInit { .. }))
        {
            continue;
        }
        /* a slot of an array or structure written alone is an assignment
         * (an initializer writes it whole, `Origin::Whole`; aggregates.rs) */
        if m.origin_of(ValueId(i as u32)) == Some(Origin::Plain)
            && super::aggregates::local_slot(m, local.0 as usize).is_some()
        {
            continue;
        }
        /* of float, int or bool constants (an `ivec3` global's too) */
        if matches!(m.def(src.val), Some(Op::Alu(..))) && constant_tree(m, src.val, 0) {
            return Err(shape("a named local stored whole from operations of constants (a global's initializer, which GLSL folds: not built)"));
        }
    }
    Ok(())
}
