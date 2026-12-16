// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The selection's operands and operation rows, transcendental functions
//! included.

use super::*;

/// The narrowed position's lanes in a mediump shader ([`Fs::frag_coord16`]):
/// x and y at fp32 in NIR's order (`u2f32` of both halves of the preloaded
/// pixel, their `+ 0.5`, y's `ffma` with `gl_FbWposYTransform`), each
/// narrowed (`f2f16`) into its own register (prec_84.expect.json:
/// `U16_TO_F32` x2, `FADD_IMM` x2, `FMA.f32`, `FADD.f32 .h0` x2;
/// fsarith_138_deriv's words 2-5 and 13-15, each lane a derivative's
/// operand, [`Leaf::FragLane`]).
pub(super) fn frag16_lanes(p: &mut Prog<'_>, lv: &Leaves, rows: &mut u128) -> Result<[u16; 2], MaliError> {
    let defect = MaliError::Defect(Defect::IrIndex);
    let px = |c: Swz| Src::of(Idx::Reg(super::super::ra::POSITION_XY)).swz(c);
    let wpos = |c: u8| -> Result<Src, MaliError> {
        Ok(Src::of(Idx::Ubo { base: lv.ubo.word(FB_WPOS_Y_TRANSFORM).ok_or(defect)?, comp: c }))
    };
    let r32 = |op: Alu| Row { op, bits: 32, width: 1 };
    let ux = row(p, rows, r32(Alu::U2f32), &[px(Swz::H00)])?;
    let uy = row(p, rows, r32(Alu::U2f32), &[px(Swz::H11)])?;
    let half = Src::of(Idx::Const(F32_HALF));
    let x = row(p, rows, r32(Alu::Fadd), &[Src::ssa(ux), half])?;
    let y = row(p, rows, r32(Alu::Fadd), &[Src::ssa(uy), half])?;
    let y = row(p, rows, r32(Alu::Ffma), &[Src::ssa(y), wpos(0)?, wpos(1)?])?;
    let n16 = Row { op: Alu::F2f16, bits: 16, width: 1 };
    let x = row(p, rows, n16, &[Src::ssa(x)])?;
    let y = row(p, rows, n16, &[Src::ssa(y)])?;
    Ok([x, y])
}

/// The narrowed position's word ([`Leaf::Frag`]): `vec2` of the two lanes'
/// halves ([`frag16_lanes`]; prec_84.expect.json's `MKVEC.v2i16 r0, r0^.h0,
/// r1^.h0`).
pub(super) fn frag16(p: &mut Prog<'_>, lanes: [u16; 2], rows: &mut u128) -> Result<u16, MaliError> {
    let s = [Src::ssa(lanes[0]).swz(Swz::H00), Src::ssa(lanes[1]).swz(Swz::H00)];
    row(p, rows, Row { op: Alu::Vec2, bits: 16, width: 2 }, &s)
}

pub(super) fn conv_of(lv: &Leaves, k: u8, c: u8) -> Result<u16, MaliError> {
    lv.conv.get(k as usize).and_then(|x| x[c as usize & 3]).ok_or(MaliError::Defect(Defect::IrIndex))
}

/// The halves of pair `h` of load `k`'s conversion that `swz` names by the
/// pair's lanes (`H01`: the even lane, then the odd one): the other way
/// round when the conversion has its odd lane low ([`Leaves::conv_swap`];
/// deqp_fsunires_rsg_expr12's `FMA.v2f16 r0, r1^, r0^, 0x0.neg` reads `(c,
/// b)`, lanes 1 and 0, as the conversion stands).
pub(super) fn half_swz(lv: &Leaves, k: u8, h: u8, swz: Swz) -> Swz {
    let swapped = lv.conv_hi.get(k as usize).is_some_and(|m| m & 1 << ((2 * h) & 3) != 0);
    match swz {
        Swz::H01 if swapped => Swz::H10,
        Swz::H10 if swapped => Swz::H01,
        Swz::H00 if swapped => Swz::H11,
        Swz::H11 if swapped => Swz::H00,
        s => s,
    }
}

/// Converted lane `c` of load `k` as a half: the low half of its own
/// conversion, or the high half of its pair's (deqp_mixprec_rot3's
/// `MKVEC.v2i16 r2, r0.h1, ...`).
pub(super) fn conv_lane(lv: &Leaves, k: u8, c: u8) -> Result<Src, MaliError> {
    let hi = lv.conv_hi.get(k as usize).is_some_and(|m| m & 1 << (c & 3) != 0);
    Ok(Src::ssa(conv_of(lv, k, c)?).swz(if hi { Swz::H11 } else { Swz::H00 }))
}

/// `vec2` of a converted lane and a constant half (`MKVEC.v2i16`), the
/// constant the low half when `first`.
pub(super) fn mkvec(
    p: &mut Prog<'_>,
    lv: &Leaves,
    k: u8,
    c: u8,
    half: u16,
    first: bool,
    rows: &mut u128,
) -> Result<u16, MaliError> {
    let x = conv_lane(lv, k, c)?;
    let konst = Src::of(Idx::Const(half as u32)).swz(Swz::H00);
    let s = if first { [konst, x] } else { [x, konst] };
    row(p, rows, Row { op: Alu::Vec2, bits: 16, width: 2 }, &s)
}

/// `vec2` of two converted lanes (load, lane) (`MKVEC.v2i16`).
pub(super) fn mkvec_lanes(p: &mut Prog<'_>, lv: &Leaves, x: [(u8, u8); 2], rows: &mut u128) -> Result<u16, MaliError> {
    let s = [conv_lane(lv, x[0].0, x[0].1)?, conv_lane(lv, x[1].0, x[1].1)?];
    row(p, rows, Row { op: Alu::Vec2, bits: 16, width: 2 }, &s)
}

