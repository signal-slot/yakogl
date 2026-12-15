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

/// `nir_opt_vectorize` of a [`vs_chain16`] or [`vs_chain16v`] shader: two
/// one-lane fp16 products of one value by constants, left unfused, are one
/// two-lane product, the constants one word in lane order, where the
/// earlier one stood (`instr_try_combine` builds after the first of the
/// pair; both read the one value, defined before either):
/// deqp_idxloc_vs_var_float_dl_s's `var[2]` and `var[3]`, `0.25 * coords`
/// and `0.125 * coords`, are `FMA.v2f16 r0, u5.w1, r0^.h00, 0x0.neg` with
/// u5.w1 = 0x30003400, each lane widened at its store;
/// deqp_cfold3_idx_tmp_vec3_dyn_dyn's lone z lane of the second and third
/// passes is `FMA.v2f16 r5, u7.w1, r1.h00, 0x0.neg` before the third pass's
/// x, y pair.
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
        vs.nodes[x as usize] = NirNode {
            kind: Kind::Alu(Alu::Fmul),
            src: [Val::Const(kx | (ky << 16)), yx, Val::Undef],
            bits: 16,
            width: 2,
        };
        for n in 0..vs.n {
            if n == usize::from(x) {
                continue;
            }
            for s in vs.nodes[n].src.iter_mut() {
                match *s {
                    Val::Lane(v, 0) if v == y => *s = Val::Lane(x, 1),
                    Val::Pair(v, Swz::H00) if v == y => *s = Val::Pair(x, Swz::H11),
                    _ => {}
                }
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

/// The local is a mediump vector the vertex shader multiplies by a
/// constant again and again, its own lanes under any swizzle (`coords =
/// coords * 0.5`, `coords = coords.yzwx * 0.5` in a loop: the dEQP
/// `shaders.indexing` vector, matrix and varying cases,
/// deqp_cfold3_idx_tmp_vec4_static_static, deqp_cfold3_idx_mat3_static_static).
/// lower_precision narrows the local where it is assigned and computes the
/// chain at 16 bits, so nir_opt_algebraic.py:2406 folds each pass's
/// constants at fp16 ([`vs_chain16v`]), as [`vs_chain16`] does for a scalar.
pub(super) fn vs_chain16v_local(m: &Module<'_>, local: ir::LocalId) -> bool {
    let vector = m.locals.get(local.0 as usize).is_some_and(|d| d.ty.comps >= 2 && d.ty.scalar == ir::ScalarType::F32);
    if !vector || local_class_of(m, local).ok() != Some(Prec::Medium) {
        return false;
    }
    m.instrs.iter().any(|op| {
        let IrOp::StoreLocal { local: l, index: None, src, .. } = op else { return false };
        if *l != local {
            return false;
        }
        let Some(IrOp::Alu(AluOp::Fmul, s)) = m.def(src.val) else { return false };
        let konst = |x: ir::Src| matches!(m.def(x.val), Some(IrOp::ConstF32(_)));
        let own = |x: ir::Src| {
            matches!(m.def(x.val), Some(IrOp::LoadLocal { local: l, index: None, comps }) if *l == local && *comps >= 2)
        };
        (konst(s[0]) && own(s[1])) || (own(s[0]) && konst(s[1]))
    })
}

/// A vector local of [`vs_chain16v_local`] in the shader.
pub(super) fn vs_chain16v_ok(m: &Module<'_>) -> bool {
    (0..m.locals.len()).any(|l| vs_chain16v_local(m, ir::LocalId(l as u32)))
}

/// The lanes of a [`vs_chain16v_local`] that are 32-bit attribute lanes
/// (`mediump vec4 coords = vec4(a_coords)`), narrowed where the walk first
/// reads the local out of a kept loop, which is right after its assignment
/// (the loop the walk unrolls reads it first): lower_precision's `f2fmp`
/// where the local is assigned, cut into the load's aligned lane pairs of
/// the local's lanes (`V2F32_TO_V2F16 r0, r0^, r1^`), a lane whose pair
/// partner is not the local's narrowed alone, the load cut at it
/// ([`SCALAR_F2F16`]: `vec3(a_coords)` is `LD_ATTR_IMM.v3` and `FADD.f32
/// r1.h0, r2^, 0x0.neg`, deqp_cfold3_idx_tmp_vec3_dyn_dyn). CSE'd. A kept loop's carried pairs are
/// [`vs_kept_begin`]'s.
pub(super) fn vs_chain16v_narrow(vs: &mut Nir<'_>, lanes: &mut [Val; 4], comps: usize) -> Result<(), MaliError> {
    let u = Val::Undef;
    let input = |vs: &Nir<'_>, v: Val| match v {
        Val::Lane(n, l) if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Input { .. }, bits: 32, .. }) => {
            Some((n, l))
        }
        _ => None,
    };
    let orig = *lanes;
    for i in 0..comps.min(4) {
        let Some((n, l)) = input(vs, orig[i]) else { continue };
        let whole = orig[..comps.min(4)].contains(&Val::Lane(n, l ^ 1));
        let pair = NirNode {
            kind: Kind::Alu(Alu::F2f16),
            src: [Val::Lane(n, l & !1), Val::Lane(n, l | 1), u],
            bits: 16,
            width: 2,
        };
        let made = vs.nodes[..vs.n].iter().position(|y| *y == pair);
        lanes[i] = match (whole, made) {
            (_, Some(f)) => Val::Lane(f as u16, l & 1),
            (true, None) => Val::Lane(vs.push_node(pair)?, l & 1),
            (false, None) => Val::Lane(vs_node16w(vs, Alu::F2f16, [Val::Lane(n, l), u, SCALAR_F2F16], 1)?, 0),
        };
    }
    Ok(())
}

