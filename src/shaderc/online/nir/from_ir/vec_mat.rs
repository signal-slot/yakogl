// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A vector times a matrix, `v * m`: the front end's dot products found
//! ([`chains`]) and GLSL IR's flattened product built ([`Tx::vec_mat`]).
//!
//! The front end lowers `v * m` to one `Fdot` of the vector and each
//! column, of one read of the vector, and stores each dot to its lane of a
//! constructor's temporary (lower.rs `vec_times_mat`, GLSL ES 1.00 section
//! 5.11). GLSL keeps the product an `ir_binop_mul` of a vector and a
//! matrix until `do_mat_op_to_vec` (glsl_parser_extras.cpp:2318, after
//! `lower_precision` at :2491): the product is flattened into its own
//! assignment (`flattening_tmp`, ir_expression_flattening.cpp:62-79), a
//! matrix operand that is an expression first; an operand that is no
//! dereference is stored in a `mat_op_to_vec` temporary
//! (lower_mat_op_to_vec.cpp:385-412); then `do_mul_vec_mat` (:186-208)
//! makes one assignment per column, `flattening_tmp.<j> = dot(v, m[j])`,
//! the vector read again for each (`a->clone`) and the column by
//! `get_column` (:112-122). The constructor's temporary is that
//! `flattening_tmp`: its stores are the column assignments, and the
//! statement that reads it reads the product.
//!
//! In a lowered tree (`lower_precision`, a mediump or lowp product) the
//! operands are read at 16 bits: a 32-bit vector variable's read is
//! `f2fmp` of it, no dereference, so it goes through its `mat_op_to_vec`
//! temporary; a 32-bit matrix (an input, a highp local) is `f2fmp` of it,
//! an expression of a matrix operand, flattened before the product
//! (precision.rs [`Tx::convert_matrix`]); a 16-bit variable (a mediump or
//! lowp uniform, a 16-bit local) is read as it is. A structure's matrix and
//! an array's element are no variables of their own:
//! their columns are read through their chains (matrix.rs
//! [`Tx::element_column`]), a structure's at 32 bits.
//!
//! What this file builds is the lowered product of a vector and a matrix
//! that are each a whole variable's read: the references of
//! tests/mali_snir_snsn.rs, dEQP-GLES2 `shaders.matrix.mul.*_vecN_matN`
//! of const, uniform and dynamic operands. A 32-bit (highp) product has no
//! conversion and no `mat_op_to_vec` temporary, both operands being
//! dereferences: `do_mul_vec_mat` alone ([`Tx::highp_vec_mat`], the
//! references of tests/mali_snir_snvm.rs). A vector read in part stays
//! refused as before ("a variable read once for several users", alu.rs).

/* the scope this code had in the one file: the parent's imports and items */
use super::locals::{column_load, Matrix, Place};
use super::*;
use crate::shaderc::online::ir::GlslPrecision;

/// The `v * m` whose first dot product is value `i`: the vector, the
/// matrix, its columns (`n`, the dots' count) and rows (the vector's
/// width), and the constructor's temporary each dot is stored to, one lane
/// each, right after the dots.
#[derive(Clone, Copy)]
struct Product {
    vec: ValueId,
    /// The matrix's variable; `None` for a uniform array's element or a
    /// structure uniform's member, read column by column
    /// through its chain (matrix.rs [`Tx::element_column`]).
    x: Option<Matrix>,
    n: u8,
    rows: u8,
    dot: AluOp,
}

/// The matrix a dot product's column is of: a variable, or an element
/// (matrix.rs `column_of`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Columns {
    Of(Matrix),
    Element(usize, u16),
}

/// The matrix the value `v` is a column of, the column and the matrix's
/// columns.
fn product_matrix(m: &Module<'_>, v: ValueId) -> Option<(Columns, u8, u8)> {
    if let Some((u, elem, j, cols)) = super::matrix::element_of(m, v) {
        return Some((Columns::Element(u, elem), j, cols));
    }
    column_load(m, v).map(|(x, j, cols)| (Columns::Of(x), j, cols))
}

