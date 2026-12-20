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
//! Narrowed inputs and compares and masks at 16 bits.

use super::*;

/// Lane `c` of attribute load `n` narrowed for a 16-bit reader: the
/// `f2fmp` of the whole vector lower_precision makes at the first read,
/// cut by `nir_lower_alu_width` into its aligned pairs and an odd lane
/// alone, in lane order (deqp_unitype_vsmat3_mediump's `vec3`:
/// `V2F32_TO_V2F16 r0, r0^, r1^` for x and y, then `FADD.f32 r1.h0, r2^,
/// 0x0.neg` for z, both before the first product), CSE'd; the lanes no
/// 16-bit operation reads are left to [`dce`].
pub(super) fn vs_narrow_input(vs: &mut Nir<'_>, n: u16, c: u8) -> Result<Val, MaliError> {
    let u = Val::Undef;
    let Kind::Input { comps, .. } = vs.nodes[n as usize].kind else {
        return Err(MaliError::Defect(Defect::IrIndex));
    };
    let mut got = Val::Undef;
    for lo in (0..comps).step_by(2) {
        let (src, width) = if lo + 1 < comps {
            ([Val::Lane(n, lo), Val::Lane(n, lo + 1), u], 2)
        } else {
            ([Val::Lane(n, lo), u, u], 1)
        };
        let nd = NirNode { kind: Kind::Alu(Alu::F2f16), src, bits: 16, width };
        let f = match vs.nodes[..vs.n].iter().position(|y| *y == nd) {
            Some(i) => i as u16,
            None => vs.push_node(nd)?,
        };
        if c & !1 == lo {
            got = Val::Lane(f, c - lo);
        }
    }
    Ok(got)
}

/// The third source of an attribute lane's `f2f16` that narrows the lane
/// alone (a compare's scalar operand, `f2f16(a_in0.z)`), not as lane `c` of
/// the whole vector's narrowing: the load is cut at the lane itself, not at
/// the end of its pair ([`shrink`]; deqp_intval_opvs_logical_and's
/// `LD_ATTR_IMM.v3` for `a_in0.z`, `.f32` for `a_in1.x`). The selector reads
/// one source of a one-lane `f2f16`.
pub(super) const SCALAR_F2F16: Val = Val::Const(1);

/// The lanes of a mediump compare ([`vs_cmp16_ok`]): for each computed lane
/// the operand that is not the constant, and the constant (fp32 bits).
/// `k` is the side of the constant; an `f2b` (`a`) has no second source,
/// its constant is zero.
pub(super) fn vs_cmp16_lanes(w: &Walk<'_>, a: AluOp, s: &[ir::Src; 3], k: usize, width: usize) -> ([Val; 4], [u32; 4]) {
    let (mut x, mut c) = ([Val::Undef; 4], [0u32; 4]);
    for i in 0..width {
        x[i] = lane(w, s[1 - k], i);
        if a == AluOp::F2b {
            continue;
        }
        if let Val::Const(v) = lane(w, s[k], i) {
            c[i] = v;
        }
    }
    (x, c)
}

