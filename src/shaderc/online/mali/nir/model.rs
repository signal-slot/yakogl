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
//! Chains of fp16 compares as the trees Mesa builds ([`vs_model_tree`],
//! [`vs_model_mask`]).

use super::*;

/// The leaves [`vs_model_tree`] takes: those of `compare_mat4` products in
/// a chain of eight and more (deqp_vsuniarr_nested_mat: 96).
pub(super) const MAX_MODEL_LEAVES: usize = 160;

/// The factors `leaf` of a statement chain are fp16 compares of one
/// constant or the [`ExprProd`]s of such, down to the compares, at most
/// [`MAX_MODEL_LEAVES`] of them: [`vs_model_tree`] takes them.
pub(super) fn vs_model_ok(vs: &Nir<'_>, leaf: &[Mask]) -> bool {
    fn count(vs: &Nir<'_>, k: Mask, c: u16, depth: u8) -> Option<usize> {
        match k {
            Mask::Cmp16(_, true, d) if d == c => Some(1),
            Mask::Cmp16(Val::Lane(r, _), false, d) if d == c && depth < 4 => {
                let e = vs_expr_of(vs, r)?;
                e.leaf[..usize::from(e.n)].iter().try_fold(0, |s, &k| Some(s + count(vs, k, c, depth + 1)?))
            }
            /* a uniform word's `== false` ([`vs_model_tree`]'s boolean
             * leaf), a factor of the statement chain itself */
            Mask::Neg(Val::Lane(n, _))
                if depth == 0
                    && matches!(vs.nodes[n as usize], NirNode { kind: Kind::Uniform { .. }, bits: 32, .. }) =>
            {
                Some(1)
            }
            _ => None,
        }
    }
    let Some(c) = leaf.iter().find_map(|k| match *k {
        Mask::Cmp16(_, _, c) => Some(c),
        _ => None,
    }) else {
        return false;
    };
    leaf.iter().try_fold(0, |s, &k| Some(s + count(vs, k, c, 0)?)).is_some_and(|t| t <= MAX_MODEL_LEAVES)
}

/// The condition of a statement chain [`vs_model_ok`] takes, as Mesa's
/// nir_opt_algebraic leaves it (super::super::andtree, the worklist model): its
/// products taken apart down to the compares (`compare_mat4`'s columns,
/// their lanes), the `fmax` joins built in the order the model's program
/// holds them among the compares, each after the one before it
/// (deqp_vsuniarr_unused_mat2's `FMAX(c0, c1)` and `FMAX(c2, ..)` after
/// column 3). The joins the expression products made already are the same
/// nodes (CSE'd).
pub(super) fn vs_model_tree(vs: &mut Nir<'_>, leaf: &[Mask]) -> Result<Mask, MaliError> {
    use super::super::andtree::Ref;
    fn emit(vs: &mut Nir<'_>, k: Mask, leaves: &mut [Mask], nl: &mut usize) -> Result<u16, MaliError> {
        match k {
            Mask::Cmp16(_, true, _) => {
                let i = *nl;
                *leaves.get_mut(i).ok_or(MaliError::IntValue)? = k;
                *nl += 1;
                vs.model.leaf(i as u16)
            }
            Mask::Cmp16(Val::Lane(r, _), false, _) => {
                let e = vs_expr_of(vs, r).ok_or(MaliError::IntValue)?;
                let mut ids = [0u16; 4];
                for j in 0..usize::from(e.n) {
                    ids[j] = emit(vs, e.leaf[j], leaves, nl)?;
                }
                let mut v = ids[0];
                for &f in &ids[1..usize::from(e.n)] {
                    v = vs.model.fmul(v, f)?;
                }
                Ok(v)
            }
            Mask::Neg(_) => {
                let i = *nl;
                *leaves.get_mut(i).ok_or(MaliError::IntValue)? = k;
                *nl += 1;
                vs.model.bool_neg(i as u16)
            }
            _ => Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue }),
        }
    }
    let Some(c) = leaf.iter().find_map(|k| match *k {
        Mask::Cmp16(_, _, c) => Some(c),
        _ => None,
    }) else {
        return Err(MaliError::Defect(Defect::IrIndex));
    };
    let mut leaves = [Mask::Pos(Val::Undef); MAX_MODEL_LEAVES];
    let mut nl = 0usize;
    vs.model.clear();
    let mut v = vs.model.one();
    for &k in leaf {
        let e = emit(vs, k, &mut leaves, &mut nl)?;
        v = vs.model.fmul(v, e)?;
    }
    vs.model.out(v)?;
    if leaf.iter().any(|k| matches!(k, Mask::Neg(_))) {
        return vs_model_mask(vs, &leaves[..nl], c);
    }
    let root = vs.model.solve()?;
    /* the program's leaves and joins, in its order */
    let mut items = [(0u16, None::<(Ref, Ref)>, 0u16); 2 * MAX_MODEL_LEAVES];
    let mut ni = 0;
    for (id, r, ops) in vs.model.items() {
        let slot = items.get_mut(ni).ok_or(MaliError::IntValue)?;
        *slot = (id, ops, if let Ref::Leaf(k) = r { k } else { u16::MAX });
        ni += 1;
    }
    let mask = |vs: &Nir<'_>, r: Ref| -> Result<Mask, MaliError> {
        match r {
            Ref::Leaf(k) => leaves.get(usize::from(k)).copied().ok_or(MaliError::Defect(Defect::IrIndex)),
            Ref::Max(id) => {
                let t = vs.model.tag[usize::from(id)];
                Ok(Mask::Cmp16(Val::Lane((t >> 8) as u16, t as u8), false, c))
            }
        }
    };
    let mut floor: Option<u16> = None;
    for &(id, ops, k) in &items[..ni] {
        match ops {
            None => {
                if let Some(&Mask::Cmp16(x, ..)) = leaves.get(usize::from(k)) {
                    floor = lane_node(x).or(floor);
                }
            }
            Some((a, b)) => {
                let (ma, mb) = (mask(vs, a)?, mask(vs, b)?);
                let Mask::Cmp16(Val::Lane(n, l), ..) = vs_mask_join(vs, ma, mb, floor)? else {
                    return Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue });
                };
                vs.model.tag[usize::from(id)] = u32::from(n) << 8 | u32::from(l);
                floor = Some(n);
            }
        }
    }
    mask(vs, root)
}