/// Node `z`'s narrowing when it is a [`Leaf::WidePair`] not made yet.
pub(super) fn wide_pair(
    p: &mut Prog<'_>,
    pr: &Pairs,
    z: PairId,
    val: &mut [Option<Src>],
    rows: &mut u128,
) -> Result<(), MaliError> {
    if let (P::Leaf(Leaf::WidePair { b0, c0, b1, c1 }), None) = (pr.nodes[z.ix()], val[z.ix()]) {
        let s = [Src::of(Idx::Ubo { base: b0, comp: c0 }), Src::of(Idx::Ubo { base: b1, comp: c1 })];
        val[z.ix()] = Some(Src::ssa(row(p, rows, Row { op: Alu::F2f16, bits: 16, width: 2 }, &s)?));
    }
    Ok(())
}

/// Words `comp` and `comp + 1` of the fp32 uniform load at `base`,
/// narrowed together ([`Leaf::Wide`]): `V2F32_TO_V2F16` of the two FAU words.
pub(super) fn wide(p: &mut Prog<'_>, base: u16, comp: u8, rows: &mut u128) -> Result<u16, MaliError> {
    let s = [Src::of(Idx::Ubo { base, comp }), Src::of(Idx::Ubo { base, comp: comp + 1 })];
    row(p, rows, Row { op: Alu::F2f16, bits: 16, width: 2 }, &s)
}

/// Words `comp` and `comp + 1` of the int uniform load at `base` as floats,
/// narrowed together ([`Leaf::IntWide`]): an `S32_TO_F32` of each, then
/// `V2F32_TO_V2F16` of the two.
pub(super) fn int_wide(p: &mut Prog<'_>, base: u16, comp: u8, rows: &mut u128) -> Result<u16, MaliError> {
    let mut c = [Src::NULL; 2];
    for (k, x) in c.iter_mut().enumerate() {
        let s = [Src::of(Idx::Ubo { base, comp: comp + k as u8 })];
        *x = Src::ssa(row(p, rows, Row { op: Alu::I2f, bits: 32, width: 1 }, &s)?);
    }
    row(p, rows, Row { op: Alu::F2f16, bits: 16, width: 2 }, &c)
}

/// Pair node `x` as a source: a conversion, a constant, a uniform word, a
/// word of the look-up, or an operation already selected.
pub(super) fn operand(pr: &Pairs, x: PairId, lv: &Leaves, val: &[Option<Src>]) -> Result<Src, MaliError> {
    Ok(match pr.nodes[x.ix()] {
        P::Leaf(Leaf::Half { k, h, swz }) => Src::ssa(conv_of(lv, k, 2 * h)?).swz(half_swz(lv, k, h, swz)),
        P::Leaf(Leaf::Splat { k, c }) => conv_lane(lv, k, c)?,
        P::Leaf(Leaf::Const(w)) => Src::of(Idx::Const(w)),
        P::Leaf(Leaf::Uniform { base, comp, swz }) => Src::of(Idx::Ubo { base, comp }).swz(swz),
        P::Leaf(Leaf::Tex(j, h)) => {
            Src::ssa(lv.tex.get(j as usize).and_then(|w| w[h as usize & 3]).ok_or(MaliError::Defect(Defect::IrIndex))?)
        }
        P::Leaf(Leaf::TexSwapped(j, h)) => {
            let w = lv.tex.get(j as usize).and_then(|w| w[h as usize & 3]);
            Src::ssa(w.ok_or(MaliError::Defect(Defect::IrIndex))?).swz(Swz::H10)
        }
        P::Leaf(Leaf::Frag) => Src::ssa(lv.frag.ok_or(MaliError::Defect(Defect::IrIndex))?),
        P::Leaf(Leaf::FragLane(c)) => {
            Src::ssa(lv.frag_lanes.get(c as usize).copied().flatten().ok_or(MaliError::Defect(Defect::IrIndex))?)
        }
        P::Leaf(Leaf::Ubo(h)) => {
            Src::ssa(lv.ubo_words.get(h as usize).copied().flatten().ok_or(MaliError::Defect(Defect::IrIndex))?)
        }
        P::Leaf(Leaf::UboLane(c)) => {
            let w = lv.ubo_words.get(c as usize / 2).copied().flatten();
            Src::ssa(w.ok_or(MaliError::Defect(Defect::IrIndex))?).swz(if c % 2 == 0 { Swz::H00 } else { Swz::H11 })
        }
        P::Leaf(Leaf::UboHalf(k)) => {
            Src::ssa(lv.ubo_half.get(k as usize).copied().flatten().ok_or(MaliError::Defect(Defect::IrIndex))?)
        }
        P::Leaf(Leaf::UboWord(k, h)) => {
            let w = lv.ubo_lanes.get(k as usize).and_then(|w| w.get(h as usize)).copied().flatten();
            Src::ssa(w.ok_or(MaliError::Defect(Defect::IrIndex))?)
        }
        P::Leaf(Leaf::TexLane(j, c)) => {
            let w = lv.tex.get(j as usize).and_then(|w| w[(c as usize / 2) & 3]);
            Src::ssa(w.ok_or(MaliError::Defect(Defect::IrIndex))?).swz(if c % 2 == 0 { Swz::H00 } else { Swz::H11 })
        }
        P::Leaf(
            Leaf::Mk { .. }
            | Leaf::MkInt { .. }
            | Leaf::Lanes { .. }
            | Leaf::Zext(_)
            | Leaf::Lane { .. }
            | Leaf::Pack { .. }
            | Leaf::Wide { .. }
            | Leaf::IntWide { .. }
            | Leaf::WideInt { .. }
            | Leaf::IntSplat { .. }
            | Leaf::WidePair { .. },
        )
        | P::Op(..) => val[x.ix()].ok_or(MaliError::Defect(Defect::IrIndex))?,
        /* an int uniform's float alone is made at the colour's store, after
         * the operations ([`select`]); an fp16 operation that reads it is a
         * form no reference draws: Mesa keeps a product with it fp32
         * (`S32_TO_F32 r0, u2.w0`, `FMA.f32 r0, r2^, r0^, 0x0.neg`, then
         * the narrowing), which [`op`] builds for a varying's lane as
         * loaded (deqp_defects_irindex_cmp19) */
        P::Leaf(Leaf::IntLane { .. }) => val[x.ix()].ok_or(MaliError::FsOperandForm)?,
        P::Leaf(Leaf::WideLane { .. }) => val[x.ix()].ok_or(MaliError::Defect(Defect::IrIndex))?.swz(Swz::H00),
        /* an fp32 operation on a uniform's word is made at the colour's
         * store for a root that is it or its lane ([`select`]'s `wide32`);
         * read anywhere else (in a packed word, by an operation) it is a
         * form no reference draws */
        P::Leaf(Leaf::Wide32 { .. } | Leaf::Exp32 { .. }) => val[x.ix()].ok_or(MaliError::FsOperandForm)?.swz(Swz::H00),
        /* read by its `exp2` alone ([`op`]) */
        P::Leaf(Leaf::Raw { .. } | Leaf::RawLane { .. } | Leaf::RawPair { .. }) => {
            return Err(MaliError::Defect(Defect::IrIndex))
        }
        P::Leaf(Leaf::Word { k, c }) => {
            Src::ssa(lv.raw.get(k as usize).and_then(|r| r[c as usize & 3]).ok_or(MaliError::Defect(Defect::IrIndex))?)
        }
        P::Leaf(Leaf::Part { x, h }) => {
            val[x.ix()].ok_or(MaliError::Defect(Defect::IrIndex))?.swz(if h == 0 { Swz::H00 } else { Swz::H11 })
        }
    })
}

