// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `texture2DProj` of a computed coordinate in a mediump shader: the lanes
//! s, t and the divisor each in its own form, and the divide as Mesa's
//! `nir_lower_tex` writes it (`project_src`, nir_lower_tex.c:54-110: `inv =
//! frcp(proj)`, then `fmul(coord, inv)`), folded as NIR's rules fold it.

use super::*;

/// A lane of a mediump projection's coordinate ([`TexLookup::proj`]): an
/// fp32 constant, lane `c` of the varying at location `loc` read raw (the
/// load's word: a texture argument stays as it is, `visit_enter(ir_texture
/// *)`, lower_precision.cpp:785-790), or an fp16 node read through the
/// swizzle of its half and widened at the look-up (`F16_TO_F32`).
#[derive(Clone, Copy)]
pub(super) enum ProjLane {
    F32(u32),
    Input(u8, u8),
    Node(PairId, Swz),
}

/// A lane the walk takes as a projection's s, t or divisor: a constant, a
/// varying's lane ([`bias_lane`]), a float uniform's lane or a computed
/// lane, whose forms the selection checks ([`proj_lanes`]).
pub(super) fn proj_lane_taken(f: &Fs<'_>, v: Val) -> bool {
    match v {
        Val::Const(_) => true,
        Val::Undef => false,
        _ => bias_lane(f, v).is_some() || f.alu_of(v).is_some() || f.uniform_dword(v).is_some(),
    }
}

/// The three lanes of a projection's coordinate, `src` the look-up node's
/// sources (s, t, the divisor).
///
/// - A lane that is no operation's result is the load's fp32 word or the
///   constant itself (deqp_texmiscres_tk_rnd_proj_const_lane's `vec3(c,
///   true, b)`: `FRCP.f32 r0, r0^` of the load's word, `FMA.f32 r1, u2.w0,
///   r0` of 6.0).
/// - Computed s and t are one fp16 pair (`nir_opt_vectorize`), a computed
///   lane alone a tree of one lane ([`lane_tree`]), a float uniform's lane
///   its half of the word ([`cube_lane`]); each is `F16_TO_F32`'d at the
///   look-up, s, then t, then the divisor (deqp_texmiscres_tk_rnd_bias_dead
///   _proj: `F16_TO_F32 r2, r0.h0`, `F16_TO_F32 r0, r0^.h1`, `F16_TO_F32
///   r1, r1^.h0`, then `FRCP.f32`).
/// - A constant beside a computed lane is the mediump expression's, which
///   NIR folds through fp16 (`f2f32(f2fmp(c))`); one fp16 does not hold
///   exactly has no reference.
/// - With a bias (`bias`, [`TexLookup::bias`]) the lanes are raw or
///   constant (deqp_texproj_rnd_bias_ones).
pub(super) fn proj_lanes(
    f: &mut Fs<'_>,
    pr: &mut Pairs,
    src: [Val; 3],
    bias: Val,
    ubo: &UboLayout,
) -> Result<[ProjLane; 3], MaliError> {
    let computed = |f: &Fs<'_>, v: Val| f.alu_of(v).is_some();
    let any = src.iter().any(|&v| computed(f, v));
    /* an fp16 lane beside a bias: where its `F16_TO_F32` stands among the
     * bias's rows has no reference */
    if bias != Val::Undef && src.iter().any(|&v| !matches!(v, Val::Const(_)) && bias_lane(f, v).is_none()) {
        return Err(MaliError::TexKind);
    }
    /* a computed lane that is no fp16 value (an int lane's vector, which
     * Mesa builds at fp32 on the loads' words: deqp_texmiscres_tk_rnd_proj
     * _mul, _sub_int, deqp_texlook_rnd_proj98) is not lowered yet */
    if src.iter().any(|&v| computed(f, v) && !f.is_f16(v)) {
        return Err(MaliError::TexCoord);
    }
    let mut out = [ProjLane::F32(0); 3];
    let pair = computed(f, src[0]) && computed(f, src[1]);
    if pair {
        let xy = vectorise(f, pr, src[0], src[1], 0, ubo)?;
        pr.note(xy, Place::Output, &mut f.prods);
        /* the pair's productions are the colour's ([`ADMITTED`]), and,
         * where s and t are one tree lane for lane ([`same_tree`]), the
         * ones the projections' references draw: the lane and constant
         * word first in a sum and under a negation (`vec3(d, c, 5) - b`,
         * deqp_texproj_rnd_diff_const: `MKVEC.v2i16`, `FADD.v2f16 r0, r1^,
         * r0^.neg`), second in a product (`vec3(f, f, e) * d`,
         * deqp_texproj_rnd_prod_dead), and the swapped pair as an FMA's
         * factor (deqp_texmiscres_tk_allf_proj_fma's `n + m * l.yxz`:
         * `FMA.v2f16 r0, r5^, r3^.h10, r0^`). Lanes of two trees pair
         * otherwise in Mesa (all_features.fragment.54's `d * c * vec3(b, b,
         * true).yzx`, t one product short: NIR drops its product by 1.0),
         * which no reference here draws */
        let own = if same_tree(f, src[0], src[1], 0) && !src[..2].iter().any(|&v| unit_product(f, v, 0)) {
            prod(Form::Mk, Place::AddA)
                | prod(Form::Mk, Place::NegSrc)
                | prod(Form::Mk, Place::MulB)
                | prod(Form::HalfSwapped, Place::FmaB)
        } else {
            0
        };
        if f.prods & !(ADMITTED | own) != 0 {
            return Err(MaliError::FsOperandForm);
        }
        out[0] = ProjLane::Node(xy, Swz::H00);
        out[1] = ProjLane::Node(xy, Swz::H11);
    }
    for (i, &v) in src.iter().enumerate() {
        if pair && i < 2 {
            continue;
        }
        out[i] = match v {
            Val::Const(c) if any && f16_exact(c).is_none() => return Err(MaliError::Fp16Inexact),
            Val::Const(c) => ProjLane::F32(c),
            _ if computed(f, v) => {
                let n = lane_tree(f, pr, v, 0, ubo)?;
                late_rules(pr, [n, n]);
                ProjLane::Node(n, Swz::H00)
            }
            _ => match bias_lane(f, v) {
                Some((loc, c)) => ProjLane::Input(loc, c),
                None => match cube_lane(f, pr, v, ubo)? {
                    CubeLane::F32(c) => ProjLane::F32(c),
                    CubeLane::Node(n, swz) => ProjLane::Node(n, swz),
                },
            },
        };
    }
    Ok(out)
}