/// [`Product`] at value `i`, or `None`.
fn product_at(m: &Module<'_>, uses: &[u16], i: usize) -> Option<Product> {
    let Op::Alu(dot, [v, c, _]) = m.instrs[i] else { return None };
    let rows = match dot {
        AluOp::Fdot2 => 2,
        AluOp::Fdot3 => 3,
        AluOp::Fdot4 => 4,
        _ => return None,
    };
    let plain = |k: usize| m.origin_of(ValueId(k as u32)) == Some(Origin::Plain);
    /* the vector is a whole variable's read, read by the dots alone */
    let whole = v.swizzle[..rows as usize].iter().enumerate().all(|(k, &l)| l as usize == k);
    let read = match m.def(v.val) {
        Some(&Op::LoadInput { comps, .. } | &Op::LoadUniform { comps, .. }) => comps == rows,
        Some(&Op::LoadLocal { index: None, comps, .. }) => comps == rows,
        _ => false,
    };
    let n = *uses.get(v.val.0 as usize)? as usize;
    let column = column_load(m, v.val).is_some_and(|(x, ..)| !matches!(x, Matrix::Element(..)));
    if !plain(i) || !whole || !read || !(2..=4).contains(&n) || column {
        return None;
    }
    let (x, col, cols) = product_matrix(m, c.val)?;
    if col != 0 || cols as usize != n || i + 2 * n > m.instrs.len() {
        return None;
    }
    /* the dots, one per column in order, each of the same vector read */
    for j in 0..n {
        let k = i + j;
        let Op::Alu(d, [vj, cj, _]) = m.instrs[k] else { return None };
        if d != dot || vj != v || !plain(k) || uses[k] != 1 || uses[cj.val.0 as usize] != 1 {
            return None;
        }
        if product_matrix(m, cj.val) != Some((x, j as u8, cols)) {
            return None;
        }
    }
    /* then each dot stored to its lane of one constructor's temporary */
    let Op::StoreLocal { local: t, .. } = m.instrs[i + n] else { return None };
    let tmp = m.locals.get(t.0 as usize)?;
    if !tmp.name.is_empty() || tmp.ty.comps as usize != n {
        return None;
    }
    for j in 0..n {
        let k = i + n + j;
        let Op::StoreLocal { local, index: None, src, write_mask } = m.instrs[k] else { return None };
        if local != t || src.val.0 as usize != i + j || src.swizzle[0] != 0 || write_mask != 1 << j || !plain(k) {
            return None;
        }
    }
    let x = match x {
        Columns::Of(x) => Some(x),
        Columns::Element(..) => None,
    };
    Some(Product { vec: v.val, x, n: n as u8, rows, dot })
}

/// Mark each `v * m` ([`product_at`]): its first dot
/// [`Chain::VecMat`], the vector's read, the columns' reads, the other
/// dots and the stores [`Chain::VecMatPart`], all made by
/// [`Tx::vec_mat`]. A product any other mark holds is left alone.
pub(super) fn chains(m: &Module<'_>, uses: &[u16], chain: &mut [Chain]) {
    let mut i = 0;
    while i < m.instrs.len() {
        let Some(p) = product_at(m, uses, i) else {
            i += 1;
            continue;
        };
        let n = p.n as usize;
        let Some(&Op::Alu(_, [_, c0, _])) = m.def(ValueId(i as u32)) else { break };
        let cols: [usize; 4] = core::array::from_fn(|j| match m.instrs.get(i + j) {
            Some(&Op::Alu(_, [_, c, _])) if j < n => c.val.0 as usize,
            _ => c0.val.0 as usize,
        });
        let parts = (i..i + 2 * n).chain(cols[..n].iter().copied()).chain([p.vec.0 as usize]);
        if parts.clone().any(|k| chain[k] != Chain::No) {
            i += 1;
            continue;
        }
        for k in parts {
            chain[k] = Chain::VecMatPart;
        }
        chain[i] = Chain::VecMat;
        i += 2 * n;
    }
}

