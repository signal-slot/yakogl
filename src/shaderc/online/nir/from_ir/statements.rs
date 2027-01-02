// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Statement forms that ast_to_hir rewrites before glsl_to_nir (issue
//! #25303). Paths under `src/compiler/glsl/` of Mesa 26.2.1.
//!
//! A global's initializer (`Origin::GlobalInit`). In ES a global's
//! initializer is a constant expression, and ast_to_hir assigns its
//! folded value (ast_to_hir.cpp:4793-4873, `rhs = constant_value`); a
//! `const` global's reads are that constant where GLSL folds them
//! (glsl_const.rs). The assignment is `do_assignment` with an r-value
//! (:4887-4892): `assignment_tmp = K; g = assignment_tmp;`
//! (:1083-1092). glsl_to_nir puts the global instructions in a function of
//! their own (glsl_to_nir.cpp:221-233, `is_tmp_globals_wrapper`), which
//! the link calls first in `main` and inlines; the GLSL passes do not
//! graft its temporary. The variable's constant initializer is the same
//! constant (:4904). `nir_lower_variable_initializers` (gl_nir_linker.c
//! :148) stores, at the top of each function, the shader's variables'
//! initializers in declaration order (only `main`) and then the
//! function's locals', each time from the function's top
//! (nir_lower_variable_initializers.c:66, :110-119), so the locals' come
//! first. In `main` after inlining:
//!
//! 1. `main`'s locals' initializers and its `const_temp`s
//!    ([`Tx::initializers`]);
//! 2. each global's constant initializer, in declaration order;
//! 3. the `const_temp`s of the global instructions (the inlined function's
//!    locals, in the order made);
//! 4. the global instructions, each `assignment_tmp = K; g =
//!    assignment_tmp;`, in the source's order ([`Tx::global_init`]);
//! 5. the body of `main`.
//!
//! The front end stores the global's initializer at the top of `main` in
//! that order; [`glsl_const::fold`] makes its value the constant.

use super::*;
use crate::shaderc::online::ir::{GlslPrecision, LocalId};

/// The globals' constant initializers, in declaration order (the order of
/// their `Origin::GlobalInit` stores): (local, the constant's lanes). The
/// store's value is a constant once [`glsl_const::fold`] folded it; any
/// other is refused.
pub(super) fn global_initializers<'a>(m: &Module<'_>, arena: &Arena<'a>) -> Result<&'a [(u32, [u32; 4])], PassError> {
    let oom = |_| PassError::Mali(MaliError::OutOfScratch);
    let mut out = AVec::new();
    for (i, op) in m.instrs.iter().enumerate() {
        let (Some(Origin::GlobalInit { .. }), &Op::StoreLocal { local, index, src, write_mask }) =
            (m.origin_of(ValueId(i as u32)), op)
        else {
            continue;
        };
        let comps = m.locals.get(local.0 as usize).map_or(0, |d| d.ty.comps);
        let full = (1u8 << comps.clamp(1, 4)) - 1;
        let Some((_, _, b)) = super::int_bool::konst(m, src.val) else {
            return Err(shape("a global's initializer that is no constant (GLSL folds it, ast_to_hir.cpp:4841-4873)"));
        };
        if index.is_some() || write_mask & full != full {
            return Err(shape("a global's initializer of part of a variable"));
        }
        let lanes = src.swizzle.map(|c| b[usize::from(c & 3)] as u32);
        out.push(arena, (local.0, lanes)).map_err(oom)?;
    }
    Ok(out.into_slice())
}

