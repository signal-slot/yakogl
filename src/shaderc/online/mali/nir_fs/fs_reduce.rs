// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A fragment vector float `==` / `!=` that only `all` / `any` reads: the
//! reduction GLSL IR makes of `a == b` and `a != b` on two vectors
//! (`ir_binop_all_equal` / `ir_binop_any_nequal`, NIR's `ball_fequalN` /
//! `bany_fnequalN`; the front end's `Feq` then `Ball`, `Fne` then `Bany`,
//! lower.rs `compare_vector`). The [`walk_instr`] arms `Feq` and `Fne`
//! take it here first.
//!
//! Mesa 26.2.1 scalarises the reduction in `nir_lower_alu_width`'s
//! `lower_reduction` (nir_lower_alu_width.c:96-126): from the last lane,
//! each lane's compare right before the merge that reads it, `fneu.w`,
//! `fneu.z`, `ior`, `fneu.y`, `ior`, `fneu.x`, `ior` (`feq` and `iand` for
//! `==`). `nir_lower_bool_to_bitsize` gives each boolean its compare's
//! width:
//!
//! - a lane of fp16 values (a mediump uniform's half, a computed lane, a
//!   varying lane against either) is a 16-bit compare and the merges
//!   16-bit, `LSHIFT_OR.v2i16` / `LSHIFT_AND.v2i16`, which a flattened `if`
//!   reads through its low half (deqp_fs_reduce_m4: `FCMP_OR.v2f16.ne.m1
//!   r2, r0.h11, u4.w1.h11, 0x0`, `FCMP_OR.v2f16.ne.m1 r3, r1.h11,
//!   u4.w1.h00, 0x0`, `LSHIFT_OR.v2i16 r2, r2^.h00, 0x0.b00, r3^`, ..., then
//!   `MUX.v2i16 r1, u2.w0, u2.w1, r0.h00`);
//! - a lane of a varying against another varying or a constant fp16
//!   holds exactly is Mesa's fp32 compare of the raw words (the `f2fmp` of
//!   each gone at the link, as the `Fne` arm's two varyings), its merges
//!   32-bit, which `va_fuse_cmp` folds into the compares' third source
//!   (`opt::fuse_cmp`; deqp_fs_reduce_cond20, `dEQP-GLES2.functional.
//!   shaders.random.conditionals.combined.20`'s `vec4(e, d, c, c).zxwy !=
//!   b`: `FCMP_OR.f32.ne.m1 r2, 0x0, r3^, r2^`, then `i2i16` for the
//!   16-bit selects). A flattened `if` on such a 32-bit merge is not
//!   lowered yet ([`walk_if16`] refuses it).
//!
//! A reduction whose lanes are of both widths, or of a highp lane or an
//! integer's float, has no reference. The compares and the merges are made
//! here, in Mesa's order; the `Bany` / `Ball` arm ([`instr_int`]) then
//! merges the same lanes with the same [`Fs::mask_op`] calls and finds
//! each merge already made ([`Fs::node`]'s CSE). A flattened `if` reads
//! the 16-bit merge as it reads one compare ([`reduced_mask16`],
//! [`merge_node`]).
//!
//! `any(notEqual(a, b))` is the same IR as `a != b`: it takes this order
//! too, as the integer reduction does ([`instr_int`]'s `Ieq` / `Ine`).

use super::*;

