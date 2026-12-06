// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A global variable's initializer: not built.
//!
//! A global's initializer in ES is a constant expression, which ast_to_hir
//! makes the variable's `constant_initializer`, folded
//! (ast_to_hir.cpp:4841-4873 for a `const`, :4904 for any other), and
//! nir_lower_variable_initializers stores that constant at the top of
//! `main`; a constructor argument that reads a `const` global is folded
//! into the constructor's constant (ast_function.cpp:2442-2453). The front
//! end stores the global from its initializer's operations, as an
//! assignment, with no [`Origin::Init`] (lower.rs `declare_var`), and reads
//! the variable. `named_locals` (glsl_ir.rs) refuses such a store of one
//! constant; this refuses one of a tree of constants (pair
//! `deqp_colourpair_rnd_vs_vecop_fs_uniform`, whose
//! `const float h = (float(4.0) - 0.5);` Mesa stores as 3.5). It also
//! takes an assignment in `main` of a constant expression to a whole named
//! variable, which Mesa keeps as operations: the IR does not tell the two
//! apart.

use crate::shaderc::online::ir::{Module, Op, Origin, ValueId};

use super::int_bool::constant_tree;
use super::{shape, PassError};

/// Refuses a whole store of a named local from operations of constants
/// alone that is not the declaration's initializer.
pub(super) fn global_initializers(m: &Module<'_>) -> Result<(), PassError> {
    for (i, op) in m.instrs.iter().enumerate() {
        let Op::StoreLocal { local, index: None, src, write_mask } = *op else { continue };
        let Some(d) = m.locals.get(local.0 as usize) else { continue };
        let full = (1u8 << d.ty.comps.clamp(1, 4)) - 1;
        if d.name.is_empty()
            || write_mask & full != full
            || matches!(m.origin_of(ValueId(i as u32)), Some(Origin::Init { .. }))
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