/// What GLSL drops, marked [`Chain::Dead`] (never made), with `uses`
/// counting only what remains: a value nothing reads, and the values only
/// it reads. ast_to_hir makes no instruction of an expression whose value
/// is not used and that has no effect (the left operands of a comma,
/// ast_to_hir.cpp:2206-2242; an expression statement, :2357-2358): only
/// its assignments and calls are instructions, and do_dead_code
/// (opt_dead_code.cpp, in `do_common_optimization`) removes the
/// assignments to a variable nothing reads, as a constructor's or a call's
/// temporary. So a compiler temporary nothing else reads is dropped with
/// its stores. A constant is made where it is read ([`Tx::value`]): one
/// nothing reads makes nothing already. A local of the source nothing
/// reads then loses its assignments, and its initializer's leaves an
/// `assignment_tmp` ([`Tx::unread_init`]).
pub(super) fn dropped(
    m: &Module<'_>,
    k: &[super::super::glsl_const::K],
    roles: &[super::user_calls::Role],
    uses: &mut [u16],
    chain: &mut [Chain],
    arena: &Arena<'_>,
) -> Result<(), PassError> {
    let n = m.instrs.len().min(uses.len()).min(chain.len());
    let oom = |_| PassError::Mali(MaliError::OutOfScratch);
    let cond = arena.alloc_filled(n, false).map_err(oom)?;
    for x in m.nodes {
        if let Node::If { cond: c, then_, else_ } = *x {
            /* an `if` GLSL replaces by a branch or removes has no
             * condition left */
            if super::cf::folded_cond(k, c)?.is_some() || super::cf::removed_if(m, k, then_, else_, 0)? {
                continue;
            }
            if let Some(f) = cond.get_mut(c.val.0 as usize) {
                *f = true;
            }
        }
    }
    /* the branch an `if` of a constant condition does not take is gone
     * before dead code runs (do_if_simplification first,
     * glsl_parser_extras.cpp:2597-2600): what only it reads is dead */
    let gone = arena.alloc_filled(n, false).map_err(oom)?;
    not_taken(m, k, m.nodes_of(m.body), false, gone, 0)?;
    for i in 0..n {
        if !gone[i] {
            continue;
        }
        chain[i] = Chain::Dead;
        m.instrs[i].for_each_src(|s| {
            if let Some(u) = uses.get_mut(s.val.0 as usize) {
                *u = u.saturating_sub(1);
            }
        });
    }
    /* nothing that remains reads what is gone */
    for i in 0..n {
        if gone[i] {
            uses[i] = 0;
        }
    }
    /* each local's reads that remain */
    let reads = arena.alloc_filled(m.locals.len(), 0u32).map_err(oom)?;
    for (i, op) in m.instrs[..n].iter().enumerate() {
        if gone[i] {
            continue;
        }
        if let Op::LoadLocal { local, .. } = *op {
            if let Some(r) = reads.get_mut(local.0 as usize) {
                *r += 1;
            }
        }
    }
    /* readers come after their operands but where GLSL's passes moved
     * one: again until nothing changes. An r-value is no instruction:
     * its reads never were */
    let mut changed = true;
    while changed {
        changed = false;
        for i in (0..n).rev() {
            let op = m.instrs[i];
            let value = !matches!(
                op,
                Op::StoreOutput { .. }
                    | Op::StoreLocal { .. }
                    | Op::Discard
                    | Op::ConstF32(_)
                    | Op::ConstI32(_)
                    | Op::ConstBool(_)
            );
            if chain[i] == Chain::Dead || !value || uses[i] != 0 || cond[i] {
                continue;
            }
            chain[i] = Chain::Dead;
            op.for_each_src(|s| {
                if let Some(u) = uses.get_mut(s.val.0 as usize) {
                    *u = u.saturating_sub(1);
                }
            });
            if let Op::LoadLocal { local, .. } = op {
                if let Some(r) = reads.get_mut(local.0 as usize) {
                    *r = r.saturating_sub(1);
                }
            }
            changed = true;
        }
    }
    /* a variable nothing reads now, a compiler temporary or a local of
     * the source: GLSL's dead code removes its assignments and its
     * declaration; it counts the references once, before it removes any,
     * so what those assignments read stays (opt_dead_code.cpp:46-120). A
     * declaration's initializer is `assignment_tmp = e; x =
     * assignment_tmp;` (ast_to_hir.cpp:1083-1092): the first stays
     * ([`Chain::InitTmp`]). A global's instructions are not in a
     * function: kept. */
    unread_matrices(m, reads, roles, chain);
    for (l, d) in m.locals.iter().enumerate().skip(usize::from(m.global_locals)) {
        /* a matrix's column is no variable of its own (locals.rs); a
         * call's variable is NIR's or one the call writes, no GLSL
         * assignment dead code removes (user_calls.rs) */
        if reads.get(l) != Some(&0)
            || roles.get(l).is_some_and(|r| *r != super::user_calls::Role::None)
            || super::locals::shadowed_output(m, l).is_some()
            || super::locals::matrix_local(m, l).is_some()
        {
            continue;
        }
        /* a slot of an array or structure (aggregates.rs) is no variable
         * of its own: GLSL's variable is the whole, read when any slot is */
        if let Some(s) = super::aggregates::local_slot(m, l) {
            let read = (0..m.locals.len()).any(|k| {
                reads.get(k).is_some_and(|&r| r > 0)
                    && super::aggregates::local_slot(m, k).is_some_and(|x| x.holder == s.holder)
            });
            /* a `const` structure GLSL reads nowhere: its stores are dead
             * already (aggregates.rs `const_structures`) */
            /* nor one no instruction writes either (a `const` matrix whose
             * reads and stores glsl_const.rs folded away): nothing of it
             * is built */
            let written =
                m.instrs.iter().any(|op| matches!(*op, Op::StoreLocal { local, .. } if local.0 as usize == l));
            if read || !written || stores_dead(m, chain, l) {
                continue;
            }
            return Err(shape("a local of several slots nothing reads (GLSL's dead code removes it)"));
        }
        for i in 0..n {
            let Op::StoreLocal { local, index, src, .. } = m.instrs[i] else { continue };
            if local.0 as usize != l {
                continue;
            }
            if index.is_some() {
                return Err(shape("a local of several slots nothing reads (GLSL's dead code removes it)"));
            }
            if !d.name.is_empty() && matches!(m.origin_of(ValueId(i as u32)), Some(Origin::Init { .. })) {
                chain[i] = Chain::InitTmp;
                continue;
            }
            /* a compiler temporary nothing reads (an expression
             * statement's constructor temporary, `bvec3(1, a < exp2(x),
             * y);`) of a tree of built-ins' calls: the calls' bodies are
             * inlined as assignments to temporaries nothing else reads
             * (lower_builtins.cpp:53-65), which go with it (deqp_sncf2_*,
             * tests/mali_snir_sncf2.rs). So too a local of the source
             * (`a = atan(b).qtps;`): dead code removes its assignment,
             * then the inlined body's, and a look-up is an r-value
             * (tests/mali_snir_stmt_misc.rs) */
            let pure = {
                let seen = arena.alloc_filled(m.instrs.len(), 0u8).map_err(oom)?;
                let pure = builtin_tree(m, src.val, 0, seen);
                // SAFETY: made here, read by the call above alone.
                unsafe { arena.give_back(&*seen) };
                pure
            };
            if !pure {
                return Err(shape(
                    "an assignment to a variable nothing reads, of a call (GLSL keeps its instructions)",
                ));
            }
            chain[i] = Chain::Dead;
            drop_tree(m, uses, chain, &cond[..], src.val);
            /* its reads of a 16-bit variable at 32 bits leave their
             * `lowerp` statements ([`Tx::dead_lowerp`]) */
            mark_wide_reads(m, src.val, chain, 0);
        }
    }
    // SAFETY: the three tables were made here, and `uses` and `chain`, all
    // that is returned, hold plain values.
    unsafe {
        arena.give_back(&*reads);
        arena.give_back(&*gone);
        arena.give_back(&*cond);
    }
    Ok(())
}

/// The matrix locals of `main` nothing reads (`reads`, by local) whose one
/// assignment is a declaration's initializer of constants: dead code
/// removes the local and `a = assignment_tmp`, and `assignment_tmp =
/// constant` stays, as a vector's does ([`Chain::InitTmp`], [`dropped`];
/// [`Tx::unread_matrix_init`]). `const mat3 a = mat3(3.0) * mat3(4.0);`
/// whose reads GLSL folded
/// (constant_expressions.operators.math_mat_*). Any other such local
/// stays for locals.rs `matrices` to refuse.
fn unread_matrices(m: &Module<'_>, reads: &[u32], roles: &[super::user_calls::Role], chain: &mut [Chain]) {
    for i in 0..m.instrs.len() {
        let Some(x) = super::mat_ctor::declaration(m, i) else { continue };
        let columns = x.base..x.base + usize::from(x.cols);
        let unread = columns.clone().all(|l| {
            reads.get(l) == Some(&0)
                && roles.get(l).is_none_or(|r| *r == super::user_calls::Role::None)
                && super::locals::shadowed_output(m, l).is_none()
        });
        let stores = m
            .instrs
            .iter()
            .filter(|op| matches!(**op, Op::StoreLocal { local, .. } if columns.contains(&(local.0 as usize))))
            .count();
        if unread && stores == usize::from(x.cols) && super::locals::local_constant(m, i, x.cols).is_some() {
            chain[i..i + usize::from(x.cols)].fill(Chain::InitTmp);
        }
    }
}

/// Whether local `l` is stored and every store to it is [`Chain::Dead`].
fn stores_dead(m: &Module<'_>, chain: &[Chain], l: usize) -> bool {
    let mut any = false;
    for (i, op) in m.instrs.iter().enumerate() {
        if matches!(*op, Op::StoreLocal { local, .. } if local.0 as usize == l) {
            if chain.get(i) != Some(&Chain::Dead) {
                return false;
            }
            any = true;
        }
    }
    any
}

/// Marks in `gone` the instructions of `nodes` that are in the branch an
/// `if` of a constant condition does not take (cf.rs `folded_cond`), all
/// of them when `all`.
fn not_taken(
    m: &Module<'_>,
    k: &[super::super::glsl_const::K],
    nodes: &[Node],
    all: bool,
    gone: &mut [bool],
    depth: u32,
) -> Result<(), PassError> {
    if depth > 64 {
        return Err(shape("control flow nested deeper than 64"));
    }
    for node in nodes {
        match *node {
            Node::Instr(id) => {
                if let Some(g) = gone.get_mut(id.0 as usize) {
                    *g |= all;
                }
            }
            Node::If { cond, then_, else_ } => {
                let taken = if all { None } else { super::cf::folded_cond(k, cond)? };
                let (t, e) = match taken {
                    Some(true) => (all, true),
                    Some(false) => (true, all),
                    None => (all, all),
                };
                not_taken(m, k, m.nodes_of(then_), t, gone, depth + 1)?;
                not_taken(m, k, m.nodes_of(else_), e, gone, depth + 1)?;
            }
            Node::Loop { body, .. } => not_taken(m, k, m.nodes_of(body), all, gone, depth + 1)?,
            _ => {}
        }
    }
    Ok(())
}

