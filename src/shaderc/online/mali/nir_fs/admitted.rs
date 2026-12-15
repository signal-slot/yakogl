// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The operand forms the selection admits at each place ([`ADMITTED`]), and
//! the varying and read records.

use super::{Alu, Leaf, Pairs, Swz, MAX_PAIRS, P};

/// What a node of the colour is, as an operand or as an output word.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Form {
    Half,
    HalfSwapped,
    Splat,
    Mk,
    Uniform,
    Const,
    /// An operation's result.
    Op,
    Neg,
    Abs,
    /// A word of the texture look-up's result.
    Tex,
    /// A word of the uniform array element read at a run-time index
    /// ([`Kind::UniformIdx`], Mesa's `LD_PKA`).
    Ubo,
}

/// Where a node stands: an operand of an operation, or an output word.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Place {
    AddA,
    AddB,
    MulA,
    MulB,
    FmaA,
    FmaB,
    FmaC,
    Output,
    /// The operand of an fneg.
    NegSrc,
    AbsSrc,
}

/// The places a [`Form`] may stand in.
pub(super) const PLACES: u8 = Place::AbsSrc as u8 + 1;
const _: () = assert!((Form::Ubo as u32 + 1) * PLACES as u32 <= u128::BITS);

/// A production of the vectoriser: a form in a place, one bit each
/// (`Form as u8 * PLACES + Place as u8`).
pub const fn prod(f: Form, at: Place) -> u128 {
    1 << (f as u8 * PLACES + at as u8)
}

