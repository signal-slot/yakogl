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
//! The model of a mixed-precision boolean tree ([`vs_model_mixed`]).

use super::*;

/// What a value of [`vs_model_mixed`]'s program is while its tree is
/// built (kept in the model's per-instruction word, [`Ev::pack`]).
#[derive(Clone, Copy)]
pub(super) enum Ev {
    None,
    /// `flt(x, c)` at 16 bits, the compare (and with `true` the `fabs`)
    /// still to make.
    Cmp(Val, bool),
    /// A 32-bit boolean, with `true` its `inot` still to make.
    Bool(Val, bool),
    /// `ieq(x, 0)` of a 32-bit word, the compare still to make.
    Zero(Val),
    /// A 32-bit word a zero test reads.
    Word(Val),
    /// A 16-bit mask.
    M16(Val),
}

impl Ev {
    pub(super) fn pack(self) -> Result<u32, MaliError> {
        let (kind, v, flag) = match self {
            Ev::None => return Ok(0),
            Ev::Cmp(v, f) => (1, v, f),
            Ev::Bool(v, f) => (2, v, f),
            Ev::Zero(v) => (3, v, false),
            Ev::Word(v) => (4, v, false),
            Ev::M16(v) => (5, v, false),
        };
        match v {
            Val::Lane(n, l) => Ok(kind << 29 | u32::from(flag) << 28 | u32::from(n) << 8 | u32::from(l)),
            _ => Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue }),
        }
    }

    pub(super) fn unpack(t: u32) -> Ev {
        let v = Val::Lane((t >> 8) as u16, t as u8);
        let flag = t & 1 << 28 != 0;
        match t >> 29 {
            1 => Ev::Cmp(v, flag),
            2 => Ev::Bool(v, flag),
            3 => Ev::Zero(v),
            4 => Ev::Word(v),
            5 => Ev::M16(v),
            _ => Ev::None,
        }
    }
}

