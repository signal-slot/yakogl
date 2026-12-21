// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `in` matrix parameters of the shader's own functions (#11251,
//! snir-map-s1's group E: dEQP's `compare_matN(mat a, mat b)`).
//!
//! The front end gives a matrix parameter one local per column, stores
//! the argument's columns to them before the body and reads a column
//! `a[j]` as that column's local (lower.rs `inline`); its record names the
//! run ([`CallParam::Matrix`](crate::shaderc::online::ir::CallParam)) and
//! marks the column stores an assignment to the whole matrix
//! ([`Origin::Column`], of the argument as the source wrote it).
//! glsl_to_nir makes one variable `param` of the matrix type under the
//! parameter's precision qualifier and `nir_copy_deref(param, argument)`
//! for a type that is no vector or scalar (glsl_to_nir.cpp:1836-1848),
//! which `nir_lower_var_copies` makes a load and a store per column before
//! the first `nir_lower_vars_to_ssa`:
//!
//! - an argument that is a matrix variable's name (a uniform, a local, an
//!   attribute) is that variable's deref, copied column by column as any
//!   whole copy `m = a` (locals.rs [`Tx::copy`]);
//! - an argument of constants is an `ir_constant` (ast_to_hir folds the
//!   constructor), whose deref is a `const_temp` of the matrix type with
//!   the constant as its initializer (glsl_to_nir.cpp:2833-2847), stored
//!   column by column at the top of its function with the other
//!   `const_temp`s' (`nir_lower_variable_initializers`, mat_ctor.rs
//!   [`Tx::constant_matrix`]), then copied as a variable is
//!   ([`Tx::matrix_param_constant`]);
//! - a 16-bit argument (a mediump or lowp uniform or local that
//!   lower_precision lowered) goes through lower_precision's 32-bit
//!   `lowerp` ([`Tx::matrix_param_lowerp`]).
//!
//! user_calls.rs makes the columns one variable (one name, the role
//! [`Role::Param`](super::user_calls::Role)) and their stores the
//! parameters' stores of the call; the body's column reads are reads of
//! any matrix local (locals.rs).
//!
//! Refused by name: an argument that is neither (a structure's member or
//! an array's element, which glsl_to_nir copies through its deref chain,
//! or an expression, which ast_function.cpp first assigns to a
//! temporary), and an `out` or `inout` matrix parameter (the record's own
//! refusal).

use super::user_calls::Role;
/* the parent's imports and items, as the other files of the translation */
use super::*;
use crate::shaderc::online::ir::MatRhs;

/// Whether the whole-matrix assignment whose first store is instruction
/// `first` stores a call's matrix `param`.
pub(super) fn is_param_assignment(m: &Module<'_>, roles: &[Role], first: usize) -> bool {
    match m.instrs.get(first) {
        Some(&Op::StoreLocal { local, .. }) => roles.get(local.0 as usize) == Some(&Role::Param),
        _ => false,
    }
}

/// The columns of a matrix `param`'s constant argument (its assignment's
/// stores from `first`, `cols` of them, each of a constant), or `None`.
pub(super) fn constant(m: &Module<'_>, roles: &[Role], first: usize, cols: u8) -> Option<[[u32; 4]; 4]> {
    if !is_param_assignment(m, roles, first) {
        return None;
    }
    constant_columns(m, first, cols)
}

/// The columns the stores from `first` (`cols` of them) store, each a
/// constant, or `None`.
fn constant_columns(m: &Module<'_>, first: usize, cols: u8) -> Option<[[u32; 4]; 4]> {
    let mut values = [[0u32; 4]; 4];
    for (j, col) in values.iter_mut().enumerate().take(usize::from(cols)) {
        let Some(&Op::StoreLocal { src, index: None, .. }) = m.instrs.get(first + j) else { return None };
        let Some(&Op::ConstF32(bits)) = m.def(src.val) else { return None };
        for (r, v) in col.iter_mut().enumerate() {
            *v = bits[usize::from(src.swizzle[r]) & 3];
        }
    }
    Some(values)
}

