// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Variables of several slots: matrix locals, matrix attributes and
//! varyings, and the assignments that write a matrix whole (item G of the
//! plan in #11251).
//!
//! The front end gives a matrix one slot per column: a local one `VarDecl`
//! per column under the declaration's name (lower.rs `alloc_var`), an
//! attribute one declaration over consecutive locations, a varying one
//! declaration per column (`m`, `m[1]`, ...). GLSL IR keeps the matrix one
//! variable, and so does glsl_to_nir: a column is `deref_array` of it.
//!
//! - A column read `m[j]` is GLSL's `ir_dereference_array` of an
//!   `ir_constant` index: the index's `const_temp` read first, then the
//!   variable's `deref_var` and the `deref_array` (glsl_to_nir.cpp
//!   :2916-2929), then `load_deref` of the column ([`Tx::column`]).
//! - An assignment to a whole matrix (the front end's
//!   [`Origin::Column`]) is one GLSL `ir_assignment`. Of a variable's
//!   name it is a copy (glsl_to_nir.cpp:1903-1913), which
//!   `nir_lower_var_copies` makes a load and a store per column
//!   ([`Tx::copy`]). Of an expression, `do_mat_op_to_vec`
//!   (lower_mat_op_to_vec.cpp:88-98) first moves the expression into its
//!   own assignment to `flattening_tmp` (`do_expression_flattening`,
//!   ir_expression_flattening.cpp:62-79) and the assignment copies that
//!   temporary; the temporary's assignment is then one assignment per
//!   column (`visit_leave(ir_assignment)`, :373-459), of the operation on
//!   the operands' columns, every operand read again for each column
//!   (`get_column`, :104-115), an operand that is no variable's name
//!   first stored in a temporary `mat_op_to_vec` (:385-412), an operand
//!   that is a matrix expression flattened before
//!   ([`Tx::flatten`]). A product of two matrices is `do_mul_mat_mat`
//!   (:136-165).
//! - `++m` and `--m` of a whole matrix local, which the front end steps
//!   column by column, is GLSL's one assignment `m = m + 1.0`, and
//!   `assignment_tmp = m + 1.0; m = assignment_tmp;` when its value is
//!   read ([`MatStep`], [`Tx::matrix_step`]); `m++` read as a value (its
//!   `_post_incdec_tmp`) and a column stepped alone are not built.
//! - `x = +m` is the copy `x = m`: GLSL's `+m` is its operand itself
//!   ([`copy_rhs`]). A local's constructor of constants is the copy of a
//!   matrix `const_temp` ([`local_constant`], [`Tx::local_constant_store`]).
//! - `m[j] = v` and `m[j][k] = x`, which the front end stores as a plain
//!   store to the column's local, are an assignment to the column's
//!   `deref_array`, a write mask of its lanes ([`column_store`],
//!   [`Tx::column_lhs`]).
//! - A matrix that is a member of a structure or an element of an array is
//!   no variable of its own: the same forms read and write it through the
//!   dereferences of the one variable it is a part of ([`Place`]).
//! - `v[k]` of a variable's read (the front end's [`Origin::Element`]) is
//!   GLSL's `vector_extract`, the `ilt`/`bcsel` tree glsl_to_nir makes of
//!   an index read from its `const_temp` ([`Tx::vector_extract`]); `v.x`
//!   is a swizzle.
//! - An output the source reads back or writes in part, which the front
//!   end holds in a local of its name and copies out at the end of `main`,
//!   is the output variable itself, and the copy is not made
//!   ([`shadowed_output`], [`copy_outs`]).
//! - A matrix times a vector stays matrix.rs's; its vector may be a
//!   grafted local whose right-hand side is a variable's read
//!   ([`grafted_vector`]), and its matrix product's vector another
//!   product, flattened first.
//!
//! What the IR does not say is refused by name, never guessed:
//!
//! - A constructor other than those mat_ctor.rs builds, a constant, a
//!   product whose operands are not two matrix variables, an operand that
//!   is neither a matrix variable's column, nor a matrix expression, nor a
//!   scalar variable, nor a literal; a matrix local read once (GLSL grafts
//!   it, opt_tree_grafting.cpp:389-395) or never (dead code removes it).
//!
//! Not checked: a column of a matrix expression (`(a + b)[1]`) reads
//! through `flattening_tmp` in GLSL, where the IR has the sum of the two
//! columns, which is also what `a[1] + b[1]` gives. No source of the
//! committed pairs indexes a parenthesised expression (a grep of
//! `)[` over tools/mali/testdata).

use super::glsl_ir::through;
use super::vars::{float_type, uniform_at, HIGHP};
/* the parent's imports and items, as the other files of the translation */
use super::*;
use crate::shaderc::online::ir::{self, GlslPrecision, MatRhs};

/// A local that is column `col` of a matrix local of `cols` columns whose
/// column 0 is local `base`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct MatLocal {
    pub(super) base: usize,
    pub(super) col: u8,
    pub(super) cols: u8,
}

/// The assignment whose column store is instruction `i`: its first store
/// and its count of columns (the front end stores the columns one after
/// another, lower.rs `mark_columns`).
pub(super) fn assignment_of(m: &Module<'_>, i: usize) -> Option<(usize, u8)> {
    let Some(Origin::Column { col, .. }) = m.origin_of(ValueId(i as u32)) else { return None };
    let first = i.checked_sub(usize::from(col))?;
    let mut n = 0u8;
    while n < 4 {
        match m.origin_of(ValueId((first + usize::from(n)) as u32)) {
            Some(Origin::Column { col: c, .. }) if c == n => n += 1,
            _ => break,
        }
    }
    (n > col).then_some((first, n))
}

/// The matrix the local `l` is a column of: a variable of its own
/// ([`matrix_local`]), or a member of a structure or an element of an
/// array, which is a part of that variable and has none of its own
/// (aggregates.rs `matrix_member`, [`Place`]).
pub(super) fn matrix_at(m: &Module<'_>, l: usize) -> Option<MatLocal> {
    match super::aggregates::matrix_member(m, l) {
        Some((_, x)) => Some(x),
        None => matrix_local(m, l),
    }
}

/// The matrix local `l` is a column of: every store to it is that column
/// of an assignment to the whole matrix ([`Origin::Column`]), and the
/// matrix's columns are locals of one declaration, one after another.
/// `None` for any other local (a struct's or an array's slot, a vector).
pub(super) fn matrix_local(m: &Module<'_>, l: usize) -> Option<MatLocal> {
    let d = m.locals.get(l)?;
    if d.name.is_empty() || super::aggregates::matrix_member(m, l).is_some() {
        return None;
    }
    /* a matrix has two columns or more: the next column's local, or the
     * one before, is of the same declaration. Asked before the walk of the
     * module below, which most locals would take for nothing */
    let beside = |k: Option<usize>| {
        k.and_then(|k| m.locals.get(k)).is_some_and(|e| core::ptr::eq(e.name, d.name) && e.ty == d.ty)
    };
    if !beside(l.checked_add(1)) && !beside(l.checked_sub(1)) {
        return None;
    }
    let mut found = None;
    for (i, op) in m.instrs.iter().enumerate() {
        let Op::StoreLocal { local, .. } = *op else { continue };
        if local.0 as usize != l {
            continue;
        }
        /* `++m` and `--m` store each column of the matrix the
         * assignments name ([`step_at`]) */
        if step_at(m, i).is_some() {
            continue;
        }
        /* `m[j] = v` or `m[j][k] = x` of one column ([`column_store`]);
         * a column stepped alone (`m[1]++`) is not built */
        if m.origin_of(ValueId(i as u32)) == Some(Origin::Plain) && step_triple(m, i).is_none() {
            continue;
        }
        let Some(Origin::Column { col, .. }) = m.origin_of(ValueId(i as u32)) else { return None };
        let (_, cols) = assignment_of(m, i)?;
        let x = MatLocal { base: l.checked_sub(usize::from(col))?, col, cols };
        if found.is_some_and(|f| f != x) {
            return None;
        }
        found = Some(x);
    }
    let x = match found {
        Some(x) => x,
        None => column_stored(m, l)?,
    };
    let group = m.locals.get(x.base..x.base + usize::from(x.cols))?;
    if group.iter().any(|e| !core::ptr::eq(e.name, d.name) || e.ty != d.ty || e.array_len != 1) {
        return None;
    }
    Some(x)
}

/// The matrix local `l` is a column of when no assignment writes the
/// matrix whole: the declaration says it is one ([`ir::Aggregate`]), and
/// every store to it is a column's or an element's ([`column_store`]), as
/// the bodies of GLSL's `transpose` and `inverse` write theirs. `None`
/// for a matrix nothing stores, or one of whose columns is stepped alone.
fn column_stored(m: &Module<'_>, l: usize) -> Option<MatLocal> {
    let x = m.aggregates.iter().find_map(|a| {
        let ir::Aggregate::Decl { first, ty } = *a else { return None };
        let &ir::Aggregate::Leaf { cols, .. } = m.aggregates.get(usize::from(ty))? else { return None };
        let col = l.checked_sub(first.0 as usize)?;
        (cols > 1 && col < usize::from(cols)).then_some(MatLocal { base: first.0 as usize, col: col as u8, cols })
    })?;
    let mut stored = false;
    for (i, op) in m.instrs.iter().enumerate() {
        let Op::StoreLocal { local, index, .. } = *op else { continue };
        if !(x.base..x.base + usize::from(x.cols)).contains(&(local.0 as usize)) {
            continue;
        }
        if index.is_some() || m.origin_of(ValueId(i as u32)) != Some(Origin::Plain) || step_triple(m, i).is_some() {
            return None;
        }
        stored = true;
    }
    stored.then_some(x)
}

/// The matrix local column the store `v` assigns alone: `m[j] = v`, or
/// `m[j][k] = x` (GLSL's assignment to the column, its write mask the
/// lane, lower_vector_derefs.cpp:63-92), which the front end stores as a
/// plain store to the column's local. GLSL's left-hand side is the
/// column's `deref_array`, its index's `const_temp` read first
/// (glsl_to_nir.cpp:1918-1919, :2916-2929; [`Tx::column_lhs`]). `None`
/// for any other instruction, a column's step (`m[1]++`) among them.
pub(super) fn column_store(m: &Module<'_>, v: ValueId) -> Option<MatLocal> {
    let i = v.0 as usize;
    let Op::StoreLocal { local, index: None, .. } = *m.def(v)? else { return None };
    if m.origin_of(v) != Some(Origin::Plain) || step_at(m, i).is_some() || step_triple(m, i).is_some() {
        return None;
    }
    matrix_local(m, local.0 as usize)
}

/// A step by one of a whole matrix local (`++m`, `--m`), which the front
/// end makes column by column (lower.rs `step_by_one`): for each column
/// `j`, at `first + 3 * j`, the column's read, its [`Origin::IncDec`]
/// `fadd` of the one step every column adds, and the column's store.
/// GLSL steps the matrix in one assignment, `m = m + 1.0` (ast_to_hir.cpp
/// :2018-2033, `constant_one_for_inc_dec` a scalar one), with an
/// `assignment_tmp` when the value is read ([`step_value`],
/// [`Tx::matrix_step`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct MatStep {
    /// The read of column 0.
    first: usize,
    /// The local of column 0.
    base: usize,
    cols: u8,
}

