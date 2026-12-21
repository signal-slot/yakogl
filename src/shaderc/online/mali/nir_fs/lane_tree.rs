// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A lane's tree as two-lane nodes ([`lane_tree`]) and the compares and
//! selects in it.

use super::*;

/// Lane `v` ([`sum_of_reads`]) as nodes of one lane: each fadd its own
/// node (its sources in order), each read its half.
pub(super) fn scalar(f: &Fs<'_>, pr: &mut Pairs, v: Val, pair: u8) -> Result<PairId, MaliError> {
    let place = (f.key(v), pair);
    let p = match (f.alu_of(v), f.ubo_read(v)) {
        (Some((Alu::Fadd, s)), _) => {
            let x = scalar(f, pr, s[0], pair)?;
            let y = scalar(f, pr, s[1], pair)?;
            P::Op(Alu::Fadd, [x, y, PairId::NONE])
        }
        (None, Some(k)) => P::Leaf(Leaf::UboHalf(k)),
        (None, None) => match f.ubo_word(v, None) {
            Some((k, h)) => P::Leaf(Leaf::UboWord(k, h)),
            None => return Err(MaliError::ColourForm),
        },
        _ => return Err(MaliError::ColourForm),
    };
    let x = pr.push(p, place)?;
    pr.scalar[x.ix()] = true;
    Ok(x)
}

/// An operand of a mediump discard's compare as a leaf of one lane and the
/// half it is read through (`bi_alu_src_index` of a one-lane 16-bit op
/// replicates the lane): a component of an fp16 uniform (`u2.w0.h11`,
/// alu_branchlane), a constant's half, or a varying's lane converted alone
/// (`FADD.f32 r0.h0, r1^, 0x0.neg`, then `DISCARD.f32.lt 0x38000000.h1,
/// r0^.h0`; discard_81_branchquad, whose varying the link keeps whole,
/// [`layout`]), or a texel of the look-up's fp16 result, its half of the
/// word (ideas df64's `c.w < 0.5`, gm2_ideas_1: `DISCARD.f32.lt r1.h1,
/// 0x38000000.h1`). Any other operand has no reference
/// ([`MaliError::DiscardForm`]).
pub(super) fn cmp_leaf(f: &Fs<'_>, pr: &mut Pairs, v: Val, ubo: &UboLayout) -> Result<(PairId, Swz), MaliError> {
    let (leaf, swz) = match (f.alu_of(v), f.input_lane(v), f.uniform_dword(v), v) {
        (_, _, _, Val::Const(c)) => (Leaf::Const(u32::from(f16_rtne(c).ok_or(MaliError::Fp16Inexact)?)), Swz::H00),
        (None, None, None, _) if f.texel(v).is_some() => {
            let (j, c) = f.texel(v).ok_or(MaliError::Defect(Defect::IrIndex))?;
            (Leaf::TexLane(j as u8, c), if c % 2 == 0 { Swz::H00 } else { Swz::H11 })
        }
        (None, Some((loc, c)), _, _) if (loc as usize) < MAX_VARYINGS => {
            let (k, c) = index(f, loc, c)?;
            (Leaf::Splat { k, c }, Swz::H00)
        }
        (None, None, Some(d), _) => {
            let (w, half, base) = ubo.half(d).ok_or(MaliError::FsUniform)?;
            (Leaf::Uniform { base, comp: (w - base) as u8, swz: Swz::H01 }, if half == 0 { Swz::H00 } else { Swz::H11 })
        }
        _ => return Err(MaliError::DiscardForm),
    };
    let x = pr.push(P::Leaf(leaf), (f.key(v), 0))?;
    pr.scalar[x.ix()] = true;
    Ok((x, swz))
}

/// `v` is a 16-bit select of one lane on its own fp16 compare whose sides
/// are both constants: a flattened `if`'s select of the colour
/// ([`vectorise`]'s arm of a constant and such a select).
pub(super) fn const_select(f: &Fs<'_>, v: Val) -> bool {
    let Val::Lane(n, _) = v else { return false };
    let nd = f.nir.nodes[n as usize];
    match f.alu_of(v) {
        Some((Alu::Bcsel, [m, Val::Const(_), Val::Const(_)])) => nd.bits == 16 && f.mask16(m) && plain_cmp(f, m),
        _ => false,
    }
}

/// `v` is a 16-bit select of one lane on a computed fp16 compare whose
/// else side is a lane of a chain of a local's selects ([`vsel_select`])
/// and whose then side is arithmetic: the lane of a blend under a later
/// `if`, of one lane (gm2_fcsel_5's z: `FMA.v2f16 r2, u3.w0, r3.h00,
/// u3.w1`, then `MUX.v2i16 r2, r3^.h00, r2^.h00, r0.h00`). A chain of one
/// select of constants folds the blend into its sides instead
/// ([`sides_folded`]).
pub(super) fn vsel_operand(f: &Fs<'_>, v: Val) -> bool {
    let Val::Lane(n, _) = v else { return false };
    let nd = f.nir.nodes[n as usize];
    match f.alu_of(v) {
        Some((Alu::Bcsel, [m, t, e])) => {
            nd.bits == 16
                && f.mask16(m)
                && plain_cmp(f, m)
                && f.is_vsel(e)
                && vsel_select(f, e)
                && !const_select(f, e)
                && f.alu_of(t).is_some()
        }
        _ => false,
    }
}

/// `v` is a 16-bit select of one lane on its own fp16 compare whose sides
/// are each a constant or a lane of a local vector's select
/// ([`Fs::vsel`]): a chain of `if`s that set a local to constants
/// (gm2_fcsel_4: `MUX.v2i16 r2, r2^, 0x0, r1.h00` of the second `if`).
pub(super) fn vsel_select(f: &Fs<'_>, v: Val) -> bool {
    let Val::Lane(n, _) = v else { return false };
    let nd = f.nir.nodes[n as usize];
    match f.alu_of(v) {
        Some((Alu::Bcsel, [m, t, e])) => {
            nd.bits == 16
                && f.mask16(m)
                && plain_cmp(f, m)
                && [t, e].iter().all(|&x| matches!(x, Val::Const(_)) || f.is_vsel(x))
        }
        _ => false,
    }
}

/// `m` is an fp16 compare whose operands are arithmetic on varying lanes
/// and constants, any tree [`lane_tree`] builds (it refuses the rest), or
/// the `&&` of two such compares ([`and_cmps`]): the conditions of the
/// `if`s whose selects the arms of `vectorise` take. The compares
/// gm2_fcsel_1..5 draw are sums and products of varying lanes; cel fs
/// fea0's (gm2_fsarith_5, gm2_celop_4, gm2_nonfin_5) read its lit
/// arithmetic (`normalize`, `max`, `pow`, `length`), each operand one
/// lane, as [`mask_node`] builds it. The one word that looked like a
/// pairing of those trees across the `if`s, `FADD.v2f16.clamp_0_inf r4,
/// r0, 0x0.neg` of `max(dot(N, L), 0.0)`, is `bi_lower_swizzle`'s FCLAMP
/// (`operands.rs` `op`); docs/notes/mali-fs-operand.md. A compare that
/// reads anything else (a uniform's lane: gm2_ideaslane_5..7's `p.w == 0.0
/// && q.w == 0.0`, which the early-return walk takes) is not plain.
pub(super) fn plain_cmp(f: &Fs<'_>, m: Val) -> bool {
    /* `seen`: the operations found plain already, a bit per node (a tree
     * that shares its operands is walked once; no heap in the product) */
    type Seen = [u64; MAX_NODES / 64];
    fn plain(f: &Fs<'_>, v: Val, seen: &mut Seen) -> bool {
        match (v, f.alu_of(v)) {
            (Val::Const(_), _) => true,
            (Val::Lane(n, _), Some((op, s))) => {
                let (w, bit) = (n as usize / 64, 1u64 << (n % 64));
                if seen.get(w).is_some_and(|x| x & bit != 0) {
                    return true;
                }
                let ok = s[..op.arity()].iter().all(|&x| plain(f, x, seen));
                if let (true, Some(x)) = (ok, seen.get_mut(w)) {
                    *x |= bit;
                }
                ok
            }
            (_, Some(_)) => false,
            (_, None) => f.input_lane(v).is_some(),
        }
    }
    let one = |m: Val| {
        let mut seen: Seen = [0; MAX_NODES / 64];
        matches!(f.alu_of(m), Some((Alu::Fcmp(_), [a, b, _])) if plain(f, a, &mut seen) && plain(f, b, &mut seen))
    };
    one(m) || and_cmps(f, m).is_some_and(|(a, b)| one(a) && one(b))
}

/// `m` is the 16-bit `&&` of two fp16 compares' masks, the condition `a &&
/// b` of a flattened `if` (cel fs fea0's specular step): Some((`a`, `b`)),
/// in the front end's order. Mesa keeps each compare and ands the masks,
/// the first read through its low half (gm2_celop_1: `FCMP_OR.v2f16.lt.m1
/// r1, 0x0, r1^.h00, 0x0`, `FCMP_OR.v2f16.lt.m1 r0, 0x34000000.h11, r0^.h00,
/// 0x0`, then `LSHIFT_AND.v2i16 r0, r1^.h00, 0x0.b00, r0^`). An `iand` of
/// another boolean, an `ior`, an `inot` or a nest of `&&`s has no
/// reference here.
pub(super) fn and_cmps(f: &Fs<'_>, m: Val) -> Option<(Val, Val)> {
    let Some((Alu::Iand, [a, b, _])) = f.alu_of(m) else { return None };
    let cmp = |v: Val| f.mask16(v) && matches!(f.alu_of(v), Some((Alu::Fcmp(_), _)));
    (f.mask16(m) && cmp(a) && cmp(b)).then_some((a, b))
}

