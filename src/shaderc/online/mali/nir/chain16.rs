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

/// The vertex shader stores into a mediump float vector local its own
/// lanes, in any order, times a constant (`coords = coords.yzwx * 0.5`, the
/// dEQP `shaders.indexing` loops over a matrix's columns:
/// deqp_cfold3_idx_mat3_static_static). Mesa computes the unrolled chain at
/// 16 bits on the narrowed pairs of the value the local was copied from
/// ([`vs_vchain16`]). A vec2's and a vec4's chains have byte-equal
/// references; a vec3's (its third lane narrowed alone) has none and keeps
/// its walk, as a shader with an invariant output does (its exact products
/// fold nothing: deqp_vscprod_inv_loop0_mediump, [`vs_fmul16_input`]).
pub(super) fn vs_vchain16_ok(m: &Module<'_>) -> bool {
    if m.outputs.iter().any(|o| o.is_invariant()) {
        return false;
    }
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

/// The lanes of a vector `fmul` or `fadd` of a [`Nir::chain16v`] shader are
/// each a constant fp16 holds, a 16-bit lane, the `f2f32` of one (a column
/// a select widened, read back) or, through a mediump source, a 32-bit
/// attribute lane (the `mediump vec4 coords = a_coords` the chain starts
/// from), one at least not a constant: the operation is
/// [`vs_vchain16`]'s. Any other keeps its walk.
pub(super) fn vs_vchain16_operands(
    vs: &Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    width: usize,
) -> Result<bool, MaliError> {
    let mut any = false;
    for &sk in &s[..2] {
        let narrow = medium_src(vs, m, sk)?;
        for i in 0..width {
            let v = lane(w, sk, i);
            let ok = match v {
                Val::Const(c) => half(c).is_ok(),
                v if vs_is_f16(vs, v) => true,
                Val::Lane(n, _) => match vs.nodes[n as usize] {
                    NirNode { kind: Kind::Alu(Alu::F2f32), src: [x, ..], .. } => vs_is_f16(vs, x),
                    NirNode { kind: Kind::Input { .. }, bits: 32, .. } => narrow,
                    _ => false,
                },
                _ => false,
            };
            if !ok {
                return Ok(false);
            }
            any |= !matches!(v, Val::Const(_));
        }
    }
    Ok(any)
}

/// Lane `v` of a [`vs_vchain16`] operand at 16 bits: a 32-bit attribute
/// lane is its lane of the whole vector's narrowing, cut into the load's
/// aligned pairs ([`vs_narrow_input`]: `V2F32_TO_V2F16 r0, r0^, r1^`, then
/// `V2F32_TO_V2F16 r1, r2^, r3^`, where the first 16-bit operation stands);
/// the `f2f32` of a 16-bit lane is that lane.
fn vs_vchain16_lane(vs: &mut Nir<'_>, v: Val) -> Result<Val, MaliError> {
    match v {
        Val::Lane(n, c) => match vs.nodes[n as usize] {
            NirNode { kind: Kind::Input { .. }, bits: 32, .. } => vs_narrow_input(vs, n, c),
            NirNode { kind: Kind::Alu(Alu::F2f32), src: [x, ..], .. } if vs_is_f16(vs, x) => Ok(x),
            _ => Ok(v),
        },
        v => Ok(v),
    }
}

/// The value lane `v` is a 16-bit product with a constant: the product's
/// other operand's lane and the constant's fp16 half. A two-lane product's
/// constant is one half for both lanes or, above 16 bits, a half a lane; its
/// other operand a two-lane node or the `vec2` of two halves
/// ([`vs_vec16`]).
fn vs_vchain16_inner(vs: &Nir<'_>, v: Val) -> Option<(Val, u32)> {
    let Val::Lane(p, h) = v else { return None };
    let NirNode { kind: Kind::Alu(Alu::Fmul), src, bits: 16, width } = vs.nodes[p as usize] else { return None };
    let (c, y) = match (src[0], src[1]) {
        (Val::Const(c), y) | (y, Val::Const(c)) if !matches!(y, Val::Const(_)) => (c, y),
        _ => return None,
    };
    if width == 1 {
        return (h == 0).then_some((y, c));
    }
    let c = if c > 0xffff { (c >> (16 * u32::from(h))) & 0xffff } else { c };
    let Val::Lane(yn, 0) = y else { return None };
    match vs.nodes[yn as usize] {
        NirNode { kind: Kind::Alu(Alu::Vec2), src, bits: 16, width: 2 } => Some((src[usize::from(h)], c)),
        NirNode { bits: 16, width: 2, .. } => Some((Val::Lane(yn, h), c)),
        _ => None,
    }
}

/// [`vs_vchain16_operands`]' operation as Mesa's NIR holds it, at 16 bits.
///
/// A product by one constant: the state tracker's `nir_opt_algebraic` runs
/// on the unrolled vectors, so a constant times the swizzled product with a
/// constant is `fmul(fmul(a, c), b)` of the value the chain started from
/// (nir_opt_algebraic.py:2406, inexact), the constants folded at fp16
/// ([`fold16`]) and the folded one first: the passes of `coords =
/// coords.yzwx * 0.5` are `c.yzwx * 0.5`, `0.25 * c.zwxy`, `0.125 *
/// c.wxyz`. bifrost's `nir_lower_alu_width` then cuts each vector at its
/// aligned lane pairs, a pair whose swizzle leaves one narrowed pair into
/// its lanes (`alu_is_swizzled_in_bounds`), and `nir_opt_vectorize` joins,
/// before any dead lane is dropped (bifrost_nir.c `bi_optimize_loop`), two
/// lanes that read one narrowed pair, the earlier lane first, where it
/// stood (deqp_cfold3_idx_mat3_static_static: `FMA.v2f16 r2, r0.h10,
/// 0x38000000.h11, 0x0.neg` for lanes x and w, `FMA.v2f16 r3, r1,
/// 0x38000000.h11, 0x0.neg` for y and z). So each lane is followed to the
/// value under its product and the lanes are joined by that value's pair.
/// An invariant output's exact product folds nothing.
///
/// Any other product and a sum: its aligned lane pairs ([`vs_vec16`]) and a
/// vec3's third lane alone; `fadd(a, 0.0)` is `a` as it was read.
pub(super) fn vs_vchain16(
    vs: &mut Nir<'_>,
    a: AluOp,
    v: &[[Val; 4]; 2],
    width: usize,
    out: &mut [Val; 4],
) -> Result<(), MaliError> {
    let u = Val::Undef;
    let op = if a == AluOp::Fmul { Alu::Fmul } else { Alu::Fadd };
    if let Some(k) = vs_identity16(op, v, width) {
        out[..width].copy_from_slice(&v[1 - k][..width]);
        vs.note_user(Prod::Identity);
        return Ok(());
    }
    let mut x = *v;
    for xk in x.iter_mut() {
        for l in xk.iter_mut().take(width) {
            *l = vs_vchain16_lane(vs, *l)?;
        }
    }
    let konst = |v: Val| matches!(v, Val::Const(_));
    /* the constant side second (both commute) */
    if x[0][..width].iter().all(|&l| konst(l)) && !x[1][..width].iter().all(|&l| konst(l)) {
        x.swap(0, 1);
    }
    let one = match x[1][0] {
        Val::Const(c) if x[1][..width].iter().all(|&l| l == Val::Const(c)) => Some(c),
        _ => None,
    };
    if let (Alu::Fmul, Some(c), true) = (op, one, x[0][..width].iter().all(|&l| !konst(l))) {
        /* each lane's value and the constant it is multiplied by: folded
         * (the fp32 bits of the fp16 product) or as written */
        let mut y = [u; 4];
        let mut k = [None; 4];
        for i in 0..width {
            (y[i], k[i]) = match vs_vchain16_inner(vs, x[0][i]).filter(|_| !vs.exact_build) {
                Some((inner, h)) => (inner, Some(fold16(AluOp::Fmul, c, select::f16_bits(h as u16))?)),
                None => (x[0][i], None),
            };
        }
        /* the node and aligned pair a lane is of */
        let pair = |l: Val| match l {
            Val::Lane(n, c) => Some((n, c / 2)),
            _ => None,
        };
        let mut done = [false; 4];
        for i in 0..width {
            if done[i] {
                continue;
            }
            done[i] = true;
            let mate = (i + 1..width).find(|&j| !done[j] && pair(y[j]) == pair(y[i]) && y[j] != y[i] && k[j] == k[i]);
            let (src, wd) = match (mate, k[i]) {
                (Some(j), Some(f)) => ([Val::Const(half(f)?), vs_vec16(vs, y[i], y[j])?, u], 2),
                (Some(j), None) => ([vs_vec16(vs, y[i], y[j])?, Val::Const(half(c)?), u], 2),
                (None, Some(f)) => ([Val::Const(half(f)?), y[i], u], 1),
                (None, None) => ([y[i], Val::Const(half(c)?), u], 1),
            };
            if k[i].is_some() {
                vs.note_user(Prod::Folded);
            }
            let n = vs_node16w(vs, Alu::Fmul, src, wd)?;
            out[i] = Val::Lane(n, 0);
            if let Some(j) = mate {
                out[j] = Val::Lane(n, 1);
                done[j] = true;
            }
        }
        return Ok(());
    }
    for i in (0..width).step_by(2) {
        if i + 1 == width {
            let h = |l: Val| match l {
                Val::Const(c) => half(c).map(Val::Const),
                l => Ok(l),
            };
            out[i] = match (x[0][i], x[1][i]) {
                (Val::Const(p), Val::Const(q)) => Val::Const(fold16(a, p, q)?),
                (p, q) => Val::Lane(vs_node16w(vs, op, [h(p)?, h(q)?, u], 1)?, 0),
            };
            continue;
        }
        /* a pair of constants folds, each lane rounded to fp16 */
        if let [Val::Const(p), Val::Const(q), Val::Const(r), Val::Const(t)] =
            [x[0][i], x[0][i + 1], x[1][i], x[1][i + 1]]
        {
            out[i] = Val::Const(fold16(a, p, r)?);
            out[i + 1] = Val::Const(fold16(a, q, t)?);
            continue;
        }
        let mut src = [u; 3];
        for (t, xk) in src.iter_mut().zip(x.iter()) {
            *t = match (xk[i], xk[i + 1]) {
                (Val::Const(p), Val::Const(q)) if p == q => Val::Const(half(p)?),
                (Val::Const(p), Val::Const(q)) if half(q)? != 0 => Val::Const(half(p)? | (half(q)? << 16)),
                (Val::Const(_), Val::Const(_)) => return Err(MaliError::Fp16Inexact),
                (p, q) => vs_vec16(vs, p, q)?,
            };
        }
        let n = vs_node16(vs, op, src)?;
        out[i] = Val::Lane(n, 0);
        out[i + 1] = Val::Lane(n, 1);
    }
    Ok(())
}

/// `nir_opt_shrink_vectors` of a [`vs_vchain16`] shader's folded products
/// (bifrost_nir.c `bi_optimize_late`, one run, before the late fusion): a
/// two-lane product of a constant and a narrowed pair with one lane read is
/// the product of that lane alone (deqp_cfold3_idx_mat3_static_static's
/// `0.25 * coords.x` beside the unread `0.25 * coords.y`: `FMA.v2f16 r0,
/// 0x34000000.h11, r0^.h00, r3^.h00`). A lane a `vec2` reads beside another
/// value's lane is not one: the vector Mesa cut the product out of still
/// holds both lanes when the pass runs, so that product keeps its two (the
/// same reference's `FMA.v2f16 r2, r0.h10, ..` with lane w unread).
pub(super) fn vs_vchain16_shrink(vs: &mut Nir<'_>) {
    for k in 0..vs.len {
        let id = vs.order[k];
        /* a folded product, its constant first, or (read by a select's
         * arm alone) one as written */
        let (c, y, folded) = match vs.nodes[id as usize] {
            NirNode {
                kind: Kind::Alu(Alu::Fmul),
                src: [Val::Const(c), Val::Lane(y, 0), Val::Undef],
                bits: 16,
                width: 2,
            } => (c, y, true),
            NirNode {
                kind: Kind::Alu(Alu::Fmul),
                src: [Val::Lane(y, 0), Val::Const(c), Val::Undef],
                bits: 16,
                width: 2,
            } => (c, y, false),
            _ => continue,
        };
        let lanes = match vs.nodes[y as usize] {
            NirNode { kind: Kind::Alu(Alu::Vec2), src, bits: 16, width: 2 } => [src[0], src[1]],
            NirNode { bits: 16, width: 2, .. } => [Val::Lane(y, 0), Val::Lane(y, 1)],
            _ => continue,
        };
        let mut read = [false; 2];
        let mut whole = false;
        for (r, s) in vs.uses(id) {
            let rn = vs.nodes[r as usize];
            match rn.src[s] {
                Val::Lane(_, h) if rn.width == 1 && h < 2 && folded => read[usize::from(h)] = true,
                Val::Pair(_, Swz::H00) if vs_vchain16_arm(rn, s) => read[0] = true,
                Val::Pair(_, Swz::H11) if vs_vchain16_arm(rn, s) => read[1] = true,
                _ => whole = true,
            }
        }
        if whole || read[0] == read[1] {
            continue;
        }
        let h = usize::from(read[1]);
        let c = if c > 0xffff { (c >> (16 * h)) & 0xffff } else { c };
        vs.nodes[id as usize].width = 1;
        vs.nodes[id as usize].src =
            if folded { [Val::Const(c), lanes[h], Val::Undef] } else { [lanes[h], Val::Const(c), Val::Undef] };
        if h == 1 {
            for n in 0..vs.n {
                for s in vs.nodes[n].src.iter_mut() {
                    if *s == Val::Lane(id, 1) {
                        *s = Val::Lane(id, 0);
                    } else if *s == Val::Pair(id, Swz::H11) {
                        *s = Val::Pair(id, Swz::H00);
                    }
                }
            }
        }
    }
}

/// Source `s` of node `rn` is an arm of a [`vs_vchain16_select`] select.
fn vs_vchain16_arm(rn: NirNode, s: usize) -> bool {
    matches!(rn, NirNode { kind: Kind::Alu(Alu::Bcsel), bits: 16, width: 2, .. }) && s > 0
}

/// A shader [`vs_vchain16`] built operations for is one whose words are
/// Mesa's (deqp_cfold3_idx_mat3_static_static, _idx_tmp_vec4_static_static,
/// deqp_vscprod_idx_matrix_mat2_static): every loop unrolled, no `if` kept,
/// and its own code attribute loads, their narrowings, 16-bit products,
/// sums and `vec2`s and the outputs' `f2f32`s alone. With anything else (a
/// kept read loop, a run-time index's selects, a lane write's `MUX`) Mesa's
/// words are not this walk's, and the shader keeps the constant product's
/// refusal. A constant-index lane write's select and a uniform-indexed
/// read's bisection are the chain's own forms ([`vs_vchain16_select`],
/// [`vs_vchain16_index`]: deqp_cfold4_idx_vecsub_vec2_component,
/// deqp_cfold4_idx_mat4_static_dyn).
pub(super) fn vs_vchain16_plain(vs: &Nir<'_>) -> bool {
    vs.nloops == 0
        && vs.live_ifs().next().is_none()
        && vs.order[..vs.len].iter().filter(|&&n| usize::from(n) < vs.user_end).all(|&n| {
            let nd = vs.nodes[n as usize];
            match nd.kind {
                Kind::Input { .. } | Kind::Uniform { .. } => nd.bits == 32,
                Kind::Alu(Alu::F2f16 | Alu::Fmul | Alu::Fadd | Alu::Vec2) => nd.bits == 16,
                Kind::Alu(Alu::F2f32) => vs_is_f16(vs, nd.src[0]),
                /* [`vs_vchain16_index`]'s bisection of a uniform index */
                Kind::Alu(Alu::Icmp(Cmpf::Lt)) => {
                    nd.bits == 32
                        && matches!(nd.src, [Val::Lane(u, 0), Val::Const(_), Val::Undef]
                            if matches!(vs.nodes[u as usize].kind, Kind::Uniform { .. }))
                }
                /* the selects of [`vs_vchain16_select`] (a constant mask)
                 * and [`vs_vchain16_index`] (a bisecting compare) */
                Kind::Alu(Alu::Bcsel) => {
                    nd.bits == 16
                        && nd.width == 2
                        && match nd.src[0] {
                            Val::Lane(c, 0) => matches!(
                                vs.nodes[c as usize],
                                NirNode { kind: Kind::Alu(Alu::Vec2), src: [Val::Const(_), Val::Const(_), _], .. }
                                    | NirNode { kind: Kind::Alu(Alu::Icmp(Cmpf::Lt)), bits: 32, .. }
                            ),
                            _ => false,
                        }
                }
                _ => false,
            }
        })
}

/// A 16-bit node of one lane or two, CSE'd (`nir_opt_cse`).
pub(super) fn vs_node16w(vs: &mut Nir<'_>, op: Alu, src: [Val; 3], width: u8) -> Result<u16, MaliError> {
    let nd = NirNode { kind: Kind::Alu(op), src, bits: 16, width };
    if let Some(i) = vs.nodes[..vs.n].iter().position(|x| *x == nd) {
        return Ok(i as u16);
    }
    vs.push_node(nd)
}

/// A [`Nir::chain16v`] shader's vector insert at a constant index: the
/// front end's `bcsel(i == ivec(0, 1, ..), x, old)` of `tmp[i] = x` once the
/// loop is unrolled (deqp_cfold4_idx_vecsub_vec2_component), every lane's
/// condition a constant, one aligned pair's at least mixed, no arm lane
/// undefined (`nir_opt_undef` takes the defined one first) and every arm
/// lane one [`vs_vchain16_operands`] takes. Mesa's `nir_opt_algebraic`
/// matches a constant condition only when every lane it reads holds one
/// value, so the select of a mixed pair stays ([`vs_vchain16_select`]).
pub(super) fn vs_vchain16_select_ok(
    vs: &Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    width: usize,
) -> Result<bool, MaliError> {
    let cond = |i: usize| match lane(w, s[0], i) {
        Val::Const(c @ (0 | u32::MAX)) => Some(c),
        _ => None,
    };
    if (0..width).any(|i| cond(i).is_none()) {
        return Ok(false);
    }
    let mixed = (0..width / 2).any(|p| cond(2 * p) != cond(2 * p + 1));
    let undef = (0..width).any(|i| lane(w, s[1], i) == Val::Undef || lane(w, s[2], i) == Val::Undef);
    if !mixed || undef {
        return Ok(false);
    }
    vs_vchain16_operands(vs, m, w, &[s[1], s[2], s[2]], width)
}

/// [`vs_vchain16_select_ok`]'s select as Mesa's NIR holds it: bifrost's
/// `nir_lower_alu_width` cuts it at its aligned pairs, where a pair whose
/// two conditions are one constant is that arm (`bcsel(true, a, b)`), and
/// a mixed pair is a 16-bit select of the narrowed arms under the
/// constant mask, `MUX.v2i16 r0, r0^.h00, r1^.h00, u5.w1` with u5.w1 =
/// 0xffff0000 (deqp_cfold4_idx_vecsub_vec2_component). An arm whose two
/// lanes are one lane is that lane in both halves.
pub(super) fn vs_vchain16_select(
    vs: &mut Nir<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    width: usize,
    out: &mut [Val; 4],
) -> Result<(), MaliError> {
    let cond = |i: usize| lane(w, s[0], i) != Val::Const(0);
    for i in (0..width).step_by(2) {
        let j = i + 1;
        if j == width || cond(i) == cond(j) {
            for l in i..width.min(i + 2) {
                out[l] = lane(w, s[if cond(l) { 1 } else { 2 }], l);
            }
            continue;
        }
        let mut arm = [Val::Undef; 2];
        for (k, a) in arm.iter_mut().enumerate() {
            let x = vs_vchain16_lane(vs, lane(w, s[k + 1], i))?;
            let y = vs_vchain16_lane(vs, lane(w, s[k + 1], j))?;
            *a = match (x, y) {
                (Val::Lane(n, c), Val::Lane(n2, c2)) if n == n2 && c == c2 && c < 2 => {
                    Val::Pair(n, if c == 0 { Swz::H00 } else { Swz::H11 })
                }
                _ => vs_vec16(vs, x, y)?,
            };
        }
        let half = |b: bool| Val::Const(if b { 0xffff } else { 0 });
        let mask = vs_node16(vs, Alu::Vec2, [half(cond(i)), half(cond(j)), Val::Undef])?;
        let n = vs_node16w(vs, Alu::Bcsel, [Val::Lane(mask, 0), arm[0], arm[1]], 2)?;
        out[i] = Val::Lane(n, 0);
        out[j] = Val::Lane(n, 1);
    }
    Ok(())
}

/// The index and the constant of the front end's `ieq(i, k)` (a vector
/// read at a run-time index, `lower.rs`), every lane the same constant.
fn vs_ieq_index(m: &Module<'_>, c: ir::Src) -> Option<(ir::Src, u32)> {
    let Some(&IrOp::Alu(AluOp::Ieq, [i, k, _])) = m.def(c.val) else { return None };
    let Some(IrOp::ConstI32(v)) = m.def(k.val) else { return None };
    let first = v.first().copied()?;
    let uniform = k.swizzle.iter().all(|&l| v.get(l as usize) == Some(&first));
    if !uniform || matches!(m.def(i.val), Some(IrOp::ConstI32(_))) {
        return None;
    }
    Some((i, first as u32))
}

/// A [`Nir::chain16v`] shader's read of an array of mediump vectors (a
/// matrix's columns) at a run-time index: the front end's
/// `bcsel(i == 0, a[0], bcsel(i == 1, a[1], ..))`, of which this is the
/// outermost select, two to four entries of two or four lanes, each lane
/// one [`vs_vchain16_operands`] takes. The entries, in order, and their
/// count.
pub(super) fn vs_vchain16_index_ok(
    vs: &Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    width: usize,
) -> Result<Option<([ir::Src; 4], usize)>, MaliError> {
    const WHOLE: [u8; 4] = [0, 1, 2, 3];
    if !width.is_multiple_of(2) || s[0].swizzle.iter().any(|&l| l != s[0].swizzle[0]) {
        return Ok(None);
    }
    let Some((i, 0)) = vs_ieq_index(m, s[0]) else { return Ok(None) };
    if matches!(lane(w, i, 0), Val::Const(_) | Val::Undef) {
        return Ok(None);
    }
    let mut ent = [s[1]; 4];
    let mut n = 1;
    let mut rest = s[2];
    loop {
        if rest.swizzle != WHOLE {
            return Ok(None);
        }
        let next = match m.def(rest.val) {
            Some(&IrOp::Alu(AluOp::Bcsel, [c, t, e])) => match vs_ieq_index(m, c) {
                Some((j, k)) if j.val == i.val && j.swizzle[0] == i.swizzle[0] && k as usize == n => Some((t, e)),
                _ => None,
            },
            _ => None,
        };
        match next {
            Some((t, e)) if n < 3 => {
                ent[n] = t;
                n += 1;
                rest = e;
            }
            _ => break,
        }
    }
    ent[n] = rest;
    n += 1;
    for e in &ent[..n] {
        if !vs_vchain16_operands(vs, m, w, &[*e, *e, *e], width)? {
            return Ok(None);
        }
    }
    Ok(Some((ent, n)))
}

/// [`vs_vchain16_index_ok`]'s read as Mesa's NIR holds it:
/// `nir_lower_indirect_derefs` selects from the array by bisecting the
/// index with `ilt` (nir_builder.c `_nir_select_from_array_helper`, the
/// lower half first), and bifrost's `nir_lower_alu_width` cuts each vector
/// select at its aligned pairs, an entry's pair of two narrowed values a
/// `vec2` made before its select (deqp_cfold4_idx_mat4_static_dyn:
/// `ICMP_OR.s32.lt.m1 r9, u5.w1, 0x1000000.b3, r8`, `MKVEC.v2i16 r10, r2.h0,
/// r3.h0`, `MUX.v2i16 r11, r10, r0, r9.h00`).
pub(super) fn vs_vchain16_index(
    vs: &mut Nir<'_>,
    w: &Walk<'_>,
    i: ir::Src,
    ent: &[ir::Src],
    width: usize,
    out: &mut [Val; 4],
) -> Result<(), MaliError> {
    /* a subtree: an entry, or the selects of its pairs */
    #[derive(Clone, Copy)]
    enum Part {
        Entry(ir::Src),
        Pairs([Val; 2]),
    }
    fn pair(vs: &mut Nir<'_>, w: &Walk<'_>, p: Part, k: usize) -> Result<Val, MaliError> {
        match p {
            Part::Pairs(v) => Ok(v[k]),
            Part::Entry(e) => {
                let x = vs_vchain16_lane(vs, lane(w, e, 2 * k))?;
                let y = vs_vchain16_lane(vs, lane(w, e, 2 * k + 1))?;
                vs_vec16(vs, x, y)
            }
        }
    }
    fn half(
        vs: &mut Nir<'_>,
        w: &Walk<'_>,
        i: Val,
        ent: &[ir::Src],
        start: usize,
        end: usize,
        width: usize,
    ) -> Result<Part, MaliError> {
        if end - start == 1 {
            return Ok(Part::Entry(ent[start]));
        }
        let mid = start + (end - start) / 2;
        let lo = half(vs, w, i, ent, start, mid, width)?;
        let hi = half(vs, w, i, ent, mid, end, width)?;
        /* the entries' pairs stand before the compare: they are the
         * vectors' own, cut where the vectors stood, and `nir_opt_move`
         * moves each right before its select */
        let mut te = [[Val::Undef; 2]; 2];
        for (k, x) in te.iter_mut().enumerate().take(width / 2) {
            *x = [pair(vs, w, lo, k)?, pair(vs, w, hi, k)?];
        }
        let c = vs.alu(Alu::Icmp(Cmpf::Lt), i, Val::Const(mid as u32), Val::Undef)?;
        let mut v = [Val::Undef; 2];
        for (vk, [t, e]) in v.iter_mut().zip(te).take(width / 2) {
            *vk = Val::Lane(vs_node16w(vs, Alu::Bcsel, [c, t, e], 2)?, 0);
        }
        Ok(Part::Pairs(v))
    }
    let Part::Pairs(v) = half(vs, w, lane(w, i, 0), ent, 0, ent.len(), width)? else {
        return Err(MaliError::Defect(Defect::IrIndex));
    };
    for l in 0..width {
        let Val::Lane(n, _) = v[l / 2] else { return Err(MaliError::Defect(Defect::IrIndex)) };
        out[l] = Val::Lane(n, (l % 2) as u8);
    }
    Ok(())
}
