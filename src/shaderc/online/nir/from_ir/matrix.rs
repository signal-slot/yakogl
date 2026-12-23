// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A matrix times a vector: the front end's terms found ([`mat_vec_chains`])
//! and GLSL IR's flattened product built ([`Tx::mat_vec`]).

use super::vars::{float_type, uniform_at};
/* the scope this code had in the one file: the parent's imports and items */
use super::*;

/// The element of a column read at a run-time index (a matrix array's
/// select, aggregates.rs `UniColumn`).
const AT_INDEX: u16 = u16::MAX;

/// A matrix column the IR reads: `LoadUniform` of column `col` of the
/// matrix uniform `u` (element `elem` of an array). Also glsl_const.rs's
/// (a matrix product's folded vector).
pub(in super::super) fn column_of(m: &Module<'_>, v: ValueId) -> Option<(usize, u16, u8)> {
    if let Some(c) = super::aggregates::uniform_column_of(m, v) {
        return (c.base == BaseType::Float).then_some((c.u, AT_INDEX, c.col));
    }
    let Some(&Op::LoadUniform { dword_off, comps }) = m.def(v) else { return None };
    let (u, at) = uniform_at(m, dword_off)?;
    let (_, rows, cols) = float_type(m.uniforms[u].gl_type)?;
    (cols > 1 && at.lane == 0 && comps == rows).then_some((u, at.elem, at.col))
}

/// Mark each `m * v` of the front end's `MatOrder::MesaGlsl` order
/// (`fmul(m[1], v.y)`, `ffma(m[0], v.x, _)`, then `ffma(m[j], v[j], _)` for
/// j = 2 up: ir.rs `MatOrder`), its terms `Origin::MatVec` in the table,
/// whose columns are one uniform matrix's and whose terms have no other
/// reader. A term left unmarked is refused ([`Tx::alu`]).
pub(super) fn mat_vec_chains(m: &Module<'_>, uses: &[u16], chain: &mut [Chain]) {
    let term = |v: ValueId| m.origin_of(v) == Some(Origin::MatVec);
    for i in (0..m.instrs.len()).rev() {
        /* a product that is a built-in's argument (call.rs `mark_arg`) */
        let arg = matches!(chain[i], Chain::Arg { .. });
        if (chain[i] != Chain::No && !arg)
            || !matches!(m.instrs[i], Op::Alu(AluOp::Ffma, _))
            || !term(ValueId(i as u32))
        {
            continue;
        }
        /* the terms from the root down: (column, vector source) */
        let mut terms = [(ValueId(0), Src::id(ValueId(0))); 4];
        let mut n = 0;
        let mut at = ValueId(i as u32);
        let width = width(m, at);
        let ok = loop {
            match m.def(at) {
                Some(&Op::Alu(AluOp::Ffma, [c, v, acc])) if n < 3 && term(at) => {
                    terms[n] = (c.val, v);
                    n += 1;
                    if uses[acc.val.0 as usize] != 1 || acc.swizzle != [0, 1, 2, 3] || self::width(m, acc.val) != width
                    {
                        break false;
                    }
                    at = acc.val;
                }
                Some(&Op::Alu(AluOp::Fmul, [c, v, _])) if n >= 1 && term(at) => {
                    terms[n] = (c.val, v);
                    n += 1;
                    break true;
                }
                _ => break false,
            }
        };
        if !ok {
            continue;
        }
        /* terms[n-1] is m[1] * v.y, terms[n-2] m[0] * v.x, the rest m[j]
         * * v[j] for j = 2 up, root last */
        let lane_of = |k: usize| match n - 1 - k {
            0 => 1,
            1 => 0,
            j => j as u8,
        };
        let Some((u, elem, _)) = column_of(m, terms[0].0) else { continue };
        let fits = (0..n).all(|k| {
            let (c, v) = terms[k];
            let j = lane_of(k);
            column_of(m, c) == Some((u, elem, j))
                && v.val == terms[0].1.val
                && v.swizzle[..width as usize].iter().all(|&s| s == v.swizzle[0])
                && v.swizzle[0] == j
        });
        let (_, _, cols) = float_type(m.uniforms[u].gl_type).unwrap_or((0, 0, 0));
        let vec = terms[0].1.val;
        /* the columns and the vector are read by the product alone: Mesa
         * reads each again for each term (get_column, get_element,
         * lower_mat_op_to_vec.cpp:104-122) */
        let alone = (0..n).all(|k| uses[terms[k].0 .0 as usize] == 1) && uses[vec.0 as usize] as usize == n;
        /* a product inside a built-in's argument is not built ([`calls`]) */
        let free = (0..n).all(|k| chain[terms[k].0 .0 as usize] == Chain::No) && chain[vec.0 as usize] == Chain::No;
        if !fits || n != cols as usize || !alone || !free {
            continue;
        }
        chain[i] = Chain::Root(n as u8);
        let mut at = ValueId(i as u32);
        for k in 0..n {
            chain[terms[k].0 .0 as usize] = Chain::Inner;
            if k + 1 < n {
                let Some(&Op::Alu(_, [_, _, acc])) = m.def(at) else { break };
                chain[acc.val.0 as usize] = Chain::Inner;
                at = acc.val;
            }
        }
        /* a vector that is a variable's read is read again per term; any
         * other is first stored in a temporary (`mat_op_to_vec`,
         * :329-354) */
        if matches!(m.def(vec), Some(Op::LoadInput { .. } | Op::LoadUniform { .. } | Op::LoadLocal { index: None, .. }))
        {
            chain[vec.0 as usize] = Chain::Inner;
        }
    }
}

