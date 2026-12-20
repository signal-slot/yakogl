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
//! fabs, fp16 product inputs and f2i sums at 16 bits.

use super::*;

/// An `abs` the front end classed mediump whose computed lanes are 16-bit
/// lanes or, through a mediump source, 32-bit attribute lanes: Mesa
/// computes it at 16 bits ([`vs_fabs16`]).
pub(super) fn vs_abs16(
    vs: &Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    width: usize,
) -> Result<bool, MaliError> {
    let narrow = medium_src(vs, m, s[0])?;
    let wd = vs_width16(w, s, 1, width);
    Ok(wd > 0 && (0..wd).all(|i| vs_lane16(vs, lane(w, s[0], i), narrow).is_some()))
}

/// [`vs_abs16`]'s `abs` as Mesa's NIR holds it: each lane narrowed alone
/// (`f2f16`, `FADD.f32 r0.h0, r3^, 0x0.neg`) and its `fabs` an operation of
/// one 16-bit lane, which the back end makes `FADD.v2f16 r0, r0^.abs.h00,
/// 0x0.neg` (deqp_varylink_op_abs_vec2: `abs(a_in0.wy)`, lane x then lane y,
/// each before the pair of the colour that reads it). CSE'd.
pub(super) fn vs_fabs16(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    width: usize,
    out: &mut [Val; 4],
) -> Result<(), MaliError> {
    let u = Val::Undef;
    let narrow = medium_src(vs, m, s[0])?;
    let wd = vs_width16(w, s, 1, width);
    for (i, o) in out.iter_mut().enumerate().take(wd) {
        let x = match vs_lane16(vs, lane(w, s[0], i), narrow).ok_or(MaliError::Defect(Defect::IrIndex))? {
            l if vs_is_f16(vs, l) => l,
            l @ Val::Lane(n, _) if matches!(vs.nodes[n as usize].kind, Kind::Uniform { .. }) => {
                vs_narrow32(vs, l, vs_local_read(m, s[0]))?
            }
            l @ Val::Lane(..) => {
                let nd = NirNode { kind: Kind::Alu(Alu::F2f16), src: [l, u, u], bits: 16, width: 1 };
                match vs.nodes[..vs.n].iter().position(|y| *y == nd) {
                    Some(k) => Val::Lane(k as u16, 0),
                    None => Val::Lane(vs.push_node(nd)?, 0),
                }
            }
            _ => return Err(MaliError::Defect(Defect::IrIndex)),
        };
        let nd = NirNode { kind: Kind::Alu(Alu::Fabs), src: [x, u, u], bits: 16, width: 1 };
        let id = match vs.nodes[..vs.n].iter().position(|y| *y == nd) {
            Some(k) => k as u16,
            None => vs.push_node(nd)?,
        };
        *o = Val::Lane(id, 0);
    }
    Ok(())
}

/// A mediump product of a vec3 or vec4 local's lanes, every one a lane of
/// one float attribute's 32-bit load through a mediump source, and one
/// constant in every lane (`degrees(in0)` of `mediump vec3 in0 =
/// a_in0.zxy`; `value *= 1.9` of `mediump vec4 value = a_input`): the side
/// of the constant. Mesa computes it at 16 bits ([`vs_fmul16_input`]). The
/// two-, three- and four-lane forms have a reference
/// (deqp_cfold3_op_degrees_vec2, deqp_vscprod_degrees_mediump_vec3,
/// deqp_vscprod_inv_loop0_mediump), and so has the one-lane form of a
/// mediump float local ([`vs_fmul16_width`]: deqp_cfold4_op_radians_float);
/// None for any other, which keeps its walk.
pub(super) fn vs_fmul16_input_ok(
    vs: &Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    width: usize,
    at: ValueId,
) -> Result<Option<usize>, MaliError> {
    for k in 0..2 {
        let wd = vs_fmul16_width(m, w, s, k, width, at);
        let Val::Const(c) = lane(w, s[k], 0) else { continue };
        if !(1..=4).contains(&wd) || !(0..wd).all(|i| lane(w, s[k], i) == Val::Const(c)) || half(c).is_err() {
            continue;
        }
        let load = |i: usize| match lane(w, s[1 - k], i) {
            Val::Lane(n, _) if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Input { .. }, bits: 32, .. }) => {
                Some(n)
            }
            _ => None,
        };
        let distinct = (0..wd).all(|i| (0..i).all(|j| lane(w, s[1 - k], i) != lane(w, s[1 - k], j)));
        /* the attribute itself is mediump or lowp: the lanes of a highp
         * one a mediump local copies (`mediump vec3 coords =
         * vec3(a_coords)`, deqp_vscprod_idx_tmp_vec3_dynwrite) have no
         * byte-equal reference */
        let declared = load(0).is_some_and(|n| match vs.nodes[n as usize].kind {
            Kind::Input { loc, .. } => m.instrs.iter().enumerate().any(|(i, op)| {
                matches!(op, IrOp::LoadInput { slot: IoSlot::Attrib(l), .. } if *l == loc)
                    && m.prec_of(ValueId(i as u32)) == Prec::Medium
            }),
            _ => false,
        });
        if declared && (0..wd).all(|i| load(i) == load(0)) && distinct && medium_src(vs, m, s[1 - k])? {
            return Ok(Some(k));
        }
    }
    Ok(None)
}

