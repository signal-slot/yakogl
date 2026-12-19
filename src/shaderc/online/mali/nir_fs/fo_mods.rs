// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `fneg` and `fabs` of a `vec2` the pair graph built of two lanes
//! that stand in two words (c1 F-FO-SPLAT, F-FO-NEG, F-FO-ABS: the
//! productions `Mk@NegSrc`, `Splat@AddA`, `Mk@AbsSrc` and `Abs@FmaA` of
//! `docs/notes/mali-fsopform-lowering.md` shapes NS, SA and AB), drawn as
//! Mesa draws them ([`source_mods`]). Called once by [`select`], after the
//! colour's productions are noted and before the gate reads them.
//!
//! Mesa's `nir_opt_vectorize` pairs no two lanes of different words: the
//! `fneg` or `fabs` of each lane is an operation of its own, and the pair
//! is only the `vec2` of the results.
//!
//! - `fneg`: the late rules `vec2(fneg@16(a), b)` -> `fmul(vec2(a, b),
//!   vec2(-1.0, 1.0))` and `vec2(a, fneg@16(b))` -> `fmul(vec2(a, b),
//!   vec2(1.0, -1.0))` (nir_opt_algebraic.py, "fneg_lo / fneg_hi"; the
//!   `vec2` read only as a float) take both lanes' negations out of the
//!   `vec2`: two products by constant pairs of ±1.0, the second fused into
//!   a sum that reads it (deqp_arith_op_unary_unary_minus_fs_mediump's
//!   `-v_in0.zxy`: `MKVEC.v2i16 r1, r1^.h0, r0.h0`, `FMA.v2f16 r1, r1^,
//!   u2.w0, 0x0.neg`, `FMA.v2f16 r1, r1^, u2.w1, 0x0.neg` by 0xBC003C00,
//!   then 0x3C00BC00; deqp_arith_op_binary_sub_fs_mediump's `in0 - v_in1.yzx`:
//!   `FMA.v2f16 r2, r2^, u2.w1, r0.h00`). A lane beside a constant under
//!   the `fneg` is one product (`MKVEC.v2i16 r0, r0^.h1, u3.w0.h0`, then
//!   `FMA.v2f16 r0, r0^, u2.w1, 0x0.neg`). A `vec2` that is a colour word
//!   keeps its negation (gm2_cprod_1).
//! - `fabs`: `nir_opt_vectorize` pairs the `fabs` of the two lanes of one
//!   word and leaves the third lane's alone; the `vec2`s read their halves
//!   (deqp_arith_op_common_abs_fs_mediump's `abs(v_in0.zxy)`: `FADD.v2f16
//!   r1, r1^.abs.h00, 0x0.neg`, `FADD.v2f16 r0, r0^.abs, 0x0.neg`, then
//!   `MKVEC.v2i16 r1, r1^.h0, r0.h0` and `MKVEC.v2i16 r0, r0^.h1,
//!   u2.w0.h0`).

use super::*;

/// 1.0 low, -1.0 high: `vec2(a, fneg(b))`'s factor.
const NEG_HI: u32 = 0xBC00_3C00;
/// -1.0 low, 1.0 high: `vec2(fneg(a), b)`'s factor.
const NEG_LO: u32 = 0x3C00_BC00;