/// The stores of the dot products of a `v * m` to the lanes of the temporary
/// that `v`, a read of it, reads: the store and the dot product.
fn lanes<'s>(
    m: &'s Module<'_>,
    locals: &'s super::super::glsl_const::Locals<'_>,
    v: ValueId,
) -> impl Iterator<Item = (usize, ValueId)> + 's {
    let t = match m.def(v) {
        Some(&Op::LoadLocal { local, index: None, .. }) if m.locals[local.0 as usize].name.is_empty() => Some(local.0),
        _ => None,
    };
    t.into_iter().flat_map(|t| locals.stores(t)).filter_map(|s| match m.instrs[s] {
        Op::StoreLocal { src, .. }
            if matches!(m.def(src.val), Some(Op::Alu(AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4, _)))
                && matches!(m.origin_of(src.val), None | Some(Origin::Plain)) =>
        {
            Some((s, src.val))
        }
        _ => None,
    })
}

/// The value `v` is a `v * m` whose vector or matrix is the local `x`: an
/// assignment to it between the grafted store and its read keeps GLSL from
/// grafting (as glsl_ir.rs `product_reads_local`).
pub(super) fn reads_local(
    m: &Module<'_>,
    locals: &super::super::glsl_const::Locals<'_>,
    v: ValueId,
    x: crate::shaderc::online::ir::LocalId,
) -> bool {
    lanes(m, locals, v).any(|(_, d)| {
        matches!(m.def(d), Some(Op::Alu(_, s)) if s[..2]
            .iter()
            .any(|a| matches!(m.def(a.val), Some(&Op::LoadLocal { local, .. }) if local == x)))
    })
}

/// Each `v * m` of a variable's read that goes with a grafted local
/// ([`super::alu::grafted_product`]) is a product of that statement, as an
/// `m * v` there: the read of the lanes' temporary is [`Chain::Root`], of 0
/// columns, and the vector's read, the columns', the dots and the stores
/// are made with it ([`Tx::grafted_vec_mat`]).
pub(super) fn grafted(m: &Module<'_>, uses: &[u16], chain: &mut [Chain], calls: &[Call]) {
    for i in 0..m.instrs.len() {
        let v = ValueId(i as u32);
        let read = matches!(
            m.instrs[i],
            Op::LoadInput { .. }
                | Op::LoadUniform { .. }
                | Op::LoadUniformIdx { .. }
                | Op::LoadLocal { index: None, .. }
        );
        if !read || uses[i] < 2 || !super::alu::dot_vector(m, v, uses[i]) {
            continue;
        }
        let (dots, _) = super::alu::dot_users(m, v);
        let Some(k) = super::alu::grafted_product(m, chain, calls, dots[0]) else { continue };
        let own = |x: ValueId| chain[x.0 as usize] == Chain::No;
        if !matches!(chain[k], Chain::Graft(_)) || uses[k] != 1 || !parts(m, ValueId(k as u32)).all(own) {
            continue;
        }
        for x in parts(m, ValueId(k as u32)) {
            chain[x.0 as usize] = Chain::VecMatPart;
        }
        chain[k] = Chain::Root(0);
    }
}

/// What the `v * m` that `read` reads from its lanes' temporary is made of,
/// in order: the vector's read, the columns', the dots, the stores.
fn parts<'m>(m: &'m Module<'_>, read: ValueId) -> impl Iterator<Item = ValueId> + 'm {
    let t = match m.def(read) {
        Some(&Op::LoadLocal { local, .. }) => Some(local),
        _ => None,
    };
    let stored = move |d: usize| {
        m.instrs
            .iter()
            .any(|op| matches!(*op, Op::StoreLocal { local, src, .. } if Some(local) == t && src.val.0 as usize == d))
    };
    let dot =
        move |d: usize| matches!(m.instrs[d], Op::Alu(AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4, _)) && stored(d);
    let part = move |k: usize| match m.instrs[k] {
        Op::StoreLocal { local, .. } => Some(local) == t,
        Op::Alu(..) => dot(k),
        _ => (k + 1..m.instrs.len())
            .any(|d| matches!(m.instrs[d], Op::Alu(_, s) if s[..2].iter().any(|x| x.val.0 as usize == k)) && dot(d)),
    };
    (0..read.0 as usize).filter(move |&k| part(k)).map(|k| ValueId(k as u32))
}

