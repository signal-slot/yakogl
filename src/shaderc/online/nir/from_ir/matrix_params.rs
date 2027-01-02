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
//!   `lowerp` ([`Tx::matrix_param_lowerp`]);
//! - an element `u[k]` of a float matrix uniform array (the dEQP-GLES2
//!   uniform_api cases' `compare_mat4(u_var[1], ...)`) is the uniform's
//!   deref chain, copied column by column after `param`'s deref; a 16-bit
//!   one first goes to `lowerp` through a `flattening_tmp` of `f162f` of
//!   each column `u[k][j]` ([`Tx::matrix_element_copy`]);
//! - the same at a run-time index (`u[i]`) is the chain of that index,
//!   read once ([`Element::Indexed`]);
//! - a matrix slot of a local array or structure (`a[k]`, `s.m`: the
//!   front end reads its columns from the slot's locals, aggregates.rs)
//!   is the slot's deref chain, copied column by column after `param`'s
//!   deref; a slot of another bit size than `param` is refused
//!   ([`Element::Local`]). The front end lowers no local structure with a
//!   matrix member yet, so only an array's element reaches this.
//! - a matrix member of a structure uniform (`s.m`, `s[1].m`, `s.a[2]`)
//!   is the member's deref chain (struct_uniforms.rs), copied column by
//!   column after `param`'s deref ([`Element::Member`]); a structure is
//!   32-bit, so a 16-bit `param` is refused.
//!
//! user_calls.rs makes the columns one variable (one name, the role
//! [`Role::Param`](super::user_calls::Role)) and their stores the
//! parameters' stores of the call; the body's column reads are reads of
//! any matrix local (locals.rs).
//!
//! An assignment of such an element to a matrix variable (`mat3 m = u[i];`)
//! is the same copy.
//!
//! - `u[0]` of a uniform array of one element is the variable's copy
//!   ([`array_of_one`]): the IR and the translation keep such an array as
//!   its one element.
//!
//! Refused by name: a structure uniform's member read other than column
//! by column whole, an argument that is none of
//! these (an expression, which ast_function.cpp first assigns to a
//! temporary), and an `out` or `inout`
//! matrix parameter (the record's own refusal).

use super::locals::{store_src, Place};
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
    if rhs == MatRhs::Expression && element_columns(m, first, cols).is_some() {
        return Ok(());
    }
    if rhs == MatRhs::Expression {
        return expression_refusal(m, first, cols);
    }
    refusal(rhs, constant_columns(m, first, cols).is_some())
}

/// What a matrix `param`'s argument that is an element or a member is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Element {
    /// `u[k]` of a float matrix uniform array: (the uniform's row, `k`).
    Uniform(usize, u16),
    /// `u[i]` of such an array at a run-time index.
    Indexed(usize),
    /// A matrix slot of a local array or structure (`a[1]`, `s.m`,
    /// `s.a[2]`): its column 0 (aggregates.rs [`matrix_slot`]).
    ///
    /// [`matrix_slot`]: super::aggregates::matrix_slot
    Local(super::aggregates::Slot),
    /// A matrix member of a structure uniform (`s.m`, `s[1].m`, `s.a[2]`):
    /// (the member's row, the element of the row's own array).
    Member(usize, u16),
}

/// The element or member whose columns the stores from `first` (`cols` of
/// them) store, each its own column read whole ([`Element`]), or `None`.
fn element_columns(m: &Module<'_>, first: usize, cols: u8) -> Option<Element> {
    uniform_element_columns(m, first, cols)
        .map(|(u, k)| Element::Uniform(u, k))
        .or_else(|| indexed_columns(m, first, cols).map(Element::Indexed))
        .or_else(|| local_element_columns(m, first, cols).map(Element::Local))
        .or_else(|| member_columns(m, first, cols).map(|(u, k)| Element::Member(u, k)))
}

/// The matrix uniform array whose element at a run-time index the stores
/// from `first` (`cols` of them) store, each its own column read whole
/// (aggregates.rs [`UniColumn`]) at the one index, or `None`. GLSL has one
/// `ir_dereference_array`; the front end reads the index for each column.
///
/// [`UniColumn`]: super::aggregates::UniColumn
fn indexed_columns(m: &Module<'_>, first: usize, cols: u8) -> Option<usize> {
    let mut found: Option<(usize, Src)> = None;
    for j in 0..cols {
        let Some(&Op::StoreLocal { src, index: None, .. }) = m.instrs.get(first + usize::from(j)) else { return None };
        let c = super::aggregates::uniform_column_of(m, src.val)?;
        let index = super::aggregates::select(m, src.val).ok()?.index;
        let whole = (0..usize::from(c.rows)).all(|r| usize::from(src.swizzle[r]) == r);
        if c.elem.is_some()
            || c.col != Some(j)
            || c.cols != cols
            || !whole
            || found.is_some_and(|(u, i)| u != c.u || !super::aggregate_uniform::same_index(m, i, index, 0))
        {
            return None;
        }
        found = found.or(Some((c.u, index)));
    }
    found.map(|(u, _)| u)
}