/// One source of [`Leaf::Pack`]'s `MKVEC.v2i16`, as a colour word and as
/// an operation's operand alike: node `n`'s lane, a lane alone its low
/// half, a varying's lane in its pair's conversion its own half
/// (gm2_fsmisc_2's `r0^.h1`), the high one when that conversion has its odd
/// lane low ([`half_swz`]: random.comparison_ops.fragment.0's `vec4(.., e *
/// -1.25, d)` of `d`, `e` packed as x, y, converted `V2F32_TO_V2F16 r0,
/// r1^, r0^`: `d` is `r0.h1`), a uniform's or a look-up's odd lane its high
/// half, and a two-lane operation's high lane its own (deqp_varyload_basic33's
/// `MKVEC.v2i16 r1, r2^.h0, r1^.h1`: the `FMA.v2f16`'s second lane).
pub(super) fn pack_lane(pr: &Pairs, n: PairId, lv: &Leaves, val: &[Option<Src>]) -> Result<Src, MaliError> {
    let half = match pr.nodes[n.ix()] {
        P::Leaf(Leaf::Half { k, h, swz: s @ (Swz::H00 | Swz::H11) }) => half_swz(lv, k, h, s),
        P::Leaf(Leaf::Uniform { swz: Swz::H11, .. }) => Swz::H11,
        P::Leaf(Leaf::TexLane(_, c)) if c % 2 == 1 => Swz::H11,
        P::Leaf(Leaf::Part { h: 1, .. }) => Swz::H11,
        _ => Swz::H00,
    };
    Ok(operand(pr, n, lv, val)?.swz(half))
}

/// The two sources of [`Leaf::Lane`]'s `MKVEC.v2i16`: node `x`'s lane (a
/// uniform's component its own half, any other node its low half) and the
/// constant's half, the constant first when `first`.
pub(super) fn lane_srcs(
    pr: &Pairs,
    x: PairId,
    half: u16,
    first: bool,
    lv: &Leaves,
    val: &[Option<Src>],
) -> Result<[Src; 2], MaliError> {
    let v = operand(pr, x, lv, val)?;
    let v = match pr.nodes[x.ix()] {
        P::Leaf(Leaf::Uniform { .. }) => v,
        /* a half of an operation of two lanes, its own half
         * (deqp_highpfs_pt_min_vec3_float's z, the high lane of y and z's
         * `FMIN.v2f16`: `MKVEC.v2i16 r1, r1^.h1, u2.w0.h0`) */
        P::Leaf(Leaf::Part { .. }) => v,
        /* a half of a load's pair conversion, its own half
         * (deqp_fclres_link_conv_random's `MKVEC.v2i16 r1, r0.h1,
         * u2.w0.h0`) */
        P::Leaf(Leaf::Half { k, h, swz: s @ (Swz::H00 | Swz::H11) }) => v.swz(half_swz(lv, k, h, s)),
        _ => v.swz(Swz::H00),
    };
    let k = Src::of(Idx::Const(half as u32)).swz(Swz::H00);
    Ok(if first { [k, v] } else { [v, k] })
}

/// Operation `x` is the fp32 product of a load's word and an int uniform's
/// float ([`lane_tree`]'s arm of [`Leaf::Word`] by [`Leaf::IntLane`]): the
/// load it reads.
pub(super) fn int_word_product(pr: &Pairs, x: PairId) -> Option<u8> {
    let P::Op(Alu::Fmul, srcs) = pr.nodes[x.ix()] else { return None };
    match [pr.nodes[srcs[0].ix()], pr.nodes[srcs[1].ix()]] {
        [P::Leaf(Leaf::Word { k, .. }), P::Leaf(Leaf::IntLane { .. })]
        | [P::Leaf(Leaf::IntLane { .. }), P::Leaf(Leaf::Word { k, .. })] => Some(k),
        _ => None,
    }
}