/// Whether the store `store` of a matrix product's grafted vector stores
/// lanes 0 up of a variable's read whole, in order, the local's every
/// lane (`highp vec2 c = a_coords.xy`, then `u_arr[i] * c`): tree
/// grafting moves the swizzle into the product, which then reads
/// `a_coords.xy` as the product of the swizzle written there does (Mesa's
/// words are the same), so the product reads the variable again for each
/// term ([`Tx::mat_vec`], locals.rs `grafted_vector`).
pub(super) fn is_stored_lanes_read(m: &Module<'_>, uses: &[u16], chain: &[Chain], store: &Op) -> bool {
    let &Op::StoreLocal { local, index: None, src, write_mask } = store else { return false };
    let Some(n) = m.locals.get(local.0 as usize).map(|d| d.ty.comps) else { return false };
    let i = src.val.0 as usize;
    let load = matches!(
        m.def(src.val),
        Some(Op::LoadUniform { .. } | Op::LoadInput { .. } | Op::LoadLocal { index: None, .. })
    );
    load && n >= 1
        && n <= width(m, src.val)
        && u16::from(write_mask) == (1u16 << n) - 1
        && uses.get(i) == Some(&1)
        && chain.get(i) == Some(&Chain::No)
        && (0..usize::from(n)).all(|c| usize::from(src.swizzle[c]) == c)
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The matrix products the store `v` holds, each flattened into its
    /// own assignment, in the order of their place ([`defer_rhs`]).
    pub(super) fn held_products(&mut self, v: ValueId) -> Result<(), PassError> {
        let mut roots = [(0u32, 0u32); 16];
        let mut n = 0;
        for (k, &(store, place)) in self.holder.iter().enumerate().take(v.0 as usize) {
            if store == v.0 {
                if n == roots.len() {
                    return Err(shape("more than 16 matrix products in one statement"));
                }
                roots[n] = (place, k as u32);
                n += 1;
            }
        }
        roots[..n].sort_unstable();
        for &(_, r) in &roots[..n] {
            let Chain::Root(cols) = self.chain[r as usize] else { continue };
            self.flat[r as usize] = self.mat_vec(ValueId(r), cols)?;
        }
        Ok(())
    }

    /// The 16-bit matrix array's element at a run-time index read by a
    /// 32-bit product (`u_arr[i] * v`, `u_arr` mediump): lower_precision's
    /// `lowerp = f162f(u_arr[i])` ahead of the product
    /// (`lower_variables_visitor::handle_rvalue`, lower_precision.cpp
    /// :1256-1279), split per column as [`Tx::convert_matrix`] splits a
    /// whole matrix's: column `j` of the 32-bit temporary, then the
    /// element's column at the index read again ([`Tx::index_read`]),
    /// `f2f32` of it. `cols` are the product's columns, each the IR's
    /// select of the array's column `j` (aggregates.rs `UniColumn`).
    fn convert_element_at_index(&mut self, cols: &[ValueId], rows: u8) -> Result<VarId, PassError> {
        let t = self.var(mode::FUNCTION_TEMP, rows, cols.len() as u8, 0, 0, -1, "flattening_tmp")?;
        for (j, &c) in cols.iter().enumerate() {
            let index = self.index(j as u32)?;
            let d = self.b.deref_var(t)?;
            let lhs = self.b.sh.deref_array_create(d, index)?;
            self.b.insert(lhs)?;
            let lhs = self.b.sh.instr(lhs).def;
            let v = self.index_read(c)?;
            let v =
                if self.b.sh.def(v.def).bits == 16 { self.b.alu(NirOp::F2f32, &[AluSrc::from(v.def)])? } else { v.def };
            self.store_deref(lhs, v, rows, (1 << rows) - 1)?;
            self.end_statement()?;
        }
        Ok(t)
    }

    /// `m * v` as GLSL IR has it when glsl_to_nir runs: flattened into
    /// its own assignment ahead of the statement that reads it
    /// (`do_expression_flattening`, lower_mat_op_to_vec.cpp:96; the
    /// temporary is `flattening_tmp`, ir_expression_flattening.cpp:74),
    /// its vector first stored in a temporary when it is not a variable's
    /// read (`mat_op_to_vec`, :329-354), then `do_mul_mat_vec`
    /// (:156-178): `fmul(m[0], v.x)`, then `fadd(r, fmul(m[j], v[j]))` for
    /// each next column, every column and lane read again from its
    /// variable (`get_column`, `get_element`, :104-122). The statement
    /// that reads the product reads `flattening_tmp` where it reads the
    /// product ([`Tx::value`]), after every product it holds is
    /// flattened.
    fn mat_vec(&mut self, root: ValueId, n: u8) -> Result<VarId, PassError> {
        let m = self.m;
        /* lower_precision's 16-bit matrix product (its flattening_tmp, the
         * columns' reads) is not built (precision.rs) */
        if self.medium(root) {
            return Err(shape("a mediump matrix product"));
        }
        /* the columns, by walking the chain again (mat_vec_chains checked it) */
        let mut cols = [ValueId(0); 4];
        let mut vec = Src::id(ValueId(0));
        let mut at = root;
        for k in 0..n as usize {
            let Some(&Op::Alu(_, [c, v, acc])) = m.def(at) else { return Err(shape("a matrix product")) };
            let j = match n as usize - 1 - k {
                0 => 1,
                1 => 0,
                j => j,
            };
            cols[j] = c.val;
            vec = v;
            at = acc.val;
        }
        /* the product is a column's type, vecN of the matrix's rows
         * (do_mul_mat_vec, lower_mat_op_to_vec.cpp:163-176), whatever
         * lanes the IR's terms fill */
        let (u, _, _) = column_of(m, cols[0]).ok_or(shape("a matrix product"))?;
        let (_, width, _) = float_type(m.uniforms[u].gl_type).ok_or(shape("a matrix product"))?;
        /* a grafted local's read: the variable its right-hand side reads
         * ([`grafted_vector`]) */
        let vec_op = super::locals::grafted_vector(m, self.chain, vec.val)?;
        let reread = self.chain[vec.val.0 as usize] == Chain::Inner;
        let vec_var = if let Some(&Chain::Root(k)) = self.chain.get(vec.val.0 as usize) {
            /* `(m * n) * v`, which GLSL's opt_algebraic rewrites as
             * `m * (n * v)` (opt_algebraic.cpp:240-252) as the front end
             * does: the inner product is flattened first (the flattening
             * visitor leaves the operand before the expression,
             * ir_expression_flattening.cpp:62-79) and the outer one reads
             * its temporary, a variable */
            self.mat_vec(vec.val, k)?
        } else if reread {
            VarId::NONE
        } else {
            /* the vector's own values, made in its mat_op_to_vec
             * assignment ([`Chain::DeferVec`]) */
            for k in 0..root.0 as usize {
                if self.chain[k] == Chain::DeferVec(root.0) {
                    self.chain[k] = Chain::No;
                    self.instr(ValueId(k as u32))?;
                }
            }
            let t = self.temp("mat_op_to_vec", self::width(m, vec.val), 0)?;
            let comps = self.b.sh.var(t).ty.vec;
            self.store(t, comps, Src::id(vec.val), (1 << comps) - 1, false)?;
            t
        };
        /* a 16-bit matrix read by the 32-bit product: `f162f` of it, an
         * expression flattened first (precision.rs `convert_matrix`) */
        let (_, rows, mcols) = float_type(m.uniforms[u].gl_type).ok_or(shape("a matrix product"))?;
        /* a structure uniform's member is 32-bit, its columns its chain's
         * (struct_uniforms.rs) */
        let wide = if super::struct_uniforms::struct_root(m.uniforms[u].name).is_some() {
            None
        } else {
            let mvar = self.uniform_var(u, rows, mcols, BaseType::Float)?;
            match (self.var_bits(mvar), m.uniforms[u].array_len > 1) {
                (16, true) if column_of(m, cols[0]).is_some_and(|x| x.1 == AT_INDEX) => {
                    Some(self.convert_element_at_index(&cols[..n as usize], rows)?)
                }
                (16, true) => return Err(shape("a matrix product of an element of a 16-bit matrix array (not built)")),
                (16, false) => Some(self.convert_matrix(mvar, mcols, 32)?),
                _ => None,
            }
        };
        let result = self.temp("flattening_tmp", width, 0)?;
        let deref = self.lhs(result)?;
        let mut acc = DefId::NONE;
        for (j, &c) in cols.iter().enumerate().take(n as usize) {
            let col = match wide {
                Some(t) => Val { def: self.column(t, j as u8)?, swz: [0, 1, 2, 3] },
                None if column_of(m, c).is_some_and(|x| x.1 == AT_INDEX) => self.index_read(c)?,
                None => self.load(*m.def(c).ok_or(shape("a matrix product"))?)?,
            };
            let v = if reread {
                self.load(vec_op)?
            } else {
                let d = self.b.deref_var(vec_var)?;
                let comps = self.b.sh.var(vec_var).ty.vec;
                Val { def: self.load_deref(d, comps)?, swz: [0, 1, 2, 3] }
            };
            /* a 16-bit vector variable's conversion in the flattened
             * product is not built (a 16-bit matrix is widened first,
             * above) */
            if self.b.sh.def(col.def).bits == 16 || self.b.sh.def(v.def).bits == 16 {
                return Err(shape("a matrix product of a 16-bit vector variable"));
            }
            let lane = v.swz[j];
            let x = self.swizzle(AluSrc::swz(v.def, &[lane]), 1)?;
            let t =
                self.b.alu_comps(NirOp::Fmul, width, &[col.def.into(), AluSrc::swz(x, &[0; 4][..width as usize])])?;
            acc = if j == 0 { t } else { self.b.alu_comps(NirOp::Fadd, width, &[acc.into(), t.into()])? };
        }
        self.store_deref(deref, acc, width, (1 << width) - 1)?;
        self.end_statement()?;
        Ok(result)
    }
}
