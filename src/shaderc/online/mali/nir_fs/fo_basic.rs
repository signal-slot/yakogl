// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Two operand forms of `fragment_ops.interaction.basic_shader`'s colours
//! (c1 F-FO-OB and F-FO-MA; `docs/notes/mali-fsopform-lowering.md` classes
//! OB and MA, steps FO2d and FO2a), drawn as Mesa draws them
//! ([`operand_forms`]). Called once by [`select`], after
//! [`super::fo_mods::source_mods`] and before the gate reads the
//! productions.
//!
//! - **A difference of a `vec2` of a lane and a constant** (`b - vec4(..,
//!   e, -6.75)`, `d - vec4(.., b, a)`). The front end folds the constant
//!   lane's negation and keeps the lane's, so [`vectorise`] holds the
//!   second word as `vec2(e, 6.75) * vec2(-1.0, 1.0)` (the late rule of a
//!   scalar `fneg`), an operation second in the sum (`Op@AddB`). Mesa's
//!   `fneg` is of the whole `vec2` and is the sum's source modifier
//!   (deqp_posvary_flat_sep_kau_bs26: `MKVEC.v2i16 r1, r1^.h0, u2.w0.h0` of
//!   `(e, -6.75)`, then `FADD.v2f16 r1, r2^, r1^.neg`;
//!   deqp_c1_fobasic_bs6: `FADD.v2f16 r0, u2.w1, r0^.neg`, the constant
//!   pair first). The product becomes that negation, the constant's sign
//!   put back, as [`varying_coord_diff`] does for a coordinate.
//! - **A colour word of a lane and a constant plus a constant pair whose
//!   high half is -0.0** (`c - vec4(-2, b, -2, a)` with `a` false and
//!   `c.w` folded to 1.0 at the link: `vec2(c.z, 1.0) + vec2(2.0, -0.0)`,
//!   `Mk@AddA`). Mesa's `fadd(c.w, -0.0)` is `c.w`, so the lane's sum is
//!   an operation alone, and the word packs it with the constant
//!   (deqp_fsopform_ma_inter_95: `FADD.v2f16 r0, r0^.h00,
//!   0x40000000.h11`, `ATEST .. 0x3F800000`, then `MKVEC.v2i16 r1,
//!   r0^.h0, u2.w0.h0` of 1.0). The word becomes the one-lane sum and the
//!   constant ([`Leaf::Pack`]).
//!
//! Left alone: `basic_shader.80`'s `k * k` keeps its `Mk@MulB` refusal.
//! Its lane `k.w` is 0.5 on both sides of an if, which our link folds into
//! the fragment shader; Mesa's link runs before the if is flattened, so its
//! vertex shader stores the lane and its fragment shader loads all four
//! (`LD_VAR_BUF_IMM.f32.slot0.v4`, `V2F32_TO_V2F16 r1, r2^, r3^`). That is
//! the link's, not an operand form.

use super::*;

/// -1.0 low, 1.0 high: the late rule's factor of `vec2(fneg(a), b)`.
const NEG_LO: u32 = 0x3C00_BC00;