/// The value `v` is a GLSL r-value of no instruction of its own: no call
/// (an `ir_call`, a built-in's too). A constructor's temporary it reads
/// is a variable of its own, which stays.
fn rvalue(m: &Module<'_>, v: ValueId, depth: u32) -> bool {
    if depth > 64 || matches!(m.origin_of(v), Some(Origin::Builtin { .. } | Origin::Step)) {
        return false;
    }
    match m.def(v) {
        Some(Op::ConstF32(_) | Op::ConstI32(_) | Op::ConstBool(_) | Op::LoadInput { .. } | Op::LoadUniform { .. }) => {
            true
        }
        Some(Op::LoadLocal { .. }) => true,
        Some(&Op::Alu(a, s)) => s[..a.arity()].iter().all(|x| rvalue(m, x.val, depth + 1)),
        _ => false,
    }
}

/// The value `v` is a tree of operations, built-ins' calls among them,
/// whose leaves are r-values ([`rvalue`]): nothing in it but GLSL
/// expressions and the inlined bodies of built-ins, no effect. A body
/// shares values among its steps: `seen` holds each value's verdict once
/// found (0 not yet, 1 yes, 2 no).
fn builtin_tree(m: &Module<'_>, v: ValueId, depth: u32, seen: &mut [u8]) -> bool {
    match seen.get(v.0 as usize) {
        Some(1) => return true,
        Some(2) | None => return false,
        _ => {}
    }
    let ok = depth <= 64
        && match m.def(v) {
            Some(&Op::Alu(a, s)) => s[..a.arity()].iter().all(|x| builtin_tree(m, x.val, depth + 1, seen)),
            /* a look-up is an r-value, `ir_texture`: no effect */
            Some(op @ (Op::Tex { .. } | Op::TexSize { .. })) => {
                let mut ok = true;
                op.for_each_src(|x| ok &= builtin_tree(m, x.val, depth + 1, seen));
                ok
            }
            _ => rvalue(m, v, depth),
        };
    seen[v.0 as usize] = if ok { 1 } else { 2 };
    ok
}

/// Marks [`Chain::DeadLowerp`] each read in the tree `v` of a 16-bit
/// variable (a mediump local or constructor temporary, or a mediump float
/// uniform) by a 32-bit operation: lower_variables_visitor's `lowerp` of
/// that read (lower_precision.cpp:1257-1290).
fn mark_wide_reads(m: &Module<'_>, v: ValueId, chain: &mut [Chain], depth: u32) {
    let Some(&Op::Alu(a, s)) = m.def(v) else { return };
    if depth > 64 {
        return;
    }
    for x in &s[..a.arity()] {
        let half = match m.def(x.val) {
            Some(&Op::LoadLocal { local, index: None, .. }) => m.local_prec_of(local) == Prec::Medium,
            Some(Op::LoadUniform { .. }) => mediump_var(m, x.val),
            _ => false,
        };
        if half && m.prec_of(v) != Prec::Medium {
            if let Some(c) = chain.get_mut(x.val.0 as usize) {
                *c = Chain::DeadLowerp;
            }
        }
        mark_wide_reads(m, x.val, chain, depth + 1);
    }
}

/// The right-hand side `v` of an assignment GLSL removes: each value only
/// it reads is [`Chain::Dead`] too.
fn drop_tree(m: &Module<'_>, uses: &mut [u16], chain: &mut [Chain], cond: &[bool], v: ValueId) {
    let i = v.0 as usize;
    let Some(u) = uses.get_mut(i) else { return };
    *u = u.saturating_sub(1);
    if *u != 0 || cond.get(i) == Some(&true) || chain.get(i) == Some(&Chain::Dead) || int_bool::is_konst(m, v) {
        return;
    }
    chain[i] = Chain::Dead;
    match m.def(v) {
        Some(&Op::Alu(a, s)) => {
            for x in &s[..a.arity()] {
                drop_tree(m, uses, chain, cond, x.val);
            }
        }
        Some(op @ (Op::Tex { .. } | Op::TexSize { .. })) => op.for_each_src(|x| drop_tree(m, uses, chain, cond, x.val)),
        _ => {}
    }
}

/// The reads before `x++` or `x--` of its value (`Origin::PostCopy`), but
/// one GLSL drops (`x++;`, whose copy dead code removes):
/// [`Chain::PostCopy`]. Only a read of a whole local of one slot.
pub(super) fn post_copies(m: &Module<'_>, chain: &mut [Chain]) -> Result<(), PassError> {
    for (i, op) in m.instrs.iter().enumerate() {
        if m.origin_of(ValueId(i as u32)) != Some(Origin::PostCopy) || chain.get(i) == Some(&Chain::Dead) {
            continue;
        }
        let ok = matches!(*op, Op::LoadLocal { local, index: None, .. }
            if super::locals::matrix_local(m, local.0 as usize).is_none());
        if !ok || chain[i] != Chain::No {
            return Err(shape("the value of x++ or x-- of an element or a matrix (not built)"));
        }
        chain[i] = Chain::PostCopy;
    }
    Ok(())
}

/// The assignments whose value the source reads (`a = b *= c`,
/// `(x = y) + z`; `Origin::AssignValue` on the read): the store before such a read
/// is [`Chain::AssignTmp`]. A read GLSL drops (a comma's left side) is
/// none: GLSL grafts the temporary read once into the assignment. Only a
/// whole store to a local of one slot is built; any other is refused.
pub(super) fn assign_values(m: &Module<'_>, chain: &mut [Chain]) -> Result<(), PassError> {
    for (i, op) in m.instrs.iter().enumerate() {
        if m.origin_of(ValueId(i as u32)) != Some(Origin::AssignValue) || chain.get(i) == Some(&Chain::Dead) {
            continue;
        }
        let Op::LoadLocal { local, index: None, .. } = *op else {
            return Err(shape("an assignment used as a value of an element or another variable (not built)"));
        };
        let Some(s) = (0..i).rev().find(|&j| matches!(m.instrs[j], Op::StoreLocal { local: l, .. } if l == local))
        else {
            return Err(shape("an assignment used as a value with no store"));
        };
        let Op::StoreLocal { index: None, write_mask, .. } = m.instrs[s] else {
            return Err(shape("an assignment used as a value of an element (not built)"));
        };
        let d = m.locals.get(local.0 as usize).ok_or(shape("a local with no declaration"))?;
        let full = (1u8 << d.ty.comps.clamp(1, 4)) - 1;
        if write_mask & full == 0 || super::locals::matrix_local(m, local.0 as usize).is_some() {
            return Err(shape("an assignment used as a value of a matrix (not built)"));
        }
        /* some lanes (`(i.x += i.y) < i.z`): the front end reads the
         * value through the left-hand side's swizzle (lower.rs
         * `assign_value`), so its readers read the written lanes only,
         * which the temporary holds ([`Tx::assign_tmp`]) */
        match chain[s] {
            Chain::No | Chain::AssignTmp => chain[s] = Chain::AssignTmp,
            _ => return Err(shape("an assignment used as a value whose store is made elsewhere")),
        }
    }
    Ok(())
}