/// A `<` / `<=` (`flt`, `fge` swapped) of a mediump operand against one
/// constant, every computed lane a mediump attribute's lane on the one side and the constant on the other: lower_precision
/// computes it at 16 bits (`flt(0.0, f2f16(a))`, the constant's half); a
/// compare of two narrowed values is back at 32 bits (`flt(f2f16(a),
/// f2f16(b))` is `flt(a, b)`, nir_opt_algebraic.py;
/// deqp_vs16ref_lt_mediump_float's `FCMP_OR.f32.lt.f1`) and keeps the fp32
/// walk. A mediump `bool(x)` of attribute lanes is `fneu(f2f16(x), 0.0)`
/// at 16 bits the same way (glsl_to_nir.cpp's `f2b`; deqp_boolpix_bw_swz_
/// bvec2_r_vs: `FADD.f32 r0.h0, r0^, 0x0.neg`, `FCMP_OR.v2f16.ne.m1 r0,
/// r0^.h00, 0x0, 0x0`, then the mask's `S16_TO_S32` and `CSEL.u32.eq`).
/// The side of the constant and the width, or None.
pub(super) fn vs_cmp16_ok(
    vs: &Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    a: AluOp,
    s: &[ir::Src; 3],
    width: usize,
) -> Result<Option<(usize, usize)>, MaliError> {
    /* `bool(x)` is `fneu(x, 0.0)` (glsl_to_nir.cpp's `f2b`): the constant
     * is the second source's zero (deqp_audit_v1_conv_bool_to_bool_vs's
     * `FCMP_OR.v2f16.ne.m1 r0, r0^.h00, 0x0, 0x0`) */
    let f2b = a == AluOp::F2b;
    if !(f2b || matches!(a, AluOp::Flt | AluOp::Fle)) || width == 0 {
        return Ok(None);
    }
    let wd = vs_width16(w, s, if f2b { 1 } else { 2 }, width);
    if wd == 0 {
        return Ok(None);
    }
    let k = if f2b {
        1
    } else {
        let Some(k) = (0..2).find(|&k| (0..wd).all(|i| matches!(lane(w, s[k], i), Val::Const(_)))) else {
            return Ok(None);
        };
        k
    };
    /* a source of no known class is not narrowed (the fp32 walk) */
    let narrow = medium_src(vs, m, s[1 - k]).unwrap_or(false)
        /* `bvec2(a_in0)` reads the attribute bare, which the front end
         * records High (`IoDecl::prec`); Mesa narrows the `fneu` of a
         * mediump attribute all the same (deqp_audit_v1_swz_mediump_bvec2_grg_vs:
         * `V2F32_TO_V2F16 r0, r0^, r1^`, `FCMP_OR.v2f16.ne.m1 r0, r0^, 0x0, 0x0`) */
        || (f2b && medium_input(m, s[0].val));
    let (x, c) = vs_cmp16_lanes(w, a, s, k, wd);
    let c0 = c_first(&c[..wd]);
    if c[..wd].iter().any(|&v| v != c0 || half(v).is_err()) {
        return Ok(None);
    }
    /* a 16-bit lane (an fp16 uniform's, an `abs` of one) keeps the walk's
     * other forms: [`vs_cmp_and`] takes dEQP's `compare_float` products of
     * them (deqp_unitype_vsapi_mat2) */
    for &v in &x[..wd] {
        let ok = match v {
            Val::Lane(n, _) => {
                (narrow && matches!(vs.nodes[n as usize], NirNode { kind: Kind::Input { .. }, bits: 32, .. }))
                    /* one lane of an fp16 uniform, read as it is in the
                     * block (deqp_vsunif_local_cond_assign's `uf_one >
                     * 0.0`: `FCMP_OR.v2f16.lt.m1 r0, 0x0, u6.w1.h00, 0x0`
                     * and the mask's `S16_TO_S32`; lower_precision keeps
                     * the compare of a 16-bit variable at 16 bits) */
                    || (wd == 1 && vs_uniform16_lane(vs, v).is_some())
                    /* one 16-bit lane the walk computed (the `abs(u_var -
                     * 0.5)` of a mediump `compare_float`): lower_precision
                     * keeps its compare at 16 bits too
                     * (deqp_audit_v1_uniform_initial_float_vs:
                     * `FCMP_OR.v2f16.lt.m1 r0, r0^.abs.h00, u6.w0, 0x0`) */
                    || (wd == 1 && narrow && vs_is_f16(vs, v))
            }
            _ => false,
        };
        if !ok {
            return Ok(None);
        }
    }
    Ok(Some((k, wd)))
}

/// Value `v` is a load of an attribute declared mediump or lowp.
fn medium_input(m: &Module<'_>, v: ir::ValueId) -> bool {
    let Some(IrOp::LoadInput { slot, .. }) = m.def(v) else { return false };
    m.inputs.iter().any(|d| d.slot() == *slot && d.prec == Prec::Medium)
}

/// The 16-bit lane of an fp16 uniform under the `f2f32` its load gave it
/// (`v`), or None.
pub(super) fn vs_uniform16_lane(vs: &Nir<'_>, v: Val) -> Option<Val> {
    let (Alu::F2f32, [x @ Val::Lane(u, _), ..]) = vs_alu_of(vs, v)? else { return None };
    matches!(vs.nodes[u as usize], NirNode { kind: Kind::Uniform { .. }, bits: 16, .. }).then_some(x)
}

/// The first of the constants (all equal, [`vs_cmp16_ok`]).
pub(super) fn c_first(c: &[u32]) -> u32 {
    c.first().copied().unwrap_or(0)
}

