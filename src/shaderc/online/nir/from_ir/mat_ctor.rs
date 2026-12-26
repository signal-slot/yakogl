// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Matrix constructors (#25304): a global matrix whose initializer is a
//! constructor of constants (`const highp mat2 in0 = mat2(0.6, 0.7, -1.0,
//! 0.4);`, and the same without `const`).
//!
//! The front end stores such a global's columns at the top of `main` from
//! the folded constructor (lower.rs `declare_globals`, [`Origin::Column`]
//! of a constructor). GLSL makes the initializer two things, read off
//! Mesa's print before the first `nir_lower_vars_to_ssa` (hand case
//! `global_constant_matrices`):
//!
//! - the variable's constant initializer (ast_to_hir.cpp:4904), which
//!   `nir_lower_variable_initializers` stores at the top of `main` after
//!   `main`'s own locals' (gl_nir_linker.c:148: the shader's variables
//!   first with the cursor at the top of the function, then its locals with
//!   the cursor at the top again, nir_lower_variable_initializers.c
//!   :61-121), column by column (`build_constant_load`, :28-57: a
//!   `load_const` index, `deref_array`, the column's `load_const` and its
//!   store);
//! - the assignment of the global's initializer, `assignment_tmp =
//!   constant; g = assignment_tmp;` (ast_to_hir.cpp `do_assignment`),
//!   which runs where the global initializers run, inlined at the start of
//!   `main` after its initializers: the constant's own `const_temp` (of the
//!   matrix type, no precision) initialized first, then the two copies,
//!   each lowered column by column as `nir_lower_var_copies` does
//!   (locals.rs [`Tx::copy`]), one global after the other in the order of
//!   their declarations.
//!
//! The global's own reads are those of any matrix local (locals.rs). A
//! `const` global's initializer is marked (`Origin::Column { konst }`,
//! lower.rs `mark_const_columns`), and its columns are then GLSL's constant
//! expressions (the variable's `constant_value`, ast_to_hir.cpp:4870,
//! ir_constant_expression.cpp:920-944): glsl_const.rs evaluates them where
//! ast_to_hir evaluates (a constructor's or call's argument, a declaration's
//! initializer). An operation of such globals alone (`in0 / in1`) is an
//! operation like any other, as ast_to_hir builds it: it folds no operator.
//! A matrix local's declaration whose initializer is a constant expression
//! (`highp mat2 res = in0 / in1;`) also gets that constant as the
//! variable's constant initializer (ast_to_hir.cpp:4904), which
//! `nir_lower_variable_initializers` stores at the top of `main` with the
//! other locals' ([`local_initializers`], [`Tx::matrix_local_initializer`]);
//! the assignment of the operation follows in the body. A global without
//! `const` has no constant value (`constant_value` is NULL,
//! ast_to_hir.cpp:4870-4871), so a local's initializer that reads it is
//! no constant expression.
//!
//! A constructor of no constants (`mat2(a, b)`, `mat3(s)`, `mat2(m4)`) is
//! GLSL's `mat_ctor` temporary ([`Tx::matrix_constructor`], hand case
//! in from_ir_locals_tests.rs). The front end keeps no argument list: it
//! stores each column, through a temporary of no name where a column takes
//! lanes of several values or constants (lower.rs `matrix_constructor`).
//! [`form`] reads the arguments back off the columns' lanes, and only
//! where they say one thing: each argument a variable's whole value, or
//! `b2f` or `i2f` of a bool's or int's whole value (GLSL converts each
//! argument whole, ast_function.cpp:2416-2435), its lanes in column-major
//! order; one scalar on the diagonal; or the columns of a matrix with the
//! identity's lanes past them. `matN(m)` of a matrix of the same size
//! gives the IR `matN(m[0], ..)` gives; it is read as `matN(m)`, GLSL's
//! `mat_ctor_mat` copy, which gives Mesa's words for the dEQP-GLES2
//! programs of both (`conversions.matrix_to_matrix`). Refused: a computed
//! argument, a swizzle, a constant among the arguments and one value read
//! for two arguments.
//!
//! A constructor that is itself the matrix of a product (`mat3(u[0].xyz,
//! u[1].xyz, u[2].xyz) * v`) is stored to no matrix: the IR has the
//! product's terms alone, each of a column's value. [`product_of_ctor`]
//! takes one column per argument, a uniform's 32-bit read or its first
//! lanes; the `mat_ctor` is built where GLSL meets the constructor, ahead
//! of the statements of the vector ([`product_ctors`]), and the product
//! reads its columns (matrix.rs [`Tx::mat_vec`]).

use super::locals::{matrix_local, store_src, MatLocal};
use super::vars::HIGHP;
/* the parent's imports and items, as the other files of the translation */
use super::*;

/// The global matrix whose column 0 is local `base` (of `cols` columns),
/// stored whole once by the assignment whose first store is instruction
/// `first`, a constructor of constants only: its columns' values, or
/// `None` for any other matrix.
pub(super) fn global_constant(m: &Module<'_>, first: usize, cols: u8) -> Option<[[u32; 4]; 4]> {
    let mut values = [[0u32; 4]; 4];
    for j in 0..usize::from(cols) {
        let Some(&Op::StoreLocal { local, src, index: None, .. }) = m.instrs.get(first + j) else { return None };
        if local.0 >= u32::from(m.global_locals) {
            return None;
        }
        let Some(&Op::ConstF32(bits)) = m.def(src.val) else { return None };
        for (r, v) in values[j].iter_mut().enumerate() {
            *v = bits[usize::from(src.swizzle[r]) & 3];
        }
    }
    Some(values)
}

/// The global matrices initialized by a constructor of constants
/// ([`global_constant`]): (the matrix, the first store of its
/// initializer), in the order of the declarations.
fn globals<'m>(m: &'m Module<'_>) -> impl Iterator<Item = (MatLocal, usize)> + 'm {
    (0..m.instrs.len()).filter_map(move |i| {
        let Some(Origin::Column { col: 0, rhs: crate::shaderc::online::ir::MatRhs::Constructor, .. }) =
            m.origin_of(ValueId(i as u32))
        else {
            return None;
        };
        let Op::StoreLocal { local, .. } = m.instrs[i] else { return None };
        let x = matrix_local(m, local.0 as usize)?;
        global_constant(m, i, x.cols)?;
        Some((x, i))
    })
}

