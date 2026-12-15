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
//! One step of a mask chain ([`vs_chain_step`]) and the expressions it
//! notes.

use super::*;

/// A product `p * f` of the walk whose operands are the floats of compare
/// results (dEQP's `v_vtxOut *= compare_ivec4(..)`, and `compare_vec4`'s
/// `compare_float(a.x, b.x) * compare_float(a.y, b.y) * ..`): the chain it
/// continues or starts, and the product's value by [`vs_mask_tree`], or
/// None for the walk's other product arms.
///
/// A statement chain starts at `1.0 * f` and is named by its local; an
/// expression's product is named by its last `fmul`. A factor that is a
/// compare's own select joins the chain of the product on its left; a
/// factor that is itself a product is one condition (Mesa's first run sees
/// no `b2f` there and leaves the `fmul` until both sides are one), so it
/// starts a chain of two unless the left side is a chain of such factors.
///
/// The models held, each measured on Mesa 26.2.1's drm-shim:
/// * a statement chain of compares' own selects, any length
///   (deqp_vsuarr_init_multi, deqp_vsuniarr_multi);
/// * an expression or a statement chain of up to four factors, all
///   compares' own selects or all products, the first two in their order
///   (deqp_vsuarr_init_mat4; deqp_vs16ref_uapi_struct_int_ivec4's
///   `compare_ivec4`);
/// * two factors, the second a product (deqp_vs16ref_uapi_struct_int_ivec4's
///   `compare_int(..)` then `compare_ivec4(..)`: `umax(a, ..)` last).
/// * a statement chain of fp16 compares and products of them, any mix
///   ([`vs_model_tree`], the worklist model: deqp_vsuniarr_unused_mat2,
///   deqp_intvalvs_fv_sia6's scalar and `compare_vec4` in turn).
///
/// Any other statement chain whose factors are compares' own selects of
/// booleans and integers and fp16 compares or products of them goes to
/// the worklist model with every kind of leaf ([`vs_model_mixed`]: a
/// scalar `bool == false`, whose `inot` is there before the product is a
/// select; a vector's `==`; a mix of selects and products;
/// deqp_intvalvs_multi_nsa27 has them all).
///
/// What is left is poisoned: an expression's product of mixed kinds, a
/// factor that is neither, a chain beside a struct's matrix member. A
/// poisoned chain of up to three factors keeps the pairwise arms; a longer
/// one, or one with a vector's `==`, has no reference and is refused.
pub(super) fn vs_chain_step(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    chains: &mut [MaskChain; MAX_MASK_CHAINS],
    id: u32,
    s: &[ir::Src; 3],
    x0: Val,
    x1: Val,
) -> Result<Option<Val>, MaliError> {
    let cur = vs.cur;
    let expr_at = |chains: &[MaskChain; MAX_MASK_CHAINS], v: ir::ValueId, x: Val| {
        chains.iter().position(|c| c.live && !c.stmt && c.block == cur && c.key == v.0 && (c.pairwise || c.root == x))
    };
    /* a place for a new chain: a free one, or that of the expression
     * product made longest ago (one nothing multiplied again: its value
     * went to a sum or a store) */
    let place = |chains: &[MaskChain; MAX_MASK_CHAINS]| {
        chains
            .iter()
            .position(|c| !c.live)
            .or_else(|| (0..MAX_MASK_CHAINS).filter(|&i| !chains[i].stmt).min_by_key(|&i| chains[i].key))
    };
    let word = |vs: &Nir<'_>, v: Val| matches!(v, Val::Lane(n, _) if matches!(vs.nodes[n as usize].kind, Kind::Uniform { .. }));
    /* what an operand is as a factor */
    let factor = |vs: &Nir<'_>, chains: &[MaskChain; MAX_MASK_CHAINS], src: ir::Src, x: Val, k: Mask| {
        let simple = matches!(m.def(src.val), Some(IrOp::Alu(AluOp::Bcsel, _)));
        let nested = expr_at(chains, src.val, x).is_some();
        let vector = matches!(m.def(src.val), Some(IrOp::Alu(AluOp::Bcsel, c))
            if matches!(m.def(c[0].val), Some(IrOp::Alu(AluOp::Ball | AluOp::Bany, _))));
        let neg_word = matches!(k, Mask::Neg(a) if word(vs, a));
        let odd = !(simple || nested) || neg_word;
        Factor { simple, nested, odd, neg_word: neg_word && (simple || nested), vector }
    };
    let statement = match m.def(s[0].val) {
        Some(&IrOp::LoadLocal { local, index: None, .. }) => Some(local.0),
        _ => None,
    };
    let Some(k1) = vs_mask_of(vs, m, x1) else {
        if let Some(l) = statement {
            chains.iter_mut().filter(|c| c.stmt && c.key == l).for_each(|c| c.live = false);
        }
        return Ok(None);
    };
    let f1 = factor(vs, chains, s[1], x1, k1);
    /* the chain the product continues, or the one it starts */
    let at = if let Some(l) = statement {
        if x0 == Val::Const(F32_ONE) {
            chains.iter_mut().filter(|c| c.stmt && c.key == l).for_each(|c| c.live = false);
            let Some(free) = place(chains) else { return Err(MaliError::IntValue) };
            /* the product on the right, before its place can be taken */
            let right = expr_at(chains, s[1].val, x1).map(|c| {
                chains[c].as_factor();
                chains[c].live = false;
                chains[c]
            });
            chains[free] = MaskChain { live: true, stmt: true, key: l, block: vs.cur, root: x1, ..MaskChain::NONE };
            chains[free].push(vs, k1, f1)?;
            /* a product's own value nodes are this chain's now */
            if let Some(r) = right {
                chains[free].prov = r.prov;
                chains[free].nprov = r.nprov;
                chains[free].nvalue = r.nvalue;
            }
            return Ok(None);
        }
        let Some(c) = chains.iter().position(|c| c.live && c.stmt && c.key == l) else { return Ok(None) };
        if chains[c].block != vs.cur || (!chains[c].pairwise && chains[c].root != x0) {
            chains[c].live = false;
            return Ok(None);
        }
        c
    } else {
        let Some(k0) = vs_mask_of(vs, m, x0) else { return Ok(None) };
        let left = expr_at(chains, s[0].val, x0);
        /* a product on the right is one factor beside the whole left
         * side, unless the left side is a chain of products */
        let extend = left.filter(|&c| !f1.nested || chains[c].nested == chain_all(chains[c].n));
        match extend {
            Some(c) => c,
            None => {
                let f0 = factor(vs, chains, s[0], x0, k0);
                let mut c = MaskChain { live: true, key: id, block: vs.cur, root: x0, ..MaskChain::NONE };
                c.push(vs, k0, f0)?;
                if let Some(l) = left {
                    chains[l].as_factor();
                    c.prov = chains[l].prov;
                    c.nprov = chains[l].nprov;
                    c.nvalue = chains[l].nvalue;
                    chains[l].live = false;
                }
                /* not the place of the product on the right, which is read
                 * below */
                let right = expr_at(chains, s[1].val, x1);
                let free = chains.iter().position(|c| !c.live).or_else(|| {
                    (0..MAX_MASK_CHAINS).filter(|&i| !chains[i].stmt && Some(i) != right).min_by_key(|&i| chains[i].key)
                });
                let Some(free) = free else { return Err(MaliError::IntValue) };
                chains[free] = c;
                free
            }
        }
    };
    /* the right side's own value nodes go with it */
    if let Some(r) = expr_at(chains, s[1].val, x1) {
        let mut right = chains[r];
        chains[r].live = false;
        right.as_factor();
        right.drop_prov(vs);
    }
    let mut c = chains[at];
    /* the chain's last value is read here alone */
    c.drop_prov(vs);
    c.push(vs, k1, f1)?;
    if !c.stmt {
        c.key = id;
    }
    let n = c.n;
    let all = chain_all(n);
    let (simple, nested) = (c.simple == all, c.nested == all);
    let second_nested = n == 2 && c.nested & 2 != 0;
    /* a statement chain of fp16 compares with a product among its factors
     * (`v *= compare_mat4(..)`, `v *= compare_mat2(..)`): the worklist
     * model's tree ([`vs_model_tree`]), which takes the products apart */
    let modelled = c.stmt && !c.odd_other && !c.pairwise && c.nested != 0 && vs_model_ok(vs, &c.leaf[..n]);
    let model = match (c.odd, c.stmt) {
        _ if modelled => Some(true),
        (true, _) => None,
        (false, true) if simple => Some(false),
        (false, _) if (simple || nested) && n <= 4 => Some(true),
        (false, _) if second_nested => Some(true),
        _ => None,
    };
    /* a statement chain no model above holds, each factor a compare's own
     * select or a product of fp16 compares: the worklist model with every
     * kind of leaf ([`vs_model_mixed`]) */
    /* not beside a struct's mediump matrix member ([`member16`]): its
     * words are narrowed and paired by load pieces ([`pair_narrowings`]),
     * and this model's order of them beside the boolean leaves has one
     * reference only, the arrangement [`vs_member16_measured`] names */
    let boolean = model.is_none()
        && c.stmt
        && !c.pairwise
        && (!vs.members16 || vs_member16_measured(vs, &c.leaf[..n], c.simple, c.nested))
        && (0..n).all(|k| match c.leaf[k] {
            Mask::Cmp16(..) => vs_model_ok(vs, &c.leaf[k..k + 1]),
            Mask::Zero(_) => c.simple & (1 << k) != 0,
            /* a boolean the model does not look into: a bool uniform's
             * word, an integer compare, or a vector's `==` of such (a
             * 32-bit float compare would merge with its like by `fmax` in
             * Mesa, which this model has only at 16 bits) */
            Mask::Pos(v) | Mask::Neg(v) => {
                c.simple & (1 << k) != 0
                    && (word(vs, v)
                        || matches!(vs_alu_of(vs, v), Some((Alu::Icmp(_) | Alu::Iand | Alu::Ior | Alu::Inot, _)))
                            && vs_bool_tree(vs, v, 0))
            }
        });
    let Some(natural) = model.or(boolean.then_some(false)) else {
        /* beside a vector's `==` the pairwise arms have no reference
         * either (deqp_vsuniarr2_bvec3_part's `compare_vec3` and two
         * `compare_bvec3`) */
        c.pairwise = true;
        c.nprov = 0;
        c.nvalue = 0;
        chains[at] = c;
        return if n > 3 || c.vector { Err(MaliError::IntValue) } else { Ok(None) };
    };
    if c.pairwise {
        chains[at].live = false;
        return Err(MaliError::IntValue);
    }
    let (leaf, anchor) = (c.leaf, c.anchor);
    let n0 = vs.n;
    let t = if boolean {
        vs_model_mixed(vs, &leaf[..n], c.vecs, at, &mut c.nemit)?
    } else if modelled {
        vs_model_tree(vs, &leaf[..n])?
    } else {
        vs_mask_tree(vs, &leaf[..n], natural, c.stmt.then_some(&anchor[..n]))?
    };
    if !c.stmt {
        vs_note_expr(vs, t, &leaf[..n]);
    }
    /* a statement chain's joins stay where they are; its value's nodes
     * and all of an expression's go when the chain is read again (not a
     * word's load or the two-lane `fadd` of [`vs_vectorize16`], which
     * stand with the factors) */
    let keep = if c.stmt { vs.n } else { n0 };
    let value0 = vs.n;
    let v = vs_mask_value(vs, t)?;
    c.nvalue = vs.n - value0;
    for id in keep..vs.n {
        let nd = vs.nodes[id];
        let factor = matches!(nd, NirNode { kind: Kind::Uniform { .. }, .. })
            || matches!(nd, NirNode { kind: Kind::Alu(Alu::Fadd | Alu::Vec2), bits: 16, width: 2, .. });
        if factor {
            continue;
        }
        if c.nprov == c.prov.len() {
            return Err(MaliError::IntValue);
        }
        c.prov[c.nprov] = id as u16;
        c.nprov += 1;
    }
    c.root = v;
    chains[at] = c;
    Ok(Some(v))
}