/// The 32-bit attribute lane a [`vs_chain16v_narrow`] lane narrows, which
/// a varying store reads in its place: lower_precision's `f2fmp` of the
/// local under the store's `f2f32` is the lane itself
/// (nir_opt_algebraic.py's `f2f32(f2fmp(a))`: deqp_cfold3_idx_varying_vec3_dyn_static
/// stores `var[0]` from the load's registers, `STORE.i32.estream.slot2
/// @r2`, and narrows them only for the first product). None for any
/// other lane.
pub(super) fn vs_chain16v_wide(vs: &Nir<'_>, v: Val) -> Option<Val> {
    let Val::Lane(f, c) = v else { return None };
    let nd = vs.nodes[f as usize];
    /* the lane widened already (a store at the loop's counter, held until
     * the walk knows the index) */
    if let NirNode { kind: Kind::Alu(Alu::F2f32), src: [x, ..], bits: 32, width: 1 } = nd {
        return vs_chain16v_wide(vs, x).filter(|_| vs_is_f16(vs, x));
    }
    if nd.kind != Kind::Alu(Alu::F2f16) || nd.bits != 16 {
        return None;
    }
    let x = match nd.width {
        2 => nd.src[c as usize],
        _ if c == 0 && nd.src[2] == SCALAR_F2F16 => nd.src[0],
        _ => return None,
    };
    match x {
        Val::Lane(n, _) if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Input { .. }, bits: 32, .. }) => {
            Some(x)
        }
        _ => None,
    }
}

