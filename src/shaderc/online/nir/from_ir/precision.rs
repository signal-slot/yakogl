// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The 16-bit values of mediump and lowp (M3b, item C of the plan in
//! #11251): what Mesa 26.2.1's `lower_precision` (src/compiler/glsl/
//! lower_precision.cpp) leaves in GLSL IR, as glsl_to_nir makes it.
//!
//! `lower_precision` runs right after `ast_to_hir`, before any GLSL
//! optimisation (glsl_parser_extras.cpp:2487-2491), with panfrost's caps
//! (pan_screen.c:585-591, arch 10): `fp16`, `glsl_16bit_consts`,
//! `fp16_derivatives`, `fp16_const_buffers` and `glsl_16bit_load_dst` on,
//! `int16` off. Its first half, `find_lowerable_rvalues` (:197-610), is
//! the front end's precision table: a value is [`Prec::Medium`] when it is
//! inside a tree computed at 16 bits (precision.rs `Precs::instr`). Its
//! second half rewrites each such tree (`lower_precision_visitor`,
//! :724-820, from `find_precision_visitor::handle_rvalue`, :822-857):
//!
//! - every operation of the tree is retyped to 16 bits (:739-741), and so
//!   is a swizzle in it; glsl_to_nir builds each at the width of its
//!   sources (nir_builder.c:69-133);
//! - a constant of the tree becomes its fp16 value (`_mesa_float_to_half`,
//!   :743-747), which glsl_to_nir makes a `const_temp` of `float16_t`
//!   (glsl_to_nir.cpp:2833-2847);
//! - a read of a variable in the tree is wrapped in `f2fmp`
//!   (`convert_precision`, :683-720, at :729-731): glsl_to_nir's
//!   `ir_unop_f2fmp` case (glsl_to_nir.cpp:2245-2248), right after the
//!   `load_deref`, before a swizzle of it;
//! - the root (the topmost value of the tree, with the swizzle the reader
//!   reads it through) is wrapped in `f162f` (:853-856), glsl_to_nir's
//!   `f2f32` (`nir_type_convert`, glsl_to_nir.cpp:2236-2242), unless it is
//!   a bool.
//!
//! In the IR a tree is the values of one class read by one another; the
//! root is a Medium value read by a value that is not (a 32-bit operation
//! or a store). So each conversion is made where its reader reads it: a
//! read of a variable converts at the read ([`Tx::narrow_read`]), a root
//! converts in the reader's source ([`Tx::widen_src`]) or in the store
//! ([`Tx::convert_rhs`]).
//!
//! A built-in call whose result is Medium is lowered (`handle_call`,
//! :419-541, and `find_precision_visitor::visit_enter(ir_call)`,
//! :859-893): its body works on 16-bit parameters, each argument
//! converted to them ([`Tx::param_src`]).
//!
//! The variables (`lower_variables_visitor`, :958-1352): a mediump or
//! lowp local, and a compiler temporary of a lowered tree, is an
//! `f16vecN` of its word ([`Tx::half_local`]); a store to it converts a
//! 32-bit value, a read of it in a tree is read as it is, a read of it
//! whole by a 32-bit reader is `f2f32` of it ([`Tx::narrow_read`]), and a
//! local GLSL grafts keeps both conversions ([`Tx::graft_read`]). A
//! mediump or lowp uniform is stored at 16 bits too (`fp16_const_buffers`,
//! [`Tx::half_uniform`]) and read as a 16-bit local is.
//!
//! A look-up of a mediump or lowp sampler is 16-bit (lower_precision.cpp
//! :384-394, tex.rs): `float16` its `dest_type`; each argument a tree of
//! its own read at 32 bits, a projective `P` through the lowered body's
//! mediump parameter ([`Tx::proj_lanes`]).

use super::*;
use crate::shaderc::online::ir::{
    GlslPrecision, LocalId, ScalarType, BUILTIN_LOCAL, MATRIX_ARG, MATRIX_OPERAND, MATRIX_SCALAR,
};

/// `m` with Mesa's own classes as its precision table
/// (`Module::mesa_prec`): the old Mali walk's table records a lowered
/// `pow`, `asin` or `acos` at 32 bits (one NIR op it builds so), where
/// Mesa's GLSL IR has a lowered built-in call (lower_precision.cpp
/// :527-541). A module without the record is refused.
pub fn mesa_classes<'a>(m: &Module<'a>) -> Result<Module<'a>, PassError> {
    /* recorded with the origin table: a module without either is the
     * product's front end's, or one a pass rebuilt (call.rs `origins`) */
    if m.origin.len() != m.instrs.len() {
        return Err(shape("no origin table (the front end did not record it, or a pass rebuilt the module)"));
    }
    if m.mesa_prec.len() != m.instrs.len() {
        return Err(shape("no record of Mesa's precision classes (the front end did not record it)"));
    }
    Ok(Module { prec: m.mesa_prec, ..*m })
}

/// A `lowerp` statement ([`Tx::hoist`]) whose temporary is read.
#[derive(Clone, Copy)]
pub(super) struct Lowerp {
    /// The first instruction of the value moved into it.
    value: InstrId,
    /// The statement's first instruction.
    start: InstrId,
    /// Its store.
    store: InstrId,
    /// The first instruction of the temporary's read.
    pub(super) read: InstrId,
}

impl Lowerp {
    /// The statement or its read names the instruction `i`.
    pub(super) fn holds(&self, i: InstrId) -> bool {
        [self.value, self.start, self.store, self.read].contains(&i)
    }
}