/// The bits of a [`MaskChain`]'s `n` factors, all set: up to
/// [`MAX_MASK_CHAIN`] (32) of them, which a chain of texel compares reaches
/// (`(1 << 32) - 1` does not fit a shift of a `u32`).
pub(super) fn chain_all(n: usize) -> u32 {
    ((1u64 << n) - 1) as u32
}

/// Records expression product `t` of factors `leaf` ([`Nir::exprs`]) when
/// they are all fp16 compares of one constant: a product that only grew
/// by its last factor takes the place of its shorter self.
pub(super) fn vs_note_expr(vs: &mut Nir<'_>, t: Mask, leaf: &[Mask]) {
    let n = leaf.len();
    let Mask::Cmp16(Val::Lane(root, _), false, c) = t else { return };
    if n > 4 || !leaf.iter().all(|k| matches!(*k, Mask::Cmp16(_, _, d) if d == c)) {
        return;
    }
    let mut e = ExprProd { root, n: n as u8, ..ExprProd::NONE };
    e.leaf[..n].copy_from_slice(leaf);
    if vs.nexpr > 0 {
        let last = &mut vs.exprs[(vs.nexpr - 1) % MAX_EXPRS];
        if usize::from(last.n) + 1 == n && mask_eq(&last.leaf[..n - 1], &leaf[..n - 1]) {
            *last = e;
            return;
        }
    }
    vs.exprs[vs.nexpr % MAX_EXPRS] = e;
    vs.nexpr += 1;
}