/// A select on constant conditions in a [`vs_chain16v_ok`] shader: the
/// front end's `bcsel(i == k, x, old)` of a store into a matrix column or
/// array element at an unrolled loop's counter (one condition for every
/// lane), or its `bcsel(i == ivec3(0, 1, 2), x.xxx, old)` of a lane write
/// (`tmp[i] = coords.x`, GLSL's `lower_vector_insert`). Each lane is the
/// arm its condition picks, as it is: GLSL IR's unrolling makes the
/// index a constant before lower_precision, so the 16-bit lanes stay
/// 16-bit. An aligned pair of 16-bit lanes whose two conditions differ
/// is one `bcsel` of the pair on the constant mask (`nir_lower_alu_width`
/// keeps the pair; no rule folds a condition that is not one value):
/// `MUX.v2i16 r0, r0^.h00, r2^.h00, u5.w1`, u5.w1 = 0xffff0000
/// (deqp_cfold3_idx_vecsub_vec3_direct). An undefined lane of the arm
/// left is the other lane of its pair (nir_opt_undef.c: the store into the
/// lanes not yet written).
pub(super) fn vs_chain16v_select(
    vs: &mut Nir<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    width: usize,
    out: &mut [Val; 4],
) -> Result<(), MaliError> {
    let pick = |i: usize| lane(w, s[if lane(w, s[0], i) != Val::Const(0) { 1 } else { 2 }], i);
    for (i, o) in out.iter_mut().enumerate().take(width) {
        *o = pick(i);
    }
    /* the pair's two lanes as one fp16 pair: one lane twice is its
     * broadcast, an undefined one the other */
    let pair16 = |vs: &mut Nir<'_>, a: Val, b: Val| -> Result<Option<Val>, MaliError> {
        let (a, b) = match (a, b) {
            (Val::Undef, v) | (v, Val::Undef) => (v, v),
            p => p,
        };
        if !vs_is_f16(vs, a) || !vs_is_f16(vs, b) {
            return Ok(None);
        }
        match (a, b) {
            (Val::Lane(n, c), Val::Lane(m, d)) if n == m && c == d => {
                Ok(Some(Val::Pair(n, if c == 0 { Swz::H00 } else { Swz::H11 })))
            }
            _ => vs_vec16(vs, a, b).map(Some),
        }
    };
    for k in (0..width.saturating_sub(1)).step_by(2) {
        let (c0, c1) = (lane(w, s[0], k) != Val::Const(0), lane(w, s[0], k + 1) != Val::Const(0));
        if c0 == c1 || out[k] == Val::Undef || out[k + 1] == Val::Undef {
            continue;
        }
        let Some(t) = pair16(vs, lane(w, s[1], k), lane(w, s[1], k + 1))? else { continue };
        let Some(e) = pair16(vs, lane(w, s[2], k), lane(w, s[2], k + 1))? else { continue };
        let mask = if c0 { 0xffff } else { 0xffff_0000 };
        let n = vs_node16(vs, Alu::Bcsel, [Val::Const(mask), t, e])?;
        out[k] = Val::Lane(n, 0);
        out[k + 1] = Val::Lane(n, 1);
    }
    Ok(())
}

/// The most elements a [`vs_chain16v_read`] reads among.
const READ_MAX: usize = 16;

/// The front end's run-time element read of a [`vs_chain16v_ok`] shader's
/// fp16 array or matrix (`tmp[ui_zero]`: `bcsel(i == 0, a[0], bcsel(i ==
/// 1, a[1], ..))` in every lane, whose outermost select this is): the
/// index and, per lane, the elements' lanes in order and their count.
/// None for any other select.
#[allow(clippy::type_complexity)]
fn chain16v_read(
    vs: &Nir<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    width: usize,
) -> Option<(Val, [[Val; 4]; READ_MAX], usize)> {
    let eq = |c: Val| match c {
        Val::Lane(n, 0) => match vs.nodes[n as usize] {
            NirNode {
                kind: Kind::Alu(Alu::Icmp(Cmpf::Eq)),
                src: [i, Val::Const(k), Val::Undef],
                bits: 32,
                width: 1,
            } if !matches!(i, Val::Const(_)) => Some((i, k)),
            _ => None,
        },
        _ => None,
    };
    let f16 = |v: Val| vs_lane16(vs, v, false).filter(|&x| vs_is_f16(vs, x) && !matches!(x, Val::Const(_)));
    let mut leaves = [[Val::Undef; 4]; READ_MAX];
    let mut count = 0;
    let mut index = Val::Undef;
    for l in 0..width {
        let (i, 0) = eq(lane(w, s[0], l))? else { return None };
        if l > 0 && i != index {
            return None;
        }
        index = i;
        leaves[0][l] = f16(lane(w, s[1], l))?;
        let mut n = 1;
        let mut rest = lane(w, s[2], l);
        loop {
            let next = match rest {
                Val::Lane(m, 0) => match vs.nodes[m as usize] {
                    NirNode { kind: Kind::Alu(Alu::Bcsel), src: [c, t, e], bits: 16, width: 1 } => {
                        eq(c).filter(|&(j, k)| j == i && k as usize == n).map(|_| (t, e))
                    }
                    _ => None,
                },
                _ => None,
            };
            match next {
                Some((t, e)) if n + 1 < READ_MAX => {
                    leaves[n][l] = f16(t)?;
                    n += 1;
                    rest = e;
                }
                _ => break,
            }
        }
        leaves[n][l] = f16(rest)?;
        n += 1;
        if l > 0 && n != count {
            return None;
        }
        count = n;
    }
    (count >= 2).then_some((index, leaves, count))
}

