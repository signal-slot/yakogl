// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A 16-bit variable, a local or a uniform, passed whole to a built-in that
//! computes at 32 bits.
//!
//! `lower_variables_visitor::visit_enter(ir_call *)` (lower_precision.cpp
//! :1283-1312) assigns `lowerp = f162f(var)` ahead of the call and passes
//! `lowerp`; so it does with the 16-bit `<name>_retval` of another call.
//! The inlined body then reads `lowerp` wherever it reads the parameter,
//! and `var` is read once, by that assignment: do_tree_grafting moves a
//! local's right-hand side into it. A parameter the body reads once,
//! outside an `if`, takes the assignment itself by grafting, so its
//! conversion is made at the read ([`Tx::remake`]).

use super::*;
use crate::shaderc::online::ir::GlslPrecision;

/// Argument `k` of the call `c` goes through a `lowerp` that stays a
/// statement ahead of it.
pub(super) fn takes_lowerp(m: &Module<'_>, c: &Call, k: usize) -> bool {
    if m.prec_of(ValueId(c.r)) == Prec::Medium || !builtins::holds_calls(c.body, k) || c.swizzled >> k & 1 != 0 {
        return false;
    }
    let Some(&a) = m.origin_args_of(c.args).get(k) else { return false };
    let width = c.widths[k];
    let whole = |comps: u8| comps == width && (0..comps).all(|i| a.swizzle[usize::from(i)] == i);
    match m.def(a.val) {
        Some(&Op::LoadLocal { local, index: None, .. }) => {
            m.local_prec_of(local) == Prec::Medium
                && !super::aggregates::in_structure(m, local)
                && m.locals.get(local.0 as usize).is_some_and(|d| whole(d.ty.comps))
        }
        Some(&Op::LoadUniform { dword_off: at, comps } | &Op::LoadUniformIdx { base_dw: at, comps, .. }) => {
            whole(comps) && half_uniform(m, at) && super::int_bool::base_of(m, a.val) == BaseType::Float
        }
        Some(Op::Alu(..)) => {
            matches!(m.origin_of(a.val), Some(Origin::Builtin { .. }))
                && m.prec_of(a.val) == Prec::Medium
                && whole(super::width(m, a.val))
        }
        _ => false,
    }
}

/// The uniform at `dword_off` is a 16-bit variable: declared mediump or lowp,
/// and not a structure's member, which keeps its type (`can_lower_type`,
/// lower_precision.cpp:160-180).
fn half_uniform(m: &Module<'_>, dword_off: u16) -> bool {
    super::vars::uniform_at(m, dword_off).is_some_and(|(u, _)| {
        matches!(m.uniform_word_of(u), Some(GlslPrecision::Medium | GlslPrecision::Low))
            && !m.uniforms[u].name.contains('.')
    })
}

impl Tx<'_, '_, '_, '_> {
    /// The `lowerp` assignments of the call `c`'s arguments, in their order,
    /// ahead of its body, which reads the temporaries ([`Tx::remake`]).
    pub(super) fn lowerp_args(&mut self, c: Call) -> Result<(), PassError> {
        let m = self.m;
        for (k, a) in m.origin_args_of(c.args).iter().enumerate() {
            if !takes_lowerp(m, &c, k) {
                continue;
            }
            /* after the previous statement, as `Site::temp` places one */
            let at = self.statement_start();
            let was = self.b.cursor;
            let unmade = self.same_place(was, at);
            self.b.cursor = at;
            self.held_products(a.val)?;
            let var = self.temp("lowerp", c.widths[k], 0)?;
            let lhs = self.b.deref_var(var)?;
            self.remake(a.val)?;
            let v = self.value(a.val, c.widths[k])?;
            let lanes = &v.swz[..usize::from(c.widths[k])];
            let from = AluSrc::swz(v.def, lanes);
            /* a grafted local's right-hand side comes with the local's own
             * conversion and the read's ([`Tx::graft_read`]) */
            let wide = if self.b.sh.def(v.def).bits == 16 {
                self.b.alu(NirOp::F2f32, &[from])?
            } else {
                self.swizzle(from, c.widths[k])?
            };
            self.store_deref(lhs, wide, c.widths[k], (1 << c.widths[k]) - 1)?;
            self.end_statement()?;
            if !unmade {
                self.b.cursor = was;
            }
            match self.retvals.as_mut_slice().iter_mut().find(|e| e.0 == a.val.0) {
                Some(e) => e.1 = var,
                None => self
                    .retvals
                    .push(self.arena, (a.val.0, var))
                    .map_err(|_| PassError::Mali(MaliError::OutOfScratch))?,
            }
        }
        Ok(())
    }
}