/// Lane `t`, fp16 arithmetic of constants and of `e`, a select of two
/// constants ([`const_select`]), folded for each side of `e`: Some((`t`
/// with `e`'s then side, with its else side)) as fp16 halves, each
/// operation rounded to fp16 as `nir_opt_constant_folding` folds a 16-bit
/// one. None for another operation or operand.
pub(super) fn sides_folded(f: &Fs<'_>, t: Val, e: Val) -> Option<(u16, u16)> {
    let Some((Alu::Bcsel, [_, Val::Const(et), Val::Const(ee)])) = f.alu_of(e) else { return None };
    let (et, ee) = (f16_rtne(et)?, f16_rtne(ee)?);
    fn eval(f: &Fs<'_>, v: Val, e: Val, side: u16, depth: u8) -> Option<u16> {
        if v == e {
            return Some(side);
        }
        let h = |x: f32| f16_rtne(x.to_bits());
        let val = |x: u16| f32::from_bits(super::super::select::f16_bits(x));
        match (v, f.alu_of(v)) {
            (Val::Const(k), _) => f16_rtne(k),
            (_, Some((op, s))) if depth < 4 => {
                let mut x = [0f32; 3];
                for (i, o) in x.iter_mut().enumerate().take(op.arity()) {
                    *o = val(eval(f, s[i], e, side, depth + 1)?);
                }
                match op {
                    Alu::Fadd => h(x[0] + x[1]),
                    Alu::Fmul => h(x[0] * x[1]),
                    Alu::Ffma => h(crate::shaderc::online::mesa_fold::fma32(x[0], x[1], x[2])),
                    _ => None,
                }
            }
            _ => None,
        }
    }
    Some((eval(f, t, e, et, 0)?, eval(f, t, e, ee, 0)?))
}

/// The mask of fp16 compare `m` of computed lanes as a node of one lane
/// (as [`lane_tree`]'s `Bcsel` arm makes it), read by a select of two
/// lanes through its low half (gm2_fcsel_2: `FCMP_OR.v2f16.ge.m1 r0,
/// r0^.h00, 0x2E660000.h11, 0x0`, then `MUX.v2i16 r1, u2.w0, u2.w1,
/// r0.h00`).
pub(super) fn mask_node(
    f: &Fs<'_>,
    pr: &mut Pairs,
    m: Val,
    place: (u32, u8),
    ubo: &UboLayout,
) -> Result<PairId, MaliError> {
    /* the `&&` of two compares ([`and_cmps`]): both compares and the
     * `iand` stand where the `iand` does, before the arithmetic of the
     * `if` the selects read (Mesa's `nir_move_comparisons` moves the
     * compares down to the `iand`, which stays; gm2_celop_4 pushes the
     * compare's 0.6 before the blend's 0.8: `FCMP_OR.v2f16.lt.m1 r2,
     * u6.w0, ..`, then `MOV.i32 r2, u6.w1`), the `&&`'s left compare the
     * `LSHIFT_AND`'s `.h00` operand */
    if let Some((a, b)) = and_cmps(f, m) {
        let at = (f.key(m), place.1);
        let x = mask_node(f, pr, a, at, ubo)?;
        let y = mask_node(f, pr, b, at, ubo)?;
        return lone_node(pr, P::Op(Alu::Iand, [x, y, PairId::NONE]), at);
    }
    let Some((c @ Alu::Fcmp(_), s)) = f.alu_of(m) else { return Err(MaliError::FsOperandForm) };
    let x = lane_tree(f, pr, s[0], place.1, ubo)?;
    let y = lane_tree(f, pr, s[1], place.1, ubo)?;
    lone_node(pr, P::Op(c, [x, y, PairId::NONE]), place)
}

/// A flattened `if`'s compare ([`walk_if16`]) as a node of one lane, its
/// operands a uniform's half or a constant's (`FCMP_OR.v2f16.lt.m1 r0,
/// 0x38000000.h11, u4.w0.h00, ..`, cflow_68_armselect), made once for all
/// the selects that read it (`nir_opt_cse`). Another operand has no
/// reference ([`MaliError::FsOperandForm`]).
pub(super) fn cmp_node(
    f: &Fs<'_>,
    pr: &mut Pairs,
    c: Val,
    ubo: &UboLayout,
    at: Option<(u32, u8)>,
) -> Result<PairId, MaliError> {
    if let Some((p, q)) = and_cmp(f, c) {
        let x = cmp_node(f, pr, p, ubo, at)?;
        let y = cmp_node(f, pr, q, ubo, at)?;
        return lone_node(pr, P::Op(Alu::Iand, [x, y, PairId::NONE]), at.unwrap_or((f.key(c), 0)));
    }
    let Some((op @ Alu::Fcmp(_), s)) = f.alu_of(c) else { return Err(MaliError::FsOperandForm) };
    let mut leaf = [Leaf::Const(0); 2];
    for (l, v) in leaf.iter_mut().zip(s) {
        let varying = f.input_lane(v).filter(|&(loc, _)| (loc as usize) < MAX_VARYINGS);
        *l = match (f.alu_of(v), f.uniform_dword(v), varying, v) {
            (_, _, _, Val::Const(k)) => Leaf::Const(u32::from(f16_rtne(k).ok_or(MaliError::Fp16Inexact)?)),
            (None, Some(d), _, _) => {
                let (w, half, base) = ubo.half(d).ok_or(MaliError::FsUniform)?;
                Leaf::Uniform { base, comp: (w - base) as u8, swz: if half == 0 { Swz::H00 } else { Swz::H11 } }
            }
            /* a varying's lane ([`varying_cmp`]): its half of the pair the
             * colour converts whole (vbranch_1: `FCMP_OR.v2f16.lt.m1
             * r2, 0x38000000.h11, r0.h00, 0x0` of `V2F32_TO_V2F16 r0, r0^,
             * r1^`); a lane converted alone (Mesa's `FADD.f32 r1.h0, r2^,
             * 0x0.neg`, then `r1^.h00`) is not lowered */
            (None, None, Some((loc, c)), _) => {
                let (k, c) = index(f, loc, c)?;
                if !pair_read(f, k, c) {
                    return Err(MaliError::FsOperandForm);
                }
                Leaf::Half { k, h: c / 2, swz: if c % 2 == 0 { Swz::H00 } else { Swz::H11 } }
            }
            _ => return Err(MaliError::FsOperandForm),
        };
    }
    let same = |x: PairId, l: Leaf| pr.nodes[x.ix()] == P::Leaf(l);
    if let Some(i) = (0..pr.n).find(|&i| match pr.nodes[i] {
        P::Op(o, [x, y, _]) => o == op && pr.scalar[i] && same(x, leaf[0]) && same(y, leaf[1]),
        _ => false,
    }) {
        return Ok(PairId::new(i));
    }
    let place = at.unwrap_or((f.key(c), 0));
    let mut x = [PairId::NONE; 2];
    for (n, l) in x.iter_mut().zip(leaf) {
        *n = pr.push(P::Leaf(l), place)?;
        pr.scalar[(*n).ix()] = true;
    }
    let n = pr.push(P::Op(op, [x[0], x[1], PairId::NONE]), place)?;
    pr.scalar[n.ix()] = true;
    Ok(n)
}

/// Condition `c` of a flattened `if` is the 16-bit `&&` of two fp16
/// compares that Mesa keeps as an `iand`: Some(the two compares). Both have
/// another live reader (the `if`s after it that read each compare alone),
/// so nir_opt_algebraic.py:1213's `feq(fadd(fabs(a), fabs(b)), 0.0)`, which
/// needs a compare `is_used_once`, does not apply and the masks are joined
/// (gm2_ideasop_8: `LSHIFT_AND.v2i16 r1, r4^.h00, 0x0.b00, r1^` of two
/// `FCMP_OR.v2f16.eq.m1`). A compare read once is that fold's program
/// (gm2_ideasop_1..3), not lowered: None (docs/notes/mali-ideas.md 5.3).
pub(super) fn and_cmp(f: &Fs<'_>, c: Val) -> Option<(Val, Val)> {
    let Some((Alu::Iand, [p, q, _])) = f.alu_of(c) else { return None };
    let cmp16 = |v: Val| f.mask16(v) && matches!(f.alu_of(v), Some((Alu::Fcmp(_), _))) && !f.used_once(v);
    (f.mask16(c) && cmp16(p) && cmp16(q)).then_some((p, q))
}