/// The int uniform's conversion of [`int_word_product`] `x`, its first row.
pub(super) fn int_word_i2f(p: &mut Prog<'_>, pr: &Pairs, x: PairId, rows: &mut u128) -> Result<Src, MaliError> {
    let P::Op(_, srcs) = pr.nodes[x.ix()] else { return Err(MaliError::Defect(Defect::IrIndex)) };
    let int = srcs[..2].iter().find_map(|&n| match pr.nodes[n.ix()] {
        P::Leaf(Leaf::IntLane { base, comp }) => Some(Src::of(Idx::Ubo { base, comp })),
        _ => None,
    });
    let int = int.ok_or(MaliError::Defect(Defect::IrIndex))?;
    Ok(Src::ssa(row(p, rows, Row { op: Alu::I2f, bits: 32, width: 1 }, &[int])?))
}

/// The rest of [`int_word_product`] `x` after its conversion `i`: the
/// product of the two in its order, and the product narrowed alone
/// (deqp_defects_irindex_cmp19).
pub(super) fn int_word_finish(
    p: &mut Prog<'_>,
    pr: &Pairs,
    x: PairId,
    i: Src,
    lv: &Leaves,
    val: &mut [Option<Src>],
    rows: &mut u128,
) -> Result<(), MaliError> {
    let P::Op(_, srcs) = pr.nodes[x.ix()] else { return Err(MaliError::Defect(Defect::IrIndex)) };
    let mut s = [i; 2];
    for (d, &n) in s.iter_mut().zip(&srcs[..2]) {
        if let P::Leaf(Leaf::Word { .. }) = pr.nodes[n.ix()] {
            *d = operand(pr, n, lv, val)?;
        }
    }
    let m = Src::ssa(row(p, rows, Row { op: Alu::Fmul, bits: 32, width: 1 }, &s)?);
    val[x.ix()] = Some(Src::ssa(row(p, rows, Row { op: Alu::F2f16, bits: 16, width: 1 }, &[m])?));
    Ok(())
}