/// The raw varying lanes a projection reads as the loads' fp32 words, in
/// the coordinate's order (s, t, the divisor).
pub(super) fn proj_raw(l: Option<[ProjLane; 3]>) -> [Option<(u8, u8)>; 3] {
    l.map_or([None; 3], |l| {
        l.map(|l| match l {
            ProjLane::Input(loc, c) => Some((loc, c)),
            _ => None,
        })
    })
}

/// The fp16 nodes a projection's lanes read.
pub(super) fn proj_nodes(l: Option<[ProjLane; 3]>) -> [Option<PairId>; 3] {
    l.map_or([None; 3], |l| {
        l.map(|l| match l {
            ProjLane::Node(x, _) => Some(x),
            _ => None,
        })
    })
}

/// The divide of a projection as rows on the lanes' fp32 sources `w` (s,
/// t, the divisor): the staging words S and T. `frcp` of a constant folds
/// (`1.0f / q`, deqp_texlook_rnd_proj98's `0xbeaaaaab` of -3.0), and so do
/// the products: by zero, 0.0 (`('~fmul', a, 0.0)`, nir_opt_algebraic.py;
/// proj98's `MOV.i32 r2, 0x0`), by 1.0, the reciprocal itself
/// (deqp_texmiscres_tk_rnd_proj_const_lane's `MOV.i32 r3, r0^`), of two
/// constants, their fp32 product. Every other is `FMA.f32 lane, rcp,
/// 0x0.neg`, the reciprocal its second source.
pub(super) fn proj_rows(p: &mut Prog<'_>, rows: &mut u128, w: [Src; 3]) -> Result<[Src; 2], MaliError> {
    let r32 = |op: Alu| Row { op, bits: 32, width: 1 };
    let k = |s: Src| match s.idx {
        Idx::Const(c) => Some(c),
        _ => None,
    };
    let rcp = match k(w[2]) {
        Some(q) => Src::of(Idx::Const((1.0f32 / f32::from_bits(q)).to_bits())),
        None => Src::ssa(row(p, rows, r32(Alu::Frcp), &[w[2]])?),
    };
    let mut st = [Src::NULL; 2];
    for (o, &l) in st.iter_mut().zip(&w[..2]) {
        *o = match (k(l), k(rcp)) {
            (Some(c), _) if c << 1 == 0 => Src::of(Idx::Const(0)),
            (Some(F32_ONE), _) => rcp,
            (Some(c), Some(r)) => Src::of(Idx::Const((f32::from_bits(c) * f32::from_bits(r)).to_bits())),
            _ => Src::ssa(row(p, rows, r32(Alu::Fmul), &[l, rcp])?),
        };
    }
    Ok(st)
}