/// The bit size of the def `d`.
fn bits(t: &Tx<'_, '_, '_, '_>, d: DefId) -> u8 {
    t.b.sh.def(d).bits
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The value `v` is computed at 16 bits: inside a tree
    /// `lower_precision` lowers (the precision table, `Module::prec`).
    pub(super) fn medium(&self, v: ValueId) -> bool {
        self.m.prec_of(v) == Prec::Medium
    }

    /// Whether `v`, a whole right-hand side, is in `lowerable_rvalues`
    /// (`find_lowerable_rvalues_visitor::pop_stack_entry`,
    /// lower_precision.cpp:225-280): a lowered tree, or a read of a
    /// mediump or lowp variable (`visit(ir_dereference_variable)`,
    /// :345-355), which the table records High when it is a 16-bit
    /// local's bare read (`handle_rvalue` leaves it, :835-843). This is
    /// whether a 32-bit right-hand side goes through a 16-bit temporary
    /// ([`Tx::init_tmp`]); a temporary's declared word also takes a read
    /// of a variable stored at 16 bits already (statements.rs
    /// `assignment_tmp`).
    pub(super) fn lowerable_rvalue(&self, v: ValueId) -> bool {
        let m = self.m;
        let low = |w: GlslPrecision| matches!(w, GlslPrecision::Medium | GlslPrecision::Low);
        match m.def(v) {
            Some(&Op::LoadLocal { local, index: None, .. }) if self.local_bits(local) == 16 => true,
            /* an input declared mediump or lowp, at 32 bits (an input is
             * never 16-bit storage, :1022-1060) */
            Some(&Op::LoadInput { slot, .. }) if m.inputs.iter().any(|d| d.slot() == slot && low(d.precision)) => true,
            /* gl_FragCoord, gl_PointCoord: mediump system values (sysvals.rs) */
            Some(&Op::LoadInput { slot, .. }) if self.is_mediump_sysval(slot) => true,
            _ => self.medium(v),
        }
    }

    /// The right-hand side `rhs` (of the IR value `src`) of the store
    /// `store`, on its way through an initializer's `assignment_tmp`:
    /// ast_to_hir assigns a declaration's initializer through one
    /// (`process_initializer` calls `do_assignment` with `needs_rvalue`,
    /// ast_to_hir.cpp:1081-1096), find_lowerable_rvalues makes it mediump
    /// when the right-hand side is lowerable (lower_precision.cpp:585-608)
    /// and lower_variables_visitor stores it at 16 bits (:1018-1060), so a
    /// 32-bit right-hand side is `f2fmp` into it (:1160-1191) before the
    /// variable's own conversion ([`Tx::convert_rhs`]): `highp vec4 c =
    /// v;` of a mediump input is `f2f32(f2fmp(v))`. Any other store (no
    /// temporary), or a right-hand side at 16 bits already: `rhs`.
    pub(super) fn init_tmp(&mut self, store: Option<ValueId>, src: ValueId, rhs: DefId) -> Result<DefId, PassError> {
        let init = store.is_some_and(|st| matches!(self.m.origin_of(st), Some(Origin::Init { .. })));
        if init && bits(self, rhs) == 32 && self.lowerable_rvalue(src) {
            return Ok(self.b.alu(NirOp::F2fmp, &[AluSrc::from(rhs)])?);
        }
        Ok(rhs)
    }

    /// The fp16 value of each of `bits` (32-bit floats), as
    /// `lower_precision_visitor::handle_rvalue` retypes a constant of a
    /// lowered tree (lower_precision.cpp:743-747, `_mesa_float_to_half`).
    pub(super) fn half_constant(values: &mut [u64]) {
        for x in values.iter_mut() {
            *x = u64::from(super::super::fold_helpers::float_to_half(f32::from_bits(*x as u32)));
        }
    }

    /// The bit size a `load_deref` of `deref` has: its variable's type's
    /// (glsl_to_nir.cpp:1859-1866, `glsl_get_bit_size`).
    pub(super) fn deref_bits(&self, deref: DefId) -> u8 {
        match self.b.sh.instr(self.b.sh.def_instr(deref)).kind {
            Kind::Deref(d) if d.ty.base == BaseType::Float16 => 16,
            /* a bool is 1 bit (int_bool.rs) */
            Kind::Deref(d) => super::int_bool::bits_of(d.ty.base),
            _ => 32,
        }
    }

    /// A read of a variable: in a lowered tree, `f2fmp` of the
    /// `load_deref` (lower_precision.cpp:729-731), before any swizzle the
    /// tree reads it through, unless the variable is 16-bit (the
    /// conversion removed, :1203-1221). A read outside a tree of a 16-bit
    /// variable by a 32-bit reader is a 32-bit temporary `lowerp` of
    /// `f162f` of it (:1225-1252), which GLSL's tree grafting moves to the
    /// read: `f2f32` of the whole load, before the reader's swizzle. `v`
    /// is the read, `def` its `load_deref`. The vector of a lane chosen at
    /// run time stays as it is: `v[i]` is one dereference here, and the
    /// lane is what is converted ([`Tx::lane_read`]).
    pub(super) fn narrow_read(&mut self, v: ValueId, def: DefId) -> Result<DefId, PassError> {
        if super::lanes::lane_vector(self.m, v) {
            return Ok(def);
        }
        self.narrow_deref(v, def)
    }

    /// [`Tx::narrow_read`] of the dereference `def`, which is the read `v`
    /// or a lane of it.
    pub(super) fn narrow_deref(&mut self, v: ValueId, def: DefId) -> Result<DefId, PassError> {
        match (self.medium(v) || self.swizzled_rhs_read(v), bits(self, def)) {
            (true, 32) => Ok(self.b.alu(NirOp::F2fmp, &[AluSrc::from(def)])?),
            (false, 16) if self.read_bits(v)? == 32 => Ok(self.b.alu(NirOp::F2f32, &[AluSrc::from(def)])?),
            _ => Ok(def),
        }
    }

    /// Whether `v` is a read of an input declared mediump or lowp that an
    /// assignment stores through a swizzle (`mediump vec3 c = vec3(v)`,
    /// the `ir_swizzle` of a one-argument constructor): the swizzle is the
    /// right-hand side in lowerable_rvalues (lower_precision.cpp:225-280),
    /// no bare dereference (:835-843), so lower_precision_visitor converts
    /// the dereference under it (`f2fmp`, :723-735). The front end records
    /// such a read highp, as a bare one.
    fn swizzled_rhs_read(&self, v: ValueId) -> bool {
        let m = self.m;
        if !matches!(m.def(v), Some(Op::LoadInput { .. })) || !self.lowerable_rvalue(v) {
            return false;
        }
        let comps = width(m, v);
        let mut readers = m.instrs.iter().filter(|op| {
            let mut r = false;
            op.for_each_src(|s| r |= s.val == v);
            r
        });
        let (Some(op), None) = (readers.next(), readers.next()) else { return false };
        let (src, mask, n) = match *op {
            Op::StoreLocal { local, src, write_mask, .. } => {
                (src, write_mask, m.locals.get(local.0 as usize).map_or(4, |d| d.ty.comps))
            }
            Op::StoreOutput { slot, src } => {
                let n = m.outputs.iter().find(|d| d.slot() == slot).map_or(4, |d| d.components.clamp(1, 4));
                (src, 0xf, n)
            }
            _ => return false,
        };
        /* read whole, lane for lane, from whichever lane on it is stored
         * (`vec4(k, v)` stores `v` to `yzw`): a bare dereference */
        !(0..n).filter(|&c| mask >> c & 1 != 0).map(|c| src.swizzle[usize::from(c) & 3]).eq(0..comps)
    }

    /// The width every reader of `v` reads it at: a 16-bit operation (a
    /// lowered call's, which reads a 16-bit variable as it is,
    /// [`Tx::param_src`]) 16, any other operation 32, a store its
    /// variable's, or 16 when it converts above its left-hand side's
    /// swizzles (statements.rs `narrow_swizzled_store`). Readers of both
    /// widths are refused.
    fn read_bits(&self, v: ValueId) -> Result<u8, PassError> {
        let m = self.m;
        let mut want = 0u8;
        for (r, op) in m.instrs.iter().enumerate() {
            let mut reads = false;
            op.for_each_src(|s| reads |= s.val == v);
            if !reads {
                continue;
            }
            let w = match *op {
                Op::Alu(..) if self.medium(ValueId(r as u32)) => 16,
                /* converted above the store's swizzles */
                _ if super::statements::narrow_swizzled_store(m, op) => 16,
                Op::StoreLocal { local, index: None, .. } => self.local_bits(local),
                _ => 32,
            };
            if want != 0 && want != w {
                return Err(shape("a 16-bit variable read at both widths"));
            }
            want = w;
        }
        Ok(if want == 0 { 32 } else { want })
    }

    /// The source `s` (made by [`Tx::src`]) of the operation `v`, at the
    /// operation's width. A 16-bit source of a 32-bit operation is a root
    /// of a lowered tree: `f2f32` of it (lower_precision.cpp:853-856), of
    /// the lanes the reader reads (the swizzle is in the tree, a `mov`
    /// [`Tx::src`] made), made right after them as glsl_to_nir visits the
    /// root's subtree whole. A 32-bit source of a 16-bit operation is a
    /// mediump or lowp input's read the front end records at 32 bits
    /// (`f2fmp` of it); any other is no shape of `lower_precision`'s (a
    /// read in the tree is converted at the read, a constant made at 16
    /// bits): refused.
    pub(super) fn widen_src(&mut self, v: ValueId, x: ValueId, s: AluSrc) -> Result<AluSrc, PassError> {
        let have = bits(self, s.def);
        let want = if self.medium(v) { 16 } else { 32 };
        /* a bool (1 bit) is never converted (lower_precision.cpp:853-856) */
        if have == want || have == 1 {
            return Ok(s);
        }
        if want == 16 {
            /* a mediump or lowp input read whole through a constructor
             * of its own type (`color += vec4(a_0)`):
             * `emit_inline_vector_constructor` assigns `ir_swizzle(a_0)`
             * to the constructor's temporary (ast_function.cpp:1621-1626),
             * a lowered tree, so the dereference under it is `f2fmp`
             * (lower_precision.cpp:723-735), right after the
             * `load_deref`. The front end's table has the read at 32 bits
             * and no temporary ([`Tx::swizzled_rhs_read`] is the same
             * read stored to a variable). */
            if matches!(self.m.def(x), Some(Op::LoadInput { .. })) && self.lowerable_rvalue(x) {
                let at = self.after_operand(x, s.def);
                let (half, _) = self.at(at, |t| Ok(t.b.alu(NirOp::F2fmp, &[AluSrc::from(s.def)])?))?;
                return Ok(AluSrc { def: half, swizzle: s.swizzle });
            }
            return Err(shape("a 32-bit operand of a 16-bit operation (not a shape lower_precision makes)"));
        }
        /* a 16-bit variable's read, read whole by a 32-bit operation in a
         * condition: its `lowerp` statement ([`Tx::lowerp_read`]) */
        let read = matches!(self.m.def(x), Some(Op::LoadLocal { index: None, .. } | Op::LoadUniform { .. }));
        if read
            && self.conds.get(x.0 as usize) == Some(&cf::IN_COND)
            && self.uses.get(x.0 as usize) == Some(&1)
            && self.vals.get(x.0 as usize).is_some_and(|w| w.def == s.def)
            && !self.first[x.0 as usize].is_none()
        {
            let first = self.first[x.0 as usize];
            let wide = self.lowerp(first, s.def, true)?;
            self.first[x.0 as usize] = self.lowerp_moved(first);
            return Ok(AluSrc { def: wide, swizzle: s.swizzle });
        }
        let at = self.after_operand(x, s.def);
        let (wide, _) = self.at(at, |t| Ok(t.b.alu(NirOp::F2f32, &[AluSrc::from(s.def)])?))?;
        Ok(AluSrc { def: wide, swizzle: s.swizzle })
    }

    /// Where a conversion of `def`, the value (or the swizzle) of the IR
    /// value `x` a reader reads, goes: right after it when it is one
    /// operand's subtree ([`Tx::operand_swizzle`]'s rule) or a constant
    /// (read where it is made, [`Tx::value`]), else at the builder's place.
    fn after_operand(&self, x: ValueId, def: DefId) -> Cursor {
        if self.uses.get(x.0 as usize) == Some(&1) || matches!(self.m.def(x), Some(Op::ConstF32(_))) {
            Cursor::AfterInstr(self.b.sh.def_instr(def))
        } else {
            self.b.cursor
        }
    }

    /// The right-hand side `rhs` of an assignment to a variable whose
    /// values are `want` bits: a lowered tree's root stored to a 32-bit
    /// variable is `f2f32` (lower_precision.cpp:853-856); a 32-bit value
    /// stored to a 16-bit one is `f2fmp` (`lower_variables_visitor::
    /// visit_enter(ir_assignment)`, :1160-1191). Both convert the
    /// right-hand side whole, before glsl_to_nir spreads it over the
    /// written lanes (glsl_to_nir.cpp:1934-1947).
    pub(super) fn convert_rhs(&mut self, rhs: DefId, want: u8) -> Result<DefId, PassError> {
        match (bits(self, rhs), want) {
            (16, 32) => Ok(self.b.alu(NirOp::F2f32, &[AluSrc::from(rhs)])?),
            (32, 16) => Ok(self.b.alu(NirOp::F2fmp, &[AluSrc::from(rhs)])?),
            _ => Ok(rhs),
        }
    }

    /// The value bits of the variable `var` (a `float16_t` one is 16).
    pub(super) fn var_bits(&self, var: VarId) -> u8 {
        match self.b.sh.var(var).ty.base {
            BaseType::Float16 => 16,
            /* a bool is 1 bit (int_bool.rs) */
            base => super::int_bool::bits_of(base),
        }
    }

    /// The value bits of the local `l`'s variable: 16 for one
    /// `lower_variables_visitor` lowers (lower_precision.cpp:1023-1060), a
    /// local the precision table stores at 16 bits, or a mediump or lowp
    /// `const` it keeps at 32 bits ([`statements::half_const`]).
    pub(super) fn local_bits(&self, l: LocalId) -> u8 {
        if super::aggregates::in_structure(self.m, l) {
            32
        } else if self.m.local_prec_of(l) == Prec::Medium || super::statements::half_const(self.m, l) {
            16
        } else {
            32
        }
    }

    /// A read `v` (made as `val`, its instructions from after `mark`) of a
    /// 16-bit variable by a 32-bit reader inside an `if`'s condition:
    /// `lower_variables_visitor` assigns `lowerp = f2f32(var)` ahead of
    /// the statement, an `ir_var_temporary` of no precision, and reads it
    /// (lower_precision.cpp:1257-1290); do_tree_grafting moves that
    /// assignment into its reader, but not into a condition's expression
    /// (cf.rs [`cf::cond_marks`]), so there it stays: the statement goes
    /// where the `if`'s statement starts, the variable's read moved into
    /// it, and the read is the temporary's. None for any other read
    /// ([`Tx::narrow_read`] converts it in place).
    pub(super) fn lowerp_read(&mut self, v: ValueId, val: Val, mark: InstrId) -> Result<Option<Val>, PassError> {
        if self.conds.get(v.0 as usize) != Some(&cf::IN_COND)
            || self.medium(v)
            || self.swizzled_rhs_read(v)
            || bits(self, val.def) != 16
            || self.read_bits(v)? != 32
        {
            return Ok(None);
        }
        let def = self.lowerp(self.read_start(v, mark), val.def, true)?;
        Ok(Some(Val { def, swz: val.swz }))
    }

    /// The first instruction of the read `v` of a variable, made from after
    /// `mark`: of `u[i]`, its index's, which is made ahead of it and goes
    /// where the read goes.
    pub(super) fn read_start(&self, v: ValueId, mark: InstrId) -> InstrId {
        let first = self.made_since(mark);
        let Some(&Op::LoadUniformIdx { index, .. }) = self.m.def(v) else { return first };
        let i = index.val.0 as usize;
        match self.first.get(i) {
            Some(&start) if self.uses[i] == 1 && !start.is_none() && self.follows(first, start) => start,
            _ => first,
        }
    }

    /// The `lowerp` statement ([`Tx::lowerp_read`]) of the 16-bit read
    /// `def`, whose instructions start at `first`: `lowerp = f2f32(read)`
    /// where the current statement starts, the read's instructions moved
    /// into it, and the temporary's read where the variable's read was.
    /// The builder goes on where it was, or after that read when it was
    /// right after the variable's read.
    /// With `read` false the temporary is not read (a dead assignment's,
    /// [`Tx::dead_lowerp`]): its def is the store's value.
    fn lowerp(&mut self, first: InstrId, def: DefId, read: bool) -> Result<DefId, PassError> {
        self.hoist(first, def, read, "lowerp", true)
    }

    /// The statement `name = def` (`f2f32(def)` when `widen`) of a
    /// temporary of no precision where the current statement starts,
    /// `def`'s instructions (from `first`) moved into it, and the
    /// temporary's read where `def` was ([`Tx::lowerp`]).
    pub(super) fn hoist(
        &mut self,
        first: InstrId,
        def: DefId,
        read: bool,
        name: &'a str,
        widen: bool,
    ) -> Result<DefId, PassError> {
        let comps = self.b.sh.def(def).comps;
        let tmp = self.var(mode::FUNCTION_TEMP, comps, 1, 0, 0, -1, name)?;
        let last = self.b.sh.def_instr(def);
        let before = self.b.sh.instr_prev(first);
        let was = self.b.cursor;
        let at = self.statement_start();
        let mut start_deref = InstrId::NONE;
        let ((), store) = self.at(at, |t| {
            let deref = t.b.deref_var(tmp)?;
            start_deref = t.b.sh.def_instr(deref);
            t.b.cursor = t.move_instrs(first, last, t.b.cursor)?;
            let wide = if widen { t.b.alu(NirOp::F2f32, &[AluSrc::from(def)])? } else { def };
            t.store_deref(deref, wide, comps, (1 << comps) - 1)
        })?;
        /* the read where the variable's read was: after what the
         * statement made before it, or after the new statement */
        let start = match at {
            Cursor::AfterInstr(x) => x,
            _ => InstrId::NONE,
        };
        let read_at =
            if before.is_none() || before == start { Cursor::AfterInstr(store) } else { Cursor::AfterInstr(before) };
        self.last_store = store;
        let follows = was == Cursor::AfterInstr(last);
        if !read {
            if follows {
                self.b.cursor = read_at;
            }
            return Ok(def);
        }
        let ((out, start), end) = self.at(read_at, |t| {
            let d = t.b.deref_var(tmp)?;
            Ok((t.load_deref(d, comps)?, t.b.sh.def_instr(d)))
        })?;
        self.lowerps
            .push(self.arena, Lowerp { value: first, start: start_deref, store, read: start })
            .map_err(cf::oom)?;
        if follows {
            self.b.cursor = Cursor::AfterInstr(end);
        }
        Ok(out)
    }

    /// Where an operand that started at `first` starts once its first read
    /// is in a `lowerp` statement: at the temporary's read.
    pub(super) fn lowerp_moved(&self, first: InstrId) -> InstrId {
        self.lowerps.as_slice().iter().rev().find(|l| l.value == first).map_or(first, |l| l.read)
    }

    /// The last `lowerp` statement read in the instructions `first` to
    /// `last`.
    fn last_lowerp(&self, first: InstrId, last: InstrId) -> Option<Lowerp> {
        let mut found = None;
        let mut x = first;
        while !x.is_none() {
            found = self.lowerps.as_slice().iter().find(|l| l.read == x).copied().or(found);
            if x == last {
                break;
            }
            x = self.b.sh.instr_next(x);
        }
        found
    }

    /// `lower_variables_visitor` meets the operands of an operation in
    /// GLSL's order and puts each one's `lowerp` statement ahead of the
    /// `if`'s statement: those of operand `k`, which the IR made before an
    /// earlier operand ([`Tx::reorder`]), go behind the last one of the
    /// operands before it.
    pub(super) fn order_lowerps(&mut self, s: [Src; 3], k: usize) -> Result<(), PassError> {
        let ends = |t: &Self, j: usize| {
            let y = s[j].val.0 as usize;
            (t.first[y], t.b.sh.def_instr(t.vals[y].def))
        };
        let mut behind = None;
        for j in 0..k {
            let y = s[j].val.0 as usize;
            if self.uses.get(y) == Some(&1) && !self.first[y].is_none() {
                let (first, last) = ends(self, j);
                behind = self.last_lowerp(first, last).or(behind);
            }
        }
        let Some(behind) = behind else { return Ok(()) };
        let (mut x, last) = ends(self, k);
        let mut at = behind.store;
        while !x.is_none() {
            if let Some(l) = self.lowerps.as_slice().iter().find(|l| l.read == x).copied() {
                if self.follows(behind.store, l.store) {
                    self.move_instrs(l.start, l.store, Cursor::AfterInstr(at))?;
                    at = l.store;
                }
            }
            if x == last {
                break;
            }
            x = self.b.sh.instr_next(x);
        }
        if self.last_store == behind.store {
            self.last_store = at;
        }
        Ok(())
    }

    /// The read `v` of a 16-bit variable by a 32-bit operation in the
    /// right-hand side of an assignment GLSL's dead code removes
    /// (statements.rs `dropped`, [`Chain::DeadLowerp`]): its `lowerp =
    /// f2f32(var)` statement stays (lower_precision.cpp:1257-1290; dead
    /// code counts the references before it removes the assignment,
    /// opt_dead_code.cpp:46-120), nothing reads it.
    pub(super) fn dead_lowerp(&mut self, op: Op, mark: InstrId) -> Result<(), PassError> {
        let val = self.load(op)?;
        if bits(self, val.def) != 16 {
            return Err(shape("a dead assignment's 32-bit read of a variable that is no 16-bit one"));
        }
        self.lowerp(self.made_since(mark), val.def, false)?;
        Ok(())
    }

    /// The read `v` of a 16-bit local by a 32-bit operation in an
    /// assignment GLSL's dead code removes, the local's only read, whose
    /// store `st` (of the right-hand side `rhs`, made since `mark`) is
    /// grafted ([`Chain::DeadLowerpGraft`]): do_dead_code_unlinked leaves
    /// `lowerp = f2f32(var)` ([`Tx::dead_lowerp`]) and do_tree_grafting
    /// moves the right-hand side into it, with the store's and the read's
    /// conversions ([`Tx::graft_read`]); nothing reads `lowerp`.
    pub(super) fn dead_lowerp_graft(
        &mut self,
        v: ValueId,
        rhs: Val,
        comps: u8,
        st: ValueId,
        mark: InstrId,
    ) -> Result<(), PassError> {
        let val = self.graft_read(v, rhs, comps, st)?;
        if bits(self, val.def) != 32 || val.def == rhs.def {
            return Err(shape("a dead assignment's 32-bit read of a grafted local that is no 16-bit one"));
        }
        self.hoist(self.made_since(mark), val.def, false, "lowerp", false)?;
        Ok(())
    }

    /// The read `v` of a local `l` (of `comps` lanes) whose store
    /// `do_tree_grafting` moves to it (glsl_ir.rs `grafts`): the store's
    /// right-hand side `rhs`. GLSL grafts after `lower_precision`, so the
    /// conversions move with it: the store's ([`Tx::convert_rhs`]) on the
    /// right-hand side with its swizzle, then the read's (a 16-bit local
    /// read by a 32-bit reader, [`Tx::narrow_read`]). A swizzle under a
    /// conversion is a `mov` made first (the right-hand side's
    /// `ir_swizzle`).
    pub(super) fn graft_read(&mut self, v: ValueId, rhs: Val, comps: u8, st: ValueId) -> Result<Val, PassError> {
        let Some(&Op::StoreLocal { local: l, src, .. }) = self.m.def(st) else {
            return Err(shape("a grafted local"));
        };
        let local = self.local_bits(l);
        /* an initializer's assignment_tmp at 16 bits ([`Tx::init_tmp`]) */
        let init = matches!(self.m.origin_of(st), Some(Origin::Init { .. }))
            && bits(self, rhs.def) == 32
            && self.lowerable_rvalue(src.val);
        let store = init || bits(self, rhs.def) != local;
        let read = local == 16 && !self.medium(v) && self.read_bits(v)? == 32;
        if !store && !read {
            return Ok(rhs);
        }
        let lanes = &rhs.swz[..comps as usize];
        let whole = self.b.sh.def(rhs.def).comps == comps && lanes.iter().enumerate().all(|(i, &c)| c as usize == i);
        let mut x = if whole { rhs.def } else { self.swizzle(AluSrc::swz(rhs.def, lanes), comps)? };
        x = self.init_tmp(Some(st), src.val, x)?;
        x = self.convert_rhs(x, local)?;
        if read {
            x = self.b.alu(NirOp::F2f32, &[AluSrc::from(x)])?;
        }
        Ok(Val { def: x, swz: [0, 1, 2, 3] })
    }

    /// The variable of local `l` (named `name`) when it is stored at 16
    /// bits (`lower_variables_visitor::visit(ir_variable)`,
    /// lower_precision.cpp:1018-1060): an `f16vecN` of the declared word,
    /// or, for a compiler temporary `find_lowerable_rvalues` made mediump
    /// (:595-603), mediump. None for a 32-bit local. A source local
    /// declared mediump or lowp but stored at full width (a `const` whose
    /// reads ast_to_hir folds) is refused: its word is not built.
    pub(super) fn half_local(&mut self, l: usize, name: &'a str) -> Result<Option<VarId>, PassError> {
        self.half_local_cols(l, name, 1)
    }

    /// [`Tx::half_local`] of a matrix local of `cols` columns (its column
    /// 0 is local `l`): an `f16matN` of the declared word.
    pub(super) fn half_local_cols(&mut self, l: usize, name: &'a str, cols: u8) -> Result<Option<VarId>, PassError> {
        let id = LocalId(l as u32);
        let word = self.m.local_word_of(id).ok_or(shape("no record of the locals' precision qualifiers"))?;
        let d = self.m.locals[l];
        /* glsl_to_nir's `param` (user_calls.rs) is NIR's, made after
         * lower_precision: 32 bits under its parameter's word, which
         * local_var gives it */
        if self.roles.get(l) == Some(&super::user_calls::Role::Param) {
            return Ok(None);
        }
        if self.local_bits(id) == 32 {
            if matches!(word, GlslPrecision::Medium | GlslPrecision::Low) && d.ty.scalar == ScalarType::F32 {
                return Err(shape("a mediump or lowp local stored at full width (a const ast_to_hir folds)"));
            }
            return Ok(None);
        }
        let precision = half_word(word, d.name).ok_or(shape(NO_HALF_WORD))?;
        Ok(Some(self.b.sh.var_create(Var {
            mode: mode::FUNCTION_TEMP,
            ty: Type { cols, ..Type::vec(BaseType::Float16, d.ty.comps) },
            precision,
            location: -1,
            location_frac: 0,
            interpolation: 0,
            centroid: false,
            driver_location: 0,
            name,
        })?))
    }

    /// The variable of uniform `u` (an index into `Module::uniforms`,
    /// `rows` x `cols`, an array of `array`, named `name`) when it is
    /// stored at 16 bits: a mediump or lowp float uniform outside a block
    /// (`lower_variables_visitor::visit(ir_variable)`, lower_precision.cpp
    /// :1022-1031, with panfrost's `fp16_const_buffers`), an `f16` type of
    /// the declared word. None for a highp one. A uniform with no word
    /// (no record, or a struct's row) is refused.
    pub(super) fn half_uniform(
        &mut self,
        u: usize,
        rows: u8,
        cols: u8,
        array: u32,
        name: &'a str,
    ) -> Result<Option<VarId>, PassError> {
        let word = self.m.uniform_word_of(u).ok_or(shape("no record of the uniforms' precision qualifiers"))?;
        let precision = match word {
            GlslPrecision::High => return Ok(None),
            GlslPrecision::Medium | GlslPrecision::Low => word as u8,
            GlslPrecision::None => return Err(shape("a uniform of no precision qualifier")),
        };
        let ty = Type { base: BaseType::Float16, vec: rows, cols, unsized_array: false, array };
        Ok(Some(self.b.sh.var_create(Var {
            mode: mode::UNIFORM,
            ty,
            precision,
            location: -1,
            location_frac: 0,
            interpolation: 0,
            centroid: false,
            driver_location: 0,
            name,
        })?))
    }

    /// The `glsl_precision` of the 32-bit uniform `u`'s variable: its
    /// declared word (`ir_variable::data.precision`, glsl_to_nir.cpp:468).
    pub(super) fn uniform_precision(&self, u: usize) -> Result<u8, PassError> {
        match self.m.uniform_word_of(u) {
            None => Err(shape("no record of the uniforms' precision qualifiers")),
            Some(GlslPrecision::None) => Err(shape("a uniform of no precision qualifier")),
            Some(w) => Ok(w as u8),
        }
    }

    /// The lanes `lanes` of the projective coordinate `p` of a look-up
    /// (`P.xy`, `P`'s last lane: builtin_functions.cpp:7845-7850), a
    /// tree of its own: the swizzle, then a 16-bit `P` (a lowered
    /// look-up's parameter, mediump in `map_builtin`'s copy of the body,
    /// lower_precision.cpp:910-921) through `f2f32` (:853-856).
    pub(super) fn proj_lanes(&mut self, p: DefId, lanes: &[u8]) -> Result<DefId, PassError> {
        let x = self.swizzle(AluSrc::swz(p, lanes), lanes.len() as u8)?;
        self.convert_rhs(x, 32)
    }

    /// The `glsl_precision` of the bool local `l`: none for a declared
    /// one (a bool has no precision qualifier); for a compiler temporary
    /// (a constructor's `vec_ctor`), the one `find_lowerable_rvalues`
    /// gives it by its assignments in order (`visit_leave(ir_assignment)`,
    /// lower_precision.cpp:585-608): mediump at the first one of a lowered
    /// root while it has none, highp at any other one that is not a
    /// constant.
    pub(super) fn bool_temp_word(&self, l: usize) -> u8 {
        let m = self.m;
        if m.locals.get(l).is_none_or(|d| !d.name.is_empty()) {
            return 0;
        }
        let mut word = 0;
        for op in m.instrs {
            let Op::StoreLocal { local, src, .. } = *op else { continue };
            if local.0 as usize != l {
                continue;
            }
            if self.medium(src.val) {
                if word == 0 {
                    word = MEDIUMP;
                }
            } else if !super::int_bool::is_konst(m, src.val) {
                word = HIGHP_WORD;
            }
        }
        word
    }

    /// A 16-bit temporary a GLSL pass after `lower_precision` makes
    /// (`do_mat_op_to_vec`'s `mat_op_to_vec`, an `ir_variable` of the
    /// operand's type, lower_mat_op_to_vec.cpp:391-393): no precision
    /// qualifier.
    pub(super) fn plain_half_temp(&mut self, name: &'a str, comps: u8) -> Result<VarId, PassError> {
        let t = self.half_temp(name, comps)?;
        self.b.sh.var_mut(t).precision = 0;
        Ok(t)
    }

    /// `flattening_tmp = f2fmp(x)` or `f162f(x)` of the matrix variable
    /// `x`, every column of it, to `want` bits: the conversion
    /// `lower_precision` puts on a matrix read in a lowered tree (:728-733)
    /// or on a lowered matrix root (:853-856), and on a 32-bit matrix
    /// stored to a 16-bit one (:1160-1191), is an expression of a matrix
    /// operand, which `do_expression_flattening` moves into its own
    /// temporary and `do_mat_op_to_vec` makes one assignment per column
    /// (lower_mat_op_to_vec.cpp:361-381; locals.rs [`Tx::flatten`]): the
    /// column's left-hand side first, then the column's read and its
    /// conversion. The temporary.
    pub(super) fn convert_matrix(&mut self, x: VarId, want: u8) -> Result<VarId, PassError> {
        let (rows, cols) = (self.b.sh.var(x).ty.vec, self.b.sh.var(x).ty.cols);
        let t = self.var(mode::FUNCTION_TEMP, rows, cols, 0, 0, -1, "flattening_tmp")?;
        if want == 16 {
            self.b.sh.var_mut(t).ty.base = BaseType::Float16;
        }
        let op = if want == 16 { NirOp::F2fmp } else { NirOp::F2f32 };
        for j in 0..cols {
            let lhs = self.matrix_element(t, j)?;
            let src = self.matrix_element(x, j)?;
            let v = self.load_deref(src, rows)?;
            let c = self.b.alu(op, &[AluSrc::from(v)])?;
            self.store_deref(lhs, c, rows, (1 << rows) - 1)?;
            self.end_statement()?;
        }
        Ok(t)
    }

    /// The deref of column `j` of the matrix variable `var` (an index's
    /// `const_temp` read first, glsl_to_nir.cpp:2916-2929).
    fn matrix_element(&mut self, var: VarId, j: u8) -> Result<DefId, PassError> {
        let index = self.index(u32::from(j))?;
        let d = self.b.deref_var(var)?;
        let i = self.b.sh.deref_array_create(d, index)?;
        self.b.insert(i)?;
        Ok(self.b.sh.instr(i).def)
    }

    /// The scalar operand `s` (a variable's read) of a lowered matrix
    /// expression: a 16-bit variable's read whole is a dereference,
    /// read as it is ([`VarId::NONE`]); a 32-bit one is `f2fmp` of it
    /// (lower_precision.cpp:728-733), no dereference, which
    /// `do_mat_op_to_vec` stores in a `mat_op_to_vec` temporary of its
    /// type first (lower_mat_op_to_vec.cpp:385-412). The temporary.
    pub(super) fn half_scalar_operand(&mut self, s: ValueId) -> Result<VarId, PassError> {
        let op = *self.m.def(s).ok_or(shape("a matrix operand"))?;
        let half_var = match op {
            Op::LoadLocal { local, index: None, .. } => self.local_bits(local) == 16,
            Op::LoadUniform { dword_off, .. } => super::vars::uniform_at(self.m, dword_off).is_some_and(|(u, _)| {
                matches!(self.m.uniform_word_of(u), Some(GlslPrecision::Medium | GlslPrecision::Low))
            }),
            _ => false,
        };
        if half_var {
            return Ok(VarId::NONE);
        }
        let t = self.plain_half_temp("mat_op_to_vec", 1)?;
        let lhs = self.b.deref_var(t)?;
        let x = self.load(op)?;
        let r = if self.b.sh.def(x.def).comps != 1 {
            Err(shape("a lane of a vector as a lowered matrix expression's operand (not built)"))
        } else {
            let c = self.b.alu(NirOp::F2fmp, &[AluSrc::from(x.def)])?;
            self.store_deref(lhs, c, 1, 1)
        };
        r?;
        self.end_statement()?;
        Ok(t)
    }

    /* A constant of a lowered tree read through a swizzle
     * (`vec4(0.0, -0.0, 1.0, 1.0).xxyy`) is GLSL's `ir_swizzle` of the
     * `ir_constant`: Mesa 26.2.1 folds no swizzle of a constant before
     * glsl_to_nir (`do_common_optimization`, glsl_parser_extras.cpp
     * :2577-2615, has no constant folding pass), lower_precision makes the
     * constant 16-bit and glsl_to_nir reads it, then swizzles it
     * (glsl_to_nir.cpp:2623-2628). [`Tx::value`] makes it so, the read's lanes of the
     * constant at fp16 and the swizzle's `mov` after (tests/
     * mali_snir_stmt_misc.rs). */

    /// The argument `x` (its source `s`, made by [`Tx::src`]) of a call to
    /// a built-in, read where the body reads the parameter. A lowered
    /// call (its result [`Prec::Medium`]: `handle_call`, lower_precision
    /// .cpp:419-541) is inlined with a copy of the body whose unqualified
    /// parameters are mediump (`map_builtin`, :896-930), so 16-bit
    /// variables: the inlined assignment of each argument converts it
    /// (`lower_variables_visitor::visit_enter(ir_assignment)`,
    /// :1160-1191) and GLSL's tree grafting moves the converted argument
    /// to the read. An argument that is a 32-bit value (a variable's read,
    /// a constant) is `f2fmp` of it; one that is a lowered tree's root is
    /// already `f2f32` of the tree (:853-856), then `f2fmp`; one that is a
    /// 16-bit variable's read (another lowered call's return value, a
    /// 16-bit variable read bare) is read as it is. A call kept at 32 bits
    /// takes a lowered tree's root through `f2f32` alone.
    pub(super) fn param_src(&mut self, call: ValueId, a: Src, width: u8, s: AluSrc) -> Result<AluSrc, PassError> {
        self.param_src_of(call, a, width, s, false)
    }

    /// [`Tx::param_src`] of an argument the source may have written as a
    /// swizzle (`swizzled`, `Origin::Builtin`): an `ir_swizzle` is a tree
    /// of its own even where it reads every lane of a 16-bit variable in
    /// order (`step(x0.yzx, x0.xyz)`), so its root's `f2f32`, unlike the
    /// variable's bare dereference, which `handle_rvalue` leaves
    /// (lower_precision.cpp:835-843).
    pub(super) fn param_src_of(
        &mut self,
        call: ValueId,
        a: Src,
        width: u8,
        s: AluSrc,
        swizzled: bool,
    ) -> Result<AluSrc, PassError> {
        let x = a.val;
        if !self.medium(call) {
            return self.widen_src(call, x, s);
        }
        let have = bits(self, s.def);
        let root = have == 16 && (swizzled || self.lowered_root(a, width));
        /* only a float is converted: a bool has no 16-bit type and Panfrost
         * has no `int16` (`can_lower_type`, lower_precision.cpp:160-180), so
         * a lowered body's bool or int parameter is what it was
         * (`not(bvec4(r))`, `mix(x, y, bvec)`) */
        let float = have != 1 && super::int_bool::base_of(self.m, x) == BaseType::Float;
        if !float || (have == 16 && !root) {
            return Ok(s);
        }
        let at = self.after_operand(x, s.def);
        let (def, _) = self.at(at, |t| {
            let d = if root { t.b.alu(NirOp::F2f32, &[AluSrc::from(s.def)])? } else { s.def };
            Ok(t.b.alu(NirOp::F2fmp, &[AluSrc::from(d)])?)
        })?;
        Ok(AluSrc { def, swizzle: s.swizzle })
    }

    /// The 16-bit argument `a`, read over `width` lanes, is the root of
    /// a lowered tree (an `f2f32` of it in Mesa's IR): not a lowered
    /// call's result, which is its return variable's read; of a
    /// variable's read, a read in a tree (an input's read through a
    /// swizzle) or a 16-bit variable's read through a swizzle (the
    /// `ir_swizzle` of its `ir_dereference`, a tree of its own), not a
    /// 16-bit variable read whole (a bare dereference, which
    /// `handle_rvalue` leaves, lower_precision.cpp:835-843).
    fn lowered_root(&self, a: Src, width: u8) -> bool {
        let m = self.m;
        let half_var = |comps: u8| {
            let lanes = &a.swizzle[..width as usize];
            let whole = (comps == width && lanes.iter().enumerate().all(|(i, &c)| c as usize == i))
                || (comps == 1 && lanes.iter().all(|&c| c == 0));
            !whole
        };
        match m.def(a.val) {
            Some(&Op::LoadLocal { local, index: None, .. }) if self.local_bits(local) == 16 => {
                half_var(m.locals.get(local.0 as usize).map_or(4, |d| d.ty.comps))
            }
            Some(&Op::LoadUniform { dword_off, .. }) => match super::vars::uniform_at(m, dword_off) {
                Some((u, _)) if matches!(m.uniform_word_of(u), Some(GlslPrecision::Medium | GlslPrecision::Low)) => {
                    half_var(super::vars::float_type(m.uniforms[u].gl_type).map_or(4, |t| t.1))
                }
                _ => self.medium(a.val),
            },
            Some(Op::LoadInput { .. } | Op::LoadLocal { .. }) => self.medium(a.val),
            _ => !matches!(m.origin_of(a.val), Some(Origin::Builtin { .. })),
        }
    }

    /// A compiler temporary of a lowered built-in's body (smoothstep's
    /// `t`): `find_lowerable_rvalues` makes a temporary assigned a lowered
    /// value mediump (:595-603) and `lower_variables_visitor` stores it at
    /// 16 bits (:1023-1060), an `f16vecN` of the word mediump.
    pub(super) fn half_temp(&mut self, name: &'a str, comps: u8) -> Result<VarId, PassError> {
        Ok(self.b.sh.var_create(Var {
            mode: mode::FUNCTION_TEMP,
            ty: Type::vec(BaseType::Float16, comps),
            precision: MEDIUMP,
            location: -1,
            location_frac: 0,
            interpolation: 0,
            centroid: false,
            driver_location: 0,
            name,
        })?)
    }
}

/// `GLSL_PRECISION_MEDIUM`.
const MEDIUMP: u8 = 2;

/// `GLSL_PRECISION_HIGH`.
const HIGHP_WORD: u8 = 1;

pub(super) const NO_HALF_WORD: &str = "a 16-bit local of no mediump or lowp qualifier";

/// The precision of a local stored at 16 bits whose qualifier is `word`:
/// lower_precision gives a compiler temporary, which has none, mediump.
pub(super) fn half_word(word: GlslPrecision, name: &str) -> Option<u8> {
    match word {
        GlslPrecision::None
            if name.is_empty() || [MATRIX_OPERAND, MATRIX_ARG, MATRIX_SCALAR, BUILTIN_LOCAL].contains(&name) =>
        {
            Some(MEDIUMP)
        }
        GlslPrecision::Medium | GlslPrecision::Low => Some(word as u8),
        _ => None,
    }
}