/// The refusal of a matrix `param`'s argument that is neither a matrix
/// variable's name nor a constructor of constants (this file's head).
pub(super) fn check(m: &Module<'_>, roles: &[Role], first: usize, cols: u8, rhs: MatRhs) -> Result<(), PassError> {
    if !is_param_assignment(m, roles, first) {
        return Ok(());
    }
    refusal(rhs, constant_columns(m, first, cols).is_some())
}

/// The refusal of an argument that is no variable's name and no
/// constructor, in the front end's module, where the store `first` is the
/// argument's first column store of a [`CallParam::Matrix`]
/// (user_calls.rs `expand`, before it makes the module again, which a
/// large shader's calls would make in vain). A constructor's lanes are
/// constants only after glsl_const's fold: [`check`] tells them apart.
///
/// [`CallParam::Matrix`]: crate::shaderc::online::ir::CallParam
pub(super) fn check_argument(m: &Module<'_>, first: usize) -> Result<(), PassError> {
    match m.origin_of(ValueId(first as u32)) {
        Some(Origin::Column { col: 0, rhs: MatRhs::Expression, .. }) => refusal(MatRhs::Expression, false),
        Some(Origin::Column { col: 0, .. }) => Ok(()),
        _ => Err(shape("a matrix parameter whose argument's stores are no assignment to the whole matrix")),
    }
}

/// The refusal of an argument of the kind `rhs` (a constructor's of
/// constants when `constant`).
fn refusal(rhs: MatRhs, constant: bool) -> Result<(), PassError> {
    match rhs {
        MatRhs::Variable => Ok(()),
        MatRhs::Constructor if constant => Ok(()),
        MatRhs::Constructor => Err(shape(
            "a matrix argument that is a constructor of no constants (ast_function.cpp's mat_ctor temporary; not built)",
        )),
        MatRhs::Expression => Err(shape(
            "a matrix argument that is a structure's member, an array's element or an expression (glsl_to_nir \
             copies it through its deref chain or a temporary; not built)",
        )),
    }
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The copy of a constant argument to the matrix `param` `dst`: its
    /// `const_temp` (of the matrix type, no precision), whose initializer
    /// goes with its function's other `const_temp`s ([`Tx::initializers`]),
    /// copied column by column.
    pub(super) fn matrix_param_constant(&mut self, dst: VarId, first: usize, cols: u8) -> Result<(), PassError> {
        let values = constant(self.m, self.roles, first, cols).ok_or(shape("a matrix argument of constants"))?;
        let rows = self.b.sh.var(dst).ty.vec;
        let ct = self.var(mode::FUNCTION_TEMP, rows, cols, 0, 0, -1, "const_temp")?;
        self.param_mat_consts
            .push(self.arena, (ct, values, self.region))
            .map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
        self.copy(dst, ct, cols)
    }

    /// A 16-bit matrix variable `src` passed to a 32-bit `param`:
    /// `lower_variables_visitor::visit_enter(ir_call)`
    /// (lower_precision.cpp:1283-1312) passes a 32-bit temporary `lowerp`
    /// (`ir_var_temporary`, no precision) assigned `f162f(src)` before the
    /// call, which `do_mat_op_to_vec` flattens column by column
    /// (precision.rs [`Tx::convert_matrix`]) and copies to `lowerp`. The
    /// temporary.
    pub(super) fn matrix_param_lowerp(&mut self, src: VarId, cols: u8) -> Result<VarId, PassError> {
        let rows = self.b.sh.var(src).ty.vec;
        let t = self.convert_matrix(src, cols, 32)?;
        let lowerp = self.var(mode::FUNCTION_TEMP, rows, cols, 0, 0, -1, "lowerp")?;
        self.copy(lowerp, t, cols)?;
        self.end_statement()?;
        Ok(lowerp)
    }
}