/// The triple of a column's step whose store is instruction `i`: (the
/// local, the step's source). `None` for any other instruction.
fn step_triple(m: &Module<'_>, i: usize) -> Option<(usize, Src)> {
    let Op::StoreLocal { local, index: None, src, write_mask } = *m.instrs.get(i)? else { return None };
    let l = local.0 as usize;
    let comps = m.locals.get(l)?.ty.comps;
    let full = (1u8 << comps) - 1;
    if m.origin_of(ValueId(i as u32)) != Some(Origin::Plain)
        || write_mask & full != full
        || src.val.0 as usize + 1 != i
        || src.swizzle != [0, 1, 2, 3]
        || m.origin_of(src.val) != Some(Origin::IncDec)
    {
        return None;
    }
    let Op::Alu(AluOp::Fadd, [x, one, _]) = *m.def(src.val)? else { return None };
    let read = matches!(*m.def(x.val)?, Op::LoadLocal { local: r, index: None, .. } if r == local);
    (read && x.val.0 as usize + 2 == i && x.swizzle == [0, 1, 2, 3]).then_some((l, one))
}

/// The step of a whole matrix ([`MatStep`]) one of whose column stores is
/// instruction `i`; `None` for any other instruction, a column stepped
/// alone (`m[1]++`) among them: its run of triples is not every column
/// of one declaration, one after another, of one step.
pub(super) fn step_at(m: &Module<'_>, i: usize) -> Option<MatStep> {
    let (l, one) = step_triple(m, i)?;
    let d = m.locals.get(l)?;
    if d.name.is_empty() || d.array_len != 1 {
        return None;
    }
    /* a member's columns are the locals of its slots, beside which another
     * member of the same type may lie */
    let member = super::aggregates::matrix_member(m, l).map(|(_, x)| x.base..x.base + usize::from(x.cols));
    let same = |k: usize| {
        member.as_ref().is_none_or(|r| r.contains(&k))
            && m.locals.get(k).is_some_and(|e| core::ptr::eq(e.name, d.name) && e.ty == d.ty)
    };
    let (mut base, mut at) = (l, i);
    while base > 0 && same(base - 1) {
        at = at.checked_sub(3)?;
        if step_triple(m, at) != Some((base - 1, one)) {
            return None;
        }
        base -= 1;
    }
    let mut cols = (l - base + 1) as u8;
    let mut end = i;
    while same(base + usize::from(cols)) {
        end += 3;
        if step_triple(m, end) != Some((base + usize::from(cols), one)) {
            return None;
        }
        cols += 1;
    }
    (2..=4).contains(&cols).then_some(MatStep { first: at - 2, base, cols })
}

/// The step `++m` whose value the assignment whose column stores start at
/// `first` (`n` of them) stores: its columns are the reads of the
/// matrix's columns right after the step's last store, GLSL's read of the
/// step's `assignment_tmp` (ast_to_hir.cpp `do_assignment`). `None` for
/// any other assignment (`m++`'s value is read before the step).
fn step_value(m: &Module<'_>, first: usize, n: u8) -> Option<MatStep> {
    let r0 = store_src(m, first).ok()?.val.0 as usize;
    let step = step_at(m, r0.checked_sub(1)?)?;
    if step.cols != n || step.first + 3 * usize::from(n) != r0 {
        return None;
    }
    for j in 0..usize::from(n) {
        let s = store_src(m, first + j).ok()?;
        let read = matches!(*m.def(s.val)?, Op::LoadLocal { local, index: None, .. }
            if local.0 as usize == step.base + j);
        if s.val.0 as usize != r0 + j || !read || s.swizzle != [0, 1, 2, 3] {
            return None;
        }
    }
    Some(step)
}

/// The value of `m++` or `m--` of a whole matrix local stored by the
/// assignment whose column stores start at `first` (`n` of them): each
/// column the read of the matrix's column, whole, ahead of the step of
/// that matrix that comes before the store. GLSL's
/// `_post_incdec_tmp = m; m = m + 1.0;` and the assignment reads the
/// temporary (ast_to_hir.cpp `ast_post_inc`/`ast_post_dec`, :2052-2083);
/// its copy is the reads at their place ([`Tx::matrix_store`]). `None`
/// for any other assignment.
fn post_step_value(m: &Module<'_>, first: usize, n: u8) -> Option<MatStep> {
    let mut base = None;
    let mut last = 0;
    for j in 0..usize::from(n) {
        let s = store_src(m, first + j).ok()?;
        let Op::LoadLocal { local, index: None, .. } = *m.def(s.val)? else { return None };
        let x = matrix_at(m, local.0 as usize)?;
        if s.swizzle != [0, 1, 2, 3] || usize::from(x.col) != j || x.cols != n || base.is_some_and(|b| b != x.base) {
            return None;
        }
        base = Some(x.base);
        last = last.max(s.val.0 as usize);
    }
    let base = base?;
    let step = (last + 1..first).find_map(|i| step_at(m, i).filter(|x| x.first + 2 == i))?;
    (step.base == base && step.cols == n && step.first > last).then_some(step)
}

/// Whether the locals named as local `l` is are one matrix local
/// ([`matrix_local`] of each column): the classifier's test for a local
/// of several slots ([`scope::owns`]).
pub fn is_matrix_local(m: &Module<'_>, l: usize) -> bool {
    let Some(x) = matrix_local(m, l) else { return false };
    (0..x.cols).all(|j| matrix_local(m, x.base + usize::from(j)) == Some(MatLocal { col: j, ..x }))
}

/// The matrix declaration among `decls` (a stage's inputs or outputs) that
/// `slot` is a column of: (the declaration of column 0, the column, the
/// columns, the rows). An attribute is one declaration over consecutive
/// locations; a varying one declaration per column, `m[j]` after the
/// first (link_varyings.rs `varying_type`), and an array of matrices is
/// not taken (aggregates.rs `io_slot`).
pub(super) fn matrix_io(decls: &[ir::IoDecl<'_>], slot: IoSlot) -> Option<(usize, u8, u8, u8)> {
    let shape = |d: &ir::IoDecl<'_>| float_type(d.gl_type).filter(|t| t.2 > 1 && !d.array);
    match slot {
        IoSlot::Attrib(l) => decls.iter().enumerate().find_map(|(k, d)| {
            let (_, rows, cols) = shape(d)?;
            let at = l.checked_sub(d.location)?;
            (d.kind == IoKind::Attribute && at < cols).then_some((k, at, cols, rows))
        }),
        IoSlot::Varying(_) => {
            let d = decls.iter().find(|d| d.slot() == slot)?;
            let (_, rows, cols) = shape(d)?;
            let name = d.name.split('[').next()?;
            let first = decls.iter().position(|e| e.kind == IoKind::Varying && e.name == name)?;
            let of = |e: &&ir::IoDecl<'_>| {
                e.kind == IoKind::Varying
                    && (e.name == name || e.name.strip_prefix(name).is_some_and(|r| r.starts_with('[')))
            };
            let at = d.location.checked_sub(decls[first].location)?;
            (decls.iter().filter(of).count() == usize::from(cols) && at < cols).then_some((first, at, cols, rows))
        }
        _ => None,
    }
}

/// A matrix variable whose column a load reads.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Matrix {
    /// The matrix local, or the member of a structure or array, whose
    /// column 0 is this local ([`matrix_at`]).
    Local(usize),
    /// The input whose column 0 is this declaration.
    Input(usize),
    /// This uniform (no array).
    Uniform(usize),
    /// This element of this uniform array of matrices, which is a variable
    /// of its own ([`own_variable`]).
    Element(usize, u16),
}

/// The uniform `d` is a variable, which holds its matrix or its array of
/// them: no member of a structure, whose reads are its chain's
/// (struct_uniforms.rs), and no built-in. What has no place of its own
/// ([`Tx::matrix_place`]) is no [`Matrix::Element`] either ([`column_read`]).
fn own_variable(d: &ir::UniformDecl<'_>) -> bool {
    d.inner <= 1 && !d.name.contains('.') && !d.name.starts_with("gl_")
}

/// The matrix and the column the load `v` reads whole: `None` for any
/// other value.
pub(super) fn column_load(m: &Module<'_>, v: ValueId) -> Option<(Matrix, u8, u8)> {
    column_read(m, *m.def(v)?)
}

/// [`column_load`] of the operation `op`.
fn column_read(m: &Module<'_>, op: Op) -> Option<(Matrix, u8, u8)> {
    match op {
        Op::LoadLocal { local, index: None, .. } => {
            let x = matrix_at(m, local.0 as usize)?;
            Some((Matrix::Local(x.base), x.col, x.cols))
        }
        Op::LoadInput { slot, comps } => {
            let (k, col, cols, rows) = matrix_io(m.inputs, slot)?;
            (comps == rows).then_some((Matrix::Input(k), col, cols))
        }
        Op::LoadUniform { dword_off, comps } => {
            let (u, at) = uniform_at(m, dword_off)?;
            let d = m.uniforms[u];
            let (_, rows, cols) = float_type(d.gl_type)?;
            let x = match d.is_array {
                false => Matrix::Uniform(u),
                true if own_variable(&d) => Matrix::Element(u, at.elem),
                /* an element of a member's array: its chain's reads, column
                 * for column */
                true => return None,
            };
            (cols > 1 && at.lane == 0 && comps == rows).then_some((x, at.col, cols))
        }
        _ => None,
    }
}

/// One column's operation of a matrix expression as `visit_leave`
/// (lower_mat_op_to_vec.cpp:432-447, :329-339 `do_mul_mat_scalar`) makes
/// it: the opcode, its `fp_math_ctrl` (glsl_to_nir.cpp:2152-2160 for
/// `fneg`, fast math for the rest) and the operands, the matrix first for
/// a product with a scalar.
fn column_op(m: &Module<'_>, v: ValueId) -> Result<(NirOp, u8, [Src; 2], usize), PassError> {
    let Some(&Op::Alu(a, s)) = m.def(v) else { return Err(shape(NOT_BUILT)) };
    let (op, ctrl, mut srcs, n) = match (a, m.origin_of(v)) {
        (AluOp::Fadd, Some(Origin::Plain)) => (NirOp::Fadd, 0, [s[0], s[1]], 2),
        (AluOp::Fadd, Some(Origin::Sub)) => (NirOp::Fsub, 0, [s[0], through(m, s[1])], 2),
        /* `++m` and `--m`: GLSL's add or sub of a scalar one ([`MatStep`]) */
        (AluOp::Fadd, Some(Origin::IncDec)) => {
            let neg = matches!(m.def(s[1].val), Some(Op::Alu(AluOp::Fneg, _)));
            let one = if neg { through(m, s[1]) } else { s[1] };
            let one = Src { val: one.val, swizzle: [one.swizzle[0]; 4] };
            (if neg { NirOp::Fsub } else { NirOp::Fadd }, 0, [s[0], one], 2)
        }
        (AluOp::Fmul, Some(Origin::Div { literal: None })) => (NirOp::Fdiv, 0, [s[0], through(m, s[1])], 2),
        (AluOp::Fmul, Some(Origin::Div { literal: Some(k) })) => {
            let d = *m.origin_args.get(k as usize).ok_or(shape("a division whose literal is not kept"))?;
            (NirOp::Fdiv, 0, [s[0], Src { val: d.val, swizzle: s[1].swizzle.map(|c| d.swizzle[c as usize & 3]) }], 2)
        }
        (AluOp::Fmul, Some(Origin::Plain)) => (NirOp::Fmul, 0, [s[0], s[1]], 2),
        /* matrixCompMult's body: `z[i] = x[i] * y[i]` per column
         * (builtin_functions.cpp `_matrixCompMult`), call.rs ONE_OPCODE */
        (AluOp::Fmul, Some(Origin::Builtin { id, .. })) if builtin_call::builtin_name(id) == Some("matrixCompMult") => {
            (NirOp::Fmul, 0, [s[0], s[1]], 2)
        }
        (AluOp::Fneg, Some(Origin::Plain)) => (NirOp::Fneg, fp::PRESERVE_INF, [s[0], s[0]], 1),
        _ => return Err(shape(NOT_BUILT)),
    };
    /* do_mul_mat_scalar takes the matrix first (:427-431) */
    if op == NirOp::Fmul && width(m, srcs[0].val) == 1 && width(m, srcs[1].val) > 1 {
        srcs.swap(0, 1);
    }
    Ok((op, ctrl, srcs, n))
}