/// The lanes [`vs_fmul16_input_ok`]'s product computes with the constant
/// on side `k`: one for a float local's value, which the front end gives
/// a built-in's result width with the lane repeated (`radians(in0)` of
/// `mediump float in0 = a_in0.z` is four lanes of `in0`; Mesa's is one
/// lane, `FADD.f32 r0.h0, r2^, 0x0.neg` then `FMA.v2f16 r0, r0^.h00,
/// u5.w1, 0x0.neg`, deqp_cfold4_op_radians_float), else those up to the
/// first undefined one ([`vs_width16`]) when two or more, else 0. Not a product an `exp2` reads
/// (`exp`'s `x * log2 e`, made under its kernel: deqp_vskern16_exp) nor
/// one of an attribute's lane itself (an invariant output's `1.0e4 *
/// a_input.x`, deqp_res_const_other_cse0_mediump): those keep their walk.
pub(super) fn vs_fmul16_width(
    m: &Module<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    k: usize,
    width: usize,
    at: ValueId,
) -> usize {
    let wd = vs_width16(w, s, 2, width);
    let local = matches!(m.def(s[1 - k].val), Some(IrOp::LoadLocal { index: None, .. }));
    let exp2 = m.instrs.iter().any(|op| matches!(op, IrOp::Alu(AluOp::Fexp2, e) if e[0].val == at));
    if wd >= 1
        && local
        && !exp2
        && m.comps_of(s[1 - k].val) == 1
        && (1..wd).all(|i| lane(w, s[1 - k], i) == lane(w, s[1 - k], 0))
    {
        1
    } else if wd >= 2 {
        wd
    } else {
        0
    }
}