/// Operation `x` as its row, its `vec2` operands just before it.
pub(super) fn op(
    p: &mut Prog<'_>,
    pr: &Pairs,
    x: PairId,
    lv: &Leaves,
    val: &mut [Option<Src>],
    rows: &mut u128,
) -> Result<(), MaliError> {
    let P::Op(a, srcs) = pr.nodes[x.ix()] else { return Err(MaliError::Defect(Defect::IrIndex)) };
    /* a row of an early-return chain that is not fp16 lanes */
    if pr.wide32[x.ix()] {
        return wide_row(p, pr, x, lv, val, rows);
    }
    /* a 32-bit node of one lane ([`Pairs::fp32`]): the widening of an fp16
     * lane's half or of a 16-bit mask's low half, or the select of two
     * such, read whole; and such a value's narrowing */
    let narrowing = a == Alu::F2f16 && pr.fp32[srcs[0].ix()];
    if pr.fp32[x.ix()] || narrowing {
        let whole = |y: PairId| val[y.ix()].ok_or(MaliError::Defect(Defect::IrIndex));
        let (r, s, n) = match a {
            Alu::F2f32 => {
                (Row { op: a, bits: 32, width: 1 }, [pack_lane(pr, srcs[0], lv, val)?, Src::NULL, Src::NULL], 1)
            }
            Alu::I2i32 => {
                let m = operand(pr, srcs[0], lv, val)?.swz(Swz::H00);
                (Row { op: a, bits: 32, width: 1 }, [m, Src::NULL, Src::NULL], 1)
            }
            Alu::Bcsel => (Row { op: a, bits: 32, width: 1 }, [whole(srcs[0])?, whole(srcs[1])?, whole(srcs[2])?], 3),
            Alu::F2f16 => (Row { op: a, bits: 16, width: 1 }, [whole(srcs[0])?, Src::NULL, Src::NULL], 1),
            _ => return Err(MaliError::Defect(Defect::IrIndex)),
        };
        val[x.ix()] = Some(Src::ssa(row(p, rows, r, &s[..n])?));
        return Ok(());
    }
    /* the fp32 compare of two loads' words ([`Leaf::Word`]): one 32-bit
     * row, its mask read by the `b2f16` through its low half */
    if let (Alu::Fcmp(_), P::Leaf(Leaf::Word { .. }), P::Leaf(Leaf::Word { .. })) =
        (a, pr.nodes[srcs[0].ix()], pr.nodes[srcs[1].ix()])
    {
        let s = [operand(pr, srcs[0], lv, val)?, operand(pr, srcs[1], lv, val)?];
        val[x.ix()] = Some(Src::ssa(row(p, rows, Row { op: a, bits: 32, width: 1 }, &s)?));
        return Ok(());
    }
    /* the fp32 product of a load's word and an int uniform's float
     * ([`lane_tree`]'s arm of [`Leaf::Word`] by [`Leaf::IntLane`]): the
     * conversion, the product of the two in its order, and the product
     * narrowed alone (deqp_defects_irindex_cmp19) */
    if int_word_product(pr, x).is_some() {
        let i = int_word_i2f(p, pr, x, rows)?;
        return int_word_finish(p, pr, x, i, lv, val, rows);
    }
    /* `exp2` of a load's two fp32 words ([`Leaf::Raw`]): each lane's
     * expansion, then one narrowing of the two (gm2_fsmisc_5) */
    if let P::Leaf(Leaf::Raw { k, h }) = pr.nodes[srcs[0].ix()] {
        let word = |c: u8| lv.raw.get(k as usize).and_then(|r| r[c as usize & 3]);
        let mut e = [Src::NULL; 2];
        for (d, c) in e.iter_mut().zip([2 * h, 2 * h + 1]) {
            let w = word(c).ok_or(MaliError::Defect(Defect::IrIndex))?;
            *d = Src::ssa(exp2_rows(p, Src::ssa(w), Src::of(Idx::Const(F32_ONE)))?);
        }
        val[x.ix()] = Some(Src::ssa(row(p, rows, Row { op: Alu::F2f16, bits: 16, width: 2 }, &e)?));
        return Ok(());
    }
    /* `sin`, `cos`, `log2` of two fp16 uniforms' halves
     * ([`Pairs::transc_pair`]): both widened first, each lane's expansion,
     * then one narrowing of the two (fsarith_77_vtransc words 0-20) */
    if pr.transc_pair[x.ix()] {
        let s = [operand(pr, srcs[0], lv, val)?, operand(pr, srcs[1], lv, val)?];
        let w = [
            Src::ssa(row(p, rows, Row { op: Alu::F2f32, bits: 32, width: 1 }, &s[..1])?),
            Src::ssa(row(p, rows, Row { op: Alu::F2f32, bits: 32, width: 1 }, &s[1..])?),
        ];
        let e = [transc32(p, a, w[0], Src::NULL, true)?, transc32(p, a, w[1], Src::NULL, true)?];
        val[x.ix()] = Some(Src::ssa(row(p, rows, Row { op: Alu::F2f16, bits: 16, width: 2 }, &e)?));
        return Ok(());
    }
    /* `sin`, `cos`, `log2` of two of a load's fp32 words
     * ([`Leaf::RawPair`]): each lane's expansion, then one narrowing of the
     * two */
    if let P::Leaf(Leaf::RawPair { k, c, d }) = pr.nodes[srcs[0].ix()] {
        let mut e = [Src::NULL; 2];
        for (o, c) in e.iter_mut().zip([c, d]) {
            let w = lv.raw.get(k as usize).and_then(|r| r[c as usize & 3]).ok_or(MaliError::Defect(Defect::IrIndex))?;
            *o = transc32_rows(p, a, Src::ssa(w), Src::NULL)?;
        }
        val[x.ix()] = Some(Src::ssa(row(p, rows, Row { op: Alu::F2f16, bits: 16, width: 2 }, &e)?));
        return Ok(());
    }
    /* `sin`, `cos`, `log2` of a load's fp32 word ([`Leaf::RawLane`]): the
     * expansion with no widening, narrowed alone */
    if let P::Leaf(Leaf::RawLane { k, c }) = pr.nodes[srcs[0].ix()] {
        let word = |k: u8, c: u8| {
            lv.raw.get(k as usize).and_then(|r| r[c as usize & 3]).ok_or(MaliError::Defect(Defect::IrIndex))
        };
        /* `pow`'s exponent, the other load's word */
        let y = match (a, pr.nodes[srcs[1].ix()]) {
            (Alu::Fpow, P::Leaf(Leaf::RawLane { k, c })) => Src::ssa(word(k, c)?),
            (Alu::Fpow, _) => return Err(MaliError::Defect(Defect::IrIndex)),
            _ => Src::NULL,
        };
        val[x.ix()] = Some(Src::ssa(transc_rows(p, rows, a, Src::ssa(word(k, c)?), y, false)?));
        return Ok(());
    }
    /* `fadd(vec2(z, c), vec2(z, 0.0))` of one lane `z` ([`vectorise`]'s `x
     * + x` beside `c + 0.0`): NIR made the second `vec2` first
     * (deqp_constop_matrix_preinc_mediump_mat3_fs: `U16_TO_U32 r2, r1.h0`,
     * then `MKVEC.v2i16 r1, r1^.h0, u2.w0.h0`) */
    if let (Alu::Fadd, P::Leaf(Leaf::Lane { x: u, .. }), P::Leaf(Leaf::Zext(w))) =
        (a, pr.nodes[srcs[0].ix()], pr.nodes[srcs[1].ix()])
    {
        if u == w && val[srcs[1].ix()].is_none() {
            let s = [operand(pr, w, lv, val)?];
            val[srcs[1].ix()] = Some(Src::ssa(row(p, rows, Row { op: Alu::U2u32, bits: 32, width: 1 }, &s)?));
        }
    }
    /* a product of two `vec2`s, each a lane or a uniform's half beside a
     * constant: Mesa's pre-RA scheduler (bi_pressure_schedule.c, bottom
     * up: of the heads of equal pressure the first, the first factor's
     * `MKVEC`, is taken first and so stands last) makes the second
     * factor's `vec2` first (deqp_fsunif7_mul_mk_bexpr80: `MKVEC.v2i16 r1,
     * r0.h0, u2.w1.h0` of `vec2(b, -0.0)`, `MKVEC.v2i16 r2, r0.h0,
     * u3.w0.h0` of `vec2(b, -1.25)`, then `FMA.v2f16 r1, r2^, r1^`;
     * deqp_fsunif7_mul_lane_sconv76's `vec2(d, 0.5) * vec2(d, 1.0)`). The
     * pressure ties only when both read a register or neither does: one
     * of a uniform's half alone beside one of a varying's lane is taken
     * first and stands last, the factors' order (the same reference's
     * `vec2(0.75, a) * vec2(i, -0.25)`). Not modelled: deqp_fsunif6_rsg_basic_expr14's
     * `vec2(i, -0.125) * vec2(-1.75, i)`, both reading one register, keeps
     * the factors' order in Mesa (`MKVEC.v2i16 r1, r0.h0, u2.w1.h0`, then
     * `MKVEC.v2i16 r2, u3.w0.h0, r0.h0`); select refuses it */
    let reg = |y: PairId| match pr.nodes[y.ix()] {
        P::Leaf(Leaf::Mk { .. }) => Some(true),
        P::Leaf(Leaf::Lane { x: z, .. }) => Some(!matches!(pr.nodes[z.ix()], P::Leaf(Leaf::Uniform { .. }))),
        _ => None,
    };
    let mk_leaf = |y: PairId| reg(y).is_some() && val[y.ix()].is_none();
    let second_first = a == Alu::Fmul
        && !pr.scalar[x.ix()]
        && srcs[0] != srcs[1]
        && mk_leaf(srcs[0])
        && mk_leaf(srcs[1])
        && reg(srcs[0]) == reg(srcs[1]);
    if second_first {
        let y = srcs[1];
        let v = match pr.nodes[y.ix()] {
            P::Leaf(Leaf::Mk { k: v, c, half, first }) => mkvec(p, lv, v, c, half, first, rows)?,
            P::Leaf(Leaf::Lane { x: z, half, first }) => {
                let s = lane_srcs(pr, z, half, first, lv, val)?;
                row(p, rows, Row { op: Alu::Vec2, bits: 16, width: 2 }, &s)?
            }
            _ => return Err(MaliError::Defect(Defect::IrIndex)),
        };
        val[y.ix()] = Some(Src::ssa(v));
    }
    let mut s = [Src::NULL; 3];
    for (k, y) in srcs.iter().enumerate().take(a.arity()) {
        match pr.nodes[(*y).ix()] {
            P::Leaf(Leaf::Mk { .. }) if second_first && k == 1 => {}
            P::Leaf(Leaf::Mk { k: v, c, half, first }) => {
                val[(*y).ix()] = Some(Src::ssa(mkvec(p, lv, v, c, half, first, rows)?))
            }
            P::Leaf(Leaf::Lanes { k: v, c, e, d }) => {
                val[(*y).ix()] = Some(Src::ssa(mkvec_lanes(p, lv, [(v, c), (e, d)], rows)?))
            }
            P::Leaf(Leaf::Wide { base, comp }) if val[(*y).ix()].is_none() => {
                val[(*y).ix()] = Some(Src::ssa(wide(p, base, comp, rows)?))
            }
            /* an int uniform pair read by an operation (an `fneg` of
             * `vec4(j, i, ..)`), made as the colour's root makes it
             * (deqp_irindex2_op_val) */
            P::Leaf(Leaf::IntWide { base, comp }) if val[(*y).ix()].is_none() => {
                val[(*y).ix()] = Some(Src::ssa(int_wide(p, base, comp, rows)?))
            }
            P::Leaf(Leaf::WideLane { base, comp }) if val[(*y).ix()].is_none() => {
                let s = [Src::of(Idx::Ubo { base, comp })];
                val[(*y).ix()] = Some(Src::ssa(row(p, rows, Row { op: Alu::F2f16, bits: 16, width: 1 }, &s)?))
            }
            P::Leaf(Leaf::Part { x: z, .. }) => {
                wide_pair(p, pr, z, val, rows)?;
                /* a half of two lanes alone ([`builtin_pair::mod_tree`]'s
                 * products), their `vec2` made where it is first read
                 * (deqp_fclres_mod_vec3_mp: `MKVEC.v2i16 r3, r6^.h0,
                 * r3^.h0`, then `FADD.v2f16 r1, r1^.h00, r3.neg.h00`) */
                if let (P::Leaf(Leaf::Pack { x: u, y: w }), None) = (pr.nodes[z.ix()], val[z.ix()]) {
                    let s = [pack_lane(pr, u, lv, val)?, pack_lane(pr, w, lv, val)?];
                    val[z.ix()] = Some(Src::ssa(row(p, rows, Row { op: Alu::Vec2, bits: 16, width: 2 }, &s)?));
                }
            }
            /* a lane alone and a constant half as an operand, made where
             * it is read as an output word is ([`vectorise`]'s computed
             * lane beside a constant; deqp_constop_op_abs: `U16_TO_U32 r0,
             * r0^.h0`, then the `FMA.v2f16` reading it) */
            P::Leaf(Leaf::Zext(z)) if val[(*y).ix()].is_none() => {
                let s = [operand(pr, z, lv, val)?];
                val[(*y).ix()] = Some(Src::ssa(row(p, rows, Row { op: Alu::U2u32, bits: 32, width: 1 }, &s)?));
            }
            P::Leaf(Leaf::Lane { x: z, half, first }) if val[(*y).ix()].is_none() => {
                let s = lane_srcs(pr, z, half, first, lv, val)?;
                val[(*y).ix()] = Some(Src::ssa(row(p, rows, Row { op: Alu::Vec2, bits: 16, width: 2 }, &s)?));
            }
            /* two lanes alone as an operand ([`split_sum`]), their `vec2`
             * made where it is read (deqp_constop_op_add_assign_effect:
             * `MKVEC.v2i16 r1, r1^.h0, r3^.h0`, then `FMA.v2f16 r1, r1^,
             * ..`) */
            P::Leaf(Leaf::Pack { x: u, y: w }) if val[(*y).ix()].is_none() => {
                for n in [u, w] {
                    match pr.nodes[n.ix()] {
                        P::Leaf(Leaf::Part { x: z, .. }) => wide_pair(p, pr, z, val, rows)?,
                        P::Leaf(Leaf::WideLane { base, comp }) if val[n.ix()].is_none() => {
                            let s = [Src::of(Idx::Ubo { base, comp })];
                            val[n.ix()] = Some(Src::ssa(row(p, rows, Row { op: Alu::F2f16, bits: 16, width: 1 }, &s)?));
                        }
                        _ => {}
                    }
                }
                let s = [pack_lane(pr, u, lv, val)?, pack_lane(pr, w, lv, val)?];
                val[(*y).ix()] = Some(Src::ssa(row(p, rows, Row { op: Alu::Vec2, bits: 16, width: 2 }, &s)?));
            }
            _ => {}
        }
        s[k] = operand(pr, *y, lv, val)?;
        /* a one-lane operation reads a constant's low half ([`coord_lane`])
         * and a one-lane operation's (texmore_2's `%9^.h00`) */
        let lone = match pr.nodes[(*y).ix()] {
            P::Leaf(Leaf::Const(_)) => true,
            /* the narrowed position's lane in its own register
             * (fsarith_138_deriv's `FMA.v2f16 r1, r1^.h00, r2.h00, 0x0.neg`) */
            P::Leaf(Leaf::FragLane(_)) => true,
            P::Op(..) => pr.scalar[(*y).ix()],
            _ => false,
        };
        /* a one-lane operation read by a two-lane one is its low half in
         * both (fsvec_normalize_mediump's `FMA.v2f16 r0, r0^, r2.h00,
         * 0x0.neg` of the `frsq`, [`vectorise`]) */
        let splat = !pr.scalar[x.ix()] && matches!(pr.nodes[(*y).ix()], P::Op(..)) && pr.scalar[(*y).ix()];
        /* a select's mask is its compare's low half in both lanes (`r0.h00`)
         * when the compare is of one lane; a compare of two is read whole
         * (gm2_fsmisc_8) */
        let one_mask = a == Alu::Bcsel && k == 0 && (pr.scalar[x.ix()] || pr.scalar[(*y).ix()]);
        if (pr.scalar[x.ix()] && lone) || splat || one_mask {
            s[k] = s[k].swz(Swz::H00);
        }
        /* a two-lane select's constant side of equal halves is the 16-bit
         * immediate in both (`bi_imm_u16`), so `va_lower_isel` leaves the
         * `MUX` (gm2_fsmisc_8's `MUX.v2i16 r0, 0x0, r2^, r0^`) */
        if let (Alu::Bcsel, 1 | 2, P::Leaf(Leaf::Const(c))) = (a, k, pr.nodes[(*y).ix()]) {
            if !pr.scalar[x.ix()] && c >> 16 == c & 0xffff {
                s[k] = s[k].swz(Swz::H00);
            }
        }
    }
    if is_transc(a) {
        /* `pow`'s exponent: the fp32 constant itself, no half */
        let k = match (a, pr.nodes[srcs[1].ix()]) {
            (Alu::Fpow, P::Leaf(Leaf::Const(b))) => Src::of(Idx::Const(b)),
            (Alu::Fpow, _) => return Err(MaliError::Defect(Defect::IrIndex)),
            _ => Src::NULL,
        };
        val[x.ix()] = Some(Src::ssa(transc_rows(p, rows, a, s[0], k, true)?));
        return Ok(());
    }
    /* a derivative reads its operand as one register word (`CLPER.i32`
     * takes no half swizzle): a half of a converted pair is widened first,
     * `MKVEC.v2i16 a.h0, #0` as `U16_TO_U32` (fsarith_138_deriv's
     * `U16_TO_U32 r0, r0^.h0` for `v.x`); a lane in its own register (the
     * scaled product, the narrowed position's lane) is read whole */
    if is_deriv(a) {
        if let P::Leaf(Leaf::Half { .. }) = pr.nodes[srcs[0].ix()] {
            s[0] = Src::ssa(row(p, rows, Row { op: Alu::U2u32, bits: 32, width: 1 }, &s[..1])?);
        }
        s[0] = s[0].swz(Swz::H01);
    }
    /* a one-lane `max(x, 0.0)` or saturate left apart from its producer
     * (`x` read again elsewhere) reads `x` whole: `bi_lower_swizzle` moves
     * an `FCLAMP.v2f16`'s swizzle into a `SWZ.v2i16` after it
     * (bi_lower_swizzle.c:112-122), which copy propagation folds into its
     * readers, each reading the low half (cel fs fea0's `max(dot(N, L),
     * 0.0)` beside `dot(N, L) > 0.0`, gm2_fsarith_5: `FADD.v2f16.clamp_0_inf
     * r4, r0, 0x0.neg`, then `FMA.v2f16 r3, r3^.h00, r4.h00, 0x0.neg`) */
    if matches!(a, Alu::Fclamp(clamp::ZERO_ONE | clamp::ZERO_INF)) && pr.scalar[x.ix()] && s[0].swz == Swz::H00 {
        s[0] = s[0].swz(Swz::H01);
    }
    /* a `b2f` of one lane on the high half of a compare of two
     * ([`builtin_pair::lane`]) reads that half in both lanes, which the
     * one-lane row would make the low one: the two-lane row's `MUX` keeps
     * the source's swizzle (deqp_c1_fbuiltinpair_sign_mediump_vec3:
     * `MUX.v2i16 r2, 0x0, 0x3C000000.h11, r2^.h11`) */
    let high_mask = a == Alu::B2f && matches!(pr.nodes[srcs[0].ix()], P::Leaf(Leaf::Part { h: 1, .. }));
    let width = if pr.scalar[x.ix()] && !high_mask { 1 } else { 2 };
    val[x.ix()] = Some(Src::ssa(row(p, rows, Row { op: a, bits: 16, width }, &s)?));
    Ok(())
}

