// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_move.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_viewport_transform.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_algebraic.py (the fusion rules)
// Upstream-Copyright: Copyright (C) 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream-Copyright: Copyright (C) 2019 Valve Corporation (nir_opt_move.c)
// Upstream-Copyright: Copyright (C) 2019 Alyssa Rosenzweig (nir_lower_viewport_transform.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The order in which `nir_lower_vars_to_ssa` registers the locals
//! ([`registration_order`]).

use super::*;

/// The order `nir_lower_vars_to_ssa` registers the shader's locals in
/// (`register_variable_uses`, nir_lower_vars_to_ssa.c:501-540: the first
/// `load_deref` or `store_deref` of each variable, in block order), which
/// decides where its phis stand: `nir_phi_builder_finish`
/// (nir_phi_builder.c:296) inserts each variable's phis at the start of
/// their block, variable after variable, so a block's phis are in the
/// **reverse** of this order. Measured on Mesa 26.2.1's per-pass NIR of
/// intloop_loop_nested (`NIR_DEBUG=print`) and the final NIR of
/// intloop_loop_exit, builtin_98, builtin_45, intloop_divnest,
/// intloop_contloops and intloop_loop_nested_vs:
///
/// * A local declared with a constant initialiser (`int i = 0`, `float s
///   = 0.0`, `vec4 c = vec4(0.0)`) is stored at the top of `main` by
///   glsl_to_nir (the GLSL IR `constant_initializer`), before any other
///   instruction, so these locals are registered first. Their order is
///   the GLSL IR's declaration list: each scope's declarations at the
///   scope's head in reverse declaration order (ast_to_hir pushes a
///   declaration at the head of its block), the scopes in program order
///   (main's body, then each nested body as it is entered). loop_nested's
///   nine counters and three vectors come out `i4, c, i3, b, i2, a, i1,
///   res, coords` then the inner `j`s loop by loop.
/// * Every other local is registered at its first reference in program
///   order.
///
/// The index of each local in that order (`u16::MAX` for one never
/// referenced). A loop header's or a join's phis are the referenced
/// locals' in descending index ([`super::super::nir_fs`] `walk_kept_loop`).
pub fn registration_order(m: &Module<'_>) -> [u16; MAX_LOCALS] {
    /* a constant expression: a constant, or an operation of constant
     * expressions (builtin_98's `int last = -1`, the negation of `1`);
     * ast_to_hir folds such an initialiser into the declaration's
     * `constant_initializer`, as it does a literal */
    fn const_expr(m: &Module<'_>, v: ValueId, depth: u32) -> bool {
        match m.def(v) {
            Some(IrOp::ConstF32(_) | IrOp::ConstI32(_) | IrOp::ConstBool(_)) => true,
            Some(&IrOp::Alu(a, s)) if depth < 16 => {
                s[..super::super::nir_fs::ir_arity(a)].iter().all(|x| const_expr(m, x.val, depth + 1))
            }
            _ => false,
        }
    }
    /* per local: the first reference's position in a pre-order walk, the
     * scope (a body's first node) of its first store, whether that store
     * is of a constant */
    let mut first_ref = [u32::MAX; MAX_LOCALS];
    let mut scope = [0u32; MAX_LOCALS];
    let mut konst = [false; MAX_LOCALS];
    /* the scopes in the order they are entered */
    let mut scopes = [u32::MAX; MAX_LOCALS];
    let mut nscopes = 0usize;
    struct Walk<'m, 'a> {
        m: &'m Module<'a>,
        pos: u32,
    }
    fn enter(scopes: &mut [u32; MAX_LOCALS], nscopes: &mut usize, r: ir::Range) -> u32 {
        if let Some(i) = scopes[..*nscopes].iter().position(|&s| s == r.first) {
            return i as u32;
        }
        if *nscopes < scopes.len() {
            scopes[*nscopes] = r.first;
            *nscopes += 1;
        }
        (*nscopes - 1) as u32
    }
    #[allow(clippy::too_many_arguments)]
    fn walk(
        w: &mut Walk<'_, '_>,
        r: ir::Range,
        first_ref: &mut [u32; MAX_LOCALS],
        scope: &mut [u32; MAX_LOCALS],
        konst: &mut [bool; MAX_LOCALS],
        scopes: &mut [u32; MAX_LOCALS],
        nscopes: &mut usize,
    ) {
        let s = enter(scopes, nscopes, r);
        for n in w.m.nodes_of(r) {
            match *n {
                IrNode::Instr(id) => {
                    w.pos += 1;
                    let local = match w.m.instr(id) {
                        Some(&IrOp::StoreLocal { local, src, .. }) => {
                            let l = local.0 as usize;
                            if l < MAX_LOCALS && first_ref[l] == u32::MAX {
                                scope[l] = s;
                                konst[l] = const_expr(w.m, src.val, 0);
                            }
                            Some(l)
                        }
                        Some(&IrOp::LoadLocal { local, .. }) => Some(local.0 as usize),
                        _ => None,
                    };
                    if let Some(l) = local.filter(|&l| l < MAX_LOCALS) {
                        if first_ref[l] == u32::MAX {
                            first_ref[l] = w.pos;
                        }
                    }
                }
                IrNode::If { then_, else_, .. } => {
                    walk(w, then_, first_ref, scope, konst, scopes, nscopes);
                    walk(w, else_, first_ref, scope, konst, scopes, nscopes);
                }
                IrNode::Loop { body, .. } => walk(w, body, first_ref, scope, konst, scopes, nscopes),
                IrNode::Break | IrNode::Continue | IrNode::Return => {}
            }
        }
    }
    let mut w = Walk { m, pos: 0 };
    walk(&mut w, m.body, &mut first_ref, &mut scope, &mut konst, &mut scopes, &mut nscopes);
    let n = m.locals.len().min(MAX_LOCALS);
    /* the constant-initialised locals: by scope, each scope's in reverse
     * declaration order (the declaration order is the front end's local
     * order, lower.rs `declare_var`) */
    let mut key = [(u32::MAX, u32::MAX); MAX_LOCALS];
    for (l, k) in key.iter_mut().enumerate().take(n) {
        if first_ref[l] == u32::MAX {
            continue;
        }
        /* a constant first store that is no declaration's initialiser
         * (`mediump int i; for (i = 0; ...)`, deqp_vsloop3_for_uni_sequence)
         * is a store like any other: no `constant_initializer`, the local
         * registered at its first reference (Mesa's header phis: the
         * counter's first, `%5 = phi b0: %0 (0x0)`) */
        let declared = m.local_init_of(ir::LocalId(l as u32)).unwrap_or(true);
        *k = if konst[l] && declared { (scope[l], u32::MAX - l as u32) } else { (u32::MAX - 1, first_ref[l]) };
    }
    let mut out = [u16::MAX; MAX_LOCALS];
    let mut rank = 0u16;
    loop {
        let next = (0..n).filter(|&l| out[l] == u16::MAX && key[l] != (u32::MAX, u32::MAX)).min_by_key(|&l| key[l]);
        let Some(l) = next else { break };
        out[l] = rank;
        rank += 1;
    }
    out
}
