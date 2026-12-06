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
//! The variables (`lower_variables_visitor`, :958-1352) are the next
//! commits' work: a mediump local or compiler temporary stored at 16 bits
//! (C3), a mediump uniform (C4). Until then the classifier keeps them out
//! (scope.rs).

use super::*;
use crate::shaderc::online::ir::LocalId;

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

    /// A read of a variable in a lowered tree: `f2fmp` of the
    /// `load_deref` (lower_precision.cpp:729-731), before any swizzle the
    /// tree reads it through. `v` is the read, `def` its `load_deref`.
    pub(super) fn narrow_read(&mut self, v: ValueId, def: DefId) -> Result<DefId, PassError> {
        if !self.medium(v) || bits(self, def) == 16 {
            return Ok(def);
        }
        Ok(self.b.alu(NirOp::F2fmp, &[AluSrc::from(def)])?)
    }

    /// The source `s` (made by [`Tx::src`]) of the operation `v`, at the
    /// operation's width. A 16-bit source of a 32-bit operation is a root
    /// of a lowered tree: `f2f32` of it (lower_precision.cpp:853-856), of
    /// the lanes the reader reads (the swizzle is in the tree, a `mov`
    /// [`Tx::src`] made), made right after them as glsl_to_nir visits the
    /// root's subtree whole. A 32-bit source of a 16-bit operation is no
    /// shape of `lower_precision`'s (a read in the tree is converted at
    /// the read, a constant made at 16 bits): refused.
    pub(super) fn widen_src(&mut self, v: ValueId, x: ValueId, s: AluSrc) -> Result<AluSrc, PassError> {
        let have = bits(self, s.def);
        let want = if self.medium(v) { 16 } else { 32 };
        /* a bool (1 bit) is never converted (lower_precision.cpp:853-856) */
        if have == want || have == 1 {
            return Ok(s);
        }
        if want == 16 {
            return Err(shape("a 32-bit operand of a 16-bit operation (not a shape lower_precision makes)"));
        }
        let at = self.after_operand(x, s.def);
        let (wide, _) = self.at(at, |t| Ok(t.b.alu(NirOp::F2f32, &[AluSrc::from(s.def)])?))?;
        Ok(AluSrc { def: wide, swizzle: s.swizzle })
    }

    /// Where a conversion of `def`, the value (or the swizzle) of the IR
    /// value `x` a reader reads, goes: right after it when it is one
    /// operand's subtree ([`Tx::operand_swizzle`]'s rule), else at the
    /// builder's place.
    fn after_operand(&self, x: ValueId, def: DefId) -> Cursor {
        if self.uses.get(x.0 as usize) == Some(&1) && !matches!(self.m.def(x), Some(Op::ConstF32(_))) {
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
    /// local the precision table stores at 16 bits.
    pub(super) fn local_bits(&self, l: LocalId) -> u8 {
        if self.m.local_prec_of(l) == Prec::Medium {
            16
        } else {
            32
        }
    }

    /// The right-hand side `def` (read through `swz`) of a local's store
    /// that `do_tree_grafting` moves to the local's one read
    /// (glsl_ir.rs `grafts`): GLSL grafts after `lower_precision`, so the
    /// store's conversion ([`Tx::convert_rhs`]) moves with it, on the
    /// right-hand side whole. Only a right-hand side read whole is built:
    /// a swizzle of a lowered root is inside the root's tree (the `f2f32`
    /// on top of its `mov`), which the read's swizzle does not make.
    pub(super) fn graft_rhs(&mut self, def: DefId, swz: &[u8], want: u8) -> Result<DefId, PassError> {
        if bits(self, def) == want {
            return Ok(def);
        }
        let whole =
            self.b.sh.def(def).comps as usize == swz.len() && swz.iter().enumerate().all(|(i, &c)| c as usize == i);
        if !whole {
            return Err(shape("a grafted local of a swizzle of a value of the other width"));
        }
        self.convert_rhs(def, want)
    }

    /// A constant of a lowered tree read through `s` over `width` lanes:
    /// made as wide as the read takes ([`Tx::value`]), which is GLSL's
    /// `ir_constant` when the read takes its lanes in order or one lane
    /// for all. A swizzle of a constant (`vec4(0.0, -0.0, 1.0,
    /// 1.0).xxyy`) is GLSL's swizzle of the whole constant, which the IR
    /// does not keep apart from a narrower constant (item J2): refused.
    pub(super) fn half_constant_read(&self, s: Src, width: u8) -> Result<(), PassError> {
        let lanes = &s.swizzle[..width as usize];
        let in_order = lanes.iter().enumerate().all(|(i, &c)| c as usize == i);
        let one = lanes.iter().all(|&c| c == lanes[0]);
        if in_order || one {
            return Ok(());
        }
        Err(shape("a swizzle of a constant in a 16-bit tree (the constant's GLSL form, item J2)"))
    }
}
