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
//! fp16 lanes: pairs, narrowing, kernels and fp16 sums.

use super::*;

/* ---- a mediump local's fp16 arithmetic in the vertex stage ------------ */

/// [`vs_pair_groups`]' answer: the pairs (low lane, high lane; the same
/// lane twice for a vec3's lone third lane, one 16-bit half), how many,
/// and whether they are an earlier kept loop's.
pub(super) type PairGroups = ([(u8, u8); 2], usize, bool);

/// The 16-bit pairs a kept vertex loop carries a mediump local's lanes in
/// (`mask`, the lanes its body stores), as (the lane in the pair's low
/// half, the one in its high half), at most two, and whether they are an
/// earlier kept loop's pairs:
/// - lanes that are 32-bit values before the loop (or, `undef_read`, all
///   undefined there): each aligned pair the body stores whole
///   (deqp_loops_vs_for_uni: `V2F32_TO_V2F16` of `xy`, then of `zw`), and a
///   vec3's (`comps`) lone third lane as one 16-bit half
///   (deqp_vsloop4_idx_vec3_dl_direct: `FADD.f32 r1.h0, r2^, 0x0.neg`);
/// - lanes that are each a half of one of an earlier kept loop's 16-bit
///   phis (a `sequence`'s second loop): one pair per phi, its halves the
///   lanes they hold, in the order of the local's lanes. That is how
///   `nir_opt_vectorize` puts the scalar phis `lower_phis_to_scalar` left
///   back together: after `do { res = res.yzwx; } while (..)` `res` is
///   `(p.y, q.x, q.y, p.x)` of the first loop's pairs `p`, `q`, and the
///   second loop's pairs are `(w, x)` and `(y, z)` (NIR_DEBUG=print_vs of
///   deqp_vsloop3_do_uni_sequence: `%13 = phi b5: %5`, `%14 = phi b5: %6`).
///
/// None for any other form, which has no reference.
pub(super) fn vs_pair_groups(
    vs: &Nir<'_>,
    lanes: &[Val; 4],
    mask: u8,
    comps: u8,
    undef_read: bool,
) -> Option<PairGroups> {
    let mut groups = [(0u8, 0u8); 2];
    let mut ng = 0;
    let half = |v: Val| match v {
        Val::Lane(n, k) if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Phi, bits: 16, width: 2, .. }) => {
            Some((n, k))
        }
        _ => None,
    };
    if (0..4).filter(|&c| mask & (1 << c) != 0).all(|c| half(lanes[c]).is_some()) {
        let mut nodes = [u16::MAX; 2];
        let mut seen = [0u8; 2];
        for c in (0..4u8).filter(|&c| mask & (1 << c) != 0) {
            let (n, k) = half(lanes[usize::from(c)])?;
            let g = match nodes[..ng].iter().position(|&x| x == n) {
                Some(g) => g,
                None if ng < 2 => {
                    nodes[ng] = n;
                    ng += 1;
                    ng - 1
                }
                None => return None,
            };
            if k > 1 || seen[g] & (1 << k) != 0 {
                return None;
            }
            seen[g] |= 1 << k;
            if k == 0 {
                groups[g].0 = c;
            } else {
                groups[g].1 = c;
            }
        }
        return seen[..ng].iter().all(|&x| x == 3).then_some((groups, ng, true));
    }
    for c in (0..4u8).step_by(2) {
        let pm = (mask >> c) & 3;
        if pm == 0 {
            continue;
        }
        let whole = pm == 3 || (pm == 1 && c == 2 && comps == 3);
        let ok = whole
            && (0..if pm == 3 { 2usize } else { 1 }).all(|k| match lanes[usize::from(c) + k] {
                Val::Lane(n, _) => vs.nodes[n as usize].bits == 32,
                Val::Undef => undef_read,
                _ => false,
            });
        if !ok {
            return None;
        }
        groups[ng] = if pm == 3 { (c, c + 1) } else { (c, c) };
        ng += 1;
    }
    Some((groups, ng, false))
}

/// A [`KeptLoop`] phi's lane field for a 16-bit pair of lanes `a` (its
/// low half) and `b` (its high half).
pub(super) fn vs_pair_code(a: usize, b: usize) -> u8 {
    VS_PAIR | a as u8 | (b as u8) << 2
}