/// A read of a 16-bit variable alone as the right-hand side of the store
/// `op` to some lanes of a 32-bit variable of the source:
/// `ir_assignment::set_lhs` (ir.cpp:68-120) wraps the read in swizzles,
/// which make it no lone dereference, so `lower_precision` converts the
/// root above them. The read stays at 16 bits (precision.rs `read_bits`),
/// then come the swizzles, `f2f32` of them and the spread over the
/// written lanes ([`Tx::store_to`]).
pub(super) fn narrow_swizzled_store(m: &Module<'_>, op: &Op) -> bool {
    let half = |l: LocalId| m.local_prec_of(l) == Prec::Medium || half_const(m, l);
    let Op::StoreLocal { local, index: None, src, write_mask } = *op else { return false };
    let Some(d) = m.locals.get(local.0 as usize) else { return false };
    let full = (1u8 << d.ty.comps.clamp(1, 4)) - 1;
    !d.name.is_empty()
        && write_mask & full != full
        && !half(local)
        && matches!(m.def(src.val), Some(&Op::LoadLocal { local: l, .. }) if half(l))
}

/// A value read through a swizzle of a swizzle (`Splat::Chain`): GLSL's
/// two `ir_swizzle`s are two `mov`s (glsl_to_nir.cpp:2623-2628), which
/// the IR composes into one; the front end records the inner one. Built
/// for a variable's read of one reader ([`Tx::inner_swizzle`]) and for a
/// constructor of constants read whole ([`whole_constant`], its inner
/// swizzle the chain's `mid`, [`Tx::value`]). Read through the IR's
/// composed swizzle, as nir_copy_prop and nir_opt_constant_folding compose
/// GLSL's `mov`s: another constant, a computed value of one reader, and a
/// variable's read through two different inner swizzles. A value nothing
/// reads and a value GLSL drops ([`dropped`]) are made by nobody. Refused
/// by name: a value of several readers that is no constant, and an inner
/// swizzle that names a lane twice (the reader's lanes of it are not
/// known). A value [`glsl_const::fold`] folded is its constant (the fold
/// drops the mark).
pub(super) fn chains(m: &Module<'_>, uses: &[u16], chain: &[Chain]) -> Result<(), PassError> {
    for i in 0..m.instrs.len() {
        let v = ValueId(i as u32);
        let Some(Splat::Chain { .. }) = m.splat_of(v) else { continue };
        /* a value nothing reads (an expression statement, `v.wzyx.xy;`):
         * GLSL emits no instruction of an expression statement's r-value
         * (ast_to_hir.cpp `ast_expression_statement::hir`), and what the
         * translation makes of it is dead code */
        if !uses.get(i).is_some_and(|&u| u > 0) {
            continue;
        }
        /* a value GLSL drops ([`dropped`]): made by nobody */
        if chain.get(i) == Some(&Chain::Dead) {
            continue;
        }
        /* a constant: a folded constructor's read through a swizzle is
         * made whole, then the inner `mov` of a swizzle of a swizzle of it,
         * each lane once ([`Tx::value`], `whole_constant`); any other read
         * through two swizzles is glsl_to_nir's two `mov`s of the
         * `ir_constant`, which nir_opt_constant_folding makes one constant
         * of the lanes read, the lanes the IR's composed swizzle reads
         * ([`Tx::value`] makes a constant of them) */
        if int_bool::is_konst(m, v) {
            if whole_constant(m, v).is_some() {
                if let Some((mid, k)) = m.splat_of(v).and_then(Splat::chain_mid) {
                    let mid = &mid[..usize::from(k)];
                    if mid.iter().enumerate().any(|(j, c)| mid[..j].contains(c)) {
                        return Err(shape(
                            "a constant read through a swizzle of a swizzle that names a lane twice (the reader's \
                             lanes are not known)",
                        ));
                    }
                }
            }
            continue;
        }
        if uses.get(i) != Some(&1) {
            return Err(shape("a swizzle of a swizzle (GLSL's two ir_swizzles; the IR composes them)"));
        }
        /* a computed value read once through two swizzles: GLSL's two
         * `mov`s of it, which nir_copy_prop composes into the reader's one
         * swizzle, the IR's composed one */
        let read =
            matches!(m.def(v), Some(Op::LoadUniform { .. } | Op::LoadInput { .. } | Op::LoadLocal { index: None, .. }))
                && matches!(m.origin_of(v), Some(Origin::Plain) | None);
        if !read {
            continue;
        }
        /* a read through two different inner swizzles the record does not
         * hold: read through the IR's composed swizzle, as nir_copy_prop
         * composes the `mov`s ([`Tx::inner_swizzle`] makes none) */
        let Some((lanes, n)) = m.splat_of(v).and_then(Splat::chain_lanes) else {
            continue;
        };
        let lanes = &lanes[..usize::from(n)];
        if lanes.iter().enumerate().any(|(k, c)| lanes[..k].contains(c)) {
            return Err(shape("a swizzle of a swizzle that names a lane twice (the reader's lanes are not known)"));
        }
        /* a third level (`c.zxwy.wzyx.zywx`): its lanes among the first
         * level's, each once */
        if let Some((mid, k)) = m.splat_of(v).and_then(Splat::chain_mid) {
            let mid = &mid[..usize::from(k)];
            if mid.iter().enumerate().any(|(j, c)| mid[..j].contains(c) || !lanes.contains(c)) {
                return Err(shape(
                    "a swizzle of a swizzle of a swizzle that names a lane twice (the reader's lanes are not known)",
                ));
            }
        }
    }
    Ok(())
}

/// The width of the vector `ir_constant` the constant `v` is, when the
/// front end recorded it ([`Splat::Chain`] of its own lanes in order: a
/// constructor of constants read through a swizzle). Read through a
/// swizzle of a swizzle, the chain's `mid` is the inner swizzle, a `mov`
/// of the whole constant ([`Tx::inner_swizzle`]).
pub(super) fn whole_constant(m: &Module<'_>, v: ValueId) -> Option<u8> {
    let (lanes, n) = m.splat_of(v)?.chain_lanes()?;
    lanes[..usize::from(n)].iter().enumerate().all(|(k, &c)| usize::from(c) == k).then_some(n)
}