/// [`vs_model_tree`] of a chain with a uniform word's `== false` among its
/// factors ([`super::super::andtree::Model::bool_neg`]): Mesa leaves an `iand`
/// tree of 16-bit compares of `fmax` trees and of the word's `inot`
/// (`i2i16` of it, which reads its low half), widened once at the end
/// (deqp_vsuniarr3_r99, random.99's `compare_bool(u_var0[0], false)`
/// before two `compare_mat4`s: `LSHIFT_OR.i32 r1, 0x0, 0x0.b00, u5.w1.not`,
/// `FCMP_OR.v2f16.lt.m1 r2, r3^.h00, u14.w0, 0x0`, `LSHIFT_AND.v2i16 r1,
/// r2^.h00, 0x0.b00, r1^`, then `S16_TO_S32` of the last `iand`). Each node
/// goes where the model's program holds it among the leaves, as the
/// `fmax` joins do. `leaves` are the compares' and words' conditions,
/// `c` the compares' constant.
pub(super) fn vs_model_mask(vs: &mut Nir<'_>, leaves: &[Mask], c: u16) -> Result<Mask, MaliError> {
    use super::super::andtree::{Op, Ref};
    let u = Val::Undef;
    let root = vs.model.solve_mask()?;
    let tagged = |vs: &Nir<'_>, id: u16| {
        let t = vs.model.tag[usize::from(id)];
        Val::Lane((t >> 8) as u16, t as u8)
    };
    let mask = |vs: &Nir<'_>, r: Ref| -> Result<Mask, MaliError> {
        match r {
            Ref::Leaf(k) => leaves.get(usize::from(k)).copied().ok_or(MaliError::Defect(Defect::IrIndex)),
            Ref::Max(id) => Ok(Mask::Cmp16(tagged(vs, id), false, c)),
        }
    };
    let mut floor: Option<u16> = None;
    let mut k = 0;
    while let Some((id, ins)) = vs.model.at(k) {
        k += 1;
        let mut len0 = vs.len;
        let made = match ins.op {
            Op::Leaf => {
                if let Some(&Mask::Cmp16(x, ..)) = leaves.get(usize::from(ins.src[0])) {
                    floor = lane_node(x).or(floor);
                }
                continue;
            }
            Op::Fmax => {
                let refs = (vs.model.ref_of(ins.src[0]), vs.model.ref_of(ins.src[1]));
                let (Some(a), Some(b)) = refs else { return Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue }) };
                let (ma, mb) = (mask(vs, a)?, mask(vs, b)?);
                let Mask::Cmp16(v, ..) = vs_mask_join(vs, ma, mb, floor)? else { return Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue }) };
                v
            }
            /* a compare goes right before its first user
             * (bifrost_nir.c's `nir_opt_move` of `nir_move_comparisons`):
             * made with its `iand` below */
            Op::Flt => continue,
            /* made with its `iand` below */
            Op::Inot => continue,
            Op::Iand => {
                let mut x = [u; 2];
                /* a word's `inot` first, then a compare
                 * ([`move_before_users_by`]'s note) */
                for (j, o) in x.iter_mut().enumerate() {
                    let src = ins.src[j];
                    if vs.model.ins(src).op == Op::Inot {
                        let w = vs.model.ins(vs.model.ins(src).src[0]);
                        let Some(&Mask::Neg(a)) = leaves.get(usize::from(w.src[0])) else {
                            return Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue });
                        };
                        *o = vs.alu(Alu::Inot, a, u, u)?;
                        /* one the walk made already, read by nothing in the
                         * order: here */
                        if let Val::Lane(id, _) = *o {
                            let at = vs.order[..len0].iter().position(|&y| y == id);
                            let read = vs.uses(id).any(|(r, _)| vs.order[..vs.len].contains(&r));
                            if let (Some(at), false) = (at, read) {
                                vs.order.copy_within(at + 1..vs.len, at);
                                vs.order[vs.len - 1] = id;
                                len0 -= 1;
                            }
                        }
                    }
                }
                for (j, o) in x.iter_mut().enumerate() {
                    let src = ins.src[j];
                    if vs.model.ins(src).op == Op::Inot {
                        continue;
                    }
                    *o = if vs.model.ins(src).op == Op::Flt {
                        let r = vs.model.ref_of(vs.model.ins(src).src[0]).ok_or(MaliError::IntValue)?;
                        let Mask::Cmp16(x, leaf, d) = mask(vs, r)? else { return Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue }) };
                        let x = if leaf { vs.alu_sized(Alu::Fabs, 16, x, u, u)? } else { x };
                        vs.alu_sized(Alu::Fcmp(Cmpf::Lt), 16, x, Val::Const(u32::from(d) * 0x1_0001), u)?
                    } else {
                        tagged(vs, src)
                    };
                }
                let v = vs.alu_sized(Alu::Iand, 16, x[0], x[1], u)?;
                vs_place_after(vs, len0, floor);
                v
            }
            _ => continue,
        };
        let Val::Lane(n, l) = made else { return Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue }) };
        vs.model.tag[usize::from(id)] = u32::from(n) << 8 | u32::from(l);
        /* a node the walk made before (the word's `inot`, a join CSE'd
         * with the expression's) does not move the place back */
        let at = |vs: &Nir<'_>, x: u16| vs.order[..vs.len].iter().position(|&y| y == x);
        if floor.is_none_or(|f| at(vs, n) > at(vs, f)) {
            floor = Some(n);
        }
    }
    let t = tagged(vs, root);
    Ok(Mask::Pos(vs.alu(Alu::I2i32, t, u, u)?))
}

/// The 32-bit boolean `v` is built of bool uniforms' words and integer
/// compares alone (`iand`, `ior`, `inot` over them): what [`vs_reduce`]
/// makes of a `bvecN ==` or an `ivecN ==`.
pub(super) fn vs_bool_tree(vs: &Nir<'_>, v: Val, depth: u8) -> bool {
    let word = |v: Val| matches!(v, Val::Lane(n, _) if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Uniform { .. }, bits: 32, .. }));
    if word(v) {
        return true;
    }
    match vs_alu_of(vs, v) {
        Some((Alu::Icmp(_), _)) => matches!(v, Val::Lane(n, _) if vs.nodes[n as usize].bits == 32),
        Some((Alu::Iand | Alu::Ior, [a, b, _])) if depth < 8 => {
            vs_bool_tree(vs, a, depth + 1) && vs_bool_tree(vs, b, depth + 1)
        }
        Some((Alu::Inot, [a, ..])) if depth < 8 => vs_bool_tree(vs, a, depth + 1),
        _ => false,
    }
}