const NOT_BUILT: &str =
    "a matrix operation other than +, -, / and * by a scalar, or a negation (lower_mat_op_to_vec, not built yet)";

/// The value `v` is a column of a `matrixCompMult` call ([`column_op`]).
fn comp_mult(m: &Module<'_>, v: ValueId) -> bool {
    matches!(m.origin_of(v), Some(Origin::Builtin { id, .. })
        if builtin_call::builtin_name(id) == Some("matrixCompMult"))
}

/// An operand of a matrix expression.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Operand {
    /// A matrix variable, its column `j` read for column `j`.
    Matrix(Matrix),
    /// A scalar variable (its load), read again for each column.
    Scalar(ValueId),
    /// A literal: a `mat_op_to_vec` temporary (:385-412).
    Literal(ValueId),
    /// A matrix expression, its columns' values: flattened into a
    /// `flattening_tmp` of its own first, whose column `j` is read.
    Expr([ValueId; 4]),
    /// An element of a uniform array of matrices, its columns' reads: an
    /// `ir_dereference_array`, read in place for each column.
    Element([ValueId; 4]),
}

/// A matrix expression: one operation on the operands' columns, the
/// same for each column.
#[derive(Clone, Copy, Debug)]
struct MatExpr {
    op: NirOp,
    ctrl: u8,
    ops: [Operand; 2],
    arity: usize,
    /// For a product of two matrices (`do_mul_mat_mat`), the columns of
    /// the first; 0 for any other operation.
    product: u8,
    /// The lanes of a column of the result.
    rows: u8,
}

/// The terms of one column of a matrix product ([`product_terms`]).
struct Terms {
    /// How many.
    n: usize,
    /// By the column `i` they read: (the column operand, the vector
    /// operand).
    by: [(Src, Src); 4],
    /// The chain's values, from the root down.
    vals: [ValueId; 4],
}

/// The terms of one column of the front end's matrix product (ir.rs
/// `MatOrder::MesaGlsl`: `fmul(a[1], v.y)`, `ffma(a[0], v.x, _)`, then
/// `ffma(a[i], v[i], _)` for i = 2 up, the root last), by `i`: (the
/// column operand, the vector operand); with their count and the chain's
/// values. `None` for anything else.
fn product_terms(m: &Module<'_>, uses: &[u16], root: ValueId) -> Option<Terms> {
    let w = width(m, root);
    let mut terms = [(Src::id(ValueId(0)), Src::id(ValueId(0))); 4];
    let mut vals = [ValueId(0); 4];
    let mut n = 0;
    let mut at = root;
    loop {
        if m.origin_of(at) != Some(Origin::MatVec) {
            return None;
        }
        vals[n] = at;
        match *m.def(at)? {
            Op::Alu(AluOp::Ffma, [c, v, acc]) if n < 3 => {
                terms[n] = (c, v);
                n += 1;
                let whole = (0..usize::from(w)).all(|c| usize::from(acc.swizzle[c]) == c);
                if uses.get(acc.val.0 as usize) != Some(&1) || !whole || width(m, acc.val) != w {
                    return None;
                }
                at = acc.val;
            }
            Op::Alu(AluOp::Fmul, [c, v, _]) if n >= 1 => {
                terms[n] = (c, v);
                n += 1;
                break;
            }
            _ => return None,
        }
    }
    let mut by = terms;
    for (k, t) in terms.iter().enumerate().take(n) {
        let i = match n - 1 - k {
            0 => 1,
            1 => 0,
            j => j,
        };
        by[i] = *t;
    }
    Some(Terms { n, by, vals })
}

/// A product of two matrix variables, `a * b`, whose result columns are
/// the values `roots`: column `j` the product of `a` with column `j` of
/// `b` (`do_mul_mat_mat`, lower_mat_op_to_vec.cpp:136-165), each of `a`'s
/// columns read for its term, `b`'s column `j` read by every term of
/// column `j`.
fn product(m: &Module<'_>, uses: &[u16], roots: &[ValueId]) -> Result<MatExpr, PassError> {
    let other = || shape("a matrix product whose operands are not two matrix variables (not built yet)");
    let n = roots.len() as u8;
    let mut ab = None;
    for (j, &r) in roots.iter().enumerate() {
        let Terms { n: na, by: terms, .. } = product_terms(m, uses, r).ok_or_else(other)?;
        let b = terms[0].1.val;
        /* the front end records 4 lanes for a product's terms: the rows
         * are a's (a column's read) */
        let rows = width(m, terms[0].0.val);
        let (y, bj, bn) = column_load(m, b).ok_or_else(other)?;
        let mut a = None;
        for (i, &(c, v)) in terms.iter().enumerate().take(na) {
            let (x, ai, an) = column_load(m, c.val).ok_or_else(other)?;
            let whole = (0..usize::from(rows)).all(|k| usize::from(c.swizzle[k]) == k);
            let lane = v.swizzle[..usize::from(rows)].iter().all(|&l| usize::from(l) == i);
            if ai as usize != i || an as usize != na || !whole || v.val != b || !lane || a.is_some_and(|p| p != x) {
                return Err(other());
            }
            a = Some(x);
        }
        if bj as usize != j || bn != n || uses.get(b.0 as usize) != Some(&(na as u16)) {
            return Err(other());
        }
        let x = (a.ok_or_else(other)?, y, na, rows);
        if ab.is_some_and(|p| p != x) {
            return Err(other());
        }
        ab = Some(x);
    }
    let (a, b, na, rows) = ab.ok_or_else(other)?;
    Ok(MatExpr {
        op: NirOp::Fmul,
        ctrl: 0,
        ops: [Operand::Matrix(a), Operand::Matrix(b)],
        arity: 2,
        product: na as u8,
        rows,
    })
}

/// The matrix expression whose columns are the values `roots` (one per
/// column): each column the same operation ([`column_op`]), each operand
/// a matrix variable's column of the same column, a matrix expression of
/// as many columns, or one scalar variable or literal read by every
/// column.
fn expression(m: &Module<'_>, uses: &[u16], roots: &[ValueId]) -> Result<MatExpr, PassError> {
    if m.origin_of(roots[0]) == Some(Origin::MatVec) {
        return product(m, uses, roots);
    }
    let n = roots.len();
    let (op, ctrl, _, arity) = column_op(m, roots[0])?;
    let mut srcs = [[Src::id(ValueId(0)); 2]; 4];
    for (j, &r) in roots.iter().enumerate() {
        let (o, c, x, a) = column_op(m, r)?;
        if (o, c, a) != (op, ctrl, arity) {
            return Err(shape("a matrix expression whose columns are not one operation"));
        }
        srcs[j] = x;
    }
    let rows = width(m, roots[0]);
    let mut ops = [Operand::Literal(ValueId(0)); 2];
    for (k, o) in ops.iter_mut().enumerate().take(arity) {
        let s0 = srcs[0][k];
        let shared = srcs[..n].iter().all(|x| x[k].val == s0.val);
        *o = if shared {
            let one = s0.swizzle.iter().all(|&c| c == 0);
            match m.def(s0.val) {
                Some(Op::ConstF32(_)) if one => Operand::Literal(s0.val),
                /* `-2.0 * m`: the negation, read by the columns only */
                Some(&Op::Alu(AluOp::Fneg, [x, ..]))
                    if one
                        && matches!(m.def(x.val), Some(Op::ConstF32(_)))
                        && uses.get(s0.val.0 as usize) == Some(&(n as u16)) =>
                {
                    Operand::Literal(s0.val)
                }
                Some(
                    &Op::LoadUniform { comps: 1, .. }
                    | &Op::LoadInput { comps: 1, .. }
                    | &Op::LoadLocal { index: None, comps: 1, .. },
                ) if one
                    && column_load(m, s0.val).is_none()
                    && m.origin_of(s0.val) != Some(Origin::Element)
                    && uses.get(s0.val.0 as usize) == Some(&(n as u16)) =>
                {
                    Operand::Scalar(s0.val)
                }
                _ => {
                    return Err(shape(
                        "a matrix operation of a scalar that is no variable's name or literal (a mat_op_to_vec \
                         temporary of an expression, not built yet)",
                    ))
                }
            }
        } else if let Some((x, _, _)) = column_load(m, s0.val) {
            for (j, c) in srcs[..n].iter().enumerate() {
                let s = c[k];
                if column_load(m, s.val) != Some((x, j as u8, n as u8)) || s.swizzle != [0, 1, 2, 3] {
                    return Err(shape("a matrix operand read at another column or through a swizzle"));
                }
            }
            Operand::Matrix(x)
        } else if let Some((u, e, _)) = super::matrix::column_of(m, s0.val) {
            let mut sub = [ValueId(0); 4];
            for (j, c) in srcs[..n].iter().enumerate() {
                let s = c[k];
                if super::matrix::column_of(m, s.val) != Some((u, e, j as u8)) || s.swizzle != [0, 1, 2, 3] {
                    return Err(shape("a matrix operand read at another column or through a swizzle"));
                }
                sub[j] = s.val;
            }
            Operand::Element(sub)
        } else {
            let mut sub = [ValueId(0); 4];
            for (j, c) in srcs[..n].iter().enumerate() {
                let s = c[k];
                let alu = matches!(m.def(s.val), Some(Op::Alu(..)));
                if !alu
                    || s.swizzle != [0, 1, 2, 3]
                    || width(m, s.val) != rows
                    || uses.get(s.val.0 as usize) != Some(&1)
                {
                    return Err(shape("a matrix operand that is no matrix variable or expression of its columns"));
                }
                sub[j] = s.val;
            }
            Operand::Expr(sub)
        };
    }
    /* matrixCompMult is an `ir_call` whose body reads each argument's
     * column through the argument itself (opt_function_inlining.cpp
     * `should_replace_variable`), and whose result is its own
     * `matrixCompMult_retval`: built where both arguments are matrix
     * variables and the call is the assignment's whole right-hand side */
    let compmult = comp_mult(m, roots[0]);
    for o in &ops[..arity] {
        let other = match *o {
            Operand::Matrix(_) => false,
            Operand::Expr(sub) => compmult || comp_mult(m, sub[0]),
            Operand::Scalar(_) | Operand::Literal(_) | Operand::Element(_) => compmult,
        };
        if other {
            return Err(shape(
                "a matrixCompMult of an argument that is no matrix variable, or inside a matrix expression (its \
                 call's parameter and retval temporaries, not built yet)",
            ));
        }
    }
    Ok(MatExpr { op, ctrl, ops, arity, product: 0, rows })
}