/// The lanes of the vector compare `a` (`Feq` or `Fne`, instruction `id`,
/// sources `s`) when only the matching reduction (`Ball`, `Bany`) reads it,
/// made in Mesa's order with the reduction's merges; `None` for another
/// compare (the arm goes on as before).
pub(super) fn fs_reduce_cmp(
    f: &mut Fs<'_>,
    m: &Module<'_>,
    id: ir::InstrId,
    a: AluOp,
    s: &[ir::Src; 3],
    vals: &[[Val; 4]],
) -> Result<Option<[Val; 4]>, MaliError> {
    let (cmpf, reduce, merge) = match a {
        AluOp::Feq => (Cmpf::Eq, AluOp::Ball, Alu::Iand),
        AluOp::Fne => (Cmpf::Ne, AluOp::Bany, Alu::Ior),
        _ => return Ok(None),
    };
    let at = id.0 as usize;
    let me = ir::ValueId(id.0);
    let n = width_of(m, me).min(4);
    if n < 2 || f.prec.highp || !reduced_only(m, me, reduce, n) {
        return Ok(None);
    }
    let mut xy = [[Val::Undef; 2]; 4];
    for (i, p) in xy.iter_mut().enumerate().take(n) {
        let (x, y) = (lane(vals, s[0], i), lane(vals, s[1], i));
        if x == Val::Undef || y == Val::Undef || matches!((x, y), (Val::Const(_), Val::Const(_))) {
            return Ok(None);
        }
        *p = [x, y];
    }
    /* each lane's width: fp32 for raw words, fp16 for the rest */
    let raw = |f: &Fs<'_>, v: Val| match v {
        Val::Const(c) => f16_exact(c).is_some(),
        _ => f.alu_of(v).is_none() && f.input_lane(v).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS),
    };
    let wide = |f: &Fs<'_>, [x, y]: [Val; 2]| raw(f, x) && raw(f, y);
    let w32 = wide(f, xy[0]);
    if xy[..n].iter().any(|&p| wide(f, p) != w32) {
        return Err(MaliError::Arithmetic);
    }
    let u = Val::Undef;
    let mut out = [Val::Undef; 4];
    let mut acc = Val::Undef;
    for i in (0..n).rev() {
        let [x, y] = xy[i];
        out[i] = if w32 {
            f.op32(Alu::Fcmp(cmpf), [x, y, u], at)?
        } else {
            let (x, y) = (f.fp16_operand(x), f.fp16_operand(y));
            if f.hp_lane(x) || f.hp_lane(y) || f.int_float(x) || f.int_float(y) {
                return Err(MaliError::Arithmetic);
            }
            f.node(Alu::Fcmp(cmpf), [x, y, u], at)?
        };
        /* the merge the reduction's arm makes next, here in Mesa's place */
        acc = if i == n - 1 { out[i] } else { f.mask_op(merge, acc, out[i], at)? };
    }
    Ok(Some(out))
}

/// IR value `v`, a vector of `n` lanes, is read by `reduce` alone, over
/// its lanes in order (the spare lanes repeating the last,
/// `compare_vector`'s contract).
fn reduced_only(m: &Module<'_>, v: ir::ValueId, reduce: AluOp, n: usize) -> bool {
    let mut reads = 0;
    for op in m.instrs.iter() {
        match op {
            ir::Op::Alu(r, [x, ..]) if *r == reduce && x.val == v => {
                if (0..4).any(|i| x.swizzle[i] as usize != i.min(n - 1)) {
                    return false;
                }
                reads += 1;
            }
            _ => {
                let mut other = false;
                op.for_each_src(|s| other |= s.val == v);
                if other {
                    return false;
                }
            }
        }
    }
    reads > 0
}

/// `c` is the 16-bit merge of fp16 compares a reduction made
/// ([`fs_reduce_cmp`]): a flattened `if` reads it as it reads one compare
/// (its low half, [`walk_if16`]). Every compare and merge of the chain
/// was made at the vector compare's instruction ([`Fs::origin`]); a `&&`
/// of two compares (each made at its own) is not such a chain
/// (gm2_ideas_2's `v1.w == 0.0 && v2.w == 0.0`, tests/mali_int_value_ideas.rs).
pub(super) fn reduced_mask16(f: &Fs<'_>, c: Val) -> bool {
    fn chain(f: &Fs<'_>, v: Val, op: Alu, at: u16, depth: u8) -> bool {
        let Val::Lane(n, 0) = v else { return false };
        if f.origin[n as usize] != at || !f.mask16(v) {
            return false;
        }
        match f.alu_of(v) {
            Some((Alu::Fcmp(_), _)) => true,
            Some((o, [a, b, _])) if o == op && depth < 4 => {
                chain(f, a, op, at, depth + 1) && chain(f, b, op, at, depth + 1)
            }
            _ => false,
        }
    }
    match (c, f.alu_of(c)) {
        (Val::Lane(n, 0), Some((op @ (Alu::Ior | Alu::Iand), _))) => chain(f, c, op, f.origin[n as usize], 0),
        _ => false,
    }
}

/// A flattened `if`'s condition that is such a merge ([`reduced_mask16`])
/// as a node of one lane: each compare [`cmp_node`]'s, each merge
/// `LSHIFT_OR.v2i16` / `LSHIFT_AND.v2i16` of the two masks' low halves.
/// None for another condition ([`cmp_node`]'s own).
pub(super) fn merge_node(
    f: &Fs<'_>,
    pr: &mut Pairs,
    c: Val,
    ubo: &UboLayout,
    at: Option<(u32, u8)>,
) -> Result<Option<u8>, MaliError> {
    if !reduced_mask16(f, c) {
        return Ok(None);
    }
    let Some((op, [a, b, _])) = f.alu_of(c) else { return Ok(None) };
    let x = cmp_node(f, pr, a, ubo, at)?;
    let y = cmp_node(f, pr, b, ubo, at)?;
    let place = at.unwrap_or((f.key(c), 0));
    let n = pr.push(P::Op(op, [x, y, 0]), place)?;
    pr.scalar[n as usize] = true;
    Ok(Some(n))
}
