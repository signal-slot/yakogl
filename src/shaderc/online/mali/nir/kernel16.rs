// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_algebraic.py (the kernels' rules)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost_nir.c (bi_lower_bit_size)
// Upstream-Copyright: Copyright (C) 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Mediump operations around a built-in's fp32 kernel in the vertex stage.
//!
//! `sin`, `cos`, `log2` and `exp2` have no 16-bit instruction: a mediump one
//! is `f2f16(op32(f2f32(x)))` (bifrost_nir.c `bi_lower_bit_size`), and the
//! conversions around it meet the ones lower_precision made:
//!
//! * `f2f32(f2fmp(a))` of a 32-bit `a` is `a` (nir_opt_algebraic.py:1991),
//!   and `f2f32(op(f2fmp(a)))` is `op(a)` at 32 bits (:4172-4174, the late
//!   rules). So the mediump kernel of a highp value that a mediump variable
//!   narrowed reads the value itself ([`vs_kernel_operand`],
//!   [`vs_kernel_of_kernel`]); its result is narrowed only where an fp16
//!   operation reads it, and a store to the varying stores it as it is.
//!   The narrowing `bi_lower_bit_size` makes is a plain `f2f16`, which no
//!   rule removes under a widening: a kernel of a mediump kernel's result
//!   has no form here.
//! * `flog2(fexp2(a))` and `fexp2(flog2(a))` are `fcanonicalize(a)`
//!   (:1867-1868, `contract`), which is `a` (:161-162), at either width
//!   ([`vs_kernel16`]).
//! * `sqrt` does have one: a mediump `sqrt` of a narrowed highp kernel's
//!   result is `FRSQ.f16` then `FRCP.f16` of its half (`lower_fsqrt`,
//!   :1908), the narrowings of all its lanes first, and `fsqrt(fexp2(a))`
//!   (:1889) does not see through the narrowing.
//!
//! References: `tools/mali/testdata/deqp_vskern16_*`
//! (dEQP-GLES2.functional.shaders.random.exponential.vertex.*).

use super::*;

/// `v` is the 32-bit result of a kernel a lowering of this file reads:
/// `sin cos log2 exp2`. `pow` keeps its refusal.
fn kern32(vs: &Nir<'_>, v: Val) -> Option<(Alu, Val)> {
    match (v, vs_alu_of(vs, v)) {
        (Val::Lane(n, 0), Some((op @ (Alu::Fsin | Alu::Fcos | Alu::Flog2 | Alu::Fexp2), [e, ..])))
            if vs.nodes[n as usize].bits == 32 =>
        {
            Some((op, e))
        }
        _ => None,
    }
}

/// The kernel `a` and the kernel that made `v` are inverses (`log2` of an
/// `exp2`, `exp2` of a `log2`).
fn inverse(vs: &Nir<'_>, a: AluOp, v: Val) -> bool {
    matches!((a, kern32(vs, v)), (AluOp::Flog2, Some((Alu::Fexp2, _))) | (AluOp::Fexp2, Some((Alu::Flog2, _))))
}

/// Node `v` is the 32-bit result of an operation the front end classed
/// mediump ([`Nir::medium_made`]).
fn medium_made(vs: &Nir<'_>, v: Val) -> bool {
    matches!(v, Val::Lane(n, _) if vs.medium_made[n as usize / 64] & (1 << (n % 64)) != 0)
}

/// The mediump kernel `a` reads the result `v` of a highp kernel that a
/// mediump variable narrowed: the fp32 result itself. A mediump kernel's
/// result is narrowed by a plain `f2f16`, which stays under the widening,
/// and an inverse pair across two statements is `a` of the first kernel's
/// operand: neither has a reference, and both keep the refusal, as an
/// invariant output's tree does.
pub(super) fn vs_kernel_of_kernel(vs: &Nir<'_>, a: AluOp, v: Val) -> bool {
    !vs.exact_build
        && matches!(a, AluOp::Fsin | AluOp::Fcos | AluOp::Flog2 | AluOp::Fexp2)
        && kern32(vs, v).is_some()
        && !medium_made(vs, v)
        && !inverse(vs, a, v)
}