/// [`vs_cmp16_ok`]'s compare as Mesa's NIR holds it: each attribute lane
/// narrowed where the compare reads it, an aligned pair of lanes the
/// compare reads both of in one `V2F32_TO_V2F16` and compared in one
/// two-lane `FCMP_OR.v2f16` (`bi_vectorize_filter`), a lane alone `FADD.f32
/// r.h0, x, -0.0` and its own one-lane compare, the constant's half
/// against it; the result's lanes are the compares' halves, 16-bit masks
/// (deqp_intval_opvs_not_equal_bvec3's `greaterThan(a_in0.zxy, vec3(0.0))`:
/// `V2F32_TO_V2F16 r0, r0^, r1^` of x and y, `FADD.f32 r1.h0, r2^, 0x0.neg`
/// of z, `FCMP_OR.v2f16.lt.m1 r0, 0x0, r0^, 0x0` of the pair and
/// `FCMP_OR.v2f16.lt.m1 r1, 0x0, r1^.h00, 0x0` of z; opvs_logical_and's lone
/// `a_in0.z > 0.0`).
#[allow(clippy::too_many_arguments)]
pub(super) fn vs_cmp16(
    vs: &mut Nir<'_>,
    w: &Walk<'_>,
    a: AluOp,
    s: &[ir::Src; 3],
    k: usize,
    wd: usize,
    out: &mut [Val; 4],
) -> Result<(), MaliError> {
    let u = Val::Undef;
    let (x, c) = vs_cmp16_lanes(w, a, s, k, wd);
    let h = Val::Const(half(c_first(&c[..wd]))?);
    /* `flt(a, b)` as it is, GLSL's `a <= b` `fge(b, a)` (glsl_to_nir.cpp:
     * 2488): the constant's side after the swap */
    let (op, kc) = match a {
        AluOp::Flt => (Cmpf::Lt, k),
        /* `fneu(x, 0.0)`, the constant second */
        AluOp::F2b => (Cmpf::Ne, 1),
        _ => (Cmpf::Ge, 1 - k),
    };
    let srcs = |v: Val| if kc == 0 { [h, v, u] } else { [v, h, u] };
    /* the lanes of each attribute the compare reads */
    let read = |n: u16, l: u8| x[..wd].contains(&Val::Lane(n, l));
    /* the narrowings first, in the attribute's lane order (the `f2fmp` of
     * the vector, cut into its pairs: `V2F32_TO_V2F16` of x and y before
     * z's `FADD.f32 r.h0` whatever the swizzle, opvs_not_equal_bvec3's
     * `a_in0.zxy`) */
    let mut lanes = [(u16::MAX, 0u8); 4];
    for i in 0..wd {
        if let Val::Lane(n, l) = x[i] {
            if matches!(vs.nodes[n as usize].kind, Kind::Input { .. }) {
                lanes[i] = (n, l);
            }
        }
    }
    let mut sorted = lanes;
    sorted[..wd].sort_unstable();
    for &(n, l) in sorted[..wd].iter().filter(|p| p.0 != u16::MAX) {
        let Kind::Input { comps, .. } = vs.nodes[n as usize].kind else {
            return Err(MaliError::Defect(Defect::IrIndex));
        };
        let lo = l & !1;
        if lo + 1 < comps && read(n, lo) && read(n, lo + 1) {
            vs_node16w(vs, Alu::F2f16, [Val::Lane(n, lo), Val::Lane(n, lo + 1), u], 2)?;
        } else {
            vs_node16w(vs, Alu::F2f16, [Val::Lane(n, l), u, SCALAR_F2F16], 1)?;
        }
    }
    for i in 0..wd {
        out[i] = match x[i] {
            v @ Val::Lane(n, _) if wd == 1 && vs.nodes[n as usize].bits == 16 && vs_is_f16(vs, v) => {
                Val::Lane(vs_node16w(vs, Alu::Fcmp(op), srcs(v), 1)?, 0)
            }
            v if vs_uniform16_lane(vs, v).is_some() => {
                let lane16 = vs_uniform16_lane(vs, v).ok_or(MaliError::Defect(Defect::IrIndex))?;
                Val::Lane(vs_node16w(vs, Alu::Fcmp(op), srcs(lane16), 1)?, 0)
            }
            Val::Lane(n, l) if matches!(vs.nodes[n as usize].kind, Kind::Input { .. }) => {
                let lo = l & !1;
                let Kind::Input { comps, .. } = vs.nodes[n as usize].kind else {
                    return Err(MaliError::Defect(Defect::IrIndex));
                };
                if lo + 1 < comps && read(n, lo) && read(n, lo + 1) {
                    let f = vs_node16w(vs, Alu::F2f16, [Val::Lane(n, lo), Val::Lane(n, lo + 1), u], 2)?;
                    let cmp = vs_node16w(vs, Alu::Fcmp(op), srcs(Val::Lane(f, 0)), 2)?;
                    Val::Lane(cmp, l - lo)
                } else {
                    let f = vs_node16w(vs, Alu::F2f16, [Val::Lane(n, l), u, SCALAR_F2F16], 1)?;
                    Val::Lane(vs_node16w(vs, Alu::Fcmp(op), srcs(Val::Lane(f, 0)), 1)?, 0)
                }
            }
            _ => return Err(MaliError::Defect(Defect::IrIndex)),
        };
    }
    Ok(())
}