/// The matrix member of a structure uniform (struct_uniforms.rs) whose
/// columns the stores from `first` (`cols` of them) store, each its own
/// column read whole: (the member's row, the element of its own array),
/// or `None`.
fn member_columns(m: &Module<'_>, first: usize, cols: u8) -> Option<(usize, u16)> {
    let mut found = None;
    for j in 0..cols {
        let Some(&Op::StoreLocal { src, index: None, .. }) = m.instrs.get(first + usize::from(j)) else { return None };
        let Some(&Op::LoadUniform { dword_off, comps }) = m.def(src.val) else { return None };
        let (u, at) = super::vars::uniform_at(m, dword_off)?;
        let d = m.uniforms[u];
        let (_, rows, n) = super::vars::float_type(d.gl_type)?;
        let whole = (0..usize::from(rows)).all(|c| usize::from(src.swizzle[c]) == c);
        if super::struct_uniforms::struct_root(d.name).is_none_or(|r| r.starts_with("gl_"))
            || d.inner > 1
            || n != cols
            || at.col != j
            || at.lane != 0
            || comps != rows
            || !whole
            || found.is_some_and(|f| f != (u, at.elem))
        {
            return None;
        }
        found = Some((u, at.elem));
    }
    found
}

/// The matrix slot of a local array or structure whose columns the stores
/// from `first` (`cols` of them) store, each the slot's column `j` read
/// whole at constant indices, or `None`.
fn local_element_columns(m: &Module<'_>, first: usize, cols: u8) -> Option<super::aggregates::Slot> {
    let mut s0 = None;
    for j in 0..cols {
        let Some(&Op::StoreLocal { src, index: None, .. }) = m.instrs.get(first + usize::from(j)) else { return None };
        let Some(&Op::LoadLocal { local, index: None, .. }) = m.def(src.val) else { return None };
        let s = super::aggregates::local_slot(m, local.0 as usize)?;
        let rows = m.locals.get(local.0 as usize)?.ty.comps;
        let whole = (0..usize::from(rows)).all(|c| usize::from(src.swizzle[c]) == c);
        match s0 {
            None if j == 0 => s0 = Some(s),
            Some(f) if s.holder == f.holder && s.k == f.k + u16::from(j) => {}
            _ => return None,
        }
        if !whole {
            return None;
        }
    }
    let s0 = s0?;
    (super::aggregates::matrix_slot(m, s0) == Some(cols)).then_some(s0)
}

/// The element `u[k]` of a float matrix uniform array `u` (no structure's
/// member, no built-in) whose columns the stores from `first` (`cols` of
/// them) store, each its own column read whole: (the uniform's row, `k`),
/// or `None`.
fn uniform_element_columns(m: &Module<'_>, first: usize, cols: u8) -> Option<(usize, u16)> {
    let mut found = None;
    for j in 0..cols {
        let Some(&Op::StoreLocal { src, index: None, .. }) = m.instrs.get(first + usize::from(j)) else { return None };
        let Some(&Op::LoadUniform { dword_off, comps }) = m.def(src.val) else { return None };
        let (u, at) = super::vars::uniform_at(m, dword_off)?;
        let d = m.uniforms[u];
        let (_, rows, n) = super::vars::float_type(d.gl_type)?;
        let whole = (0..usize::from(rows)).all(|c| usize::from(src.swizzle[c]) == c);
        if d.array_len <= 1
            || d.inner > 1
            || d.name.contains('.')
            || d.name.starts_with("gl_")
            || n != cols
            || at.col != j
            || at.lane != 0
            || comps != rows
            || !whole
            || found.is_some_and(|f| f != (u, at.elem))
        {
            return None;
        }
        found = Some((u, at.elem));
    }
    found
}