/// [`super::super::emit::fexp2`] of the fp32 value `x`, scaled by `log2_base`.
pub(super) fn exp2_rows(p: &mut Prog<'_>, x: Src, log2_base: Src) -> Result<u16, MaliError> {
    super::super::emit::fexp2(p, x, log2_base)
}

/// `bi_lower_fsincos_32`'s constants (bifrost_compile.c:2547-2549): the f32
/// roundings of `2.0f / 3.14159f`, `-3.14159f / 2.0` and the bias that puts
/// the argument's sixty-fourths of a quarter turn in the low bits.
pub(super) const TWO_OVER_PI: u32 = 0x3f22_f98c;
pub(super) const MPI_OVER_TWO: u32 = 0xbfc9_0fd0;
pub(super) const SINCOS_BIAS: u32 = 0x4940_0000;

/// `sin`, `cos` or `log2` of the 16-bit lane `x`, as `bi_lower_bit_size`
/// and `bi_emit_alu` make it: `F16_TO_F32`, the 32-bit expansion, then the
/// narrowing to the low half (`FADD.f32 r.h0, r, -0.0`). The expansions are
/// `bi_lower_fsincos_32` (bifrost_compile.c:2552) and `bi_flog2_32` (:2499),
/// in their call order (fsarith_77_transc.expect.json words 0-28;
/// docs/notes/mali-transcendentals.md).
/// With `widen` false `x` is an fp32 value already (a varying's loaded
/// word, [`Leaf::RawLane`]) and the `F16_TO_F32` is not made.
pub(super) fn transc_rows(
    p: &mut Prog<'_>,
    rows: &mut u128,
    a: Alu,
    x: Src,
    k: Src,
    widen: bool,
) -> Result<u16, MaliError> {
    let x = if widen { Src::ssa(row(p, rows, Row { op: Alu::F2f32, bits: 32, width: 1 }, &[x])?) } else { x };
    let r = transc32(p, a, x, k, widen)?;
    row(p, rows, Row { op: Alu::F2f16, bits: 16, width: 1 }, &[r])
}