/// The compare and the sources of lane `v` of a 16-bit mask that is a
/// one-lane compare, or a lane of a two-lane one read as one lane (its
/// operand's lane, the constant's half).
pub(super) fn vs_cmp16_of(vs: &Nir<'_>, v: Val) -> Option<(Cmpf, [Val; 2])> {
    let Val::Lane(n, l) = v else { return None };
    let NirNode { kind: Kind::Alu(Alu::Fcmp(c)), src, bits: 16, width } = vs.nodes[n as usize] else {
        return None;
    };
    if width == 1 {
        return Some((c, [src[0], src[1]]));
    }
    let one = |x: Val| match x {
        Val::Const(k) if k <= 0xffff => Some(Val::Const(k)),
        Val::Lane(m, 0) if vs.nodes[m as usize].width == 2 => Some(Val::Lane(m, l)),
        _ => None,
    };
    Some((c, [one(src[0])?, one(src[1])?]))
}

/// `iand` / `ior` / `ixor` / `ieq` / `ine` of two 16-bit masks
/// ([`vs_is_mask16`]): one 16-bit operation of one lane (`LSHIFT_AND.v2i16`,
/// `ICMP_OR.v2u16.ne.m1`), except the `fmin` / `fmax` rules of two compares
/// that share a source (nir_opt_algebraic.py, the family of `iand(flt(a,
/// b), flt(a, c))` -> `flt(a, fmin(b, c))`): deqp_intval_opvs_logical_and's
/// `a_in0.z > 0.0 && a_in1.x > 0.0` is `FMIN.v2f16 r0, r0^.h00, r1^.h00`
/// then `FCMP_OR.v2f16.lt.m1 r0, 0x0, r0^.h00, 0x0`;
/// deqp_vs16ref_or_bool's `||` the `FMAX.v2f16`.
pub(super) fn vs_mask_op16(vs: &mut Nir<'_>, a: AluOp, p: Val, q: Val) -> Result<Val, MaliError> {
    let u = Val::Undef;
    if matches!(a, AluOp::Iand | AluOp::Ior) {
        if let (Some((c, [p0, p1])), Some((d, [q0, q1]))) = (vs_cmp16_of(vs, p), vs_cmp16_of(vs, q)) {
            let and = a == AluOp::Iand;
            if c == d && matches!(c, Cmpf::Lt | Cmpf::Ge) {
                /* the shared source on the left: `a < b && a < c` is
                 * `a < min(b, c)`, `a >= b && a >= c` is `a >= max(b, c)`;
                 * on the right the mirror */
                let lt = c == Cmpf::Lt;
                if p0 == q0 && p1 != q1 {
                    let op = if and == lt { Alu::Fmin } else { Alu::Fmax };
                    let mm = vs_node16w(vs, op, [p1, q1, u], 1)?;
                    return Ok(Val::Lane(vs_node16w(vs, Alu::Fcmp(c), [p0, Val::Lane(mm, 0), u], 1)?, 0));
                }
                if p1 == q1 && p0 != q0 {
                    let op = if and == lt { Alu::Fmax } else { Alu::Fmin };
                    let mm = vs_node16w(vs, op, [p0, q0, u], 1)?;
                    return Ok(Val::Lane(vs_node16w(vs, Alu::Fcmp(c), [Val::Lane(mm, 0), p1, u], 1)?, 0));
                }
            }
        }
    }
    let op = match a {
        AluOp::Iand => Alu::Iand,
        AluOp::Ior => Alu::Ior,
        AluOp::Ixor => Alu::Ixor,
        AluOp::Ieq => Alu::Icmp(Cmpf::Eq),
        AluOp::Ine => Alu::Icmp(Cmpf::Ne),
        _ => return Err(MaliError::Defect(Defect::IrIndex)),
    };
    Ok(Val::Lane(vs_node16w(vs, op, [p, q, u], 1)?, 0))
}

