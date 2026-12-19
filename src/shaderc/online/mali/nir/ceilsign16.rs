// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_algebraic.py (lower_fsign)
// Upstream-Copyright: Copyright (C) 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! ceil and sign at 16 bits ([`vs_ceilsign16`]).

use super::*;

/// Where a lane of the operand stands once it is narrowed: the 16-bit
/// node it is a lane of (`key`: an attribute load and its pair's low lane,
/// or the fp16 node itself), its lane there and the node's width.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Slot {
    key: (bool, u16, u8),
    lane: u8,
    width: u8,
}

/// The operand's lanes as the 16-bit operations read them: each a lone
/// lane (None) or, with its partner, the lanes of one two-lane value
/// (`Some((other, swapped))`: `swapped` when this result lane and the
/// other read the value's lanes 1 and 0).
type Units = [Option<(usize, bool)>; 4];

/// The lane shapes that have a Mesa reference
/// (deqp_c1_vceilsign_{ceil,sign}_mediump_{float,vec2,vec3,vec4}: dEQP's
/// `in0 = a_in0.z`, `.wy`, `.zxy`, `.yzwx`): one lane; two lanes narrowed
/// alone; a lane alone then a two-lane value's lanes 0 and 1; a value's
/// lanes 1 and 0 at the ends around another's 0 and 1. None for any
/// other, which keeps its walk.
fn units(sl: &[Slot]) -> Option<Units> {
    let lone = |i: usize| sl[i].width == 1 && (0..sl.len()).all(|j| j == i || sl[j].key != sl[i].key);
    let pair = |i: usize, j: usize| sl[i].key == sl[j].key && sl[i].width == 2 && sl[i].lane == 0 && sl[j].lane == 1;
    match sl.len() {
        1 if lone(0) => Some([None; 4]),
        2 if lone(0) && lone(1) => Some([None; 4]),
        3 if lone(0) && pair(1, 2) => Some([None, Some((2, false)), Some((1, false)), None]),
        4 if pair(3, 0) && pair(1, 2) && sl[0].key != sl[1].key => {
            Some([Some((3, true)), Some((2, false)), Some((1, false)), Some((0, true))])
        }
        _ => None,
    }
}