/// The lanes of a pair's lane field ([`vs_pair_code`]).
pub(super) fn vs_pair_lanes(c: u8) -> (usize, usize) {
    (usize::from(c & 3), usize::from((c >> 2) & 3))
}

/// The value is a lane of a 16-bit node (a mediump local's narrowed lane,
/// or a lane of a two-lane fp16 operation on such lanes).
pub(super) fn vs_is_f16(vs: &Nir<'_>, v: Val) -> bool {
    matches!(v, Val::Lane(n, _) if vs.nodes[n as usize].bits == 16) && !vs_is_mask16(vs, v)
}

/// The value is a lane of a 16-bit boolean: a mediump compare's mask
/// ([`vs_cmp16`]) or a logic operation of such masks ([`vs_mask_op16`]),
/// 0 / 0xffff in its half, as lower_precision and the bool lowering leave
/// a compare of fp16 operands (`FCMP_OR.v2f16.lt.m1`).
pub(super) fn vs_is_mask16(vs: &Nir<'_>, v: Val) -> bool {
    matches!(v, Val::Lane(n, _) if matches!(vs.nodes[n as usize],
        NirNode { kind: Kind::Alu(Alu::Fcmp(_) | Alu::Icmp(_) | Alu::Iand | Alu::Ior | Alu::Ixor), bits: 16, .. }))
}

/// An fp32 constant as the fp16 half lower_precision makes of it
/// (`_mesa_float_to_half`, round to nearest even, lower_precision.cpp:
/// 739-746); one fp16 cannot hold is refused.
pub(super) fn half(c: u32) -> Result<u32, MaliError> {
    select::f16_rtne(c).map(u32::from).ok_or(MaliError::Fp16Inexact)
}

/// The fp32 bits of the fp16 value `c` rounds to: how a 16-bit constant
/// is kept in the walk's [`Val::Const`] (every constant of the walk is fp32
/// bits; [`half`] of this value is exact).
pub(super) fn as_f16(c: u32) -> Result<u32, MaliError> {
    half(c).map(|h| select::f16_bits(h as u16))
}

/// `fmul` or `fadd` of two constants at 16 bits (`nir_opt_constant_folding`
/// of the `vec2` of constants in a two-lane fp16 operation), each step
/// rounded to fp16, as fp32 bits.
pub(super) fn fold16(a: AluOp, p: u32, q: u32) -> Result<u32, MaliError> {
    let h = |b: u32| -> Result<f32, MaliError> { as_f16(b).map(f32::from_bits) };
    let r = if a == AluOp::Fmul { h(p)? * h(q)? } else { h(p)? + h(q)? };
    as_f16(r.to_bits())
}

/// The narrowing (`f2f16`) a mediump local's store makes of an integer's
/// float: GLSL's `f2fmp(i2f32(a))` is one `i2fmp` (nir_opt_algebraic.py:
/// 1322) that lowers to the two instructions in place, so the `f2f16`
/// stands right after the conversion in the order (nir_fs.rs
/// `narrow_stored`; deqp_intval_opvs_mul_ivec3_mediump: `S32_TO_F32 r2`
/// then `FADD.f32 r2.h0` for each lane in turn). CSE'd.
pub(super) fn vs_narrow_stored(vs: &mut Nir<'_>, v: Val) -> Result<Val, MaliError> {
    let u = Val::Undef;
    let nd = NirNode { kind: Kind::Alu(Alu::F2f16), src: [v, u, u], bits: 16, width: 1 };
    if let Some(i) = vs.nodes[..vs.n].iter().position(|x| *x == nd) {
        return Ok(Val::Lane(i as u16, 0));
    }
    let Val::Lane(n, _) = v else { return Err(MaliError::Defect(Defect::IrIndex)) };
    let after = vs.order[..vs.len].iter().position(|&x| x == n).map(|p| p + 1);
    let id = match after {
        Some(k) if k < vs.len => vs.insert_before(k, nd)?,
        _ => vs.push_node(nd)?,
    };
    Ok(Val::Lane(id, 0))
}

