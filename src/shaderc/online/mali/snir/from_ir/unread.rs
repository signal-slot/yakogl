// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A value nothing reads: GLSL IR has no instruction for it.
//!
//! ast_to_hir drops an expression whose value is not used and that has no
//! side effect: the left operands of a comma (ast_to_hir.cpp:2206-2210),
//! an expression statement. Its r-value is made but never added to the
//! instruction list, so glsl_to_nir sees no read of its variables, and a
//! shader input read only there is not even declared (the link's
//! `inputs_read` lacks it). The front end lowers the expression all the
//! same, and the translation would make its `deref_var` and `load_deref`
//! (pair `vsattr_comma`). Not built: refused.
//!
//! A constant is no such value: the translation makes a constant where it
//! is read (a `const_temp`), so one nothing reads makes nothing; the front
//! end's folds leave such constants behind.

use crate::shaderc::online::ir::{Module, Node, Op};

use super::{shape, PassError};

/// Refuses a value other than a constant or a store that no instruction
/// and no `if` reads; `uses` is `count_uses`' count of each value's
/// readers among the instructions.
pub(super) fn unread(m: &Module<'_>, uses: &[u16]) -> Result<(), PassError> {
    for (i, op) in m.instrs.iter().enumerate() {
        let no_value = matches!(op, Op::StoreOutput { .. } | Op::StoreLocal { .. } | Op::Discard);
        let constant = matches!(op, Op::ConstF32(_) | Op::ConstI32(_) | Op::ConstBool(_));
        if no_value || constant || uses[i] != 0 {
            continue;
        }
        /* the front end's read of each element of an array input at a
         * constant index, of which the reader reads one (aggregates.rs) */
        if super::aggregates::spare_element_read(m, i) {
            continue;
        }
        if !m.nodes.iter().any(|n| matches!(n, Node::If { cond, .. } if cond.val.0 as usize == i)) {
            return Err(shape(
                "a value nothing reads (GLSL drops an expression with no effect, as a comma's left side)",
            ));
        }
    }
    Ok(())
}
