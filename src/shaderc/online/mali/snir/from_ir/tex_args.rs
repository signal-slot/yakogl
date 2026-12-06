// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The classes inside a lowered look-up's argument (#25321).
//!
//! A look-up of a mediump or lowp sampler is a built-in call whose
//! `<name>_retval` lower_precision makes mediump (lower_precision.cpp
//! :384-394). `find_precision_visitor::visit_enter(ir_call)` then inlines
//! the lowered copy of the body in its place and returns
//! `visit_continue_with_parent` (:859-890): before that,
//! `ir_rvalue_enter_visitor::visit_enter(ir_call)` gave `handle_rvalue`
//! each argument's root only (:818-857), so an argument whose root is not
//! lowerable has no subtree lowered either. The front end's classes
//! (`Module::mesa_prec`) record such a subtree (`s.xy` of a mediump `s` in
//! `a_highp.xy * s.xy`) as lowered, as it is anywhere else. Here every
//! value of such an argument's tree is a 32-bit one; a read of a 16-bit
//! variable in it is then `f2f32` of the whole read (precision.rs
//! `narrow_read`, :1225-1252), as Mesa has it.
//!
//! Refused by name: a lowered call inside such an argument (its own
//! lowering is not built here).

use super::*;

/// `m` with the values of each lowered look-up's arguments whose root is
/// a 32-bit value made 32-bit too, or None when there is none to change.
pub(super) fn wide_arguments<'a>(m: &Module<'a>, arena: &Arena<'a>) -> Result<Option<Module<'a>>, PassError> {
    let mut prec: Option<&'a mut [Prec]> = None;
    for (i, op) in m.instrs.iter().enumerate() {
        let v = ValueId(i as u32);
        if !matches!(op, Op::Tex { .. }) || m.prec_of(v) != Prec::Medium {
            continue;
        }
        let Some(Origin::Builtin { args, .. }) = m.origin_of(v) else { continue };
        for a in m.origin_args_of(args) {
            if m.prec_of(a.val) == Prec::Medium {
                continue;
            }
            let mut stack = [a.val; 64];
            let mut sp = 1;
            while sp > 0 {
                sp -= 1;
                let w = stack[sp];
                let Some(&op) = m.def(w) else { continue };
                if m.prec_of(w) == Prec::Medium {
                    if matches!(m.origin_of(w), Some(Origin::Builtin { .. })) {
                        return Err(shape("a lowered call inside a 32-bit argument of a lowered look-up (not built)"));
                    }
                    if prec.is_none() {
                        prec = Some(arena.alloc_copy(m.prec).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?);
                    }
                    if let Some(p) = prec.as_deref_mut().and_then(|p| p.get_mut(w.0 as usize)) {
                        *p = Prec::High;
                    }
                }
                if let Op::Alu(a, srcs) = op {
                    for x in &srcs[..a.arity()] {
                        if sp == stack.len() {
                            return Err(shape("a look-up's argument of more than 64 values"));
                        }
                        stack[sp] = x.val;
                        sp += 1;
                    }
                }
            }
        }
    }
    Ok(prec.map(|p| Module { prec: p, ..*m }))
}

/// Whether the tree of `v`, a projective look-up's coordinate, holds a
/// built-in's call. GLSL makes such a call once, before the look-up's
/// statement, into its `<name>_retval`, and both copies of `P` in the
/// body (builtin_functions.cpp:7845-7850) read that variable (drawn on
/// the drm-shim: `texture2DProj(a, exp2(b))`); the translation makes each
/// copy of `P` whole ([`Tx::remake`]): refused by name.
pub(super) fn projective_call(m: &Module<'_>, v: ValueId) -> bool {
    let mut stack = [v; 64];
    let mut sp = 1;
    while sp > 0 {
        sp -= 1;
        let w = stack[sp];
        if matches!(m.origin_of(w), Some(Origin::Builtin { .. })) {
            return true;
        }
        if let Some(&Op::Alu(a, srcs)) = m.def(w) {
            for x in &srcs[..a.arity()] {
                if sp == stack.len() {
                    return true;
                }
                stack[sp] = x.val;
                sp += 1;
            }
        }
    }
    false
}