/// [`chain16v_read`] finds the select's read.
pub(super) fn vs_chain16v_read_ok(vs: &Nir<'_>, w: &Walk<'_>, s: &[ir::Src; 3], width: usize) -> bool {
    width >= 1 && chain16v_read(vs, w, s, width).is_some()
}

/// [`chain16v_read`]'s read as Mesa builds it: `nir_lower_indirect_derefs`
/// bisects the index with `ilt` (`if (i < mid)` the lower half, else the
/// upper; nir_lower_indirect_derefs.c `emit_indirect_load_store_deref`),
/// `nir_opt_peephole_select` makes the `if`s selects, and
/// `nir_lower_alu_width` keeps each select of an element's aligned fp16
/// pair whole, a lane alone its own (deqp_cfold3_idx_tmp_vec3_dyn_dyn's
/// `ICMP_OR.s32.lt.m1 r8, u5.w1, 0x1000000.b3, r7`, `MUX.v2i16 r9, r2, r0,
/// r8.h00`, `MUX.v2i16 r8, r3.h00, r1.h00, r8^.h00`; a matrix column's pair
/// of two values' halves its `vec2`, deqp_cfold4_idx_mat4_static_dyn's
/// `MKVEC.v2i16 r10, r2.h0, r3.h0`). The lower half first, then the upper
/// half, then the compare that joins them; each level's selects in lane
/// order.
pub(super) fn vs_chain16v_read(
    vs: &mut Nir<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    width: usize,
    out: &mut [Val; 4],
) -> Result<(), MaliError> {
    let (i, leaves, n) = chain16v_read(vs, w, s, width).ok_or(MaliError::Defect(Defect::IrIndex))?;
    /* the element's pairs: (lane, two lanes?) */
    let mut groups = [(0usize, false); 4];
    let mut ng = 0;
    let mut l = 0;
    while l < width {
        let two = l + 1 < width;
        groups[ng] = (l, two);
        ng += 1;
        l += if two { 2 } else { 1 };
    }
    fn half(
        vs: &mut Nir<'_>,
        i: Val,
        leaves: &[[Val; 4]; READ_MAX],
        groups: &[(usize, bool)],
        start: usize,
        end: usize,
    ) -> Result<[Val; 4], MaliError> {
        let mut v = [Val::Undef; 4];
        if end - start == 1 {
            for (g, &(l, two)) in groups.iter().enumerate() {
                v[g] = if two { vs_vec16(vs, leaves[start][l], leaves[start][l + 1])? } else { leaves[start][l] };
            }
            return Ok(v);
        }
        let mid = start + (end - start) / 2;
        let lo = half(vs, i, leaves, groups, start, mid)?;
        let hi = half(vs, i, leaves, groups, mid, end)?;
        let c = vs.alu(Alu::Icmp(Cmpf::Lt), i, Val::Const(mid as u32), Val::Undef)?;
        for (g, &(_, two)) in groups.iter().enumerate() {
            let nd = NirNode {
                kind: Kind::Alu(Alu::Bcsel),
                src: [c, lo[g], hi[g]],
                bits: 16,
                width: if two { 2 } else { 1 },
            };
            v[g] = Val::Lane(vs.push_node(nd)?, 0);
        }
        Ok(v)
    }
    let v = half(vs, i, &leaves, &groups[..ng], 0, n)?;
    for (g, &(l, two)) in groups[..ng].iter().enumerate() {
        let Val::Lane(m, 0) = v[g] else { return Err(MaliError::Defect(Defect::IrIndex)) };
        out[l] = Val::Lane(m, 0);
        if two {
            out[l + 1] = Val::Lane(m, 1);
        }
    }
    Ok(())
}