/// The argument whose column stores start at `first` (`cols` of them) is
/// `u[0]` of a float matrix uniform array of one element (no structure's
/// member, no built-in), each column read whole in its turn. The IR keeps
/// an array of one as its one element (a [`UniformDecl`] of `array_len`
/// 1, as a uniform that is no array), and so does the translation
/// everywhere (vars.rs makes the variable of the element's type): the
/// element is the whole variable, and the argument its copy
/// ([`MatRhs::Variable`]), a 16-bit one through its `lowerp`
/// ([`Tx::matrix_param_lowerp`]). `nir_lower_var_copies` loads and stores
/// the same columns for `u[0]` of Mesa's `mat3[1]`.
///
/// [`UniformDecl`]: crate::shaderc::online::ir::UniformDecl
pub(super) fn array_of_one(m: &Module<'_>, first: usize, cols: u8) -> bool {
    let mut found = None;
    for j in 0..cols {
        let Some(&Op::StoreLocal { src, index: None, .. }) = m.instrs.get(first + usize::from(j)) else {
            return false;
        };
        let Some(&Op::LoadUniform { dword_off, comps }) = m.def(src.val) else { return false };
        let Some((u, at)) = super::vars::uniform_at(m, dword_off) else { return false };
        let d = m.uniforms[u];
        let Some((_, rows, n)) = super::vars::float_type(d.gl_type) else { return false };
        let whole = (0..usize::from(rows)).all(|c| usize::from(src.swizzle[c]) == c);
        if d.array_len > 1
            || d.inner > 1
            || d.name.contains('.')
            || d.name.starts_with("gl_")
            || n != cols
            || at.col != j
            || at.elem != 0
            || at.lane != 0
            || comps != rows
            || !whole
            || found.is_some_and(|f| f != u)
        {
            return false;
        }
        found = Some(u);
    }
    found.is_some()
}

/// The element that a call's matrix `param` or a matrix variable is
/// assigned (the stores from `first`, `cols` of them), or `None`: GLSL's
/// right-hand side is an `ir_dereference_array` or a member's
/// `ir_dereference_record`, which glsl_to_nir copies through its deref chain
/// ([`Tx::matrix_element_copy`]). A variable's assignment from a slot of a
/// local array or structure is a matrix's own ([`Place`]).
pub(super) fn element(m: &Module<'_>, roles: &[Role], first: usize, cols: u8) -> Option<Element> {
    let e = element_columns(m, first, cols)?;
    (is_param_assignment(m, roles, first) || !matches!(e, Element::Local(_))).then_some(e)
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
        /* a uniform matrix array's element (`u[k]`) */
        Some(Origin::Column { col: 0, rhs: MatRhs::Expression, .. })
            if super::locals::assignment_of(m, first)
                .and_then(|(f, n)| (f == first).then_some(n))
                .and_then(|n| element_columns(m, first, n))
                .is_some() =>
        {
            Ok(())
        }
        /* `u[0]` of an array of one: the variable ([`array_of_one`]) */
        Some(Origin::Column { col: 0, rhs: MatRhs::Expression, .. })
            if super::locals::assignment_of(m, first).is_some_and(|(f, n)| f == first && array_of_one(m, first, n)) =>
        {
            Ok(())
        }
        Some(Origin::Column { col: 0, rhs: MatRhs::Expression, .. }) => {
            let n = super::locals::assignment_of(m, first).map_or(1, |(_, n)| n);
            expression_refusal(m, first, n)
        }
        Some(Origin::Column { col: 0, .. }) => Ok(()),
        _ => Err(shape("a matrix parameter whose argument's stores are no assignment to the whole matrix")),
    }
}

/// The refusal of an argument the IR makes an expression of (its column
/// stores from `first`, `cols` of them) that is no element [`Element`]
/// names: a structure uniform's member (`s.m`, `s.a[1]`, `u[2].m`) not
/// read column by column whole ([`Element::Member`] takes that one), or an
/// expression.
fn expression_refusal(m: &Module<'_>, first: usize, cols: u8) -> Result<(), PassError> {
    let member = (0..usize::from(cols)).any(|j| {
        let Some(&Op::StoreLocal { src, .. }) = m.instrs.get(first + j) else { return false };
        let Some(&Op::LoadUniform { dword_off, .. }) = m.def(src.val) else { return false };
        super::vars::uniform_at(m, dword_off).is_some_and(|(u, _)| {
            let d = m.uniforms[u];
            d.inner > 1 || d.name.contains('.')
        })
    });
    if member {
        return Err(shape(
            "a matrix argument that is a structure uniform's member read other than column by column whole \
             (not built)",
        ));
    }
    refusal(MatRhs::Expression, false)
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
            "a matrix argument that is an expression or an element at a run-time index (glsl_to_nir copies it \
             through a temporary or a deref chain of a run-time index; not built)",
        )),
    }
}

