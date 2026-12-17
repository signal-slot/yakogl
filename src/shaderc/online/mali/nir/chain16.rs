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
//! Chains of fp16 operations and constant products.

use super::*;

/// The vertex shader stores into a scalar mediump local its own value
/// times a constant (`coords = coords * 0.5`, the dEQP `shaders.indexing`
/// loops: deqp_vscprod_idx_tmp_float_static, deqp_vsconst_mixloop_tmp_array,
/// deqp_idxloc_vs_var_float_dl_s). Each pass of the unrolled loop is a
/// constant times a product with a constant, which Mesa folds at 16 bits
/// (lower_precision narrows the local's tree before nir_opt_algebraic.py:
/// 2406 runs), where the fp32 walk's fold is refused ([`Nir::medium_build`]).
/// Such a shader's scalar mediump products and sums take [`vs_chain16`].
pub(super) fn vs_chain16_ok(m: &Module<'_>) -> bool {
    m.instrs.iter().any(|op| {
        let IrOp::StoreLocal { local, index: None, src, .. } = op else { return false };
        if local_class_of(m, *local).ok() != Some(Prec::Medium) {
            return false;
        }
        let Some(IrOp::Alu(AluOp::Fmul, s)) = m.def(src.val) else { return false };
        let konst = |x: ir::Src| matches!(m.def(x.val), Some(IrOp::ConstF32(_)));
        let own = |x: ir::Src| {
            matches!(m.def(x.val), Some(IrOp::LoadLocal { local: l, index: None, comps: 1 }) if l == local)
        };
        (konst(s[0]) && own(s[1])) || (own(s[0]) && konst(s[1]))
    })
}

/// [`vs_chain16_ok`] of a vector: a mediump vec2 or vec4 local that copies
/// an attribute's lanes stores its own value times a constant again and
/// again (`mediump vec4 coords = vec4(a_coords); ... coords = coords *
/// 0.5`, the dEQP `shaders.indexing` tmp and varying array loops:
/// deqp_cfold4_idx_tmp_vec4_dyn_staticloop). lower_precision narrows the
/// local's whole tree, the highp attribute's copy too (`V2F32_TO_V2F16 r0,
/// r0^, r1^`), and each pass is a 16-bit product, folded
/// ([`vs_alu16`]).
pub(super) fn vs_vchain16_ok(m: &Module<'_>) -> bool {
    m.instrs.iter().any(|op| {
        let IrOp::StoreLocal { local, index: None, src, .. } = op else { return false };
        if local_class_of(m, *local).ok() != Some(Prec::Medium) {
            return false;
        }
        let Some(IrOp::Alu(AluOp::Fmul, s)) = m.def(src.val) else { return false };
        let konst = |x: ir::Src| matches!(m.def(x.val), Some(IrOp::ConstF32(_)));
        let own = |x: ir::Src| {
            matches!(m.def(x.val), Some(IrOp::LoadLocal { local: l, index: None, comps: 2 | 4 }) if l == local)
        };
        (konst(s[0]) && own(s[1])) || (own(s[0]) && konst(s[1]))
    })
}

/// The operand lane `v` of a [`vs_chain16`] operation at 16 bits: a 16-bit
/// lane, the `f2f32` of one (a mediump array's element, widened at its
/// store, read back), or a 32-bit attribute lane read through a mediump
/// source, narrowed alone (`FADD.f32 r0.h0, r0^, 0x0.neg`; the load stays
/// one lane, `LD_ATTR_IMM.f32`: [`SCALAR_F2F16`]), CSE'd. A constant is its fp32 bits.
pub(super) fn vs_chain16_lane(vs: &mut Nir<'_>, v: Val) -> Result<Val, MaliError> {
    if matches!(v, Val::Const(_)) || vs_is_f16(vs, v) {
        return Ok(v);
    }
    let Val::Lane(n, _) = v else { return Err(MaliError::Defect(Defect::IrIndex)) };
    match vs.nodes[n as usize] {
        NirNode { kind: Kind::Alu(Alu::F2f32), src: [x, ..], .. } if vs_is_f16(vs, x) => Ok(x),
        NirNode { kind: Kind::Input { .. }, bits: 32, .. } => {
            Ok(Val::Lane(vs_node16w(vs, Alu::F2f16, [v, Val::Undef, SCALAR_F2F16], 1)?, 0))
        }
        _ => Err(MaliError::Defect(Defect::IrIndex)),
    }
}