/// The narrowing a mediump local's assignment makes of a highp built-in's
/// result ([`vs_stored_sum`]): lower_precision's `f2fmp` of the vector
/// stands at the assignment, after the operations of all its lanes, so it
/// is made where the first fp16 reader stands. CSE'd.
pub(super) fn vs_narrow_assigned(vs: &mut Nir<'_>, v: Val) -> Result<Val, MaliError> {
    let u = Val::Undef;
    let nd = NirNode { kind: Kind::Alu(Alu::F2f16), src: [v, u, u], bits: 16, width: 1 };
    if let Some(i) = vs.nodes[..vs.n].iter().position(|x| *x == nd) {
        return Ok(Val::Lane(i as u16, 0));
    }
    Ok(Val::Lane(vs.push_node(nd)?, 0))
}

/// A 16-bit lane read by a 32-bit operation, an output or a highp local is
/// widened first (`f2f32`, `F16_TO_F32 a.hN`), as GLSL's lower_precision
/// converts a mediump value where a highp expression reads it.
pub(super) fn vs_widen(vs: &mut Nir<'_>, v: Val) -> Result<Val, MaliError> {
    /* a 16-bit mask read by a 32-bit operation: `i2i32` (`S16_TO_S32 r,
     * m.h0`, deqp_intval_opvs_logical_and's before the colour's `CSEL`) */
    if vs_is_mask16(vs, v) {
        return vs.alu(Alu::I2i32, v, Val::Undef, Val::Undef);
    }
    if vs_is_f16(vs, v) {
        vs.alu(Alu::F2f32, v, Val::Undef, Val::Undef)
    } else {
        Ok(v)
    }
}

/// A lane of a mediump local's load that holds a highp `fadd` (32 bits):
/// lower_precision's `f2fmp` at the assignment, which stays where a 16-bit
/// operation reads it and folds away where a 32-bit one does (`f2f32(f2fmp(a))`
/// is `a`, nir_opt_algebraic.py; deqp_colourpair_ck_lane stores the sum as
/// it is). deqp_posvary_fract_highp_*: `color.yz = res` of `fract`'s `fadd`,
/// read by `color * 0.80`.
pub(super) fn vs_stored_sum(vs: &Nir<'_>, m: &Module<'_>, s: ir::Src, v: Val) -> Result<bool, MaliError> {
    /* a built-in's fp32 kernel (arith step 2: `sin cos log2 exp2 pow`) */
    let kernel =
        |v: Val| matches!(vs_alu_of(vs, v), Some((Alu::Fsin | Alu::Fcos | Alu::Flog2 | Alu::Fexp2 | Alu::Fpow, _)));
    let sum = match (v, vs_alu_of(vs, v)) {
        (Val::Lane(n, 0), Some((op, src))) if vs.nodes[n as usize].bits == 32 && vs.nodes[n as usize].width == 1 => {
            match op {
                /* `ceil`, `min`, `max` of highp lanes (deqp_arith_op_common
                 * _{ceil,clamp}_vs_highp) and the kernels' results
                 * (deqp_arith_op_angle_sin_vs_highp) likewise */
                Alu::Fadd | Alu::Fceil | Alu::Fmax | Alu::Fmin => true,
                /* a product of a kernel's result: `tan`'s `sin(x) * (1.0 /
                 * cos(x))`, `log`'s `log2(x) * ln 2`
                 * (deqp_arith_op_angle_tan_vs_highp, op_exponential_log_vs
                 * _highp); a highp attribute's lane times a constant too
                 * (`radians`, `degrees`: deqp_vscprod_radians_highp_float's
                 * `color.x = res`, `FMA.f32 r0, r2^, u5.w1, 0x0.neg`, then
                 * `FADD.f32 r0.h0, r0^, 0x0.neg`, and the mediump `* 25.0 +
                 * 0.5` reads the half: the conversion stands between the two
                 * products, so no rule folds their constants). Any other
                 * product keeps its form */
                Alu::Fmul => {
                    let input = |v: Val| {
                        matches!(v, Val::Lane(n, _)
                            if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Input { .. }, bits: 32, .. }))
                    };
                    let konst = |v: Val| matches!(v, Val::Const(_));
                    let highp = vs.medium32[n as usize / 64] & (1 << (n % 64)) == 0;
                    kernel(src[0])
                        || kernel(src[1])
                        || (highp && ((input(src[0]) && konst(src[1])) || (konst(src[0]) && input(src[1]))))
                }
                /* a highp `reflect` of floats ([`is_reflect1`]):
                 * deqp_fmavs_reflect_highp_float's `color.x = res`, `FMA.f32
                 * r0, r1^.neg, r0^, r4^`, then `FADD.f32 r0.h0, r0^, 0x0.neg`
                 * read by the mediump `* 0.50 + 0.50` */
                Alu::Ffma => vs.medium32[n as usize / 64] & (1 << (n % 64)) == 0 && vs_is_reflect1(vs, v),
                /* a highp `atan`'s copysign ([`vs_is_copysign`]):
                 * deqp_fmavs2_trig_atan_highp_float's `LSHIFT_OR.i32`, then
                 * `FADD.f32 r0.h0, r0^, 0x0.neg` read by the mediump `*
                 * 0.50 + 0.50`; or a highp `atan`'s or `atan2`'s result
                 * ([`atan_vs`]): deqp_fmaloc_fma_atan's `color.x = res`,
                 * `LSHIFT_OR.i32`, then `FADD.f32 r0.h0, r0^, 0x0.neg` */
                Alu::Ior => {
                    (vs.medium32[n as usize / 64] & (1 << (n % 64)) == 0 && vs_is_copysign(vs, v))
                        || atan_vs::vs_is_atan_result(vs, v)
                }
                /* and `atan(y, x)`'s last select ([`vs_is_atan2_select`],
                 * deqp_fmavs2_trig_atan2_highp_vec2;
                 * [`atan_vs::vs_is_atan_result`]) */
                Alu::Bcsel => {
                    (vs.medium32[n as usize / 64] & (1 << (n % 64)) == 0
                        && (vs_is_atan2_select(vs, v) || vs_is_refract_select(vs, v)))
                        || atan_vs::vs_is_atan_result(vs, v)
                }
                _ => kernel(v),
            }
        }
        _ => false,
    };
    /* the local's class is read only where it decides ([`local_class_of`]) */
    match m.def(s.val) {
        Some(IrOp::LoadLocal { local, .. }) if sum => Ok(local_class_of(m, *local)? == Prec::Medium),
        _ => Ok(false),
    }
}