/// Two lists of conditions are the same.
pub(super) fn mask_eq(a: &[Mask], b: &[Mask]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x == y)
}

/// The expression product whose `fmax` tree has root `root`, the latest.
pub(super) fn vs_expr_of(vs: &Nir<'_>, root: u16) -> Option<ExprProd> {
    (0..vs.nexpr.min(MAX_EXPRS)).map(|k| vs.exprs[(vs.nexpr - 1 - k) % MAX_EXPRS]).find(|e| e.root == root)
}

/// The one statement chain beside a struct's mediump matrix member
/// ([`member16`]) that [`vs_model_mixed`] is measured on, byte-equal to
/// Mesa 26.2.1's words (deqp_vsuniarr2_struct_nested, dEQP's
/// uniform_api.random.74; docs/notes/mali-deqp-intval.md section 12): a
/// float's compare, a bool word's `== false`, the product of the member's
/// compares and an integer vector's `== 0`, in this order. Any other
/// arrangement beside such a member has no reference and stays refused.
pub(super) fn vs_member16_measured(vs: &Nir<'_>, leaf: &[Mask], simple: u32, nested: u32) -> bool {
    let word = |v: Val| matches!(v, Val::Lane(n, _) if matches!(vs.nodes[n as usize].kind, Kind::Uniform { .. }));
    simple == 0b1011
        && nested == 0b0100
        && matches!(*leaf, [Mask::Cmp16(_, true, a), Mask::Neg(w), Mask::Cmp16(_, false, b), Mask::Zero(_)]
            if a == b && word(w))
}
