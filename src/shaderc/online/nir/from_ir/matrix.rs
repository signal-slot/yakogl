// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A matrix times a vector: the front end's terms found ([`mat_vec_chains`])
//! and GLSL IR's flattened product built ([`Tx::mat_vec`]).

use super::aggregates::{input_column, Slot};
use super::locals::{column_load, Matrix, Place};
use super::vars::{float_type, uniform_at};
use crate::shaderc::online::ir::GlslPrecision;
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
        return c.col.filter(|_| c.base == BaseType::Float).map(|j| (c.u, AT_INDEX, j));
    }
    if let Some((u, j)) = super::aggregate_uniform::matrix_column(m, v) {
        return Some((u, AT_INDEX, j));
    }
    let Some(&Op::LoadUniform { dword_off, comps }) = m.def(v) else { return None };
    let (u, at) = uniform_at(m, dword_off)?;
    let (_, rows, cols) = float_type(m.uniforms[u].gl_type)?;
    (cols > 1 && at.lane == 0 && comps == rows).then_some((u, at.elem, at.col))
}

/// Whether `cols` are the columns, in order, of one matrix that is a member of
/// a structure uniform: no variable of its own, and 32-bit whatever its
/// precision.
pub(super) fn member_columns(m: &Module<'_>, cols: &[ValueId]) -> bool {
    let Some((u, elem, _)) = cols.first().and_then(|&c| column_of(m, c)) else { return false };
    super::struct_uniforms::struct_root(m.uniforms[u].name).is_some()
        && float_type(m.uniforms[u].gl_type).is_some_and(|x| usize::from(x.2) == cols.len())
        && cols.iter().enumerate().all(|(j, &c)| column_of(m, c) == Some((u, elem, j as u8)))
}

/// The matrix a product's column reads: a uniform (element `elem` of an
/// array, [`column_of`]) or a matrix local or input (locals.rs
/// [`column_load`]: a `const` global, a local, an attribute or a varying),
/// or an element of an array of matrices a fragment shader reads
/// (aggregates.rs [`input_column`]: its column 0).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ColumnOf {
    Uniform(usize, u16),
    Var(Matrix),
    Element(Slot),
}

/// The matrix the load `v` reads a whole column of, the column and the
/// matrix's columns: `None` for any other value.
pub(super) fn product_column(m: &Module<'_>, v: ValueId) -> Option<(ColumnOf, u8, u8)> {
    if let Some((u, elem, j)) = column_of(m, v) {
        let (_, _, cols) = float_type(m.uniforms[u].gl_type)?;
        return Some((ColumnOf::Uniform(u, elem), j, cols));
    }
    if let Some((s, j, cols)) = input_column(m, v) {
        return Some((ColumnOf::Element(s), j, cols));
    }
    match column_load(m, v)? {
        (x @ (Matrix::Local(_) | Matrix::Input(_)), j, cols) => Some((ColumnOf::Var(x), j, cols)),
        _ => None,
    }
}

/// Mark each `m * v` of the front end's `MatOrder::MesaGlsl` order
/// (`fmul(m[1], v.y)`, `ffma(m[0], v.x, _)`, then `ffma(m[j], v[j], _)` for
/// j = 2 up: ir.rs `MatOrder`), its terms `Origin::MatVec` in the table,
/// whose columns are one matrix's (a uniform, a local or an input:
/// [`product_column`]) and whose terms have no other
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
        let Some((x, _, cols)) = product_column(m, terms[0].0) else { continue };
        /* each term's lane is the vector's own, or the one a swizzle
         * (`m * v.zw`) names */
        let fits = (0..n).all(|k| {
            let (c, v) = terms[k];
            product_column(m, c) == Some((x, lane_of(k), cols))
                && v.val == terms[0].1.val
                && v.swizzle[..width as usize].iter().all(|&s| s == v.swizzle[0])
        });
        let vec = terms[0].1.val;
        /* the columns and the vector are read by the product alone: Mesa
         * reads each again for each term (get_column, get_element,
         * lower_mat_op_to_vec.cpp:104-122) */
        /* a constant vector is made where it is read, whoever else reads it */
        let konst = super::int_bool::is_konst(m, vec);
        let alone = (0..n).all(|k| uses[terms[k].0 .0 as usize] == 1) && (konst || uses[vec.0 as usize] as usize == n);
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
        super::uniform_index::reread(m, uses, chain, vec);
    }
}