/// Compare `c`, or the `&&` `c`, belongs to an `&&` Mesa keeps
/// ([`and_cmp`]) that holds a varying's compare: the chain of `if`s on the
/// `&&` and on each of its compares selects any pair of sides, the
/// uniform's own compare too (gm2_ideasop_8: `FADD.v2f16 r3, u2.w1,
/// r2.neg`, `MUX.v2i16 r3, r3^, u2.w1, r1.h00` on `u_q.w == 0.0`).
pub(super) fn and_varying_cmp(f: &Fs<'_>, c: Val) -> bool {
    let holds = |m: Val| and_cmp(f, m).is_some_and(|(p, q)| varying_cmp(f, p) || varying_cmp(f, q));
    holds(c)
        || (0..f.nir.n).any(|k| {
            let nd = &f.nir.nodes[k];
            f.live[k / 64] >> (k % 64) & 1 == 1
                && matches!(nd.kind, Kind::Alu(Alu::Iand))
                && nd.src[..2].contains(&c)
                && holds(Val::Lane(k as _, 0))
        })
}

/// Compare `c` of a flattened `if` reads a varying's lane: its selects
/// take any pair of sides ([`vectorise`]'s), `MUX.v2i16 r0, r0^, r1^,
/// r2^.h00` of the varying's converted pair and its product
/// (vbranch_1), where a compare of uniforms selects only between
/// uniforms (cflow_68_armselect).
pub(super) fn varying_cmp(f: &Fs<'_>, c: Val) -> bool {
    let Some((Alu::Fcmp(_), s)) = f.alu_of(c) else { return false };
    let varying =
        |v: Val| f.alu_of(v).is_none() && f.input_lane(v).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS);
    /* two varying lanes: Mesa's compare of the two narrowed values is
     * folded back to fp32 (`FCMP_OR.f32.lt.m1 r0, r1^, r0^`), not lowered */
    varying(s[0]) != varying(s[1])
}

/// Lane `v`, a flattened `if`'s select of two constants ([`vectorise`]),
/// as a node of one lane: `MUX.v2i16 else, then, c.h00`.
pub(super) fn select_lane(f: &Fs<'_>, pr: &mut Pairs, v: Val, pair: u8, ubo: &UboLayout) -> Result<PairId, MaliError> {
    let Some((Alu::Bcsel, [c, t, e])) = f.alu_of(v) else { return Err(MaliError::FsOperandForm) };
    let c = cmp_node(f, pr, c, ubo, None)?;
    let place = (f.key(v), pair);
    let mut x = [PairId::NONE; 2];
    for (n, k) in x.iter_mut().zip([t, e]) {
        let Val::Const(k) = k else { return Err(MaliError::FsOperandForm) };
        *n = pr.push(P::Leaf(Leaf::Const(u32::from(f16_rtne(k).ok_or(MaliError::Fp16Inexact)?))), place)?;
        pr.scalar[(*n).ix()] = true;
    }
    let n = pr.push(P::Op(Alu::Bcsel, [c, x[0], x[1]]), place)?;
    pr.scalar[n.ix()] = true;
    Ok(n)
}

/// Pair `pair` of the colour as a lane alone and a constant (`a`, `b`):
/// `nir_opt_vectorize` pairs nothing with the constant, so lane `a` is
/// nodes of one lane ([`lane_tree`]) and the word `vec2(a, b)`
/// ([`Leaf::Lane`]). None for any other pair (a lane of a load, a
/// uniform, a pair of operations: [`vectorise`]'s), or a constant 0.0
/// ([`Leaf::Zext`]'s form, which no reference draws for this tree).
pub(super) fn lane_word(
    f: &Fs<'_>,
    pr: &mut Pairs,
    a: Val,
    b: Val,
    pair: u8,
    ubo: &UboLayout,
) -> Result<Option<PairId>, MaliError> {
    let Val::Const(c) = b else { return Ok(None) };
    if f.alu_of(a).is_none() || !lone_tree(f, a) {
        return Ok(None);
    }
    let half = f16_rtne(c).ok_or(MaliError::Fp16Inexact)?;
    /* `vec2(x, 0.0)` is `U16_TO_U32 x` ([`Leaf::Zext`]): drawn for a tree
     * of [`vec_tree`]'s forms (fsvec_length_mediump's `U16_TO_U32 r0,
     * r0^.h0` of the length) and of a uniform's sums ([`uniform_sum`],
     * [`uniform_tree`]), for no other (a texel's has no reference) */
    /* and for `pow` of two varyings' lanes ([`raw_transc`];
     * deqp_arith_op_exponential_pow_fs_mediump: `FADD.f32 r0.h0`, then
     * `U16_TO_U32 r0, r0^.h0`) */
    if half == 0 && !vec_tree(f, a) && !uniform_sum(f, a) && !uniform_tree(f, a) && !raw_transc(f, a) {
        return Err(MaliError::ColourZeroHalf);
    }
    pr.hint = Some(2 * pair as usize);
    let x = lane_tree(f, pr, a, pair, ubo)?;
    let leaf = if half == 0 { Leaf::Zext(x) } else { Leaf::Lane { x, half, first: false } };
    pr.push(P::Leaf(leaf), (f.key(a), pair)).map(Some)
}

/// Lane `v` is a sum of uniform components with no constant
/// (deqp_uniarray_float_const_fs's `u_arr[0] + .. + u_arr[3]`, then
/// `U16_TO_U32 r0, r0^.h0` beside the colour's 0.0).
pub(super) fn uniform_sum(f: &Fs<'_>, v: Val) -> bool {
    match f.alu_of(v) {
        Some((Alu::Fadd, s)) => uniform_sum(f, s[0]) && uniform_sum(f, s[1]),
        Some(_) => false,
        None => f.uniform_dword(v).is_some(),
    }
}

/// Lane `v` is sums of uniform components and constants, negated or not,
/// with a uniform among them (deqp_colourpair_rnd_fs_uniform_tz_ck's `b -
/// -4.5` beside the colour's 0.0: `FADD.v2f16 r0, u2.w1.h00, r0^` of the
/// constant's pair, then `U16_TO_U32 r0, r0^.h0`).
pub(super) fn uniform_tree(f: &Fs<'_>, v: Val) -> bool {
    fn walk(f: &Fs<'_>, v: Val) -> Option<bool> {
        match (f.alu_of(v), v) {
            (Some((Alu::Fadd, s)), _) => Some(walk(f, s[0])? | walk(f, s[1])?),
            (Some((Alu::Fneg, s)), _) => walk(f, s[0]),
            (Some(_), _) => None,
            (None, Val::Const(_)) => Some(false),
            (None, _) => f.uniform_dword(v).map(|_| true),
        }
    }
    walk(f, v) == Some(true)
}

/// Lane `v` is sums and products of fp16 texels and constants, with a
/// texel among them, or sums of a uniform's component, negated or not,
/// and constants, with a uniform among them ([`lane_tree`]'s form;
/// varyconst_75_immneg's `1.0 - u_k.z`), or sums and products of
/// derivatives and constants (fsarith_138_deriv's blue, `0.5 + 0.125 *
/// (dFdx(fc.x) + dFdy(fc.y))`; the derivatives' operands are
/// [`deriv_operand`]'s).
pub(super) fn lone_tree(f: &Fs<'_>, v: Val) -> bool {
    /* (a texel, a uniform, a derivative) among the leaves */
    fn walk(f: &Fs<'_>, v: Val) -> Option<(bool, bool, bool)> {
        let or = |x: (bool, bool, bool), y: (bool, bool, bool)| (x.0 | y.0, x.1 | y.1, x.2 | y.2);
        match (f.alu_of(v), f.texel(v), v) {
            (Some((op, _)), ..) if is_deriv(op) => Some((false, false, true)),
            (Some((Alu::Fadd | Alu::Fmul, s)), ..) => Some(or(walk(f, s[0])?, walk(f, s[1])?)),
            (Some((Alu::Fneg, s)), ..) => walk(f, s[0]),
            (None, Some((j, _)), _) if f.tex_f16(j) => Some((true, false, false)),
            (None, None, Val::Const(_)) => Some((false, false, false)),
            (None, None, _) if f.uniform_dword(v).is_some() => Some((false, true, false)),
            _ => None,
        }
    }
    /* each with the forms its reference draws: texels under sums and
     * products (texmore_2), a uniform under a sum and an fneg (75) */
    fn uniform_form(f: &Fs<'_>, v: Val) -> bool {
        match f.alu_of(v) {
            Some((Alu::Fadd, s)) => uniform_form(f, s[0]) && uniform_form(f, s[1]),
            Some((Alu::Fneg, s)) => uniform_form(f, s[0]),
            Some(_) => false,
            None => true,
        }
    }
    /* a mediump compare's `b2f16` (deqp_mixprec_cmpf's `vec4(r, r, r, 1.0)`:
     * `MKVEC.v2i16 r2, r0.h0, u3.w1.h0` of the compare's `.f1` result) */
    if f.cmp_select(v).is_some() {
        return true;
    }
    /* its select of a varying's lane and 0.0 ([`lane_tree`]) */
    if let Some((Alu::Bcsel, [m, t, Val::Const(0)])) = f.alu_of(v) {
        let lane = f.input_lane(t).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS);
        if f.mask16(m) && matches!(f.alu_of(m), Some((Alu::Fcmp(_), _))) && lane {
            return true;
        }
    }
    match walk(f, v) {
        Some((true, false, false)) => true,
        Some((false, true, false)) => uniform_form(f, v),
        Some((false, false, true)) => true,
        /* a tree with a `pow` among its operations: gm2_fsarith_1's blue,
         * `0.1 + 0.8 * d + 0.2 * pow(..)` beside the alpha 1.0, `FMA.v2f16
         * r0, u9.w1, r0^.h00, r1^.h00` then `MKVEC.v2i16 r2, r0^.h0,
         * u10.w0.h0`; another of [`is_transc`]'s has no reference */
        _ => vec_tree(f, v) || has_pow(f, v, 0),
    }
}

