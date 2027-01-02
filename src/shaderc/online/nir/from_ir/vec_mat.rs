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
//! lowp uniform, a 16-bit local) is read as it is. A structure's matrix is no
//! variable of its own: its columns are read through its chain
//! (matrix.rs [`Tx::element_column`]), and it is 32-bit.
//!
//! A vector that is no whole variable, a look-up (`texture2D(s, uv) * m`),
//! an operation or lanes of a variable (`u.xy * m`), is no dereference: it
//! is stored in its `mat_op_to_vec` whatever the product's width, and the
//! products inside it are flattened ahead of it, as in `m * v`
//! ([`super::matrix`]). A 32-bit (highp) product of two whole variables has
//! neither a conversion nor a temporary: `do_mul_vec_mat` alone.

/* the scope this code had in the one file: the parent's imports and items */
use super::locals::{column_load, Matrix, Place};
use super::matrix::product_column;
use super::*;

/// What holds the vector of a `v * m`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Vector {
    /// A whole variable: a dereference, read again for each column.
    Variable,
    /// Lanes of a variable: no dereference.
    Lanes,
    /// Any other value: made in its `mat_op_to_vec` assignment.
    Expression,
}

/// The `v * m` whose first dot product is value `i`: the vector, the
/// matrix (`None` for an array's element or a structure's member, whose
/// columns are read by their chains), its columns (`n`, the dots' count)
/// and rows (the vector's width), and the constructor's temporary each dot
/// is stored to, one lane each, right after the dots.
#[derive(Clone, Copy)]
struct Product {
    vec: Src,
    of: Vector,
    x: Option<Matrix>,
    cols: [ValueId; 4],
    n: u8,
    rows: u8,
    dot: AluOp,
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
    /* the vector is read by the dots alone */
    let whole = v.swizzle[..rows as usize].iter().enumerate().all(|(k, &l)| l as usize == k);
    let of = match m.def(v.val) {
        Some(
            &Op::LoadInput { comps, .. } | &Op::LoadUniform { comps, .. } | &Op::LoadLocal { index: None, comps, .. },
        ) => {
            if whole && comps == rows {
                Vector::Variable
            } else {
                Vector::Lanes
            }
        }
        Some(Op::Alu(..) | Op::Tex { .. }) if !super::int_bool::is_konst(m, v.val) => Vector::Expression,
        _ => return None,
    };
    let n = *uses.get(v.val.0 as usize)? as usize;
    if !plain(i) || !(2..=4).contains(&n) || column_load(m, v.val).is_some() {
        return None;
    }
    /* an array's element or a structure's member is read by its chain */
    let variable = column_load(m, c.val).filter(
        |x| !matches!(x.0, Matrix::Uniform(u) if super::struct_uniforms::struct_root(m.uniforms[u].name).is_some()),
    );
    let element = product_column(m, c.val);
    let cols = variable.map(|x| x.2).or(element.map(|x| x.2))?;
    if cols as usize != n || i + 2 * n > m.instrs.len() {
        return None;
    }
    let mut columns = [c.val; 4];
    /* the dots, one per column in order, each of the same vector read */
    for j in 0..n {
        let k = i + j;
        let Op::Alu(d, [vj, cj, _]) = m.instrs[k] else { return None };
        if d != dot || vj != v || !plain(k) || uses[k] != 1 || uses[cj.val.0 as usize] != 1 {
            return None;
        }
        let same = match (variable, element) {
            (Some((x, ..)), _) => column_load(m, cj.val) == Some((x, j as u8, cols)),
            (None, Some((x, ..))) => product_column(m, cj.val) == Some((x, j as u8, cols)),
            (None, None) => false,
        };
        if !same {
            return None;
        }
        columns[j] = cj.val;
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
    Some(Product { vec: v, of, x: variable.map(|x| x.0), cols: columns, n: n as u8, rows, dot })
}

/// The vector of the matrix product that value `r` is the root of: `m * v`
/// ([`Chain::Root`]) or `v * m` ([`Chain::VecMat`]).
pub(super) fn product_vector(m: &Module<'_>, chain: &[Chain], r: usize) -> Option<ValueId> {
    match (chain.get(r)?, m.def(ValueId(r as u32))?) {
        (Chain::Root(_), Op::LoadLocal { .. }) => match m.def(first_dot(m, r)?)? {
            &Op::Alu(_, [v, ..]) => Some(v.val),
            _ => None,
        },
        (Chain::Root(_), &Op::Alu(_, [_, v, _])) | (Chain::VecMat, &Op::Alu(_, [v, ..])) => Some(v.val),
        _ => None,
    }
}

/// Mark each `v * m` ([`product_at`]): its first dot
/// [`Chain::VecMat`], a vector that is a variable's read [`Chain::Inner`],
/// the columns' reads, the other dots and the stores [`Chain::VecMatPart`],
/// all made by [`Tx::vec_mat`]. An expression's values are deferred to the
/// product (glsl_ir.rs `defer_rhs`). A product any other mark holds is left
/// alone.
pub(super) fn chains(m: &Module<'_>, uses: &[u16], chain: &mut [Chain]) {
    let mut i = 0;
    while i < m.instrs.len() {
        let Some(p) = product_at(m, uses, i) else {
            i += 1;
            continue;
        };
        let n = p.n as usize;
        let parts = (i..i + 2 * n).chain(p.cols[..n].iter().map(|c| c.0 as usize));
        let vec = p.vec.val.0 as usize;
        /* `(n * v) * m`, whose vector is a product itself */
        let product = matches!(chain[vec], Chain::Root(_));
        if (chain[vec] != Chain::No && !product) || parts.clone().any(|k| chain[k] != Chain::No) {
            i += 1;
            continue;
        }
        for k in parts {
            chain[k] = Chain::VecMatPart;
        }
        chain[i] = Chain::VecMat;
        if p.of != Vector::Expression {
            chain[vec] = Chain::Inner;
        }
        i += 2 * n;
    }
}

/// The first dot product of the `v * m` whose temporary the value `r` reads,
/// the one stored to lane 0: the stores are right ahead of the read.
fn first_dot(m: &Module<'_>, r: usize) -> Option<ValueId> {
    let &Op::LoadLocal { local: t, index: None, .. } = m.instrs.get(r)? else { return None };
    if !m.locals.get(t.0 as usize)?.name.is_empty() {
        return None;
    }
    m.instrs[..r].iter().rev().find_map(|op| match *op {
        Op::StoreLocal { local, src, write_mask: 1, .. } if local == t => Some(src.val),
        _ => None,
    })
}

/// Each `v * m` that [`chains`] marked and one value reads is a product of
/// the statement it is read in, as an `m * v` is: GLSL flattens the products
/// of a statement ahead of it, in one order. The read of its temporary is
/// [`Chain::Root`], of 0 columns, and the rest is made with it
/// ([`Tx::grafted_vec_mat`]).
pub(super) fn of_statements(m: &Module<'_>, uses: &[u16], chain: &mut [Chain]) {
    for r in 0..m.instrs.len() {
        if !matches!(chain[r], Chain::No | Chain::Arg { .. }) || uses[r] != 1 {
            continue;
        }
        let Some(dot) = first_dot(m, r) else { continue };
        if chain[dot.0 as usize] == Chain::VecMat {
            chain[dot.0 as usize] = Chain::VecMatPart;
            chain[r] = Chain::Root(0);
        }
    }
}

/// The `v * m` whose read `r` [`of_statements`] marked and no statement
/// holds is made where it stands: the marks as [`chains`] left them, what is
/// made with the product made with its first dot. Whether `r` is one.
pub(super) fn at_its_place(
    m: &Module<'_>,
    uses: &[u16],
    chain: &mut [Chain],
    holder: &mut ByValue<'_, (u32, u32)>,
    r: usize,
) -> bool {
    let Some(dot) = first_dot(m, r).filter(|d| product_at(m, uses, d.0 as usize).is_some()) else { return false };
    for c in chain.iter_mut() {
        match c {
            Chain::DeferVec(x) | Chain::Defer(x) | Chain::Kept { store: x } | Chain::DeferGraft { store: x, .. }
                if *x == r as u32 =>
            {
                *x = dot.0
            }
            _ => {}
        }
    }
    for h in holder.values_mut().filter(|h| h.0 == r as u32) {
        h.0 = dot.0;
    }
    chain[dot.0 as usize] = Chain::VecMat;
    chain[r] = Chain::No;
    true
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

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The `v * m` whose first dot is `root`, as GLSL IR has it when
    /// glsl_to_nir runs (this file's head): the products in the vector and
    /// the matrix's conversion flattened first, the vector's
    /// `mat_op_to_vec` assignment, then for each column the vector's read,
    /// the column's, the dot and the column's assignment, which is the
    /// constructor's store of its lane. A mediump or lowp product is 16-bit,
    /// a highp one 32-bit; an operand of the other width is converted. `key`
    /// is the value the products and the values of its vector are held by.
    pub(super) fn vec_mat(&mut self, key: ValueId, root: ValueId) -> Result<(), PassError> {
        let m = self.m;
        let p = product_at(m, self.uses, root.0 as usize).ok_or(shape("a vector times a matrix"))?;
        let bits = if self.medium(root) { 16 } else { 32 };
        let op = match p.dot {
            AluOp::Fdot2 => NirOp::Fdot2,
            AluOp::Fdot3 => NirOp::Fdot3,
            _ => NirOp::Fdot4,
        };
        /* `(n * v) * m`: the inner product's `flattening_tmp`, a variable,
         * when the outer one reads it whole */
        let inner = match self.chain[p.vec.val.0 as usize] {
            Chain::Root(k) => Some(k),
            _ => None,
        };
        /* an expression, a grafted local's right-hand side too */
        let expression = inner.is_none() && self.chain[p.vec.val.0 as usize] != Chain::Inner;
        if expression {
            self.held_products(key)?;
        }
        let vop = super::locals::grafted_vector(m, self.chain, p.vec.val)?;
        let half = self.half_vector(&vop);
        let again = !expression && inner.is_none() && p.of == Vector::Variable && half == (bits == 16);
        /* the matrix: a variable of the product's width as it is, any other
         * converted and flattened (precision.rs). An input's variable is
         * made after the vector's first read: a variable is made at its
         * first use, and the order of the inputs is the order
         * `gl_nir_lower_packed_varyings` unpacks them in */
        let input = bits == 32 && matches!(p.x, Some(Matrix::Input(_)));
        let mut mat: Option<Place> = match p.x {
            Some(x) if !input => {
                let x = self.matrix_place(x)?;
                Some(if self.place_bits(x) == bits { x } else { self.convert_matrix(x, bits)?.into() })
            }
            /* an element's columns are read by their chains, those of the
             * other width converted ahead of the product */
            None if self.element_bits(p.cols[0])? != bits => {
                Some(self.convert_element(&p.cols[..usize::from(p.n)], p.rows, bits)?.into())
            }
            _ => None,
        };
        let tmp = if let Some(k) = inner {
            let t = self.mat_vec(p.vec.val, k)?;
            self.inner_product(t, bits)?
        } else if expression {
            let mut lanes = p.vec.swizzle;
            self.expression_vector(key, p.vec.val, bits, &mut lanes[..usize::from(p.rows)])?
        } else if again {
            VarId::NONE
        } else {
            let t = if bits == 16 {
                self.plain_half_temp("mat_op_to_vec", p.rows)?
            } else {
                self.temp("mat_op_to_vec", p.rows, 0)?
            };
            let lhs = self.b.deref_var(t)?;
            let x = self.load(vop)?;
            /* `f2fmp` is the variable's, its swizzle the converted
             * value's; `f2f32` is that of the swizzled value */
            let lanes = p.vec.swizzle.map(|l| x.swz[usize::from(l & 3)]);
            let pick = |t: &mut Self, v| t.swizzle(AluSrc::swz(v, &lanes[..usize::from(p.rows)]), p.rows);
            let value = match (self.b.sh.def(x.def).bits, bits) {
                (32, 16) => {
                    let half = self.b.alu(NirOp::F2fmp, &[AluSrc::from(x.def)])?;
                    pick(self, half)?
                }
                (16, 32) => {
                    let lanes = pick(self, x.def)?;
                    self.b.alu(NirOp::F2f32, &[AluSrc::from(lanes)])?
                }
                _ => pick(self, x.def)?,
            };
            self.store_deref(lhs, value, p.rows, (1 << p.rows) - 1)?;
            self.end_statement()?;
            t
        };
        for j in 0..p.n {
            let a = if tmp.is_none() {
                let x = self.load(vop)?;
                if self.b.sh.def(x.def).comps != p.rows {
                    return Err(shape("a vector times a matrix of a vector read in part (not built)"));
                }
                x.def
            } else {
                let d = self.b.deref_var(tmp)?;
                self.load_deref(d, p.rows)?
            };
            if let (true, Some(x)) = (input, p.x) {
                mat = Some(self.matrix_place(x)?);
            }
            let col = p.cols[usize::from(j)];
            let c = match mat {
                Some(x) => self.column(x, j)?,
                None => self.element_column(col)?,
            };
            if self.b.sh.def(a).bits != bits || self.b.sh.def(c).bits != bits {
                return Err(shape("a vector times a matrix of operands of two widths (not built)"));
            }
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
            if self.var_bits(var) != bits || self.b.sh.var(var).ty.vec != p.n {
                return Err(shape("a vector times a matrix stored to a temporary of the other width (not built)"));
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

    /// The `v * m` made ahead of the statement that holds it
    /// ([`of_statements`], [`grafted`]): the lanes' temporary.
    pub(super) fn grafted_vec_mat(&mut self, root: ValueId) -> Result<VarId, PassError> {
        let m = self.m;
        let Some(&Op::LoadLocal { local, .. }) = m.def(root) else { return Err(shape("a vector times a matrix")) };
        if let Some(dot) = first_dot(m, root.0 as usize) {
            if product_at(m, self.uses, dot.0 as usize).is_some() {
                self.vec_mat(root, dot)?;
                return self.local_var(local.0 as usize);
            }
        }
        for x in parts(m, root) {
            self.chain[x.0 as usize] = Chain::No;
        }
        for x in parts(m, root) {
            self.instr(x)?;
        }
        self.local_var(local.0 as usize)
    }
}