/// Whether the store `store` of a matrix product's grafted vector stores
/// lanes 0 up of a variable's read, in order, the local's every lane: the
/// whole variable (`highp vec3 c = a_color;`) or its first lanes
/// (`highp vec2 c = a_coords.xy`, then `u_arr[i] * c`). Tree grafting moves
/// the right-hand side into the product, which then reads the variable as
/// the product written with it does (Mesa's words are the same), so the
/// product reads the variable again for each term ([`Tx::mat_vec`],
/// locals.rs `grafted_vector`, which drops the store's swizzle). A swizzle
/// wider than the variable (`vec3 w = v.xyx;` of a `vec2 v`) is not one:
/// its value is stored in the product's `mat_op_to_vec`.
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

/// The lanes of the matrix product `r`: the matrix's rows, where the IR reads
/// a uniform's column as a `vec4` ([`column_of`]).
fn rows(m: &Module<'_>, r: ValueId) -> u8 {
    if let Some(&Op::Alu(_, [c, ..])) = m.def(r) {
        if let Some((u, ..)) = column_of(m, c.val) {
            return float_type(m.uniforms[u].gl_type).map_or(4, |t| t.1);
        }
    }
    width(m, r)
}

/// The bit of a product's place that is its number in the visitor's order
/// already, a condition's (cf.rs `cond_products`).
pub(super) const ORDERED: u32 = 1 << 31;