/// The operand `y` and fp32 constant of lane `v` when it is a lane of a
/// 16-bit product of a value with a constant ([`vs_chain16v`]'s chain): a
/// one-lane product's, or lane `c` of a two-lane product of a whole fp16
/// pair, its constant one half for both lanes or one each.
fn cprod16_lane(vs: &Nir<'_>, v: Val) -> Option<(u32, Val)> {
    let Val::Lane(p, c) = v else { return None };
    let nd = vs.nodes[p as usize];
    if nd.kind != Kind::Alu(Alu::Fmul) || nd.bits != 16 {
        return None;
    }
    let (h, y) = match (nd.src[0], nd.src[1]) {
        (Val::Const(h), y) | (y, Val::Const(h)) if !matches!(y, Val::Const(_)) => (h, y),
        _ => return None,
    };
    match (nd.width, y) {
        (1, Val::Lane(..)) if c == 0 => Some((select::f16_bits(h as u16), y)),
        (2, Val::Lane(f, 0)) if vs.nodes[f as usize].width == 2 && vs.nodes[f as usize].bits == 16 => {
            let hh = if h > 0xffff { h >> (16 * u32::from(c)) & 0xffff } else { h };
            Some((select::f16_bits(hh as u16), vec2_lane(vs, Val::Lane(f, c))))
        }
        _ => None,
    }
}

/// Lane `v` of a 16-bit `vec2` is the half it was built of (the pair a
/// swizzle crossing two values' lanes joined, `r0.h10`): the operand the
/// folded product reads, which `nir_opt_vectorize` joins by its source.
fn vec2_lane(vs: &Nir<'_>, v: Val) -> Val {
    match v {
        Val::Lane(f, c) => match vs.nodes[f as usize] {
            NirNode { kind: Kind::Alu(Alu::Vec2), src, bits: 16, width: 2 }
                if matches!(src[c as usize], Val::Lane(..)) && vs_is_f16(vs, src[c as usize]) =>
            {
                src[c as usize]
            }
            _ => v,
        },
        _ => v,
    }
}

/// `nir_opt_shrink_vectors` of a [`vs_chain16v`] shader's products before
/// the late fusion: a two-lane fp16 product of a pair by one constant
/// whose high lane nothing reads is the product of the low lane alone, the
/// constant where it stood: deqp_cfold3_idx_mat3_static_static's third
/// column x is `0.25 * coords.x`, the y beside it dead (`FMA.v2f16 r0,
/// 0x34000000.h11, r0^.h00, r3^.h00` once fused); a pair a crossing
/// swizzle joined reads the half it was built of
/// (deqp_cfold3_idx_vecsub_vec3_direct: `coords.yzx * 0.5` with only
/// `coords.y * 0.5` read, `FMA.v2f16 r2, r0.h11, 0x38000000.h11, 0x0.neg`).
/// Last first, as `shrink`'s.
pub(super) fn shrink_cprod16(vs: &mut Nir<'_>) {
    for k in (0..vs.len).rev() {
        let id = vs.order[k];
        let nd = vs.nodes[id as usize];
        if nd.kind != Kind::Alu(Alu::Fmul) || nd.bits != 16 || nd.width != 2 {
            continue;
        }
        let ck = match (nd.src[0], nd.src[1]) {
            (Val::Const(c), Val::Lane(_, 0)) if c <= 0xffff => 0,
            (Val::Lane(_, 0), Val::Const(c)) if c <= 0xffff => 1,
            _ => continue,
        };
        let Val::Lane(x, 0) = nd.src[1 - ck] else { continue };
        if vs.nodes[x as usize].width != 2 || vs.nodes[x as usize].bits != 16 {
            continue;
        }
        let high = vs.uses(id).any(|(u, s)| {
            let un = vs.nodes[u as usize];
            match un.src[s] {
                Val::Lane(_, 0) => un.bits == 16 && un.width == 2 && matches!(un.kind, Kind::Alu(_)),
                Val::Pair(_, Swz::H00) => false,
                _ => true,
            }
        });
        if !high && vs.uses(id).next().is_some() {
            let mut src = [Val::Undef; 3];
            src[ck] = nd.src[ck];
            src[1 - ck] = vec2_lane(vs, Val::Lane(x, 0));
            vs.nodes[id as usize].width = 1;
            vs.nodes[id as usize].src = src;
        }
    }
    dce(vs, None);
}