/// The attribute lane a built-in's fp32 kernel `v` (`sin cos log2 exp2`)
/// reads: its load and its lane. None for any other value.
pub(super) fn vs_kernel_lane(vs: &Nir<'_>, v: Val) -> Option<(Alu, u16, u8)> {
    match vs_alu_of(vs, v) {
        Some((op @ (Alu::Fsin | Alu::Fcos | Alu::Flog2 | Alu::Fexp2), [Val::Lane(n, c), ..]))
            if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Input { .. }, bits: 32, .. }) =>
        {
            Some((op, n, c))
        }
        _ => None,
    }
}

/// The order in which a mediump kernel `a` of the operand lanes `x` runs
/// its lanes: Mesa scalarises the vector's kernel, and `nir_opt_vectorize`
/// joins the narrowings of two results whose operands are the two lanes of
/// one aligned pair of the attribute's load, so the kernels run group by
/// group, a group where its first lane stands
/// (deqp_arithres_vswide_cos_vec4, `cos(a_in0.yzwx)`: the kernels of x and
/// w, lanes y and x of the load, one `V2F32_TO_V2F16`, then those of y and
/// z; vswide_sin_vec3, `sin(a_in0.zxy)`: x alone, then y and z). Lane
/// order for any other operation and for one or two lanes.
pub(super) fn vs_kernel_groups(vs: &Nir<'_>, a: AluOp, x: &[Val; 4], lanes: usize) -> [usize; 4] {
    let mut ord = [0, 1, 2, 3];
    if !matches!(a, AluOp::Fsin | AluOp::Fcos | AluOp::Flog2 | AluOp::Fexp2) || lanes < 3 {
        return ord;
    }
    let key = |i: usize| match x[i] {
        Val::Lane(n, c) if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Input { .. }, bits: 32, .. }) => {
            Some((n, c / 2))
        }
        _ => None,
    };
    let mut n = 0;
    let mut done = [false; 4];
    for i in 0..lanes {
        if done[i] {
            continue;
        }
        (ord[n], done[i]) = (i, true);
        n += 1;
        for j in i + 1..lanes {
            if !done[j] && key(i).is_some() && key(j) == key(i) && x[j] != x[i] {
                (ord[n], done[j]) = (j, true);
                n += 1;
            }
        }
    }
    ord
}