/// Refused: a global stored whole by more than its initializer (the IR
/// does not keep which store is the initializer then).
pub(super) fn global_constants(m: &Module<'_>) -> Result<(), PassError> {
    for (x, first) in globals(m) {
        let of =
            |l: crate::shaderc::online::ir::LocalId| (x.base..x.base + usize::from(x.cols)).contains(&(l.0 as usize));
        for (i, op) in m.instrs.iter().enumerate() {
            if matches!(*op, Op::StoreLocal { local, .. } if of(local))
                && !(first..first + usize::from(x.cols)).contains(&i)
            {
                return Err(shape("a global matrix of constants stored again"));
            }
        }
    }
    Ok(())
}

/// Whether instruction `i` is the first column store of a matrix local's
/// declaration with an initializer (`highp mat2 r = e;`, not `r = e;`): a
/// local of `main` declared with one (`Module::local_init`), and the first
/// assignment to the whole matrix there is.
pub(super) fn declaration(m: &Module<'_>, i: usize) -> Option<MatLocal> {
    let Some(Origin::Column { col: 0, .. }) = m.origin_of(ValueId(i as u32)) else { return None };
    let Op::StoreLocal { local, index: None, .. } = m.instrs[i] else { return None };
    if local.0 < u32::from(m.global_locals) || !m.local_init_of(local) {
        return None;
    }
    let x = matrix_local(m, local.0 as usize).filter(|x| x.col == 0)?;
    let earlier = m.instrs[..i].iter().any(|op| matches!(*op, Op::StoreLocal { local: l, .. } if l == local));
    (!earlier).then_some(x)
}

/// The constant initializers of the matrix locals declared with a constant
/// expression (this file's head), one entry per column local as
/// [`Tx::inits`] holds them: (the column's local, its lanes). Of the
/// module `m` the translation reads, the constants `k` of the source's
/// values (mod.rs `translate`). A constant expression whose value is not
/// computed here (a matrix product, glsl_const.rs) is refused by name.
pub(super) fn local_initializers<'a>(
    m: &Module<'_>,
    k: &[glsl_const::K],
    chain: &[Chain],
    arena: &Arena<'a>,
    inits: &mut AVec<'a, (u32, [u32; 4])>,
) -> Result<(), PassError> {
    for i in 0..m.instrs.len() {
        let Some(x) = declaration(m, i) else { continue };
        /* a local nothing reads has no declaration left (statements.rs) */
        if chain[i] == Chain::InitTmp {
            continue;
        }
        let mut cols = [[0u32; 4]; 4];
        let mut all = true;
        for (j, col) in cols.iter_mut().enumerate().take(usize::from(x.cols)) {
            let Some(&Op::StoreLocal { local, index: None, .. }) = m.instrs.get(i + j) else {
                return Err(shape("a matrix declaration the IR does not store whole"));
            };
            if local.0 as usize != x.base + j {
                return Err(shape("a matrix declaration the IR does not store whole"));
            }
            match glsl_const::initializer(m, k, ValueId((i + j) as u32))? {
                Some(b) => *col = b,
                None => all = false,
            }
        }
        if !all {
            continue;
        }
        for (j, col) in cols.iter().enumerate().take(usize::from(x.cols)) {
            inits.push(arena, ((x.base + j) as u32, *col)).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
        }
    }
    Ok(())
}

/// A lane of a constructor's column, as the IR gives it: a lane of a
/// value, or a constant's bits.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Lane {
    Of(ValueId, u8),
    Const(u32),
}

/// What a matrix constructor of no constants was, read off its columns
/// (lower.rs `matrix_constructor` makes each column of the arguments,
/// through a temporary of no name when it takes lanes of several values
/// or constants). GLSL builds each form as `emit_inline_matrix_constructor`
/// does (ast_function.cpp:1698-1960).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Form {
    /// `matN(a, b, ..)`: the arguments' reads in order, each a variable's
    /// whole value, its lanes taken in column-major order (`n` of them).
    Args { args: [ValueId; 16], n: u8 },
    /// `matN(s)`: the scalar's read, on the diagonal.
    Scalar(ValueId),
    /// `matN(m)` of a matrix `m`: the reads of its `cols` columns of
    /// `rows` lanes (the first of them read).
    Matrix { x: super::locals::Matrix, col0: ValueId, cols: u8, rows: u8 },
}

/// A matrix constructor of no constants: its form, the rows of its
/// columns, and the front end's instructions that build it (the reads of
/// the arguments, the temporaries' stores and reads), which the
/// translation does not make at their place.
#[derive(Clone, Copy, Debug)]
pub(super) struct Ctor {
    pub(super) form: Form,
    pub(super) rows: u8,
}

/// Whether `op` reads a variable's value whole: an input, a uniform, or a
/// named local (the front end's temporaries have no name).
fn variable_read(m: &Module<'_>, v: ValueId) -> bool {
    match m.def(v) {
        Some(&Op::LoadInput { .. } | &Op::LoadUniform { .. }) => true,
        Some(&Op::LoadLocal { local, index: None, .. }) => {
            m.locals.get(local.0 as usize).is_some_and(|d| !d.name.is_empty())
        }
        _ => false,
    }
}

/// The read `x` of a bool scalar `b2f(x)` converts to the float a
/// matrix constructor's argument is (ast_function.cpp:2416-2435): a
/// variable's read read by the conversion alone. GLSL grafts a local's
/// right-hand side into it (statements.rs).
fn converted(m: &Module<'_>, uses: &[u16], d: ValueId) -> Option<ValueId> {
    converted_arg(m, uses, d).filter(|&x| width(m, x) == 1)
}