/// Mark the values of the matrix expression whose columns are `roots`
/// [`Chain::Inner`]: made by its assignment ([`Tx::flatten`]).
fn mark_expression(m: &Module<'_>, uses: &[u16], chain: &mut [Chain], roots: &[ValueId]) -> Result<(), PassError> {
    let e = expression(m, uses, roots)?;
    for &r in roots {
        if uses.get(r.0 as usize) != Some(&1) || chain[r.0 as usize] != Chain::No {
            return Err(shape("a matrix expression's column read for something else too"));
        }
        chain[r.0 as usize] = Chain::Inner;
    }
    if e.product != 0 {
        /* product() checked the shape and the readers */
        for &r in roots {
            let Terms { n: na, by: terms, vals } = product_terms(m, uses, r).ok_or(shape("a matrix product"))?;
            for k in 0..na {
                chain[vals[k].0 as usize] = Chain::Inner;
                chain[terms[k].0.val.0 as usize] = Chain::Inner;
                chain[terms[k].1.val.0 as usize] = Chain::Inner;
            }
        }
        return Ok(());
    }
    for k in 0..e.arity {
        match e.ops[k] {
            Operand::Matrix(_) => {
                for &r in roots {
                    let s = column_op(m, r)?.2[k];
                    if uses.get(s.val.0 as usize) != Some(&1) {
                        return Err(shape("a matrix's column read for something else too"));
                    }
                    chain[s.val.0 as usize] = Chain::Inner;
                }
            }
            Operand::Scalar(v) => chain[v.0 as usize] = Chain::Inner,
            Operand::Element(sub) => {
                for v in &sub[..roots.len()] {
                    let i = v.0 as usize;
                    if uses.get(i) != Some(&1) || chain[i] != Chain::No {
                        return Err(shape("a matrix's column read for something else too"));
                    }
                    chain[i] = Chain::Inner;
                }
            }
            /* a negated literal is made in its temporary's store
             * ([`Tx::flatten`]), not at its place */
            Operand::Literal(v) if matches!(m.def(v), Some(Op::Alu(AluOp::Fneg, _))) => {
                chain[v.0 as usize] = Chain::Inner
            }
            Operand::Literal(_) => {}
            Operand::Expr(sub) => mark_expression(m, uses, chain, &sub[..roots.len()])?,
        }
    }
    Ok(())
}

/// The roots of the matrix expression the assignment's stores `first`..
/// (`n` of them) store.
fn roots_of(m: &Module<'_>, first: usize, n: u8) -> Result<[ValueId; 4], PassError> {
    let mut roots = [ValueId(0); 4];
    for (j, r) in roots.iter_mut().enumerate().take(usize::from(n)) {
        let s = store_src(m, first + j)?;
        if s.swizzle != [0, 1, 2, 3] {
            return Err(shape("a matrix expression stored through a swizzle"));
        }
        *r = s.val;
    }
    Ok(roots)
}

/// The refusal of a matrix constructor, by its kind. Of constants GLSL
/// folds it (ast_function.cpp) and a declaration keeps it as the
/// variable's constant initializer too, assigned through an
/// `assignment_tmp`; of other arguments it is `mat_ctor`, each argument in
/// a `mat_ctor_vec` (ast_function.cpp:1698-1960), whose boundaries the IR
/// does not keep.
fn constructor(m: &Module<'_>, first: usize, n: u8) -> PassError {
    let constant = (0..usize::from(n))
        .all(|j| store_src(m, first + j).is_ok_and(|s| matches!(m.def(s.val), Some(Op::ConstF32(_)))));
    shape(if constant {
        "a matrix constructor of constants (GLSL's constant initializer and assignment_tmp, not built yet)"
    } else {
        "a matrix constructor (GLSL's mat_ctor and mat_ctor_vec temporaries; the IR does not keep the arguments)"
    })
}

/// The columns of a matrix stored whole by a constructor of constants (no
/// global's initializer: mat_ctor.rs `global_constant`), the assignment whose column stores start at `first` (`n` of them):
/// `highp mat2 p = mat2(0.0, ..);`, which ast_to_hir folds to an
/// `ir_constant` ([`Tx::local_constant_store`]). `None` for any other
/// assignment.
pub(super) fn local_constant(m: &Module<'_>, first: usize, n: u8) -> Option<[[u32; 4]; 4]> {
    let mut values = [[0u32; 4]; 4];
    for j in 0..usize::from(n) {
        let Some(&Op::StoreLocal { src, index: None, .. }) = m.instrs.get(first + j) else { return None };
        if super::mat_ctor::initializes_global(m, first + j) {
            return None;
        }
        let Some(&Op::ConstF32(bits)) = m.def(src.val) else { return None };
        for (r, v) in values[j].iter_mut().enumerate() {
            *v = bits[usize::from(src.swizzle[r]) & 3];
        }
    }
    Some(values)
}

/// Whether the assignment whose column stores start at `first` (`n` of
/// them) is a `const` matrix local's initializer of an expression
/// (`const mat3 a = mat3(3.0) * mat3(4.0);`, [`Origin::Column`] `konst`)
/// that glsl_const.rs has folded to its constant columns: ast_to_hir
/// assigns the folded constant (`rhs = constant_value`,
/// ast_to_hir.cpp:4867-4871), so the assignment is built as a local's
/// constructor of constants ([`local_constant`],
/// [`Tx::local_constant_store`]), and its constant initializer is stored
/// at the top of `main` as any declaration's (mat_ctor.rs
/// [`super::mat_ctor::local_initializers`]).
fn const_matrix(m: &Module<'_>, first: usize, n: u8) -> bool {
    matches!(m.origin_of(ValueId(first as u32)), Some(Origin::Column { konst: true, rhs, .. }) if rhs != MatRhs::Constructor)
        && local_constant(m, first, n).is_some()
}

/// The local the store `i` stores to (none: past the locals).
fn first_local(m: &Module<'_>, i: usize) -> usize {
    match m.instrs.get(i) {
        Some(&Op::StoreLocal { local, .. }) => local.0 as usize,
        _ => usize::MAX,
    }
}

/// The value the column store `i` stores.
pub(super) fn store_src(m: &Module<'_>, i: usize) -> Result<Src, PassError> {
    match m.instrs.get(i) {
        Some(&Op::StoreLocal { src, index: None, .. } | &Op::StoreOutput { src, .. }) => Ok(src),
        _ => Err(shape("a matrix assignment the IR does not store whole")),
    }
}

/// The values of the matrix assignments, made by the assignment's first
/// column store ([`Tx::matrix_store`]): marked [`Chain::Inner`], so the
/// walk does not make them at their place. Refused: what the module says
/// is not one of the forms built (the file's head).
pub(super) fn matrices(
    m: &Module<'_>,
    uses: &[u16],
    chain: &mut [Chain],
    roles: &[super::user_calls::Role],
) -> Result<(), PassError> {
    for i in 0..m.instrs.len() {
        /* `++m`, `--m` (a step's column 0's store): `m = m + 1.0` */
        if let Some(x) = step_at(m, i).filter(|x| x.first + 2 == i) {
            if !is_matrix_local(m, x.base) && super::aggregates::matrix_member(m, x.base).is_none() {
                return Err(shape("a matrix stepped by one that is no matrix local"));
            }
            let mut roots = [ValueId(0); 4];
            for (j, r) in roots.iter_mut().enumerate().take(usize::from(x.cols)) {
                *r = ValueId((x.first + 3 * j + 1) as u32);
            }
            mark_expression(m, uses, chain, &roots[..usize::from(x.cols)])?;
            continue;
        }
        let Some(Origin::Column { col: 0, rhs, .. }) = m.origin_of(ValueId(i as u32)) else { continue };
        let (first, n) = assignment_of(m, i).ok_or(shape("a matrix assignment the IR does not store whole"))?;
        lhs_of(m, first, n)?;
        /* a call's matrix `param` (matrix_params.rs) */
        super::matrix_params::check(m, roles, first, n, rhs)?;
        /* the value of `++m`: a copy of the step's assignment_tmp */
        if let (MatRhs::Expression, Some(_)) = (rhs, step_value(m, first, n)) {
            for j in 0..usize::from(n) {
                let v = store_src(m, first + j)?.val;
                if uses.get(v.0 as usize) != Some(&1) || chain[v.0 as usize] != Chain::No {
                    return Err(shape("a matrix's column read for something else too"));
                }
                chain[v.0 as usize] = Chain::Inner;
            }
            continue;
        }
        /* the value of `m++`: the reads before the step, made at their
         * place ([`post_step_value`]) */
        if let (MatRhs::Expression, Some(_)) = (rhs, post_step_value(m, first, n)) {
            for j in 0..usize::from(n) {
                let v = store_src(m, first + j)?.val;
                if uses.get(v.0 as usize) != Some(&1) || chain[v.0 as usize] != Chain::No {
                    return Err(shape("a matrix's column read for something else too"));
                }
                chain[v.0 as usize] = Chain::PostStep;
            }
            continue;
        }
        /* a uniform array's element passed to a call's matrix `param`
         * (matrix_params.rs): its loads are the copy's */
        if super::matrix_params::element(m, roles, first, n).is_some() {
            for j in 0..usize::from(n) {
                let v = store_src(m, first + j)?.val;
                if uses.get(v.0 as usize) != Some(&1) {
                    return Err(shape("a matrix's column read for something else too"));
                }
                chain[v.0 as usize] = Chain::Inner;
            }
            continue;
        }
        /* a `const` local's folded initializer ([`const_matrix`]) */
        if const_matrix(m, first, n) {
            continue;
        }
        match copy_rhs(m, rhs, first, n) {
            /* a global's initializer of constants (mat_ctor.rs) */
            MatRhs::Constructor if super::mat_ctor::global_constant(m, first, n).is_some() => {}
            /* a constant argument (matrix_params.rs) */
            MatRhs::Constructor if super::matrix_params::constant(m, roles, first, n).is_some() => {}
            /* a local's constructor of constants ([`local_constant`]) */
            MatRhs::Constructor if local_constant(m, first, n).is_some() => {}
            /* a constructor of no constants (mat_ctor.rs) */
            MatRhs::Constructor if super::mat_ctor::form(m, uses, first, n).is_some() => {
                super::mat_ctor::mark(m, uses, chain, first, n)?;
            }
            MatRhs::Constructor => return Err(constructor(m, first, n)),
            MatRhs::Variable => {
                variable_of(m, first, n)?;
                for j in 0..usize::from(n) {
                    let v = store_src(m, first + j)?.val;
                    if uses.get(v.0 as usize) != Some(&1) {
                        return Err(shape("a matrix's column read for something else too"));
                    }
                    chain[v.0 as usize] = Chain::Inner;
                }
            }
            MatRhs::Expression => {
                let roots = roots_of(m, first, n)?;
                mark_expression(m, uses, chain, &roots[..usize::from(n)])?;
            }
        }
    }
    /* each matrix local: read (GLSL's dead code removes a local never
     * read, opt_dead_code.cpp:167), not grafted (a local written once and
     * read once, opt_tree_grafting.cpp:389-395) */
    for l in 0..m.locals.len() {
        let Some(x) = matrix_local(m, l) else { continue };
        if x.col != 0 {
            continue;
        }
        let of = |local: ir::LocalId| (x.base..x.base + usize::from(x.cols)).contains(&(local.0 as usize));
        let (mut reads, mut stores, mut folded) = (0, 0, 0);
        for (i, op) in m.instrs.iter().enumerate() {
            match *op {
                Op::LoadLocal { local, .. } if of(local) => reads += 1,
                Op::StoreLocal { local, .. }
                    if of(local) && matches!(m.origin_of(ValueId(i as u32)), Some(Origin::Column { col: 0, .. })) =>
                {
                    stores += 1;
                    folded += u32::from(const_matrix(m, i, x.cols));
                }
                /* an assignment to one column ([`column_store`]) */
                Op::StoreLocal { local, .. } if of(local) && column_store(m, ValueId(i as u32)).is_some() => {
                    stores += 1
                }
                _ => {}
            }
        }
        /* a `const` local whose reads GLSL evaluated ([`const_matrix`],
         * `mat4(a[1][1])`: glsl_const.rs makes them constants): GLSL's
         * dead code removes its assignment and its declaration
         * (opt_dead_code.cpp:46-120), so nothing of it is made */
        if reads == 0 && stores == 1 && folded == 1 {
            for (i, op) in m.instrs.iter().enumerate() {
                /* each a constant's store: a constant is made at its
                 * reads, so no value is left unread */
                if matches!(*op, Op::StoreLocal { local, .. } if of(local)) {
                    chain[i] = Chain::Dead;
                }
            }
            continue;
        }
        if stores == 1 && reads == 0 && unread_init(m, chain, x) {
            continue;
        }
        if reads == 0 {
            return Err(shape("a matrix local never read (GLSL's dead code removes its assignments)"));
        }
        /* GLSL grafts no global (opt_tree_grafting.cpp:366) */
        if reads == 1 && stores == 1 && x.base >= usize::from(m.global_locals) {
            return Err(shape("a matrix local written once and read once (GLSL grafts it, not built)"));
        }
    }
    Ok(())
}