/// When the flattening visitor meets the product `r`, whose place in its
/// statement is `place` (glsl_ir.rs `defer_rhs`), a key to sort by: when it
/// leaves the operation that reads it, its operands in order
/// (ir_rvalue_visitor.cpp `visit_leave`). A product read through a swizzle or
/// a conversion has that node for its reader, which the visitor leaves
/// before it goes on to the next operand: `max(m * v, (u * n).x)` flattens
/// `u * n` first. The values of a statement are numbered in the order of
/// their evaluation, so the key is the operation, or the product itself when
/// it is wrapped so.
fn left_at(m: &Module<'_>, place: u32, r: u32) -> (u32, bool, u32) {
    if place & ORDERED != 0 {
        return (place & !ORDERED, false, 0);
    }
    let (by, mut o) = (ValueId(place >> 2), (place & 3) as usize);
    /* a grafted local's product is wrapped where the local is read */
    let Some(&Op::Alu(a, srcs)) = m.def(by) else { return (by.0, false, 0) };
    /* `a > b` is `b < a`: its operands' order, not that of their making */
    if a == AluOp::Flt && !matches!(m.origin_of(by), Some(Origin::Builtin { .. })) {
        return (by.0, true, o as u32);
    }
    let half = |v: ValueId| m.prec_of(v) == Prec::Medium;
    let mut wrapped = half(ValueId(r)) != half(by);
    let mut read = srcs[..a.arity()].get(o).copied();
    if let Some(Origin::Builtin { id, args, .. }) = m.origin_of(by) {
        /* the argument itself, whichever operand of this operation it is */
        let args = m.origin_args_of(args);
        let k = args.iter().position(|a| a.val.0 == r);
        read = k.map(|k| args[k]);
        o = k.unwrap_or(o);
        match builtin_call::builtin_name(id) {
            /* their bodies read `dot(N, I)` and `x >= edge` first */
            Some("refract" | "step") if o < 2 => return (by.0, true, 1 - o as u32),
            Some("reflect") if o < 2 && !half(by) => o = 1 - o,
            /* `a.yzx * b.zxy` */
            Some("cross") => wrapped = true,
            _ => {}
        }
        /* each argument of a mediump call is converted */
        wrapped |= half(by);
    }
    let n = usize::from(rows(m, ValueId(r)));
    let whole = read.is_some_and(|s| {
        s.val.0 == r
            && usize::from(width(m, by)) >= n
            && s.swizzle[..n].iter().enumerate().all(|(c, &l)| usize::from(l) == c)
    });
    if whole && !wrapped {
        (by.0, true, o as u32)
    } else {
        (r, false, 0)
    }
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The matrix products the store `v` holds, each flattened into its
    /// own assignment, in the order of their place ([`defer_rhs`],
    /// [`left_at`]), after the products its own vector holds in turn. A
    /// chain of locals, each a product of the one before, is as long as the
    /// shader, so this goes down and up it in a loop.
    pub(super) fn held_products(&mut self, v: ValueId) -> Result<(), PassError> {
        let mut at = v;
        loop {
            if let Some(r) = self.next_held(at) {
                at = r;
                continue;
            }
            if at == v {
                return Ok(());
            }
            let Chain::Root(cols) = self.chain[at.0 as usize] else { return Err(shape("a matrix product")) };
            let tmp = self.mat_vec(at, cols)?;
            self.set_flat(at.0 as usize, tmp)?;
            at = ValueId(self.holder.get(at.0 as usize).ok_or(shape("a matrix product"))?.0);
        }
    }

    /// The first product that `v` holds and that is not flattened yet.
    fn next_held(&self, v: ValueId) -> Option<ValueId> {
        let rows = self.holder.rows().iter().take_while(|r| r.0 < v.0);
        rows.filter(|r| {
            r.1 .0 == v.0 && matches!(self.chain[r.0 as usize], Chain::Root(_)) && self.flat(r.0 as usize).is_none()
        })
        .min_by_key(|r| (left_at(self.m, r.1 .1, r.0), r.0))
        .map(|r| ValueId(r.0))
    }

    /// The values deferred to the assignment `key` of a product's vector, a
    /// constructor's argument or a branch's operand ([`defer_rhs`],
    /// mat_ctor.rs `defer_scalars`, cf.rs `pick_id`), in their order: an
    /// operation's own, a grafted local's right-hand side, a held product's
    /// read from its `flattening_tmp`.
    pub(super) fn deferred(&mut self, key: ValueId) -> Result<(), PassError> {
        for k in 0..self.chain.len().min(key.0 as usize + 1) {
            match self.chain[k] {
                Chain::DeferVec(r) | Chain::Defer(r) if r == key.0 => self.chain[k] = Chain::No,
                Chain::DeferGraft { graft, store } if store == key.0 => self.chain[k] = Chain::GraftRead(graft.get()),
                /* a held product, a built-in that stays at its place */
                Chain::Root(_) if self.holder.get(k).is_some_and(|h| h.0 == key.0) => {
                    self.read_temporary(k, self.flat(k))?;
                    continue;
                }
                Chain::Kept { store } if store == key.0 => {
                    self.read_temporary(k, self.flat(k))?;
                    continue;
                }
                _ => continue,
            }
            self.instr(ValueId(k as u32))?;
        }
        Ok(())
    }

    /// The temporary of `bits` bits the terms of the product `root` read
    /// its vector from, `lanes` of the value `vec`, one that is no
    /// variable's read, after the products inside it
    /// ([`Tx::held_products`]): a vector that is one of them whole, a
    /// grafted local's, is its `flattening_tmp`, a variable; any other is
    /// stored in a `mat_op_to_vec` (lower_mat_op_to_vec.cpp:329-354) of the
    /// vector's width, its swizzle and the conversion of the swizzled value
    /// with it. `lanes` is then the temporary's.
    pub(super) fn expression_vector(
        &mut self,
        root: ValueId,
        vec: ValueId,
        bits: u8,
        lanes: &mut [u8],
    ) -> Result<VarId, PassError> {
        let m = self.m;
        let comps = self::width(m, vec);
        /* a swizzle of the product is no dereference */
        let whole = lanes.len() == usize::from(comps) && lanes.iter().enumerate().all(|(k, &l)| usize::from(l) == k);
        if let Chain::DeferGraft { graft, .. } = self.chain[vec.0 as usize] {
            if let Some(&Op::StoreLocal { src, .. }) = m.instr(IrInstr(graft.get())) {
                let i = src.val.0 as usize;
                if matches!(self.chain[i], Chain::Root(_))
                    && (0..comps).all(|c| src.swizzle[usize::from(c)] == c)
                    && whole
                {
                    let var = self.flat(i);
                    if var.is_none() {
                        return Err(shape("a matrix product read ahead of its flattening_tmp"));
                    }
                    if self.b.sh.var(var).ty.vec == comps && self.var_bits(var) == bits {
                        return Ok(var);
                    }
                }
            }
        }
        self.deferred(root)?;
        let comps = lanes.len() as u8;
        let t = if bits == 16 {
            self.plain_half_temp("mat_op_to_vec", comps)?
        } else {
            self.temp("mat_op_to_vec", comps, 0)?
        };
        let mut swizzle = [0; 4];
        for (k, l) in lanes.iter_mut().enumerate() {
            swizzle[k] = *l;
            *l = k as u8;
        }
        self.store(t, comps, Src { val: vec, swizzle }, (1 << comps) - 1, false)?;
        Ok(t)
    }

    /// The width of the variable the matrix column `c` is read from: a
    /// mediump or lowp uniform's 16, a structure uniform's 32, an input's 32
    /// (nir_lower_mediump_io narrows it later).
    pub(super) fn element_bits(&mut self, c: ValueId) -> Result<u8, PassError> {
        let m = self.m;
        let Some((ColumnOf::Uniform(u, _), ..)) = product_column(m, c) else { return Ok(32) };
        if super::struct_uniforms::struct_root(m.uniforms[u].name).is_some() {
            return Ok(32);
        }
        let (_, rows, cols) = float_type(m.uniforms[u].gl_type).ok_or(shape("a matrix product"))?;
        let var = self.uniform_var(u, rows, cols, BaseType::Float)?;
        Ok(self.var_bits(var))
    }

    /// A matrix array's element of the other width than the `bits` of the
    /// expression that reads it: a 16-bit one read by a 32-bit product
    /// (`u_arr[i] * v`, `u_arr` mediump) or a 32-bit one in a 16-bit
    /// expression. lower_precision's `lowerp = f162f(u_arr[i])` ahead of the
    /// product (`lower_variables_visitor::handle_rvalue`,
    /// lower_precision.cpp:1256-1279), split per column as
    /// [`Tx::convert_matrix`] splits a whole matrix's: column `j` of the
    /// temporary, then the element's column at the index read again
    /// ([`Tx::index_read`]) and its conversion. `cols` are the columns' IR
    /// values: each the select of the array's column `j` (aggregates.rs
    /// `UniColumn`) or a load of it. Also the element of an array of
    /// matrices among the inputs ([`ColumnOf::Element`]), in a tree
    /// `lower_precision` lowers.
    pub(super) fn convert_element(&mut self, cols: &[ValueId], rows: u8, bits: u8) -> Result<VarId, PassError> {
        let t = self.var(mode::FUNCTION_TEMP, rows, cols.len() as u8, 0, 0, -1, "flattening_tmp")?;
        if bits == 16 {
            self.b.sh.var_mut(t).ty.base = BaseType::Float16;
        }
        for (j, &c) in cols.iter().enumerate() {
            let index = self.index(j as u32)?;
            let d = self.b.deref_var(t)?;
            let lhs = self.b.sh.deref_array_create(d, index)?;
            self.b.insert(lhs)?;
            let lhs = self.b.sh.instr(lhs).def;
            let v = self.element_column(c)?;
            let op = if bits == 16 { NirOp::F2fmp } else { NirOp::F2f32 };
            let v = if self.b.sh.def(v).bits == bits { v } else { self.b.alu(op, &[AluSrc::from(v)])? };
            self.store_deref(lhs, v, rows, (1 << rows) - 1)?;
            self.end_statement()?;
        }
        Ok(t)
    }

    /// The column `c` of a matrix array's element, a uniform's
    /// ([`column_of`]) or an input's ([`ColumnOf::Element`]): its
    /// dereference and load, the index of the element evaluated again.
    pub(super) fn element_column(&mut self, c: ValueId) -> Result<DefId, PassError> {
        let m = self.m;
        let v = if m.origin_of(c) == Some(Origin::Index) || column_of(m, c).is_some_and(|x| x.1 == AT_INDEX) {
            self.index_read(c)?
        } else {
            self.load(*m.def(c).ok_or(shape("a matrix's column"))?)?
        };
        let comps = usize::from(self.b.sh.def(v.def).comps);
        if v.swz[..comps] != [0, 1, 2, 3][..comps] {
            return Err(shape("a matrix's column read through a swizzle"));
        }
        Ok(v.def)
    }

    /// Whether the uniform matrix (or an array of them) with the column `c` is
    /// 16-bit.
    pub(super) fn reads_half(&mut self, c: ValueId) -> Result<bool, PassError> {
        let m = self.m;
        let (u, _, _) = column_of(m, c).ok_or(shape("a matrix's column"))?;
        let (_, rows, cols) = float_type(m.uniforms[u].gl_type).ok_or(shape("a matrix's column"))?;
        let v = self.uniform_var(u, rows, cols, BaseType::Float)?;
        Ok(self.var_bits(v) == 16)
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
    pub(super) fn mat_vec(&mut self, root: ValueId, n: u8) -> Result<VarId, PassError> {
        if n == 0 {
            return self.grafted_vec_mat(root);
        }
        let m = self.m;
        /* the columns, by walking the chain again (mat_vec_chains checked it) */
        let mut cols = [ValueId(0); 4];
        let mut vec = ValueId(0);
        /* the lane of the vector each column is multiplied by */
        let mut lanes = [0u8; 4];
        let mut at = root;
        for k in 0..n as usize {
            let Some(&Op::Alu(_, [c, v, acc])) = m.def(at) else { return Err(shape("a matrix product")) };
            let j = match n as usize - 1 - k {
                0 => 1,
                1 => 0,
                j => j,
            };
            cols[j] = c.val;
            vec = v.val;
            lanes[j] = v.swizzle[0];
            at = acc.val;
        }
        /* a matrix local's or input's product, and lower_precision's 16-bit
         * product ([`Tx::var_mat_vec`]) */
        let uniform = matches!(product_column(m, cols[0]), Some((ColumnOf::Uniform(..), _, _)));
        if self.medium(root) || !uniform {
            return self.var_mat_vec(root, &cols[..n as usize], vec, lanes);
        }
        /* the product is a column's type, vecN of the matrix's rows
         * (do_mul_mat_vec, lower_mat_op_to_vec.cpp:163-176), whatever
         * lanes the IR's terms fill */
        let (u, _, _) = column_of(m, cols[0]).ok_or(shape("a matrix product"))?;
        let (_, width, _) = float_type(m.uniforms[u].gl_type).ok_or(shape("a matrix product"))?;
        /* a grafted local's read: the variable its right-hand side reads
         * ([`grafted_vector`]) */
        let vec_op = super::locals::grafted_vector(m, self.chain, vec)?;
        let reread = self.chain[vec.0 as usize] == Chain::Inner;
        /* a 16-bit vector variable read by the 32-bit product: `f162f` of
         * it, no dereference, which `do_mat_op_to_vec` stores in a
         * `mat_op_to_vec` temporary (:385-412) and reads at each term */
        let widened = reread && self.half_vector(&vec_op);
        /* `(m * n) * v`, which GLSL's opt_algebraic rewrites as `m * (n *
         * v)` (opt_algebraic.cpp:240-252) as the front end does: the inner
         * product is flattened first (the flattening visitor leaves the
         * operand before the expression, ir_expression_flattening.cpp
         * :62-79) and the outer one reads its temporary, a variable */
        let inner = match self.chain.get(vec.0 as usize) {
            Some(&Chain::Root(k)) => Some(self.mat_vec(vec, k)?),
            _ => None,
        };
        if inner.is_none() && !reread {
            self.held_products(root)?;
        }
        /* a 16-bit matrix read by the 32-bit product: `f162f` of it, an
         * expression flattened first (precision.rs `convert_matrix`), ahead
         * of the vector's own `mat_op_to_vec` and after the products in
         * the vector (ir_expression_flattening.cpp:62-79) */
        let (_, rows, mcols) = float_type(m.uniforms[u].gl_type).ok_or(shape("a matrix product"))?;
        /* a structure uniform's member is 32-bit, its columns its chain's
         * (struct_uniforms.rs) */
        let wide = match (self.element_bits(cols[0])?, m.uniforms[u].array_len > 1) {
            (16, true) => Some(self.convert_element(&cols[..n as usize], rows, 32)?),
            (16, false) => {
                let mvar = self.uniform_var(u, rows, mcols, BaseType::Float)?;
                Some(self.convert_matrix(mvar, 32)?)
            }
            _ => None,
        };
        let vec_var = if let Some(t) = inner {
            self.inner_product(t, 32)?
        } else if widened {
            let t = self.temp("mat_op_to_vec", self::width(m, vec), 0)?;
            self.convert_vector(t, vec_op, NirOp::F2f32)?;
            t
        } else if reread {
            VarId::NONE
        } else {
            /* the vector's own values, made in its mat_op_to_vec
             * assignment ([`Chain::DeferVec`]) */
            self.expression_vector(root, vec, 32, &mut lanes[..usize::from(n)])?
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
            let v = if vec_var.is_none() {
                self.load(vec_op)?
            } else {
                let d = self.b.deref_var(vec_var)?;
                let comps = self.b.sh.var(vec_var).ty.vec;
                Val { def: self.load_deref(d, comps)?, swz: [0, 1, 2, 3] }
            };
            if self.b.sh.def(col.def).bits == 16 || self.b.sh.def(v.def).bits == 16 {
                return Err(shape("a 32-bit matrix product of a 16-bit operand (not built)"));
            }
            let lane = v.swz[usize::from(lanes[j] & 3)];
            let x = self.swizzle(AluSrc::swz(v.def, &[lane]), 1)?;
            let t =
                self.b.alu_comps(NirOp::Fmul, width, &[col.def.into(), AluSrc::swz(x, &[0; 4][..width as usize])])?;
            acc = if j == 0 { t } else { self.b.alu_comps(NirOp::Fadd, width, &[acc.into(), t.into()])? };
        }
        self.store_deref(deref, acc, width, (1 << width) - 1)?;
        self.end_statement()?;
        Ok(result)
    }

    /// Whether the variable the read `op` of a product's vector names is a
    /// 16-bit one.
    pub(super) fn half_vector(&self, op: &Op) -> bool {
        let m = self.m;
        match *op {
            Op::LoadLocal { local, index: None, .. } => self.local_bits(local) == 16,
            /* an element at a run-time index is its array's width */
            Op::LoadUniform { dword_off, .. } | Op::LoadUniformIdx { base_dw: dword_off, .. } => {
                uniform_at(m, dword_off).is_some_and(|(u, _)| {
                    matches!(m.uniform_word_of(u), Some(GlslPrecision::Medium | GlslPrecision::Low))
                })
            }
            _ => false,
        }
    }

    /// `t = conv(read)`, `do_mat_op_to_vec`'s `mat_op_to_vec` assignment of
    /// a product's vector that `lower_precision` converts: `conv` is
    /// `F2fmp` of a 32-bit variable or `F2f32` of a 16-bit one.
    fn convert_vector(&mut self, t: VarId, read: Op, conv: NirOp) -> Result<(), PassError> {
        let lhs = self.b.deref_var(t)?;
        let v = self.load(read)?;
        let comps = self.b.sh.var(t).ty.vec;
        let from = if conv == NirOp::F2fmp { 32 } else { 16 };
        if self.b.sh.def(v.def).bits != from
            || v.swz[..usize::from(comps)].iter().enumerate().any(|(k, &c)| usize::from(c) != k)
        {
            return Err(shape("a matrix product of a converted vector read in part (not built)"));
        }
        let c = self.b.alu(conv, &[AluSrc::from(v.def)])?;
        self.store_deref(lhs, c, comps, (1 << comps) - 1)?;
        self.end_statement()
    }

    /// The variable a product of `bits` reads its vector from when that is
    /// another product, whose temporary is `t`: `t`, or, of the other width,
    /// the conversion of it `lower_precision` puts between the two, which
    /// `do_mat_op_to_vec` stores in a `mat_op_to_vec` temporary.
    pub(super) fn inner_product(&mut self, t: VarId, bits: u8) -> Result<VarId, PassError> {
        if self.var_bits(t) == bits {
            return Ok(t);
        }
        let comps = self.b.sh.var(t).ty.vec;
        let (to, conv) = if bits == 16 {
            (self.plain_half_temp("mat_op_to_vec", comps)?, NirOp::F2fmp)
        } else {
            (self.temp("mat_op_to_vec", comps, 0)?, NirOp::F2f32)
        };
        let lhs = self.b.deref_var(to)?;
        let d = self.b.deref_var(t)?;
        let v = self.load_deref(d, comps)?;
        let c = self.b.alu(conv, &[AluSrc::from(v)])?;
        self.store_deref(lhs, c, comps, (1 << comps) - 1)?;
        self.end_statement()?;
        Ok(to)
    }

    /// [`Tx::mat_vec`] of a matrix variable read whole: a matrix local (a
    /// `const` global too), an input, an element of an array of matrices
    /// among the inputs or, in a lowered tree, a uniform, an element of a
    /// uniform array or a structure's member. GLSL's `do_mul_mat_vec`
    /// reads the matrix by `get_column` and the vector by `get_element`
    /// for each term (lower_mat_op_to_vec.cpp:104-122, :156-178).
    ///
    /// In a tree `lower_precision` lowers (a mediump or lowp product) the
    /// operands are 16-bit: a 32-bit matrix is `f2fmp` of it, an
    /// expression of a matrix operand that `do_expression_flattening`
    /// moves into its own `flattening_tmp` first ([`Tx::convert_matrix`]),
    /// as is a 16-bit matrix read by a 32-bit product (`f162f`); a 32-bit
    /// vector variable's read is `f2fmp` of it, no dereference, so
    /// `do_mat_op_to_vec` stores it in a `mat_op_to_vec` temporary
    /// (:385-412) and reads that at each term; a 16-bit vector variable is
    /// read again at each term as it is. The product is stored to its
    /// `flattening_tmp` at the product's width.
    fn var_mat_vec(
        &mut self,
        root: ValueId,
        cols: &[ValueId],
        vec: ValueId,
        mut lanes: [u8; 4],
    ) -> Result<VarId, PassError> {
        let m = self.m;
        let bits = if self.medium(root) { 16 } else { 32 };
        let Some((x, _, mcols)) = product_column(m, cols[0]) else { return Err(shape("a matrix product")) };
        if usize::from(mcols) != cols.len() {
            return Err(shape("a matrix product"));
        }
        let rows = self::width(m, cols[0]);
        /* the vector: the variable read again at each term, a grafted
         * local's read the variable its right-hand side reads
         * ([`grafted_vector`]) */
        /* or a constant, which no dereference reads: stored in its
         * `mat_op_to_vec` temporary */
        let konst = super::int_bool::is_konst(m, vec);
        /* `(m * n) * v`, which GLSL rewrites as `m * (n * v)`: the inner
         * product's temporary ([`Tx::mat_vec`]) */
        let inner = match self.chain[vec.0 as usize] {
            Chain::Root(k) => Some(k),
            _ => None,
        };
        /* any other vector: an expression's ([`Tx::expression_vector`]) */
        let expression = self.chain[vec.0 as usize] != Chain::Inner && !konst && inner.is_none();
        let vec_op = super::locals::grafted_vector(m, self.chain, vec)?;
        let half_vec = !konst && inner.is_none() && self.half_vector(&vec_op);
        /* the matrix's variable; none for an array's element or a
         * structure's member, whose columns are read by their chains */
        let mvar: Option<Place> = match x {
            ColumnOf::Var(x) => Some(self.matrix_place(x)?),
            ColumnOf::Element(_) => None,
            ColumnOf::Uniform(u, _) => {
                let d = m.uniforms[u];
                if d.array_len > 1 || super::struct_uniforms::struct_root(d.name).is_some() {
                    None
                } else {
                    Some(self.uniform_var(u, rows, mcols, BaseType::Float)?.into())
                }
            }
        };
        if expression {
            self.held_products(root)?;
        }
        let mat: Option<Place> = match mvar {
            None if self.element_bits(cols[0])? == bits => None,
            None => Some(self.convert_element(cols, rows, bits)?.into()),
            Some(x) if self.place_bits(x) == bits => Some(x),
            Some(x) => Some(self.convert_matrix(x, bits)?.into()),
        };
        let tmp = if let Some(k) = inner {
            let t = self.mat_vec(vec, k)?;
            self.inner_product(t, bits)?
        } else if expression {
            self.expression_vector(root, vec, bits, &mut lanes[..cols.len()])?
        } else if konst {
            let comps = self::width(m, vec);
            let t = if bits == 16 {
                self.plain_half_temp("mat_op_to_vec", comps)?
            } else {
                self.temp("mat_op_to_vec", comps, 0)?
            };
            self.store(t, comps, Src::id(vec), (1 << comps) - 1, false)?;
            t
        } else if bits == 16 && !half_vec {
            let t = self.plain_half_temp("mat_op_to_vec", self::width(m, vec))?;
            self.convert_vector(t, vec_op, NirOp::F2fmp)?;
            t
        } else if bits == 32 && half_vec {
            let t = self.temp("mat_op_to_vec", self::width(m, vec), 0)?;
            self.convert_vector(t, vec_op, NirOp::F2f32)?;
            t
        } else {
            VarId::NONE
        };
        let result = if bits == 16 {
            self.plain_half_temp("flattening_tmp", rows)?
        } else {
            self.temp("flattening_tmp", rows, 0)?
        };
        let deref = self.lhs(result)?;
        let mut acc = DefId::NONE;
        for (j, &c) in cols.iter().enumerate() {
            let col = match mat {
                None => self.element_column(c)?,
                Some(x) => self.column(x, j as u8)?,
            };
            let v = if tmp.is_none() {
                self.load(vec_op)?
            } else {
                let d = self.b.deref_var(tmp)?;
                let comps = self.b.sh.var(tmp).ty.vec;
                Val { def: self.load_deref(d, comps)?, swz: [0, 1, 2, 3] }
            };
            if self.b.sh.def(col).bits != bits || self.b.sh.def(v.def).bits != bits {
                return Err(shape("a matrix product of operands of two widths (not built)"));
            }
            let x = self.swizzle(AluSrc::swz(v.def, &[v.swz[usize::from(lanes[j] & 3)]]), 1)?;
            let t = self.b.alu_comps(NirOp::Fmul, rows, &[col.into(), AluSrc::swz(x, &[0; 4][..rows as usize])])?;
            acc = if j == 0 { t } else { self.b.alu_comps(NirOp::Fadd, rows, &[acc.into(), t.into()])? };
        }
        self.store_deref(deref, acc, rows, (1 << rows) - 1)?;
        self.end_statement()?;
        Ok(result)
    }
}