/// Lane `v` is the forms of a mediump `normalize`, `length`, `reflect` or
/// `fract`: products, `ffma`s, `frsq` and `frcp` of varyings' lanes and
/// uniforms' components, with an `frsq` or `reflect`'s `-2.0 * d` among
/// them (fsvec_normalize_mediump's `v.z * inversesqrt(dot(v, v))`,
/// fsvec_length_mediump's `frcp(frsq(dot(v, v)))`, fsvec_reflect_mediump's
/// `ffma(-2.0 * dot(u, v), u.z, v.z)`), or `lower_ffract`'s `fadd(a,
/// fneg(ffloor(a)))` of a varying's lane (fsvec_fract_mediump). Another
/// leaf (a constant) or operation has no reference here.
pub(super) fn vec_tree(f: &Fs<'_>, v: Val) -> bool {
    let lane = |x: Val| f.input_lane(x).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS);
    if let Some((Alu::Fadd, [a, n, _])) = f.alu_of(v) {
        if let Some((Alu::Fneg, [fl, ..])) = f.alu_of(n) {
            return lane(a) && f.alu_of(fl) == Some((Alu::Ffloor, [a, Val::Undef, Val::Undef]));
        }
    }
    /* Some(an frsq or a `-2.0 * d` among them) */
    fn walk(f: &Fs<'_>, v: Val, depth: u8) -> Option<bool> {
        if depth > 16 {
            return None;
        }
        match f.alu_of(v) {
            Some((Alu::Frsq, s)) => walk(f, s[0], depth + 1).map(|_| true),
            Some((Alu::Frcp, s)) => walk(f, s[0], depth + 1),
            Some((Alu::Fmul, [d, Val::Const(F32_MINUS_TWO), _])) => walk(f, d, depth + 1).map(|_| true),
            Some((op @ (Alu::Fmul | Alu::Ffma), s)) => {
                let mut r = false;
                for &x in &s[..op.arity()] {
                    r |= walk(f, x, depth + 1)?;
                }
                Some(r)
            }
            Some(_) => None,
            None if f.uniform_dword(v).is_some() => Some(false),
            None => f.input_lane(v).filter(|&(loc, _)| (loc as usize) < MAX_VARYINGS).map(|_| false),
        }
    }
    walk(f, v, 0) == Some(true)
}

/// Lane `c` of load `k` is read by the colour's fp16 operations together
/// with the other lane of its aligned pair: the two are one conversion
/// (`nir_opt_vectorize` pairs the two `f2f16`, `V2F32_TO_V2F16 r0, r0^, r1^`
/// in fsvec_length_mediump), else the lane is converted alone (`FADD.f32
/// r1.h0, r2^, 0x0.neg`).
pub(super) fn pair_read(f: &Fs<'_>, k: u8, c: u8) -> bool {
    let Some(colour) = f.colour else { return false };
    let mut seen = [false; MAX_NODES];
    let mut stack = [0u16; MAX_NODES];
    let mut n = 0;
    let mut read = 0u8;
    for v in colour {
        if let Val::Lane(x, _) = v {
            if !seen[x as usize] {
                seen[x as usize] = true;
                stack[n] = x;
                n += 1;
            }
        }
    }
    while n > 0 {
        n -= 1;
        let nd = f.nir.nodes[stack[n] as usize];
        let Kind::Alu(op) = nd.kind else { continue };
        if nd.bits != 16 {
            continue;
        }
        for &x in &nd.src[..op.arity()] {
            if let Some((loc, l)) = f.input_lane(x) {
                if let Ok((j, l)) = index(f, loc, l) {
                    if j == k {
                        read |= 1 << l;
                    }
                }
            } else if let Val::Lane(y, _) = x {
                if !seen[y as usize] {
                    seen[y as usize] = true;
                    stack[n] = y;
                    n += 1;
                }
            }
        }
    }
    /* a varying's lane beside a computed lane in an output word is
     * converted at the load too ([`mixed_word`]; gm2_fsmisc_2's `x.y`
     * beside `d`, one `V2F32_TO_V2F16 r0, r0^, r1^` with `x.x`) */
    for w in 0..2 {
        if let Some((_, (loc, l))) = mixed_word(f, colour[2 * w], colour[2 * w + 1]) {
            if let Ok((j, l)) = index(f, loc, l) {
                if j == k {
                    read |= 1 << l;
                }
            }
        }
    }
    read & 1 << c != 0 && read & 1 << (c ^ 1) != 0
}

/// The colour is `vec4(m[0][0], m[1][0], m[0][1] + m[1][1], ..)` of a
/// mediump or lowp `mat2` varying `m` read as it is (dEQP's matrix colour
/// of a unary `+`, which is no operation): Some((the load, the lanes of
/// `m[0][0]` and `m[1][0]` in it)), both even lanes of two aligned pairs of
/// one compacted load. The sum's `f2fmp`s are read first, so
/// `nir_opt_vectorize` makes each column one conversion with its second
/// lane low, and the colour's first word is the `vec2` of the two high
/// halves (deqp_fclane3_mat_unary_addition_dynamic_lowp_mat2:
/// `V2F32_TO_V2F16 r0, r1^, r0^`, `V2F32_TO_V2F16 r1, r3^, r2^`,
/// `FADD.v2f16 r2, r0.h00, r1.h00`, then `MKVEC.v2i16 r0, r0^.h1, r1^.h1`).
/// A column's operation is [`column_lanes`]'; any other reader of the
/// lanes has no reference.
pub(super) fn column_firsts(f: &Fs<'_>) -> Option<(u8, u8, u8)> {
    let c = f.colour?;
    let ((v, i), (w, j)) = (f.input_lane(c[0])?, f.input_lane(c[1])?);
    if f.prec.highp || v == w || f.mat_base(v) != f.mat_base(w) {
        return None;
    }
    let (Alu::Fadd, [p, q, _]) = f.alu_of(c[2])? else { return None };
    if f.input_lane(p) != Some((v, i + 1)) || f.input_lane(q) != Some((w, j + 1)) {
        return None;
    }
    let ((k, i), (e, j)) = (index(f, v, i).ok()?, index(f, w, j).ok()?);
    (k == e && i % 2 == 0 && j % 2 == 0 && i / 2 != j / 2 && !f.varyings[k as usize].whole).then_some((k, i, j))
}

/// Output word `(a, b)` is a computed lane and a varying's lane, in
/// either order: Some((the computed lane, the varying's (location,
/// lane))), the computed one first in the word when it is `a`.
pub(super) fn mixed_word(f: &Fs<'_>, a: Val, b: Val) -> Option<(Val, (u8, u8))> {
    let varying = |v: Val| f.input_lane(v).filter(|&(loc, _)| (loc as usize) < MAX_VARYINGS);
    match (f.alu_of(a), varying(b)) {
        (Some(_), Some(l)) => Some((a, l)),
        _ => None,
    }
}

/// Lane `v` is an fadd, fmul or ffma whose tree reads a texel of an fp16
/// look-up (bump 487d's `t.xyz * 2.0 - 1.0`, the late rules' `fadd(fadd(t,
/// t), -1.0)`; [`vectorise`]'s splat of a vector operation's lane).
pub(super) fn texel_op(f: &Fs<'_>, v: Val) -> bool {
    fn walk(f: &Fs<'_>, v: Val, depth: u8) -> bool {
        match f.alu_of(v) {
            Some((op @ (Alu::Fadd | Alu::Fmul | Alu::Ffma), s)) if depth < 8 => {
                s[..op.arity()].iter().any(|&x| f.texel(x).is_some_and(|(j, _)| f.tex_f16(j)) || walk(f, x, depth + 1))
            }
            _ => false,
        }
    }
    walk(f, v, 0)
}

/// The node of the pair of lanes (`a`, `b`) [`lane_tree`] takes a half of:
/// the cached one (`nir_opt_cse` of the pair), else [`vectorise`]'s. A pair
/// asked for again while its own [`vectorise`] is still open is a cycle:
/// `vectorise` of a computed lane then a constant goes back through
/// `lane_tree` to the same pair (`vec4(2.0) * b * vec4(0.0, 0.0, b, 0.0)`,
/// tools/mali/testdata/deqp_defects_lanecycle_reduced;
/// docs/notes/mali-deqp-defects.md fix C). It is refused as
/// `Defect(LaneCycle)`, never followed until the stack overflows; so is
/// nesting deeper than [`Pairs::open`] holds.
pub(super) fn pair_node(
    f: &Fs<'_>,
    pr: &mut Pairs,
    a: Val,
    b: Val,
    pair: u8,
    ubo: &UboLayout,
) -> Result<PairId, MaliError> {
    if let Some(k) = (0..pr.ncache).find(|&k| pr.cache[k].0 == a && pr.cache[k].1 == b) {
        return Ok(pr.cache[k].2);
    }
    if pr.nopen >= pr.open.len() || pr.open[..pr.nopen].contains(&(a, b)) {
        return Err(MaliError::Defect(Defect::LaneCycle));
    }
    pr.open[pr.nopen] = (a, b);
    pr.nopen += 1;
    let x = vectorise(f, pr, a, b, pair, ubo);
    pr.nopen -= 1;
    let x = x?;
    if pr.ncache < pr.cache.len() {
        pr.cache[pr.ncache] = (a, b, x);
        pr.ncache += 1;
    }
    Ok(x)
}