/// The read `x` of a bool or int vector `b2f(x)` or `i2f(x)` converts
/// whole to the floats a matrix constructor's argument is
/// (ast_function.cpp:2416-2435, `convert_component`): a variable's read
/// read by the conversion alone, all its lanes in order. GLSL's
/// `mat_ctor_vec = b2f(x)`, which tree grafting moves into the column's
/// store where the argument fills one column.
fn converted_arg(m: &Module<'_>, uses: &[u16], d: ValueId) -> Option<ValueId> {
    let Some(&Op::Alu(crate::shaderc::online::ir::AluOp::B2f | crate::shaderc::online::ir::AluOp::I2f, s)) = m.def(d)
    else {
        return None;
    };
    let x = s[0].val;
    let read =
        matches!(m.def(x), Some(Op::LoadInput { .. } | Op::LoadUniform { .. } | Op::LoadLocal { index: None, .. }));
    let w = width(m, d);
    let whole = width(m, x) == w && (0..usize::from(w)).all(|l| usize::from(s[0].swizzle[l]) == l);
    (read && whole && uses.get(x.0 as usize) == Some(&1)).then_some(x)
}

/// The lanes of the columns of the assignment whose column stores start
/// at `first` (`n` of them), `rows` each, column-major; and the
/// temporaries the front end built them in (their locals). `None` when a
/// lane is not one the IR names (a temporary's lane never stored, a
/// temporary of another temporary).
fn lanes(m: &Module<'_>, first: usize, n: u8) -> Option<([Lane; 16], u8, [u32; 4], usize)> {
    let mut out = [Lane::Const(0); 16];
    let mut temps = [u32::MAX; 4];
    let mut nt = 0;
    let mut rows = 0;
    for j in 0..usize::from(n) {
        let s = store_src(m, first + j).ok()?;
        let r = match *m.instrs.get(first + j)? {
            Op::StoreLocal { local, .. } => m.locals.get(local.0 as usize)?.ty.comps,
            Op::StoreOutput { slot, .. } => super::locals::matrix_io(m.outputs, slot)?.3,
            _ => return None,
        };
        if j > 0 && r != rows {
            return None;
        }
        rows = r;
        let temp = match m.def(s.val) {
            Some(&Op::LoadLocal { local, index: None, .. }) if m.locals.get(local.0 as usize)?.name.is_empty() => {
                temps[nt] = local.0;
                nt += 1;
                Some(local)
            }
            _ => None,
        };
        for k in 0..usize::from(r) {
            let lane = s.swizzle[k];
            let (v, l) = match temp {
                None => (s.val, lane),
                /* the temporary's last store of the lane before its read */
                Some(t) => {
                    let st = (0..s.val.0 as usize).rev().find_map(|i| match m.instrs[i] {
                        Op::StoreLocal { local, index: None, src, write_mask }
                            if local == t && write_mask >> lane & 1 != 0 =>
                        {
                            Some(src)
                        }
                        _ => None,
                    })?;
                    if matches!(m.def(st.val), Some(Op::LoadLocal { local, .. }) if m.locals.get(local.0 as usize).is_some_and(|d| d.name.is_empty()))
                    {
                        return None;
                    }
                    (st.val, st.swizzle[usize::from(lane)])
                }
            };
            out[j * usize::from(r) + k] = match m.def(v) {
                Some(&Op::ConstF32(b)) => Lane::Const(b[usize::from(l) & 3]),
                _ => Lane::Of(v, l),
            };
        }
    }
    Some((out, rows, temps, nt))
}

/// The form of the constructor whose column stores start at `first` (`n`
/// of them), with `uses` the module's counts of reads. `None` for a
/// constructor of another form (a computed argument, a swizzle, a
/// constant among the arguments, the same value read twice).
pub(super) fn form(m: &Module<'_>, uses: &[u16], first: usize, n: u8) -> Option<Ctor> {
    let (lanes, r, temps, nt) = lanes(m, first, n)?;
    let all = &lanes[..usize::from(n) * usize::from(r)];
    /* the temporaries are read by their column alone, stored before it */
    for &t in &temps[..nt] {
        let reads = m.instrs.iter().filter(|op| matches!(**op, Op::LoadLocal { local, .. } if local.0 == t)).count();
        if reads != 1 {
            return None;
        }
    }
    /* the reads in the constructor of value `v`: every read of it */
    let read_here = |v: ValueId| -> bool {
        let mut k = 0u16;
        for j in 0..usize::from(n) {
            if store_src(m, first + j).is_ok_and(|s| s.val == v) {
                k += 1;
            }
        }
        for (i, op) in m.instrs.iter().enumerate() {
            if let Op::StoreLocal { local, src, .. } = *op {
                if temps[..nt].contains(&local.0) && src.val == v && i < first {
                    k += 1;
                }
            }
        }
        uses.get(v.0 as usize) == Some(&k)
    };
    let one = 1.0f32.to_bits();
    let zero = 0.0f32.to_bits();
    let at = |j: usize, k: usize| all[j * usize::from(r) + k];
    /* `matN(m)`: column j of m in column j, the identity elsewhere (of
     * the same size too: `matN(m[0], ..)` is the same IR) */
    if let Some(Lane::Of(v0, _)) = all.first().copied() {
        if let Some((x, 0, cols)) = super::locals::column_load(m, v0) {
            let rows = width(m, v0);
            let mut ok = true;
            for j in 0..usize::from(n) {
                for k in 0..usize::from(r) {
                    let want = if j < usize::from(cols) && k < usize::from(rows) {
                        match at(j, k) {
                            Lane::Of(v, l) => {
                                usize::from(l) == k
                                    && super::locals::column_load(m, v) == Some((x, j as u8, cols))
                                    && read_here(v)
                            }
                            Lane::Const(_) => false,
                        }
                    } else {
                        at(j, k) == Lane::Const(if j == k { one } else { zero })
                    };
                    ok &= want;
                }
            }
            if ok {
                return Some(Ctor { form: Form::Matrix { x, col0: v0, cols, rows }, rows: r });
            }
        }
    }
    /* `matN(s)`: s on the diagonal, zero elsewhere */
    if let Some(Lane::Of(d, 0)) = all.first().copied() {
        let mut ok = width(m, d) == 1 && (variable_read(m, d) || converted(m, uses, d).is_some()) && read_here(d);
        for j in 0..usize::from(n) {
            for k in 0..usize::from(r) {
                let want = if j == k { Lane::Of(d, 0) } else { Lane::Const(zero) };
                ok &= at(j, k) == want;
            }
        }
        if ok {
            return Some(Ctor { form: Form::Scalar(d), rows: r });
        }
    }
    /* `matN(a, b, ..)`: each argument's lanes in order, whole */
    let mut args = [ValueId(0); 16];
    let mut na = 0;
    let mut i = 0;
    while i < all.len() {
        let Lane::Of(v, 0) = all[i] else { return None };
        let w = usize::from(width(m, v));
        if i + w > all.len()
            || !(variable_read(m, v) || converted_arg(m, uses, v).is_some())
            || args[..na].contains(&v)
            || !read_here(v)
        {
            return None;
        }
        for l in 0..w {
            if all[i + l] != Lane::Of(v, l as u8) {
                return None;
            }
        }
        args[na] = v;
        na += 1;
        i += w;
    }
    Some(Ctor { form: Form::Args { args, n: na as u8 }, rows: r })
}