/// The first dot of the marked `v * m` ([`chains`]) whose vector is the value
/// `v`: where a grafted local's right-hand side goes (glsl_ir.rs `grafts`).
pub(super) fn product_of_vector(m: &Module<'_>, chain: &[Chain], v: ValueId) -> Option<ValueId> {
    if chain.get(v.0 as usize) != Some(&Chain::VecMatPart) {
        return None;
    }
    (v.0 as usize..chain.len())
        .find(|&k| chain[k] == Chain::VecMat && matches!(m.instrs[k], Op::Alu(_, [x, _, _]) if x.val == v))
        .map(|k| ValueId(k as u32))
}

/// The columns' values of the `v * m` of `n` columns whose first dot is
/// `root`.
fn columns(m: &Module<'_>, root: ValueId, n: u8) -> [ValueId; 4] {
    core::array::from_fn(|j| match m.def(ValueId(root.0 + (j as u32).min(u32::from(n) - 1))) {
        Some(&Op::Alu(_, [_, c, _])) => c.val,
        _ => root,
    })
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The `v * m` whose first dot is `root`, as GLSL IR has it when
    /// glsl_to_nir runs (this file's head): the matrix's conversion
    /// flattened first, the vector's `mat_op_to_vec` assignment, then for
    /// each column the vector's read, the column's, the dot and the
    /// column's assignment, which is the constructor's store of its lane.
    pub(super) fn vec_mat(&mut self, root: ValueId) -> Result<(), PassError> {
        let m = self.m;
        let p = product_at(m, self.uses, root.0 as usize).ok_or(shape("a vector times a matrix"))?;
        /* a 32-bit product has no conversion and no temporary: both
         * operands are dereferences (`highp_vec_mat`) */
        if !self.medium(root) {
            return self.highp_vec_mat(root, p);
        }
        let op = match p.dot {
            AluOp::Fdot2 => NirOp::Fdot2,
            AluOp::Fdot3 => NirOp::Fdot3,
            _ => NirOp::Fdot4,
        };
        /* a grafted local's right-hand side: its products first, itself
         * stored in `mat_op_to_vec` after the matrix's conversion */
        let grafted = self.grafted_row(root, &p)?;
        /* the matrix: a 16-bit variable as it is, any other `f2fmp` of it
         * flattened (precision.rs) */
        let cols = columns(m, root, p.n);
        let mat = self.row_matrix(&p, &cols[..usize::from(p.n)], 16)?;
        /* the vector: a 16-bit variable read again for each column, a
         * 32-bit one's `f2fmp` stored in `mat_op_to_vec` */
        let vop = super::locals::grafted_vector(m, self.chain, p.vec)?;
        let half_var = match vop {
            Op::LoadLocal { local, .. } => self.local_bits(local) == 16,
            Op::LoadUniform { dword_off, .. } => super::vars::uniform_at(m, dword_off)
                .is_some_and(|(u, _)| matches!(m.uniform_word_of(u), Some(GlslPrecision::Medium | GlslPrecision::Low))),
            _ => false,
        };
        let tmp = if grafted {
            self.expression_vector(root, p.vec, 16)?
        } else if half_var {
            VarId::NONE
        } else {
            let t = self.plain_half_temp("mat_op_to_vec", p.rows)?;
            let lhs = self.b.deref_var(t)?;
            let x = self.load(vop)?;
            if self.b.sh.def(x.def).bits != 32 || self.b.sh.def(x.def).comps != p.rows {
                return Err(shape("a vector times a matrix of a vector read in part or at 16 bits (not built)"));
            }
            let c = self.b.alu(NirOp::F2fmp, &[AluSrc::from(x.def)])?;
            self.store_deref(lhs, c, p.rows, (1 << p.rows) - 1)?;
            self.end_statement()?;
            t
        };
        for j in 0..p.n {
            let a = if tmp.is_none() {
                let x = self.load(vop)?;
                let d = self.b.sh.def(x.def);
                if d.bits != 16 || d.comps != p.rows {
                    return Err(shape("a vector times a matrix of a vector read in part (not built)"));
                }
                x.def
            } else {
                let d = self.b.deref_var(tmp)?;
                self.load_deref(d, p.rows)?
            };
            let c = match mat {
                Some(mat) => self.column(mat, j)?,
                None => self.element_column(cols[usize::from(j)])?,
            };
            self.b.fp_math_ctrl = 0;
            let d = self.b.alu_comps(op, 0, &[AluSrc::from(a), AluSrc::from(c)]);
            self.b.fp_math_ctrl = fp::FAST_MATH;
            let d = d?;
            self.vals[root.0 as usize + usize::from(j)] = Val { def: d, swz: [0, 1, 2, 3] };
            /* the column's assignment `flattening_tmp.<j> = dot`, the
             * constructor's store of lane j: `set_lhs` (ir.cpp:68-116)
             * moves the left-hand side's swizzle onto the right-hand
             * side, a swizzle of the temporary's width, then collapses it
             * to the lane written; glsl_to_nir spreads it over the
             * temporary's lanes for the write mask (glsl_to_nir.cpp
             * `visit(ir_assignment)`) */
            let Some(&Op::StoreLocal { local, .. }) = m.def(ValueId(root.0 + u32::from(p.n + j))) else {
                return Err(shape("a vector times a matrix"));
            };
            let var = self.local_var(local.0 as usize)?;
            if self.var_bits(var) != 16 || self.b.sh.var(var).ty.vec != p.n {
                return Err(shape("a vector times a matrix stored to a 32-bit temporary (not built)"));
            }
            let n = usize::from(p.n);
            let wide = self.swizzle(AluSrc::swz(d, &[0; 4][..n]), p.n)?;
            let lane = self.swizzle(AluSrc::swz(wide, &[j]), 1)?;
            let value = self.swizzle(AluSrc::swz(lane, &[0; 4][..n]), p.n)?;
            let deref = self.lhs(var)?;
            self.store_deref(deref, value, p.n, 1 << j)?;
            self.end_statement()?;
        }
        Ok(())
    }

    /// The matrix of the product `p` of `bits` bits, its columns `cols`: its
    /// variable, the temporary of its conversion when it has other bits, or
    /// `None` for an element that is read column by column as it is.
    fn row_matrix(&mut self, p: &Product, cols: &[ValueId], bits: u8) -> Result<Option<Place>, PassError> {
        let Some(x) = p.x else {
            let half = !super::matrix::member_columns(self.m, cols) && self.reads_half(cols[0])?;
            let same = if half { 16 } else { 32 } == bits;
            return if same { Ok(None) } else { self.convert_element(cols, p.rows, bits).map(|t| Some(t.into())) };
        };
        let at = self.matrix_place(x)?;
        if self.place_bits(at) == bits {
            return Ok(Some(at));
        }
        self.convert_matrix(at, bits).map(|t| Some(t.into()))
    }

    /// Whether the vector of the product `root` is a grafted local's
    /// right-hand side, an expression; the products in it are made then.
    fn grafted_row(&mut self, root: ValueId, p: &Product) -> Result<bool, PassError> {
        if !matches!(self.chain[p.vec.0 as usize], Chain::DeferGraft { .. }) {
            return Ok(false);
        }
        self.held_products(root)?;
        Ok(true)
    }

    /// The 32-bit `v * m` (a highp product, no `lower_precision`
    /// conversion): `do_mul_vec_mat` on the operands as they are, per
    /// column the vector's read, the column's, the dot and the column's
    /// assignment to the 32-bit `flattening_tmp`. A 16-bit matrix is
    /// converted first, then a 16-bit vector.
    fn highp_vec_mat(&mut self, root: ValueId, p: Product) -> Result<(), PassError> {
        let m = self.m;
        let op = match p.dot {
            AluOp::Fdot2 => NirOp::Fdot2,
            AluOp::Fdot3 => NirOp::Fdot3,
            _ => NirOp::Fdot4,
        };
        let grafted = self.grafted_row(root, &p)?;
        let vop = super::locals::grafted_vector(m, self.chain, p.vec)?;
        let cols = columns(m, root, p.n);
        /* a 16-bit matrix: `f162f` of it, flattened ahead of the product */
        let half = match p.x {
            Some(Matrix::Uniform(u) | Matrix::Element(u, _)) => {
                matches!(m.uniform_word_of(u), Some(GlslPrecision::Medium | GlslPrecision::Low))
            }
            Some(Matrix::Local(base)) => self.local_bits(crate::shaderc::online::ir::LocalId(base as u32)) == 16,
            Some(Matrix::Input(_)) => false,
            None => true,
        };
        let wide = if half { self.row_matrix(&p, &cols[..usize::from(p.n)], 32)? } else { None };
        /* a 16-bit vector variable: `f162f` of it, no dereference, stored in
         * `mat_op_to_vec` and read at each dot, as in [`Tx::mat_vec`] */
        let tmp = if grafted {
            self.expression_vector(root, p.vec, 32)?
        } else if self.half_vector(&vop) {
            let t = self.temp("mat_op_to_vec", p.rows, 0)?;
            self.convert_vector(t, vop, NirOp::F2f32)?;
            t
        } else {
            VarId::NONE
        };
        for j in 0..p.n {
            let x = if tmp.is_none() {
                self.load(vop)?
            } else {
                let d = self.b.deref_var(tmp)?;
                Val { def: self.load_deref(d, p.rows)?, swz: [0, 1, 2, 3] }
            };
            let d = self.b.sh.def(x.def);
            if d.bits != 32 || d.comps != p.rows {
                return Err(shape("a 32-bit vector times a matrix of a vector read in part or at 16 bits (not built)"));
            }
            /* the matrix's variable after the vector's first read: a
             * variable is made at its first use, and the order of the
             * inputs is the order `gl_nir_lower_packed_varyings` unpacks
             * them in */
            let mat = match (wide, p.x) {
                (None, Some(x)) => Some(self.matrix_place(x)?),
                _ => wide,
            };
            let c = match mat {
                Some(mat) if self.place_bits(mat) != 32 => {
                    return Err(shape("a 32-bit vector times a matrix of a 16-bit matrix (not built)"));
                }
                Some(mat) => self.column(mat, j)?,
                None => self.element_column(cols[usize::from(j)])?,
            };
            self.b.fp_math_ctrl = 0;
            let d = self.b.alu_comps(op, 0, &[AluSrc::from(x.def), AluSrc::from(c)]);
            self.b.fp_math_ctrl = fp::FAST_MATH;
            let d = d?;
            self.vals[root.0 as usize + usize::from(j)] = Val { def: d, swz: [0, 1, 2, 3] };
            /* the column's assignment, as in `vec_mat` */
            let Some(&Op::StoreLocal { local, .. }) = m.def(ValueId(root.0 + u32::from(p.n + j))) else {
                return Err(shape("a vector times a matrix"));
            };
            let var = self.local_var(local.0 as usize)?;
            if self.var_bits(var) != 32 || self.b.sh.var(var).ty.vec != p.n {
                return Err(shape("a 32-bit vector times a matrix stored to a 16-bit temporary (not built)"));
            }
            let n = usize::from(p.n);
            let wide = self.swizzle(AluSrc::swz(d, &[0; 4][..n]), p.n)?;
            let lane = self.swizzle(AluSrc::swz(wide, &[j]), 1)?;
            let value = self.swizzle(AluSrc::swz(lane, &[0; 4][..n]), p.n)?;
            let deref = self.lhs(var)?;
            self.store_deref(deref, value, p.n, 1 << j)?;
            self.end_statement()?;
        }
        Ok(())
    }

    /// The `v * m` of a grafted local, made ahead of the statement that reads
    /// the local ([`grafted`]): the lanes' temporary.
    pub(super) fn grafted_vec_mat(&mut self, root: ValueId) -> Result<VarId, PassError> {
        let m = self.m;
        let Some(&Op::LoadLocal { local, .. }) = m.def(root) else { return Err(shape("a vector times a matrix")) };
        for x in parts(m, root) {
            self.chain[x.0 as usize] = Chain::No;
        }
        for x in parts(m, root) {
            self.instr(x)?;
        }
        self.local_var(local.0 as usize)
    }
}