/// The operands of a scalar `fmul` or `fadd` of a [`Nir::chain16`] shader
/// are each a constant fp16 holds, a 16-bit lane, the `f2f32` of one or,
/// through a mediump source, a 32-bit attribute lane ([`vs_chain16_lane`]),
/// one at least not a constant. Any other keeps its walk.
pub(super) fn vs_chain16_operands(
    vs: &Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
) -> Result<bool, MaliError> {
    let mut any = false;
    for &sk in &s[..2] {
        let v = lane(w, sk, 0);
        let ok = match v {
            Val::Const(c) => half(c).is_ok(),
            v if vs_is_f16(vs, v) => true,
            Val::Lane(n, _) => match vs.nodes[n as usize] {
                NirNode { kind: Kind::Alu(Alu::F2f32), src: [x, ..], .. } => vs_is_f16(vs, x),
                NirNode { kind: Kind::Input { .. }, bits: 32, .. } => medium_src(vs, m, sk)?,
                _ => false,
            },
            _ => false,
        };
        if !ok {
            return Ok(false);
        }
        any |= !matches!(v, Val::Const(_));
    }
    Ok(any)
}

/// [`vs_chain16_operands`]' operation as Mesa's NIR holds it: at 16 bits,
/// one lane. `fadd(a, 0.0)` and `fmul(a, 1.0)` are `a`
/// (nir_opt_algebraic.py), the operand as it was read. A constant times a
/// 16-bit product with a constant is `fmul(fmul(a, c), b)`
/// (nir_opt_algebraic.py:2406, inexact), the constants folded at fp16
/// ([`fold16`]) and the folded one first: the second pass of `coords =
/// coords * 0.5` is `0.25 * coords` (deqp_vscprod_idx_tmp_float_static's
/// `FMA.v2f16 r1, 0x34000000.h11, r0.h00, r1^.h00` once [`fuse`] takes
/// the sum). An invariant output's exact product keeps both. Any other
/// keeps its operands' order, a constant as its fp16 half.
pub(super) fn vs_chain16(vs: &mut Nir<'_>, a: AluOp, v: [Val; 2]) -> Result<Val, MaliError> {
    let u = Val::Undef;
    let op = if a == AluOp::Fmul { Alu::Fmul } else { Alu::Fadd };
    let unit = if op == Alu::Fmul { F32_ONE } else { F32_ZERO };
    for k in 0..2 {
        if v[k] == Val::Const(unit) && !matches!(v[1 - k], Val::Const(_)) {
            vs.note_user(Prod::Identity);
            return Ok(v[1 - k]);
        }
    }
    let x = [vs_chain16_lane(vs, v[0])?, vs_chain16_lane(vs, v[1])?];
    if op == Alu::Fmul && !vs.exact_build {
        for k in 0..2 {
            let (Val::Const(c), Val::Lane(p, 0)) = (x[k], x[1 - k]) else { continue };
            let inner = match vs.nodes[p as usize] {
                NirNode { kind: Kind::Alu(Alu::Fmul), src: [Val::Const(h), y, Val::Undef], bits: 16, width: 1 }
                | NirNode { kind: Kind::Alu(Alu::Fmul), src: [y, Val::Const(h), Val::Undef], bits: 16, width: 1 }
                    if !matches!(y, Val::Const(_)) =>
                {
                    Some((h, y))
                }
                _ => None,
            };
            let Some((h, y)) = inner else { continue };
            let r = fold16(AluOp::Fmul, c, select::f16_bits(h as u16))?;
            vs.note_user(Prod::Folded);
            return Ok(Val::Lane(vs_node16w(vs, Alu::Fmul, [Val::Const(half(r)?), y, u], 1)?, 0));
        }
    }
    let h = |v: Val| match v {
        Val::Const(c) => half(c).map(Val::Const),
        v => Ok(v),
    };
    Ok(Val::Lane(vs_node16w(vs, op, [h(x[0])?, h(x[1])?, u], 1)?, 0))
}