/// The productions the references draw: a node in any other
/// place is refused ([`MaliError::FsOperandForm`]), until a reference
/// draws it.
pub const ADMITTED: u128 = {
    use Form::*;
    use Place::*;
    prod(Half, AddA)
        | prod(Half, AddB)
        | prod(Half, MulA)
        | prod(Half, MulB)
        | prod(Half, FmaA)
        | prod(Half, FmaB)
        | prod(Half, FmaC)
        | prod(Half, Output)
        | prod(HalfSwapped, AddA)
        | prod(HalfSwapped, MulA)
        | prod(HalfSwapped, FmaA)
        | prod(Splat, AddB)
        | prod(Splat, MulB)
        /* a lane first in a product of two lanes (deqp_misc_constmat_mat4
         * _mediump: `FMA.v2f16 r1, r0.h00, u2.w0, 0x0.neg`) */
        | prod(Splat, MulA)
        | prod(Splat, FmaB)
        | prod(Mk, AddB)
        | prod(Mk, FmaC)
        | prod(Mk, MulA)
        | prod(Mk, Output)
        | prod(Uniform, AddB)
        | prod(Uniform, MulB)
        | prod(Const, MulA)
        | prod(Const, MulB)
        | prod(Const, FmaB)
        | prod(Const, FmaC)
        | prod(Uniform, FmaB)
        | prod(Uniform, FmaC)
        | prod(Uniform, Output)
        | prod(Const, Output)
        | prod(Op, MulA)
        | prod(Op, Output)
        | prod(Const, AddA)
        | prod(HalfSwapped, AddB)
        /* a swapped pair second in a product, a `.h10` swizzle on the
         * operand (deqp_opform_mul_float_vec4's `in0 * v_in1.wzyx`:
         * `FMA.v2f16 r2, r0.h00, r2^.h10, 0x0.neg`) */
        | prod(HalfSwapped, MulB)
        /* `-a2.yx` (fsneg_swapped, fstex_cubedir_negyx) */
        | prod(HalfSwapped, NegSrc)
        | prod(Half, NegSrc)
        | prod(Op, NegSrc)
        | prod(Neg, AddB)
        | prod(Neg, FmaA)
        | prod(Neg, Output)
        | prod(Half, AbsSrc)
        | prod(Op, AbsSrc)
        | prod(Const, AddB)
        | prod(Abs, AddA)
        | prod(Abs, MulA)
        | prod(Abs, NegSrc)
        | prod(Abs, Output)
        | prod(Tex, Output)
        /* dEQP's operator colour, `vec4(res, 0.0, 0.0, 1.0) * scale + bias`
         * ([`vectorise`]'s computed lane beside a constant): the lane and
         * the constant's half fused-multiplied (deqp_constop_op_abs:
         * `U16_TO_U32` then `FMA.v2f16`) */
        | prod(Mk, FmaA)
        /* #32 (b): case 122's `0.5 * (fcols[fidx] + t)` (uniidx_i), case
         * 108 D's `fcols[fidx]` alone (uniidx_d) and case 197's `mix(v,
         * t, u_pick)`, `ffma(u_pick, t - v, v)` (vtl_fs) */
        | prod(Ubo, AddA)
        | prod(Ubo, Output)
        | prod(Tex, AddA)
        | prod(Tex, AddB)
        | prod(Op, MulB)
        | prod(Op, FmaB)
        | prod(Uniform, FmaA)
        /* case 2's `t0 * 0.5 + t1 * 0.25` (texmore_2): the fusion's
         * `ffma(t0, 0.5, fmul(t1, 0.25))` */
        | prod(Tex, MulA)
        | prod(Tex, FmaA)
        /* a uniform first in a sum: `mix(color1, color2, t)` of two vec3
         * uniforms, `FADD.v2f16 r1, u2.w1, u2.w0.neg` (gm2_fsop_1,
         * jellyfish fs 8ee5; docs/notes/mali-fs-operand.md) */
        | prod(Uniform, AddA)
        /* `mix`'s `b - a` of two uniforms, the negation a modifier of the
         * uniform (`u2.w0.neg`, gm2_fsop_1) */
        | prod(Uniform, NegSrc)
        | prod(Op, FmaC)
        /* case 75's `vec4(u_k.x - 0.5, u_k.y - 1.0, 1.0 - u_k.z, 1.0)`
         * (varyconst_75_immneg): the uniform's pair first in a sum */
        | prod(Uniform, AddA)
        /* `mix`'s `b - a` of two uniforms, the negation a modifier of the
         * uniform (`u2.w0.neg`, gm2_fsop_1) */
        | prod(Uniform, NegSrc)
        /* case 166's `u_p[56].x * u_p[0]` (unitype_166a): a uniform's
         * component first in a product, `fmul %2.xx, %3.xy` */
        | prod(Uniform, MulA)
        /* case 166's `r += u_w[0].x * texture2D(u_s0, c)` (unitype_166c):
         * a look-up's word second in the product and in its fusion,
         * `ffma(u_w[k].x, t, r)` */
        | prod(Tex, MulB)
        | prod(Tex, FmaB)
        /* glmark2's `Color = vec4(diffuse * Albedo.rgb, Albedo.a)` of a
         * white `Albedo` (gm2_arithconst_3): three colour lanes the link
         * merged into one, the first output word that lane in both
         * halves, `IADD.v2u16 r1, r0.h00, 0x0` */
        | prod(Splat, Output)
        /* glmark2's lit `vec3(0.1) + vec3(0.8 * d)` (gm2_fsarith_1): the
         * constant pair first in the fused product, `FMA.v2f16 r1, u8.w0,
         * r1^.h00, 0x2E660000.h11` */
        | prod(Const, FmaA)
        /* `mix(a, b, t)` of a float varying `t` (gm2_fsmisc_7): `t`
         * converted alone, first in the `ffma`, `FMA.v2f16 r0, r4.h00, r2^,
         * r0^` */
        | prod(Splat, FmaA)
        /* `mix(FILL, LINE, I)` of a computed scalar `I` (gm2_fsmisc_6): `I`
         * first in the `ffma`, `FMA.v2f16 r1, r0.h00, u2.w1, 0x38000000` */
        | prod(Op, FmaA)
        /* terrain's `mix(a, b, 1.0 - c)` of three look-ups (gm2_texswz_5):
         * a word negated in the sum, `FADD.v2f16 r0, 0x3C000000.h11,
         * r0.neg`, and the addend of the `ffma`, `FMA.v2f16 r0, r0^, r4^,
         * r2^` */
        | prod(Tex, NegSrc)
        | prod(Tex, FmaC)
        /* dEQP's `res += u_arr[k]` over a mediump vec2, vec3 or vec4 array
         * (deqp_uniarray_vec4_const_fs): the running sum first, `FADD.v2f16
         * r0, r0^, u4.w0` */
        | prod(Op, AddA)
        /* deqp_uniarray_dyn_vec4_fs's first sum of two loaded elements,
         * `FADD.v2f16 r1, r4^, r2^` */
        | prod(Ubo, AddB)
};