/// [`transc_rows`] of a load's fp32 word without its narrowing: the fp32
/// result (one lane of [`Leaf::RawPair`]'s two, narrowed together).
pub(super) fn transc32_rows(p: &mut Prog<'_>, a: Alu, x: Src, k: Src) -> Result<Src, MaliError> {
    transc32(p, a, x, k, false)
}

/// The fp32 expansion of [`transc_rows`] on the fp32 value `x` (`widened`:
/// `x` is a widened fp16 value, whose expansions share nothing).
pub(super) fn transc32(p: &mut Prog<'_>, a: Alu, x: Src, k: Src, widen: bool) -> Result<Src, MaliError> {
    let c = |bits: u32| Src::of(Idx::Const(bits));
    let neg = |s: Src| Src { neg: !s.neg, ..s };
    let neg_zero = neg(c(0));
    /* `sin` and `cos` of one fp32 word (`tan`'s quotient) share the
     * reduction and both table reads (`nir_opt_cse` of the lowered
     * expansions; deqp_arith_op_angle_tan_fs_mediump: one `FSIN_TABLE.u6`
     * and one `FCOS_TABLE.u6`, then each result's three instructions) */
    let mut ins = |op: Op, s: &[Src]| -> Result<Src, MaliError> {
        let made = p.as_slice().iter().find(|i| {
            !widen
                && i.op == op
                && i.block == p.cur
                && i.nd == 1
                && i.clamp == 0
                && i.ns as usize == s.len()
                && i.src[..s.len()] == *s
        });
        match made.map(|i| i.dest[0].idx) {
            Some(Idx::Ssa(v, 0)) => Ok(Src::ssa(v)),
            _ => Ok(Src::ssa(alu(p, op, s)?)),
        }
    };
    let r = match a {
        Alu::Fsin | Alu::Fcos => {
            let cos = a == Alu::Fcos;
            let x_u6 = ins(Op::FmaF32, &[x, c(TWO_OVER_PI), c(SINCOS_BIAS)])?;
            /* `FADD_IMM` once fused (opt.rs `fuse_add_imm`) */
            let t = ins(Op::FaddF32, &[x_u6, neg(c(SINCOS_BIAS))])?;
            let e = ins(Op::FmaF32, &[t, c(MPI_OVER_TWO), x])?;
            let sinx = ins(Op::FsinTableU6, &[x_u6])?;
            let cosx = ins(Op::FcosTableU6, &[x_u6])?;
            /* e * e * 2^-1, the scale an integer source */
            let e2h = ins(Op::FmaRscaleF32, &[e, e, neg_zero, c(0xffff_ffff)])?;
            let quad = ins(Op::FmaF32, &[neg(e2h), if cos { cosx } else { sinx }, neg_zero])?;
            let t = p.temp()?;
            let mut i = Ins::new(Op::FmaF32, &[Dest::ssa(t)], &[e, if cos { neg(sinx) } else { cosx }, quad]);
            i.clamp = clamp::M1_1;
            p.push(i)?;
            Src::ssa(alu(p, Op::FaddF32, &[Src::ssa(t), if cos { cosx } else { sinx }])?)
        }
        Alu::Fexp2 => Src::ssa(exp2_rows(p, x, c(F32_ONE))?),
        _ => {
            let l = Src::ssa(super::super::emit::flog2(p, x)?);
            /* `bi_fpow_32` (bifrost_compile.c:2523-2535): the exponent
             * scaled by the log */
            if a == Alu::Fpow {
                Src::ssa(exp2_rows(p, k, l)?)
            } else {
                l
            }
        }
    };
    Ok(r)
}