/// `nir_opt_vectorize` of a [`vs_chain16`] shader: two one-lane fp16
/// products of one value by constants, left unfused, are one two-lane
/// product, the constants one word in lane order, where the later one
/// stood (deqp_idxloc_vs_var_float_dl_s: `var[2]` and `var[3]`, `0.25 *
/// coords` and `0.125 * coords`, are `FMA.v2f16 r0, u5.w1, r0^.h00, 0x0.neg`
/// with u5.w1 = 0x30003400, each lane widened at its store).
pub(super) fn vectorize_cprod16(vs: &mut Nir<'_>) {
    let part = |vs: &Nir<'_>, id: u16| match vs.nodes[id as usize] {
        NirNode {
            kind: Kind::Alu(Alu::Fmul),
            src: [Val::Const(k), y @ Val::Lane(..), Val::Undef],
            bits: 16,
            width: 1,
        } if k <= 0xffff && vs_is_f16(vs, y) => Some((k, y)),
        _ => None,
    };
    let mut k = 0;
    while k < vs.len {
        let x = vs.order[k];
        k += 1;
        let Some((kx, yx)) = part(vs, x) else { continue };
        let found = (k..vs.len).find(|&j| {
            let y = vs.order[j];
            vs.block[y as usize] == vs.block[x as usize] && part(vs, y).is_some_and(|(ky, yy)| yy == yx && ky != kx)
        });
        let Some(j) = found else { continue };
        let y = vs.order[j];
        let Some((ky, _)) = part(vs, y) else { continue };
        vs.nodes[y as usize] = NirNode {
            kind: Kind::Alu(Alu::Fmul),
            src: [Val::Const(kx | (ky << 16)), yx, Val::Undef],
            bits: 16,
            width: 2,
        };
        for n in 0..vs.n {
            if n == usize::from(y) {
                continue;
            }
            for s in vs.nodes[n].src.iter_mut() {
                match *s {
                    Val::Lane(v, 0) if v == x => *s = Val::Lane(y, 0),
                    Val::Lane(v, 0) if v == y => *s = Val::Lane(y, 1),
                    Val::Pair(v, Swz::H00) if v == x => *s = Val::Pair(y, Swz::H00),
                    Val::Pair(v, Swz::H00) if v == y => *s = Val::Pair(y, Swz::H11),
                    _ => {}
                }
            }
        }
        /* what read the earlier one, and what reads that, stands after
         * the pair, in its order */
        let mut late = [0u64; MAX_NODES / 64];
        late[y as usize / 64] |= 1 << (y % 64);
        let mut to = j;
        let mut i = k;
        while i < to {
            let o = vs.order[i];
            let reads = vs.nodes[o as usize].src.iter().any(
                |s| matches!(*s, Val::Lane(v, _) | Val::Pair(v, _) if late[v as usize / 64] & (1 << (v % 64)) != 0),
            );
            if reads {
                late[o as usize / 64] |= 1 << (o % 64);
                vs.order[i..=to].rotate_left(1);
                to -= 1;
            } else {
                i += 1;
            }
        }
    }
    dce(vs, None);
}

/// A 16-bit node of one lane or two, CSE'd (`nir_opt_cse`).
pub(super) fn vs_node16w(vs: &mut Nir<'_>, op: Alu, src: [Val; 3], width: u8) -> Result<u16, MaliError> {
    let nd = NirNode { kind: Kind::Alu(op), src, bits: 16, width };
    if let Some(i) = vs.nodes[..vs.n].iter().position(|x| *x == nd) {
        return Ok(i as u16);
    }
    vs.push_node(nd)
}