/// Whether the matrix local `x` is one nothing reads whose initializer
/// leaves its `assignment_tmp` ([`Chain::InitTmp`], statements.rs
/// `unread_matrices`).
fn unread_init(m: &Module<'_>, chain: &[Chain], x: MatLocal) -> bool {
    m.instrs.iter().zip(chain).any(|(op, c)| {
        *c == Chain::InitTmp && matches!(*op, Op::StoreLocal { local, .. } if local.0 as usize == x.base)
    })
}

/// The lanes of the value `v` its readers read, as a mask over the
/// lanes each reader takes (a store's written lanes, an operation's
/// width).
fn lanes_read(m: &Module<'_>, v: ValueId) -> u8 {
    let mut seen = 0u8;
    for (i, op) in m.instrs.iter().enumerate() {
        let w = match *op {
            Op::StoreLocal { write_mask, .. } => write_mask,
            Op::Alu(a, _) => {
                let n = match a {
                    AluOp::Fdot2 => 2,
                    AluOp::Fdot3 => 3,
                    AluOp::Fdot4 => 4,
                    _ => width(m, ValueId(i as u32)),
                };
                ((1u16 << n) - 1) as u8
            }
            _ => 0xf,
        };
        op.for_each_src(|s| {
            if s.val == v {
                for c in 0..4 {
                    if w >> c & 1 != 0 {
                        seen |= 1 << (s.swizzle[c] & 3);
                    }
                }
            }
        });
    }
    seen
}

/// The left-hand side of the assignment whose column stores start at
/// `first`: every store writes its column of one matrix local or output.
fn lhs_of(m: &Module<'_>, first: usize, n: u8) -> Result<Lhs, PassError> {
    let bad = || shape("a matrix assignment the IR does not store whole");
    let mut lhs = None;
    for j in 0..n {
        let x = match m.instrs.get(first + usize::from(j)) {
            Some(&Op::StoreLocal { local, index: None, write_mask, .. }) => {
                let x = matrix_at(m, local.0 as usize).ok_or_else(bad)?;
                let full = (1u8 << m.locals[local.0 as usize].ty.comps) - 1;
                if x.col != j || x.cols != n || write_mask & full != full {
                    return Err(bad());
                }
                Lhs::Local(x.base)
            }
            Some(&Op::StoreOutput { slot, .. }) => {
                let (k, col, cols, _) = matrix_io(m.outputs, slot).ok_or_else(bad)?;
                if col != j || cols != n {
                    return Err(bad());
                }
                Lhs::Output(k)
            }
            _ => return Err(bad()),
        };
        if lhs.is_some_and(|l| l != x) {
            return Err(bad());
        }
        lhs = Some(x);
    }
    lhs.ok_or_else(bad)
}

/// Where a whole matrix is read or written: a variable of its own, or the
/// member of a structure or the element of an array whose column 0 is a
/// slot, reached through the dereferences of that one variable (`s.m`,
/// `a[1]`). Every read and write of a matrix takes its place from here, so
/// that a member written whole, by column, at a run-time index or with its
/// structure is one and the same memory.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Place {
    Var(VarId),
    Slot(super::aggregates::Slot),
    /// This element of an array of matrices.
    Element(VarId, u16),
}

impl From<VarId> for Place {
    fn from(var: VarId) -> Self {
        Place::Var(var)
    }
}

/// The left-hand side of a matrix assignment.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Lhs {
    /// The matrix ([`matrix_at`]) whose column 0 is this local.
    Local(usize),
    /// The output whose column 0 is this declaration.
    Output(usize),
}

/// The matrix variable a copy's columns (the stores `first`..) read, each
/// its own column, whole; and its columns.
fn variable_of(m: &Module<'_>, first: usize, n: u8) -> Result<(Matrix, u8), PassError> {
    let mut src = None;
    for j in 0..n {
        let s = store_src(m, first + usize::from(j))?;
        if matches!(m.def(s.val), Some(Op::ConstF32(_))) {
            return Err(shape(
                "a matrix assigned a constant (GLSL's constant initializer and copy of a constant, not built yet)",
            ));
        }
        let Some((x, col, cols)) = column_load(m, s.val) else {
            return Err(shape("a matrix copy whose column is not read from a matrix variable"));
        };
        if col != j || cols != n || s.swizzle != [0, 1, 2, 3] || src.is_some_and(|y| y != x) {
            return Err(shape("a matrix copy whose column is not read from a matrix variable"));
        }
        src = Some(x);
    }
    Ok((src.ok_or(shape("a matrix copy"))?, n))
}

/// The kind of the right-hand side `rhs` of the assignment whose column
/// stores start at `first` (`n` of them), as GLSL IR has it: an
/// expression whose columns are a matrix variable's columns read whole,
/// each its own, is that variable's dereference. `+m` is its operand
/// itself (ast_to_hir.cpp `ast_plus`: `result = op[0]`), so `x = +m` is
/// the copy `x = m` (glsl_to_nir.cpp:1903-1913), which the front end
/// records as an expression of `m`'s column reads ([`Tx::copy`]).
fn copy_rhs(m: &Module<'_>, rhs: MatRhs, first: usize, n: u8) -> MatRhs {
    match rhs {
        MatRhs::Expression if variable_of(m, first, n).is_ok() => MatRhs::Variable,
        _ => rhs,
    }
}

/// The read a matrix product's vector `v` stands for: its own, or, for a
/// grafted local's read, the variable read its right-hand side was
/// ([`grafts`], matrix.rs `is_stored_lanes_read`).
pub(super) fn grafted_vector(m: &Module<'_>, chain: &[Chain], v: ValueId) -> Result<Op, PassError> {
    let op = *m.def(v).ok_or(shape("a matrix product"))?;
    let Op::LoadLocal { local, index: None, .. } = op else { return Ok(op) };
    for (i, x) in m.instrs.iter().enumerate() {
        if let Op::StoreLocal { local: l, src, .. } = *x {
            if l == local && chain[i] == Chain::GraftStore && chain[src.val.0 as usize] == Chain::Inner {
                return m.def(src.val).copied().ok_or(shape("a matrix product"));
            }
        }
    }
    Ok(op)
}

/// The output a local of the front end stands for: an output the source
/// reads back or writes in part is held in a local of its name, stored to
/// the output at the end of `main` (lower.rs `shadow_outputs`,
/// `store_shadows`). GLSL reads and writes the output variable itself, so
/// the local is that variable ([`Tx::local_var`]) and the copy at the end
/// is not made ([`copy_outs`]). The output's slot, or `None` for another
/// local.
pub(super) fn shadowed_output(m: &Module<'_>, l: usize) -> Option<IoSlot> {
    let d = m.locals.get(l)?;
    if d.name.is_empty() {
        return None;
    }
    /* an element of an array output (aggregates.rs) */
    if let Some(s) = super::aggregates::local_slot(m, l) {
        return super::aggregates::output_element(m, s);
    }
    let o = m.outputs.iter().find(|o| o.name == d.name)?;
    Some(o.slot())
}

/// Mark the front end's copies of the shadowed outputs at the end of
/// `main` (a read of the local and a store of it to its output, after
/// everything else but the final `return`) [`Chain::Inner`]: not made.
/// A shadowed output whose copy is not found there is refused.
pub(super) fn copy_outs(m: &Module<'_>, uses: &[u16], chain: &mut [Chain]) -> Result<(), PassError> {
    let nodes = m.nodes_of(m.body);
    let mut end = nodes.len();
    if matches!(nodes.last(), Some(Node::Return)) {
        end -= 1;
    }
    let mut copied = [usize::MAX; 32];
    let mut n = 0;
    while end >= 2 {
        let (Node::Instr(a), Node::Instr(b)) = (nodes[end - 2], nodes[end - 1]) else { break };
        let (Some(&Op::LoadLocal { local, index: None, .. }), Some(&Op::StoreOutput { slot, src })) =
            (m.instr(a), m.instr(b))
        else {
            break;
        };
        if src.val.0 != a.0 || uses.get(a.0 as usize) != Some(&1) || shadowed_output(m, local.0 as usize) != Some(slot)
        {
            break;
        }
        let whole = (0..usize::from(width(m, src.val))).all(|c| usize::from(src.swizzle[c]) == c);
        if !whole || n == copied.len() {
            break;
        }
        chain[a.0 as usize] = Chain::Inner;
        chain[b.0 as usize] = Chain::Inner;
        copied[n] = local.0 as usize;
        n += 1;
        end -= 2;
    }
    for l in 0..m.locals.len() {
        if shadowed_output(m, l).is_some() && !copied[..n].contains(&l) {
            return Err(shape("an output read back whose copy at the end of main is not the front end's"));
        }
    }
    Ok(())
}

/// The 32-bit matrix a lowered `v * m` converts first ([`Tx::dot_matrix`]): a
/// variable or a part of one, or a structure uniform's member, read through
/// its chain.
#[derive(Clone, Copy)]
pub(super) enum DotMatrix {
    Place(Place),
    Member,
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// `v[k]` of the read `v` (an [`Origin::Element`] read, made as `x`):
    /// GLSL's `vector_extract` of the vector and the index, an
    /// `ir_constant` read through its `const_temp`, evaluated in that
    /// order (glsl_to_nir.cpp:2561-2562), which `nir_vector_extract`
    /// builds of an index that is no constant to it: a `mov` of each lane,
    /// then `nir_select_from_ssa_def_array`'s tree of `ilt` and `bcsel`
    /// (nir_builder.h:947-984), `nir_bcsel`'s arguments made last to
    /// first as GCC evaluates them. The readers read lane 0 of it.
    pub(super) fn vector_extract(&mut self, v: ValueId, x: Val) -> Result<Val, PassError> {
        let seen = lanes_read(self.m, v);
        if seen.count_ones() != 1 {
            return Err(shape("a vector read at an index whose readers read other lanes too"));
        }
        let k = x.swz[seen.trailing_zeros() as usize];
        let index = self.index(u32::from(k))?;
        let comps = self.b.sh.def(x.def).comps;
        let mut lanes = [DefId::NONE; 4];
        for (c, l) in lanes.iter_mut().enumerate().take(usize::from(comps)) {
            *l = self.swizzle(AluSrc::swz(x.def, &[c as u8]), 1)?;
        }
        let def = self.select(&lanes[..usize::from(comps)], index, 0)?;
        Ok(Val { def, swz: [0; 4] })
    }