/// Where an element of a uniform array is: at a constant index, or at the
/// run-time index that the column stored by the assignment's store from
/// this instruction on reads.
#[derive(Clone, Copy)]
enum At {
    Const(u16),
    Column(usize),
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The copy of a constant argument to the matrix `param` `dst`: its
    /// `const_temp` (of the matrix type, no precision), whose initializer
    /// goes with its function's other `const_temp`s ([`Tx::initializers`]),
    /// copied column by column.
    pub(super) fn matrix_param_constant(&mut self, dst: Place, first: usize, cols: u8) -> Result<(), PassError> {
        let values = constant(self.m, self.roles, first, cols).ok_or(shape("a matrix argument of constants"))?;
        let rows = self.place_shape(dst).0;
        let ct = self.var(mode::FUNCTION_TEMP, rows, cols, 0, 0, -1, "const_temp")?;
        self.param_mat_consts
            .push(self.arena, (ct, values, self.region))
            .map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
        self.copy(dst, ct, cols)
    }

    /// The copy of a matrix's element ([`element`]) to the matrix `dst`, a
    /// call's `param` or a variable: `nir_copy_deref(dst, u[k])` after
    /// `dst`'s `deref_var` (glsl_to_nir.cpp:1836-1848, :1903-1913), the
    /// source's deref its index's read, the uniform's `deref_var` and
    /// the `deref_array` (:2916-2929); `nir_lower_var_copies` then
    /// loads and stores it column by column as [`Tx::copy`] does.
    pub(super) fn matrix_element_copy(&mut self, dst: Place, first: usize, cols: u8) -> Result<(), PassError> {
        let (u, at) = match element(self.m, self.roles, first, cols) {
            Some(Element::Uniform(u, k)) => (u, At::Const(k)),
            Some(Element::Indexed(u)) => (u, At::Column(first)),
            Some(Element::Local(s)) => return self.matrix_param_slot(dst, s, cols),
            Some(Element::Member(u, k)) => return self.matrix_param_member(dst, u, k, cols),
            None => return Err(shape("a uniform matrix array's element")),
        };
        let d = self.m.uniforms[u];
        let (_, rows, _) = super::vars::float_type(d.gl_type).ok_or(shape("a float matrix uniform"))?;
        let src = self.uniform_var(u, rows, cols, BaseType::Float)?;
        match (self.var_bits(src), self.place_bits(dst)) {
            /* a 16-bit element read for a 32-bit matrix: lowerp, made
             * before the statement */
            (16, 32) => {
                let lowerp = self.element_lowerp(src, at, rows, cols)?;
                self.copy(dst, lowerp, cols)
            }
            /* the destination's deref first, then the source's */
            (a, b) if a == b => {
                let dd = self.place_deref(dst)?;
                let sd = self.element_deref(src, at, 0)?;
                self.copy_columns(dd, sd, rows, cols)
            }
            _ => Err(shape("a 32-bit uniform matrix array's element copied to a 16-bit matrix (not built)")),
        }
    }

    /// The copy of a matrix slot `s` of a local array or structure
    /// ([`Element::Local`]) to the matrix `param` `dst`:
    /// `nir_copy_deref(param, a[k])` (or `s.m`) after `param`'s `deref_var`
    /// (glsl_to_nir.cpp:1836-1848), the argument's deref chain made as any
    /// read of the slot's (aggregates.rs), then `nir_lower_var_copies`'
    /// load and store per column.
    fn matrix_param_slot(&mut self, dst: Place, s: super::aggregates::Slot, cols: u8) -> Result<(), PassError> {
        let rows = self.place_shape(dst).0;
        let dd = self.place_deref(dst)?;
        let sd = self.matrix_slot_deref(s)?;
        if self.deref_bits(sd) != self.place_bits(dst) {
            return Err(shape(
                "a local matrix element or member of another precision than its matrix parameter (lower_precision's \
                 lowerp temporary, not built)",
            ));
        }
        self.copy_columns(dd, sd, rows, cols)
    }

    /// The copy of a structure uniform's matrix member ([`Element::Member`])
    /// to the matrix `param` `dst`: `nir_copy_deref(param, s.m)` after
    /// `param`'s `deref_var` (glsl_to_nir.cpp:1836-1848), the argument's
    /// deref chain (struct_uniforms.rs [`Tx::member_deref`]), then
    /// `nir_lower_var_copies`' load and store per column. A structure is
    /// 32-bit (lower_precision.cpp:1022-1031): a 16-bit `param` is refused.
    fn matrix_param_member(&mut self, dst: Place, u: usize, k: u16, cols: u8) -> Result<(), PassError> {
        let rows = self.place_shape(dst).0;
        if self.place_bits(dst) != 32 {
            return Err(shape("a structure uniform's matrix member passed to a 16-bit matrix parameter (not built)"));
        }
        let elem = (self.m.uniforms[u].array_len > 1).then_some(super::struct_uniforms::ElemIndex::Const(k));
        let dd = self.place_deref(dst)?;
        let sd = self.member_deref(u, elem, None)?;
        self.copy_columns(dd, sd, rows, cols)
    }

