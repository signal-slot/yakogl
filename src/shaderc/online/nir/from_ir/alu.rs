// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The walk over the IR values ([`Tx::instr`]: each value made at its
//! place, or where its [`Chain`] says) and the operations ([`Tx::alu`]):
//! the `nir_op` of glsl_to_nir's case, its operands in glsl_to_nir's
//! order.

use super::super::builtins::clamp::{Form, Keep};
use super::glsl_ir::through;
use super::int_bool;
use super::minmax::Forms;
/* the scope this code had in the one file: the parent's imports and items */
use super::*;

/// How many lanes of its sources an operation of `comps` lanes reads.
fn src_width(a: AluOp, comps: u8) -> u8 {
    match a {
        AluOp::Fdot2 => 2,
        AluOp::Fdot3 => 3,
        AluOp::Fdot4 => 4,
        _ => comps,
    }
}

impl<'a> Tx<'_, '_, '_, 'a> {
    pub(super) fn instr(&mut self, v: ValueId) -> Result<(), PassError> {
        let i = v.0 as usize;
        /* an operand GLSL dropped (minmax.rs) */
        if self.forms.get(i) == Some(Forms::Gone) {
            return Ok(());
        }
        /* a constructor's earlier lanes, made after its arguments'
         * statements ([`ctors`]) */
        if matches!(self.m.def(v), Some(Op::StoreLocal { .. })) {
            for k in 0..i {
                let Chain::CtorLater { last, first } = self.chain[k] else { continue };
                if last != v.0 {
                    continue;
                }
                let Some(&Op::StoreLocal { local, .. }) = self.m.def(ValueId(k as u32)) else { continue };
                self.chain[k] = if first { Chain::CtorFirst(local.0) } else { Chain::No };
                self.instr(ValueId(k as u32))?;
            }
        }
        /* the copy of a folded index, made before its step (folded_index.rs) */
        self.folded_index_copy(v)?;
        /* a call that is an assignment of its own: the matrix products of
         * its arguments ahead of it, then what it is made of */
        if matches!(self.chain[i], Chain::Kept { .. })
            && (self.holder.rows().iter().any(|r| r.1 .0 == v.0)
                || self.chain.iter().any(|c| match *c {
                    Chain::Defer(by) | Chain::DeferVec(by) => by == v.0,
                    Chain::DeferGraft { store, .. } => store == v.0,
                    _ => false,
                }))
        {
            if self.is_call(v) {
                self.arguments_ahead(v)?;
            }
            self.held_products(v)?;
            self.deferred(v)?;
        }
        /* a built-in made at a later statement: the statements of its
         * arguments and its body's first stay here, where the call is */
        if matches!(self.chain[i], Chain::Defer(_) | Chain::DeferVec(_) | Chain::Graft(_)) && self.is_call(v) {
            self.arguments_ahead(v)?;
        }
        if matches!(self.chain[i], Chain::Arg { .. }) && self.ahead.contains(&v.0) {
            return self.retval_statement_at(v.0, self.b.cursor);
        }
        let mark = self.mark(self.b.cursor);
        match self.chain[i] {
            Chain::Graft(_)
            | Chain::GraftStore
            | Chain::CtorConst
            | Chain::Defer(_)
            | Chain::DeferGraft { .. }
            | Chain::DeferVec(_)
            | Chain::Step
            | Chain::Arg { .. }
            | Chain::Index(_)
            | Chain::CtorLater { .. }
            | Chain::CtorTail(_)
            | Chain::Dead
            | Chain::VecMatPart => return Ok(()),
            /* a vector times a matrix (vec_mat.rs) */
            Chain::VecMat => return self.vec_mat(v, v),
            Chain::CtorFirst(l) => {
                self.ctor_constants(l as usize)?;
                if matches!(self.m.def(v), Some(Op::StoreLocal { src, .. }) if int_bool::is_konst(self.m, src.val)) {
                    return Ok(());
                }
            }
            /* inside a later graft's right-hand side: made with it, at
             * that local's read (below) */
            Chain::GraftRead(_) if self.nested.get(i).is_some_and(|r| r != NOT_NESTED) => return Ok(()),
            Chain::GraftRead(s) | Chain::DeadLowerpGraft(s) => {
                if self.m.origin_of(v) == Some(Origin::Element) {
                    return Err(shape("a grafted local read at an index (GLSL's vector_extract of the grafted value)"));
                }
                /* the right-hand side, in its order, then the read is it */
                let mut next = 0;
                for k in 0..i {
                    if self.chain[k] == Chain::Graft(v.0) {
                        self.chain[k] = Chain::No;
                        self.instr(ValueId(k as u32))?;
                    } else if self.nested.get_next(&mut next, k) == Some(v.0) {
                        self.nested
                            .set(self.arena, k, NOT_NESTED)
                            .map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
                        self.instr(ValueId(k as u32))?;
                    } else if self.chain[k] == (Chain::Kept { store: v.0 }) {
                        self.read_temporary(k, self.flat(k))?;
                    }
                }
                let Some(&Op::StoreLocal { local, src, .. }) = self.m.instr(IrInstr(s)) else {
                    return Err(shape("a grafted local"));
                };
                let comps = self.m.locals.get(local.0 as usize).map_or(4, |d| d.ty.comps).clamp(1, 4);
                let w = self.value(src.val, src.swizzle[..comps as usize].iter().map(|&c| c + 1).max().unwrap_or(1))?;
                let swz = src.swizzle.map(|c| w.swz[c as usize & 3]);
                /* the store's and the read's conversions, which the graft
                 * keeps (precision.rs) */
                let rhs = Val { def: w.def, swz };
                if self.chain[i] == Chain::DeadLowerpGraft(s) {
                    return self.dead_lowerp_graft(v, rhs, comps, ValueId(s), mark);
                }
                let read = self.graft_read(v, rhs, comps, ValueId(s))?;
                let val = self.grafted_rhs(src.val, rhs, read, comps)?;
                /* read through a swizzle of a swizzle: the grafted tree,
                 * then the inner `ir_swizzle`'s `mov` of it, which the
                 * reader's own swizzle reads (statements.rs `chains`,
                 * [`Tx::inner_swizzle`]) */
                self.vals[i] = self.inner_swizzle(v, val)?;
                /* a matrix product's `flattening_tmp` is read ahead of the
                 * right-hand side ([`Tx::remake`], [`Tx::held_products`]),
                 * and that read is the first of it: a constant before it
                 * (`0.3 * t`) goes before that read. When nothing is made
                 * here, what follows the walk's place is no part of this
                 * value */
                self.first[i] = match self.chain[src.val.0 as usize] {
                    Chain::Root(_) => self.first[src.val.0 as usize],
                    _ => self.made_since(mark),
                };
                return Ok(());
            }
            /* flattened before its holder's statement, read in it */
            Chain::Root(_) => return Ok(()),
            _ => {}
        }
        let m = self.m;
        let Some(&op) = m.def(v) else {
            return Err(PassError::Mali(MaliError::Defect(super::super::super::Defect::IrIndex)));
        };
        /* an assignment to a whole matrix; a shadowed output's copy at the
         * end of main, not made (locals.rs) */
        if let Some(Origin::Column { .. }) = m.origin_of(v) {
            return self.matrix_store(v);
        }
        /* `++m` or `--m` of a whole matrix (locals.rs) */
        if matches!(op, Op::StoreLocal { .. }) && super::locals::step_at(m, i).is_some() {
            return self.matrix_step(v);
        }
        /* a global's initializer (statements.rs) */
        if let Some(Origin::GlobalInit { .. }) = m.origin_of(v) {
            return self.global_init(v);
        }
        if matches!(op, Op::StoreOutput { .. }) && self.chain[i] == Chain::Inner {
            return Ok(());
        }
        if matches!(op, Op::StoreLocal { .. } | Op::StoreOutput { .. }) {
            self.held_products(v)?;
            /* the right-hand side deferred to this store ([`defer_rhs`]),
             * a matrix product's root read from its flattening_tmp */
            for k in 0..i {
                if self.chain[k] == Chain::Defer(v.0) {
                    self.chain[k] = Chain::No;
                    self.instr(ValueId(k as u32))?;
                } else if let Chain::DeferGraft { graft, store } = self.chain[k] {
                    if store == v.0 {
                        self.chain[k] = Chain::GraftRead(graft.get());
                        self.instr(ValueId(k as u32))?;
                    }
                } else if (matches!(self.chain[k], Chain::Root(_)) && self.holder.get(k).is_some_and(|h| h.0 == v.0))
                    || self.chain[k] == (Chain::Kept { store: v.0 })
                {
                    self.read_temporary(k, self.flat(k))?;
                }
            }
        }
        match op {
            /* at its first use */
            Op::ConstF32(_) | Op::ConstI32(_) | Op::ConstBool(_) => {}
            Op::Alu(a, s) => {
                if self.chain[i] == Chain::Inner || self.absorbed[i] {
                    return Ok(());
                }
                /* a vector's lane written at a run-time index (lanes.rs) */
                if let Some(made) = self.lane_write(v)? {
                    self.vals[i] = Val { def: made, swz: [0, 1, 2, 3] };
                    return Ok(());
                }
                /* a vector's lane read at a run-time index (lanes.rs) */
                if let Some(x) = self.lane_read(v)? {
                    self.vals[i] = x;
                    return Ok(());
                }
                /* a read at a run-time index (aggregates.rs) */
                if m.origin_of(v) == Some(Origin::Index) {
                    /* a column of a lowered `v * m`'s matrix, as below */
                    if self.chain[i] == Chain::DotColumn {
                        return Ok(());
                    }
                    self.vals[i] = self.index_read(v)?;
                    return Ok(());
                }
                let call = self.calls.iter().find(|c| c.r == v.0).copied();
                /* a built-in of one opcode that a later block's call takes
                 * is a statement here (call.rs
                 * `arguments_of_a_later_block`), and so are its operands */
                let ahead = call.is_none() && self.ahead.contains(&v.0);
                let opcode = ahead || call.is_some_and(|c| c.body == builtins::Body::Opcode);
                /* a min or max whose one operand GLSL keeps (minmax.rs) */
                if let Some(Forms::One(Form { keep: Keep::Operand(k), sat: false }) | Forms::Lane { of: k, .. }) =
                    self.forms.get(i)
                {
                    let (x, w) = (s[usize::from(k)], width(m, v));
                    if opcode {
                        self.opcode_operands(&[x])?;
                    }
                    let read = self.src(x, w)?;
                    let read = self.param_src(v, x, w, read)?;
                    /* a constant, a float or a vector of equal lanes: the
                     * IR does not say which, and both are folded to one */
                    let read = if w > 1 && int_bool::is_konst(m, x.val) {
                        AluSrc::from(self.rhs(x.val, read.def, &read.swizzle[..usize::from(w)])?)
                    } else {
                        read
                    };
                    self.vals[i] = Val { def: read.def, swz: read.swizzle[..4].try_into().unwrap_or([0, 1, 2, 3]) };
                    self.first[i] = self.first[x.val.0 as usize];
                    /* its `<name>_retval` is assigned that operand */
                    if matches!(self.chain[i], Chain::Kept { .. }) {
                        let whole = (0..w).all(|l| read.swizzle[usize::from(l)] == l);
                        let whole = whole && self.b.sh.def(read.def).comps == w;
                        let made = if whole { read.def } else { self.swizzle(read, w)? };
                        let made = self.kept_retval(v, made)?;
                        self.vals[i] = Val { def: made, swz: [0, 1, 2, 3] };
                    }
                    return Ok(());
                }
                if opcode {
                    self.opcode_operands(&s[..a.arity()])?;
                } else if let Some(c) = call {
                    let made = self.call(c)?;
                    /* a built-in inside a condition's expression (cf.rs) */
                    let made = self.cond_retval(v, made)?;
                    let made = self.kept_retval(v, made)?;
                    self.vals[i] = Val { def: made, swz: [0, 1, 2, 3] };
                    return Ok(());
                }
                let made = self.alu(v, a, s)?;
                let made = self.cond_retval(v, made)?;
                let made = self.kept_retval(v, made)?;
                self.vals[i] = Val { def: made, swz: [0, 1, 2, 3] };
            }
            Op::LoadUniform { .. }
            | Op::LoadUniformIdx { .. }
            | Op::LoadInput { .. }
            | Op::LoadLocal { index: None, .. } => {
                if self.chain[i] == Chain::Inner {
                    return Ok(());
                }
                /* GLSL reads a variable at each dereference, and so does
                 * glsl_to_nir; the front end reads it once for several users
                 * inside a built-in's expansion (`length(v)` is `sqrt(dot(v,
                 * v))` of one read; refused by name before, [`origins`])
                 * and in `v * m` (one read for each column's dot product,
                 * lower.rs `vec_times_mat`) */
                if self.chain[i] == Chain::DeadLowerp {
                    return self.dead_lowerp(op, mark);
                }
                /* a column of a lowered `v * m`'s 32-bit matrix: its
                 * flattening's, made at the first dot product */
                if self.chain[i] == Chain::DotColumn {
                    return Ok(());
                }
                /* in `v * m`, lower_mat_op_to_vec's `dot(v, m[i])` reads
                 * `v` at each column: made at each dot product
                 * ([`Tx::dot_read`]) */
                if self.uses[i] > 1 && self.chain[i] == Chain::No && dot_vector(m, v, self.uses[i]) {
                    self.chain[i] = Chain::DotRead { now: false };
                    /* a lowered product's 32-bit matrix: flattened at the
                     * first dot product ([`Chain::DotColumn`]) */
                    let (dots, n) = dot_users(m, v);
                    let cols = dots.map(|d| match m.def(d) {
                        Some(&Op::Alu(_, s)) => s[1].val,
                        _ => d,
                    });
                    let cols = &cols[..n];
                    if dots[..n].iter().any(|&d| grafted_product(m, self.chain, self.calls, d).is_some()) {
                        return Err(shape(
                            "a v * m whose value is a grafted local's (GLSL lowers the product where the graft puts \
                             it; not built)",
                        ));
                    }
                    if self.medium(dots[0])
                        && cols.iter().all(|c| self.vals[c.0 as usize].def.is_none())
                        && self.dot_matrix(cols)?.is_some()
                    {
                        for c in cols {
                            self.chain[c.0 as usize] = Chain::DotColumn;
                        }
                    }
                    return Ok(());
                }
                if self.uses[i] > 1 && self.chain[i] != (Chain::DotRead { now: true }) {
                    return Err(shape("a variable read once for several users (v * m, or a built-in's expansion)"));
                }
                /* `x++`'s value: its copy here, read where it is read
                 * (statements.rs) */
                if self.chain[i] == Chain::PostCopy {
                    return self.post_copy(v);
                }
                /* a column of a constructor's matrix argument: its
                 * `matrix_tmp`'s (matrix_arg.rs) */
                if self.matrix_arg(v)? {
                    return Ok(());
                }
                /* an assignment's value: its temporary (statements.rs) */
                let mut val = if m.origin_of(v) == Some(Origin::AssignValue) {
                    self.assign_value_read(v)?
                } else {
                    self.load(op)?
                };
                /* a 16-bit variable read at 32 bits inside a condition:
                 * its `lowerp` statement (precision.rs) */
                let lowerp = self.lowerp_read(v, val, mark)?;
                if let Some(x) = lowerp {
                    val = x;
                }
                /* `v[k]` is still a dereference when lower_precision
                 * runs (lower_vector_derefs makes it a vector_extract
                 * after it), so its conversion is of the lane, made
                 * after the extract below */
                let element = m.origin_of(v) == Some(Origin::Element);
                if !element {
                    val.def = self.narrow_read(v, val.def)?;
                }
                /* a mediump read alone in a constructor (statements.rs) */
                if super::statements::lone_ctor_read(m, v) {
                    val.def = self.b.alu(NirOp::F2fmp, &[AluSrc::from(val.def)])?;
                }
                /* a swizzle of a swizzle: the inner one (statements.rs) */
                let val = self.inner_swizzle(v, val)?;
                self.vals[i] = val;
                /* `v[k]`, GLSL's vector_extract (locals.rs) */
                if element {
                    let mut x = self.vector_extract(v, self.vals[i])?;
                    x.def = self.narrow_read(v, x.def)?;
                    self.vals[i] = x;
                }
                self.first[i] = match self.lowerps.as_slice().last() {
                    Some(l) if lowerp.is_some() => l.read,
                    _ => self.read_start(v, mark),
                };
                /* `_post_incdec_tmp = m` of `m++`, a statement of its own
                 * (locals.rs `post_step_value`) */
                if self.chain[i] == Chain::PostStep {
                    self.end_statement()?;
                }
            }
            /* the initializer of a local nothing reads (statements.rs) */
            Op::StoreLocal { .. } if self.chain[i] == Chain::InitTmp => self.unread_init(v)?,
            Op::StoreLocal { .. } if self.chain[i] == Chain::AssignTmp => self.assign_tmp(v)?,
            /* a slot of an array (aggregates.rs) */
            Op::StoreLocal { .. } if self.slot_store(v)? => {}
            Op::StoreLocal { local, index: None, src, write_mask } => {
                let var = self.local_var(local.0 as usize)?;
                let comps = self.b.sh.var(var).ty.vec;
                /* a masked store to a variable of the source is a store
                 * through a swizzled left-hand side; a compiler
                 * temporary's is a constructor's lane */
                let swizzled = !m.locals[local.0 as usize].name.is_empty();
                self.store_of(Some(v), var, comps, src, write_mask & ((1 << comps) - 1), swizzled)?;
            }
            Op::Tex { .. } | Op::TexSize { .. } => {
                let made = self.look_up(v)?;
                let made = self.cond_retval(v, made)?;
                let made = self.kept_retval(v, made)?;
                self.vals[i] = Val { def: made, swz: [0, 1, 2, 3] };
            }
            Op::StoreOutput { slot, src } if vars::frag_data_index(m, i).is_some() => {
                let index = vars::frag_data_index(m, i).ok_or(shape("a gl_FragData store without its index"))?;
                self.frag_data_store(index, slot, src)?;
            }
            Op::StoreOutput { slot, src } => {
                let var = self.output_var(slot)?;
                let ty = self.b.sh.var(var).ty;
                if ty.array != 0 {
                    self.frag_data_first(var, src)?;
                } else {
                    self.store(var, ty.vec, src, (1 << ty.vec) - 1, false)?;
                }
            }
            /* cf.rs */
            Op::Discard => self.discard()?,
            _ => return Err(shape("an operation outside the step-1 class")),
        }
        Ok(())
    }

    fn alu(&mut self, v: ValueId, a: AluOp, s: [Src; 3]) -> Result<DefId, PassError> {
        let m = self.m;
        /* a `?:`, `&&` or `||` GLSL makes an if of: its temporary (cf.rs) */
        if let Some(d) = self.select_read(v)? {
            return Ok(d);
        }
        /* the operation GLSL had (the origin table): `a - b` and `a / b`
         * read `b` itself, not the front end's `fneg` or `frcp` of it */
        let mut s = s;
        let lost = match (m.origin_of(v), a) {
            (Some(Origin::Sub), AluOp::Fadd) => {
                s[1] = through(m, s[1]);
                Some(NirOp::Fsub)
            }
            (Some(Origin::Div { literal: None }), AluOp::Fmul) => {
                s[1] = through(m, s[1]);
                Some(NirOp::Fdiv)
            }
            (Some(Origin::Div { literal: Some(k) }), AluOp::Fmul) => {
                let d = *m.origin_args.get(k as usize).ok_or(shape("a division whose literal is not kept"))?;
                s[1] = Src { val: d.val, swizzle: s[1].swizzle.map(|c| d.swizzle[c as usize & 3]) };
                Some(NirOp::Fdiv)
            }
            /* `x + 1`, `x - 1` of a scalar one (statements.rs) */
            (Some(Origin::IncDec), _) => Some(self.inc_dec(v, &mut s)?),
            (Some(Origin::MatVec), _) => {
                return Err(shape(
                    "a matrix product the translation does not build (its matrix is no uniform's, or a column or \
                     the vector has another reader)",
                ))
            }
            _ => None,
        };
        /* a min or max GLSL drops an operand of, or makes a saturate of
         * (minmax.rs): `fsat` of the operand left, or of the operation */
        let form = match self.forms.get(v.0 as usize) {
            Some(Forms::One(f)) => f,
            _ => Form::MADE,
        };
        let one = match form.keep {
            Keep::Operand(k) => {
                s = [s[usize::from(k)]; 3];
                true
            }
            Keep::Swapped => {
                s.swap(0, 1);
                false
            }
            Keep::Both => false,
        };
        /* a conversion, any or all (int_bool.rs) */
        if let Some(d) = self.int_bool_whole(v, a, s)? {
            return Ok(d);
        }
        let comps = width(m, v);
        let mut width = src_width(a, comps);
        let (op, ctrl) = match (lost, a) {
            (_, AluOp::Fmin | AluOp::Fmax) if one => (NirOp::Fsat, fp::PRESERVE_NAN | fp::PRESERVE_INF),
            /* fast math, as fadd and fmul (glsl_to_nir.cpp:2382, :2423) */
            (Some(op), _) => (op, 0),
            (_, AluOp::Fadd) => (NirOp::Fadd, 0),
            (_, AluOp::Fmul) => (NirOp::Fmul, 0),
            (_, AluOp::Ffma) => return Err(shape("an ffma other than a matrix product (ES 1.00 has no fma())")),
            (_, AluOp::Fmin) => (NirOp::Fmin, fp::PRESERVE_NAN | fp::PRESERVE_INF),
            (_, AluOp::Fmax) => (NirOp::Fmax, fp::PRESERVE_NAN | fp::PRESERVE_INF),
            (_, AluOp::Fneg) => (NirOp::Fneg, fp::PRESERVE_INF),
            (_, AluOp::Fabs) => (NirOp::Fabs, fp::PRESERVE_INF),
            (_, AluOp::Fsign) => (NirOp::Fsign, 0),
            (_, AluOp::Frcp) => (NirOp::Frcp, 0),
            (_, AluOp::Frsq) => (NirOp::Frsq, 0),
            (_, AluOp::Fsqrt) => (NirOp::Fsqrt, 0),
            (_, AluOp::Fexp2) => (NirOp::Fexp2, 0),
            (_, AluOp::Flog2) => (NirOp::Flog2, 0),
            (_, AluOp::Fsin) => (NirOp::Fsin, 0),
            (_, AluOp::Fcos) => (NirOp::Fcos, 0),
            (_, AluOp::Ffloor) => (NirOp::Ffloor, 0),
            (_, AluOp::Fceil) => (NirOp::Fceil, 0),
            (_, AluOp::Ffract) => (NirOp::Ffract, 0),
            (_, AluOp::Ftrunc) => return Err(shape("an ftrunc (a front-end expansion; ES 1.00 has no trunc)")),
            (_, AluOp::Fdot2) => (NirOp::Fdot2, 0),
            (_, AluOp::Fdot3) => (NirOp::Fdot3, 0),
            (_, AluOp::Fdot4) => (NirOp::Fdot4, 0),
            /* the int and bool operations (int_bool.rs) */
            _ => {
                let (op, ctrl, w) = self.int_bool_op(v, a, &mut s, comps)?;
                width = w;
                (op, ctrl)
            }
        };
        /* GLSL's operands of a compare can be the source's in the other
         * order (`a > b` is `less(b, a)`, int_bool.rs) */
        let swapped = matches!(a, AluOp::Flt | AluOp::Fle | AluOp::Ilt | AluOp::Ile | AluOp::Ult | AluOp::Ule);
        let mut srcs = [AluSrc::from(DefId::NONE); 3];
        /* the nir_op's sources: a reduction of a compare reads its two
         * operands (int_bool.rs) */
        let n = if one { 1 } else { usize::from(op.info().num_inputs) };
        let mark = self.mark(self.b.cursor);
        let mut first = InstrId::NONE;
        /* a built-in's operation reads its parameters (precision.rs
         * `param_src`); a constant argument is no constant of a tree */
        let call = matches!(m.origin_of(v), Some(Origin::Builtin { .. }));
        self.half = self.medium(v) && !call;
        for k in 0..n {
            let is_const = int_bool::is_konst(m, s[k].val);
            /* glsl_to_nir visits the operands in order, each a whole
             * subtree: a constant's read, or the read of `x++`'s copy
             * (statements.rs), comes before the instructions of the
             * operands after it, which the IR made already */
            /* `v * m`'s vector ([`Tx::dot_read`]): read again before each
             * column at 32 bits; a lowered one is lower_mat_op_to_vec's
             * `mat_op_to_vec` temporary of `f2fmp(v)`, assigned once after
             * the matrix operand's flattening (lower_mat_op_to_vec.cpp
             * :385-412), read where the first dot product is */
            let dot = matches!(self.chain[s[k].val.0 as usize], Chain::DotRead { .. });
            let dot_once = dot && self.half;
            let dot = dot && (!dot_once || self.vals[s[k].val.0 as usize].def.is_none());
            let early = is_const || self.chain[s[k].val.0 as usize] == Chain::PostCopy || (dot && !dot_once);
            let later = (k + 1..n)
                .filter(|&j| self.uses.get(s[j].val.0 as usize) == Some(&1))
                .map(|j| self.first[s[j].val.0 as usize])
                .find(|f| !f.is_none());
            let made = match later {
                Some(at) if early => {
                    let before = self.b.sh.instr_prev(at);
                    srcs[k] = self
                        .at(Cursor::BeforeInstr(at), |t| {
                            if dot {
                                t.dot_read(s[k].val)?;
                            }
                            t.src(s[k], width)
                        })?
                        .0;
                    self.made_since(before)
                }
                _ => {
                    if !is_const && swapped {
                        self.reorder(s, k)?;
                    } else if !is_const {
                        self.reread(s, k)?;
                    }
                    let before = self.mark(self.b.cursor);
                    if dot && self.chain[s[1].val.0 as usize] == Chain::DotColumn {
                        let (dots, n) = dot_users(m, s[0].val);
                        let cols = dots.map(|d| match m.def(d) {
                            Some(&Op::Alu(_, s)) => s[1].val,
                            _ => d,
                        });
                        let var = self.dot_matrix(&cols[..n])?.ok_or(shape("a lowered v * m's matrix"))?;
                        self.dot_flatten(var, &cols[..n])?;
                    }
                    if dot {
                        self.dot_read(s[k].val)?;
                    }
                    srcs[k] = self.src(s[k], width)?;
                    if early {
                        self.made_since(before)
                    } else if self.uses.get(s[k].val.0 as usize) == Some(&1) {
                        self.first[s[k].val.0 as usize]
                    } else {
                        InstrId::NONE
                    }
                }
            };
            /* a lowered tree's root read by a 32-bit operation
             * (precision.rs) */
            srcs[k] =
                if call { self.param_src(v, s[k], width, srcs[k])? } else { self.widen_src(v, s[k].val, srcs[k])? };
            let made = self.lowerp_moved(made);
            if first.is_none() {
                first = made;
            }
        }
        self.half = false;
        self.b.fp_math_ctrl = ctrl;
        let out = self.b.alu_comps(op, if op.info().output_size == 0 { comps } else { 0 }, &srcs[..n]);
        self.b.fp_math_ctrl = fp::FAST_MATH;
        let mut out = out?;
        if form.sat && !one {
            self.b.fp_math_ctrl = fp::PRESERVE_NAN | fp::PRESERVE_INF;
            let sat = self.b.alu(NirOp::Fsat, &[AluSrc::from(out)]);
            self.b.fp_math_ctrl = fp::FAST_MATH;
            out = sat?;
        }
        self.first[v.0 as usize] = if first.is_none() { self.made_since(mark) } else { first };
        Ok(out)
    }

    /// The read `v` of the vector of `v * m` ([`Chain::DotRead`]) made
    /// again where a dot product reads it: lower_mat_op_to_vec.cpp
    /// (do_mul_vec_mat) keeps the vector's dereference and assigns
    /// `dot(v, m[i])` to each column, so glsl_to_nir loads the variable
    /// once for each.
    fn dot_read(&mut self, v: ValueId) -> Result<(), PassError> {
        let i = v.0 as usize;
        self.chain[i] = Chain::DotRead { now: true };
        self.vals[i] = Val::NONE;
        self.first[i] = InstrId::NONE;
        let r = self.instr(v);
        self.chain[i] = Chain::DotRead { now: false };
        r
    }

    /// glsl_to_nir reads a variable where it visits the operand that reads
    /// it, after the operands before it. GLSL's `reassociate_constant`
    /// (opt_algebraic.cpp:148-166, in `glsl::passes_nir`) can move a
    /// variable's read behind an operand the IR makes after it
    /// (`(u * 1.0) * v * 8.0` is `((8.0 * 1.0) * v) * u`): operand `k`, a
    /// variable's read of one reader made ahead of an earlier operand's
    /// first instruction, has its instructions moved to the builder's
    /// place.
    fn reread(&mut self, s: [Src; 3], k: usize) -> Result<(), PassError> {
        let i = s[k].val.0 as usize;
        let load = matches!(
            self.m.def(s[k].val),
            Some(Op::LoadUniform { .. } | Op::LoadInput { .. } | Op::LoadLocal { index: None, .. })
        );
        if !load || self.uses[i] != 1 || self.chain[i] != Chain::No || self.first[i].is_none() {
            return Ok(());
        }
        let last = self.b.sh.def_instr(self.vals[i].def);
        let behind = (0..k).any(|j| {
            let y = s[j].val.0 as usize;
            self.uses.get(y) == Some(&1) && !self.first[y].is_none() && self.follows(self.first[y], last)
        });
        if !behind {
            return Ok(());
        }
        self.b.cursor = self.move_instrs(self.first[i], last, self.b.cursor)?;
        Ok(())
    }

    /// The instructions `first` to `last` of one block moved to `at`: the
    /// place after them. A `last` that does not follow `first` is refused,
    /// and so is a place inside the range: the walk would meet the
    /// instructions it has moved again, and not end.
    pub(super) fn move_instrs(&mut self, first: InstrId, last: InstrId, mut at: Cursor) -> Result<Cursor, PassError> {
        let mut x = first;
        while x != last {
            let next = self.b.sh.instr_next(x);
            if next.is_none() || at == Cursor::AfterInstr(x) {
                return Err(shape("a statement's instructions out of their order"));
            }
            x = next;
        }
        let mut x = first;
        loop {
            let next = self.b.sh.instr_next(x);
            self.b.sh.instr_move(at, x)?;
            at = Cursor::AfterInstr(x);
            if x == last || next.is_none() {
                return Ok(at);
            }
            x = next;
        }
    }

    /// The instruction `a` comes after `b` in the block.
    pub(super) fn follows(&self, a: InstrId, b: InstrId) -> bool {
        let mut x = self.b.sh.instr_next(b);
        while !x.is_none() {
            if x == a {
                return true;
            }
            x = self.b.sh.instr_next(x);
        }
        false
    }
}