/// The condition of a statement chain no other model of [`vs_chain_step`]
/// holds, as Mesa's passes leave it (super::super::andtree, the worklist model
/// with every kind of leaf): fp16 compares and the products of them
/// ([`vs_model_tree`]'s leaves), a bool's word, a scalar `bool == false`
/// (its `inot`), a scalar `int == 0`, and a vector's `==`, which is one
/// boolean to the optimisation loop (`ball_iequal`). The model gives the
/// tree and its order: fp16 compares of one constant merge by `fmax` only
/// where an `iand` holds two of them (deqp_intvalvs_rnd90: `iand(iand(V,
/// flt(c2)), flt(fmax(c0, c1)))`, two `FCMP_OR`).
///
/// The vector's `==` is lowered after the loop, where the walk made it
/// ([`vs_reduce`]), and the runs after that leave two rules to apply up
/// the tree: an `iand` of two `inot`s is the `inot` of their `ior`
/// (nir_opt_algebraic.py:1783; deqp_intvalvs_bb_struct2: one `ior` chain
/// of the five words and a select with swapped arms), and an `iand` of two
/// zero tests the zero test of their `umax` (:1383). An `inot` or a
/// compare that stays is made where its reader stands.
///
/// `pan_nir_lower_bool_to_bitsize` gives an `iand` the size of its first
/// source: a 16-bit compare first makes it 16 bits wide, reading the low
/// half of a 32-bit second source (deqp_intvalvs_rnd76: `LSHIFT_AND.v2i16
/// r0, r0^.h00, 0x0.b00, r1^`); a 32-bit first source widens a 16-bit
/// second (`S16_TO_S32`, deqp_intvalvs_rnd90).
///
/// `emit` holds the nodes made for the chain's last value, which go
/// first: each statement's tree is another.
pub(super) fn vs_model_mixed(
    vs: &mut Nir<'_>,
    leaf: &[Mask],
    vecs: u32,
    slot: usize,
    nemit: &mut usize,
) -> Result<Mask, MaliError> {
    use super::super::andtree::Op;
    let u = Val::Undef;
    let e0 = slot * MAX_BOOL_NODES;
    if e0 + MAX_BOOL_NODES > vs.chain_emit.len() || *nemit > MAX_BOOL_NODES {
        return Err(MaliError::Defect(Defect::IrIndex));
    }
    /* an fp16 compare or a product of them, down to the compares */
    fn fp16(vs: &mut Nir<'_>, k: Mask, leaves: &mut [Mask], nl: &mut usize) -> Result<u16, MaliError> {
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
                    ids[j] = fp16(vs, e.leaf[j], leaves, nl)?;
                }
                let mut v = ids[0];
                for &f in &ids[1..usize::from(e.n)] {
                    v = vs.model.fmul(v, f)?;
                }
                Ok(v)
            }
            _ => Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue }),
        }
    }
    /* the last value's nodes, when nothing else reads them */
    let old = |vs: &Nir<'_>, id: u16| vs.chain_emit[e0..e0 + *nemit].contains(&id);
    if !(0..*nemit).any(|k| vs.uses(vs.chain_emit[e0 + k]).any(|(r, _)| !old(vs, r))) {
        for k in 0..*nemit {
            let id = vs.chain_emit[e0 + k];
            if let Some(at) = vs.order[..vs.len].iter().position(|&x| x == id) {
                vs.order.copy_within(at + 1..vs.len, at);
                vs.len -= 1;
            }
        }
    }
    *nemit = 0;
    let c = leaf.iter().find_map(|k| match *k {
        Mask::Cmp16(_, _, c) => Some(c),
        _ => None,
    });
    let mut leaves = [Mask::Pos(Val::Undef); MAX_MODEL_LEAVES];
    let mut nl = 0usize;
    vs.model.clear();
    let mut v = vs.model.one();
    for (k, &m) in leaf.iter().enumerate() {
        let vector = vecs & (1 << k) != 0;
        let e = match m {
            Mask::Cmp16(_, _, d) if Some(d) == c => fp16(vs, m, &mut leaves, &mut nl)?,
            Mask::Cmp16(..) => return Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue }),
            Mask::Zero(_) if !vector => vs.model.zero_leaf(k as u16)?,
            Mask::Neg(_) if !vector => vs.model.bool_leaf(k as u16, true)?,
            Mask::Zero(_) | Mask::Neg(_) | Mask::Pos(_) => vs.model.bool_leaf(k as u16, false)?,
        };
        v = vs.model.fmul(v, e)?;
    }
    vs.model.out(v)?;
    let root = vs.model.solve_bool()?;
    /* which values are negated, and which of those have a reader that
     * takes the `inot` itself (bit 0, bit 1): Mesa's `inot` stands where
     * the model has it, before the compare of the reader's other side,
     * which `nir_opt_move` puts last (deqp_vsuniarr3_r99: `LSHIFT_OR.i32
     * r1, 0x0, 0x0.b00, u5.w1.not`, then the `FCMP_OR.v2f16`, then their
     * `LSHIFT_AND.v2i16`) */
    let mut k = 0;
    while let Some((id, ins)) = vs.model.at(k) {
        k += 1;
        let neg = |vs: &Nir<'_>, s: u16| vs.model.tag.get(usize::from(s)).is_some_and(|t| t & 1 != 0);
        let t = match ins.op {
            Op::BoolLeaf => {
                let j = usize::from(ins.src[0]);
                u32::from(vecs & (1 << j) != 0 && matches!(leaf.get(j), Some(Mask::Neg(_))))
            }
            Op::Inot => u32::from(!neg(vs, ins.src[0])),
            Op::Iand | Op::Ior => {
                let both = neg(vs, ins.src[0]) && neg(vs, ins.src[1]);
                if !both {
                    for s in &ins.src[..2] {
                        if let Some(t) = vs.model.tag.get_mut(usize::from(*s)) {
                            *t |= 2;
                        }
                    }
                }
                u32::from(both)
            }
            _ => 0,
        };
        vs.model.tag[usize::from(id)] = t;
    }
    let at = |vs: &Nir<'_>, id: u16| vs.order[..vs.len].iter().position(|&x| x == id);
    /* a node after `floor` and after what it reads; one that stands
     * unread from an earlier statement's tree is made again */
    let mut made = |vs: &mut Nir<'_>, nd: NirNode, floor: &mut Option<u16>| -> Result<Val, MaliError> {
        if let Some(n) = vs.order[..vs.len].iter().copied().find(|&o| vs.nodes[o as usize] == nd) {
            if vs.uses(n).next().is_some() || floor.and_then(|f| at(vs, f)) < at(vs, n) {
                if floor.and_then(|f| at(vs, f)) < at(vs, n) {
                    *floor = Some(n);
                }
                return Ok(Val::Lane(n, 0));
            }
            if let Some(p) = at(vs, n) {
                vs.order.copy_within(p + 1..vs.len, p);
                vs.len -= 1;
            }
        }
        let mut last = floor.and_then(|f| at(vs, f));
        for s in nd.src {
            if let Val::Lane(id, _) | Val::Pair(id, _) = s {
                last = last.max(at(vs, id));
            }
        }
        let n = match last {
            Some(p) if p + 1 < vs.len => vs.insert_before(p + 1, nd)?,
            _ => vs.push_node(nd)?,
        };
        if *nemit == MAX_BOOL_NODES {
            return Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue });
        }
        vs.chain_emit[e0 + *nemit] = n;
        *nemit += 1;
        *floor = Some(n);
        Ok(Val::Lane(n, 0))
    };
    let n32 = |op: Alu, a: Val, b: Val| NirNode { kind: Kind::Alu(op), src: [a, b, Val::Undef], bits: 32, width: 1 };
    let n16 = |op: Alu, a: Val, b: Val| NirNode { kind: Kind::Alu(op), src: [a, b, Val::Undef], bits: 16, width: 1 };
    let half = Val::Const(u32::from(c.unwrap_or(0)) * 0x1_0001);
    let mut floor: Option<u16> = None;
    let mut k = 0;
    while let Some((id, ins)) = vs.model.at(k) {
        k += 1;
        let (op, src) = (ins.op, ins.src);
        let inot_here = vs.model.tag[usize::from(id)] & 3 == 3;
        let of = |vs: &Nir<'_>, s: u16| Ev::unpack(vs.model.tag.get(usize::from(s)).copied().unwrap_or(0));
        let e = match op {
            Op::Leaf => {
                let Some(&Mask::Cmp16(x, ..)) = leaves.get(usize::from(src[0])) else {
                    return Err(MaliError::Defect(Defect::IrIndex));
                };
                floor = lane_node(x).or(floor);
                Ev::Cmp(x, true)
            }
            Op::Flt => of(vs, src[0]),
            Op::Fmax => {
                let (Ev::Cmp(a, al), Ev::Cmp(b, bl), Some(c)) = (of(vs, src[0]), of(vs, src[1]), c) else {
                    return Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue });
                };
                let Mask::Cmp16(m @ Val::Lane(n, _), ..) =
                    vs_mask_join(vs, Mask::Cmp16(a, al, c), Mask::Cmp16(b, bl, c), floor)?
                else {
                    return Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue });
                };
                floor = Some(n);
                Ev::Cmp(m, false)
            }
            Op::BoolLeaf => {
                let j = usize::from(src[0]);
                let vector = vecs & (1 << j) != 0;
                let (e, v) = match leaf.get(j) {
                    Some(&Mask::Pos(v)) => (Ev::Bool(v, false), v),
                    Some(&Mask::Neg(v)) => (Ev::Bool(v, vector), v),
                    Some(&Mask::Zero(v)) if vector => (Ev::Zero(v), v),
                    Some(&Mask::Zero(v)) => (Ev::Word(v), v),
                    _ => return Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue }),
                };
                /* the vector's own nodes stand at its statement */
                if let (true, Val::Lane(n, _)) = (vector, v) {
                    floor = Some(n);
                }
                e
            }
            Op::Ieq0 => match of(vs, src[0]) {
                Ev::Word(x) => Ev::Zero(x),
                _ => return Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue }),
            },
            Op::Umax => match (of(vs, src[0]), of(vs, src[1])) {
                (Ev::Word(a), Ev::Word(b)) => Ev::Word(made(vs, n32(Alu::Umax, a, b), &mut floor)?),
                _ => return Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue }),
            },
            Op::Inot => match of(vs, src[0]) {
                Ev::Bool(v, neg) => Ev::Bool(v, !neg),
                _ => return Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue }),
            },
            Op::Iand | Op::Ior => {
                let and = op == Op::Iand;
                match (of(vs, src[0]), of(vs, src[1])) {
                    (Ev::Bool(a, true), Ev::Bool(b, true)) => {
                        Ev::Bool(made(vs, n32(if and { Alu::Ior } else { Alu::Iand }, a, b), &mut floor)?, true)
                    }
                    (Ev::Zero(a), Ev::Zero(b)) if and => Ev::Zero(made(vs, n32(Alu::Umax, a, b), &mut floor)?),
                    (a, b) => {
                        /* each side as a mask: its value and its width */
                        let mut side =
                            |vs: &mut Nir<'_>, e: Ev, floor: &mut Option<u16>| -> Result<(Val, u8), MaliError> {
                                Ok(match e {
                                    Ev::Cmp(x, leaf) => {
                                        let x = if leaf { made(vs, n16(Alu::Fabs, x, u), floor)? } else { x };
                                        (made(vs, n16(Alu::Fcmp(Cmpf::Lt), x, half), floor)?, 16)
                                    }
                                    Ev::Bool(v, true) => (made(vs, n32(Alu::Inot, v, u), floor)?, 32),
                                    Ev::Bool(v, false) => (v, 32),
                                    Ev::Zero(x) => (made(vs, n32(Alu::Icmp(Cmpf::Eq), x, Val::Const(0)), floor)?, 32),
                                    Ev::M16(v) => (v, 16),
                                    Ev::Word(_) | Ev::None => return Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue }),
                                })
                            };
                        let (a, ab) = side(vs, a, &mut floor)?;
                        let (b, bb) = side(vs, b, &mut floor)?;
                        let alu = if and { Alu::Iand } else { Alu::Ior };
                        if ab == 16 {
                            Ev::M16(made(vs, n16(alu, a, b), &mut floor)?)
                        } else {
                            let b = if bb == 16 { made(vs, n32(Alu::I2i32, b, u), &mut floor)? } else { b };
                            Ev::Bool(made(vs, n32(alu, a, b), &mut floor)?, false)
                        }
                    }
                }
            }
            Op::B2f | Op::Out => {
                vs.model.tag[usize::from(id)] = 0;
                continue;
            }
            _ => return Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue }),
        };
        let e = match e {
            Ev::Bool(v, true) if inot_here => Ev::Bool(made(vs, n32(Alu::Inot, v, u), &mut floor)?, false),
            e => e,
        };
        vs.model.tag[usize::from(id)] = e.pack()?;
    }
    match (Ev::unpack(vs.model.tag[usize::from(root)]), c) {
        (Ev::Cmp(x, leaf), Some(c)) => Ok(Mask::Cmp16(x, leaf, c)),
        (Ev::Bool(v, true), _) => Ok(Mask::Neg(v)),
        (Ev::Bool(v, false), _) => Ok(Mask::Pos(v)),
        (Ev::Zero(x), _) => Ok(Mask::Zero(x)),
        (Ev::M16(v), _) => Ok(Mask::Pos(made(vs, n32(Alu::I2i32, v, u), &mut floor)?)),
        _ => Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue }),
    }
}