/// `fadd(v, i)` of `v` a chain of one to three `ffma`s down to an `fmul`,
/// each used once, the product's factors and `i` no constants: the
/// chain's (factor, factor) terms from the outermost, and their count.
/// `reassoc_fma_optimizations` (nir_opt_algebraic.py, the `~fadd` rules
/// of three, two and one `ffma`) makes it `ffma(a, b, ffma(c, d, ..
/// ffma(g, h, i)))`, `i` the last product's addend
/// (deqp_misc_res3_mul_lowp_vec4_mat4's `res.z + res.w`: the chain of
/// `res.w` first, then `FMA.v2f16 r4, r1.h11, u4.w1.h11, r4^.h00` and the
/// three `FMA`s of `res.z` onto it). The other order of the sum is the
/// rules' commuted match, not taken here. Two chains whose last products
/// read adjacent components of one uniform row by the same value were one
/// vector `ffma` in Mesa (a matrix times a vector, its columns' lanes:
/// deqp_unitype_fsmat4_mediump's `res.z + res.w` is `FADD.v2f16 r0,
/// r0^.h00, r0^.h11` of one word), which the rules do not match.
pub(super) fn fma_chain(f: &Fs<'_>, v: Val, i: Val) -> Option<([(Val, Val); 4], usize)> {
    if matches!(i, Val::Const(_) | Val::Undef) {
        return None;
    }
    let last = |mut v: Val| loop {
        match f.alu_of(v) {
            Some((Alu::Ffma, [_, _, r])) => v = r,
            Some((Alu::Fmul, [p, q, _])) => break Some((p, q)),
            _ => break None,
        }
    };
    if let (Some((p, q)), Some((r, s))) = (last(v), last(i)) {
        let adjacent =
            |x: Val, y: Val| matches!((f.uniform_dword(x), f.uniform_dword(y)), (Some(d), Some(e)) if e == d + 1);
        if (p == r && adjacent(q, s))
            || (q == s && adjacent(p, r))
            || (p == s && adjacent(q, r))
            || (q == r && adjacent(p, s))
        {
            return None;
        }
    }
    let mut terms = [(Val::Undef, Val::Undef); 4];
    let mut n = 0;
    let mut v = v;
    loop {
        /* a lane of a vector `ffma` or `fmul` (a matrix's column,
         * deqp_fsunif_mat2_mul_mat2's `res[0][1] + res[1][1]`) is one use
         * of a def its other lanes use too: `is_used_once` fails in Mesa,
         * whose program keeps the `FADD` */
        if !f.used_once(v) || f.wide(v) {
            return None;
        }
        match f.alu_of(v)? {
            (Alu::Ffma, [p, q, r]) if n < 3 => {
                terms[n] = (p, q);
                n += 1;
                v = r;
            }
            (Alu::Fmul, [p, q, _]) if n > 0 && !matches!(p, Val::Const(_)) && !matches!(q, Val::Const(_)) => {
                terms[n] = (p, q);
                return Some((terms, n + 1));
            }
            _ => return None,
        }
    }
}