/// The mediump kernel `a` reads the computed operand `v` as Mesa's does:
/// a highp operation's 32-bit result that a mediump variable narrowed
/// (deqp_vskern16_exponential_vertex_26's `log2` of `c.a - 4.25`), a highp
/// kernel's among them ([`vs_kernel_of_kernel`]). A 32-bit result of a
/// mediump operation ([`Nir::medium_made`]) is one Mesa computes at 16
/// bits, and the widening of an fp16 lane is followed by a narrowing this
/// walk does not place: no form here.
pub(super) fn vs_kernel_operand(vs: &Nir<'_>, a: AluOp, v: Val) -> bool {
    if vs.exact_build {
        return false;
    }
    match (v, vs_alu_of(vs, v)) {
        (_, Some((Alu::Fsin | Alu::Fcos | Alu::Flog2 | Alu::Fexp2, _))) => vs_kernel_of_kernel(vs, a, v),
        (_, Some((Alu::Fpow | Alu::F2f32, _))) => false,
        (Val::Lane(n, 0), Some(_)) => vs.nodes[n as usize].bits == 32 && !medium_made(vs, v),
        _ => false,
    }
}

/// Every reader of IR value `at`, an `exp2` or a `log2`, is its inverse
/// (one at least): the value is dead once [`vs_kernel16`] gives each reader
/// the kernel's operand.
fn inverse_reads_only(m: &Module<'_>, a: AluOp, at: usize) -> bool {
    let inv = if a == AluOp::Fexp2 { AluOp::Flog2 } else { AluOp::Fexp2 };
    let (mut any, mut other) = (false, false);
    for op in m.instrs.iter() {
        let mut n = 0;
        op.for_each_src(|s| n += usize::from(s.val.0 as usize == at));
        if n != 0 {
            any = true;
            other |= !matches!(op, IrOp::Alu(o, _) if *o == inv);
        }
    }
    any && !other
}

/// The lanes of operation `a` this file builds for every lane at once, as
/// a mask of the lanes of `out` it filled (0: none, the walk goes on):
///
/// * `log2(exp2(v))` and `exp2(log2(v))` in one expression: `v`'s lanes,
///   constant ones included (Mesa's rule is the vector's, before anything
///   folds: deqp_vskern16_exponential_vertex_8's `log2(exp2(vec4(true, 1,
///   b, a)))` stores the fp16 uniform's `F16_TO_F32` and three 1.0;
///   vertex_26's `exp2(log2(vec4(1.75, 2, b, a)))`);
///   the inner kernel that only such readers read is not built (its lanes
///   are its operand's, which nothing reads);
/// * a mediump `sqrt` whose computed lanes are highp kernels' results or fp16
///   `sqrt`s: the results' narrowings (`FADD.f32 r.h0`, at the assignment:
///   after every lane's kernel), every lane's `FRSQ.f16`, then every lane's
///   `FRCP.f16` (vertex_17, vertex_45 and vertex_52). A constant lane beside
///   them folds after `lower_fsqrt` made the vector's `frcp(frsq(a))`: each
///   of the two at 16 bits, rounded to a half (vertex_45's 0x3F60E000 for
///   `sqrt(sqrt(exp2(-0.75)))`, where `sqrtf` twice gives 0x3F60C000).
///
/// Not in an invariant output's tree: the rules are `contract`.
#[allow(clippy::too_many_arguments)]
pub(super) fn vs_kernel16(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    a: AluOp,
    s: &[ir::Src; 3],
    medium: bool,
    lanes: usize,
    at: usize,
    out: &mut [Val; 4],
) -> Result<u8, MaliError> {
    if vs.exact_build || lanes == 0 {
        return Ok(0);
    }
    let all = (1u8 << lanes) - 1;
    let u = Val::Undef;
    match (a, m.def(s[0].val)) {
        (AluOp::Flog2, Some(IrOp::Alu(AluOp::Fexp2, e))) | (AluOp::Fexp2, Some(IrOp::Alu(AluOp::Flog2, e))) => {
            for (i, o) in out.iter_mut().enumerate().take(lanes) {
                *o = lane(w, e[0], usize::from(s[0].swizzle[i]) & 3);
            }
            vs.note_user(Prod::Identity);
            return Ok(all);
        }
        _ => {}
    }
    if matches!(a, AluOp::Fexp2 | AluOp::Flog2) && inverse_reads_only(m, a, at) {
        for (i, o) in out.iter_mut().enumerate().take(lanes) {
            *o = lane(w, s[0], i);
        }
        return Ok(all);
    }
    if medium && a == AluOp::Fmul && lanes == 4 {
        return vs_kernel_product16(vs, w, s, out);
    }
    if !(medium && a == AluOp::Fsqrt) {
        return Ok(0);
    }
    let mut x = [u; 4];
    for (i, x) in x.iter_mut().enumerate().take(lanes) {
        *x = lane(w, s[0], i);
    }
    let sqrt16 = |v: Val| {
        matches!(v, Val::Lane(n, 0) if matches!(vs.nodes[n as usize],
            NirNode { kind: Kind::Alu(Alu::Frcp), bits: 16, width: 1, src: [r, ..] }
                if matches!(r, Val::Lane(q, 0) if matches!(vs.nodes[q as usize],
                    NirNode { kind: Kind::Alu(Alu::Frsq), bits: 16, width: 1, .. }))))
    };
    let computed = |v: Val| !matches!(v, Val::Const(_) | Val::Undef);
    if !x[..lanes].iter().any(|&v| computed(v))
        || !x[..lanes]
            .iter()
            .filter(|&&v| computed(v))
            .all(|&v| (kern32(vs, v).is_some() && !medium_made(vs, v)) || sqrt16(v))
    {
        return Ok(0);
    }
    for x in x.iter_mut().take(lanes) {
        if kern32(vs, *x).is_some() {
            *x = vs_narrow_assigned(vs, *x)?;
        }
    }
    for x in x.iter_mut().take(lanes) {
        if computed(*x) {
            *x = Val::Lane(vs_node16w(vs, Alu::Frsq, [*x, u, u], 1)?, 0);
        }
    }
    for (i, o) in out.iter_mut().enumerate().take(lanes) {
        *o = match x[i] {
            Val::Const(c) => {
                vs.note_user(Prod::Folded);
                let r = fold::fold_float(AluOp::Frsq, as_f16(c)?, 0, 0).ok_or(MaliError::ConstantFold)?;
                let r = fold::fold_float(AluOp::Frcp, as_f16(r)?, 0, 0).ok_or(MaliError::ConstantFold)?;
                Val::Const(as_f16(r)?)
            }
            Val::Undef => u,
            r => Val::Lane(vs_node16w(vs, Alu::Frcp, [r, u, u], 1)?, 0),
        };
    }
    Ok(all)
}