/// The two forms of the module doc rewritten in `pr` as Mesa draws them,
/// and the productions they draw that [`ADMITTED`] lacks. `f.prods` is
/// noted again from the colour's words `roots` when a form was found.
pub(super) fn operand_forms(f: &mut Fs<'_>, pr: &mut Pairs, roots: [u8; 2]) -> Result<u128, MaliError> {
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
    for j in 0..n {
        if live[j] && !pr.scalar[j] && negated_word(pr, &live, roots, j) {
            admitted |= prod(Form::Neg, Place::AddB) | prod(Form::Mk, Place::NegSrc);
            changed = true;
        }
    }
    for r in roots {
        changed |= lane_sum(f, pr, &live, roots, r)?;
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

/// Colour word `j` is `fadd(a, fmul(vec2(lane, k), (-1.0, 1.0)))`, `a` a
/// constant pair or a varying's converted pair, the product and its `vec2`
/// read by nothing else: the product is made `fneg(vec2(lane, -k))`. A
/// sum another sum reads is left: Mesa reassociates the constants of the
/// chain (random.scalar_conversion.fragment.10's `vec4(..) - vec4(..) -
/// vec4(..) * vec4(..)`, random.exponential.fragment.67). Whether it was.
fn negated_word(pr: &mut Pairs, live: &[bool; MAX_PAIRS], roots: [u8; 2], j: usize) -> bool {
    let P::Op(Alu::Fadd, [a, m, _]) = pr.nodes[j] else { return false };
    let P::Op(Alu::Fmul, [b, k, _]) = pr.nodes[m as usize] else { return false };
    let first = matches!(pr.nodes[a as usize], P::Leaf(Leaf::Const(_) | Leaf::Half { swz: Swz::H01, .. }));
    let mk = matches!(pr.nodes[b as usize], P::Leaf(Leaf::Mk { first: false, .. }));
    if !first
        || !roots.contains(&(j as u8))
        || !mk
        || pr.nodes[k as usize] != P::Leaf(Leaf::Const(NEG_LO))
        || pr.scalar[m as usize]
        || roots.contains(&m)
        || !plain(pr, m)
        || !plain(pr, b)
        || !only_reader(pr, live, m, j)
        || !only_reader(pr, live, b, m as usize)
    {
        return false;
    }
    if let P::Leaf(Leaf::Mk { half, .. }) = &mut pr.nodes[b as usize] {
        *half ^= 0x8000;
    }
    pr.nodes[m as usize] = P::Op(Alu::Fneg, [b, 0, 0]);
    true
}

/// Colour word `r` is `fadd(vec2(lane, k), (a, -0.0))`, the `vec2` read by
/// nothing else and `k` not a zero: the word is made the one-lane `lane +
/// a` beside `k`. Mesa's `fadd(x, -0.0)` is `x` before `nir_opt_vectorize`
/// runs, so the lane's sum has no partner. Another constant (a non-zero, or
/// +0.0) keeps the `vec2`'s sum, which is Mesa's `MKVEC.v2i16` and
/// `FADD_IMM.v2f16` (random.basic_expression.fragment.77's `vec4(c, -1.5,
/// ..) - .. * a`, combined.56's `e - d`). Whether it was.
fn lane_sum(f: &Fs<'_>, pr: &mut Pairs, live: &[bool; MAX_PAIRS], roots: [u8; 2], r: u8) -> Result<bool, MaliError> {
    /* -0.0, the high half */
    const NEG_ZERO_HI: u32 = 0x8000_0000;
    let i = r as usize;
    let P::Op(Alu::Fadd, [x, y, _]) = pr.nodes[i] else { return Ok(false) };
    let P::Leaf(Leaf::Mk { k, c, half, first: false }) = pr.nodes[x as usize] else { return Ok(false) };
    let P::Leaf(Leaf::Const(w)) = pr.nodes[y as usize] else { return Ok(false) };
    if pr.scalar[i] || roots.contains(&x) || !plain(pr, r) || !plain(pr, x) || !only_reader(pr, live, x, i) {
        return Ok(false);
    }
    /* a 0.0 beside the lane is `U16_TO_U32`, which no reference here draws */
    if w & 0xffff_0000 != NEG_ZERO_HI || half & 0x7fff == 0 {
        return Ok(false);
    }
    let place = pr.place[i];
    let l = lane(f, pr, k, c, place)?;
    let a = lone_node(pr, P::Leaf(Leaf::Const(w & 0xffff)), place)?;
    /* the sum takes the `vec2`'s own slot, below the word's: the nodes of
     * one place are made in index order ([`select`]) */
    pr.nodes[x as usize] = P::Op(Alu::Fadd, [l, a, 0]);
    pr.scalar[x as usize] = true;
    pr.place[x as usize] = place;
    /* the constant a lone node of its own: ATEST reads it as the alpha
     * (`ATEST .. 0x3F800000`), the word is made after it */
    let kn = lone_node(pr, P::Leaf(Leaf::Const(u32::from(half))), place)?;
    pr.nodes[i] = P::Leaf(Leaf::Pack { x, y: kn });
    Ok(true)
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
    let reads = |j: usize| match pr.nodes[j] {
        P::Op(op, s) => s[..op.arity()].contains(&x),
        P::Leaf(Leaf::Zext(y) | Leaf::Lane { x: y, .. } | Leaf::Part { x: y, .. }) => y == x,
        P::Leaf(Leaf::Pack { x: a, y: b }) => a == x || b == x,
        P::Leaf(_) => false,
    };
    (0..pr.n).filter(|&j| live[j] && reads(j)).all(|j| j == i)
}