/// Lane `v` of the colour alone ([`lane_word`]) as nodes of one lane: the
/// fmuls and fadds of texels and constants, an fadd of a product fused as
/// [`vectorise`] fuses it (texmore_2.stderr: `%9 = fmul %6.z, 0.25`,
/// `%12 = ffma %4.z, 0.5, %9`; `FMA.v2f16 %35^.h00, u268[1].h11, u256.neg`
/// then `FMA.v2f16 %27^.h00, u269.h11, %9^.h00`).
pub(super) fn lane_tree(f: &Fs<'_>, pr: &mut Pairs, v: Val, pair: u8, ubo: &UboLayout) -> Result<PairId, MaliError> {
    let mut place = (f.key(v), pair);
    /* a lane of a vector operation ([`Fs::pair_lane`]): `nir_lower_alu_width`
     * keeps its lanes in pairs, so the lane is a half of its pair's
     * operation (gm2_fsarith_1's `nm * vec4(n, 1.0)`, x and y one
     * `FMA.v2f16` that the dot product reads as `r2.h11` and `r2.h00`); the
     * last lane of an odd width is an operation of its own, below */
    let hint = pr.hint.take();
    let splat = core::mem::take(&mut pr.splat);
    /* a lane of an inlined call's flattened returns ([`ret_chain`]) */
    if let Some(x) = ret_chain_lane(f, pr, v, ubo)? {
        return Ok(x);
    }
    /* a lane of a vector `mod` Mesa computes alone, and a lane of the
     * `floor` of its quotients ([`builtin_pair::mod_tree`],
     * [`builtin_pair::floor_lane`]) */
    if let Some(x) = builtin_pair::mod_tree(f, pr, v, pair, ubo)? {
        return Ok(x);
    }
    if let Some(x) = builtin_pair::floor_lane(f, pr, v, pair, ubo)? {
        return Ok(x);
    }
    /* (a lane of an unrolled pass's vector instruction that [`mates`] did
     * not pair: [`Fs::loop_pair_lane`]) */
    let unmated = matches!(v, Val::Lane(n, 0) if pr.mate.get(n as usize).copied().flatten().is_none()
        && !pr.apart.get(n as usize).copied().unwrap_or(false));
    let lane_of = f.pair_lane(v, hint).or_else(|| if unmated { f.loop_pair_lane(v) } else { None });
    if let Some((lanes, i, w)) = lane_of {
        let h = i / 2;
        /* a pair the walk split ([`Fs::split`]) is no operation of two
         * lanes, nor a pair of sums kept one lane each ([`split_sum`]):
         * each lane its own tree, below */
        let split = f.is_split(lanes[2 * h]) && f.is_split(lanes[(2 * h + 1) & 3]);
        /* nor a pair whose own [`vectorise`] is building this lane (a
         * computed lane beside a constant): the lane alone, below, not the
         * pair again (deqp_defects_lanecycle_reduced's `vec4(2.0) * b *
         * vec4(0.0, 0.0, b, 0.0)`) */
        let open = 2 * h + 1 < w && pr.open[..pr.nopen].contains(&(lanes[2 * h], lanes[2 * h + 1]));
        /* nor a lane of an instruction whose lanes [`vector_mates`] paired
         * otherwise: a half of its mate's pair, or alone, below */
        let mated = matches!(v, Val::Lane(m, 0) if pr.apart.get(m as usize).copied().unwrap_or(false));
        if 2 * h + 1 < w
            && !split
            && !open
            && !mated
            && !split_sum(f, lanes[2 * h], lanes[2 * h + 1])?
            && !split_minmax(f, lanes[2 * h], lanes[2 * h + 1])?
            && !split_product(f, lanes[2 * h], lanes[2 * h + 1])?
            && !cf9b_divcols::lone_product(f, v)
        {
            let (a, b) = (lanes[2 * h], lanes[2 * h + 1]);
            let x = pair_node(f, pr, a, b, h as u8, ubo)?;
            /* a pair [`vectorise`] made a lane beside a constant: that
             * lane is its own node, no half of an operation of two */
            match (pr.nodes[x.ix()], i % 2) {
                (P::Leaf(Leaf::Zext(y) | Leaf::Lane { x: y, first: false, .. }), 0)
                | (P::Leaf(Leaf::Lane { x: y, first: true, .. }), 1) => return Ok(y),
                /* nor is a lane of a pair of lanes alone ([`loop_pair_apart`]):
                 * the reader takes that lane, as NIR's reads `vec2(a, b).y`
                 * as `b` */
                (P::Leaf(Leaf::Pack { x: y, .. }), 0) | (P::Leaf(Leaf::Pack { y, .. }), 1)
                    if loop_pair(f, a, b).is_some_and(|(u, v)| loop_pair_apart(f, u, v)) =>
                {
                    return Ok(y)
                }
                _ => {}
            }
            return lone_node(pr, P::Leaf(Leaf::Part { x, h: (i % 2) as u8 }), place);
        }
        /* the last lane of an odd width on a look-up's texels, read as both
         * lanes of a source ([`Pairs::splat`]), stands after its pair's
         * operation (gm2_texswz_7: x and y's `FMA.v2f16 r0, r0^, ..`, then
         * z's `FMA.v2f16 r1, r1^.h00, ..`). Another reader of such a lane
         * (a normalize's dot product of the vector with itself,
         * tests/mali_glmark2_bump_draw.rs) keeps the place it asks for */
        if splat && 2 * h + 1 >= w && texel_op(f, v) {
            place.1 = h as u8;
        }
    }
    /* a lane of another vector operation (a negation; a `min` or `max`
     * has [`mates`]; a `floor` of quotients is [`builtin_pair::floor_lane`]'s)
     * on lanes [`vector_mates`] took apart: built alone below, or refused
     * ([`split_lanes::split_op`]) */
    split_lanes::split_op(f, pr, v)?;
    /* the lanes of an instruction [`vector_mates`] took apart stand in the
     * order of their components, a pair where its first lane does
     * (deqp_irdef_mat4_mat4's `v_mat4[2] + u_in1[2]` read at `z, w, x`: x's
     * `FADD.v2f16 r4, r4^.h00, u4.w0.h00`, then z and w's `FADD.v2f16 r5,
     * r5^, u4.w1`), whichever word of the colour reads them */
    let mut pair = pair;
    if let Val::Lane(n, 0) = v {
        if pr.apart.get(n as usize).copied().unwrap_or(false) {
            let first = pr.mate[n as usize].map_or(v, |(lo, _)| Val::Lane(lo, 0));
            if let Some(i) = vector_lanes(f, v).and_then(|(l, w)| l[..w].iter().position(|&x| x == first)) {
                pair = (i / 2) as u8;
                place.1 = pair;
            }
        }
    }
    /* a scalar operation `nir_opt_vectorize` paired with another of the
     * same sources ([`mates`]): a half of the pair's operation */
    if let Val::Lane(n, _) = v {
        if let Some((lo, hi)) = pr.mate.get(n as usize).copied().flatten() {
            let (a, b) = (Val::Lane(lo, 0), Val::Lane(hi, 0));
            let x = pair_node(f, pr, a, b, pair, ubo)?;
            return lone_node(pr, P::Leaf(Leaf::Part { x, h: u8::from(n == hi) }), place);
        }
    }
    /* a lane of a `sign` of swizzled lanes alone ([`builtin_pair::lane`]) */
    if let Some(x) = builtin_pair::lane(f, pr, v, pair, ubo)? {
        return Ok(x);
    }
    let p = match (f.alu_of(v), f.texel(v), v) {
        /* the narrowed position's lane alone ([`Leaf::FragLane`]), the
         * operand of a one-lane operation in its own register (an ES 1.00
         * mediump shader's `gl_FragCoord.x * gl_FragCoord.y`:
         * gm2_fcoord16_1.expect.json's `FADD.f32 r0.h0`, `FADD.f32 r1.h0`,
         * then `FMA.v2f16 r0, r0^.h00, r1^.h00, 0x0.neg`) */
        _ if f.frag16_lane(v).is_some() => P::Leaf(Leaf::FragLane(f.frag16_lane(v).unwrap_or(0))),
        /* an int uniform's float alone ([`Leaf::IntLane`]) */
        _ if f.int_uniform_float(v).is_some() => {
            let d = f.int_uniform_float(v).ok_or(MaliError::Defect(Defect::IrIndex))?;
            let w = ubo.word(d).ok_or(MaliError::FsUniform)?;
            let (base, _) = ubo.load_of(w).ok_or(MaliError::FsUniform)?;
            P::Leaf(Leaf::IntLane { base, comp: (w - base) as u8 })
        }
        /* an fp32 operation on an fp32 uniform's word ([`Leaf::Wide32`]) */
        _ if f.wide32(v).is_some() => {
            let (op, d, k) = f.wide32(v).ok_or(MaliError::Defect(Defect::IrIndex))?;
            let w = ubo.word(d).filter(|_| ubo.half(d).is_none()).ok_or(MaliError::FsUniform)?;
            let (base, _) = ubo.load_of(w).ok_or(MaliError::FsUniform)?;
            P::Leaf(Leaf::Wide32 { base, comp: (w - base) as u8, op, k })
        }
        /* `exp2` of an int uniform's float or its product with a
         * constant, at fp32 ([`Leaf::Exp32`]) */
        (Some((Alu::Fexp2, s)), ..) if super::instr_builtin::exp2_wide32(f, s[0]).is_some() => {
            let (d, k) = super::instr_builtin::exp2_wide32(f, s[0]).ok_or(MaliError::Defect(Defect::IrIndex))?;
            let w = ubo.word(d).ok_or(MaliError::FsUniform)?;
            let (base, _) = ubo.load_of(w).ok_or(MaliError::FsUniform)?;
            P::Leaf(Leaf::Exp32 { base, comp: (w - base) as u8, k })
        }
        /* an fp32 uniform's word narrowed alone ([`Leaf::WideLane`]) */
        _ if f.wide_uniform(v).is_some() => {
            let d = f.wide_uniform(v).ok_or(MaliError::Defect(Defect::IrIndex))?;
            let w = ubo.word(d).filter(|_| ubo.half(d).is_none()).ok_or(MaliError::FsUniform)?;
            let (base, _) = ubo.load_of(w).ok_or(MaliError::FsUniform)?;
            P::Leaf(Leaf::WideLane { base, comp: (w - base) as u8 })
        }
        /* `reflect`'s `d * -2.0` is `fneg(fadd(d, d))`, the fneg a source
         * modifier of its reader (fsvec_reflect_mediump: `FADD.v2f16 r2,
         * r2^.h00, r2^.h00`, then `FMA.v2f16 .., r2.neg.h00, ..`) */
        (Some((Alu::Fmul, [d, Val::Const(F32_MINUS_TWO), _])), ..) if vec_tree(f, v) || reflect_scale(f, v) => {
            let x = lane_tree(f, pr, d, pair, ubo)?;
            P::Op(
                Alu::Fneg,
                [lone_node(pr, P::Op(Alu::Fadd, [x, x, PairId::NONE]), place)?, PairId::NONE, PairId::NONE],
            )
        }
        /* an fp32 product of a varying's lane as loaded and an int
         * uniform's float (lower_precision lowers no operation that reads
         * an int's conversion, and `f2f32(f2fmp(a))` is `a`): the load's
         * word ([`Leaf::Word`]) by the conversion, at 32 bits, narrowed
         * alone ([`op`]'s rows; deqp_defects_irindex_cmp19's `d.z *
         * float(f)`: `S32_TO_F32 r0, u2.w0`, `FMA.f32 r0, r2^, r0^,
         * 0x0.neg`, then `FADD.f32 r0.h0, r0^, 0x0.neg`) */
        (Some((Alu::Fmul, [a, ..])), ..) if word_by_int(f, v).is_some() => {
            let (w, i) = word_by_int(f, v).ok_or(MaliError::Defect(Defect::IrIndex))?;
            let (loc, c) = f.input_lane(w).ok_or(MaliError::Defect(Defect::IrIndex))?;
            let (k, c) = index(f, loc, c)?;
            let x = lone_node(pr, P::Leaf(Leaf::Word { k, c }), place)?;
            let y = lane_tree(f, pr, i, pair, ubo)?;
            P::Op(Alu::Fmul, if w == a { [x, y, PairId::NONE] } else { [y, x, PairId::NONE] })
        }
        (Some((Alu::Fmul, s)), ..) => {
            let x = lane_tree(f, pr, s[0], pair, ubo)?;
            let y = lane_tree(f, pr, s[1], pair, ubo)?;
            P::Op(Alu::Fmul, [x, y, PairId::NONE])
        }
        /* `min` / `max` of one lane (gm2_fsmisc_6) */
        (Some((op @ (Alu::Fmin | Alu::Fmax), s)), ..) => {
            let x = lane_tree(f, pr, s[0], pair, ubo)?;
            let y = lane_tree(f, pr, s[1], pair, ubo)?;
            P::Op(op, [x, y, PairId::NONE])
        }
        /* a saturate (`clamp(x, 0.0, 1.0)`, smoothstep's) or `max(x, 0.0)`,
         * folded into its producer by opt.rs (gm2_fsmisc_4, gm2_fsarith_1) */
        (Some((op @ Alu::Fclamp(clamp::ZERO_ONE | clamp::ZERO_INF), s)), ..) => {
            P::Op(op, [lane_tree(f, pr, s[0], pair, ubo)?, PairId::NONE, PairId::NONE])
        }
        /* the `fneg` of `fmul(fneg(a), b)`'s rule (:2387) of a vector's
         * last lane, after every lane's product ([`late_neg`]) */
        (Some((Alu::Fneg, s)), ..) if late_neg(f, v) => {
            let x = lane_tree(f, pr, s[0], pair, ubo)?;
            return lone_node(pr, P::Op(Alu::Fneg, [x, PairId::NONE, PairId::NONE]), (place.0, place.1 + 2));
        }
        /* an fneg of a uniform's component, a source modifier of its
         * reader (75: `FADD.v2f16 r1, 0x3C000000.h11, u2.w1.neg.h00`) */
        (Some((Alu::Fneg, s)), ..) => {
            P::Op(Alu::Fneg, [lane_tree(f, pr, s[0], pair, ubo)?, PairId::NONE, PairId::NONE])
        }
        /* the `b2f16` of an fp32 compare of two varyings' lanes (the late
         * rule `flt(f2fmp(a), f2fmp(b))` -> `flt(a, b)`, [`Fs::varying_cmp16`]):
         * the compare of the loads' fp32 words ([`Leaf::Word`]), its mask's
         * select of 1.0h and 0.0 (deqp_fsint_step_float_lowp's lowp
         * `step(in0, in1)`: `FCMP_OR.f32.ge.m1 r0, r4^, r2^, 0x0`, `MUX.v2i16
         * r0, 0x0, 0x3C000000.h11, r0^.h00`) */
        (Some((Alu::B2f, [m @ Val::Lane(mn, 0), ..])), ..)
            if matches!(v, Val::Lane(n, _) if f.nir.nodes[n as usize].bits == 16)
                && f.nir.nodes[mn as usize].bits == 32
                && matches!(f.alu_of(m), Some((Alu::Fcmp(_), [a, b, _]))
                    if [a, b].iter().all(|&x| f.input_lane(x).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS))) =>
        {
            let Some((c @ Alu::Fcmp(_), s)) = f.alu_of(m) else { return Err(MaliError::Defect(Defect::IrIndex)) };
            let mut w = [PairId::NONE; 2];
            for (o, x) in w.iter_mut().zip(s) {
                let (loc, l) = f.input_lane(x).ok_or(MaliError::Defect(Defect::IrIndex))?;
                let (k, c) = index(f, loc, l)?;
                *o = lone_node(pr, P::Leaf(Leaf::Word { k, c }), place)?;
            }
            let mask = lone_node(pr, P::Op(c, [w[0], w[1], PairId::NONE]), place)?;
            P::Op(Alu::B2f, [mask, PairId::NONE, PairId::NONE])
        }
        /* a mediump compare's `b2f16` ([`Fs::cmp_select`]): the compare of
         * one lane, its operands' trees, the select of 1.0h and 0.0 that
         * opt.rs folds into the compare's `.f1` result
         * (deqp_mixprec_cmpf: `FCMP_OR.v2f16.lt.f1 r0, r0.abs.h00, u3.w0`) */
        (Some((Alu::B2f, [m, ..])), ..)
            if f.mask16(m) && matches!(v, Val::Lane(n, _) if f.nir.nodes[n as usize].bits == 16) =>
        {
            let Some((c @ Alu::Fcmp(_), s)) = f.alu_of(m) else { return Err(MaliError::FsOperandForm) };
            let x = lane_tree(f, pr, s[0], pair, ubo)?;
            let y = lane_tree(f, pr, s[1], pair, ubo)?;
            let mask = lone_node(pr, P::Op(c, [x, y, PairId::NONE]), place)?;
            P::Op(Alu::B2f, [mask, PairId::NONE, PairId::NONE])
        }
        /* the same compare's select of a lane and 0.0 (`fmul(b2f16(a), b)`
         * is `bcsel(a, b, 0.0)`, nir_opt_algebraic.py:1695: the shader
         * object's `v_vtxOut * compare_float(..)`, before the link folds
         * the varying): `MUX.v2i16 0, b, mask.h00` */
        /* (also on the `&&` of two plain compares, [`mask_node`]'s:
         * gm2_celop_3's z lane, `MUX.v2i16 r2, r3^.h00, r2^.h00, r0.h00` of
         * the blend on the `LSHIFT_AND`'s mask; two constant sides are the
         * arm below, and an `&&` of a uniform's compare, gm2_ideaslane_5..7's
         * `p.w == 0.0 && q.w == 0.0`, is not this arm's: [`plain_cmp`]) */
        (Some((Alu::Bcsel, [m, t, e])), ..)
            if f.mask16(m)
                && (matches!(f.alu_of(m), Some((Alu::Fcmp(_), _)))
                    || (plain_cmp(f, m) && !matches!((t, e), (Val::Const(_), Val::Const(_))))) =>
        {
            let mask = match f.alu_of(m) {
                Some((c @ Alu::Fcmp(_), s)) => {
                    let x = lane_tree(f, pr, s[0], pair, ubo)?;
                    let y = lane_tree(f, pr, s[1], pair, ubo)?;
                    lone_node(pr, P::Op(c, [x, y, PairId::NONE]), place)?
                }
                _ => mask_node(f, pr, m, place, ubo)?,
            };
            let t = lane_tree(f, pr, t, pair, ubo)?;
            let e = lane_tree(f, pr, e, pair, ubo)?;
            P::Op(Alu::Bcsel, [mask, t, e])
        }
        /* a flattened `if`'s select of two constants on a 16-bit `&&` of two
         * fp16 compares ([`Fs::and16`], BOOL_AND; gm2_nbshrf_2: `FCMP_OR.
         * v2f16.lt.m1 r2, 0x0, r1.h11, 0x0`, `FCMP_OR.v2f16.lt.m1 r0, r0^.h00,
         * r1^.h00, 0x0`, `LSHIFT_AND.v2i16 r0, r2^.h00, 0x0.b00, r0^`, then
         * `MUX.v2i16 r0, 0x3C000000.h11, 0x38000000.h11, r0^.h00`). A 32-bit
         * compare in the `&&` (gm2_nbshrf_1's two varyings' lanes) is
         * [`bool_colour`]'s route, not the pair graph's: refused here */
        (Some((Alu::Bcsel, [m, t, e])), ..)
            if f.mask16(m)
                && matches!(f.alu_of(m), Some((Alu::Iand, _)))
                && (matches!((t, e), (Val::Const(_), Val::Const(_))) || chain_lane(f, v).is_some()) =>
        {
            /* computed sides: a lane of a function's early-return chain,
             * its inner selects fp32 ([`chain_node`]; gm2_ideaslane_6) */
            if !matches!((t, e), (Val::Const(_), Val::Const(_))) {
                return chain_node(f, pr, v, ubo);
            }
            let Some((_, [p, q, _])) = f.alu_of(m) else { return Err(MaliError::Defect(Defect::IrIndex)) };
            let mut k = [PairId::NONE; 2];
            for (n, c) in k.iter_mut().zip([p, q]) {
                let (Val::Lane(cn, _), Some((op @ Alu::Fcmp(_), s))) = (c, f.alu_of(c)) else {
                    return Err(MaliError::FsOperandForm);
                };
                if f.nir.nodes[cn as usize].bits != 16 {
                    return Err(MaliError::FsOperandForm);
                }
                let x = lane_tree(f, pr, s[0], pair, ubo)?;
                let y = lane_tree(f, pr, s[1], pair, ubo)?;
                *n = lone_node(pr, P::Op(op, [x, y, PairId::NONE]), place)?;
            }
            let mask = lone_node(pr, P::Op(Alu::Iand, [k[0], k[1], PairId::NONE]), place)?;
            let t = lane_tree(f, pr, t, pair, ubo)?;
            let e = lane_tree(f, pr, e, pair, ubo)?;
            P::Op(Alu::Bcsel, [mask, t, e])
        }
        /* an fabs of a lane, a one-lane `FADD.v2f16 .abs` beside a constant
         * ([`vectorise`]; deqp_constop_op_abs: `FADD.v2f16 r0, r0^.abs.h00,
         * 0x0.neg`) */
        (Some((Alu::Fabs, s)), ..) => {
            P::Op(Alu::Fabs, [lane_tree(f, pr, s[0], pair, ubo)?, PairId::NONE, PairId::NONE])
        }
        /* `sin`, `cos`, `log2` of a uniform's component, its 32-bit
         * expansion and narrowing ([`transc_rows`]) */
        /* `exp2` of a varying's lane alone (its fp32 word, narrowed alone)
         * has no reference */
        (Some((Alu::Fexp2, s)), ..) if f.input_lane(s[0]).is_some() => return Err(MaliError::FsOperandForm),
        /* `pow(a, #b)`: `b` the fp32 constant `bi_fexp_32` scales
         * ([`transc_rows`]), a leaf of its own */
        (Some((Alu::Fpow, [a, Val::Const(b), _])), ..) => {
            let x = lane_tree(f, pr, a, pair, ubo)?;
            let k = lone_node(pr, P::Leaf(Leaf::Const(b)), place)?;
            P::Op(Alu::Fpow, [x, k, PairId::NONE])
        }
        /* `sin`, `cos`, `log2` of a varying's lane: its fp32 word
         * ([`Leaf::RawLane`]) */
        (Some((op @ (Alu::Fsin | Alu::Fcos | Alu::Flog2), s)), ..) if f.varying_lane(s[0]) => {
            let Some((loc, i)) = f.input_lane(s[0]) else { return Err(MaliError::Defect(Defect::IrIndex)) };
            let (k, c) = index(f, loc, i)?;
            let raw = pr.push(P::Leaf(Leaf::RawLane { k, c }), place)?;
            P::Op(op, [raw, PairId::NONE, PairId::NONE])
        }
        /* `pow(a, y)` of two varyings' lanes: both fp32 words. The one
         * `fpow` reads both loads, and `nir_opt_move` walks the block
         * backwards putting each load right before it: `y`'s load stands
         * first (deqp_arith_op_exponential_pow_fs_mediump: `in1`'s
         * `LD_VAR_BUF_IMM`, index 0x10, then `in0`'s) */
        (Some((Alu::Fpow, [a, y, _])), ..) if f.varying_lane(a) && f.varying_lane(y) => {
            let mut raw = [PairId::NONE; 2];
            for (r, v) in raw.iter_mut().zip([y, a]) {
                let Some((loc, i)) = f.input_lane(v) else { return Err(MaliError::Defect(Defect::IrIndex)) };
                let (k, c) = index(f, loc, i)?;
                *r = pr.push(P::Leaf(Leaf::RawLane { k, c }), place)?;
            }
            P::Op(Alu::Fpow, [raw[1], raw[0], PairId::NONE])
        }
        (Some((op, s)), ..) if is_transc(op) => {
            P::Op(op, [lane_tree(f, pr, s[0], pair, ubo)?, PairId::NONE, PairId::NONE])
        }
        /* `dFdx`, `dFdy` of a varying's lane or the narrowed position's,
         * scaled for Y ([`deriv_operand`]): the rows `(Fddx, 16, 1)`,
         * `(Fddy, 16, 1)` */
        (Some((op, s)), ..) if is_deriv(op) => {
            P::Op(op, [deriv_operand(f, pr, s[0], pair, ubo, true)?, PairId::NONE, PairId::NONE])
        }
        /* the sum of a chain of `ffma`s down to an `fmul` and another
         * value: reassociated, the value the last product's addend
         * ([`fma_chain`]) */
        (Some((Alu::Fadd, s)), ..) if fma_chain(f, s[0], s[1]).is_some() => {
            let (terms, n) = fma_chain(f, s[0], s[1]).ok_or(MaliError::Defect(Defect::IrIndex))?;
            let mut acc = lane_tree(f, pr, s[1], pair, ubo)?;
            for &(p, q) in terms[..n].iter().rev() {
                let x = lane_tree(f, pr, p, pair, ubo)?;
                let y = lane_tree(f, pr, q, pair, ubo)?;
                acc = lone_node(pr, P::Op(Alu::Ffma, [x, y, acc]), place)?;
            }
            return Ok(acc);
        }
        (Some((Alu::Fadd, s)), ..) => {
            let x = lane_tree(f, pr, s[0], pair, ubo)?;
            let y = lane_tree(f, pr, s[1], pair, ubo)?;
            /* an fadd of a negated product is the `ffma` of the negated
             * first factor ([`vectorise`]'s late fusion) */
            let neg_mul = |pr: &Pairs, n: PairId, v: Val| match (pr.nodes[n.ix()], f.alu_of(v)) {
                (P::Op(Alu::Fneg, [m, ..]), Some((Alu::Fneg, [p, ..]))) => match pr.nodes[m.ix()] {
                    P::Op(Alu::Fmul, [m0, m1, _]) if f.only_used_by_fadd(p, 0) => Some((m0, m1)),
                    _ => None,
                },
                _ => None,
            };
            match (pr.nodes[x.ix()], pr.nodes[y.ix()]) {
                (P::Op(Alu::Fmul, [m0, m1, _]), _) if f.only_used_by_fadd(s[0], 0) => P::Op(Alu::Ffma, [m0, m1, y]),
                (_, P::Op(Alu::Fmul, [m0, m1, _])) if f.only_used_by_fadd(s[1], 0) => P::Op(Alu::Ffma, [m0, m1, x]),
                _ => match (neg_mul(pr, x, s[0]), neg_mul(pr, y, s[1])) {
                    (Some((m0, m1)), _) => P::Op(
                        Alu::Ffma,
                        [lone_node(pr, P::Op(Alu::Fneg, [m0, PairId::NONE, PairId::NONE]), place)?, m1, y],
                    ),
                    (_, Some((m0, m1))) => P::Op(
                        Alu::Ffma,
                        [lone_node(pr, P::Op(Alu::Fneg, [m0, PairId::NONE, PairId::NONE]), place)?, m1, x],
                    ),
                    _ => P::Op(Alu::Fadd, [x, y, PairId::NONE]),
                },
            }
        }
        /* [`vec_tree`]'s forms: a dot product's `ffma` (its sources in
         * order), `frsq`, `frcp` and `fract`'s `ffloor` of one lane */
        (Some((Alu::Ffma, s)), ..) => {
            let x = lane_tree(f, pr, s[0], pair, ubo)?;
            let y = lane_tree(f, pr, s[1], pair, ubo)?;
            let z = lane_tree(f, pr, s[2], pair, ubo)?;
            P::Op(Alu::Ffma, [x, y, z])
        }
        /* `sqrt`'s `frcp(frsq(a))` of one IR instruction: every lane's
         * `frsq` stands before every lane's `frcp` (the walk's
         * `lower_fsqrt` of the vector, gm2_fsmisc_1), so the `frcp`s are
         * placed after both pairs */
        (Some((Alu::Frcp, s)), ..)
            if f.alu_of(s[0]).is_some_and(|(o, _)| o == Alu::Frsq) && f.key(s[0]) == f.key(v) =>
        {
            let x = lane_tree(f, pr, s[0], pair, ubo)?;
            return lone_node(pr, P::Op(Alu::Frcp, [x, PairId::NONE, PairId::NONE]), (place.0, place.1 + 2));
        }
        (Some((op @ (Alu::Frsq | Alu::Frcp | Alu::Ffloor | Alu::Fceil), s)), ..) => {
            P::Op(op, [lane_tree(f, pr, s[0], pair, ubo)?, PairId::NONE, PairId::NONE])
        }
        (None, Some((j, c)), _) => P::Leaf(Leaf::TexLane(j as u8, c)),
        /* a highp varying's lane narrowed where a mediump local takes it
         * (dEQP's `color.x = res` of a highp `res` the link made a varying
         * of its own, deqp_mixprec3_hp2_sum: `FADD.f32 r0.h0, r0^, 0x0.neg`
         * of the fp32 load, then `U16_TO_U32 r0, r0^.h0`): the lane's own
         * conversion, as a mediump varying's lane alone */
        (Some((Alu::F2f16, [s, ..])), ..)
            if f.narrowed(v) && f.input_lane(s).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS) =>
        {
            let (loc, c) = f.input_lane(s).ok_or(MaliError::Defect(Defect::IrIndex))?;
            let (k, c) = index(f, loc, c)?;
            P::Leaf(Leaf::Splat { k, c })
        }
        /* a varying's lane: its half of the pair's conversion when the
         * other lane of the pair is read too ([`pair_read`]; `r0.h11` of
         * `v.y`), else its own conversion's (`r1^.h00` of `v.z`) */
        (None, None, _) if f.input_lane(v).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS || loc == FRAG_Z) => {
            let (loc, c) = f.input_lane(v).ok_or(MaliError::Defect(Defect::IrIndex))?;
            /* a lane no colour root reads, met as the pair partner of one
             * that is (a lane's product by 0.0 kept where Mesa keeps it,
             * its root folded later: deqp_kfold_c_conv74_fs's z lane
             * `(0.0 * (k * -3.0)) * 0.0` beside w): the layout placed it
             * nowhere, where Mesa loads it, a place no reference draws */
            if !placed(f, loc, c) {
                return Err(MaliError::FsOperandForm);
            }
            let (k, c) = index(f, loc, c)?;
            if pair_read(f, k, c) {
                P::Leaf(Leaf::Half { k, h: c / 2, swz: if c % 2 == 0 { Swz::H00 } else { Swz::H11 } })
            } else {
                P::Leaf(Leaf::Splat { k, c })
            }
        }
        /* a product with 2.0 is the late rules' `fadd(a, a)` unless the
         * fusion took it ([`late_rules`]; gm2_fsmisc_4's `FADD.v2f16.
         * clamp_0_1 r0, r0^.h00, r0^.h00`, gm2_fsarith_6's `FMA.v2f16 r1,
         * r1^.h00, 0x40000000.h11, 0x3C000000.neg.h11`) */
        (None, None, Val::Const(c)) => P::Leaf(Leaf::Const(u32::from(f16_rtne(c).ok_or(MaliError::Fp16Inexact)?))),
        /* a uniform's component: its half of the fp16 block's word */
        (None, None, _) if f.uniform_dword(v).is_some() => {
            let d = f.uniform_dword(v).ok_or(MaliError::Defect(Defect::IrIndex))?;
            let (w, half, base) = ubo.half(d).ok_or(MaliError::FsUniform)?;
            let swz = if half == 0 { Swz::H00 } else { Swz::H11 };
            P::Leaf(Leaf::Uniform { base, comp: (w - base) as u8, swz })
        }
        _ => return Err(MaliError::ColourForm),
    };
    let x = lone_node(pr, p, place)?;
    if matches!(p, P::Op(..)) && !cf9b_divcols::summed_lane(f, v) {
        pr.org[x.ix()] = column_origin(f, v);
    }
    Ok(x)
}

/// `v` is a mediump shader's 32-bit product of a varying's lane as loaded
/// and an int uniform's float ([`Fs::int_uniform_float`]): (the lane, the
/// float), whichever the product's order ([`lane_tree`]'s arm).
fn word_by_int(f: &Fs<'_>, v: Val) -> Option<(Val, Val)> {
    let Val::Lane(n, _) = v else { return None };
    let NirNode { kind: Kind::Alu(Alu::Fmul), bits: 32, src: [a, b, _], .. } = f.nir.nodes[n as usize] else {
        return None;
    };
    let raw = |x: Val| f.alu_of(x).is_none() && f.input_lane(x).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS);
    let int = |x: Val| f.int_uniform_float(x).is_some();
    match () {
        _ if f.prec.highp => None,
        _ if raw(a) && int(b) => Some((a, b)),
        _ if raw(b) && int(a) => Some((b, a)),
        _ => None,
    }
}