    /// `_nir_select_from_array_helper` (nir_builder.h:947-959) of
    /// `arr[start..]`.
    pub(super) fn select(&mut self, arr: &[DefId], index: DefId, start: usize) -> Result<DefId, PassError> {
        if arr.len() == 1 {
            return Ok(arr[0]);
        }
        let mid = arr.len() / 2;
        let hi = self.select(&arr[mid..], index, start + mid)?;
        let lo = self.select(&arr[..mid], index, start)?;
        let c = self.b.load_const(32, &[(start + mid) as u64])?;
        let lt = self.b.alu_comps(NirOp::Ilt, 1, &[index.into(), c.into()])?;
        Ok(self.b.alu_comps(NirOp::Bcsel, 1, &[lt.into(), lo.into(), hi.into()])?)
    }

    /// The function temporary of the matrix local whose column 0 is local
    /// `base` (the declaration's name and precision).
    pub(super) fn matrix_local_var(&mut self, x: MatLocal) -> Result<VarId, PassError> {
        if let Some(&v) = self.locals.get(x.base).filter(|v| !v.is_none()) {
            /* it gave its place away (user_calls.rs `close_piece`) */
            if v == super::GAVE {
                self.b.sh.reopen();
                return Err(super::REOPENED);
            }
            return Ok(v);
        }
        let d = self.m.locals[x.base];
        if self.m.outputs.iter().any(|o| o.name == d.name) {
            return Err(shape("a matrix output read back (a local stands for it)"));
        }
        /* a mediump or lowp matrix local is stored at 16 bits
         * (precision.rs) */
        let var = match self.half_local_cols(x.base, d.name, x.cols)? {
            Some(v) => v,
            /* a call's `param` under its parameter's word (matrix_params.rs) */
            None if self.roles.get(x.base) == Some(&super::user_calls::Role::Param) => {
                let precision = match self.m.local_word_of(ir::LocalId(x.base as u32)) {
                    Some(w @ (GlslPrecision::High | GlslPrecision::Medium | GlslPrecision::Low)) => w as u8,
                    _ => HIGHP,
                };
                self.var(mode::FUNCTION_TEMP, d.ty.comps, x.cols, 0, precision, -1, d.name)?
            }
            None => self.var(mode::FUNCTION_TEMP, d.ty.comps, x.cols, 0, HIGHP, -1, d.name)?,
        };
        for j in 0..usize::from(x.cols) {
            if let Some(slot) = self.locals.get_mut(x.base + j) {
                *slot = var;
            }
        }
        Ok(var)
    }

    /// The variable of the matrix input whose column 0 is declaration `k`.
    pub(super) fn matrix_input_var(&mut self, k: usize) -> Result<VarId, PassError> {
        if !self.inputs[k].is_none() {
            return Ok(self.inputs[k]);
        }
        let d = self.m.inputs[k];
        let (_, rows, cols) = float_type(d.gl_type).ok_or(shape("an input of a type other than float"))?;
        let location = match d.kind {
            IoKind::Attribute => self.attrib_location(d.location, cols)?,
            _ => self.varying_location(k)?,
        };
        self.inputs[k] = self.io_var(mode::SHADER_IN, &d, rows, cols, 0, location)?;
        Ok(self.inputs[k])
    }

    /// The variable of the matrix output whose column 0 is declaration `k`
    /// (a varying).
    pub(super) fn matrix_output_var(&mut self, k: usize) -> Result<VarId, PassError> {
        if !self.outputs[k].is_none() {
            return Ok(self.outputs[k]);
        }
        let d = self.m.outputs[k];
        let (_, rows, cols) = float_type(d.gl_type).ok_or(shape("an output of a type other than float"))?;
        if d.kind != IoKind::Varying {
            return Err(shape("a matrix output other than a varying"));
        }
        let location = self.varying_location(k)?;
        self.outputs[k] = self.io_var(mode::SHADER_OUT, &d, rows, cols, 0, location)?;
        Ok(self.outputs[k])
    }

    /// The dereference of the matrix at `p`.
    pub(super) fn place_deref(&mut self, p: Place) -> Result<DefId, PassError> {
        match p {
            Place::Var(var) => Ok(self.b.deref_var(var)?),
            Place::Slot(s) => self.matrix_slot_deref(s),
            Place::Element(var, e) => {
                let index = self.index(u32::from(e))?;
                let d = self.b.deref_var(var)?;
                let i = self.b.sh.deref_array_create(d, index)?;
                self.b.insert(i)?;
                Ok(self.b.sh.instr(i).def)
            }
        }
    }

    /// The rows and the columns of the matrix at `p`.
    pub(super) fn place_shape(&self, p: impl Into<Place>) -> (u8, u8) {
        match p.into() {
            Place::Var(var) | Place::Element(var, _) => (self.b.sh.var(var).ty.vec, self.b.sh.var(var).ty.cols),
            Place::Slot(s) => {
                let l = self.slot_local(s).map_or(usize::MAX, |l| l.0 as usize);
                let cols = super::aggregates::matrix_member(self.m, l).map_or(0, |(_, x)| x.cols);
                (self.m.locals.get(l).map_or(0, |d| d.ty.comps), cols)
            }
        }
    }

    /// The bits of the matrix at `p` (precision.rs).
    pub(super) fn place_bits(&self, p: impl Into<Place>) -> u8 {
        match p.into() {
            Place::Var(var) | Place::Element(var, _) => self.var_bits(var),
            Place::Slot(s) => self.slot_local(s).map_or(32, |l| self.local_bits(l)),
        }
    }

    /// The local of the slot `s` of a local structure or array.
    fn slot_local(&self, s: super::aggregates::Slot) -> Option<ir::LocalId> {
        let super::aggregates::Holder::Local { first, .. } = s.holder else { return None };
        Some(ir::LocalId(first + u32::from(s.k)))
    }

    /// The place of the matrix whose column 0 is local `base`
    /// ([`matrix_at`]), its variable declared.
    fn local_place(&mut self, base: usize) -> Result<Place, PassError> {
        if let Some((s, _)) = super::aggregates::matrix_member(self.m, base) {
            self.holder_var(s.holder)?;
            return Ok(Place::Slot(s));
        }
        let l = matrix_local(self.m, base).ok_or(shape("a matrix local"))?;
        Ok(Place::Var(self.matrix_local_var(l)?))
    }

    /// The place of a matrix.
    pub(super) fn matrix_place(&mut self, x: Matrix) -> Result<Place, PassError> {
        Ok(match x {
            Matrix::Local(base) => self.local_place(base)?,
            Matrix::Input(k) => Place::Var(self.matrix_input_var(k)?),
            Matrix::Uniform(u) | Matrix::Element(u, _) => {
                let d = self.m.uniforms[u];
                let (_, rows, cols) = float_type(d.gl_type).ok_or(shape("a uniform of a type other than float"))?;
                /* a member's matrix has no variable of its own: its
                 * reads are its chain's (struct_uniforms.rs) */
                if !own_variable(&d) {
                    return Err(shape(if d.inner <= 1 && !d.name.starts_with("gl_") {
                        "a structure uniform's matrix member copied or converted whole (its chain's copy: not built)"
                    } else {
                        "a struct or built-in uniform"
                    }));
                }
                let var = self.uniform_var(u, rows, cols, BaseType::Float)?;
                match x {
                    Matrix::Element(_, e) => Place::Element(var, e),
                    _ => Place::Var(var),
                }
            }
        })
    }

    /// A read of a matrix column outside a matrix assignment (`m[j]`): the
    /// load `op` of a matrix local's or input's column, or `None` for any
    /// other read (a uniform's column is [`Tx::load`]'s own).
    pub(super) fn matrix_column_read(&mut self, op: Op) -> Result<Option<Val>, PassError> {
        let Some((x, j, _)) = column_read(self.m, op) else { return Ok(None) };
        if let Matrix::Uniform(_) | Matrix::Element(..) = x {
            return Ok(None);
        }
        let var = self.matrix_place(x)?;
        /* a member's column is its slot's read (aggregates.rs) */
        if let Place::Slot(_) = var {
            return Ok(None);
        }
        let def = self.column(var, j)?;
        Ok(Some(Val { def, swz: [0, 1, 2, 3] }))
    }

    /// The 32-bit matrix whose columns, in order, are `cols`, the column
    /// operands of the dot products of a lowered `v * m`: the operand
    /// lower_precision makes `f2fmp(m)`, which lower_mat_op_to_vec flattens
    /// ahead of the product (alu.rs [`Chain::DotColumn`]). `None` for a
    /// uniform that is no structure's member, a 16-bit variable or any other
    /// operand.
    pub(super) fn dot_matrix(&mut self, cols: &[ValueId]) -> Result<Option<DotMatrix>, PassError> {
        if super::matrix::member_columns(self.m, cols) {
            return Ok(Some(DotMatrix::Member));
        }
        let mut x0 = None;
        for (j, &c) in cols.iter().enumerate() {
            let Some((x, col, n)) = column_load(self.m, c) else { return Ok(None) };
            if matches!(x, Matrix::Uniform(_) | Matrix::Element(..))
                || usize::from(col) != j
                || usize::from(n) != cols.len()
            {
                return Ok(None);
            }
            if x0.is_some_and(|y| y != x) {
                return Ok(None);
            }
            x0 = Some(x);
        }
        let Some(x) = x0 else { return Ok(None) };
        let at = self.matrix_place(x)?;
        Ok((self.place_bits(at) == 32).then_some(DotMatrix::Place(at)))
    }

    /// The columns `cols` of the lowered `v * m` whose matrix is the
    /// 32-bit `x` ([`Tx::dot_matrix`]): `flattening_tmp = f2fmp(m)`
    /// column by column, its columns the dot products' operands.
    pub(super) fn dot_flatten(&mut self, x: DotMatrix, cols: &[ValueId]) -> Result<(), PassError> {
        let t = match x {
            DotMatrix::Place(at) => self.convert_matrix(at, 16)?,
            DotMatrix::Member => self.convert_element(cols, width(self.m, cols[0]), 16)?,
        };
        for (j, &c) in cols.iter().enumerate() {
            let at = self.mark(self.b.cursor);
            let def = self.column(t, j as u8)?;
            self.vals[c.0 as usize] = Val { def, swz: [0, 1, 2, 3] };
            self.first[c.0 as usize] = self.made_since(at);
        }
        Ok(())
    }

    /// `m[j]` of the matrix `x`: the index's `const_temp` read,
    /// then `deref_var` and `deref_array` (glsl_to_nir.cpp:2916-2929),
    /// then `load_deref` of the column.
    pub(super) fn column(&mut self, x: impl Into<Place>, j: u8) -> Result<DefId, PassError> {
        let x = x.into();
        let deref = self.matrix_element(x, j)?;
        self.load_deref(deref, self.place_shape(x).0)
    }