/// The narrowings a mediump local's assignment makes of the kernels' results
/// `x` (`width` lanes, [`vs_stored_sum`]) when the vector has three lanes
/// or four: one two-lane `f2f16` for two results of one operation whose
/// operands are the lanes of one aligned pair of an attribute's load
/// ([`vs_kernel_groups`]: `V2F32_TO_V2F16 r0, r1^, r0^`, the vector's
/// earlier lane first), each lane the node's lane; any other lane is left
/// to [`vs_narrow_assigned`]. `done` marks the lanes narrowed here.
pub(super) fn vs_narrow_kernels(
    vs: &mut Nir<'_>,
    x: &mut [Val; 4],
    width: usize,
    done: &mut [bool; 4],
) -> Result<(), MaliError> {
    let u = Val::Undef;
    let distinct = (0..width).filter(|&i| vs_kernel_lane(vs, x[i]).is_some() && !x[..i].contains(&x[i])).count();
    if distinct < 3 {
        return Ok(());
    }
    for i in 0..width {
        let Some((op, n, c)) = vs_kernel_lane(vs, x[i]).filter(|_| !done[i]) else { continue };
        let mate = (i + 1..width).find(|&j| !done[j] && vs_kernel_lane(vs, x[j]) == Some((op, n, c ^ 1)));
        if let Some(j) = mate {
            /* after the pair's second kernel */
            let nd = NirNode { kind: Kind::Alu(Alu::F2f16), src: [x[i], x[j], u], bits: 16, width: 2 };
            let at = |v: Val| match v {
                Val::Lane(n, _) => vs.order[..vs.len].iter().position(|&o| o == n),
                _ => None,
            };
            let f = match (vs.nodes[..vs.n].iter().position(|y| *y == nd), at(x[i]).max(at(x[j]))) {
                (Some(f), _) => f as u16,
                (None, Some(k)) if k + 1 < vs.len => vs.insert_before(k + 1, nd)?,
                _ => vs.push_node(nd)?,
            };
            (x[i], x[j]) = (Val::Lane(f, 0), Val::Lane(f, 1));
            (done[i], done[j]) = (true, true);
        }
    }
    Ok(())
}

/// A two-lane 16-bit node, CSE'd (`nir_opt_cse`).
pub(super) fn vs_node16(vs: &mut Nir<'_>, op: Alu, src: [Val; 3]) -> Result<u16, MaliError> {
    let nd = NirNode { kind: Kind::Alu(op), src, bits: 16, width: 2 };
    if let Some(i) = vs.nodes[..vs.n].iter().position(|x| *x == nd) {
        return Ok(i as u16);
    }
    vs.push_node(nd)
}

/// The halves `x` and `y` as one fp16 pair: the two-lane node they are
/// lanes 0 and 1 of, else their `vec2` (`MKVEC.v2i16 x.h0, y.h0`; with a
/// constant half, `MKVEC.v2i16 0x0.h0, x.h0` or `U16_TO_U32 x.h0` for
/// `vec2(x, 0.0)`, nir_fs.rs `vec16_of`). A constant is its fp16 half.
pub(super) fn vs_vec16(vs: &mut Nir<'_>, x: Val, y: Val) -> Result<Val, MaliError> {
    if let (Val::Lane(n, 0), Val::Lane(m, 1)) = (x, y) {
        if n == m && vs.nodes[n as usize].width == 2 {
            return Ok(Val::Lane(n, 0));
        }
    }
    /* lanes c and c + 1 of an fp16 look-up are its register c / 2, read
     * whole by a two-lane operation ([`vs_tex16_word`]; gm2_texvert_3's
     * `FMA.v2f16 r0, r0^, ..` of the texels' x and y) */
    if let (Val::Lane(n, c), Val::Lane(m, d)) = (x, y) {
        if n == m && c % 2 == 0 && d == c + 1 && vs_is_word16(vs, n) {
            return Ok(Val::Lane(n, c));
        }
    }
    let h = |v: Val| match v {
        Val::Const(c) => half(c).map(Val::Const),
        v => Ok(v),
    };
    let (x, y) = (h(x)?, h(y)?);
    Ok(Val::Lane(vs_node16(vs, Alu::Vec2, [x, y, Val::Undef])?, 0))
}