/// fsopform FO1 (docs/notes/mali-fsopform-lowering.md): the productions
/// outside [`ADMITTED`] whose words are already Mesa's, in the shapes where
/// a reference shows it, admitted for the colour of `pr` (`roots`, its two
/// output words); 0 where another shape has them. The same production in
/// another shape keeps [`MaliError::FsOperandForm`]: Mesa reassociates a
/// lane's constants, folds a constant lane or pairs lanes otherwise there
/// (FO2/FO3). The pair graph is that of the IR this compile reads, the
/// link's constant lanes folded in when the link compiles it.
pub(super) fn fo1_admitted(pr: &Pairs, roots: [u8; 2]) -> u128 {
    let mut reached = [false; MAX_PAIRS];
    for r in roots {
        reach(pr, r, &mut reached);
    }
    let reached = &reached[..pr.n];
    let node = |x: u8| pr.nodes[x as usize];
    let root = |i: usize| roots.contains(&(i as u8));
    let ops = || {
        (0..pr.n).filter(|&i| reached[i]).filter_map(|i| match pr.nodes[i] {
            P::Op(op, s) => Some((i, op, s)),
            P::Leaf(_) => None,
        })
    };
    let pair = |x: u8| matches!(node(x), P::Leaf(Leaf::Half { swz: Swz::H01, .. }));
    let lone = |x: u8| pr.scalar[x as usize];
    let uni_pair = |x: u8| matches!(node(x), P::Leaf(Leaf::Uniform { swz: Swz::H01, .. }));
    /* a one-lane sum of a varying's lane and a constant */
    let lane_sum = |x: u8| {
        lone(x)
            && matches!(node(x), P::Op(Alu::Fadd, [a, b, _])
                if matches!(node(a), P::Leaf(Leaf::Half { .. } | Leaf::Splat { .. }))
                    && matches!(node(b), P::Leaf(Leaf::Const(_))))
    };
    let zero_half = |c: u32| c & 0x7fff == 0 || c >> 16 & 0x7fff == 0;
    let lone_half = |x: u8| lone(x) && matches!(node(x), P::Leaf(Leaf::Half { .. }));
    /* Mesa's vectoriser pairs two one-lane operations of one kind into
     * one two-lane operation (trigonometric.fragment.90's two sums of a
     * varying's lane and a constant: `FADD.v2f16 r1, r0.h00, u2.w0`) */
    let paired = ops().any(|(i, op, _)| lone(i as u8) && ops().any(|(j, o, _)| j != i && o == op && lone(j as u8)));
    let mut admit = 0;

    /* MA: the `vec2` of a varying's lane and a constant half, of a one-lane
     * sum and a constant half, or of a one-lane sum and a varying's lane,
     * first in a sum that is an output word, the second operand a
     * constant pair, a varying's pair or that pair negated
     * (deqp_fsopform_ma_rnd_expr3: `MKVEC.v2i16 r0, u2.w0.h0, r0^.h0`,
     * `FADD.v2f16 r0, r0^, r1^.neg`). A sum another operation reads
     * carries a second constant Mesa adds first (conditionals.fragment.17),
     * a pack of a product is Mesa's FMA (exponential.fragment.9) and a
     * uniform's pair negated second is ordered otherwise
     * (basic_expression.fragment.98); a uniform's pair second is drawn
     * (deqp_fsopform_ma_inter_25: `FADD.v2f16 r0, r0^, u3.w0`).
     * A ±0.0 half of the constant pair is Mesa's `fadd(a, 0.0)` folded away,
     * the other lane added alone (deqp_fsopform_ma_inter_95: `FADD.v2f16
     * r0, r0^.h00, 0x40000000.h11`) */
    let ma_first = |x: u8| match node(x) {
        P::Leaf(Leaf::Mk { .. }) => true,
        P::Leaf(Leaf::Lane { x: l, .. }) => lane_sum(l),
        P::Leaf(Leaf::Pack { x: a, y: b }) => lane_sum(a) && lone_half(b),
        _ => false,
    };
    let ma_second = |y: u8| match node(y) {
        P::Leaf(Leaf::Const(c)) => !zero_half(c),
        P::Op(Alu::Fneg, [h, ..]) => pair(h),
        _ => pair(y) || uni_pair(y),
    };
    let ma = |i: usize, s: [u8; 3]| root(i) && !lone(i as u8) && ma_first(s[0]) && ma_second(s[1]);
    let sums = || ops().filter(|&(i, op, s)| op == Alu::Fadd && !lone(i as u8) && pr.form(s[0]) == Form::Mk);
    if sums().next().is_some() && !paired && sums().all(|(i, _, s)| ma(i, s)) {
        admit |= prod(Form::Mk, Place::AddA);
    }

    /* MB: the `vec2` of a varying's lane and a constant half second in a
     * product that is an output word, the first factor a uniform's pair or
     * a varying's pair (deqp_fsopform_mb_cond4: `MKVEC.v2i16 r0, r0^.h0,
     * u2.w0.h0`, `FMA.v2f16 r0, r1^, r0^, 0x0.neg`); or the `vec2` of a
     * compare's `b2f` and a constant half second in a product with a
     * constant pair (comparison_ops.fragment.28). Beside a constant pair
     * Mesa folds a constant lane (basic_expression.fragment.19), a `vec2`
     * first is ordered otherwise (scalar_conversion.fragment.70) */
    let b2f_lane = |x: u8| {
        matches!(node(x), P::Leaf(Leaf::Lane { x: l, first: false, .. })
            if lone(l) && matches!(node(l), P::Op(Alu::B2f, ..)))
    };
    /* `x / vecN`: the `vec2` of two one-lane reciprocals second in a
     * product or an FMA, the first factor a lane in both halves, a
     * uniform's pair or a varying's pair, wherever it stands
     * (deqp_fsopform_mb_div_float_vec4: `FRCP.f16 r3, r2.h11`, `FRCP.f16
     * r2, r2^.h00`, `MKVEC.v2i16 r2, r3^.h0, r2^.h0`, `FMA.v2f16 r2,
     * r0.h00, r2^, 0x0.neg`; deqp_fsopform_mbf_matdiv_mat3's FMA) */
    let rcp = |x: u8| lone(x) && matches!(node(x), P::Op(Alu::Frcp, ..));
    let rcp_pack = |x: u8| matches!(node(x), P::Leaf(Leaf::Pack { x: a, y: b }) if rcp(a) && rcp(b));
    let splat = |x: u8| matches!(node(x), P::Leaf(Leaf::Splat { .. }));
    /* a product's lanes taken apart and packed again is opform O1's
     * regrouping (FO2c: the mat4 division, deqp_fsunires_mat4_div_mat4) */
    let regrouped = (0..pr.n).any(|i| reached[i] && matches!(pr.nodes[i], P::Leaf(Leaf::Part { .. })));
    let divisor = |s: [u8; 3]| !regrouped && rcp_pack(s[1]) && (splat(s[0]) || uni_pair(s[0]) || pair(s[0]));
    let mb = |i: usize, s: [u8; 3]| {
        divisor(s)
            || root(i)
                && !lone(i as u8)
                && match (node(s[0]), node(s[1])) {
                    (_, P::Leaf(Leaf::Mk { first: false, .. })) => uni_pair(s[0]) || pair(s[0]),
                    (P::Leaf(Leaf::Const(_)), _) => b2f_lane(s[1]),
                    _ => false,
                }
    };
    let mk_mul = |(i, op, s): (usize, Alu, [u8; 3])| {
        matches!(op, Alu::Fmul | Alu::Ffma)
            && !lone(i as u8)
            && pr.form(s[1]) == Form::Mk
            && !matches!(node(s[1]), P::Leaf(Leaf::Mk { first: true, .. }))
    };
    let products = || ops().filter(|&o| mk_mul(o));
    let fused = |op: Alu| products().any(|(_, o, _)| o == op);
    if products().next().is_some() && products().all(|(i, op, s)| if op == Alu::Ffma { divisor(s) } else { mb(i, s) }) {
        if fused(Alu::Fmul) {
            admit |= prod(Form::Mk, Place::MulB);
        }
        if fused(Alu::Ffma) {
            admit |= prod(Form::Mk, Place::FmaB);
        }
    }

    /* SA: a lane in both halves first in a sum that is an output word, the
     * second operand a varying's pair swapped (deqp_fsopform_sa_add_float
     * _vec4: `FADD.v2f16 r2, r0.h00, r2^.h10`); the pair in order has no
     * reference (mali/tests.rs, `f + v`) */
    let swapped = |x: u8| matches!(node(x), P::Leaf(Leaf::Half { swz: Swz::H10, .. }));
    let splat_sums = || ops().filter(|&(i, op, s)| op == Alu::Fadd && !lone(i as u8) && pr.form(s[0]) == Form::Splat);
    if splat_sums().next().is_some() && splat_sums().all(|(i, _, s)| root(i) && splat(s[0]) && swapped(s[1])) {
        admit |= prod(Form::Splat, Place::AddA);
    }

    /* NG: the `vec2` of a varying's lane and a constant half negated, first
     * in an FMA that is an output word by a constant pair, its addend a
     * constant pair or a varying's pair: the negation a modifier of the
     * operand (deqp_fsopform_ns_rnd_expr64: `FMA.v2f16 r0, r0^.neg, u2.w1,
     * r2^`) */
    let neg_mk = |x: u8| matches!(node(x), P::Op(Alu::Fneg, [m, ..]) if matches!(node(m), P::Leaf(Leaf::Mk { .. })));
    let konst = |x: u8| matches!(node(x), P::Leaf(Leaf::Const(_)));
    let negs = || ops().filter(|&(i, op, s)| op == Alu::Fneg && !lone(i as u8) && pr.form(s[0]) == Form::Mk);
    let fma_of = |n: usize| {
        ops().all(|(i, op, s)| {
            !s[..op.arity()].contains(&(n as u8))
                || (op == Alu::Ffma
                    && root(i)
                    && s[0] == n as u8
                    && s[1] != n as u8
                    && s[2] != n as u8
                    && konst(s[1])
                    && (konst(s[2]) || pair(s[2])))
        }) && !root(n)
    };
    if negs().next().is_some() && negs().all(|(i, _, _)| neg_mk(i as u8) && fma_of(i)) {
        admit |= prod(Form::Mk, Place::NegSrc);
    }
    admit
}