    /// The deref of column `j` of the matrix `x` (an index's `const_temp`
    /// read first, glsl_to_nir.cpp:2916-2929).
    pub(super) fn matrix_element(&mut self, x: impl Into<Place>, j: u8) -> Result<DefId, PassError> {
        let index = self.index(u32::from(j))?;
        let d = self.place_deref(x.into())?;
        let i = self.b.sh.deref_array_create(d, index)?;
        self.b.insert(i)?;
        Ok(self.b.sh.instr(i).def)
    }

    /// The left-hand side of an assignment to the column `x` alone
    /// ([`column_store`]): the index's `const_temp` read, `deref_var` and
    /// `deref_array`, before the instructions of the assignment
    /// (glsl_to_nir.cpp:1918-1919, as [`Tx::lhs`]).
    pub(super) fn column_lhs(&mut self, x: MatLocal) -> Result<DefId, PassError> {
        let var = self.matrix_local_var(MatLocal { base: x.base, col: 0, cols: x.cols })?;
        let at = self.statement_start();
        let (deref, _) = self.at(at, |t| {
            let index = t.index(u32::from(x.col))?;
            let d = t.b.deref_var(var)?;
            let i = t.b.sh.deref_array_create(d, index)?;
            t.b.insert(i)?;
            Ok(t.b.sh.instr(i).def)
        })?;
        Ok(deref)
    }

    /// Column `j` of `x`, read: a uniform's through the uniforms' own read
    /// ([`Tx::load`]), which is the same deref chain.
    fn matrix_column(&mut self, x: Matrix, j: u8) -> Result<DefId, PassError> {
        let var = self.matrix_place(x)?;
        self.column(var, j)
    }

    /// `nir_build_deref_array_imm` (nir_builder.h): the index a
    /// `load_const` of the deref's bit size, then the `deref_array`.
    pub(super) fn array_imm(&mut self, parent: DefId, j: u8) -> Result<DefId, PassError> {
        let k = self.b.load_const(32, &[u64::from(j)])?;
        let i = self.b.sh.deref_array_create(parent, k)?;
        self.b.insert(i)?;
        Ok(self.b.sh.instr(i).def)
    }

    /// `dst = src` of two whole matrices of `cols` columns: glsl_to_nir's
    /// `nir_copy_deref` of the left-hand side's deref and the right-hand
    /// side's, made in that order (glsl_to_nir.cpp:1903-1913), as
    /// `nir_lower_var_copies` lowers it (nir_lower_var_copies.c:51-91, at
    /// gl_nir_linker.c:1360): for each column the source's element and the
    /// destination's (the call's arguments, which GCC evaluates last to
    /// first: the drm-shim prints have the source's first), the load and
    /// the store. The last store.
    pub(super) fn copy(&mut self, dst: impl Into<Place>, src: impl Into<Place>, cols: u8) -> Result<(), PassError> {
        let dst = dst.into();
        let dd = self.place_deref(dst)?;
        let sd = self.place_deref(src.into())?;
        let rows = self.place_shape(dst).0;
        for j in 0..cols {
            let s = self.array_imm(sd, j)?;
            let d = self.array_imm(dd, j)?;
            let v = self.load_deref(s, rows)?;
            self.store_deref(d, v, rows, (1 << rows) - 1)?;
        }
        Ok(())
    }

    /// A store of an assignment to a whole matrix ([`Origin::Column`]): the
    /// whole assignment, at its first column's store; nothing at the
    /// others'.
    pub(super) fn matrix_store(&mut self, v: ValueId) -> Result<(), PassError> {
        let m = self.m;
        let Some(Origin::Column { col, rhs, .. }) = m.origin_of(v) else { return Err(shape("a matrix assignment")) };
        if col != 0 {
            return Ok(());
        }
        let (first, n) = assignment_of(m, v.0 as usize).ok_or(shape("a matrix assignment"))?;
        /* the values of the assignment were not made at their place
         * ([`matrices`]); anything made since the previous assignment
         * belongs to a later one, which GLSL makes after this one */
        if self.b.sh.block_last_instr(self.block) != self.last_store {
            return Err(shape("a matrix assignment after a value of a later statement"));
        }
        /* the declaration of a local nothing reads (statements.rs
         * `unread_matrices`): its assignment_tmp alone */
        if self.chain[first] == Chain::InitTmp {
            return self.unread_matrix_init(first, n);
        }
        let dst = match lhs_of(m, first, n)? {
            Lhs::Local(base) => self.local_place(base)?,
            Lhs::Output(k) => Place::Var(self.matrix_output_var(k)?),
        };
        let want = self.place_bits(dst);
        /* the value of `++m`: its assignment_tmp ([`Tx::matrix_step`]) */
        if let (MatRhs::Expression, Some(x)) = (rhs, step_value(m, first, n)) {
            let tmp = self.flat(x.first + 2);
            if tmp.is_none() {
                return Err(shape("a matrix step's value whose step is not made first"));
            }
            let src = match (self.var_bits(tmp), want) {
                (16, 32) => {
                    return Err(shape(
                        "a 16-bit matrix copied to a 32-bit one (lower_precision's lowerp temporary, not built)",
                    ))
                }
                (32, 16) => self.convert_matrix(tmp, 16)?,
                _ => tmp,
            };
            self.copy(dst, src, n)?;
            return self.end_statement();
        }
        /* the value of `m++`: `dst = _post_incdec_tmp`, the copy of the
         * columns read before the step ([`post_step_value`]), lowered as
         * [`Tx::copy`] lowers it */
        if let (MatRhs::Expression, Some(_)) = (rhs, post_step_value(m, first, n)) {
            let dd = self.place_deref(dst)?;
            let rows = self.place_shape(dst).0;
            for j in 0..n {
                let v = self.vals[store_src(m, first + usize::from(j))?.val.0 as usize];
                if v.def.is_none() || self.b.sh.def(v.def).bits != want || self.b.sh.def(v.def).comps != rows {
                    return Err(shape("a matrix's value before its step of another width than the assignment's"));
                }
                if v.swz[..usize::from(rows)].iter().enumerate().any(|(k, &c)| usize::from(c) != k) {
                    return Err(shape("a matrix's value before its step read through a swizzle"));
                }
                let d = self.array_imm(dd, j)?;
                self.store_deref(d, v.def, rows, (1 << rows) - 1)?;
            }
            return self.end_statement();
        }
        /* a uniform array's element passed to a call's matrix `param`
         * (matrix_params.rs) */
        if super::matrix_params::element(m, self.roles, first, n).is_some() {
            self.matrix_param_element(dst, first, n)?;
            return self.end_statement();
        }
        /* a `const` local's folded initializer ([`const_matrix`]) */
        if const_matrix(m, first, n) {
            self.local_constant_store(dst, first, n)?;
            return self.end_statement();
        }
        match copy_rhs(m, rhs, first, n) {
            MatRhs::Variable => {
                let (x, _) = variable_of(m, first, n)?;
                let src = self.matrix_place(x)?;
                /* a 32-bit matrix stored to a 16-bit one is `f2fmp` of
                 * it, an expression GLSL flattens (precision.rs) */
                let src =
                    match (self.place_bits(src), want) {
                        /* a 16-bit argument of a call's matrix `param`
                         * (matrix_params.rs) */
                        (16, 32) if self.roles.get(first_local(m, first)) == Some(&super::user_calls::Role::Param) => {
                            self.matrix_param_lowerp(src, n)?.into()
                        }
                        (16, 32) => return Err(shape(
                            "a 16-bit matrix copied to a 32-bit one (lower_precision's lowerp temporary, not built)",
                        )),
                        (32, 16) => self.convert_matrix(src, 16)?.into(),
                        _ => src,
                    };
                self.copy(dst, src, n)?;
            }
            MatRhs::Expression => {
                let roots = roots_of(m, first, n)?;
                let t = self.flatten(&roots[..usize::from(n)])?;
                /* the expression's root conversion, flattened (precision.rs) */
                let t = if self.var_bits(t) == want { t } else { self.convert_matrix(t, want)? };
                self.copy(dst, t, n)?;
            }
            /* a global's instruction (mat_ctor.rs); a member of a global
             * structure is set by a statement (the structure's initializer
             * is no assignment to its member), as a local's is */
            MatRhs::Constructor if super::mat_ctor::global_constant(m, first, n).is_some() => match dst {
                Place::Var(var) => return self.global_matrix_instruction(var, first, n),
                Place::Slot(_) | Place::Element(..) => {
                    let values = super::mat_ctor::global_constant(m, first, n);
                    self.constant_store(dst, values.ok_or(shape("a matrix constructor of constants"))?, n)?;
                }
            },
            MatRhs::Constructor if super::matrix_params::constant(m, self.roles, first, n).is_some() => {
                self.matrix_param_constant(dst, first, n)?;
            }
            MatRhs::Constructor if local_constant(m, first, n).is_some() => {
                self.local_constant_store(dst, first, n)?;
            }
            /* a constructor of no constants: its `mat_ctor`, copied
             * (mat_ctor.rs) */
            MatRhs::Constructor if super::mat_ctor::form(m, self.uses, first, n).is_some() => {
                let t = self.matrix_constructor(first, n)?;
                let t = if self.var_bits(t) == want { t } else { self.convert_matrix(t, want)? };
                self.copy(dst, t, n)?;
            }
            MatRhs::Constructor => return Err(constructor(m, first, n)),
        }
        self.end_statement()
    }

    /// A store of a step by one of a whole matrix local ([`MatStep`]): the
    /// whole step at its column 0's store, nothing at the others'. GLSL's
    /// `m = m + 1.0`, flattened as any matrix expression ([`Tx::flatten`]);
    /// when the step's value is read ([`step_value`]), `assignment_tmp =
    /// m + 1.0; m = assignment_tmp;` (`do_assignment` with an r-value,
    /// ast_to_hir.cpp:1083-1092), the temporary's precision as
    /// `find_lowerable_rvalues` gives a compiler temporary of a lowered
    /// tree (lower_precision.cpp:593-606), kept for the read.
    pub(super) fn matrix_step(&mut self, v: ValueId) -> Result<(), PassError> {
        let m = self.m;
        let x = step_at(m, v.0 as usize).ok_or(shape("a matrix step"))?;
        if x.first + 2 != v.0 as usize {
            return Ok(());
        }
        if self.b.sh.block_last_instr(self.block) != self.last_store {
            return Err(shape("a matrix assignment after a value of a later statement"));
        }
        let n = x.cols;
        let mut roots = [ValueId(0); 4];
        for (j, r) in roots.iter_mut().enumerate().take(usize::from(n)) {
            *r = ValueId((x.first + 3 * j + 1) as u32);
        }
        let dst = self.local_place(x.base)?;
        let want = self.place_bits(dst);
        let t = self.flatten(&roots[..usize::from(n)])?;
        let read = (0..m.instrs.len()).any(|i| {
            matches!(m.origin_of(ValueId(i as u32)), Some(Origin::Column { col: 0, rhs: MatRhs::Expression, .. }))
                && step_value(m, i, n) == Some(x)
        });
        let t = if read {
            let half = self.var_bits(t) == 16;
            let tmp = self.var(mode::FUNCTION_TEMP, self.b.sh.var(t).ty.vec, n, 0, 0, -1, "assignment_tmp")?;
            let var = self.b.sh.var_mut(tmp);
            if half {
                var.ty.base = BaseType::Float16;
                var.precision = GlslPrecision::Medium as u8;
            } else {
                var.precision = GlslPrecision::High as u8;
            }
            self.copy(tmp, t, n)?;
            self.set_flat(v.0 as usize, tmp)?;
            tmp
        } else {
            t
        };
        let t = if self.var_bits(t) == want { t } else { self.convert_matrix(t, want)? };
        self.copy(dst, t, n)?;
        self.end_statement()
    }