/// A read of a one-lane mediump or lowp float variable stored at 32 bits
/// that the precision table puts in a 16-bit tree no 16-bit operation or
/// 16-bit variable reads (`float(b)` of a mediump `b`: the front end's scan takes the
/// constructor for an operation): ast_function.cpp makes no operation of
/// a constructor of one scalar of its own type, and a lone dereference is
/// not lowered (lower_precision.cpp:837-843). A one-lane variable has no
/// swizzle in ES, which would be lowered. When each reader of such a read
/// is a 32-bit operation, a store (`g = float(g);` of a mediump output) or
/// a look-up (its bias or level, an argument read at 32 bits,
/// lower_precision.cpp leaves an `ir_texture`'s parameters alone), the
/// read is GLSL's 32-bit dereference: the returned table is `m`'s with it
/// High (None when there is none). A read of another reader is refused by
/// name.
pub(super) fn lone_medium_reads<'a>(m: &Module<'a>, arena: &Arena<'a>) -> Result<Option<&'a [Prec]>, PassError> {
    /* of every value, what its readers are: one walk of them */
    const READ: u8 = 1;
    const NOT_PLAIN: u8 = 2;
    const SIXTEEN: u8 = 4;
    let mark = arena.used();
    let readers = arena.alloc_filled(m.instrs.len(), 0u8).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
    for (r, op) in m.instrs.iter().enumerate() {
        /* a look-up reads its arguments at 32 bits (from_ir/tex.rs
         * `argument`): the bias or level `float(p)` is the lone
         * dereference */
        let plain = matches!(op, Op::Alu(..) | Op::StoreLocal { .. } | Op::StoreOutput { .. } | Op::Tex { .. });
        let sixteen = match *op {
            Op::Alu(..) => m.prec_of(ValueId(r as u32)) == Prec::Medium,
            /* a 16-bit variable, or a lane of a constructor's
             * temporary: the constructor's `ir_swizzle` is
             * lowered ([`lone_ctor_read`]) */
            Op::StoreLocal { local, write_mask, .. } => {
                m.local_prec_of(local) == Prec::Medium
                    || half_const(m, local)
                    || m.locals.get(local.0 as usize).is_some_and(|d| {
                        let full = (1u8 << d.ty.comps.clamp(1, 4)) - 1;
                        d.name.is_empty() && write_mask & full != full
                    })
            }
            _ => false,
        };
        let of = READ | if plain { 0 } else { NOT_PLAIN } | if sixteen { SIXTEEN } else { 0 };
        op.for_each_src(|s| {
            if let Some(x) = readers.get_mut(s.val.0 as usize) {
                *x |= of;
            }
        });
    }
    let mut high: Option<&'a mut [Prec]> = None;
    for (i, op) in m.instrs.iter().enumerate() {
        let v = ValueId(i as u32);
        let one = match *op {
            Op::LoadInput { slot, .. } => m.inputs.iter().any(|d| d.slot() == slot && d.gl_type == 0x1406),
            Op::LoadLocal { local, index: None, .. } => {
                m.locals.get(local.0 as usize).is_some_and(|d| {
                    !d.name.is_empty() && d.ty.scalar == ScalarType::F32 && d.ty.comps == 1 && d.array_len <= 1
                }) && m.local_prec_of(local) != Prec::Medium
                    && !half_const(m, local)
            }
            _ => false,
        };
        /* a constructor of one scalar is an `ir_swizzle` of it, which is
         * lowered (`Splat::Ctor`, ast_function.cpp:1526-1530) */
        if !one || m.prec_of(v) != Prec::Medium || m.splat_of(v) == Some(Splat::Ctor) {
            continue;
        }
        let of = readers[i];
        let (read, plain, sixteen) = (of & READ != 0, of & NOT_PLAIN == 0, of & SIXTEEN != 0);
        /* a read nothing reads is made by nobody (an array varying's
         * element the front end reads beside the one read) */
        if read && !sixteen && !plain {
            return Err(shape(
                "a mediump variable of one lane read alone at 32 bits (float(b): GLSL's lone dereference, which \
                 lower_precision does not lower; the precision table has it in a tree)",
            ));
        }
        if read && !sixteen {
            let t = match high.take() {
                Some(t) => t,
                None => arena.alloc_copy(m.prec).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?,
            };
            if let Some(p) = t.get_mut(i) {
                *p = Prec::High;
            }
            high = Some(t);
        }
    }
    // SAFETY: `readers` was made here and is not read again; of what was
    // allocated since `mark` only `high` is, which `keep_only` replaces.
    Ok(unsafe {
        arena.give_back(&*readers);
        high.map(|t| arena.keep_only(mark, t))
    })
}

/// The read `v` of a mediump or lowp float variable stored at 32 bits is
/// the whole right-hand side of a store to a vector constructor's 32-bit
/// temporary: `emit_inline_vector_constructor` assigns `ir_swizzle(arg)`
/// (ast_function.cpp:1621-1626), which is no lone dereference, so
/// `lower_precision` lowers it (lower_precision.cpp:837-856): `f2fmp` of
/// the read, the swizzle at 16 bits, and `f2f32` of the root, which the
/// store makes ([`Tx::convert_rhs`]). The front end's precision table has
/// the read at 32 bits.
pub(super) fn lone_ctor_read(m: &Module<'_>, v: ValueId) -> bool {
    if m.prec_of(v) == Prec::Medium || !medium_read(m, v) {
        return false;
    }
    let mut stored = false;
    let mut other = false;
    for op in m.instrs {
        match *op {
            Op::StoreLocal { local, index: None, src, write_mask } if src.val == v => {
                /* a constructor's lane: some of the temporary's lanes */
                let temp = m.locals.get(local.0 as usize).is_some_and(|d| {
                    d.name.is_empty()
                        && write_mask & ((1 << d.ty.comps.clamp(1, 4)) - 1) != (1 << d.ty.comps.clamp(1, 4)) - 1
                });
                stored |= temp && m.local_prec_of(local) != Prec::Medium;
                other |= !temp || m.local_prec_of(local) == Prec::Medium;
            }
            _ => op.for_each_src(|s| other |= s.val == v),
        }
    }
    stored && !other
}

/// The local `l` is a mediump or lowp float `const` (a local's or a
/// global's) that the front end stores at 32 bits (lower.rs `declare_var`:
/// where ast_to_hir folds a read of it, the read is the 32-bit constant).
/// `lower_variables_visitor` lowers the variable all the same
/// (lower_precision.cpp:1018-1060): its stores and reads are 16-bit ones.
pub(super) fn half_const(m: &Module<'_>, l: LocalId) -> bool {
    let Some(d) = m.locals.get(l.0 as usize) else { return false };
    if d.name.is_empty() || d.ty.scalar != ScalarType::F32 || m.local_prec_of(l) == Prec::Medium {
        return false;
    }
    if !matches!(m.local_word_of(l), Some(GlslPrecision::Medium | GlslPrecision::Low)) {
        return false;
    }
    m.instrs.iter().enumerate().any(|(i, op)| {
        matches!(*op, Op::StoreLocal { local, .. } if local == l)
            && matches!(
                m.origin_of(ValueId(i as u32)),
                Some(
                    Origin::Init { konst: true }
                        | Origin::GlobalInit { konst: true }
                        | Origin::Column { konst: true, .. }
                )
            )
    })
}