/// A mediump product of a vec4 of mediump kernels' results and one constant
/// (`log`'s `log2(x) * ln 2`), the kernels' operands the four lanes of one
/// attribute's load: the results are narrowed in the load's aligned pairs
/// ([`vs_narrow_kernels`], one `V2F32_TO_V2F16` after each pair's second
/// kernel) and each pair is one `FMA.v2f16` by the constant's half, in the
/// vector's lane order (deqp_vskern16_log_vec4; the first product of
/// vertex_10's `log2(log(v_color))`). The lanes filled, or 0.
fn vs_kernel_product16(vs: &mut Nir<'_>, w: &Walk<'_>, s: &[ir::Src; 3], out: &mut [Val; 4]) -> Result<u8, MaliError> {
    let u = Val::Undef;
    for k in 0..2 {
        let mut x = [u; 4];
        for (i, x) in x.iter_mut().enumerate() {
            *x = lane(w, s[k], i);
        }
        let c = match lane(w, s[1 - k], 0) {
            Val::Const(c) if (1..4).all(|i| lane(w, s[1 - k], i) == Val::Const(c)) => c,
            _ => continue,
        };
        /* every lane a mediump kernel of a lane of one load, its mate of
         * the aligned pair among them */
        let mated = |i: usize| match vs_kernel_lane(vs, x[i]) {
            Some((op, n, c)) => (0..4).any(|j| j != i && vs_kernel_lane(vs, x[j]) == Some((op, n, c ^ 1))),
            None => false,
        };
        if !(0..4).all(|i| medium_made(vs, x[i]) && kern32(vs, x[i]).is_some() && mated(i) && !x[..i].contains(&x[i])) {
            continue;
        }
        let mut paired = [false; 4];
        vs_narrow_kernels(vs, &mut x, 4, &mut paired)?;
        if paired != [true; 4] {
            return Err(MaliError::Defect(Defect::IrIndex));
        }
        let c = Val::Const(half(c)?);
        for i in [0, 2] {
            let v = vs_vec16(vs, x[i], x[i + 1])?;
            let n = vs_node16(vs, Alu::Fmul, [v, c, u])?;
            (out[i], out[i + 1]) = (Val::Lane(n, 0), Val::Lane(n, 1));
        }
        return Ok(0xf);
    }
    Ok(0)
}