    /// The element at `at` of the uniform array variable `u`, read for
    /// column `j`: the index's read (a constant's `const_temp`), the
    /// `deref_var`, the `deref_array` (glsl_to_nir.cpp:2916-2929).
    fn element_deref(&mut self, u: VarId, at: At, j: u8) -> Result<DefId, PassError> {
        let index = match at {
            At::Const(k) => self.index(u32::from(k))?,
            At::Column(first) => {
                let root = store_src(self.m, first + usize::from(j))?.val;
                self.dynamic_index(root, super::aggregates::select(self.m, root)?.index)?
            }
        };
        let uv = self.b.deref_var(u)?;
        let i = self.b.sh.deref_array_create(uv, index)?;
        self.b.insert(i)?;
        Ok(self.b.sh.instr(i).def)
    }

    /// The 32-bit temporary `lowerp` of the 16-bit argument `u[k]`:
    /// `lower_variables_visitor::visit_enter(ir_call)`
    /// (lower_precision.cpp:1283-1312) assigns it `f162f(u[k])`, which
    /// `do_expression_flattening` moves to a `flattening_tmp` and
    /// `do_mat_op_to_vec` makes column by column, reading the dereference
    /// `u[k]` itself (no `mat_op_to_vec` temporary, lower_mat_op_to_vec.cpp
    /// :341-347): column `j` is `u[k][j]`, its index `j` evaluated before
    /// the inner `u[k]` (glsl_to_nir.cpp:2916-2929).
    fn element_lowerp(&mut self, u: VarId, at: At, rows: u8, cols: u8) -> Result<VarId, PassError> {
        let t = self.var(mode::FUNCTION_TEMP, rows, cols, 0, 0, -1, "flattening_tmp")?;
        for j in 0..cols {
            let lhs = {
                let index = self.index(u32::from(j))?;
                let d = self.b.deref_var(t)?;
                let i = self.b.sh.deref_array_create(d, index)?;
                self.b.insert(i)?;
                self.b.sh.instr(i).def
            };
            let index = self.index(u32::from(j))?;
            let e = self.element_deref(u, at, j)?;
            let i = self.b.sh.deref_array_create(e, index)?;
            self.b.insert(i)?;
            let src = self.b.sh.instr(i).def;
            let v = self.load_deref(src, rows)?;
            let c = self.b.alu(NirOp::F2f32, &[AluSrc::from(v)])?;
            self.store_deref(lhs, c, rows, (1 << rows) - 1)?;
            self.end_statement()?;
        }
        let lowerp = self.var(mode::FUNCTION_TEMP, rows, cols, 0, 0, -1, "lowerp")?;
        self.copy(lowerp, t, cols)?;
        self.end_statement()?;
        Ok(lowerp)
    }

    /// `nir_lower_var_copies` of a copy of the matrix deref `sd` to `dd`:
    /// a load and a store per column, as [`Tx::copy`].
    fn copy_columns(&mut self, dd: DefId, sd: DefId, rows: u8, cols: u8) -> Result<(), PassError> {
        for j in 0..cols {
            let s = self.array_imm(sd, j)?;
            let d = self.array_imm(dd, j)?;
            let v = self.load_deref(s, rows)?;
            self.store_deref(d, v, rows, (1 << rows) - 1)?;
        }
        Ok(())
    }

    /// A 16-bit matrix variable `src` passed to a 32-bit `param`:
    /// `lower_variables_visitor::visit_enter(ir_call)`
    /// (lower_precision.cpp:1283-1312) passes a 32-bit temporary `lowerp`
    /// (`ir_var_temporary`, no precision) assigned `f162f(src)` before the
    /// call, which `do_mat_op_to_vec` flattens column by column
    /// (precision.rs [`Tx::convert_matrix`]) and copies to `lowerp`. The
    /// temporary.
    pub(super) fn matrix_param_lowerp(&mut self, src: Place, cols: u8) -> Result<VarId, PassError> {
        let rows = self.place_shape(src).0;
        let t = self.convert_matrix(src, 32)?;
        let lowerp = self.var(mode::FUNCTION_TEMP, rows, cols, 0, 0, -1, "lowerp")?;
        self.copy(lowerp, t, cols)?;
        self.end_statement()?;
        Ok(lowerp)
    }
}
