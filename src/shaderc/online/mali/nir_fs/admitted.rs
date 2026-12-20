// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The operand forms the selection admits at each place ([`ADMITTED`]), and
//! the varying and read records.

use super::{Alu, Leaf, PairId, Pairs, Swz, P};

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
        /* a swapped pair as a colour word (fsopform FO5:
         * deqp_fsopform_ho_attrloc_vec2's `IADD.v2u16 r1, r0.h10, 0x0`;
         * deqp_fsopform_ho_rnd_expr89's swapped conversion) */
        | prod(HalfSwapped, Output)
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

/// The productions outside [`ADMITTED`] that this colour's pair graph draws
/// with Mesa's words as it stands (fsopform step FO1,
/// docs/notes/mali-fsopform-lowering.md section 7): each is taken only
/// when every node of that form in that place has one of the shapes below,
/// so a shape whose words differ keeps the refusal for the whole colour.
/// `roots` are the colour's two words. The graph is the one of the IR this
/// compile was given: the shader's own, or the one the link folded the
/// vertex shader's constant lanes into.
pub(super) fn drawn_forms(pr: &Pairs, roots: [PairId; 2]) -> u128 {
    let nodes = &pr.nodes[..pr.n];
    let node = |x: PairId| pr.nodes[x.ix()];
    let reads = |n: &P, i: PairId| matches!(*n, P::Op(op, s) if s[..op.arity()].contains(&i));
    /* a word of the colour that no operation reads */
    let word = |i: usize| roots.contains(&PairId::new(i)) && !nodes.iter().any(|n| reads(n, PairId::new(i)));
    let halves = |x: PairId| match node(x) {
        P::Leaf(Leaf::Const(b)) => Some([b as u16, (b >> 16) as u16]),
        _ => None,
    };
    let zero = |h: u16| h & 0x7fff == 0;
    /* a varying's or a uniform's pair in order */
    let pair =
        |x: PairId| matches!(node(x), P::Leaf(Leaf::Half { swz: Swz::H01, .. } | Leaf::Uniform { swz: Swz::H01, .. }));
    let pair_or_neg = |x: PairId| pair(x) || matches!(node(x), P::Op(Alu::Fneg, [y, ..]) if pair(y));
    let mk = |x: PairId| matches!(node(x), P::Leaf(Leaf::Mk { .. }));
    /* the constant operands of the two words, when both words are `op` of a
     * constant pair at source `k` and a lane beside a constant at the other:
     * Mesa keeps one constant vector's two pairs as they are only while no
     * component repeats (nir_opt_shrink_vectors drops a repeated one, the
     * second word's pair is then no aligned pair of the load_const and its
     * operation is drawn per lane: `vec4(-0.25, -0.25, 0.0, 0.5) * vec4(d,
     * -0.0, b, a)` is `FMA.v2f16 r0, 0x0, r0^.h11, 0x0.neg` of the lane
     * alone) */
    let both_apart = |op: Alu, k: usize| {
        let c = roots.map(|r| match node(r) {
            P::Op(o, s) if o == op && mk(s[1 - k]) => halves(s[k]),
            _ => None,
        });
        match c {
            [Some(a), Some(b)] => {
                let h = [a[0], a[1], b[0], b[1]];
                (0..4).all(|i| (i + 1..4).all(|j| h[i] != h[j]))
            }
            _ => false,
        }
    };
    let mut out = 0;

    /* MA, a lane beside a constant first in a sum that is a word of the
     * colour (deqp_fsopform_ma_rnd_expr3: `MKVEC.v2i16 r0, u2.w0.h0,
     * r0^.h0`, `FADD.v2f16 r0, r0^, r1^.neg`; ma_inter_25's `FADD.v2f16 r0,
     * r0^, u2.w1`), the second operand a pair in order, its negation, or a
     * constant pair. Not drawn so, and refused:
     * - a sum another operation reads (Mesa sums a lane's constants first,
     *   deqp_fsopform_ob_rnd_expr0);
     * - a constant pair with a zero half (Mesa drops `x + 0.0` and adds the
     *   lane alone: deqp_fsopform_ma_inter_95's `FADD.v2f16 r0, r0^.h00,
     *   0x40000000.h11`) or, in the second word, one whose constant vector's
     *   first pair is not seen (`both_apart`);
     * - the lane of a load whose pair is read swapped (the lane's narrowing
     *   stands after the swapped conversion in Mesa);
     * - a second `vec2` as the other operand (deqp_fsopform_ma_rnd_swz0: the
     *   two `MKVEC` stand in the other order);
     * - more than one one-lane tree in the colour (their order is not
     *   Mesa's: deqp_fsopform_mafma_rnd_exp9).
     * A `vec2` of a one-lane operation and a varying's lane is drawn the
     * same way (random.swizzle.fragment.3). */
    let mk_first = |n: &P| matches!(*n, P::Op(Alu::Fadd, [x, ..]) if pr.form(x) == Form::Mk);
    let swapped = |k: u8| nodes.iter().any(|n| matches!(*n, P::Leaf(Leaf::Half { k: l, swz: Swz::H10, .. }) if l == k));
    let lone = |x: PairId| pr.scalar[x.ix()] && matches!(node(x), P::Op(..));
    let lone_trees = (0..pr.n)
        .filter(|&i| {
            lone(PairId::new(i)) && !nodes.iter().enumerate().any(|(j, n)| pr.scalar[j] && reads(n, PairId::new(i)))
        })
        .count();
    /* the colour's other word is a constant pair */
    let beside_const = |i: usize| roots.iter().any(|&r| r.ix() != i && halves(r).is_some());
    let sum_const = |i: usize, y: PairId, lane: bool| {
        halves(y).is_some_and(|h| !zero(h[0]) && !zero(h[1]) && h[0] != h[1])
            && (PairId::new(i) == roots[0] && roots[0] != roots[1]
                || both_apart(Alu::Fadd, 1)
                || lane && beside_const(i))
    };
    let ma = nodes.iter().enumerate().filter(|(_, n)| mk_first(n)).all(|(i, n)| match *n {
        P::Op(_, [x, y, _]) => {
            let lane = matches!(node(x), P::Leaf(Leaf::Lane { x: a, first: false, .. }) if lone(a));
            let first = match node(x) {
                P::Leaf(Leaf::Mk { k, .. }) => !swapped(k),
                P::Leaf(Leaf::Pack { x: a, y: b }) => lone(a) != lone(b),
                _ => lane,
            };
            first && !pr.packed_apart[x.ix()] && word(i) && (pair_or_neg(y) || sum_const(i, y, lane))
        }
        P::Leaf(_) => false,
    });
    if ma && lone_trees <= 1 && nodes.iter().any(mk_first) {
        out |= prod(Form::Mk, Place::AddA);
    }

    /* MB, a lane then a constant second in a product that is a word of the
     * colour, the first factor a pair in order (deqp_fsopform_mb_cond4:
     * `MKVEC.v2i16 r2, r2^.h0, u2.w0.h0`, `FMA.v2f16 r0, r0^, r2^, 0x0.neg`)
     * or, in both words, a constant pair of four different halves
     * (random.basic_expression.fragment.70). The reciprocals' `vec2` second
     * in the product with a lane alone is `float / vecN`
     * (deqp_fsopform_mb_div_float_vec4: `MKVEC.v2i16 r2, r3^.h0, r2^.h0`,
     * `FMA.v2f16 r2, r0.h00, r2^, 0x0.neg`). A `vec2` first as well, a
     * product another operation reads and a constant pair in one word alone
     * are not drawn so (random.basic_expression.fragment.19). */
    let mk_second = |n: &P| {
        matches!(*n, P::Op(Alu::Fmul, [_, y, _])
            if pr.form(y) == Form::Mk && !matches!(node(y), P::Leaf(Leaf::Mk { first: true, .. })))
    };
    let rcp =
        |x: PairId| pr.scalar[x.ix()] && matches!(node(x), P::Op(Alu::Frcp, [l, ..]) if matches!(node(l), P::Leaf(_)));
    let uniform_pair = |x: PairId| matches!(node(x), P::Leaf(Leaf::Uniform { swz: Swz::H01, .. }));
    /* the product's one reader is a word of the colour, its product with a
     * uniform's pair */
    let scaled = |i: usize| {
        let mut readers = nodes.iter().enumerate().filter(|(_, r)| reads(r, PairId::new(i)));
        let by_uniform = |(j, r): (usize, &P)| {
            matches!(*r, P::Op(Alu::Fmul, [a, u, _]) if a == PairId::new(i) && uniform_pair(u)) && word(j)
        };
        readers.next().is_some_and(by_uniform) && readers.next().is_none()
    };
    let mb = nodes.iter().enumerate().filter(|(_, n)| mk_second(n)).all(|(i, n)| match *n {
        P::Op(_, [x, y, _]) => match node(y) {
            P::Leaf(Leaf::Mk { .. }) => {
                word(i) && (pair(x) || halves(x).is_some() && both_apart(Alu::Fmul, 0))
                    || halves(x).is_some_and(|h| h[0] == h[1] && !zero(h[0])) && scaled(i)
            }
            P::Leaf(Leaf::Pack { x: a, y: b }) => {
                word(i) && rcp(a) && rcp(b) && matches!(node(x), P::Leaf(Leaf::Splat { .. }))
            }
            P::Leaf(Leaf::Lane { x: a, first: false, .. }) => {
                word(i) && lone(a) && halves(x).is_some() && beside_const(i)
            }
            _ => false,
        },
        P::Leaf(_) => false,
    });
    if mb && nodes.iter().any(mk_second) {
        out |= prod(Form::Mk, Place::MulB);
    }

    /* NG, a lane beside a constant under the fneg that is the first factor
     * of a word's fused product, the second a constant pair of two halves,
     * the addend a constant or a pair in order: the negation is a modifier
     * of the product's source (deqp_fsopform_ns_rnd_expr64: `FMA.v2f16 r0,
     * r0^.neg, u2.w1, r2^`). A pair of two slots under fneg is not drawn so
     * (deqp_arith_op_unary_unary_minus_fs_mediump). */
    let neg_mk = |n: &P| matches!(*n, P::Op(Alu::Fneg, [x, ..]) if pr.form(x) == Form::Mk);
    let ng = nodes.iter().enumerate().filter(|(_, n)| neg_mk(n)).all(|(i, n)| {
        let fused = |(j, r): (usize, &P)| match *r {
            P::Op(Alu::Ffma, [a, b, c]) => {
                a == PairId::new(i)
                    && b != a
                    && c != a
                    && word(j)
                    && halves(b).is_some_and(|h| h[0] != h[1])
                    && (halves(c).is_some() || pair(c))
            }
            _ => false,
        };
        let mut readers = nodes.iter().enumerate().filter(|(_, r)| reads(r, PairId::new(i)));
        matches!(*n, P::Op(_, [x, ..]) if mk(x)) && readers.next().is_some_and(fused) && readers.next().is_none()
    });
    if ng && nodes.iter().any(neg_mk) {
        out |= prod(Form::Mk, Place::NegSrc);
    }

    /* SA, a lane alone first in a sum with a varying's pair read swapped or
     * its negation, both words of the colour such sums: `float + vec4`,
     * `float - vec4` (deqp_fsopform_sa_add_float_vec4: `FADD.v2f16 r2,
     * r0.h00, r2^.h10`) */
    let swapped_pair = |x: PairId| matches!(node(x), P::Leaf(Leaf::Half { swz: Swz::H10, .. }));
    let lane_sum = |i: usize| match nodes[i] {
        P::Op(Alu::Fadd, [x, y, _]) => {
            matches!(node(x), P::Leaf(Leaf::Splat { .. }))
                && (swapped_pair(y) || matches!(node(y), P::Op(Alu::Fneg, [z, ..]) if swapped_pair(z)))
                && word(i)
        }
        _ => false,
    };
    let splat_first = |n: &P| matches!(*n, P::Op(Alu::Fadd, [x, ..]) if pr.form(x) == Form::Splat);
    let sa = roots[0] != roots[1]
        && roots.iter().all(|&r| lane_sum(r.ix()))
        && (0..pr.n).filter(|&i| splat_first(&nodes[i])).all(lane_sum);
    if sa {
        out |= prod(Form::Splat, Place::AddA);
    }
    out
}

/// Whether a constant pair of the colour's graph has a negative zero half:
/// what the link's first compile of a program's fragment shader refuses
/// besides the forms (`FsGate::Linked`, mod.rs `compile_fs_for_vs`).
pub(super) fn negative_zero(pr: &Pairs) -> bool {
    pr.nodes[..pr.n]
        .iter()
        .any(|n| matches!(*n, P::Leaf(Leaf::Const(b)) if b as u16 == 0x8000 || (b >> 16) as u16 == 0x8000))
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