/// The value `v` reads a float variable declared mediump or lowp, or an
/// element of one: an input, an output (the front end reads it through a
/// local of its name), a uniform or a local.
pub(super) fn mediump_var(m: &Module<'_>, v: ValueId) -> bool {
    let word = match m.def(v) {
        Some(&Op::LoadInput { slot, .. }) => m
            .inputs
            .iter()
            .find(|d| d.slot() == slot)
            .filter(|d| vars::float_type(d.gl_type).is_some())
            .map(|d| d.precision),
        /* an element has its array's precision, whatever the index
         * (visit_enter(ir_dereference_array), lower_precision.cpp:374-383) */
        Some(&(Op::LoadUniform { dword_off: at, .. } | Op::LoadUniformIdx { base_dw: at, .. })) => {
            vars::uniform_at(m, at)
                .filter(|&(u, _)| vars::float_type(m.uniforms[u].gl_type).is_some())
                .and_then(|(u, _)| m.uniform_word_of(u))
        }
        /* a run-time index's select: one of its elements */
        Some(&Op::Alu(AluOp::Bcsel, s)) if m.origin_of(v) == Some(Origin::Index) => return mediump_var(m, s[1].val),
        Some(&Op::LoadLocal { local, index: None, .. }) => match super::locals::shadowed_output(m, local.0 as usize) {
            Some(slot) => m
                .outputs
                .iter()
                .find(|d| d.slot() == slot)
                .filter(|d| vars::float_type(d.gl_type).is_some())
                .map(|d| d.precision),
            None => m
                .locals
                .get(local.0 as usize)
                .filter(|d| d.ty.scalar == ScalarType::F32 && !d.name.is_empty())
                .and_then(|_| m.local_word_of(local)),
        },
        _ => None,
    };
    matches!(word, Some(GlslPrecision::Medium | GlslPrecision::Low))
}