/// The source (0 or 1) of an fp16 `fadd` whose every lane is 0.0: the
/// operation is its other source (`fadd(a, 0.0)`, nir_opt_algebraic.py,
/// which GLSL IR's `ir_algebraic` already folds in `res = vec4(0.0); res
/// += u_arr[0]`: deqp_uniarray_*_const_vs's first sum is `u_arr[0] +
/// u_arr[1]`, `FADD.v2f16 r0, u5.w1, r0^`). None for any other.
pub(super) fn vs_identity16(op: Alu, x: &[[Val; 4]], width: usize) -> Option<usize> {
    if op != Alu::Fadd || width == 0 {
        return None;
    }
    (0..2).find(|&k| {
        x[k][..width].iter().all(|&v| v == Val::Const(F32_ZERO))
            && x[1 - k][..width].iter().all(|&v| !matches!(v, Val::Const(_)))
    })
}

/// Node `n` is the `f2f32` of a [`uniform_sum16`] that reads an fp16 array
/// element at a run-time index, or that is a [`VsLadder`]'s join
/// element at a run-time index ([`uniform_idx16`]): a varying lane of
/// uniforms alone, convergent, which Mesa's link makes flat.
pub(super) fn widened_sum16(vs: &Nir<'_>, n: u16) -> bool {
    match vs.nodes[n as usize] {
        NirNode { kind: Kind::Alu(Alu::F2f32), src: [Val::Lane(x, _), ..], .. } => {
            uniform_sum16(vs, x) && (vs.reads_indexed(x) || ladder_join(vs, x)) && !vs.reads_attribute(x)
        }
        _ => false,
    }
}

/// Node `n` is a phi in the join of a [`VsLadder`]'s `if` (a region with
/// no `break`; a kept loop's are a header's or have one).
pub(super) fn ladder_join(vs: &Nir<'_>, n: u16) -> bool {
    vs.nodes[n as usize].kind == Kind::Phi
        && vs.ifs[..vs.nifs].iter().any(|r| r.live && r.brk.is_none() && r.after == vs.block[n as usize])
}

/// Node `n` is fp16 arithmetic of fp16 uniform loads alone (a mediump
/// array's `res += u_arr[k]`, deqp_uniarray_*_const_vs; a mediump matrix's
/// sums and products): its `f2f32` at the store
/// hides the constant lanes beside it from Mesa's link (`kept`, the
/// `StoreOutput` arm of [`walk`]).
pub(super) fn uniform_sum16(vs: &Nir<'_>, n: u16) -> bool {
    let nd = vs.nodes[n as usize];
    if nd.bits != 16 {
        return false;
    }
    /* fp16 arithmetic of the uniforms alone: their sums, negations
     * (deqp_unitype_vsmat3_lowp's `u_in0 - u_in1`), products and fmas
     * (deqp_misc_spill_*'s `u_in0 * u_in1`), constants among the operands */
    let of = |v: &Val| match *v {
        Val::Lane(x, _) | Val::Pair(x, _) => uniform_sum16(vs, x),
        Val::Const(_) => true,
        _ => false,
    };
    match nd.kind {
        /* an fp16 array element read at a run-time index
         * (deqp_uniarray_dyn_vec*_vs's `res += u_arr[ui_one]`,
         * [`uniform_idx16`]) */
        Kind::Uniform { .. } | Kind::UniformIdx { .. } => true,
        /* a [`VsLadder`]'s join of such sums (the phi of an `if` with no
         * `break`, on a compare of a uniform: convergent) */
        Kind::Phi if ladder_join(vs, n) => nd.src[..2].iter().all(of),
        Kind::Alu(op @ (Alu::Fadd | Alu::Fmul | Alu::Ffma | Alu::Fneg | Alu::Vec2)) => {
            nd.src[..op.arity()].iter().all(of) && nd.src[..op.arity()].iter().any(|v| !matches!(v, Val::Const(_)))
        }
        _ => false,
    }
}