/// [`vs_fmul16_input_ok`]'s product as Mesa's NIR holds it: lower_precision
/// narrows the attribute's vector (`f2fmp`, cut into the load's aligned
/// lane pairs of the lanes read: `V2F32_TO_V2F16 r0, r0^, r1^` and
/// `FADD.f32 r1.h0, r2^, 0x0.neg`), `nir_lower_alu_width` cuts the product
/// into its lanes and `nir_opt_vectorize` joins the two of one narrowed
/// pair (`FMA.v2f16 r0, r0^, u5.w1, 0x0.neg`), the third a one-lane
/// operation (`FMA.v2f16 r1, r1^.h00, u5.w1, 0x0.neg`). The value first, as
/// the built-in writes it. CSE'd.
pub(super) fn vs_fmul16_input(
    vs: &mut Nir<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    k: usize,
    width: usize,
    out: &mut [Val; 4],
) -> Result<(), MaliError> {
    let u = Val::Undef;
    let wd = vs_width16(w, s, 2, width);
    let Val::Const(c) = lane(w, s[k], 0) else { return Err(MaliError::Defect(Defect::IrIndex)) };
    /* `fmul(a, -1.0)` is `fneg(a)` (nir_opt_algebraic.py:296, no bit
     * size), as on an fp32 lane: deqp_constprod_litfirst_array_vs's `f *
     * vec4(in0)` of `f = -1.0` is Mesa's `FADD.v2f16 r0, r0^.neg, 0x0.neg`
     * per pair */
    let neg = c == F32_MINUS_ONE;
    let c = Val::Const(half(c)?);
    let (op, c) = if neg { (Alu::Fneg, u) } else { (Alu::Fmul, c) };
    /* the narrowings first, where the local's assignment stands: both
     * lanes of an aligned pair of the load read here, or a pair narrowed
     * before (deqp_vscprod_inv_loop0_mediump's `a_input.xyz * 0.1` after
     * `value = a_input`: z is the low half of the pair z, w), as one
     * two-lane node; any other lane alone */
    let pair_of = |n: u16, l: u8| NirNode {
        kind: Kind::Alu(Alu::F2f16),
        src: [Val::Lane(n, l & !1), Val::Lane(n, l | 1), u],
        bits: 16,
        width: 2,
    };
    let mut x = [u; 4];
    let mut whole = [false; 4];
    for (i, xi) in x.iter_mut().enumerate().take(wd) {
        let Val::Lane(n, l) = lane(w, s[1 - k], i) else { return Err(MaliError::Defect(Defect::IrIndex)) };
        whole[i] = (0..wd).any(|j| matches!(lane(w, s[1 - k], j), Val::Lane(n2, l2) if n2 == n && l2 == l ^ 1));
        let made = vs.nodes[..vs.n].iter().position(|y| *y == pair_of(n, l));
        *xi = match (whole[i], made) {
            (_, Some(f)) => Val::Lane(f as u16, l & 1),
            (true, None) => Val::Lane(vs.push_node(pair_of(n, l))?, l & 1),
            /* a float's lane is narrowed alone, its load cut at it
             * ([`SCALAR_F2F16`]: deqp_cfold4_op_radians_float's
             * `LD_ATTR_IMM.v3` for `a_in0.z`) */
            (false, None) => {
                let cut = if wd == 1 { SCALAR_F2F16 } else { u };
                Val::Lane(vs_node16w(vs, Alu::F2f16, [Val::Lane(n, l), u, cut], 1)?, 0)
            }
        };
    }
    for (i, o) in out.iter_mut().enumerate().take(wd) {
        let Val::Lane(f, h) = x[i] else { return Err(MaliError::Defect(Defect::IrIndex)) };
        *o = if whole[i] {
            Val::Lane(vs_node16w(vs, op, [Val::Lane(f, 0), c, u], 2)?, h)
        } else {
            Val::Lane(vs_node16w(vs, op, [x[i], c, u], 1)?, 0)
        };
    }
    Ok(())
}

/// The operands of a mediump scalar sum `v` that Mesa computes at 16 bits
/// before an `int()`: lane `c` of the float attribute load `n` (a mediump
/// source, 32 bits) and the fp32 bits of the constant added to it, when
/// every reader of the sum is an `f2i`. lower_precision narrows the
/// attribute (`f2fmp`) and adds at 16 bits, and the conversion reads the
/// fp16 sum: the dEQP loop cases' `mediump int one = int(a_one + 0.5)`
/// (deqp_vsloop2_for_dyn_unconditional_continue: `FADD.f32 r0.h0, r0^,
/// 0x0.neg`, `FADD.v2f16 r0, r0^.h00, 0x38000000.h11`, `F16_TO_S32.rtz r0,
/// r0^.h0`; plan #402 lower-vsloop2). The constant must be exact at fp16.
/// None for any other sum, which keeps the fp32 walk.
pub(super) fn vs_f2i_sum16(
    vs: &Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    v: ValueId,
    s: &[ir::Src; 3],
) -> Result<Option<(u16, u8, u32)>, MaliError> {
    let mut readers = 0;
    let mut only = true;
    for op in m.instrs.iter() {
        let f2i = matches!(op, IrOp::Alu(AluOp::F2i, _));
        op.for_each_src(|x| {
            if x.val == v {
                readers += 1;
                only &= f2i;
            }
        });
    }
    if readers == 0 || !only {
        return Ok(None);
    }
    for (a, b) in [(0, 1), (1, 0)] {
        let (Val::Lane(n, c), Val::Const(k)) = (lane(w, s[a], 0), lane(w, s[b], 0)) else { continue };
        if !matches!(vs.nodes[n as usize], NirNode { kind: Kind::Input { comps: 1, .. }, bits: 32, .. })
            || !medium_src(vs, m, s[a])?
        {
            continue;
        }
        let f = f32::from_bits(k);
        let h = crate::shaderc::online::mesa_fold::f32_to_f16(f);
        if h == 0 || crate::shaderc::online::mesa_fold::f16_to_f32(h).to_bits() != k {
            continue;
        }
        return Ok(Some((n, c, k)));
    }
    Ok(None)
}