/// The value `v` reads a float variable declared mediump or lowp that is
/// stored at 32 bits (an input, or a local `lower_precision` keeps).
fn medium_read(m: &Module<'_>, v: ValueId) -> bool {
    let word = match m.def(v) {
        Some(&Op::LoadInput { slot, .. }) => m
            .inputs
            .iter()
            .find(|d| d.slot() == slot)
            .filter(|d| vars::float_type(d.gl_type).is_some())
            .map(|d| d.precision),
        /* a float member of a structure has its own qualifier
         * (`ir_dereference_record::precision`), its variable 32-bit
         * storage (lower_precision.cpp:1018-1060 takes no structure) */
        Some(&Op::LoadLocal { local, index: None, .. }) if super::aggregates::in_structure(m, local) => m
            .locals
            .get(local.0 as usize)
            .filter(|d| d.ty.scalar == ScalarType::F32)
            .and_then(|_| super::aggregates::member_word(m, local)),
        /* a mediump local or uniform is stored at 16 bits, and its read
         * at 32 bits is the `f2f32` (precision.rs `narrow_read`) */
        Some(&Op::LoadLocal { local, .. }) => m
            .locals
            .get(local.0 as usize)
            .filter(|d| d.ty.scalar == ScalarType::F32 && !d.name.is_empty() && m.local_prec_of(local) != Prec::Medium)
            .and_then(|_| m.local_word_of(local)),
        _ => None,
    };
    matches!(word, Some(GlslPrecision::Medium | GlslPrecision::Low))
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The initializer's store `v` of a local nothing reads: GLSL removes
    /// the local and `x = assignment_tmp`, and `assignment_tmp = e`
    /// remains (ast_to_hir.cpp:1083-1092, opt_dead_code.cpp:46-120). The
    /// temporary's type is the right-hand side's, its precision as
    /// `find_lowerable_rvalues_visitor::visit_leave(ir_assignment)` gives a
    /// compiler temporary (lower_precision.cpp:593-606): none for a
    /// constant, mediump (and 16 bits, the store converting) for a lowered
    /// tree or a read of a mediump variable (`find_lowerable_rvalues`
    /// takes a lone dereference too, :349-371), else highp.
    pub(super) fn unread_init(&mut self, v: ValueId) -> Result<(), PassError> {
        let m = self.m;

        let Some(&Op::StoreLocal { local, src, .. }) = m.def(v) else {
            return Err(shape("a local's initializer that is no store"));
        };
        let d = m.locals.get(local.0 as usize).ok_or(shape("a local with no declaration"))?;
        let comps = d.ty.comps.clamp(1, 4);
        let tmp = self.assignment_tmp("assignment_tmp", int_bool::local_base(d.ty.scalar), comps, src.val)?;
        let var = self.local_var(local.0 as usize)?;
        if self.var_bits(tmp) != 16 || self.var_bits(var) != 32 {
            return self.store(tmp, comps, src, (1 << comps) - 1, false);
        }
        /* a 16-bit temporary of a 32-bit local: `x = assignment_tmp` reads
         * it through lower_variables_visitor's `lowerp = f2f32(
         * assignment_tmp)` (lower_precision.cpp:1257-1290), into which
         * tree grafting moves the temporary's right-hand side; dead code
         * then removes `x = lowerp`, and `lowerp = f2f32(e)` remains */
        let lowerp = self.var(mode::FUNCTION_TEMP, comps, 1, 0, 0, -1, "lowerp")?;
        let deref = self.lhs(lowerp)?;
        let (def, swz) = self.lanes(src, comps, (1 << comps) - 1)?;
        let rhs = self.rhs(src.val, def, &swz[..usize::from(comps)])?;
        let rhs = self.convert_rhs(rhs, 16)?;
        let wide = self.convert_rhs(rhs, 32)?;
        self.store_deref(deref, wide, comps, (1 << comps) - 1)?;
        self.end_statement()
    }

    /// An `assignment_tmp` (or another compiler temporary `name`) of
    /// `comps` lanes of `base` for the right-hand
    /// side `rhs`, its precision as `find_lowerable_rvalues_visitor::
    /// visit_leave(ir_assignment)` gives a compiler temporary
    /// (lower_precision.cpp:593-606): none for a constant, mediump (and 16
    /// bits, the store converting) for a lowered tree or a read of a
    /// mediump variable (`find_lowerable_rvalues` takes a lone dereference
    /// too, :349-371), else highp.
    fn assignment_tmp(&mut self, name: &'a str, base: BaseType, comps: u8, rhs: ValueId) -> Result<VarId, PassError> {
        let m = self.m;
        let (base, precision) = if int_bool::is_konst(m, rhs) {
            (base, 0)
        } else if base == BaseType::Float && (self.lowerable_rvalue(rhs) || mediump_var(m, rhs)) {
            (BaseType::Float16, GlslPrecision::Medium as u8)
        } else {
            (base, GlslPrecision::High as u8)
        };
        Ok(self.b.sh.var_create(Var {
            mode: mode::FUNCTION_TEMP,
            ty: Type::vec(base, comps),
            precision,
            location: -1,
            location_frac: 0,
            driver_location: 0,
            interpolation: 0,
            centroid: false,
            name,
        })?)
    }

    /// The store `v` of an assignment whose value is read
    /// ([`assign_values`]): `do_assignment` with an r-value
    /// (ast_to_hir.cpp:1083-1092), `assignment_tmp = e; x =
    /// assignment_tmp;`, the temporary kept for the read
    /// ([`Tx::assign_value_read`]). GLSL grafts no temporary read twice.
    pub(super) fn assign_tmp(&mut self, v: ValueId) -> Result<(), PassError> {
        let m = self.m;
        let Some(&Op::StoreLocal { local, src, write_mask, .. }) = m.def(v) else {
            return Err(shape("an assignment used as a value that is no store"));
        };
        let d = m.locals.get(local.0 as usize).ok_or(shape("a local with no declaration"))?;
        /* a slot of an array or structure (`x[2] = x[3] = 0.0`): the
         * left-hand side is its chain (aggregates.rs), made after the
         * temporary's store as for a variable */
        let slot = super::aggregates::local_slot(m, local.0 as usize);
        let var = match slot {
            Some(_) => VarId::NONE,
            None => self.local_var(local.0 as usize)?,
        };
        let comps = if slot.is_some() { d.ty.comps } else { self.b.sh.var(var).ty.vec };
        let full = (1u8 << comps) - 1;
        if write_mask & full != full {
            return self.assign_tmp_lanes(v, var, slot, d.ty, write_mask & full, src);
        }
        let tmp = self.assignment_tmp("assignment_tmp", int_bool::local_base(d.ty.scalar), comps, src.val)?;
        self.store(tmp, comps, src, full, false)?;
        let (deref, bits) = self.assigned_deref(v, var, slot)?;
        let d = self.b.deref_var(tmp)?;
        let value = self.load_deref(d, comps)?;
        let value = self.convert_rhs(value, bits)?;
        self.store_deref(deref, value, comps, full)?;
        self.end_statement()?;
        self.set_flat(v.0 as usize, tmp)?;
        Ok(())
    }

    /// The left-hand side of the store `v` and its bits: the slot `slot` of
    /// an array or structure, or the variable `var`.
    fn assigned_deref(
        &mut self,
        v: ValueId,
        var: VarId,
        slot: Option<super::aggregates::Slot>,
    ) -> Result<(DefId, u8), PassError> {
        match slot {
            Some(s) => {
                let at = self.statement_start();
                let deref = self.at(at, |t| t.store_slot_deref(v, s))?.0;
                Ok((deref, self.deref_bits(deref)))
            }
            None => Ok((self.lhs(var)?, self.var_bits(var))),
        }
    }

    /// [`Tx::assign_tmp`] of a store to some lanes `mask` of `var`, or of
    /// the slot `slot` of the type `ty` (`x = (s.p.x = k)`)
    /// (`i.x += i.y` read as a value): the temporary is of the written
    /// lanes (the right-hand side's type, ast_to_hir.cpp `do_assignment`),
    /// and `x.lanes = assignment_tmp` is no copy: `ir_assignment::set_lhs`
    /// (ir.cpp:68-120) wraps the temporary's read in a swizzle to the
    /// variable's width and one back to the written lanes, which
    /// glsl_to_nir spreads over the write mask (glsl_to_nir.cpp
    /// `visit(ir_assignment)`), as any store through a swizzled left-hand
    /// side ([`Tx::store_to`]).
    fn assign_tmp_lanes(
        &mut self,
        v: ValueId,
        var: VarId,
        slot: Option<super::aggregates::Slot>,
        ty: crate::shaderc::online::ir::Type,
        mask: u8,
        src: Src,
    ) -> Result<(), PassError> {
        let comps = if slot.is_some() { ty.comps } else { self.b.sh.var(var).ty.vec };
        let n = mask.count_ones() as u8;
        /* the right-hand side's written lanes, packed */
        let mut packed = src;
        let mut spread = [0u8; 4];
        let mut written = [0u8; 4];
        let mut k = 0usize;
        for c in 0..usize::from(comps) {
            if mask >> c & 1 != 0 {
                packed.swizzle[k] = src.swizzle[c];
                written[k] = c as u8;
                spread[c] = k as u8;
                k += 1;
            }
        }
        let tmp = self.assignment_tmp("assignment_tmp", int_bool::local_base(ty.scalar), n, src.val)?;
        self.store(tmp, n, packed, (1u8 << n) - 1, false)?;
        let (deref, bits) = self.assigned_deref(v, var, slot)?;
        let d = self.b.deref_var(tmp)?;
        let value = self.load_deref(d, n)?;
        let wide = self.swizzle(AluSrc::swz(value, &spread[..usize::from(comps)]), comps)?;
        let value = self.swizzle(AluSrc::swz(wide, &written[..usize::from(n)]), n)?;
        let value = self.convert_rhs(value, bits)?;
        let value = self.swizzle(AluSrc::swz(value, &spread[..usize::from(comps)]), comps)?;
        self.store_deref(deref, value, comps, mask)?;
        self.end_statement()?;
        self.set_flat(v.0 as usize, tmp)?;
        Ok(())
    }

    /// The read `v` of an assignment's value: the assignment's
    /// `assignment_tmp` ([`Tx::assign_tmp`]), the latest store to the
    /// local before it.
    pub(super) fn assign_value_read(&mut self, v: ValueId) -> Result<Val, PassError> {
        let m = self.m;
        let Some(&Op::LoadLocal { local, index: None, .. }) = m.def(v) else {
            return Err(shape("an assignment used as a value that is no local's read"));
        };
        let store = (0..v.0 as usize)
            .rev()
            .find(|&i| matches!(m.instrs[i], Op::StoreLocal { local: l, .. } if l == local))
            .ok_or(shape("an assignment used as a value with no store"))?;
        let tmp = self.flat(store);
        if tmp.is_none() {
            return Err(shape("an assignment used as a value whose store is not made first"));
        }
        let comps = self.b.sh.var(tmp).ty.vec;
        let d = self.b.deref_var(tmp)?;
        /* a store to some lanes: the temporary holds the written lanes,
         * packed ([`Tx::assign_tmp_lanes`]) */
        let mut swz = [0, 1, 2, 3];
        if let Op::StoreLocal { write_mask, .. } = m.instrs[store] {
            let full = (1u8 << m.locals.get(local.0 as usize).map_or(4, |d| d.ty.comps.clamp(1, 4))) - 1;
            if write_mask & full != full {
                let mut k = 0;
                for (c, x) in swz.iter_mut().enumerate() {
                    *x = k;
                    if write_mask >> c & 1 != 0 {
                        k += 1;
                    }
                }
                for x in swz.iter_mut() {
                    *x = (*x).min(comps - 1);
                }
            }
        }
        Ok(Val { def: self.load_deref(d, comps)?, swz })
    }

    /// `x + 1` or `x - 1` of `++` or `--` (the value `v`, of sources `s`):
    /// GLSL's `ir_binop_add` or `ir_binop_sub` of the variable and
    /// `constant_one_for_inc_dec`, a scalar one (ast_to_hir.cpp:1358-1373,
    /// :2018-2024, :2040-2053), which nir_build_alu reads in every lane
    /// (nir_builder.c:115-120). The IR adds a one as wide as the variable,
    /// or its negation ([`operators`] absorbs it). The one is made as any
    /// constant of the operation: at 16 bits in a lowered tree
    /// (precision.rs).
    pub(super) fn inc_dec(&mut self, v: ValueId, s: &mut [Src; 3]) -> Result<NirOp, PassError> {
        let m = self.m;
        let Some(&Op::Alu(a, _)) = m.def(v) else { return Err(shape("an increment that is no operation")) };
        let neg = matches!(m.def(s[1].val), Some(Op::Alu(AluOp::Fneg | AluOp::Ineg, _)));
        if neg {
            s[1] = super::glsl_ir::through(m, s[1]);
        }
        if !int_bool::is_konst(m, s[1].val) {
            return Err(shape("an increment of another form than the front end's"));
        }
        s[1].swizzle = [s[1].swizzle[0]; 4];
        Ok(match (a, neg) {
            (AluOp::Fadd, false) => NirOp::Fadd,
            (AluOp::Fadd, true) => NirOp::Fsub,
            (AluOp::Iadd, false) => NirOp::Iadd,
            (AluOp::Iadd, true) => NirOp::Isub,
            _ => return Err(shape("an increment of another form than the front end's")),
        })
    }

    /// The read `v` of a variable before `x++` or `x--` read as a value:
    /// `_post_incdec_tmp = x;` here (`get_lvalue_copy`, ast_to_hir.cpp
    /// :1104-1118, made before the step, :2058), its precision as for an
    /// `assignment_tmp`; each reader reads the temporary
    /// ([`Tx::post_copy_read`]).
    pub(super) fn post_copy(&mut self, v: ValueId) -> Result<(), PassError> {
        let m = self.m;
        let Some(&op @ Op::LoadLocal { local, index: None, .. }) = m.def(v) else {
            return Err(shape("an increment's value that is no local's read"));
        };
        let d = m.locals.get(local.0 as usize).ok_or(shape("a local with no declaration"))?;
        let var = self.local_var(local.0 as usize)?;
        let comps = self.b.sh.var(var).ty.vec;
        let tmp = self.assignment_tmp("_post_incdec_tmp", int_bool::local_base(d.ty.scalar), comps, v)?;
        let deref = self.lhs(tmp)?;
        let value = self.load(op)?;
        let value = self.convert_rhs(value.def, self.var_bits(tmp))?;
        self.store_deref(deref, value, comps, (1 << comps) - 1)?;
        self.end_statement()?;
        self.set_flat(v.0 as usize, tmp)?;
        Ok(())
    }

    /// The inner `ir_swizzle` of a read `v` through a swizzle of a swizzle
    /// ([`chains`]), of its value `val`: a `mov` of the inner lanes at the
    /// inner width, which the reader's own swizzle then reads
    /// (glsl_to_nir.cpp:2623-2628, one `mov` each). The value's lanes map
    /// to their places in the inner `mov`. A chain of three swizzles has a
    /// second inner `mov` ([`Splat::chain_mid`]) of the first, which the
    /// reader reads.
    pub(super) fn inner_swizzle(&mut self, v: ValueId, val: Val) -> Result<Val, PassError> {
        let Some((lanes, n)) = self.m.splat_of(v).and_then(Splat::chain_lanes) else { return Ok(val) };
        let inner = lanes.map(|c| val.swz[usize::from(c)]);
        let def = self.swizzle(AluSrc::swz(val.def, &inner[..usize::from(n)]), n)?;
        let mut swz = [0u8; 4];
        for (k, &c) in lanes[..usize::from(n)].iter().enumerate() {
            swz[usize::from(c)] = k as u8;
        }
        let Some((mid, k)) = self.m.splat_of(v).and_then(Splat::chain_mid) else { return Ok(Val { def, swz }) };
        /* each lane of the second `mov` read from its place in the first
         * (`chains` holds it there, once) */
        let outer = mid.map(|c| swz[usize::from(c)]);
        let def = self.swizzle(AluSrc::swz(def, &outer[..usize::from(k)]), k)?;
        let mut swz = [0u8; 4];
        for (j, &c) in mid[..usize::from(k)].iter().enumerate() {
            swz[usize::from(c)] = j as u8;
        }
        Ok(Val { def, swz })
    }

    /// A read of `x++`'s value `v`: `_post_incdec_tmp`, where it is read.
    pub(super) fn post_copy_read(&mut self, v: ValueId) -> Result<Val, PassError> {
        let tmp = self.flat(v.0 as usize);
        if tmp.is_none() {
            return Err(shape("an increment's value read before its copy"));
        }
        let comps = self.b.sh.var(tmp).ty.vec;
        let d = self.b.deref_var(tmp)?;
        Ok(Val { def: self.load_deref(d, comps)?, swz: [0, 1, 2, 3] })
    }

    /// The read of a grafted local of `comps` lanes whose right-hand side
    /// is `rhs` (of the IR value `x`), [`Tx::graft_read`] having made
    /// `read` of it: GLSL grafts the right-hand side's tree whole
    /// (opt_tree_grafting.cpp:117-141), so a swizzle of it (`c = u.zw`,
    /// `c = vec2(u.x)`) stays a `mov` under the read's own swizzle
    /// (`c.y`): made as the store would make it ([`Tx::rhs`]), then read
    /// whole. A read `graft_read` converted has its swizzle made already.
    pub(super) fn grafted_rhs(&mut self, x: ValueId, rhs: Val, read: Val, comps: u8) -> Result<Val, PassError> {
        if read.def != rhs.def || read.swz != rhs.swz {
            return Ok(read);
        }
        let lanes = &rhs.swz[..usize::from(comps)];
        let whole =
            self.b.sh.def(rhs.def).comps == comps && lanes.iter().enumerate().all(|(i, &c)| usize::from(c) == i);
        if whole {
            return Ok(read);
        }
        let def = self.rhs(x, rhs.def, lanes)?;
        Ok(Val { def, swz: [0, 1, 2, 3] })
    }

    /// The global instruction of a global's initializer, the store `v`:
    /// `do_assignment` with an r-value (ast_to_hir.cpp:1083-1092), the
    /// folded constant assigned to an `assignment_tmp` of the constant's
    /// type (no precision, ir_var_temporary), and the temporary to the
    /// global.
    pub(super) fn global_init(&mut self, v: ValueId) -> Result<(), PassError> {
        let Some(&Op::StoreLocal { local, .. }) = self.m.def(v) else {
            return Err(shape("a global's initializer that is no store"));
        };
        let &(_, lanes) =
            self.globals.iter().find(|g| g.0 == local.0).ok_or(shape("a global's initializer that is no store"))?;
        let var = self.local_var(local.0 as usize)?;
        let ty = self.b.sh.var(var).ty;
        /* the temporary has the constant's type: a 16-bit global's is a
         * float (lower_precision lowers the variable, not the constant) */
        let ty = if ty.base == BaseType::Float16 { Type { base: BaseType::Float, ..ty } } else { ty };
        let tmp = self.b.sh.var_create(Var {
            mode: mode::FUNCTION_TEMP,
            ty,
            precision: 0,
            location: -1,
            location_frac: 0,
            driver_location: 0,
            interpolation: 0,
            centroid: false,
            name: "assignment_tmp",
        })?;
        let comps = ty.vec;
        let full = (1u8 << comps) - 1;
        /* assignment_tmp = K: the temporary's deref, then the constant's
         * `const_temp` read (glsl_to_nir.cpp:1918-1919, :2833-2847) */
        let deref = self.lhs(tmp)?;
        let k = self.const_temp(ty.base, &lanes.map(u64::from)[..usize::from(comps)])?;
        let d = self.b.deref_var(k)?;
        let value = self.load_deref(d, comps)?;
        self.store_deref(deref, value, comps, full)?;
        self.end_statement()?;
        /* g = assignment_tmp, `f2fmp` of it for a 16-bit global
         * (`lower_variables_visitor`, lower_precision.cpp:1160-1191) */
        let deref = self.lhs(var)?;
        let d = self.b.deref_var(tmp)?;
        let value = self.load_deref(d, comps)?;
        let value = self.convert_rhs(value, self.var_bits(var))?;
        self.store_deref(deref, value, comps, full)?;
        self.end_statement()?;
        /* the constants read so far are the global instructions' */
        self.wrapper_consts = self.consts.len();
        Ok(())
    }
}