    /// `p = c` of the matrix local `dst` and the constant `c` of a
    /// constructor of constants ([`local_constant`]). ast_to_hir folds the
    /// constructor to an `ir_constant` (ast_function.cpp:2349-2361); a
    /// declaration's `assignment_tmp = c; p = assignment_tmp;`
    /// (`do_assignment` with an r-value, ast_to_hir.cpp:1083-1092) is
    /// `p = c` once tree grafting has moved the constant to the
    /// temporary's one read (opt_tree_grafting.cpp:366-395), and the
    /// declaration's constant initializer is stored at the top of `main`
    /// (mat_ctor.rs [`super::mat_ctor::local_initializers`]). glsl_to_nir
    /// makes the constant a `const_temp` of the matrix type with that
    /// constant initializer, read through its deref (glsl_to_nir.cpp
    /// :2833-2847), and the assignment a copy (:1903-1913), lowered column
    /// by column ([`Tx::copy`]); the `const_temp`'s initializer goes at
    /// the top of the function in the order of the reads (vars.rs
    /// [`Tx::initializers_of`]).
    fn local_constant_store(&mut self, dst: impl Into<Place>, first: usize, n: u8) -> Result<(), PassError> {
        let values = local_constant(self.m, first, n).ok_or(shape("a matrix constructor of constants"))?;
        self.constant_store(dst.into(), values, n)
    }

    /// `dst = c` of the constant matrix `values`
    /// ([`Tx::local_constant_store`]).
    fn constant_store(&mut self, dst: Place, values: [[u32; 4]; 4], n: u8) -> Result<(), PassError> {
        let rows = self.place_shape(dst).0;
        let ct = self.var(mode::FUNCTION_TEMP, rows, n, 0, 0, -1, "const_temp")?;
        self.param_mat_consts
            .push(self.arena, (ct, values, self.region))
            .map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
        /* into a 16-bit local, `p = f2fmp(c)` (lower_precision.cpp
         * :1160-1191), flattened column by column as a global's is
         * (mat_ctor.rs `Tx::global_matrix_instruction`) */
        let src = if self.place_bits(dst) == 16 { self.convert_matrix(ct, 16)? } else { ct };
        self.copy(dst, src, n)
    }

    /// The initializer of constants of a matrix local nothing reads
    /// (statements.rs `unread_matrices`): `assignment_tmp = c`, which dead
    /// code leaves when it removes the local and `p = assignment_tmp` (and,
    /// for a 16-bit local, the conversion of it). The temporary has the
    /// constant's type and no precision (lower_precision.cpp:593-606: none
    /// for a constant).
    fn unread_matrix_init(&mut self, first: usize, n: u8) -> Result<(), PassError> {
        let l = first_local(self.m, first);
        let d = self.m.locals.get(l).ok_or(shape("a matrix local"))?;
        let tmp = self.var(mode::FUNCTION_TEMP, d.ty.comps, n, 0, 0, -1, "assignment_tmp")?;
        self.local_constant_store(tmp, first, n)?;
        self.end_statement()
    }

    /// `t = -c` of the literal `c` read by a matrix expression (a
    /// `mat_op_to_vec` temporary, lower_mat_op_to_vec.cpp:343-356): the
    /// literal, its `fneg` and the store, one statement.
    fn negated_literal(&mut self, t: VarId, c: Src) -> Result<(), PassError> {
        let deref = self.lhs(t)?;
        let (x, swz) = self.lanes(c, 1, 1)?;
        let x = self.swizzle(AluSrc::swz(x, &swz[..1]), 1)?;
        self.b.fp_math_ctrl = fp::PRESERVE_INF;
        let neg = self.b.alu(NirOp::Fneg, &[AluSrc::from(x)]);
        self.b.fp_math_ctrl = fp::FAST_MATH;
        self.store_deref(deref, neg?, 1, 1)?;
        self.end_statement()
    }

    /// `flattening_tmp = e` of the matrix expression whose columns are
    /// `roots`, as `do_mat_op_to_vec` leaves it: an operand that is a
    /// matrix expression flattened first (`do_expression_flattening` moves
    /// the inner expressions out before the outer one, operand by
    /// operand), each operand that is a literal stored in a
    /// `mat_op_to_vec` temporary, in operand order
    /// (lower_mat_op_to_vec.cpp:385-412), then one assignment per column,
    /// `flattening_tmp[j] = op(a[j], b[j])` (a scalar operand read whole for
    /// each column), its left-hand side made first (glsl_to_nir.cpp
    /// :1918-1919). The temporary.
    fn flatten(&mut self, roots: &[ValueId]) -> Result<VarId, PassError> {
        let m = self.m;
        let n = roots.len() as u8;
        let e = expression(m, self.uses, roots)?;
        let rows = e.rows;
        /* a lowered matrix expression is 16-bit, its operands read at 16
         * bits (precision.rs) */
        let half = self.medium(roots[0]);
        let bits = if half { 16 } else { 32 };
        let mut temps = [VarId::NONE; 2];
        for k in 0..e.arity {
            match e.ops[k] {
                Operand::Expr(sub) => {
                    temps[k] = self.flatten(&sub[..roots.len()])?;
                    /* a lowered root under a 32-bit expression, or the
                     * reverse: the conversion, flattened next */
                    if self.var_bits(temps[k]) != bits {
                        temps[k] = self.convert_matrix(temps[k], bits)?;
                    }
                }
                /* a matrix variable of the other width is the operand's
                 * conversion, an expression flattened first */
                /* matrixCompMult's lowered body converts each column it
                 * reads (lower_precision.cpp `map_builtin`: its
                 * parameters mediump), below */
                Operand::Matrix(_) if comp_mult(m, roots[0]) => {}
                Operand::Matrix(x) => {
                    let var = self.matrix_place(x)?;
                    match (self.place_bits(var), bits) {
                        (from, to) if from != to => temps[k] = self.convert_matrix(var, to)?,
                        _ => {}
                    }
                }
                Operand::Element(sub) if self.reads_half(sub[0])? != half => {
                    temps[k] = self.convert_element(&sub[..roots.len()], rows, bits)?;
                }
                _ => {}
            }
        }
        for k in 0..e.arity {
            match e.ops[k] {
                Operand::Literal(c) => {
                    /* a temporary of the literal's type (a float, fp16 in a
                     * lowered tree), as `ir_variable(orig_expr->operands[i]
                     * ->type, ..)` */
                    let t = if half {
                        self.plain_half_temp("mat_op_to_vec", 1)?
                    } else {
                        self.temp("mat_op_to_vec", 1, 0)?
                    };
                    self.half = half;
                    let r = match m.def(c) {
                        /* `-2.0 * m`: ast_to_hir's `neg` of the literal,
                         * which no GLSL pass folds before this one; the
                         * temporary is stored the negation, its source
                         * the literal of the tree's width */
                        Some(&Op::Alu(AluOp::Fneg, [x, ..])) => self.negated_literal(t, x),
                        _ => self.store(t, 1, Src { val: c, swizzle: [0; 4] }, 1, false),
                    };
                    self.half = false;
                    r?;
                    temps[k] = t;
                }
                Operand::Scalar(s) => {
                    /* its `mat_op_to_vec`'s assignment (glsl_ir.rs
                     * `matrix_scalar`) */
                    self.deferred(s)?;
                    if half {
                        temps[k] = self.half_scalar_operand(s)?;
                    }
                }
                _ => {}
            }
        }
        let t = self.var(mode::FUNCTION_TEMP, rows, n, 0, 0, -1, "flattening_tmp")?;
        if half {
            self.b.sh.var_mut(t).ty.base = BaseType::Float16;
        }
        for j in 0..n {
            let index = self.index(u32::from(j))?;
            let d = self.b.deref_var(t)?;
            let i = self.b.sh.deref_array_create(d, index)?;
            self.b.insert(i)?;
            let lhs = self.b.sh.instr(i).def;
            if let (Operand::Matrix(a), Operand::Matrix(b), 1..) = (e.ops[0], e.ops[1], e.product) {
                /* `mul(a[0], b[j].x)`, then `add(acc, mul(a[i], b[j][i]))`
                 * (do_mul_mat_mat, :144-158): b's element a swizzle of
                 * its column read (get_element, :104-110) */
                let mut acc = DefId::NONE;
                for k in 0..e.product {
                    let col = if temps[0].is_none() { self.matrix_column(a, k)? } else { self.column(temps[0], k)? };
                    let bj = if temps[1].is_none() { self.matrix_column(b, j)? } else { self.column(temps[1], j)? };
                    let x = self.swizzle(AluSrc::swz(bj, &[k]), 1)?;
                    let term =
                        self.b.alu_comps(NirOp::Fmul, rows, &[col.into(), AluSrc::swz(x, &[0; 4][..rows as usize])])?;
                    acc =
                        if k == 0 { term } else { self.b.alu_comps(NirOp::Fadd, rows, &[acc.into(), term.into()])? };
                }
                self.store_deref(lhs, acc, rows, (1 << rows) - 1)?;
                continue;
            }
            let mut srcs = [AluSrc::from(DefId::NONE); 2];
            for k in 0..e.arity {
                srcs[k] = match e.ops[k] {
                    Operand::Matrix(x) if temps[k].is_none() => {
                        let col = self.matrix_column(x, j)?;
                        let from = self.b.sh.def(col).bits;
                        if from == bits {
                            AluSrc::from(col)
                        } else {
                            let op = if half { NirOp::F2fmp } else { NirOp::F2f32 };
                            AluSrc::from(self.b.alu(op, &[AluSrc::from(col)])?)
                        }
                    }
                    Operand::Element(sub) if temps[k].is_none() => {
                        AluSrc::from(self.element_column(sub[usize::from(j)])?)
                    }
                    Operand::Matrix(_) | Operand::Expr(_) | Operand::Element(_) => {
                        AluSrc::from(self.column(temps[k], j)?)
                    }
                    Operand::Scalar(_) if !temps[k].is_none() => {
                        let d = self.b.deref_var(temps[k])?;
                        let x = self.load_deref(d, 1)?;
                        AluSrc::swz(x, &[0; 4][..rows as usize])
                    }
                    Operand::Scalar(s) => {
                        let op = *m.def(s).ok_or(shape("a matrix operand"))?;
                        let x = self.load(op)?;
                        /* a 16-bit scalar read whole by a lowered matrix
                         * expression is read as it is; by a 32-bit one it
                         * would be lowerp's (precision.rs) */
                        if !half && self.b.sh.def(x.def).bits == 16 {
                            return Err(shape(
                                "a 16-bit scalar read by a 32-bit matrix expression (lower_precision's lowerp \
                                 temporary, not built)",
                            ));
                        }
                        AluSrc::swz(x.def, &[x.swz[0]; 4][..rows as usize])
                    }
                    Operand::Literal(_) => {
                        let d = self.b.deref_var(temps[k])?;
                        let x = self.load_deref(d, 1)?;
                        AluSrc::swz(x, &[0; 4][..rows as usize])
                    }
                };
            }
            self.b.fp_math_ctrl = e.ctrl;
            let value = self.b.alu_comps(e.op, rows, &srcs[..e.arity]);
            self.b.fp_math_ctrl = fp::FAST_MATH;
            self.store_deref(lhs, value?, rows, (1 << rows) - 1)?;
        }
        Ok(t)
    }
}