/// Mark what the front end built a constructor of ([`form`]) with:
/// the temporaries' stores [`Chain::Dead`], their reads and the
/// arguments' reads [`Chain::Inner`]; made by the constructor
/// ([`Tx::matrix_constructor`]), not at their place.
pub(super) fn mark(m: &Module<'_>, uses: &[u16], chain: &mut [Chain], first: usize, n: u8) -> Result<(), PassError> {
    let c = form(m, uses, first, n).ok_or(shape("a matrix constructor"))?;
    let (_, _, temps, nt) = lanes(m, first, n).ok_or(shape("a matrix constructor"))?;
    let mut set = |i: usize, to: Chain| -> Result<(), PassError> {
        let c = chain.get_mut(i).ok_or(shape("a matrix constructor"))?;
        if *c != Chain::No && *c != to {
            return Err(shape("a matrix constructor's argument read for something else too"));
        }
        *c = to;
        Ok(())
    };
    for (i, op) in m.instrs.iter().enumerate() {
        match *op {
            Op::StoreLocal { local, .. } if temps[..nt].contains(&local.0) => set(i, Chain::Dead)?,
            Op::LoadLocal { local, .. } if temps[..nt].contains(&local.0) => set(i, Chain::Inner)?,
            _ => {}
        }
    }
    match c.form {
        Form::Args { args, n } => {
            for a in &args[..usize::from(n)] {
                set(a.0 as usize, Chain::Inner)?;
            }
        }
        Form::Scalar(d) => set(d.0 as usize, Chain::Inner)?,
        /* the columns read; one nothing reads is made by no one */
        Form::Matrix { x, cols, .. } => {
            for i in 0..first {
                let v = ValueId(i as u32);
                if matches!(super::locals::column_load(m, v), Some((y, _, k)) if y == x && k == cols)
                    && uses.get(i).is_some_and(|&u| u > 0)
                    && read_here_of(m, first, n, &temps[..nt], v)
                {
                    set(i, Chain::Inner)?;
                }
            }
        }
    }
    Ok(())
}