/// Mark the nodes under `x` in `seen`: an operation's sources and the
/// nodes a leaf names.
fn reach(pr: &Pairs, x: u8, seen: &mut [bool; MAX_PAIRS]) {
    if seen[x as usize] {
        return;
    }
    seen[x as usize] = true;
    match pr.nodes[x as usize] {
        P::Op(op, s) => {
            for &y in &s[..op.arity()] {
                reach(pr, y, seen);
            }
        }
        P::Leaf(Leaf::Lane { x: y, .. } | Leaf::Zext(y) | Leaf::Part { x: y, .. }) => reach(pr, y, seen),
        P::Leaf(Leaf::Pack { x: a, y: b }) => {
            reach(pr, a, seen);
            reach(pr, b, seen);
        }
        P::Leaf(_) => {}
    }
}

/// One load of the fragment shader: a 16-byte slot of the compacted
/// generic varyings (`slot`, its first `comps` components, at byte
/// `16 * slot`; [`layout`]), or gl_PointCoord (slot [`POINT_COORD`], two
/// components); `key` is its first read ([`order_keys`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FsVarying {
    pub location: u8,
    pub comps: u8,
    pub offset: u16,
    pub(super) key: u32,
    /// Loaded flat (`.src_flat32`): the vertex shader computes its lanes
    /// from uniforms alone ([`super::super::link::FsConsts::flat`]).
    pub flat: bool,
    /// Holds lanes the program does not read: of a varying the link keeps
    /// whole ([`kept_whole`], a dot product's), loaded at the slot's width
    /// ([`layout`]).
    pub whole: bool,
}

impl FsVarying {
    pub const NONE: FsVarying = FsVarying { location: 0, comps: 0, offset: 0, key: 0, flat: false, whole: false };

    pub const fn new(location: u8, comps: u8, offset: u16, key: u32) -> FsVarying {
        FsVarying { location, comps, offset, key, flat: false, whole: false }
    }

    /// Its first read, as an order key.
    pub const fn key(&self) -> u32 {
        self.key
    }
}

/// A varying the fragment shader reads, as the link pairs it: its location,
/// the components read (`mask`) and the byte offset of the first in the
/// compacted layout, where they follow each other.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FsRead {
    pub location: u8,
    pub mask: u8,
    pub offset: u16,
}