/// The `vec2`s of two lanes in two words whose `fneg` or `fabs` Mesa takes
/// per lane, rewritten in `pr` as Mesa draws them (module doc), and the
/// productions those shapes draw that [`ADMITTED`] lacks: a sum's other
/// operand as the addend of the `ffma` the sum became. `f.prods` is noted
/// again from the colour's words `roots`.
pub(super) fn source_mods(f: &mut Fs<'_>, pr: &mut Pairs, roots: [u8; 2]) -> Result<u128, MaliError> {
    let mut live = [false; MAX_PAIRS];
    for r in roots {
        mark(pr, r, &mut live);
    }
    let mut old = 0;
    for r in roots {
        pr.note(r, Place::Output, &mut old);
    }
    let n = pr.n;
    let mut admitted = 0;
    let mut changed = false;
    for i in 0..n {
        if !live[i] || pr.scalar[i] || roots.contains(&(i as u8)) {
            continue;
        }
        match pr.nodes[i] {
            P::Op(Alu::Fneg, [x, ..])
                if two_words(f, pr, x)
                    && (x as usize) < i
                    && plain(pr, x)
                    && only_reader(pr, &live, x, i)
                    && float_reads(pr, &live, i) =>
            {
                /* the inner product takes the `vec2`'s own slot, so it is
                 * made before the outer one, which keeps the `fneg`'s: the
                 * nodes of one place are made in index order ([`select`]) */
                let place = (pr.place[x as usize].0, pr.place[i].1);
                pr.place[i] = place;
                let pair = pr.push(pr.nodes[x as usize], pr.place[x as usize])?;
                let hi = pr.push(P::Leaf(Leaf::Const(NEG_HI)), place)?;
                pr.nodes[x as usize] = P::Op(Alu::Fmul, [pair, hi, 0]);
                pr.place[x as usize] = place;
                admitted |= negated(pr, &live, i, x, NEG_LO)?;
                changed = true;
            }
            P::Leaf(Leaf::Lane { x, half, first }) if float_reads(pr, &live, i) && !summed(pr, &live, i) => {
                let P::Op(Alu::Fneg, [y, ..]) = pr.nodes[x as usize] else { continue };
                /* the negation of a varying's lane as loaded: an operation's
                 * negation Mesa's earlier rules take into the operation */
                let lane = matches!(pr.nodes[y as usize], P::Leaf(Leaf::Half { .. } | Leaf::Splat { .. }));
                if !pr.scalar[x as usize] || !lane {
                    continue;
                }
                let place = pr.place[i];
                let inner = pr.push(P::Leaf(Leaf::Lane { x: y, half, first }), place)?;
                admitted |= negated(pr, &live, i, inner, if first { NEG_HI } else { NEG_LO })?;
                changed = true;
            }
            P::Op(Alu::Fabs, [x, ..]) => changed |= abs_apart(f, pr, &live, i, x)?,
            _ => {}
        }
    }
    if changed {
        let mut new = 0;
        for r in roots {
            pr.note(r, Place::Output, &mut new);
        }
        f.prods = (f.prods & !old) | new;
        f.npairs = pr.n;
    }
    Ok(admitted)
}

/// Pair node `x` is two lanes of one load in two words ([`Leaf::Lanes`]),
/// one of them converted alone (`FADD.f32 r.h0`, the other lane of its
/// pair not read): the `fneg` of each is an operation of its own in Mesa,
/// their sources two conversions. Where both lanes' pairs are converted
/// (gm2_varylink_pack_v2v3's `MKVEC.v2i16 r5, r3.h1, r4.h0`, `FADD.v2f16
/// r2, r2^, r5^.neg`) or the lanes are of two loads (deqp_opform_matneg_mat3)
/// Mesa negates the `vec2` as a source modifier.
fn two_words(f: &Fs<'_>, pr: &Pairs, x: u8) -> bool {
    matches!(pr.nodes[x as usize], P::Leaf(Leaf::Lanes { k, c, e, d })
        if k == e && c / 2 != d / 2 && (!pair_read(f, k, c) || !pair_read(f, k, d)))
}

/// Pair node `x` carries none of the per-node marks the selection reads
/// by index (it is rewritten in place).
fn plain(pr: &Pairs, x: u8) -> bool {
    let x = x as usize;
    !pr.packed_apart[x]
        && !pr.half_const[x]
        && !pr.half_lane[x]
        && !pr.transc_pair[x]
        && !pr.wide32[x]
        && !pr.fp32[x]
        && pr.org[x] == 0
}

/// Node `i` is the one live node that reads node `x`.
fn only_reader(pr: &Pairs, live: &[bool; MAX_PAIRS], x: u8, i: usize) -> bool {
    (0..pr.n).filter(|&j| live[j] && refers(pr, j, x as usize)).all(|j| j == i)
}

/// Node `j` reads node `i`: an operation's source, or a leaf made of it.
fn refers(pr: &Pairs, j: usize, i: usize) -> bool {
    let i = i as u8;
    match pr.nodes[j] {
        P::Op(op, s) => s[..op.arity()].contains(&i),
        P::Leaf(Leaf::Zext(y) | Leaf::Lane { x: y, .. } | Leaf::Part { x: y, .. }) => y == i,
        P::Leaf(Leaf::Pack { x, y }) => x == i || y == i,
        P::Leaf(_) => false,
    }
}

/// Every live reader of node `i` is a two-lane sum, product or `ffma`
/// (`is_only_used_as_float`), and there is one: no leaf packs it.
fn float_reads(pr: &Pairs, live: &[bool; MAX_PAIRS], i: usize) -> bool {
    let float = |j: usize| match pr.nodes[j] {
        P::Op(op, _) => !pr.scalar[j] && matches!(op, Alu::Fadd | Alu::Fmul | Alu::Ffma),
        P::Leaf(_) => false,
    };
    let mut readers = (0..pr.n).filter(|&j| live[j] && refers(pr, j, i)).peekable();
    readers.peek().is_some() && readers.all(float)
}