/// `nir_opt_shrink_vectors` of a two-lane mediump compare against a
/// constant ([`vs_cmp16`]) of an attribute's narrowed pair whose readers
/// take one lane only: the compare and the `f2f16` it alone reads shrink
/// to that lane (`opt_shrink_vectors_alu` packs the lane read to lane 0),
/// the narrowing then lane `c` of the vector's `f2fmp` alone
/// (deqp_boolpix_bw_swz_bvec2_r_vs: `bvec2(a_in0).r` is `FADD.f32 r0.h0,
/// r0^, 0x0.neg` and `FCMP_OR.v2f16.ne.m1 r0, r0^.h00, 0x0, 0x0`, the load
/// `.v2`).
pub(super) fn shrink_cmp16(vs: &mut Nir<'_>) {
    for k in (0..vs.len).rev() {
        let id = vs.order[k];
        let NirNode { kind: Kind::Alu(Alu::Fcmp(_)), src, bits: 16, width: 2 } = vs.nodes[id as usize] else {
            continue;
        };
        let f = match src {
            [Val::Lane(f, 0), Val::Const(_), _] | [Val::Const(_), Val::Lane(f, 0), _] => f,
            _ => continue,
        };
        let NirNode { kind: Kind::Alu(Alu::F2f16), src: [Val::Lane(n, lo), Val::Lane(n1, hi), _], bits: 16, width: 2 } =
            vs.nodes[f as usize]
        else {
            continue;
        };
        if n != n1 || hi != lo + 1 || !matches!(vs.nodes[n as usize].kind, Kind::Input { .. }) {
            continue;
        }
        /* the one lane every reader takes, at most eight readers */
        let mut users = [(0u16, 0usize); 8];
        let mut nu = 0;
        let mut lane = None;
        let mut one = true;
        for (u, s) in vs.uses(id) {
            match (vs.nodes[u as usize].src[s], users.get_mut(nu)) {
                (Val::Lane(_, l), Some(slot)) if lane.is_none_or(|x| x == l) => {
                    lane = Some(l);
                    *slot = (u, s);
                    nu += 1;
                }
                _ => one = false,
            }
        }
        let in_if = vs.ifs[..vs.nifs].iter().any(|r| matches!(r.cond, Val::Lane(c, _) | Val::Pair(c, _) if c == id));
        let Some(l) = lane.filter(|_| one && !in_if) else { continue };
        if vs.uses(f).any(|(u, _)| u != id) {
            continue;
        }
        vs.nodes[f as usize].width = 1;
        vs.nodes[f as usize].src = [Val::Lane(n, lo + l), Val::Undef, Val::Undef];
        vs.nodes[id as usize].width = 1;
        for &(u, s) in &users[..nu] {
            vs.nodes[u as usize].src[s] = Val::Lane(id, 0);
        }
    }
}

/// `inot` of a one-lane float compare that nothing else reads is the
/// inverted compare (nir_opt_algebraic.py:738-741, `is_a_number` holding
/// under GL's float controls): `flt`/`fge` and `feq`/`fneu` swap, the
/// sources kept. `v` is the `inot`'s lane; the new compare, or None when
/// `v` is no such `inot` (deqp_vs16ref_not_bool: `!(a_in0.z > 0.0)` is
/// `FCMP_OR.v2f16.ge.m1 r0, 0x0, r0^.h00`, the `float()` then the plain
/// `CSEL.u32.eq c, 0, 0, 1.0`).
pub(super) fn vs_inot_cmp(vs: &mut Nir<'_>, v: Val) -> Result<Option<Val>, MaliError> {
    let Val::Lane(i, 0) = v else { return Ok(None) };
    let NirNode { kind: Kind::Alu(Alu::Inot), src: [Val::Lane(mut c, 0), ..], .. } = vs.nodes[i as usize] else {
        return Ok(None);
    };
    /* a 16-bit compare's, through the `i2i32` the 32-bit `inot` reads
     * ([`vs_widen`]): the `inot` stands before the widening in Mesa's NIR */
    let mut reader = i;
    if let NirNode { kind: Kind::Alu(Alu::I2i32), src: [Val::Lane(k, 0), ..], .. } = vs.nodes[c as usize] {
        if vs.nodes[k as usize].bits != 16 || vs.uses(c).any(|(u, _)| u != i) {
            return Ok(None);
        }
        reader = c;
        c = k;
    }
    let NirNode { kind: Kind::Alu(Alu::Fcmp(f)), src, bits, width: 1 } = vs.nodes[c as usize] else {
        return Ok(None);
    };
    let inv = match f {
        Cmpf::Lt => Cmpf::Ge,
        Cmpf::Ge => Cmpf::Lt,
        Cmpf::Eq => Cmpf::Ne,
        Cmpf::Ne => Cmpf::Eq,
        _ => return Ok(None),
    };
    if vs.uses(c).any(|(u, _)| u != reader) {
        return Ok(None);
    }
    let n = if bits == 16 {
        Val::Lane(super::vs_node16w(vs, Alu::Fcmp(inv), src, 1)?, 0)
    } else {
        vs.alu(Alu::Fcmp(inv), src[0], src[1], Val::Undef)?
    };
    Ok(Some(n))
}