/// The lanes of a `fmul` / `fadd` the front end classed mediump are all
/// constants or 16-bit lanes, one at least a lane: the operation is fp16
/// ([`vs_alu16`]). Another operand (an fp32 lane: a highp value, a boolean's
/// float, which lower_precision does not narrow) keeps the fp32 walk.
pub(super) fn vs_pairs16(
    vs: &Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    width: usize,
) -> Result<bool, MaliError> {
    let mut any = false;
    for k in 0..2 {
        for i in 0..width {
            match lane(w, s[k], i) {
                Val::Const(_) => {}
                v if vs_is_f16(vs, v) => any = true,
                /* narrowed where read ([`vs_stored_sum`]) */
                v if vs_stored_sum(vs, m, s[k], v)? => any = true,
                /* a mediump matrix's attribute column against one constant,
                 * narrowed where read ([`vs_mat_column16`]) */
                _ if vs_mat_column16(vs, m, w, s, k, width)? => any = true,
                _ => return Ok(false),
            }
        }
    }
    Ok(any && width.is_multiple_of(2))
}

/// Source `k` of a two-lane `fadd` / `fmul` is a whole column of a matrix
/// attribute, its lanes in order, read through a mediump local, and the
/// other source one constant in every lane (`mediump mat2 tmpValue =
/// a_mat2`, then `++tmpValue`: each column plus 1.0). lower_precision
/// narrows the matrix at the copy ([`vs_narrow_matrix`]), so the operation
/// is fp16 ([`vs_alu16`]): deqp_vs_constpair_preinc_mediump_mat2's
/// `V2F32_TO_V2F16 r0, r0^, r1^` and `FADD_IMM.v2f16 r0, r0^, #0x3C003C00`.
/// The front end classes a matrix attribute's column loads highp whatever
/// the declaration says, so the mediump local is what tells. A vector of
/// several columns' lanes (`vec4(a_mat2)`, deqp_misc3_bind_cond_mat2) and a
/// column of three or four lanes, whose narrowing Mesa shrinks to the lanes
/// read (deqp_vs_constpair_preinc_mediump_mat4), keep their walk.
pub(super) fn vs_mat_column16(
    vs: &Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    k: usize,
    width: usize,
) -> Result<bool, MaliError> {
    let Val::Lane(n, 0) = lane(w, s[k], 0) else { return Ok(false) };
    let NirNode { kind: Kind::Input { loc, comps: 2 }, bits: 32, .. } = vs.nodes[n as usize] else {
        return Ok(false);
    };
    let Val::Const(c) = lane(w, s[1 - k], 0) else { return Ok(false) };
    if width != 2 || lane(w, s[k], 1) != Val::Lane(n, 1) || lane(w, s[1 - k], 1) != Val::Const(c) {
        return Ok(false);
    }
    let column = m.inputs.iter().any(|d| {
        d.kind == IoKind::Attribute
            && matrix_cols(d.gl_type).is_some_and(|(cols, ..)| {
                (u16::from(d.location)..u16::from(d.location) + cols).contains(&u16::from(loc))
            })
    });
    Ok(column && medium_src(vs, m, s[k])?)
}

/// The narrowings of every column of the matrix attribute that load `n`
/// is a column of, in column order, each after its load: the copy to the
/// mediump local narrows the whole matrix before its first operation
/// (deqp_vs_constpair_preinc_mediump_mat2: `LD_ATTR_IMM`, `V2F32_TO_V2F16`
/// for each column, then both `FADD_IMM.v2f16`). CSE'd ([`Nir::load`],
/// [`vs_narrow_input`]).
pub(super) fn vs_narrow_matrix(vs: &mut Nir<'_>, m: &Module<'_>, n: u16) -> Result<(), MaliError> {
    let Kind::Input { loc, comps } = vs.nodes[n as usize].kind else {
        return Err(MaliError::Defect(Defect::IrIndex));
    };
    let Some((first, cols)) = m.inputs.iter().find_map(|d| {
        let (cols, ..) = matrix_cols(d.gl_type)?;
        (d.kind == IoKind::Attribute && (u16::from(d.location)..u16::from(d.location) + cols).contains(&u16::from(loc)))
            .then_some((d.location, cols as u8))
    }) else {
        return Err(MaliError::Defect(Defect::IrIndex));
    };
    for k in 0..cols {
        let c = vs.load(Kind::Input { loc: first + k, comps })?;
        vs_narrow_input(vs, c, 0)?;
    }
    Ok(())
}