/// The variable's read `v`, of `uses` readers, is the vector of `v * m`
/// alone: every reader a front-end dot product (lower.rs `vec_times_mat`)
/// that reads it as its first operand only.
pub(super) fn dot_vector(m: &Module<'_>, v: ValueId, uses: u16) -> bool {
    let mut n = 0u16;
    for (k, op) in m.instrs.iter().enumerate() {
        let &Op::Alu(a, s) = op else { continue };
        let k = ValueId(k as u32);
        if !matches!(a, AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4) || s[0].val != v {
            continue;
        }
        if s[1].val == v || !matches!(m.origin_of(k), None | Some(Origin::Plain)) {
            return false;
        }
        n += 1;
    }
    n == uses
}

/// The dot products that read the vector `v` of `v * m` ([`dot_vector`]),
/// in order, and how many.
pub(super) fn dot_users(m: &Module<'_>, v: ValueId) -> ([ValueId; 4], usize) {
    let mut out = [v; 4];
    let mut n = 0;
    for (k, op) in m.instrs.iter().enumerate() {
        if let &Op::Alu(AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4, s) = op {
            if s[0].val == v && n < 4 {
                out[n] = ValueId(k as u32);
                n += 1;
            }
        }
    }
    (out, n)
}

/// The dot product `d` of `v * m` is stored to the lane temporary that a
/// grafted local's right-hand side reads ([`Chain::Graft`]): that read. GLSL
/// grafts the whole `v * m` into the local's reader and lower_mat_op_to_vec
/// lowers it there, after that statement's earlier assignments
/// ([`super::vec_mat::grafted`]). Not so a
/// local that a built-in's `lowerp` takes (lowerp_args.rs): that assignment
/// is ahead of the built-in's statement and holds nothing else, so the
/// product stands ahead of it where it is.
pub(super) fn grafted_product(m: &Module<'_>, chain: &[Chain], calls: &[super::Call], d: ValueId) -> Option<usize> {
    let t = m.instrs.iter().find_map(|op| match *op {
        Op::StoreLocal { local, index: None, src, .. } if src.val == d => Some(local),
        _ => None,
    })?;
    let lowerp = |mut read: u32| loop {
        let taken = |c: &super::Call| {
            let args = m.origin_args_of(c.args).iter().enumerate();
            args.into_iter().any(|(k, a)| a.val.0 == read && super::lowerp_args::takes_lowerp(m, c, k))
        };
        if calls.iter().any(taken) {
            break true;
        }
        match chain.get(read as usize) {
            Some(&Chain::Graft(next)) if next > read => read = next,
            _ => break false,
        }
    };
    (0..m.instrs.len()).find(|&k| {
        matches!(m.instrs[k], Op::LoadLocal { local, index: None, .. } if local == t)
            && match chain.get(k) {
                Some(&Chain::Graft(read)) => !lowerp(read),
                Some(Chain::GraftRead(_)) => true,
                _ => false,
            }
    })
}