/// The load lanes a projection's coordinate reads, in the order its
/// variables' `f2fmp`s stand: glsl_to_nir visits the coordinate's
/// expression operand by operand, each operand lane by lane, a grafted
/// local where it is read, so a lane's variable is converted where the walk
/// first meets it, whatever row reads it first
/// (deqp_texmisc_tk_rnd_proj_sum's `vec3(c, f, e) + vec3(d, c, b)` of `b =
/// h + g`, `d` and `h` one load's x and y: `f2fmp(d)` first, so
/// `V2F32_TO_V2F16 r0, r0^, r1^` with `d` low, though `h + g` is the first
/// row). One mask of lanes per load for each step of that order; the
/// selection makes the conversions not made yet in it ([`select`]).
pub(super) fn proj_reads(f: &Fs<'_>, src: [Val; 3]) -> [[u8; MAX_VARYINGS]; 9] {
    fn reads(f: &Fs<'_>, v: Val, depth: u8, m: &mut [u8; MAX_VARYINGS]) {
        let Val::Lane(n, c) = v else { return };
        let nd = f.nir.nodes[n as usize];
        match nd.kind {
            Kind::Input { loc, .. } => {
                if let Ok((k, l)) = index(f, loc, c) {
                    m[k as usize] |= 1 << (l & 3);
                }
            }
            Kind::Alu(_) if depth < 32 => {
                for s in nd.src {
                    reads(f, s, depth + 1, m);
                }
            }
            _ => {}
        }
    }
    let mut out = [[0u8; MAX_VARYINGS]; 9];
    let ops = src.map(|v| f.alu_of(v));
    let same = match ops {
        [Some((a, _)), Some((b, _)), Some((c, _))] => a == b && b == c,
        _ => false,
    };
    for (i, &v) in src.iter().enumerate() {
        match ops[i] {
            Some((_, s)) if same => {
                for (j, &o) in s.iter().enumerate() {
                    reads(f, o, 0, &mut out[3 * j + i]);
                }
            }
            _ => reads(f, v, 0, &mut out[6 + i]),
        }
    }
    out
}

/// [`proj_divide`] of a coordinate with a constant lane beside raw varying
/// lanes, the divisor one of them: `s * rcp(q)` and `t * rcp(q)` as the
/// walk's rules leave them, a product by 1.0 the reciprocal itself
/// (`vec3(1, 1, d)`) and a product by zero the constant 0.0 (`vec3(d, 0,
/// c)`). Some([s, t, q]) with the constant put back; None: both lanes are
/// products ([`proj_divide`]'s own form), or another form.
pub(super) fn proj_divide_folded(f: &Fs<'_>, s: Val, t: Val) -> Option<[Val; 3]> {
    let rcp = |v: Val| matches!(f.alu_of(v), Some((Alu::Frcp, _)));
    let product = |v: Val| match f.alu_of(v) {
        Some((Alu::Fmul, a)) if rcp(a[1]) => Some((a[0], a[1])),
        _ => None,
    };
    /* the reciprocal the lanes share */
    let r = [s, t].into_iter().find_map(|v| if rcp(v) { Some(v) } else { product(v).map(|p| p.1) })?;
    let (Alu::Frcp, q) = f.alu_of(r)? else { return None };
    let raw = |v: Val| f.alu_of(v).is_none() && bias_lane(f, v).is_some();
    let lane = |v: Val| match (v, product(v)) {
        _ if v == r => Some(Val::Const(F32_ONE)),
        (Val::Const(c), _) if c << 1 == 0 => Some(Val::Const(0)),
        (_, Some((a, b))) if b == r && (raw(a) || matches!(a, Val::Const(_))) => Some(a),
        _ => None,
    };
    let src = [lane(s)?, lane(t)?, q[0]];
    (raw(q[0]) && src[..2].iter().any(|v| matches!(v, Val::Const(_)))).then_some(src)
}

/// Lanes `a` and `b` are one tree lane for lane: the same operation at
/// each level, whatever the leaves are.
fn same_tree(f: &Fs<'_>, a: Val, b: Val, depth: u8) -> bool {
    match (f.alu_of(a), f.alu_of(b)) {
        (None, None) => true,
        (Some((x, s)), Some((y, t))) if x == y && depth < 16 => {
            s.iter().zip(&t).all(|(&p, &q)| same_tree(f, p, q, depth + 1))
        }
        _ => false,
    }
}

/// Lane `v`'s tree holds a product by the constant 1.0, which NIR drops
/// (`('fmul', a, 1.0)`, nir_opt_algebraic.py).
fn unit_product(f: &Fs<'_>, v: Val, depth: u8) -> bool {
    match f.alu_of(v) {
        Some((Alu::Fmul, s)) if s[..2].contains(&Val::Const(F32_ONE)) => true,
        Some((_, s)) if depth < 16 => s.iter().any(|&x| unit_product(f, x, depth + 1)),
        _ => false,
    }
}