/// A mediump or lowp `ceil` or `sign` whose operand [`vs_abs16`] takes
/// (dEQP's `shaders.operator.common_functions.{ceil,sign}.{lowp,mediump}
/// _*_vertex`), built at 16 bits as Mesa's NIR holds it; false, and
/// nothing built, for one that is not, one a local's assignment does not
/// read alone, or one whose lanes have no reference ([`units`]).
///
/// The attribute's lanes are narrowed in lane order as [`vs_ffract16`]'s
/// (an aligned pair read whole one `V2F32_TO_V2F16`, a lane alone an
/// `FADD.f32 r.h0`). `nir_lower_alu_width` cuts the operation into its
/// lanes and `nir_opt_vectorize` joins the two of one two-lane value,
/// under a swizzle where the result reads them the other way round
/// (`FROUND.v2f16.rtp r0, r0^.h10` of `ceil(a_in0.yzwx)`'s lanes 0 and 3).
///
/// `ceil` is `FROUND.v2f16.rtp`, the joined lanes first. `sign` is
/// `lower_fsign`'s `b2f(0 < x) - b2f(x < 0)`: of one lane two
/// `FCMP_OR.v2f16.lt.f1` and `FADD.v2f16 a, b.neg`; of a vector the
/// compares' masks are put in result order (`MKVEC.v2i16`) and each
/// result pair is one `b2f` (`MUX.v2i16 0x0, 1.0, m`) and one `FADD.v2f16`.
/// The compares are made in the order from which `nir_opt_move`
/// ([`move_compares`], which puts each before the `vec2` that reads it
/// first) leaves the references' order; that order is read from the
/// references, shape by shape, not derived from Mesa's passes.
#[allow(clippy::too_many_arguments)]
pub(super) fn vs_ceilsign16(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    a: AluOp,
    s: &[ir::Src; 3],
    width: usize,
    id: u32,
    out: &mut [Val; 4],
) -> Result<bool, MaliError> {
    let u = Val::Undef;
    if vs_class_of(vs, m, ValueId(id))? != Prec::Medium || !vs_abs16(vs, m, w, s, width)? {
        return Ok(false);
    }
    /* the value a local's assignment alone reads (`res = ceil(in0)`), as
     * every reference has it. The `sign` inside the front end's `atan`
     * (builtin_call.rs; `common_functions`' neighbours
     * `angle_and_trigonometry.atan.mediump_*_vertex`) is read by the
     * expansion's product, and Mesa's `nir_atan` has no such `sign`: it
     * keeps its walk */
    let mut readers = 0;
    let mut stored = true;
    for op in m.instrs.iter() {
        let store = matches!(op, IrOp::StoreLocal { .. });
        op.for_each_src(|x| {
            if x.val == ValueId(id) {
                readers += 1;
                stored &= store;
            }
        });
    }
    if readers == 0 || !stored {
        return Ok(false);
    }
    let narrow = medium_src(vs, m, s[0])?;
    /* a float's operation is its lane in every lane of the walk */
    let splat = width > 1 && (1..width).all(|i| lane(w, s[0], i) == lane(w, s[0], 0));
    let wd = if splat { 1 } else { vs_width16(w, s, 1, width) };
    let mut x = [u; 4];
    let mut read = [0u8; MAX_NODES];
    for (i, xi) in x.iter_mut().enumerate().take(wd) {
        *xi = vs_lane16(vs, lane(w, s[0], i), narrow).ok_or(MaliError::Defect(Defect::IrIndex))?;
        match *xi {
            v if vs_is_f16(vs, v) => {}
            Val::Lane(n, c) if matches!(vs.nodes[n as usize].kind, Kind::Input { .. }) => read[n as usize] |= 1 << c,
            _ => return Ok(false),
        }
    }
    let mut sl = [Slot { key: (false, 0, 0), lane: 0, width: 0 }; 4];
    for i in 0..wd {
        let Val::Lane(n, c) = x[i] else { return Ok(false) };
        sl[i] = if vs_is_f16(vs, x[i]) {
            Slot { key: (false, n, 0), lane: c, width: vs.nodes[n as usize].width }
        } else if read[n as usize] >> (c & !1) & 3 == 3 {
            Slot { key: (true, n, c & !1), lane: c & 1, width: 2 }
        } else {
            Slot { key: (true, n, c), lane: 0, width: 1 }
        };
    }
    let Some(un) = units(&sl[..wd]) else { return Ok(false) };
    /* the narrowings, the attribute's lanes in lane order */
    let mut inputs = [0u16; 4];
    let mut ni = 0;
    for &v in &x[..wd] {
        if let Val::Lane(n, _) = v {
            if !vs_is_f16(vs, v) && !inputs[..ni].contains(&n) {
                inputs[ni] = n;
                ni += 1;
            }
        }
    }
    let mut narrowed = [[u; 4]; 4];
    for (k, &n) in inputs[..ni].iter().enumerate() {
        for lo in (0..4u8).step_by(2) {
            let pair = read[n as usize] >> lo & 3;
            if pair == 3 {
                narrowed[k][lo as usize] = vs_narrow_input(vs, n, lo)?;
                narrowed[k][lo as usize + 1] = vs_narrow_input(vs, n, lo + 1)?;
                continue;
            }
            for c in lo..lo + 2 {
                if pair >> (c - lo) & 1 != 0 {
                    /* a float's lane is narrowed alone, its load cut at it */
                    let cut = if wd == 1 { SCALAR_F2F16 } else { u };
                    narrowed[k][c as usize] = Val::Lane(vs_node16w(vs, Alu::F2f16, [Val::Lane(n, c), u, cut], 1)?, 0);
                }
            }
        }
    }
    for xi in x[..wd].iter_mut() {
        if let Val::Lane(n, c) = *xi {
            if !vs_is_f16(vs, *xi) {
                let k = inputs[..ni].iter().position(|&i| i == n).ok_or(MaliError::Defect(Defect::IrIndex))?;
                *xi = narrowed[k][c as usize];
            }
        }
    }
    /* the operand of a joined pair whose first result lane is `i`: the
     * two-lane value itself, or its `vec2` the other way round (read as
     * the value under `.h10`) */
    let joined = |vs: &mut Nir<'_>, i: usize| -> Result<Val, MaliError> {
        match un[i] {
            Some((j, true)) => Ok(Val::Lane(vs_node16w(vs, Alu::Vec2, [x[i], x[j], u], 2)?, 0)),
            _ => Ok(x[i]),
        }
    };
    /* the units in lane order: a joined pair at its first lane */
    let first = |i: usize| un[i].is_none_or(|(j, _)| i < j);
    if a == AluOp::Fceil {
        for two in [true, false] {
            for i in (0..wd).filter(|&i| first(i) && un[i].is_some() == two) {
                match un[i] {
                    Some((j, _)) => {
                        let v = joined(vs, i)?;
                        let n = vs_node16w(vs, Alu::Fceil, [v, u, u], 2)?;
                        out[i] = Val::Lane(n, 0);
                        out[j] = Val::Lane(n, 1);
                    }
                    None => out[i] = Val::Lane(vs_node16w(vs, Alu::Fceil, [x[i], u, u], 1)?, 0),
                }
            }
        }
        if splat {
            *out = [out[0]; 4];
        }
        return Ok(true);
    }
    let zero = Val::Const(0);
    /* one side's compares (`pos`: `0 < x`, else `x < 0`) in lane order, a
     * joined pair at its first lane; the one of result lane 0 last when
     * `zero_last` */
    let side = |vs: &mut Nir<'_>, pos: bool, zero_last: bool| -> Result<[Val; 4], MaliError> {
        let mut mk = [u; 4];
        let mut order = [0usize; 4];
        let mut no = 0;
        for i in (0..wd).filter(|&i| first(i)) {
            order[no] = i;
            no += 1;
        }
        if zero_last {
            order[..no].rotate_left(1);
        }
        for &i in &order[..no] {
            let (v, wn) = match un[i] {
                Some(_) => (joined(vs, i)?, 2),
                None => (x[i], 1),
            };
            let src = if pos { [zero, v, u] } else { [v, zero, u] };
            let n = vs_node16w(vs, Alu::Fcmp(Cmpf::Lt), src, wn)?;
            mk[i] = Val::Lane(n, 0);
            if let Some((j, _)) = un[i] {
                mk[j] = Val::Lane(n, 1);
            }
        }
        Ok(mk)
    };
    /* `b2f` of the masks of result lanes `k` and `k + 1` (one lane: of
     * lane `k`, the high lane of a joined pair read as `.h11`) */
    let b2f = |vs: &mut Nir<'_>, mk: &[Val; 4], k: usize| -> Result<Val, MaliError> {
        if k + 1 < wd {
            let v = vs_node16w(vs, Alu::Vec2, [mk[k], mk[k + 1], u], 2)?;
            return Ok(Val::Lane(vs_node16w(vs, Alu::B2f, [Val::Lane(v, 0), u, u], 2)?, 0));
        }
        match mk[k] {
            Val::Lane(_, 1) => {
                let v = vs_node16w(vs, Alu::Vec2, [mk[k], mk[k], u], 2)?;
                Ok(Val::Lane(vs_node16w(vs, Alu::B2f, [Val::Lane(v, 0), u, u], 2)?, 0))
            }
            v => Ok(Val::Lane(vs_node16w(vs, Alu::B2f, [v, u, u], 1)?, 0)),
        }
    };
    let (mut p, mut n) = ([u; 2], [u; 2]);
    if wd == 2 {
        /* two lanes narrowed alone: both sides' compares, `x < 0` first,
         * then the `b2f`s (deqp_c1_vceilsign_sign_mediump_vec2) */
        let mn = side(vs, false, true)?;
        let mp = side(vs, true, true)?;
        n[0] = b2f(vs, &mn, 0)?;
        p[0] = b2f(vs, &mp, 0)?;
    } else {
        /* a side's compares, then its `b2f`s; `0 < x` first
         * (deqp_c1_vceilsign_sign_mediump_{vec3,vec4}, and the one lane's
         * deqp_arith_op_common_sign_vs_mediump) */
        let mp = side(vs, true, false)?;
        for k in (0..wd).step_by(2) {
            p[k / 2] = b2f(vs, &mp, k)?;
        }
        let mn = side(vs, false, true)?;
        for k in (0..wd).step_by(2) {
            n[k / 2] = b2f(vs, &mn, k)?;
        }
    }
    for k in (0..wd).step_by(2) {
        let wn = if k + 1 < wd { 2 } else { 1 };
        let ng = vs_node16w(vs, Alu::Fneg, [n[k / 2], u, u], wn)?;
        let r = vs_node16w(vs, Alu::Fadd, [p[k / 2], Val::Lane(ng, 0), u], wn)?;
        out[k] = Val::Lane(r, 0);
        if wn == 2 {
            out[k + 1] = Val::Lane(r, 1);
        }
    }
    if splat {
        *out = [out[0]; 4];
    }
    Ok(true)
}