/// A mediump vector product of a [`vs_chain16v_ok`] shader with a constant
/// in every lane, whose other side's lanes are 16-bit lanes: the side of
/// the constant. Any other keeps its walk.
pub(super) fn vs_chain16v_operands(
    vs: &Nir<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    width: usize,
) -> Result<Option<usize>, MaliError> {
    if width < 2 {
        return Ok(None);
    }
    for k in 0..2 {
        let konst = (0..width).all(|i| matches!(lane(w, s[k], i), Val::Const(c) if half(c).is_ok()));
        let lanes = (0..width).all(|i| vs_is_f16(vs, lane(w, s[1 - k], i)));
        if konst && lanes {
            return Ok(Some(k));
        }
    }
    Ok(None)
}

/// [`vs_chain16v_operands`]' product as Mesa's NIR holds it.
/// lower_precision computes it at 16 bits; a constant times a product with a
/// constant is `fmul(fmul(a, c), b)` (nir_opt_algebraic.py:2406, inexact),
/// the constants folded at fp16 ([`fold16`]) and the folded one first
/// (deqp_cfold3_idx_tmp_vec4_static_static's `FMA.v2f16 r2, 0x34000000.h11,
/// r0, r2^` once [`fuse`] takes the sum); an invariant output's exact
/// product keeps both. `nir_lower_alu_width` cuts the product into its
/// lanes where a swizzle crosses the operand's pairs
/// (`alu_is_swizzled_in_bounds`) and `nir_opt_vectorize` joins the two
/// lanes of one value, the joined operation where the earlier one stood, a
/// lane alone its own one-lane operation (deqp_cfold3_idx_mat3_static_static:
/// `coords.yzwx * 0.5` is `FMA.v2f16 r2, r0.h10, 0x38000000.h11, 0x0.neg`
/// and `FMA.v2f16 r3, r1, 0x38000000.h11, 0x0.neg`), as
/// [`vs_alu16_by_source`] does for a kept loop's pairs; two lanes of one
/// value with two constants are one word, the halves in lane order.
pub(super) fn vs_chain16v(
    vs: &mut Nir<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    k: usize,
    width: usize,
    out: &mut [Val; 4],
) -> Result<(), MaliError> {
    let u = Val::Undef;
    let mut c = [0u32; 4];
    let mut y = [u; 4];
    for i in 0..width {
        let Val::Const(ci) = lane(w, s[k], i) else { return Err(MaliError::Defect(Defect::IrIndex)) };
        c[i] = ci;
        y[i] = lane(w, s[1 - k], i);
    }
    /* the fold: every lane a product with a constant */
    let folded = !vs.exact_build && (0..width).all(|i| cprod16_lane(vs, y[i]).is_some());
    if folded {
        for i in 0..width {
            let (h, yi) = cprod16_lane(vs, y[i]).ok_or(MaliError::Defect(Defect::IrIndex))?;
            c[i] = fold16(AluOp::Fmul, c[i], h)?;
            y[i] = yi;
        }
        vs.note_user(Prod::Folded);
    }
    /* the constant where the source has it, the folded one first */
    let first = folded || k == 0;
    let src = |kk: Val, v: Val| if first { [kk, v, u] } else { [v, kk, u] };
    let source = |v: Val| match v {
        Val::Lane(n, _) => n,
        _ => u16::MAX,
    };
    let mut done = [false; 4];
    for i in 0..width {
        if done[i] {
            continue;
        }
        match (i + 1..width)
            .find(|&j| !done[j] && source(y[j]) == source(y[i]) && vs.nodes[source(y[i]) as usize].width == 2)
        {
            Some(j) => {
                let v = vs_vec16(vs, y[i], y[j])?;
                let (a, b) = (half(c[i])?, half(c[j])?);
                let kk = match (a, b) {
                    _ if a == b => Val::Const(a),
                    _ if b != 0 => Val::Const(a | (b << 16)),
                    _ => return Err(MaliError::Fp16Inexact),
                };
                let n = vs_node16(vs, Alu::Fmul, src(kk, v))?;
                out[i] = Val::Lane(n, 0);
                out[j] = Val::Lane(n, 1);
                done[j] = true;
            }
            None => {
                let n = vs_node16w(vs, Alu::Fmul, src(Val::Const(half(c[i])?), y[i]), 1)?;
                out[i] = Val::Lane(n, 0);
            }
        }
        done[i] = true;
    }
    Ok(())
}