/// The second run of `nir_move_comparisons` on a vertex shader (the
/// compile's, bifrost_nir.c:380-381, after `pan_nir_lower_bool_to_bitsize`)
/// where it differs from the first ([`move_compares`]): a 16-bit mask
/// operation reads a 32-bit compare second through the `i2i16` that pass
/// puts right before the operation, so that compare keeps its place and a
/// 16-bit compare the operation reads first sinks past it
/// (deqp_intvalvs_rnd94: the `ivec2`'s `ICMP_OR.u32.eq`, then the
/// products' `FCMP_OR.v2f16.lt`, then their `LSHIFT_AND.v2i16`).
pub(super) fn move_compares16_late(vs: &mut Nir<'_>, scratch: &Arena<'_>) -> Result<(), MaliError> {
    move_before_users_by(vs, scratch, &|vs, id| {
        let cmp32 = |v: Val| match v {
            Val::Lane(n, _) => matches!(
                vs.nodes[n as usize],
                NirNode { kind: Kind::Alu(Alu::Fcmp(_) | Alu::Icmp(_) | Alu::Ucmp(_)), bits: 32, .. }
            ),
            _ => false,
        };
        matches!(vs.nodes[id as usize], NirNode { kind: Kind::Alu(Alu::Fcmp(_)), bits: 16, .. })
            && vs.uses(id).next().is_some()
            && vs.uses(id).all(|(u, _)| {
                let r = vs.nodes[u as usize];
                matches!(r.kind, Kind::Alu(Alu::Iand | Alu::Ior))
                    && r.bits == 16
                    && r.src[0] == Val::Lane(id, 0)
                    && cmp32(r.src[1])
            })
    })
}