/// The read inside the converted scalar of each `matN(b2f(x))`
/// ([`converted`]), after the grafts: made where GLSL evaluates it, in the
/// statement `mat_ctor_vec.x = b2f(x)` ([`Tx::matrix_constructor`]), as a
/// right-hand side deferred to a store is ([`Chain::Defer`],
/// [`Chain::DeferGraft`] of the constructor's first column store).
pub(super) fn defer_scalars(m: &Module<'_>, uses: &[u16], chain: &mut [Chain]) -> Result<(), PassError> {
    for i in 0..m.instrs.len() {
        let Some(Origin::Column { col: 0, rhs: crate::shaderc::online::ir::MatRhs::Constructor, .. }) =
            m.origin_of(ValueId(i as u32))
        else {
            continue;
        };
        if chain[i] != Chain::No {
            continue;
        }
        let Some((_, n)) = super::locals::assignment_of(m, i) else { continue };
        match form(m, uses, i, n).map(|c| c.form) {
            Some(Form::Scalar(d)) => {
                let Some(x) = converted(m, uses, d) else { continue };
                defer(chain, x, i as u32)?;
            }
            /* each converted argument's read, keyed by its conversion: made
             * in the argument's own `mat_ctor_vec` statement */
            Some(Form::Args { args, n }) => {
                for &a in &args[..usize::from(n)] {
                    if let Some(x) = converted_arg(m, uses, a) {
                        defer(chain, x, a.0)?;
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// The read `x` deferred to `key` ([`defer_scalars`]).
fn defer(chain: &mut [Chain], x: ValueId, key: u32) -> Result<(), PassError> {
    let c = &mut chain[x.0 as usize];
    *c = match *c {
        Chain::GraftRead(s) => Chain::DeferGraft { graft: s, store: key },
        Chain::No => Chain::Defer(key),
        _ => return Err(shape("a matrix constructor's converted argument read for something else too")),
    };
    Ok(())
}

/// Whether the constructor's stores read `v`.
fn read_here_of(m: &Module<'_>, first: usize, n: u8, temps: &[u32], v: ValueId) -> bool {
    (0..usize::from(n)).any(|j| store_src(m, first + j).is_ok_and(|s| s.val == v))
        || m.instrs[..first]
            .iter()
            .any(|op| matches!(*op, Op::StoreLocal { local, src, .. } if temps.contains(&local.0) && src.val == v))
}

/// A constructor that is itself the matrix of a product (`mat3(a, b, c) *
/// v`): the product's root, the instruction ahead of which GLSL builds the
/// `mat_ctor` ([`product_ctors`]) and the temporary once built.
#[derive(Clone, Copy, Debug)]
pub(super) struct ProductCtor {
    pub(super) root: u32,
    place: u32,
    pub(super) var: VarId,
}

/// The columns of the matrix of the product `root` of `n` terms, in order,
/// where that matrix is a constructor `matN(a, b, ..)` written in the
/// product: each column one argument, the first lanes in order (`u[0].xyz`
/// or the whole) of a uniform vector's 32-bit read, read for the column
/// alone. `None` for any other matrix. The matrix is square (GLSL ES 1.00 has
/// no other), its rows `n`; the module's width of the product is not it: it is
/// the read's (4 of `u[0].xyz`).
pub(super) fn product_of_ctor(m: &Module<'_>, root: ValueId, n: u8) -> Option<[Src; 4]> {
    if m.prec_of(root) != Prec::High {
        return None;
    }
    let rows = usize::from(n);
    if !(2..=4).contains(&rows) {
        return None;
    }
    let mut cols = [Src::id(ValueId(0)); 4];
    let mut at = root;
    for k in 0..usize::from(n) {
        let Some(&Op::Alu(_, [c, _, acc])) = m.def(at) else { return None };
        let j = match usize::from(n) - 1 - k {
            0 => 1,
            1 => 0,
            j => j,
        };
        let Some(&Op::LoadUniform { dword_off, comps }) = m.def(c.val) else { return None };
        let (u, _) = super::vars::uniform_at(m, dword_off)?;
        let d = m.uniforms[u];
        let (_, _, ucols) = super::vars::float_type(d.gl_type)?;
        /* `rows` lanes in order, the last one again past them */
        let lanes = usize::from(comps).min(4);
        let in_order = (0..rows).all(|l| usize::from(c.swizzle[l]) == l)
            && (rows == lanes || (rows..4).all(|l| usize::from(c.swizzle[l]) < rows));
        if ucols != 1
            || super::struct_uniforms::struct_root(d.name).is_some()
            || lanes < rows
            || !in_order
            || m.prec_of(c.val) != Prec::High
        {
            return None;
        }
        cols[j] = c;
        at = acc.val;
    }
    Some(cols)
}

/// The products whose matrix is a constructor written in them
/// ([`product_of_ctor`]). ast_to_hir makes the `mat_ctor`'s assignments
/// where it meets the constructor, the product's first operand, so ahead of
/// the statements of the second one (ast_expression::do_hir takes the
/// operands in order): the front end computes the vector first (lower.rs
/// `mat_times_vec`), whose first instruction is then the place.
pub(super) fn product_ctors<'a>(
    m: &Module<'_>,
    chain: &[Chain],
    arena: &Arena<'a>,
) -> Result<AVec<'a, ProductCtor>, PassError> {
    let mut out = AVec::new();
    for (i, c) in chain.iter().enumerate() {
        let Chain::Root(n) = *c else { continue };
        let root = ValueId(i as u32);
        if product_of_ctor(m, root, n).is_none() {
            continue;
        }
        let Some(&Op::Alu(_, [_, v, _])) = m.def(root) else { continue };
        let place = first_of(m, v.val, 0).ok_or(shape("a matrix constructor's product of a long vector"))?;
        out.push(arena, ProductCtor { root: root.0, place, var: VarId::NONE })
            .map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
    }
    Ok(out)
}

/// The first instruction that makes the value `v`: of its operands, and of
/// a vector constructor's lanes, the stores to its temporary of no name.
/// `None` past 32 levels.
fn first_of(m: &Module<'_>, v: ValueId, depth: u8) -> Option<u32> {
    if depth == 32 {
        return None;
    }
    let mut first = v.0;
    match m.def(v) {
        Some(&Op::Alu(a, s)) => {
            for x in &s[..a.arity()] {
                first = first.min(first_of(m, x.val, depth + 1)?);
            }
        }
        Some(&Op::LoadLocal { local, .. }) if m.locals.get(local.0 as usize)?.name.is_empty() => {
            for (i, op) in m.instrs[..v.0 as usize].iter().enumerate() {
                if let Op::StoreLocal { local: l, src, .. } = *op {
                    if l == local {
                        first = first.min(i as u32).min(first_of(m, src.val, depth + 1)?);
                    }
                }
            }
        }
        _ => {}
    }
    Some(first)
}

/// A global matrix of constants and its columns ([`Tx::global_matrices`]).
pub(super) type GlobalMatrix = (MatLocal, [[u32; 4]; 4]);

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The global matrices initialized by a constructor of constants
    /// ([`globals`]), in the order of their declarations: the matrix and
    /// its columns.
    pub(super) fn global_matrices(&self) -> Result<&'a [GlobalMatrix], PassError> {
        let m = self.m;
        let mut out = AVec::new();
        for (x, first) in globals(m) {
            let values = global_constant(m, first, x.cols).ok_or(shape("a global matrix of constants"))?;
            out.push(self.arena, (x, values)).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
        }
        Ok(out.into_slice())
    }

    /// A global matrix's constant initializer (this file's head), with the
    /// other globals' ([`Tx::initializers`]).
    pub(super) fn matrix_constant_initializer(&mut self, x: MatLocal, values: &[[u32; 4]; 4]) -> Result<(), PassError> {
        let var = self.matrix_local_var(x)?;
        self.constant_matrix(var, values)
    }

    /// The constant initializer of the matrix local whose column is the
    /// local `l` ([`local_initializers`], built as
    /// `nir_lower_variable_initializers` builds a matrix's, column by
    /// column): made at column 0, nothing at the others. False when `l` is
    /// no matrix local's column.
    pub(super) fn matrix_local_initializer(&mut self, l: u32) -> Result<bool, PassError> {
        let Some(x) = matrix_local(self.m, l as usize) else { return Ok(false) };
        if x.col != 0 {
            return Ok(true);
        }
        let mut values = [[0u32; 4]; 4];
        for (j, col) in values.iter_mut().enumerate().take(usize::from(x.cols)) {
            let at = (x.base + j) as u32;
            *col = self.inits.iter().find(|e| e.0 == at).ok_or(shape("a matrix's constant initializer"))?.1;
        }
        let var = self.matrix_local_var(x)?;
        self.constant_matrix(var, &values)?;
        Ok(true)
    }

    /// The global instruction of the global matrix `var` whose initializer's
    /// first store is instruction `first` (this file's head):
    /// `assignment_tmp = const_temp; g = assignment_tmp;`, each copy lowered
    /// column by column, at the global's place among the global
    /// instructions (statements.rs `global_init` makes the vectors'); the
    /// `const_temp`'s initializer goes with the global instructions' ones
    /// ([`Tx::initializers`]).
    pub(super) fn global_matrix_instruction(&mut self, var: VarId, first: usize, cols: u8) -> Result<(), PassError> {
        let values = global_constant(self.m, first, cols).ok_or(shape("a global matrix of constants"))?;
        let rows = self.b.sh.var(var).ty.vec;
        let tmp = self.var(mode::FUNCTION_TEMP, rows, cols, 0, 0, -1, "assignment_tmp")?;
        let ct = self.var(mode::FUNCTION_TEMP, rows, cols, 0, 0, -1, "const_temp")?;
        self.mat_consts.push(self.arena, (ct, values)).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
        self.copy(tmp, ct, cols)?;
        self.end_statement()?;
        /* a 16-bit global (a mediump or lowp `const`, statements.rs
         * `half_const`): `g = f2fmp(assignment_tmp)`
         * (`lower_variables_visitor`, lower_precision.cpp:1160-1191), an
         * expression of a matrix operand that `do_mat_op_to_vec` flattens
         * into its own temporary, one assignment per column (precision.rs
         * `convert_matrix`), then copied to the global */
        if self.var_bits(var) == 16 {
            let t = self.convert_matrix(tmp, cols, 16)?;
            self.copy(var, t, cols)?;
        } else {
            self.copy(var, tmp, cols)?;
        }
        self.end_statement()?;
        /* the constants read so far are the global instructions' */
        self.wrapper_consts = self.consts.len();
        Ok(())
    }

    /// The `mat_ctor` temporary of the constructor whose column stores
    /// start at `first` (`n` of them, [`form`]), built as
    /// `emit_inline_matrix_constructor` builds it (ast_function.cpp
    /// :1698-1960), after lower_precision and tree grafting:
    ///
    /// - lower_precision runs first (glsl_parser_extras.cpp:2488-2496). A
    ///   temporary assigned a lowerable right-hand side is mediump, one
    ///   assigned any other but a constant highp
    ///   (`find_lowerable_rvalues_visitor::visit_leave(ir_assignment)`,
    ///   lower_precision.cpp:585-608); a read of a mediump temporary is
    ///   lowerable, so `mat_ctor` is mediump when every argument is. A
    ///   mediump temporary is stored at 16 bits (`lower_variables_visitor`,
    ///   :1022-1060) and a 32-bit right-hand side is `f2fmp` into it
    ///   (:1160-1191), a constant's too. Arguments of both kinds: a highp
    ///   `mat_ctor` of mediump and highp `mat_ctor_vec`s.
    /// - Tree grafting (do_common_optimization, opt_tree_grafting.cpp
    ///   :366-395) moves the right-hand side of a `mat_ctor_vec` read once
    ///   (an argument whose lanes all go to one column) into its read.
    /// - Each assignment is a statement: its left-hand side's derefs first
    ///   (a column's index an unsigned `ir_constant`, ast_function.cpp
    ///   :1662, read through its `const_temp`), then its right-hand side,
    ///   a write mask of fewer lanes than the column a `mov` of the lanes
    ///   to their places (glsl_to_nir.cpp:1894-1960; a copy of a whole
    ///   dereference, :1903-1913, is the same instructions once
    ///   `nir_lower_var_copies` has made it a load and a store).
    pub(super) fn matrix_constructor(&mut self, first: usize, n: u8) -> Result<VarId, PassError> {
        let m = self.m;
        let c = form(m, self.uses, first, n).ok_or(shape("a matrix constructor"))?;
        let r = c.rows;
        let reads: &[ValueId] = match &c.form {
            Form::Args { args, n } => &args[..usize::from(*n)],
            Form::Scalar(d) => core::slice::from_ref(d),
            Form::Matrix { col0, .. } => core::slice::from_ref(col0),
        };
        let medium = reads.iter().filter(|&&a| self.lowerable_rvalue(a)).count();
        let half = medium > 0 && medium == reads.len();
        /* arguments of both kinds (`mat2(v, bvec2(b))` of a mediump `v`):
         * `mat_ctor` is highp (an assignment of a highp right-hand side
         * makes a temporary highp, whatever came first, lower_precision.cpp
         * :593-606), each mediump argument's `mat_ctor_vec` mediump, and
         * its 16-bit read into the 32-bit column a `lowerp = f2f32(
         * mat_ctor_vec)` (lower_variables_visitor, :1225-1252) that tree
         * grafting moves into the column's store: `f2f32` of the whole
         * load, before the store's swizzle (precision.rs
         * `Tx::narrow_read`) */
        let mixed = medium > 0 && !half;
        let t = self.ctor_temp("mat_ctor", r, n, half)?;
        let full = (1u8 << r) - 1;
        match c.form {
            Form::Args { args, n: na } => {
                let (mut col, mut row) = (0u8, 0u8);
                for &a in &args[..usize::from(na)] {
                    let w = width(m, a);
                    /* this argument's `mat_ctor_vec` is mediump */
                    let ah = half || (mixed && self.lowerable_rvalue(a));
                    let widen = ah && !half;
                    /* read by more than one column: its own temporary */
                    let tmp = if row + w > r {
                        let tv = self.ctor_temp("mat_ctor_vec", w, 1, ah)?;
                        let d = self.b.deref_var(tv)?;
                        let v = self.ctor_arg(a, ah)?;
                        self.store_deref(d, v, w, (1 << w) - 1)?;
                        self.end_statement()?;
                        Some(tv)
                    } else {
                        None
                    };
                    let mut base = 0u8;
                    while base < w && col < n {
                        let count = (r - row).min(w - base);
                        let lhs = self.ctor_column(t, col)?;
                        let rhs = match tmp {
                            None => {
                                let v = self.ctor_arg(a, ah)?;
                                if widen {
                                    self.b.alu(NirOp::F2f32, &[AluSrc::from(v)])?
                                } else {
                                    v
                                }
                            }
                            Some(tv) => {
                                let d = self.b.deref_var(tv)?;
                                let v = self.load_deref(d, w)?;
                                let v = if widen { self.b.alu(NirOp::F2f32, &[AluSrc::from(v)])? } else { v };
                                let lanes = [base, base + 1, base + 2, base + 3];
                                self.swizzle(AluSrc::swz(v, &lanes[..usize::from(count)]), count)?
                            }
                        };
                        let mask = (((1u16 << count) - 1) << row) as u8;
                        self.ctor_store(lhs, rhs, r, mask)?;
                        base += count;
                        row += count;
                        if row >= r {
                            row = 0;
                            col += 1;
                        }
                    }
                }
            }
            Form::Scalar(d) => {
                /* `mat_ctor_vec = vec4(0.0); mat_ctor_vec.x = s;` */
                let tv = self.ctor_temp("mat_ctor_vec", 4, 1, half)?;
                let dv = self.b.deref_var(tv)?;
                let zero = self.ctor_constant(&[0; 4], half)?;
                self.store_deref(dv, zero, 4, 0xf)?;
                self.end_statement()?;
                let dv = self.b.deref_var(tv)?;
                let v = match converted(m, self.uses, d) {
                    None => self.ctor_read(d, half)?,
                    /* `b2f(x)`: the read deferred here ([`defer_scalars`]),
                     * then the conversion */
                    Some(_) => self.ctor_converted(d, first as u32, half)?,
                };
                let v = self.swizzle(AluSrc::swz(v, &[0; 4]), 4)?;
                self.store_deref(dv, v, 4, 1)?;
                self.end_statement()?;
                /* `mat_ctor[i] = mat_ctor_vec.<the diagonal's swizzle>` */
                const SWZ: [[u8; 4]; 4] = [[0, 1, 1, 1], [1, 0, 1, 1], [1, 1, 0, 1], [1, 1, 1, 0]];
                for i in 0..n {
                    let lhs = self.ctor_column(t, i)?;
                    let dv = self.b.deref_var(tv)?;
                    let v = self.load_deref(dv, 4)?;
                    let swz = if i < r { SWZ[usize::from(i)] } else { [1; 4] };
                    let v = self.swizzle(AluSrc::swz(v, &swz[..usize::from(r)]), r)?;
                    self.store_deref(lhs, v, r, full)?;
                    self.end_statement()?;
                }
            }
            Form::Matrix { x, cols, rows, .. } => {
                /* the identity's columns the argument does not cover */
                if cols < n || rows < r {
                    let start = if rows < r { 0 } else { cols };
                    for j in start..n {
                        let lhs = self.ctor_column(t, j)?;
                        let mut ident = [0u32; 4];
                        ident[usize::from(j) & 3] = 1.0f32.to_bits();
                        let v = self.ctor_constant(&ident[..usize::from(r)], half)?;
                        self.store_deref(lhs, v, r, full)?;
                        self.end_statement()?;
                    }
                }
                /* `mat_ctor_mat = m`: a 32-bit `m` into the mediump
                 * temporary is `f2fmp(m)`, flattened column by column
                 * (precision.rs `convert_matrix`) */
                let mm = self.ctor_temp("mat_ctor_mat", rows, cols, half)?;
                let xv = self.matrix_var(x)?;
                let src = if half && self.var_bits(xv) == 32 { self.convert_matrix(xv, cols, 16)? } else { xv };
                self.copy(mm, src, cols)?;
                self.end_statement()?;
                let last = rows.min(r);
                for j in 0..cols.min(n) {
                    let lhs = self.ctor_column(t, j)?;
                    let rc = self.ctor_column(mm, j)?;
                    let v = self.load_deref(rc, rows)?;
                    let v = self.swizzle(AluSrc::swz(v, &[0, 1, 2, 3][..usize::from(last)]), last)?;
                    self.ctor_store(lhs, v, r, ((1u16 << last) - 1) as u8)?;
                }
            }
        }
        Ok(t)
    }

    /// The `mat_ctor`s of the products whose place is `v`
    /// ([`product_ctors`]): each column's `mat_ctor_vec` is read once, so
    /// tree grafting leaves `mat_ctor[j] = u[j].xyz`, a statement a column.
    pub(super) fn product_ctors_at(&mut self, v: ValueId) -> Result<(), PassError> {
        for k in 0..self.mat_ctors.len() {
            let c = self.mat_ctors.as_slice()[k];
            if c.place != v.0 || !c.var.is_none() {
                continue;
            }
            let root = ValueId(c.root);
            let Chain::Root(n) = self.chain[c.root as usize] else { return Err(shape("a matrix constructor")) };
            let cols = product_of_ctor(self.m, root, n).ok_or(shape("a matrix constructor"))?;
            let rows = n;
            let t = self.ctor_temp("mat_ctor", rows, n, false)?;
            for (j, col) in cols.iter().enumerate().take(usize::from(n)) {
                let lhs = self.ctor_column(t, j as u8)?;
                let op = *self.m.def(col.val).ok_or(shape("a matrix constructor"))?;
                let x = self.load(op)?;
                if self.b.sh.def(x.def).bits != 32 {
                    return Err(shape("a matrix constructor of a 16-bit uniform in a product (not built)"));
                }
                let rhs = self.swizzle(AluSrc::swz(x.def, &x.swz[..usize::from(rows)]), rows)?;
                self.ctor_store(lhs, rhs, rows, (1u8 << rows) - 1)?;
            }
            self.mat_ctors.as_mut_slice()[k].var = t;
        }
        Ok(())
    }

    /// The converted argument `d` of a constructor ([`converted_arg`]):
    /// the read deferred to `key` ([`defer_scalars`]), then the
    /// conversion, `f2fmp` into a mediump temporary.
    fn ctor_converted(&mut self, d: ValueId, key: u32, half: bool) -> Result<DefId, PassError> {
        for k in 0..d.0 as usize {
            match self.chain[k] {
                Chain::Defer(s) if s == key => {
                    self.chain[k] = Chain::No;
                    self.instr(ValueId(k as u32))?;
                }
                Chain::DeferGraft { graft, store } if store == key => {
                    self.chain[k] = Chain::GraftRead(graft);
                    self.instr(ValueId(k as u32))?;
                }
                _ => {}
            }
        }
        self.chain[d.0 as usize] = Chain::No;
        self.instr(d)?;
        let x = self.vals[d.0 as usize];
        let w = width(self.m, d);
        let v = self.swizzle(AluSrc::swz(x.def, &x.swz[..usize::from(w)]), w)?;
        if half && self.b.sh.def(v).bits == 32 {
            return Ok(self.b.alu(NirOp::F2fmp, &[AluSrc::from(v)])?);
        }
        Ok(v)
    }

    /// An argument `a` of `matN(a, b, ..)`: a variable's read, or a
    /// converted one ([`Tx::ctor_converted`]).
    fn ctor_arg(&mut self, a: ValueId, half: bool) -> Result<DefId, PassError> {
        if converted_arg(self.m, self.uses, a).is_some() {
            return self.ctor_converted(a, a.0, half);
        }
        self.ctor_read(a, half)
    }

    /// A temporary of a constructor (`ir_var_temporary`) of `cols`
    /// columns of `rows` floats: mediump at 16 bits, or highp.
    fn ctor_temp(&mut self, name: &'a str, rows: u8, cols: u8, half: bool) -> Result<VarId, PassError> {
        let word = if half { crate::shaderc::online::ir::GlslPrecision::Medium as u8 } else { HIGHP };
        let t = self.var(mode::FUNCTION_TEMP, rows, cols, 0, word, -1, name)?;
        if half {
            self.b.sh.var_mut(t).ty.base = BaseType::Float16;
        }
        Ok(t)
    }

    /// `t[j]` of a constructor's temporary: the unsigned index's
    /// `const_temp` read, `deref_var`, `deref_array`.
    fn ctor_column(&mut self, t: VarId, j: u8) -> Result<DefId, PassError> {
        let k = self.const_temp(BaseType::Uint, &[u64::from(j)])?;
        let kd = self.b.deref_var(k)?;
        let index = self.load_deref(kd, 1)?;
        let d = self.b.deref_var(t)?;
        let i = self.b.sh.deref_array_create(d, index)?;
        self.b.insert(i)?;
        Ok(self.b.sh.instr(i).def)
    }

    /// The read of an argument `a`, `f2fmp` into a mediump temporary.
    fn ctor_read(&mut self, a: ValueId, half: bool) -> Result<DefId, PassError> {
        let op = *self.m.def(a).ok_or(shape("a matrix constructor"))?;
        let v = self.load(op)?.def;
        if half && self.b.sh.def(v).bits == 32 {
            return Ok(self.b.alu(NirOp::F2fmp, &[AluSrc::from(v)])?);
        }
        Ok(v)
    }

    /// A float constant of the constructor (its `const_temp`, read),
    /// `f2fmp` into a mediump temporary.
    fn ctor_constant(&mut self, bits: &[u32], half: bool) -> Result<DefId, PassError> {
        let values: [u64; 4] = core::array::from_fn(|i| u64::from(bits.get(i).copied().unwrap_or(0)));
        let k = self.const_temp(BaseType::Float, &values[..bits.len()])?;
        let d = self.b.deref_var(k)?;
        let v = self.load_deref(d, bits.len() as u8)?;
        if half {
            return Ok(self.b.alu(NirOp::F2fmp, &[AluSrc::from(v)])?);
        }
        Ok(v)
    }

    /// The store of `rhs` to the lanes `mask` of a column of `rows`
    /// lanes: a mask of fewer lanes first moves the right-hand side's
    /// lanes to their places (glsl_to_nir.cpp:1934-1946). Its statement
    /// ends.
    fn ctor_store(&mut self, lhs: DefId, rhs: DefId, rows: u8, mask: u8) -> Result<(), PassError> {
        let rhs = if mask != (1u8 << rows) - 1 {
            let mut swz = [0u8; 4];
            let mut c = 0;
            for (i, s) in swz.iter_mut().enumerate() {
                if mask >> i & 1 != 0 {
                    *s = c;
                    c += 1;
                }
            }
            self.swizzle(AluSrc::swz(rhs, &swz[..usize::from(rows)]), rows)?
        } else {
            rhs
        };
        self.store_deref(lhs, rhs, rows, mask)?;
        self.end_statement()
    }

    /// `build_constant_load` (nir_lower_variable_initializers.c:28-57) of
    /// a matrix: `deref_var`, then per column the index's `load_const`,
    /// `deref_array`, the column's `load_const` and its store.
    pub(super) fn constant_matrix(&mut self, var: VarId, values: &[[u32; 4]; 4]) -> Result<(), PassError> {
        let ty = self.b.sh.var(var).ty;
        let (rows, cols) = (ty.vec, ty.cols);
        /* a 16-bit global's is its fp16 value, as a vector's (vars.rs) */
        let bits = if ty.base == BaseType::Float16 { 16 } else { 32 };
        let d = self.b.deref_var(var)?;
        for (j, col) in values.iter().enumerate().take(usize::from(cols)) {
            let c = self.array_imm(d, j as u8)?;
            let mut v: [u64; 4] = col.map(u64::from);
            if bits == 16 {
                Self::half_constant(&mut v[..usize::from(rows)]);
            }
            let k = self.b.load_const(bits, &v[..usize::from(rows)])?;
            self.store_deref(c, k, rows, (1 << rows) - 1)?;
        }
        Ok(())
    }
}