/// A live sum reads node `i`: Mesa's earlier rules fold a negated lane
/// into the sum's constants (deqp_dg_global_swz8's `d - .. - vec4(c, b,
/// -6.5, a).tpqs`: `FADD.v2f16 r0, u3.w1, r0^.h11`), so the `vec2` holds no
/// `fneg@16` for the late rule.
fn summed(pr: &Pairs, live: &[bool; MAX_PAIRS], i: usize) -> bool {
    (0..pr.n).any(|j| live[j] && matches!(pr.nodes[j], P::Op(Alu::Fadd, _)) && refers(pr, j, i))
}

/// Node `i` made `fmul(inner, k)`, and a two-lane sum that is its one
/// reader the `ffma(inner, k, other)` of the late fusion
/// (nir_opt_algebraic.py's `fadd(fmul(a, b), c)`, the product used once):
/// the production of the sum's other operand as the addend.
fn negated(pr: &mut Pairs, live: &[bool; MAX_PAIRS], i: usize, inner: u8, k: u32) -> Result<u128, MaliError> {
    let place = pr.place[i];
    let kn = pr.push(P::Leaf(Leaf::Const(k)), place)?;
    pr.nodes[i] = P::Op(Alu::Fmul, [inner, kn, 0]);
    /* the one reader, a sum: the product is used once */
    let mut readers = (0..pr.n).filter(|&j| live[j] && refers(pr, j, i));
    let (Some(j), None) = (readers.next(), readers.next()) else { return Ok(0) };
    let P::Op(Alu::Fadd, [a, b, _]) = pr.nodes[j] else { return Ok(0) };
    let other = if a as usize == i { b } else { a };
    if other as usize == i {
        return Ok(0);
    }
    pr.nodes[j] = P::Op(Alu::Ffma, [inner, kn, other]);
    Ok(prod(pr.form(other), Place::FmaC))
}

/// Lane `c` of load `k` as a node of one lane: its half of its pair's
/// conversion when the pair is read, else its own conversion
/// ([`lane_tree`]'s varying arm).
fn lane(f: &Fs<'_>, pr: &mut Pairs, k: u8, c: u8, place: (u32, u8)) -> Result<u8, MaliError> {
    let p = if pair_read(f, k, c) {
        P::Leaf(Leaf::Half { k, h: c / 2, swz: if c.is_multiple_of(2) { Swz::H00 } else { Swz::H11 } })
    } else {
        P::Leaf(Leaf::Splat { k, c })
    };
    lone_node(pr, p, place)
}

/// Node `i`, the two-lane `fabs` of lanes `c` and `d` of one load in two
/// words ([`Leaf::Lanes`]), beside the one-lane `fabs` of `d`'s mate in
/// its word: the `fabs` of that word's pair, the one of lane `c` alone,
/// `i` the `vec2` of `|c|` and its half, the one-lane node its other half
/// (module doc). Whether it was rewritten.
fn abs_apart(f: &Fs<'_>, pr: &mut Pairs, live: &[bool; MAX_PAIRS], i: usize, x: u8) -> Result<bool, MaliError> {
    let P::Leaf(Leaf::Lanes { k, c, e, d }) = pr.nodes[x as usize] else { return Ok(false) };
    if k != e || c / 2 == d / 2 || pair_read(f, k, c) {
        return Ok(false);
    }
    let mate = d ^ 1;
    let swz = if mate.is_multiple_of(2) { Swz::H00 } else { Swz::H11 };
    let half = P::Leaf(Leaf::Half { k, h: d / 2, swz });
    let other = (0..pr.n).find(|&j| {
        live[j] && pr.scalar[j] && matches!(pr.nodes[j], P::Op(Alu::Fabs, [y, ..]) if pr.nodes[y as usize] == half)
    });
    let Some(j) = other else { return Ok(false) };
    let place = pr.place[i];
    let l = lane(f, pr, k, c, place)?;
    let lone = lone_node(pr, P::Op(Alu::Fabs, [l, 0, 0]), place)?;
    let pair = pr.push(P::Leaf(Leaf::Half { k, h: d / 2, swz: Swz::H01 }), place)?;
    let abs = pr.push(P::Op(Alu::Fabs, [pair, 0, 0]), place)?;
    let low = lone_node(pr, P::Leaf(Leaf::Part { x: abs, h: d % 2 }), place)?;
    pr.nodes[i] = P::Leaf(Leaf::Pack { x: lone, y: low });
    pr.nodes[j] = P::Leaf(Leaf::Part { x: abs, h: mate % 2 });
    Ok(true)
}
